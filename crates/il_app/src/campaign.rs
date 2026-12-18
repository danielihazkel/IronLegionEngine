//! The campaign in the application (T5-051, TDD §15): a campaign world
//! played by one faction, what is selected on its map, and the turn log.
//!
//! The session holds the world and the fair view of the player's faction;
//! everything drawn and every panel reads that view, so the window knows
//! what `il_cli play` tells an agent and no more. A click becomes a
//! campaign command at once (SIM-CAMP-002: orders take effect when given,
//! armies move when the turn ends), and the view is taken again after it.
//! The pointer works as in a battle: the `select` gesture picks an army's
//! banner before the province under it, `order_move` with an army of the
//! player's selected sends it to the province under the pointer by the
//! cheapest way, or halts it when that is where it stands.
//!
//! A command that plays the turn on (the end of the turn, the answer to a
//! battle) runs on a worker in a window and inside the frame where the
//! clock is fixed (T5-052), as a battle's simulation does; the marches it
//! made are then shown one after the other before the new view is taken.
//! A battle of the player's stops the turn at its choice: fought in the
//! application (the campaign waits beside the battle, `App::parked`),
//! fought by the engine unseen, or the formula's result.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use glam::Vec2;
use il_cli::autoresolve::Simulation;
use il_core::{ArmyId, BattleId, FactionId, PlayerId, ProvinceId, StateHash, Tick};
use il_data::{ContentId, Registries};
use il_render::{
    ARMY_HALF, Camera, CampaignMesh, CampaignSnapshot, CampaignSnapshotInput, PolygonScene,
    army_marker, build_campaign_snapshot, campaign_scene, march_scene, settlement_half,
};
use il_sim_battle::{BattleResult, BattleSetup, ScriptedCommands};
use il_sim_campaign::{
    AutoResolveMode, CampaignCommandKind, CampaignEvent, CampaignStart, CampaignView,
    CampaignWorld, DiplomacyAction, PendingBattle, RejectReason, Rejection, SetupError, TreatyKind,
    Viewer, Waiting,
};
use il_ui::campaign::{
    building_name_key, faction_name_key, province_name_key, season_text, unit_name_key, year_text,
};
use il_ui::{
    Action, AffairsState, BattleChoice, BattleChoiceModel, CampaignAction, CampaignModel,
    CampaignPick, CampaignScreen, DefeatModel, EndAction, Gesture, LoadingModel, LogLine, MapLabel,
    PauseAction, PauseModel, ReportGroup, ResultAction, ResultScreenModel, ResultSide,
    SettingsAction, SimulatingModel, TurnReport, UiContext, UiOutput, VictoryModel, army_panel,
    battle_choice, campaign_ai_overlay, campaign_top_bar, defeat_screen, diplomacy_screen,
    end_turn_panel, map_labels, march_label, overview_screen, pause_menu, pick_campaign,
    pick_province, province_labels, province_panel, research_screen, result_screen, simulating,
    turn_log, victory_screen,
};
use winit::window::Window;

use crate::app::App;
use crate::session::BattleSession;
use crate::state::{AppState, Transition};

/// Map units kept free around the map by the camera a campaign opens with.
const FIT_MARGIN: f32 = 40.0;
/// The lines the turn log keeps.
const LOG_LINES: usize = 200;
/// Seconds an army takes from one province to the next when a turn's
/// marches are shown, and the most the showing of a whole turn lasts.
const MARCH_SECONDS: f32 = 0.3;
const REPLAY_SECONDS: f32 = 6.0;
/// Ticks of a battle the engine fights that a frame steps where no
/// worker runs it, and those a worker steps between two looks at whether
/// it is still waited for.
const SIM_TICKS_A_FRAME: u32 = 300;
const SIM_TICKS_A_LOOK: u32 = 60;

/// The way an army of the player's would take to the province under the
/// pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preview {
    pub(crate) army: ArmyId,
    pub(crate) path: Vec<ProvinceId>,
    pub(crate) reach: u16,
    pub(crate) turns: u16,
}

/// What a command that plays the turn on gave, back from the worker.
pub(crate) struct Played {
    world: CampaignWorld,
    result: Result<Vec<CampaignEvent>, Rejection>,
}

/// One step of an army that the player's faction saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarchStep {
    pub(crate) army: ArmyId,
    pub(crate) from: ProvinceId,
    pub(crate) to: ProvinceId,
}

/// The marches of the turn being shown (decision of 2026-12-17): the map
/// stays as it was before the turn while each army goes its steps in the
/// order they were made; the view after the turn is taken at the end.
pub(crate) struct MarchReplay {
    pub(crate) steps: Vec<MarchStep>,
    /// The step being shown.
    pub(crate) at: usize,
    /// Seconds into it.
    t: f32,
    step_seconds: f32,
    /// The view after the turn: an army that came into sight is taken
    /// from it.
    next: CampaignView,
}

/// Where a battle the engine fights is stepped.
enum SimHost {
    Inline(Box<Simulation>),
    Worker {
        /// The tick reached and the soldiers each side has left.
        shared: Arc<Mutex<(u32, Vec<u32>)>>,
        stop: Arc<AtomicBool>,
        done: Receiver<BattleResult>,
    },
}

/// A battle of the player's that the engine fights unseen.
pub(crate) struct SimRun {
    battle: BattleId,
    setup: BattleSetup,
    host: SimHost,
    pub(crate) tick: u32,
    pub(crate) max_ticks: u32,
    pub(crate) standing: Vec<u32>,
}

impl SimRun {
    fn start(battle: BattleId, setup: BattleSetup, simulation: Simulation, worker: bool) -> Self {
        let (tick, max_ticks) = (simulation.tick(), simulation.max_ticks());
        let standing = simulation.standing();
        let inline = |simulation| SimHost::Inline(Box::new(simulation));
        let host = if worker {
            let shared = Arc::new(Mutex::new((tick, standing.clone())));
            let stop = Arc::new(AtomicBool::new(false));
            let (tx, done) = mpsc::channel();
            let (shared_w, stop_w) = (shared.clone(), stop.clone());
            let mut simulation = simulation;
            std::thread::spawn(move || {
                loop {
                    if stop_w.load(Ordering::Relaxed) {
                        return;
                    }
                    let over = simulation.step(SIM_TICKS_A_LOOK);
                    if let Ok(mut shared) = shared_w.lock() {
                        *shared = (simulation.tick(), simulation.standing());
                    }
                    if over {
                        let _ = tx.send(simulation.result());
                        return;
                    }
                }
            });
            SimHost::Worker { shared, stop, done }
        } else {
            inline(simulation)
        };
        Self {
            battle,
            setup,
            host,
            tick,
            max_ticks,
            standing,
        }
    }

    /// Steps the battle, or looks at how far the worker has come. The
    /// result once it is over.
    fn advance(&mut self) -> Option<BattleResult> {
        match &mut self.host {
            SimHost::Inline(simulation) => {
                let over = simulation.step(SIM_TICKS_A_FRAME);
                self.tick = simulation.tick();
                self.standing = simulation.standing();
                over.then(|| simulation.result())
            }
            SimHost::Worker { shared, done, .. } => {
                if let Ok(shared) = shared.lock() {
                    self.tick = shared.0;
                    self.standing.clone_from(&shared.1);
                }
                done.try_recv().ok()
            }
        }
    }

    fn stop(&self) {
        if let SimHost::Worker { stop, .. } = &self.host {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// A battle's result shown before the campaign takes it.
pub(crate) struct Outcome {
    pub(crate) result: BattleResult,
    pub(crate) sides: Vec<ResultSide>,
    /// The command that hands the result to the campaign.
    answer: CampaignCommandKind,
}

/// What the campaign is doing between the player's orders.
pub(crate) enum Stage {
    /// Orders are taken, or a battle's choice is up (the view says which).
    Idle,
    /// A command that plays the turn on runs on the worker.
    Playing(Receiver<Played>),
    Replaying(Box<MarchReplay>),
    Simulating(Box<SimRun>),
    Outcome(Box<Outcome>),
}

/// The screen over the map that waits for the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialog {
    None,
    Defeat,
    Victory,
    Outcome,
    Simulating,
    Choice,
    /// The report of the turn before (T5-054).
    Report,
}

/// Whether `faction` leads a side of `battle`.
fn leads(world: &CampaignWorld, battle: &PendingBattle, faction: FactionId) -> bool {
    battle.defender == faction
        || world
            .army(battle.attacker)
            .is_some_and(|a| a.faction == faction)
}

/// Gives `kind` for `faction` and lets the turn play on. A battle it then
/// stops at that `faction` leads waits for its choice; any other is
/// answered by the formula.
fn play_on(
    world: &mut CampaignWorld,
    faction: FactionId,
    kind: CampaignCommandKind,
) -> Result<Vec<CampaignEvent>, Rejection> {
    let command = world.command(faction, kind);
    let mut events = world.apply(&command)?.events;
    while world.pending().is_some_and(|p| !leads(world, p, faction)) {
        events.extend(world.resolve_waiting().events);
    }
    Ok(events)
}

/// A campaign being played in the application.
pub struct CampaignSession {
    pub(crate) world: CampaignWorld,
    /// The faction the player plays.
    pub(crate) faction: FactionId,
    /// What that faction may know, taken again after every command.
    pub(crate) view: CampaignView,
    /// Everything, for the AI overlay: held only while it is shown.
    pub(crate) debug: Option<CampaignView>,
    pub(crate) mesh: CampaignMesh,
    pub(crate) province: Option<ProvinceId>,
    pub(crate) army: Option<ArmyId>,
    /// Regiments of the selected army ticked for a split.
    pub(crate) split: BTreeSet<u32>,
    pub(crate) hover: Option<ProvinceId>,
    pub(crate) preview: Option<Preview>,
    pub(crate) log: Vec<LogLine>,
    /// The state hash at the end of each turn played here.
    pub(crate) hashes: Vec<StateHash>,
    pub(crate) snapshot: CampaignSnapshot,
    pub(crate) fills: PolygonScene,
    pub(crate) overlay: PolygonScene,
    pub(crate) labels: Vec<MapLabel>,
    /// Where each army's banner was drawn, in pixels of the frame.
    pub(crate) markers: Vec<(ArmyId, Vec2)>,
    /// Started with `--debug-view`: the AI overlay may be shown.
    pub(crate) debug_view: bool,
    pub(crate) show_ai: bool,
    pub(crate) stage: Stage,
    /// Turns and the battles the engine fights run on a worker (a window);
    /// inside the frame otherwise (a fixed clock, a test).
    worker: bool,
    /// The simulation threads of a battle the engine fights.
    threads: usize,
    /// The player chose Fight: the application opens the battle.
    pub(crate) wants_fight: bool,
    /// Why the battle could not be opened or simulated, shown at its choice.
    pub(crate) battle_error: Option<String>,
    /// The most provinces the player's faction held while played here.
    pub(crate) peak_provinces: u16,
    /// Who last took a province from the player's faction.
    pub(crate) fallen_to: Option<FactionId>,
    /// The victory screen was closed: play goes on (SIM-CAMP-006).
    pub(crate) victory_seen: bool,
    /// Where the autosaves go (T5-041); none are taken without it.
    saves: Option<PathBuf>,
    /// The screen open over the map (T5-053): diplomacy, the research
    /// tree or the overview. None stands while anything is under way.
    pub(crate) screen: Option<CampaignScreen>,
    /// What those screens keep between frames.
    pub(crate) affairs: AffairsState,
    /// What the turn being played has brought so far that the report will
    /// name (T5-054); a turn that stops at a battle goes on gathering.
    news: TurnReport,
    /// The report of the turn before, until its Continue; shown only
    /// while it has a line or a proposal waits (`dialog`).
    pub(crate) report: Option<TurnReport>,
    /// When Fight was chosen at a battle's choice: the start of the load
    /// the application times.
    pub(crate) fight_chosen: Option<Instant>,
}

/// The locale key of why an order was refused: the reasons a panel can
/// meet have a sentence, the others show the reason's name.
fn refusal_key(reason: RejectReason) -> &'static str {
    match reason {
        RejectReason::InDebt => "il.campaign.refused.in_debt",
        RejectReason::CannotAfford => "il.campaign.refused.cannot_afford",
        RejectReason::CannotBuild => "il.campaign.refused.cannot_build",
        RejectReason::AlreadyBuilding => "il.campaign.refused.already_building",
        RejectReason::NotInPool => "il.campaign.refused.not_in_pool",
        RejectReason::NoRecruitSlot => "il.campaign.refused.no_recruit_slot",
        RejectReason::PathClosed => "il.campaign.refused.path_closed",
        RejectReason::TooManyRegiments => "il.campaign.refused.too_many_regiments",
        RejectReason::LastRegiment => "il.campaign.refused.last_regiment",
        RejectReason::NotYourPhase => "il.campaign.refused.not_your_phase",
        RejectReason::BattlePending => "il.campaign.refused.battle_pending",
        RejectReason::NothingToCancel => "il.campaign.refused.nothing_to_cancel",
        RejectReason::NotThisTurn => "il.campaign.refused.not_this_turn",
        RejectReason::CannotResearch => "il.campaign.refused.cannot_research",
        RejectReason::BadDiplomacy => "il.campaign.refused.bad_diplomacy",
        RejectReason::NoOffer => "il.campaign.refused.no_offer",
        RejectReason::BadGold => "il.campaign.refused.bad_gold",
        RejectReason::BadTarget => "il.campaign.refused.bad_target",
        RejectReason::NothingToWithdraw => "il.campaign.refused.nothing_to_withdraw",
        _ => "il.campaign.refused.other",
    }
}

fn treaty_key(kind: TreatyKind) -> &'static str {
    match kind {
        TreatyKind::Peace => "il.campaign.treaty.peace",
        TreatyKind::Trade => "il.campaign.treaty.trade",
        TreatyKind::Alliance => "il.campaign.treaty.alliance",
    }
}

fn diplomacy_key(action: DiplomacyAction) -> &'static str {
    match action {
        DiplomacyAction::DeclareWar => "il.campaign.diplomacy.declare_war",
        DiplomacyAction::Break => "il.campaign.diplomacy.break",
        DiplomacyAction::ProposePeace => "il.campaign.diplomacy.peace",
        DiplomacyAction::ProposeTrade => "il.campaign.diplomacy.trade",
        DiplomacyAction::ProposeAlliance => "il.campaign.diplomacy.alliance",
        DiplomacyAction::Accept => "il.campaign.diplomacy.accept",
        DiplomacyAction::Decline => "il.campaign.diplomacy.decline",
    }
}

fn tax_key(level: u8) -> &'static str {
    match level {
        0 => "il.campaign.tax.low",
        1 => "il.campaign.tax.normal",
        _ => "il.campaign.tax.high",
    }
}

impl CampaignSession {
    /// A new campaign on `map` with `faction` the player's and every other
    /// the engine's.
    pub fn start(
        regs: Arc<Registries>,
        map: &ContentId,
        faction: &ContentId,
        seed: u64,
        debug_view: bool,
    ) -> anyhow::Result<Self> {
        let start = CampaignStart {
            map: map.clone(),
            seed,
            humans: vec![faction.clone()],
        };
        let world = CampaignWorld::new(&start, regs.clone()).map_err(|e| match &e {
            SetupError::UnknownMap(_) => {
                let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
                have.sort_unstable();
                if have.is_empty() {
                    anyhow::anyhow!("no campaign map `{map}`: the content has no campaign map")
                } else {
                    anyhow::anyhow!(
                        "no campaign map `{map}` in the content: it has {}",
                        have.join(", ")
                    )
                }
            }
            _ => anyhow::Error::new(e).context(format!("starting the campaign `{map}`")),
        })?;
        let id = world
            .faction_of(faction)
            .ok_or_else(|| anyhow::anyhow!("{faction} is no faction of the campaign `{map}`"))?;
        let mut session = Self::over(world, id, debug_view);
        let line = session.turn_line();
        session.push(line);
        Ok(session)
    }

    /// A campaign taken up again from a save (T5-041): the faction a
    /// person played when it was written is the player's.
    pub fn resume(world: CampaignWorld, debug_view: bool) -> anyhow::Result<Self> {
        let faction = world
            .factions()
            .iter()
            .find(|f| f.human)
            .map(|f| f.id)
            .ok_or_else(|| anyhow::anyhow!("the save's campaign has no faction a person plays"))?;
        Ok(Self::over(world, faction, debug_view))
    }

    /// The session of `id` over a campaign as it stands.
    fn over(world: CampaignWorld, id: FactionId, debug_view: bool) -> Self {
        let mesh = CampaignMesh::build(world.map());
        let view = world.view(Viewer::Faction(id));
        let mut session = Self {
            world,
            faction: id,
            view,
            debug: None,
            mesh,
            province: None,
            army: None,
            split: BTreeSet::new(),
            hover: None,
            preview: None,
            log: Vec::new(),
            hashes: Vec::new(),
            snapshot: CampaignSnapshot::default(),
            fills: PolygonScene::default(),
            overlay: PolygonScene::default(),
            labels: Vec::new(),
            markers: Vec::new(),
            debug_view,
            show_ai: false,
            stage: Stage::Idle,
            worker: false,
            threads: 1,
            wants_fight: false,
            battle_error: None,
            peak_provinces: 0,
            fallen_to: None,
            victory_seen: false,
            saves: None,
            screen: None,
            affairs: AffairsState::default(),
            news: TurnReport::default(),
            report: None,
            fight_chosen: None,
        };
        session.note_provinces();
        // The capital is where a campaign begins: the first army's province.
        if let Some(army) = session.own_armies().first().copied() {
            session.select_army(army);
        }
        session
    }

    /// Where the autosaves of this campaign go (T5-041): one is taken
    /// when a turn has been played to its end and when the turn stops at
    /// a battle of the player's, before its choice.
    pub fn set_saves(&mut self, dir: Option<PathBuf>) {
        self.saves = dir;
    }

    /// The campaign can be saved: always but while a turn is being played
    /// on, when the world on screen is the one before it.
    pub(crate) fn can_save(&self) -> bool {
        !matches!(self.stage, Stage::Playing(_))
    }

    pub(crate) fn world(&self) -> &CampaignWorld {
        &self.world
    }

    /// Saves the campaign to `path` and says so in the log.
    pub(crate) fn save_to(&mut self, path: &Path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let line = if !self.can_save() {
            self.line("il.campaign.log.save_not_now")
        } else {
            match crate::campaign_saves::write(path, &self.world, None) {
                Ok(()) => self.line("il.campaign.log.saved").text("name", name),
                Err(e) => self
                    .line("il.campaign.log.save_failed")
                    .text("error", format!("{e:#}")),
            }
        };
        self.push(line);
    }

    /// The name the save dialog offers: the faction, the year, the season.
    pub(crate) fn offered_save_name(&self) -> String {
        let regs = self.regs();
        let l = &regs.locale;
        let per_year = regs.rules.campaign.as_ref().map_or(4, |r| r.turns_per_year);
        let faction = l
            .get(faction_name_key(&self.view, regs, self.faction))
            .to_string();
        crate::campaign_saves::offered_name(&[
            &faction,
            &year_text(l, self.view.year),
            &season_text(l, self.view.season, per_year),
        ])
    }

    /// The log of a campaign that was loaded: the file, what the load
    /// warned of, and the turn it stands at.
    pub(crate) fn note_loaded(&mut self, name: &str, warnings: &[String]) {
        let line = self.line("il.campaign.log.loaded").text("name", name);
        self.push(line);
        for warning in warnings {
            let line = self
                .line("il.campaign.log.load_warning")
                .text("warning", warning);
            self.push(line);
        }
        let line = self.turn_line();
        self.push(line);
    }

    /// The autosave after a turn was played on (T5-041).
    fn autosave(&mut self) {
        let Some(dir) = self.saves.clone() else {
            return;
        };
        if self
            .world
            .factions()
            .iter()
            .any(|f| f.id == self.faction && f.destroyed)
        {
            return;
        }
        if let Err(e) = crate::campaign_saves::autosave(&dir, &self.world) {
            let line = self
                .line("il.campaign.log.autosave_failed")
                .text("error", format!("{e:#}"));
            self.push(line);
        }
    }

    /// Where a turn and a battle the engine fights are computed: on a
    /// worker, so that a window keeps drawing, or inside the frame.
    pub fn set_workers(&mut self, worker: bool, threads: usize) {
        self.worker = worker;
        self.threads = threads.max(1);
    }

    pub fn turn(&self) -> u32 {
        self.world.turn().0
    }

    /// Nothing is being played, shown or fought: the player's orders or
    /// the answer to a screen are what the campaign waits for.
    pub fn idle(&self) -> bool {
        matches!(self.stage, Stage::Idle)
    }

    fn me(&self) -> Option<&il_sim_campaign::FactionView> {
        self.view.factions.get(usize::from(self.faction.0))
    }

    /// The player's faction has no province and no army left.
    pub(crate) fn defeated(&self) -> bool {
        self.me().is_some_and(|f| f.destroyed)
    }

    fn note_provinces(&mut self) {
        let held = self.me().map_or(0, |f| f.provinces);
        self.peak_provinces = self.peak_provinces.max(held);
    }

    /// The screen that waits for the player, if one does.
    pub(crate) fn dialog(&self) -> Dialog {
        match &self.stage {
            Stage::Outcome(_) => Dialog::Outcome,
            Stage::Simulating(_) => Dialog::Simulating,
            Stage::Playing(_) | Stage::Replaying(_) => Dialog::None,
            Stage::Idle if self.defeated() => Dialog::Defeat,
            Stage::Idle if self.view.pending_battle.is_some() => Dialog::Choice,
            Stage::Idle
                if self
                    .report
                    .as_ref()
                    .is_some_and(|r| il_ui::report_is_due(r, &self.view)) =>
            {
                Dialog::Report
            }
            Stage::Idle if self.view.winner.is_some() && !self.victory_seen => Dialog::Victory,
            Stage::Idle => Dialog::None,
        }
    }

    /// "Spring, 280 BC · turn 1" of the view.
    pub(crate) fn date_text(&self) -> String {
        let regs = self.regs();
        let per_year = regs.rules.campaign.as_ref().map_or(4, |r| r.turns_per_year);
        regs.locale.fmt(
            "il.campaign.date",
            &[
                (
                    "season",
                    &season_text(&regs.locale, self.view.season, per_year) as &dyn Display,
                ),
                ("year", &year_text(&regs.locale, self.view.year)),
                ("turn", &(self.view.turn.0 + 1)),
            ],
        )
    }

    pub fn hash(&self) -> StateHash {
        self.world.hash()
    }

    /// The camera that shows the whole map.
    pub(crate) fn first_camera(&self, screen: Vec2) -> Camera {
        Camera::campaign_fit(self.mesh.size, screen, FIT_MARGIN)
    }

    fn regs(&self) -> &Arc<Registries> {
        self.world.regs()
    }

    /// The player's armies, in id order.
    pub(crate) fn own_armies(&self) -> Vec<ArmyId> {
        self.view
            .armies
            .iter()
            .filter(|a| a.faction == self.faction)
            .map(|a| a.id)
            .collect()
    }

    fn push(&mut self, line: LogLine) {
        self.log.push(line);
        if self.log.len() > LOG_LINES {
            let over = self.log.len() - LOG_LINES;
            self.log.drain(..over);
        }
    }

    fn line(&self, key: &'static str) -> LogLine {
        LogLine::new(self.turn(), key)
    }

    fn turn_line(&self) -> LogLine {
        let regs = self.regs();
        let per_year = regs.rules.campaign.as_ref().map_or(4, |r| r.turns_per_year);
        self.line("il.campaign.log.turn_started")
            .text(
                "season",
                season_text(&regs.locale, self.view.season, per_year),
            )
            .text("year", year_text(&regs.locale, self.view.year))
            .text("turn", self.turn() + 1)
    }

    fn province_key(&self, province: ProvinceId) -> String {
        province_name_key(self.world.map(), province).to_string()
    }

    fn faction_key(&self, faction: FactionId) -> String {
        faction_name_key(&self.view, self.regs(), faction).to_string()
    }

    /// Takes the view again; the selection follows the selected army to
    /// where it stands now, and drops what the view no longer shows.
    fn refresh(&mut self) {
        self.view = self.world.view(Viewer::Faction(self.faction));
        self.debug = self.show_ai.then(|| self.world.view(Viewer::Debug));
        self.note_provinces();
        // A turn that brought nothing to report shows none.
        if self
            .report
            .as_ref()
            .is_some_and(|r| !il_ui::report_is_due(r, &self.view))
        {
            self.report = None;
        }
        if let Some(army) = self.army {
            match self.view.armies.iter().find(|a| a.id == army) {
                Some(a) => {
                    self.province = Some(a.province);
                    self.split
                        .retain(|id| a.regiments.iter().any(|r| r.id == *id));
                }
                None => {
                    self.army = None;
                    self.split.clear();
                }
            }
        }
        self.preview = None;
    }

    pub(crate) fn select_army(&mut self, army: ArmyId) {
        if let Some(a) = self.view.armies.iter().find(|a| a.id == army) {
            if self.army != Some(army) {
                self.split.clear();
            }
            self.army = Some(army);
            self.province = Some(a.province);
        }
    }

    pub(crate) fn select_province(&mut self, province: Option<ProvinceId>) {
        self.province = province;
        self.army = None;
        self.split.clear();
    }

    /// Gives the world one order of the player's faction. A taken order is
    /// written to the turn log as `line`, a refused one with its reason.
    fn order(&mut self, kind: CampaignCommandKind, line: LogLine) -> bool {
        let command = self.world.command(self.faction, kind);
        match self.world.apply(&command) {
            Ok(output) => {
                self.push(line);
                self.take_events(&output.events);
                self.refresh();
                true
            }
            Err(rejection) => {
                let refused = self
                    .line(refusal_key(rejection.reason))
                    .text("reason", rejection.reason.name());
                self.push(refused);
                false
            }
        }
    }

    /// Writes what the player's faction may know of `events` to the turn
    /// log, and keeps each ended turn's hash.
    fn take_events(&mut self, events: &[CampaignEvent]) {
        for event in events {
            if let CampaignEvent::TurnEnded { hash, .. } = event {
                self.hashes.push(*hash);
            }
            if let CampaignEvent::ProvinceCaptured { by, from, .. } = event
                && *from == self.faction
            {
                self.fallen_to = Some(*by);
            }
            if !il_cli::play_campaign::event_known(&self.world, event, &[self.faction]) {
                continue;
            }
            if let Some(line) = self.event_line(event) {
                if let Some(group) = self.report_group(event) {
                    self.news.add(group, line.clone());
                }
                self.push(line);
            }
        }
        // A new turn: what was gathered is its report (T5-054).
        if events
            .iter()
            .any(|e| matches!(e, CampaignEvent::TurnStarted { .. }))
        {
            self.report = Some(std::mem::take(&mut self.news));
        }
    }

    /// The group of the turn report an event belongs to, if the report
    /// names it at all (decision of 2026-12-18): what touches the
    /// player's faction, and what stands between the powers. Routine
    /// news (a march seen, a building completed, a regiment trained, a
    /// battle or a conquest among others) stays in the turn log.
    fn report_group(&self, event: &CampaignEvent) -> Option<ReportGroup> {
        let me = self.faction;
        match event {
            CampaignEvent::WarDeclared { .. }
            | CampaignEvent::TreatySigned { .. }
            | CampaignEvent::TreatyBroken { .. }
            | CampaignEvent::FactionDestroyed { .. } => Some(ReportGroup::Powers),
            // What became of the player's own proposals.
            CampaignEvent::ProposalAnswered { from, .. }
            | CampaignEvent::DiplomacyLapsed { from, .. } => {
                (*from == me).then_some(ReportGroup::Powers)
            }
            CampaignEvent::ProvinceCaptured { by, from, .. } => {
                (*by == me || *from == me).then_some(ReportGroup::Lands)
            }
            CampaignEvent::RebellionSpawned { province, .. } => self
                .world
                .provinces()
                .get(usize::from(province.0))
                .is_some_and(|p| p.owner == me)
                .then_some(ReportGroup::Lands),
            CampaignEvent::GeneralDied { faction, .. } => {
                (*faction == me).then_some(ReportGroup::Generals)
            }
            CampaignEvent::GeneralRansomed { faction, by, .. } => {
                (*faction == me || *by == me).then_some(ReportGroup::Generals)
            }
            CampaignEvent::TechResearched { faction, .. } => {
                (*faction == me).then_some(ReportGroup::Research)
            }
            _ => None,
        }
    }

    /// What the loading screen says of the battle the turn waits at.
    pub(crate) fn loading_model(&self) -> Option<LoadingModel> {
        let pending = self.world.pending()?;
        let attacker = self.world.army(pending.attacker)?.faction;
        Some(LoadingModel::Battle {
            province: self.province_key(pending.province),
            attacker: self.faction_key(attacker),
            defender: self.faction_key(pending.defender),
        })
    }

    fn event_line(&self, event: &CampaignEvent) -> Option<LogLine> {
        let regs = self.regs();
        Some(match event {
            CampaignEvent::TurnStarted { turn } => {
                // The date is the new turn's, which the world is in by now.
                let per_year = regs.rules.campaign.as_ref().map_or(4, |r| r.turns_per_year);
                let per = u32::from(per_year.max(1));
                let season = (turn.0 % per) as u8;
                let year = self.world.map().start.year + (turn.0 / per) as i32;
                LogLine::new(turn.0, "il.campaign.log.turn_started")
                    .text("season", season_text(&regs.locale, season, per_year))
                    .text("year", year_text(&regs.locale, year))
                    .text("turn", turn.0 + 1)
            }
            CampaignEvent::ArmyMoved { army, province, .. } => {
                let faction = self.world.army(*army)?.faction;
                self.line("il.campaign.log.army_moved")
                    .key("faction", self.faction_key(faction))
                    .key("province", self.province_key(*province))
            }
            CampaignEvent::BattleResolved { winner, .. } => match winner {
                Some(winner) => self
                    .line("il.campaign.log.battle_won")
                    .key("faction", self.faction_key(*winner)),
                None => self.line("il.campaign.log.battle_drawn"),
            },
            CampaignEvent::ProvinceCaptured { province, by, from } => self
                .line("il.campaign.log.province_captured")
                .key("province", self.province_key(*province))
                .key("by", self.faction_key(*by))
                .key("from", self.faction_key(*from)),
            CampaignEvent::BuildingCompleted { province, building } => self
                .line("il.campaign.log.building_completed")
                .key("building", building_name_key(regs, building))
                .key("province", self.province_key(*province)),
            CampaignEvent::RegimentRecruited { army, unit } => {
                let province = self.world.army(*army)?.province;
                self.line("il.campaign.log.regiment_recruited")
                    .key("unit", unit_name_key(regs, unit))
                    .key("province", self.province_key(province))
            }
            CampaignEvent::TechResearched { faction, tech } => {
                let name = regs
                    .technologies
                    .lookup(tech)
                    .map_or("il.campaign.unknown", |h| {
                        regs.technologies.get(h).name_key.as_str()
                    });
                self.line("il.campaign.log.tech_researched")
                    .key("faction", self.faction_key(*faction))
                    .key("tech", name)
            }
            CampaignEvent::WarDeclared { a, b } => self
                .line("il.campaign.log.war_declared")
                .key("a", self.faction_key(*a))
                .key("b", self.faction_key(*b)),
            CampaignEvent::TreatySigned { a, b, kind } => self
                .line("il.campaign.log.treaty_signed")
                .key("a", self.faction_key(*a))
                .key("b", self.faction_key(*b))
                .key("treaty", treaty_key(*kind)),
            CampaignEvent::TreatyBroken { a, b, kind } => self
                .line("il.campaign.log.treaty_broken")
                .key("a", self.faction_key(*a))
                .key("b", self.faction_key(*b))
                .key("treaty", treaty_key(*kind)),
            CampaignEvent::ProposalReceived {
                from,
                to,
                action,
                gold,
            } => self
                .line("il.campaign.log.proposal")
                .key("from", self.faction_key(*from))
                .key("to", self.faction_key(*to))
                .key("action", diplomacy_key(*action))
                .text("gold", gold),
            CampaignEvent::ProposalAnswered {
                from,
                to,
                action,
                accepted,
            } => self
                .line(if *accepted {
                    "il.campaign.log.proposal_accepted"
                } else {
                    "il.campaign.log.proposal_declined"
                })
                .key("from", self.faction_key(*from))
                .key("to", self.faction_key(*to))
                .key("action", diplomacy_key(*action)),
            CampaignEvent::DiplomacyLapsed { from, to, action } => self
                .line("il.campaign.log.proposal_lapsed")
                .key("from", self.faction_key(*from))
                .key("to", self.faction_key(*to))
                .key("action", diplomacy_key(*action)),
            CampaignEvent::RebellionSpawned { province, .. } => self
                .line("il.campaign.log.rebellion")
                .key("province", self.province_key(*province)),
            CampaignEvent::GeneralDied { faction, .. } => self
                .line("il.campaign.log.general_died")
                .key("faction", self.faction_key(*faction)),
            CampaignEvent::GeneralRansomed {
                faction, by, gold, ..
            } => self
                .line("il.campaign.log.general_ransomed")
                .key("faction", self.faction_key(*faction))
                .key("by", self.faction_key(*by))
                .text("gold", gold),
            CampaignEvent::FactionDestroyed { faction } => self
                .line("il.campaign.log.faction_destroyed")
                .key("faction", self.faction_key(*faction)),
            CampaignEvent::CampaignWon { faction } => self
                .line("il.campaign.log.campaign_won")
                .key("faction", self.faction_key(*faction)),
            // The player's own orders are in the log as they were given;
            // the rest is the turn's own bookkeeping.
            CampaignEvent::TurnEnded { .. }
            | CampaignEvent::BattleRequested { .. }
            | CampaignEvent::ArmiesMerged { .. }
            | CampaignEvent::ArmySplit { .. }
            | CampaignEvent::RegimentDisbanded { .. }
            | CampaignEvent::ArmyCreated { .. }
            | CampaignEvent::ArmyDestroyed { .. }
            | CampaignEvent::AiCommandRejected { .. } => return None,
        })
    }

    /// Whether the player's faction has orders to give.
    pub(crate) fn may_order(&self) -> bool {
        self.idle() && matches!(&self.view.waiting, Waiting::Orders(f) if f.contains(&self.faction))
    }

    /// Ends the player's turn: the engine's factions order, every army
    /// marches, the economy turns, up to a battle of the player's or the
    /// next turn's orders.
    pub(crate) fn end_turn(&mut self) {
        if !self.may_order() {
            return;
        }
        let line = self.line("il.campaign.log.end_turn");
        self.push(line);
        self.close_screen();
        self.affairs.gold.clear();
        self.play(CampaignCommandKind::EndTurn);
    }

    /// Gives a command that plays the turn on: on the worker, or here.
    fn play(&mut self, kind: CampaignCommandKind) {
        let faction = self.faction;
        self.preview = None;
        if self.worker {
            let mut world = self.world.clone();
            let (tx, rx) = mpsc::channel();
            let on_worker = kind.clone();
            let spawned = std::thread::Builder::new()
                .name("il_campaign".to_string())
                .spawn(move || {
                    let result = play_on(&mut world, faction, on_worker);
                    let _ = tx.send(Played { world, result });
                });
            if spawned.is_ok() {
                self.stage = Stage::Playing(rx);
                return;
            }
        }
        let result = play_on(&mut self.world, faction, kind);
        self.played(result);
    }

    /// The world has played on: the log takes what happened, and the
    /// marches the player's faction saw are shown before the new view.
    fn played(&mut self, result: Result<Vec<CampaignEvent>, Rejection>) {
        self.stage = Stage::Idle;
        let events = match result {
            Ok(events) => events,
            Err(rejection) => {
                let refused = self
                    .line(refusal_key(rejection.reason))
                    .text("reason", rejection.reason.name());
                self.push(refused);
                self.refresh();
                return;
            }
        };
        let steps: Vec<MarchStep> = events
            .iter()
            .filter(|e| il_cli::play_campaign::event_known(&self.world, e, &[self.faction]))
            .filter_map(|e| match e {
                CampaignEvent::ArmyMoved {
                    army,
                    came_from,
                    province,
                } => Some(MarchStep {
                    army: *army,
                    from: *came_from,
                    to: *province,
                }),
                _ => None,
            })
            .collect();
        self.take_events(&events);
        // The turn was played to its end or stops at a battle: either is
        // a moment to come back to.
        self.autosave();
        if steps.is_empty() {
            self.refresh();
            return;
        }
        let step_seconds = MARCH_SECONDS.min(REPLAY_SECONDS / steps.len() as f32);
        self.stage = Stage::Replaying(Box::new(MarchReplay {
            steps,
            at: 0,
            t: 0.0,
            step_seconds,
            next: self.world.view(Viewer::Faction(self.faction)),
        }));
        self.begin_step();
    }

    /// Puts the army of the step being shown on its way: it stands in the
    /// province it goes to and is drawn coming from the one it left. A
    /// step of an army neither view holds is passed over.
    fn begin_step(&mut self) {
        loop {
            let Stage::Replaying(replay) = &mut self.stage else {
                return;
            };
            let Some(step) = replay.steps.get(replay.at).copied() else {
                break;
            };
            let armies = &mut self.view.armies;
            let at = armies.iter().position(|a| a.id == step.army).or_else(|| {
                let army = replay.next.armies.iter().find(|a| a.id == step.army)?;
                let at = armies.partition_point(|a| a.id < army.id);
                armies.insert(at, army.clone());
                Some(at)
            });
            match at {
                Some(at) => {
                    armies[at].province = step.to;
                    return;
                }
                None => replay.at += 1,
            }
        }
        self.end_replay();
    }

    /// The marches are over, or were skipped: the view after the turn.
    pub(crate) fn end_replay(&mut self) {
        self.stage = Stage::Idle;
        self.refresh();
    }

    /// What a frame does of what is under way: the worker's answer, the
    /// next piece of a march, the next ticks of a battle the engine fights.
    pub(crate) fn advance(&mut self, dt: f32) {
        match &mut self.stage {
            Stage::Idle | Stage::Outcome(_) => {}
            Stage::Playing(rx) => match rx.try_recv() {
                Ok(played) => {
                    self.world = played.world;
                    self.played(played.result);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                // The worker is gone without an answer: the world is as
                // it was, and the player may order again.
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.stage = Stage::Idle;
                    self.refresh();
                }
            },
            Stage::Replaying(replay) => {
                replay.t += dt;
                if replay.t >= replay.step_seconds {
                    replay.t = 0.0;
                    replay.at += 1;
                    self.begin_step();
                }
            }
            Stage::Simulating(run) => {
                if let Some(result) = run.advance()
                    && let Stage::Simulating(run) = std::mem::replace(&mut self.stage, Stage::Idle)
                {
                    let answer = CampaignCommandKind::ApplyBattleResult {
                        battle: run.battle,
                        result: Box::new(result.clone()),
                    };
                    self.show(&run.setup, result, answer);
                }
            }
        }
    }

    /// Plays on until the campaign waits for the player: what a frame
    /// does over many, at once. For a caller with no frames.
    pub fn settle(&mut self) {
        while !self.idle() && !matches!(self.stage, Stage::Outcome(_)) {
            if let Stage::Playing(rx) = &self.stage {
                // A worker's answer is waited for.
                if let Ok(played) = rx.recv() {
                    self.world = played.world;
                    self.played(played.result);
                    continue;
                }
            }
            self.advance(MARCH_SECONDS);
        }
    }

    /// The player's answer to the battle that waits (SIM-CAMP-044).
    pub(crate) fn choose(&mut self, choice: BattleChoice) {
        if !self.idle() {
            return;
        }
        let Some(pending) = self.world.pending().cloned() else {
            return;
        };
        if !leads(&self.world, &pending, self.faction) {
            return;
        }
        let province = self.province_key(pending.province);
        match choice {
            BattleChoice::Fight => {
                self.wants_fight = true;
                self.fight_chosen = Some(Instant::now());
            }
            BattleChoice::Formula => {
                let line = self
                    .line("il.campaign.log.formula")
                    .key("province", province);
                self.push(line);
                self.formula(&pending);
            }
            BattleChoice::Simulate => {
                let setup = self.world.battle_setup(&pending);
                match Simulation::new(&setup, self.regs().clone()) {
                    Ok(mut simulation) => {
                        simulation.set_threads(self.threads);
                        let line = self
                            .line("il.campaign.log.simulate")
                            .key("province", province);
                        self.push(line);
                        self.battle_error = None;
                        self.stage = Stage::Simulating(Box::new(SimRun::start(
                            pending.id,
                            setup,
                            simulation,
                            self.worker,
                        )));
                    }
                    Err(e) => self.battle_failed(&e),
                }
            }
        }
    }

    /// The battle could not be opened: said at its choice and in the log.
    pub(crate) fn battle_failed(&mut self, error: &anyhow::Error) {
        let text = format!("{error:#}");
        if let Some(pending) = self.world.pending() {
            let line = self
                .line("il.campaign.log.battle_failed")
                .key("province", self.province_key(pending.province))
                .text("error", &text);
            self.push(line);
        }
        self.battle_error = Some(text);
    }

    /// The formula's result of the waiting battle, shown before it is taken.
    fn formula(&mut self, pending: &PendingBattle) {
        let setup = self.world.battle_setup(pending);
        let answer = CampaignCommandKind::AutoResolve {
            battle: pending.id,
            mode: AutoResolveMode::Statistical,
        };
        let result = il_sim_campaign::statistical(
            &setup,
            self.regs(),
            self.world.seed(),
            pending.id.turn(),
            pending.id.index(),
        );
        match result {
            Some(result) => self.show(&setup, result, answer),
            None => self.play(answer),
        }
    }

    /// Shows a result; Continue gives `answer` to the campaign.
    fn show(&mut self, setup: &BattleSetup, result: BattleResult, answer: CampaignCommandKind) {
        let regs = self.regs();
        let factions: Vec<_> = setup
            .sides
            .iter()
            .map(|s| {
                regs.factions.lookup(&s.faction).map(|h| {
                    let f = regs.factions.get(h);
                    [f.colour_primary.0, f.colour_secondary.0]
                })
            })
            .collect();
        let colours = il_render::SideColours::from_factions(&factions);
        let sides = crate::battle_ui::result_rows(regs, Some(setup), &colours, &result);
        self.battle_error = None;
        self.stage = Stage::Outcome(Box::new(Outcome {
            result,
            sides,
            answer,
        }));
    }

    /// Continue on a shown result: the campaign takes it and plays on.
    pub(crate) fn continue_outcome(&mut self) {
        if let Stage::Outcome(outcome) = std::mem::replace(&mut self.stage, Stage::Idle) {
            self.play(outcome.answer);
        }
    }

    /// The player stops waiting for the battle the engine fights: the
    /// formula's result in its place (decision of 2026-12-17).
    pub(crate) fn stop_waiting(&mut self) {
        let Stage::Simulating(run) = std::mem::replace(&mut self.stage, Stage::Idle) else {
            return;
        };
        run.stop();
        let Some(pending) = self.world.pending().cloned() else {
            return;
        };
        let line = self
            .line("il.campaign.log.stopped_waiting")
            .key("province", self.province_key(pending.province));
        self.push(line);
        self.formula(&pending);
    }

    /// Opens the waiting battle to be fought in the application: the
    /// player commands their side, the engine every side nobody plays and
    /// the players of `also_engine` (`--ai`).
    pub fn open_battle(
        &mut self,
        threads: usize,
        also_engine: &[PlayerId],
    ) -> anyhow::Result<(BattleSession, BattleId)> {
        let pending = self
            .world
            .pending()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no battle waits for an answer"))?;
        let fought = il_cli::play_campaign::fought_battle(&self.world, &pending)?;
        let attacking = self
            .world
            .army(pending.attacker)
            .is_some_and(|a| a.faction == self.faction);
        let local = fought.players[usize::from(!attacking)];
        let mut world = fought.world;
        world.set_threads(threads.max(1));
        let mut engine = fought.engine;
        engine.extend(
            also_engine
                .iter()
                .copied()
                .filter(|p| fought.players.contains(p)),
        );
        engine.sort_unstable();
        engine.dedup();
        let line = self
            .line("il.campaign.log.fight")
            .key("province", self.province_key(pending.province));
        self.push(line);
        self.battle_error = None;
        let session = BattleSession::new(world, local, ScriptedCommands::default(), engine)
            .with_stem(il_cli::play_campaign::battle_stem(&pending));
        Ok((session, pending.id))
    }

    /// The battle fought in the application is over: the campaign takes
    /// its result and the turn goes on from where it stopped.
    pub fn fought(&mut self, battle: BattleId, result: BattleResult) {
        self.play(CampaignCommandKind::ApplyBattleResult {
            battle,
            result: Box::new(result),
        });
    }

    /// Sends the army to `to` by the cheapest way, or halts it there.
    pub(crate) fn march(&mut self, army: ArmyId, to: ProvinceId) {
        let Some(path) = self.world.route(army, to) else {
            let line = self
                .line("il.campaign.log.no_way")
                .text("army", army.0)
                .key("province", self.province_key(to));
            self.push(line);
            return;
        };
        if path.is_empty() {
            let line = self.line("il.campaign.log.halt").text("army", army.0);
            self.order(CampaignCommandKind::MoveArmy { army, path }, line);
            return;
        }
        let turns = self
            .world
            .army(army)
            .map_or(0, |a| self.world.march(a, &path).turns);
        let line = self
            .line("il.campaign.log.move_army")
            .text("army", army.0)
            .key("province", self.province_key(to))
            .text("turns", turns);
        self.order(CampaignCommandKind::MoveArmy { army, path }, line);
    }

    /// Closes the screen over the map, and the question it may have up.
    pub(crate) fn close_screen(&mut self) {
        self.screen = None;
        self.affairs.switch_to = None;
    }

    /// A click on a panel.
    pub(crate) fn act(&mut self, action: CampaignAction) {
        let regs = self.regs().clone();
        match action {
            CampaignAction::EndTurn => self.end_turn(),
            CampaignAction::Open(screen) => {
                let open = (self.screen != Some(screen)).then_some(screen);
                self.close_screen();
                self.screen = open;
            }
            CampaignAction::CloseScreen => self.close_screen(),
            CampaignAction::CloseReport => self.report = None,
            CampaignAction::Research { tech } => {
                let Some(handle) = regs.technologies.lookup(&tech) else {
                    return;
                };
                let line = self
                    .line("il.campaign.log.research")
                    .key("tech", regs.technologies.get(handle).name_key.clone());
                self.order(CampaignCommandKind::Research { tech: handle }, line);
            }
            CampaignAction::Diplomacy {
                target,
                action,
                gold,
            } => {
                let key = if gold == 0 {
                    "il.campaign.log.diplomacy"
                } else {
                    "il.campaign.log.diplomacy_gold"
                };
                let line = self
                    .line(key)
                    .key("action", diplomacy_key(action))
                    .key("faction", self.faction_key(target))
                    .text("gold", gold);
                let kind = CampaignCommandKind::Diplomacy {
                    target,
                    action,
                    gold,
                };
                if self.order(kind, line) {
                    self.affairs.gold.remove(&target);
                }
            }
            CampaignAction::Withdraw { target } => {
                let line = self
                    .line("il.campaign.log.withdraw")
                    .key("faction", self.faction_key(target));
                self.order(CampaignCommandKind::WithdrawDiplomacy { target }, line);
            }
            CampaignAction::SetTax { province, level } => {
                let line = self
                    .line("il.campaign.log.set_tax")
                    .key("province", self.province_key(province))
                    .key("level", tax_key(level));
                self.order(CampaignCommandKind::SetTax { province, level }, line);
            }
            CampaignAction::Build { province, building } => {
                let Some(handle) = regs.buildings.lookup(&building) else {
                    return;
                };
                let line = self
                    .line("il.campaign.log.build")
                    .key("building", building_name_key(&regs, &building))
                    .key("province", self.province_key(province));
                self.order(
                    CampaignCommandKind::Build {
                        province,
                        building: handle,
                    },
                    line,
                );
            }
            CampaignAction::CancelBuild { province } => {
                let line = self
                    .line("il.campaign.log.cancel_build")
                    .key("province", self.province_key(province));
                self.order(CampaignCommandKind::CancelBuild { province }, line);
            }
            CampaignAction::Recruit { province, unit } => {
                let Some(handle) = regs.units.lookup(&unit) else {
                    return;
                };
                let line = self
                    .line("il.campaign.log.recruit")
                    .key("unit", unit_name_key(&regs, &unit))
                    .key("province", self.province_key(province));
                self.order(
                    CampaignCommandKind::Recruit {
                        province,
                        unit: handle,
                    },
                    line,
                );
            }
            CampaignAction::CancelRecruit { province, index } => {
                let line = self
                    .line("il.campaign.log.cancel_recruit")
                    .key("province", self.province_key(province));
                self.order(CampaignCommandKind::CancelRecruit { province, index }, line);
            }
            CampaignAction::SelectArmy(army) => self.select_army(army),
            CampaignAction::Merge { into, from } => {
                let line = self
                    .line("il.campaign.log.merge")
                    .text("into", into.0)
                    .text("from", from.0);
                self.order(CampaignCommandKind::MergeArmies { into, from }, line);
            }
            CampaignAction::ToggleSplit(regiment) => {
                if !self.split.remove(&regiment) {
                    self.split.insert(regiment);
                }
            }
            CampaignAction::Split { army } => {
                let regiments: Vec<u32> = self.split.iter().copied().collect();
                let line = self
                    .line("il.campaign.log.split")
                    .text("army", army.0)
                    .text("regiments", regiments.len());
                if self.order(CampaignCommandKind::SplitArmy { army, regiments }, line) {
                    self.split.clear();
                }
            }
            CampaignAction::Disband { army, regiment } => {
                let unit = self
                    .view
                    .armies
                    .iter()
                    .find(|a| a.id == army)
                    .and_then(|a| a.regiments.iter().find(|r| r.id == regiment))
                    .map(|r| unit_name_key(&regs, &r.unit).to_string())
                    .unwrap_or_else(|| "il.campaign.unknown".to_string());
                let line = self
                    .line("il.campaign.log.disband")
                    .key("unit", unit)
                    .text("army", army.0);
                self.order(
                    CampaignCommandKind::DisbandRegiment { army, regiment },
                    line,
                );
            }
            CampaignAction::Halt { army } => {
                let line = self.line("il.campaign.log.halt").text("army", army.0);
                self.order(
                    CampaignCommandKind::MoveArmy {
                        army,
                        path: Vec::new(),
                    },
                    line,
                );
            }
        }
    }

    /// Builds the frame's snapshot and where each banner stands.
    fn snap(&mut self, camera: &Camera, screen: Vec2) {
        build_campaign_snapshot(
            &CampaignSnapshotInput {
                view: &self.view,
                map: self.world.map(),
                regs: self.world.regs(),
                hover: self.hover,
                select: self.province,
                selected_army: self.army,
            },
            &mut self.snapshot,
        );
        // The army whose step is being shown is on its way.
        if let Stage::Replaying(replay) = &self.stage
            && let Some(step) = replay.steps.get(replay.at)
            && let Some(army) = self.snapshot.armies.iter_mut().find(|a| a.id == step.army)
        {
            let done = (replay.t / replay.step_seconds).clamp(0.0, 1.0);
            army.marching = Some((step.from, (done * 255.0) as u8));
        }
        self.markers.clear();
        self.markers.extend(
            self.snapshot
                .armies
                .iter()
                .map(|a| (a.id, army_marker(&self.mesh, camera, screen, a))),
        );
    }

    /// What the pointer at `cursor` is on.
    pub(crate) fn pick(&self, cursor: Vec2, camera: &Camera, screen: Vec2) -> Option<CampaignPick> {
        pick_campaign(
            self.world.map(),
            camera.screen_to_world(cursor, screen),
            &self.markers,
            ARMY_HALF,
            cursor,
        )
    }

    /// The pointer's and the keys' part of a frame. `pointer` is the
    /// pointer's place when it is over the map and not over a panel.
    fn input(
        &mut self,
        input: &il_ui::InputState,
        bindings: &il_ui::Bindings,
        pointer: Option<Vec2>,
        camera: &mut Camera,
        screen: Vec2,
    ) {
        self.snap(camera, screen);
        let at = |cursor: Vec2| camera.screen_to_world(cursor, screen);
        // A click or the turn's key passes over the marches being shown.
        if matches!(self.stage, Stage::Replaying(_)) {
            let click = matches!(
                input.gesture(bindings, Action::Select),
                Some(Gesture::Click { .. })
            );
            if (click && pointer.is_some()) || input.pressed(bindings, Action::EndTurn) {
                self.end_replay();
            }
        }
        // While something is under way or a screen waits, the map takes
        // no order and no selection, and none of the campaign's own
        // screens stands over it.
        if !self.idle() || self.dialog() != Dialog::None {
            self.close_screen();
            self.hover = None;
            self.preview = None;
            return;
        }
        for (key, screen) in [
            (Action::CampaignDiplomacy, CampaignScreen::Diplomacy),
            (Action::CampaignResearch, CampaignScreen::Research),
            (Action::CampaignOverview, CampaignScreen::Overview),
        ] {
            if input.pressed(bindings, key) {
                self.act(CampaignAction::Open(screen));
            }
        }
        // An open screen has the pointer and the keys.
        if self.screen.is_some() {
            self.hover = None;
            self.preview = None;
            return;
        }
        self.hover = pointer.and_then(|c| pick_province(self.world.map(), at(c)));
        if let Some(Gesture::Click { pos, .. }) = input.gesture(bindings, Action::Select) {
            match self.pick(pos, camera, screen) {
                Some(CampaignPick::Army(army)) => self.select_army(army),
                Some(CampaignPick::Province(province)) => self.select_province(Some(province)),
                None => self.select_province(None),
            }
        }
        let own = self.army.filter(|id| {
            self.view
                .armies
                .iter()
                .any(|a| a.id == *id && a.own.is_some())
        });
        if let Some(Gesture::Click { pos, .. }) = input.gesture(bindings, Action::OrderMove)
            && let Some(army) = own
            && self.may_order()
            && let Some(to) = pick_province(self.world.map(), at(pos))
        {
            self.march(army, to);
        }
        if input.pressed(bindings, Action::NextArmy) {
            let armies = self.own_armies();
            let next = match self.army.and_then(|a| armies.iter().position(|x| *x == a)) {
                Some(i) => armies.get((i + 1) % armies.len().max(1)),
                None => armies.first(),
            };
            if let Some(next) = next.copied() {
                self.select_army(next);
                if let Some(shape) = self
                    .province
                    .and_then(|p| self.mesh.provinces.get(usize::from(p.0)))
                {
                    camera.center = shape.settlement;
                }
            }
        }
        if input.pressed(bindings, Action::EndTurn) {
            self.end_turn();
        }
        if self.debug_view && input.pressed(bindings, Action::DebugAi) {
            self.show_ai = !self.show_ai;
            self.refresh();
        }
        // The way the selected army would take to the province under the
        // pointer.
        self.preview = None;
        if let (Some(army), Some(to)) = (own, self.hover)
            && self.may_order()
            && let Some(a) = self.world.army(army)
            && a.province != to
            && let Some(path) = self.world.route(army, to)
        {
            let march = self.world.march(a, &path);
            self.preview = Some(Preview {
                army,
                path,
                reach: march.reach,
                turns: march.turns,
            });
        }
    }

    /// The frame's scenes: the map, its banners, the selected army's way
    /// and the way under the pointer, and the provinces' names.
    fn scene(&mut self, camera: &Camera, screen: Vec2) {
        self.snap(camera, screen);
        campaign_scene(
            &self.snapshot,
            &self.mesh,
            camera,
            screen,
            &mut self.fills,
            &mut self.overlay,
        );
        if self.idle()
            && let Some(army) = self
                .army
                .and_then(|id| self.view.armies.iter().find(|a| a.id == id))
            && let Some(own) = &army.own
        {
            march_scene(
                &self.mesh,
                camera,
                screen,
                army.province,
                &own.path,
                own.reach,
                &mut self.overlay,
            );
        }
        if let Some(preview) = &self.preview
            && let Some(army) = self.world.army(preview.army)
        {
            march_scene(
                &self.mesh,
                camera,
                screen,
                army.province,
                &preview.path,
                preview.reach,
                &mut self.overlay,
            );
        }
        self.labels = province_labels(
            self.world.map(),
            |p| camera.world_to_screen(p, 0.0, screen),
            screen,
            settlement_half(3) + 5.0,
        );
    }

    /// Where the pointer reaches a province: a point of it on the screen
    /// that is on no army's banner. A script's click goes there.
    pub(crate) fn province_point(
        &self,
        province: ProvinceId,
        camera: &Camera,
        screen: Vec2,
        free: impl Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        let shape = self.mesh.provinces.get(usize::from(province.0))?;
        let corners = |t: &[u32; 3]| {
            (shape.points[t[0] as usize]
                + shape.points[t[1] as usize]
                + shape.points[t[2] as usize])
                / 3.0
        };
        std::iter::once(shape.inside)
            .chain(shape.triangles.iter().map(corners))
            .map(|p| camera.world_to_screen(p, 0.0, screen))
            .find(|at| {
                at.x >= 0.0
                    && at.y >= 0.0
                    && at.x < screen.x
                    && at.y < screen.y
                    && self.pick(*at, camera, screen) == Some(CampaignPick::Province(province))
                    && free(*at)
            })
    }
}

impl App {
    /// The campaign's part of a frame before the panels: what is under
    /// way, the pointer and the keys, then the map's scenes.
    pub(crate) fn campaign_frame(&mut self, dt: f32, screen: Vec2) {
        // A settings screen capturing a chord owns the keys (T2-091).
        let capturing = self.capturing_chord();
        if capturing {
            self.capture_chord();
        } else if self.input.pressed(&self.bindings, Action::PauseMenu)
            && self.battle_ui.settings.is_none()
        {
            if self.battle_ui.save_as.is_some() || self.battle_ui.load_list.is_some() {
                // T5-041: Escape first closes the save dialog or the list.
                self.battle_ui.save_as = None;
                self.battle_ui.load_list = None;
            } else if let AppState::Campaign(session) = &mut self.state
                && session.screen.is_some()
                && !self.battle_ui.pause_open
            {
                // T5-053: then the campaign's own screen.
                session.close_screen();
            } else {
                self.battle_ui.pause_open = !self.battle_ui.pause_open;
            }
        }
        let menu = capturing
            || self.battle_ui.pause_open
            || self.battle_ui.settings.is_some()
            || self.battle_ui.save_as.is_some()
            || self.battle_ui.load_list.is_some();
        // T5-041: the campaign's quick slot.
        if !menu {
            let quick = self
                .launch
                .saves_dir
                .join(crate::campaign_saves::CAMPAIGN_QUICK);
            if self.input.pressed(&self.bindings, Action::QuickSave) {
                self.save_campaign(&quick);
            } else if self.input.pressed(&self.bindings, Action::QuickLoad) {
                self.transition = Some(Transition::LoadSave(quick));
            }
        }
        let mut camera = *self.camera_mut();
        // The pointer over a panel is the panel's.
        let pointer = self
            .input
            .cursor()
            .filter(|_| !self.ui.as_ref().is_some_and(UiContext::wants_pointer));
        let AppState::Campaign(session) = &mut self.state else {
            return;
        };
        session.advance(dt);
        if menu {
            session.hover = None;
            session.preview = None;
        } else {
            session.input(&self.input, &self.bindings, pointer, &mut camera, screen);
        }
        session.scene(&camera, screen);
        // T5-054: the loading screen is drawn in this frame, and the
        // battle is built once it has been.
        if std::mem::take(&mut session.wants_fight) {
            let model = session.loading_model();
            let since = session.fight_chosen.take();
            self.begin_loading(model, Transition::FightCampaignBattle, since);
        }
        self.camera = Some(camera);
    }

    /// The campaign's panels and the screen that waits for the player;
    /// the clicks on them are applied after the frame was drawn.
    pub(crate) fn campaign_panels(
        &mut self,
        ui: &mut UiContext,
        window: Option<&Window>,
    ) -> UiOutput {
        let camera = self.camera;
        let screen = self.screen();
        let pause_open = self.battle_ui.pause_open;
        let mut settings = self.battle_ui.settings.take();
        let mut pause_click = None;
        let mut settings_click: Option<SettingsAction> = None;
        let mut end_click = None;
        // T5-041: the save dialog and the load list.
        let save_name = self.save_name_state();
        let mut save_as = self.battle_ui.save_as.take();
        let load_list = self.battle_ui.load_list.take();
        let mut saves_click = (None, None);
        let AppState::Campaign(session) = &mut self.state else {
            self.battle_ui.settings = settings;
            return ui.run(window, |_| {});
        };
        let can_save = session.can_save();
        let regs = session.world.regs().clone();
        let l = &regs.locale;
        let dialog = session.dialog();
        let loading = self.loading.as_ref().map(|l| l.model.clone());
        let open = session
            .screen
            .filter(|_| dialog == Dialog::None && session.idle());
        let mut affairs = std::mem::take(&mut session.affairs);
        let mut actions: Vec<CampaignAction> = Vec::new();
        let mut choice = None;
        let mut stop = false;
        let mut result_click = None;
        let out = {
            let model = CampaignModel {
                view: &session.view,
                map: session.world.map(),
                regs: &regs,
                province: session.province,
                army: session.army,
                split: &session.split,
                log: &session.log,
                busy: !session.idle() || dialog != Dialog::None,
                marching: matches!(session.stage, Stage::Replaying(_)),
                report: dialog == Dialog::Report,
            };
            // Where the way under the pointer ends, and how long it takes.
            let march = session.preview.as_ref().and_then(|p| {
                let end = p.path.last()?;
                let at = session.mesh.provinces.get(usize::from(end.0))?.settlement;
                Some((camera?.world_to_screen(at, 0.0, screen), p.turns))
            });
            let labels = &session.labels;
            let debug = session.debug.as_ref().filter(|_| session.show_ai);
            let name = |f| l.get(faction_name_key(&session.view, &regs, f)).to_string();
            let me = name(session.faction);
            let date = session.date_text();
            let fallen_to = session.fallen_to.map(name);
            let winner = session.view.winner;
            let winner_name = winner.map(name).unwrap_or_default();
            // A battle the engine fights: each side's name and its soldiers.
            let fighting: Vec<(String, u32)> = match &session.stage {
                Stage::Simulating(run) => run
                    .setup
                    .sides
                    .iter()
                    .zip(&run.standing)
                    .map(|(side, standing)| {
                        let key = regs
                            .factions
                            .lookup(&side.faction)
                            .map_or("il.campaign.unknown", |h| {
                                regs.factions.get(h).name_key.as_str()
                            });
                        (l.get(key).to_string(), *standing)
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let stage = &session.stage;
            let pending = session.view.pending_battle.as_ref();
            let battle_error = session.battle_error.as_deref();
            let report = session.report.as_ref();
            let turns = session.view.turn.0;
            let peak = session.peak_provinces;
            let faction = session.faction;
            ui.run(window, |ctx| {
                map_labels(ctx, &regs.locale, labels);
                if let Some((at, turns)) = march {
                    march_label(ctx, &regs.locale, turns, at);
                }
                actions.extend(campaign_top_bar(ctx, &model));
                actions.extend(province_panel(ctx, &model));
                actions.extend(army_panel(ctx, &model));
                actions.extend(end_turn_panel(ctx, &model));
                turn_log(ctx, &model);
                if let Some(debug) = debug {
                    campaign_ai_overlay(ctx, debug, &regs);
                }
                actions.extend(match open {
                    Some(CampaignScreen::Diplomacy) => diplomacy_screen(ctx, &model, &mut affairs),
                    Some(CampaignScreen::Research) => research_screen(ctx, &model, &mut affairs),
                    Some(CampaignScreen::Overview) => overview_screen(ctx, &model),
                    None => None,
                });
                if let Some(loading) = &loading {
                    il_ui::loading_screen(ctx, loading, l);
                }
                match (dialog, stage) {
                    // What is about to be left takes no more clicks.
                    _ if loading.is_some() => {}
                    (Dialog::Report, _) => {
                        if let Some(report) = report {
                            actions.extend(il_ui::turn_report(ctx, &model, report, &date));
                        }
                    }
                    (Dialog::Choice, _) => {
                        if let Some(battle) = pending {
                            choice = battle_choice(
                                ctx,
                                &BattleChoiceModel {
                                    view: model.view,
                                    map: model.map,
                                    regs: &regs,
                                    battle,
                                    error: battle_error,
                                },
                            );
                        }
                    }
                    (Dialog::Simulating, Stage::Simulating(run)) => {
                        stop = simulating(
                            ctx,
                            &SimulatingModel {
                                tick: run.tick,
                                max_ticks: run.max_ticks,
                                sides: &fighting,
                                locale: l,
                            },
                        );
                    }
                    (Dialog::Outcome, Stage::Outcome(outcome)) => {
                        result_click = result_screen(
                            ctx,
                            &ResultScreenModel {
                                winner: outcome.result.winner,
                                duration: il_ui::clock(Tick(outcome.result.duration_ticks)),
                                sides: &outcome.sides,
                                replay_path: None,
                                can_rematch: false,
                                continues: true,
                                locale: l,
                            },
                        );
                    }
                    (Dialog::Defeat, _) => {
                        end_click = defeat_screen(
                            ctx,
                            &DefeatModel {
                                faction: &me,
                                date: &date,
                                by: fallen_to.as_deref(),
                                turns,
                                peak_provinces: peak,
                                can_load: true,
                                locale: l,
                            },
                        );
                    }
                    (Dialog::Victory, _) => {
                        end_click = victory_screen(
                            ctx,
                            &VictoryModel {
                                winner: &winner_name,
                                yours: winner == Some(faction),
                                date: &date,
                                turns,
                                locale: l,
                            },
                        );
                    }
                    _ => {}
                }
                if save_as.is_some() || load_list.is_some() {
                    saves_click = crate::campaign_saves::overlays(
                        ctx,
                        &mut save_as,
                        save_name,
                        load_list.as_deref(),
                        l,
                    );
                } else if pause_open {
                    pause_click = pause_menu(
                        ctx,
                        &PauseModel {
                            battle: false,
                            can_surrender: false,
                            has_settings: true,
                            saves: true,
                            can_save,
                            locale: l,
                        },
                    );
                }
                if let Some(state) = settings.as_mut() {
                    settings_click = il_ui::settings_screen(ctx, state, l, true);
                }
            })
        };
        session.affairs = affairs;
        for action in actions {
            session.act(action);
        }
        if let Some(choice) = choice {
            session.choose(choice);
        }
        if stop {
            session.stop_waiting();
        }
        if result_click == Some(ResultAction::Continue) {
            session.continue_outcome();
        }
        self.battle_ui.save_as = save_as;
        self.battle_ui.load_list = load_list;
        match end_click {
            Some(EndAction::PlayOn) => session.victory_seen = true,
            Some(EndAction::Menu) => self.transition = Some(Transition::QuitToMenu),
            Some(EndAction::Load) => self.open_load_list(),
            None => {}
        }
        self.saves_clicks(saves_click.0, saves_click.1);
        match pause_click {
            Some(PauseAction::Save) => self.open_save_dialog(),
            Some(PauseAction::Load) => self.open_load_list(),
            Some(PauseAction::Resume) => self.battle_ui.pause_open = false,
            Some(PauseAction::Settings) => {
                settings = Some(Box::new(il_ui::SettingsState::new(
                    crate::menus::draft_from(&self.launch.settings, &self.regs),
                )));
            }
            Some(PauseAction::Quit) => self.transition = Some(Transition::QuitToMenu),
            Some(PauseAction::Surrender) | None => {}
        }
        if let Some(action) = settings_click
            && let Some(mut state) = settings.take()
            && !self.settings_action(&mut state, action)
        {
            settings = Some(state);
        }
        self.battle_ui.settings = settings;
        out
    }

    /// The window's title over a campaign.
    pub(crate) fn campaign_title(&self) -> Option<String> {
        let AppState::Campaign(session) = &self.state else {
            return None;
        };
        let l = &self.regs.locale;
        let mut title = l.fmt(
            "il.app.campaign_title",
            &[
                ("title", &l.get("il.app.title") as &dyn Display),
                (
                    "faction",
                    &l.get(faction_name_key(&session.view, &self.regs, session.faction)),
                ),
                ("turn", &(session.turn() + 1)),
            ],
        );
        if session.debug_view {
            title.push_str(" — ");
            title.push_str(l.get("il.campaign.ai.not_fair"));
        }
        Some(title)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_core::Turn;
    use il_sim_campaign::Relation;
    use std::path::Path;

    fn regs() -> Arc<Registries> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
        Arc::new(il_data::load_roots(&[root]).unwrap_or_else(|d| panic!("{d}")))
    }

    fn session() -> CampaignSession {
        CampaignSession::start(
            regs(),
            &ContentId::new("rome:mediterranean").unwrap(),
            &ContentId::new("rome:rome").unwrap(),
            1,
            false,
        )
        .expect("the flagship's campaign starts")
    }

    fn has(session: &CampaignSession, key: &str) -> bool {
        session.log.iter().any(|l| l.key == key)
    }

    /// A campaign opens on the player's first army with orders to give,
    /// and every order a panel can give is taken and written to the log.
    #[test]
    fn a_turn_of_orders_is_taken_and_logged() {
        let mut s = session();
        assert!(s.may_order());
        let army = s.army.expect("the first army is selected");
        let home = s.province.expect("and its province");
        assert!(has(&s, "il.campaign.log.turn_started"));
        let own = s.view.provinces[usize::from(home.0)]
            .own
            .clone()
            .expect("the capital is the player's");

        s.act(CampaignAction::SetTax {
            province: home,
            level: 2,
        });
        assert!(has(&s, "il.campaign.log.set_tax"));
        let treasury = |s: &CampaignSession| {
            s.view.factions[usize::from(s.faction.0)]
                .own
                .as_ref()
                .unwrap()
                .treasury
        };
        let before = treasury(&s);
        let building = own.buildable.first().expect("something to build").clone();
        s.act(CampaignAction::Build {
            province: home,
            building,
        });
        assert!(has(&s, "il.campaign.log.build"));
        assert!(treasury(&s) < before, "the building is paid when ordered");
        s.act(CampaignAction::CancelBuild { province: home });
        assert!(has(&s, "il.campaign.log.cancel_build"));
        assert_eq!(treasury(&s), before, "and paid back when called off");
        let unit = own
            .recruit_pool
            .first()
            .expect("something to recruit")
            .clone();
        s.act(CampaignAction::Recruit {
            province: home,
            unit,
        });
        assert!(has(&s, "il.campaign.log.recruit"));

        // A march to a neighbour, then the turn.
        let to = ProvinceId(s.world.map().provinces[usize::from(home.0)].neighbours[0].to);
        s.march(army, to);
        assert!(has(&s, "il.campaign.log.move_army"), "{:?}", s.log.last());
        let path = s
            .view
            .armies
            .iter()
            .find(|a| a.id == army)
            .and_then(|a| a.own.as_ref())
            .map(|o| o.path.clone())
            .unwrap();
        assert_eq!(path.last(), Some(&to));
        s.march(army, home);
        assert!(has(&s, "il.campaign.log.halt"));
        s.march(army, to);

        s.act(CampaignAction::EndTurn);
        // The army's march is shown before the next turn's orders.
        assert!(matches!(s.stage, Stage::Replaying(_)));
        assert!(!s.may_order());
        s.settle();
        assert_eq!(s.turn(), 1);
        assert_eq!(s.hashes.len(), 1);
        assert!(s.may_order(), "the next turn waits for the player");
        assert!(has(&s, "il.campaign.log.end_turn"));
        assert!(!has(&s, "il.campaign.refused.other"), "{:?}", s.log);
    }

    /// Sends Rome's army at Samnium, which the rebels hold, and ends
    /// turns until the battle's choice is up.
    fn to_the_battle(s: &mut CampaignSession) -> ProvinceId {
        let army = s.army.expect("the first army is selected");
        let samnium = s.world.province_of("samnium").expect("the province");
        s.march(army, samnium);
        for _ in 0..4 {
            s.act(CampaignAction::EndTurn);
            s.settle();
            if s.dialog() == Dialog::Choice {
                return samnium;
            }
        }
        panic!("no battle after four turns: {:?}", s.log);
    }

    fn army_in(s: &CampaignSession, province: ProvinceId) -> bool {
        s.view
            .armies
            .iter()
            .any(|a| a.faction == s.faction && a.province == province)
    }

    /// T5-052's in-process drive: a new campaign, a march into a hostile
    /// province, the battle fought with no window, and the campaign going
    /// on with its result.
    #[test]
    fn a_battle_is_fought_and_the_campaign_goes_on() {
        let mut s = session();
        let samnium = to_the_battle(&mut s);
        assert!(!s.may_order(), "the turn waits for the battle");
        let battle = s
            .view
            .pending_battle
            .clone()
            .expect("the battle is the player's to see");
        assert_eq!(battle.province, samnium);
        assert_eq!(battle.attacker, s.faction);
        assert!(!battle.defenders.is_empty() && !battle.attackers.is_empty());
        let hash = s.hash();

        // Fight: the application opens the battle, the player the attacker;
        // here the engine commands that side too.
        s.choose(BattleChoice::Fight);
        assert!(std::mem::take(&mut s.wants_fight));
        assert_eq!(s.hash(), hash, "the choice alone changes nothing");
        let (mut fight, id) = s.open_battle(1, &[PlayerId(0)]).expect("the battle opens");
        assert_eq!(id, battle.id);
        assert_eq!(fight.local_player(), PlayerId(0));
        assert!(has(&s, "il.campaign.log.fight"));
        let limit = il_cli::autoresolve::default_max_ticks(&fight.world);
        fight.step_headless_to(Tick(limit));
        let result = fight.world.result();
        assert!(
            result
                .sides
                .iter()
                .any(|side| side.regiments.iter().any(|r| r.killed > 0 || r.fled > 0)),
            "somebody fell or fled"
        );

        // Continue: the campaign takes the result and plays the turn on.
        s.fought(id, result.clone());
        s.settle();
        assert_ne!(s.hash(), hash);
        assert!(s.view.pending_battle.is_none());
        assert!(
            has(&s, "il.campaign.log.battle_won") || has(&s, "il.campaign.log.battle_drawn"),
            "{:?}",
            s.log
        );
        // The map shows the outcome: the province taken with the army in
        // it, or the army not there.
        let owner = s.view.provinces[usize::from(samnium.0)].owner;
        if result.winner == Some(0) {
            assert_eq!(owner, s.faction, "the attacker won and holds the province");
            assert!(army_in(&s, samnium));
            assert!(has(&s, "il.campaign.log.province_captured"));
        } else {
            assert_ne!(owner, s.faction);
            assert!(!army_in(&s, samnium), "a beaten attacker does not stay");
        }
        assert!(!has(&s, "il.campaign.refused.other"), "{:?}", s.log);
    }

    /// A folder of one test's own under the system's temporary one, empty.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("il_app_campaign_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The campaign at Samnium's battle, the battle opened and stepped to
    /// `tick`, and the campaign's save with that battle in it at `file`.
    fn saved_in_the_battle(file: &Path, tick: u32) -> (CampaignSession, BattleSession, BattleId) {
        let mut s = session();
        to_the_battle(&mut s);
        let (mut fight, id) = s.open_battle(1, &[]).expect("the battle opens");
        // The player deploys as the armies stand: the fight begins.
        fight.queue(il_sim_battle::CommandKind::ConfirmDeployment);
        fight.step_headless_to(Tick(tick));
        assert_eq!(fight.world.tick(), Tick(tick));
        assert_eq!(fight.world.phase(), il_sim_battle::BattlePhase::Battle);
        let save = fight.file_save().expect("a battle with a setup");
        let battle = il_save::CampaignBattle {
            save,
            faction: s.faction,
        };
        crate::campaign_saves::write(file, s.world(), Some(battle)).expect("the save is written");
        (s, fight, id)
    }

    /// T5-041's Done when and Phase 5's exit criterion 2: a campaign saved
    /// at tick 400 of a battle and loaded on content read anew goes on to
    /// the battle's hashes up to tick 800, and after the battle's result
    /// to the campaign's hash, of the run that was never interrupted.
    #[test]
    fn a_campaign_saved_inside_a_battle_loads_and_goes_on_to_the_same_hashes() {
        let dir = scratch("mid_battle");
        let file = dir.join(crate::campaign_saves::CAMPAIGN_QUICK);
        let (mut s, mut fight, id) = saved_in_the_battle(&file, 400);
        let header = il_save::read_header(&file).unwrap();
        assert_eq!(header.kind, il_save::SaveKind::Campaign);
        assert_eq!((header.turn, header.tick), (Some(s.view.turn.0), Some(400)));

        // To tick 800, where the player gives the battle up; then the
        // campaign takes its result.
        let finish = |s: &mut CampaignSession, fight: &mut BattleSession, id: BattleId| {
            fight.step_headless_to(Tick(800));
            assert_eq!(fight.world.tick(), Tick(800), "the battle lasts that long");
            let hashes = fight.hashes().to_vec();
            fight.queue(il_sim_battle::CommandKind::Surrender);
            let limit = il_cli::autoresolve::default_max_ticks(&fight.world);
            fight.step_headless_to(Tick(limit));
            assert_eq!(fight.world.phase(), il_sim_battle::BattlePhase::Ended);
            let result = fight.world.result().clone();
            s.fought(id, result.clone());
            s.settle();
            (hashes, result, s.hash())
        };
        let (hashes, result, after) = finish(&mut s, &mut fight, id);
        assert_eq!(hashes.len(), 800, "a hash a tick");
        assert_eq!(result.winner, Some(1), "the attacker gave up");

        // A session that knows nothing of the first: the content read
        // again, the save opened.
        let loaded = crate::campaign_saves::load(&file, &regs(), 1, false).expect("the save loads");
        let mut s2 = *loaded.session;
        let (mut fight2, id2) = loaded.battle.expect("the battle is in the save");
        assert_eq!(id2, id);
        assert_eq!(fight2.world.tick(), Tick(400));
        assert_eq!(fight2.local_player(), fight.local_player());
        assert_eq!(s2.faction, s.faction);
        assert!(has(&s2, "il.campaign.log.loaded"));
        assert!(!has(&s2, "il.campaign.log.load_warning"), "{:?}", s2.log);
        assert_eq!(
            s2.dialog(),
            Dialog::Choice,
            "its campaign waits for the battle"
        );
        let (hashes2, result2, after2) = finish(&mut s2, &mut fight2, id2);
        assert_eq!(hashes2[..400], hashes[..400], "the hashes the save carried");
        assert_eq!(
            hashes2[400..],
            hashes[400..],
            "the battle goes on as it would have"
        );
        assert_eq!(result2, result);
        assert_eq!(after2, after, "and so does the campaign");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An autosave is taken when a turn has been played and when the turn
    /// stops at a battle of the player's; three are kept, the newest first.
    #[test]
    fn the_autosaves_are_the_last_three() {
        use crate::campaign_saves::{AUTOSAVES, autosave_path};
        let dir = scratch("autosaves");
        let mut s = session();
        s.set_saves(Some(dir.clone()));
        let files = |dir: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert!(files(&dir).is_empty(), "none before a turn is played");
        let mut turns = Vec::new();
        for _ in 0..5 {
            assert!(s.may_order(), "a quiet opening: {:?}", s.log);
            s.act(CampaignAction::EndTurn);
            s.settle();
            turns.push(s.view.turn.0);
        }
        assert_eq!(turns, [1, 2, 3, 4, 5]);
        assert_eq!(
            files(&dir),
            ["autosave_1.ilsv", "autosave_2.ilsv", "autosave_3.ilsv"]
        );
        let turn = |n: u32| il_save::read_header(&autosave_path(&dir, n)).unwrap().turn;
        assert_eq!(
            (1..=AUTOSAVES).map(turn).collect::<Vec<_>>(),
            [Some(5), Some(4), Some(3)]
        );
        assert!(!has(&s, "il.campaign.log.autosave_failed"));
        // The newest is the campaign as it stands.
        let loaded = crate::campaign_saves::load(&autosave_path(&dir, 1), &regs(), 1, false)
            .expect("the autosave loads");
        assert!(loaded.battle.is_none());
        assert_eq!(loaded.session.hash(), s.hash());
        assert_eq!(loaded.session.dialog(), Dialog::None);

        // A battle of the player's: the autosave is taken before its
        // choice, and loads at it.
        let turn_before = s.view.turn.0;
        to_the_battle(&mut s);
        assert_eq!(files(&dir).len(), 3);
        let loaded = crate::campaign_saves::load(&autosave_path(&dir, 1), &regs(), 1, false)
            .expect("the autosave loads");
        assert!(loaded.battle.is_none());
        assert_eq!(loaded.session.dialog(), Dialog::Choice);
        assert_eq!(loaded.session.hash(), s.hash());
        assert!(loaded.session.view.turn.0 >= turn_before);

        // The quick slot and a named save say so in the log; a turn being
        // played is no moment to save.
        let quick = dir.join(crate::campaign_saves::CAMPAIGN_QUICK);
        s.save_to(&quick);
        assert!(quick.exists() && has(&s, "il.campaign.log.saved"));
        assert_eq!(s.offered_save_name(), "rome_279_bc_summer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The owner's decision 53: under content that has changed a campaign
    /// saved inside a battle loads with its warning, the battle is not
    /// continued, and the player is back at the battle's choice. The load
    /// screen says beforehand that it will warn.
    #[test]
    fn a_save_under_changed_content_loads_at_the_battles_choice_with_its_warning() {
        let dir = scratch("changed_content");
        let file = dir.join("before_the_battle.ilsv");
        let (s, _, _) = saved_in_the_battle(&file, 60);

        let same = regs();
        let listed = crate::menus::save_entries(&dir, &same);
        assert_eq!(listed.len(), 1);
        assert!(listed[0].campaign && listed[0].problem.is_none());
        assert_eq!(listed[0].warning, None);
        assert_eq!(
            (listed[0].turn, listed[0].tick),
            (Some(s.view.turn.0), Some(60))
        );

        // The same game with a mod more.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let changed = il_cli::load_registries_with_mods(
            &root.join("game"),
            &[root.join("tests/mods/campaign_30")],
        )
        .expect("the game with a mod more loads");
        let listed = crate::menus::save_entries(&dir, &changed);
        assert!(listed[0].problem.is_none(), "{:?}", listed[0].problem);
        let warning = listed[0].warning.clone().expect("the list warns");
        assert!(warning.contains("c30"), "{warning}");

        let loaded = crate::campaign_saves::load(&file, &changed, 1, false).expect("it loads");
        assert!(loaded.battle.is_none(), "the battle is not continued");
        let s2 = loaded.session;
        assert_eq!(s2.dialog(), Dialog::Choice, "back at the battle's choice");
        assert_eq!(s2.view.turn, s.view.turn);
        assert!(has(&s2, "il.campaign.log.load_warning"));
        let said: Vec<String> = s2.log.iter().map(|l| l.render(&changed.locale)).collect();
        assert!(said.iter().any(|l| l.contains("not continued")), "{said:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The formula's result is shown before the campaign takes it, and
    /// is what the campaign then holds.
    #[test]
    fn the_formula_is_shown_and_then_taken() {
        let mut s = session();
        let samnium = to_the_battle(&mut s);
        let hash = s.hash();
        s.choose(BattleChoice::Formula);
        assert_eq!(s.dialog(), Dialog::Outcome);
        assert_eq!(s.hash(), hash, "shown, not yet taken");
        let Stage::Outcome(outcome) = &s.stage else {
            unreachable!()
        };
        let winner = outcome.result.winner;
        assert_eq!(outcome.sides.len(), 2);
        s.continue_outcome();
        s.settle();
        // The turn has ended: its report says what became of the province.
        assert_eq!(s.dialog(), Dialog::Report);
        s.act(CampaignAction::CloseReport);
        assert_eq!(s.dialog(), Dialog::None);
        let owner = s.view.provinces[usize::from(samnium.0)].owner;
        assert_eq!(owner == s.faction, winner == Some(0));
        assert!(has(&s, "il.campaign.log.formula"));

        // The same choice in a second campaign of the same seed gives the
        // same campaign: nothing of the screen is in the result.
        let mut again = session();
        to_the_battle(&mut again);
        again.choose(BattleChoice::Formula);
        again.continue_outcome();
        again.settle();
        assert_eq!(again.hash(), s.hash());
    }

    /// The engine fights the battle in pieces with its progress told;
    /// its result is that of the battle simulated whole. Stopping the
    /// wait takes the formula's result instead.
    #[test]
    fn a_simulated_battle_tells_its_progress_and_can_be_left() {
        let mut s = session();
        to_the_battle(&mut s);
        let pending = s.world.pending().cloned().unwrap();
        let setup = s.world.battle_setup(&pending);
        let whole = il_cli::autoresolve::simulate(&setup, s.regs().clone()).unwrap();

        s.choose(BattleChoice::Simulate);
        assert_eq!(s.dialog(), Dialog::Simulating);
        s.advance(0.0);
        let Stage::Simulating(run) = &s.stage else {
            panic!("one frame does not end the battle")
        };
        assert_eq!(run.tick, SIM_TICKS_A_FRAME);
        assert_eq!(run.standing.len(), 2);
        assert!(run.max_ticks > run.tick);
        for _ in 0..200 {
            s.advance(0.0);
            if s.dialog() == Dialog::Outcome {
                break;
            }
        }
        let Stage::Outcome(outcome) = &s.stage else {
            panic!("the battle did not end")
        };
        assert_eq!(outcome.result, whole);
        s.continue_outcome();
        s.settle();
        assert!(has(&s, "il.campaign.log.simulate"));

        // Leaving the wait: the formula's result, as if it had been chosen.
        let mut waiting = session();
        to_the_battle(&mut waiting);
        waiting.choose(BattleChoice::Simulate);
        waiting.advance(0.0);
        waiting.stop_waiting();
        assert_eq!(waiting.dialog(), Dialog::Outcome);
        waiting.continue_outcome();
        waiting.settle();
        assert!(has(&waiting, "il.campaign.log.stopped_waiting"));
        let mut formula = session();
        to_the_battle(&mut formula);
        formula.choose(BattleChoice::Formula);
        formula.continue_outcome();
        formula.settle();
        assert_eq!(waiting.hash(), formula.hash());
    }

    /// A turn played on a worker gives the campaign a turn played in the
    /// frame gives, and its marches are shown either way.
    #[test]
    fn a_turn_on_the_worker_is_the_same_turn() {
        let mut inline = session();
        let mut worker = session();
        worker.set_workers(true, 1);
        for s in [&mut inline, &mut worker] {
            let army = s.army.unwrap();
            let etruria = s.world.province_of("etruria").unwrap();
            s.march(army, etruria);
            s.act(CampaignAction::EndTurn);
        }
        assert!(matches!(worker.stage, Stage::Playing(_)));
        assert!(!worker.may_order());
        inline.settle();
        worker.settle();
        assert_eq!(worker.hash(), inline.hash());
        assert_eq!(worker.turn(), 1);
        assert_eq!(worker.view, inline.view);
        assert_eq!(worker.log.len(), inline.log.len());
    }

    /// The marches of a turn: the army is drawn on its way from the
    /// province it left, and a skip ends the showing with the new view.
    #[test]
    fn a_march_is_shown_step_by_step_and_can_be_skipped() {
        let mut s = session();
        let army = s.army.unwrap();
        let latium = s.province.unwrap();
        let etruria = s.world.province_of("etruria").unwrap();
        s.march(army, etruria);
        s.act(CampaignAction::EndTurn);
        let Stage::Replaying(replay) = &s.stage else {
            panic!("the march is shown")
        };
        assert_eq!(
            replay.steps.first(),
            Some(&MarchStep {
                army,
                from: latium,
                to: etruria
            })
        );
        let screen = Vec2::new(1280.0, 800.0);
        let camera = s.first_camera(screen);
        s.advance(MARCH_SECONDS / 2.0);
        s.snap(&camera, screen);
        let draw = s.snapshot.armies.iter().find(|a| a.id == army).unwrap();
        let (from, done) = draw.marching.expect("the army is on its way");
        assert_eq!((from, draw.province), (latium, etruria));
        assert!((100..160).contains(&done), "half way: {done}");
        // Half way between the two settlements.
        let site = |p: ProvinceId| s.mesh.provinces[usize::from(p.0)].settlement;
        let at = s.markers.iter().find(|(id, _)| *id == army).unwrap().1;
        let a = camera.world_to_screen(site(latium), 0.0, screen);
        let b = camera.world_to_screen(site(etruria), 0.0, screen);
        assert!(
            (at.x - (a.x + b.x) / 2.0).abs() < 40.0,
            "{at:?} between {a:?} and {b:?}"
        );
        // The top bar still shows the turn before; the skip takes the new.
        assert_eq!(s.view.turn.0, 0);
        s.end_replay();
        assert!(s.idle() && s.may_order());
        assert_eq!(s.view.turn.0, 1);
        s.snap(&camera, screen);
        assert!(s.snapshot.armies.iter().all(|a| a.marching.is_none()));
    }

    /// The screen that waits: a fallen faction before anything, a battle
    /// before a victory, and a victory once.
    #[test]
    fn one_screen_waits_at_a_time() {
        let mut s = session();
        assert_eq!(s.dialog(), Dialog::None);
        assert_eq!(s.peak_provinces, 3, "Rome begins with three provinces");
        let other = FactionId(s.faction.0 + 1);
        s.view.winner = Some(other);
        assert_eq!(s.dialog(), Dialog::Victory);
        assert!(s.may_order(), "a campaign that is won goes on");
        s.victory_seen = true;
        assert_eq!(s.dialog(), Dialog::None);
        s.victory_seen = false;
        let me = usize::from(s.faction.0);
        s.view.factions[me].destroyed = true;
        assert_eq!(s.dialog(), Dialog::Defeat);
        // Who took the last province is remembered from the turn's events.
        assert_eq!(s.fallen_to, None);
        s.take_events(&[CampaignEvent::ProvinceCaptured {
            province: ProvinceId(0),
            by: other,
            from: s.faction,
        }]);
        assert_eq!(s.fallen_to, Some(other));
        assert!(s.date_text().contains("280 BC"), "{}", s.date_text());
    }

    /// An order the world refuses is written to the log with its reason
    /// and changes nothing.
    #[test]
    fn a_refused_order_says_why_and_changes_nothing() {
        let mut s = session();
        let home = s.province.unwrap();
        let hash = s.hash();
        let lines = s.log.len();
        s.act(CampaignAction::CancelBuild { province: home });
        assert_eq!(s.hash(), hash);
        assert_eq!(s.log.len(), lines + 1);
        assert_eq!(
            s.log.last().unwrap().key,
            "il.campaign.refused.nothing_to_cancel"
        );
    }

    /// A province's point for a script's click is in the province and on
    /// no banner.
    #[test]
    fn every_province_has_a_point_to_click() {
        let mut s = session();
        let screen = Vec2::new(1280.0, 800.0);
        let camera = s.first_camera(screen);
        s.snap(&camera, screen);
        for i in 0..s.world.map().provinces.len() {
            let p = ProvinceId(i as u16);
            let at = s
                .province_point(p, &camera, screen, |_| true)
                .unwrap_or_else(|| panic!("province {i} has no point"));
            assert_eq!(s.pick(at, &camera, screen), Some(CampaignPick::Province(p)));
        }
    }

    /// T5-053: a screen opens over the map, one at a time, and closes by
    /// its own button, by another's, by its key again and when the turn
    /// ends; what is clicked on one is the faction's order, logged, and a
    /// refusal says why in its own sentence.
    #[test]
    fn the_screens_open_one_at_a_time_and_their_clicks_are_orders() {
        let mut s = session();
        let id = |text: &str| ContentId::new(text).unwrap();
        let persia = s.world.faction_of(&id("persia:persia")).unwrap();
        let ordered = |s: &CampaignSession| s.me().and_then(|f| f.own.clone()).unwrap().ordered;

        s.act(CampaignAction::Open(CampaignScreen::Diplomacy));
        assert_eq!(s.screen, Some(CampaignScreen::Diplomacy));
        s.act(CampaignAction::Open(CampaignScreen::Research));
        assert_eq!(s.screen, Some(CampaignScreen::Research), "one at a time");
        s.act(CampaignAction::Open(CampaignScreen::Research));
        assert_eq!(s.screen, None, "its own key closes it");
        s.act(CampaignAction::Open(CampaignScreen::Overview));
        s.act(CampaignAction::CloseScreen);
        assert_eq!(s.screen, None);

        // Research.
        s.act(CampaignAction::Research {
            tech: id("rome:aqueducts"),
        });
        assert_eq!(
            s.log.last().unwrap().key,
            "il.campaign.refused.cannot_research",
            "its prerequisite is not known"
        );
        s.act(CampaignAction::Research {
            tech: id("rome:roads"),
        });
        assert!(has(&s, "il.campaign.log.research"));
        let research = s.me().and_then(|f| f.own.clone()).unwrap().research;
        assert_eq!(research, Some((id("rome:roads"), 0)));

        // Diplomacy: the order waits, and is taken back.
        s.affairs.gold.insert(persia, 40);
        s.act(CampaignAction::Diplomacy {
            target: persia,
            action: DiplomacyAction::DeclareWar,
            gold: 0,
        });
        assert_eq!(s.log.last().unwrap().key, "il.campaign.log.diplomacy");
        assert_eq!(ordered(&s).len(), 1);
        assert!(
            s.affairs.gold.is_empty(),
            "the gold written was for that order"
        );
        s.act(CampaignAction::Withdraw { target: persia });
        assert_eq!(s.log.last().unwrap().key, "il.campaign.log.withdraw");
        assert!(ordered(&s).is_empty());
        s.act(CampaignAction::Withdraw { target: persia });
        assert_eq!(
            s.log.last().unwrap().key,
            "il.campaign.refused.nothing_to_withdraw"
        );
        for (action, gold, refused) in [
            (DiplomacyAction::ProposePeace, 0, "bad_diplomacy"),
            (DiplomacyAction::Accept, 0, "no_offer"),
            (DiplomacyAction::DeclareWar, 5, "bad_gold"),
            (DiplomacyAction::ProposeTrade, 1_000_000, "cannot_afford"),
        ] {
            s.act(CampaignAction::Diplomacy {
                target: persia,
                action,
                gold,
            });
            assert_eq!(
                s.log.last().unwrap().key,
                format!("il.campaign.refused.{refused}"),
                "{action:?}"
            );
        }
        s.act(CampaignAction::Diplomacy {
            target: persia,
            action: DiplomacyAction::ProposeTrade,
            gold: 25,
        });
        assert_eq!(s.log.last().unwrap().key, "il.campaign.log.diplomacy_gold");

        // The end of the turn closes what is open.
        s.act(CampaignAction::Open(CampaignScreen::Diplomacy));
        s.affairs.switch_to = Some(id("rome:roads"));
        s.act(CampaignAction::EndTurn);
        assert_eq!(s.screen, None);
        assert_eq!(s.affairs.switch_to, None);
    }

    /// T5-054: what a turn brought is gathered into the report of the
    /// next, each kind in its group; what is routine, and what happened
    /// among others, is in the log alone; a turn that brought nothing to
    /// report shows none.
    #[test]
    fn the_turn_report_gathers_what_touches_the_player() {
        let mut s = session();
        let id = |text: &str| ContentId::new(text).unwrap();
        let me = s.faction;
        let greece = s.world.faction_of(&id("greece:greece")).unwrap();
        let persia = s.world.faction_of(&id("persia:persia")).unwrap();
        let home = s.province.unwrap();
        let army = s.army.unwrap();
        let far = s
            .world
            .province_of("lydia")
            .expect("a province of Persia's");
        let trade = DiplomacyAction::ProposeTrade;
        let kind = TreatyKind::Trade;
        let reported = [
            (
                CampaignEvent::WarDeclared {
                    a: greece,
                    b: persia,
                },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::TreatySigned {
                    a: me,
                    b: greece,
                    kind,
                },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::TreatyBroken {
                    a: greece,
                    b: persia,
                    kind,
                },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::ProposalAnswered {
                    from: me,
                    to: greece,
                    action: trade,
                    accepted: false,
                },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::DiplomacyLapsed {
                    from: me,
                    to: persia,
                    action: trade,
                },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::FactionDestroyed { faction: persia },
                ReportGroup::Powers,
            ),
            (
                CampaignEvent::ProvinceCaptured {
                    province: far,
                    by: me,
                    from: persia,
                },
                ReportGroup::Lands,
            ),
            (
                CampaignEvent::ProvinceCaptured {
                    province: home,
                    by: greece,
                    from: me,
                },
                ReportGroup::Lands,
            ),
            (
                CampaignEvent::RebellionSpawned {
                    province: home,
                    army,
                },
                ReportGroup::Lands,
            ),
            (
                CampaignEvent::GeneralDied { faction: me, army },
                ReportGroup::Generals,
            ),
            (
                CampaignEvent::GeneralRansomed {
                    faction: me,
                    army,
                    by: greece,
                    gold: 100,
                },
                ReportGroup::Generals,
            ),
            (
                CampaignEvent::TechResearched {
                    faction: me,
                    tech: id("rome:roads"),
                },
                ReportGroup::Research,
            ),
        ];
        // In the log, and in no report.
        let routine = [
            CampaignEvent::ProvinceCaptured {
                province: far,
                by: greece,
                from: persia,
            },
            CampaignEvent::ProposalReceived {
                from: persia,
                to: me,
                action: trade,
                gold: 0,
            },
            CampaignEvent::ProposalAnswered {
                from: persia,
                to: me,
                action: trade,
                accepted: true,
            },
            CampaignEvent::BattleResolved {
                id: il_core::BattleId(0),
                winner: Some(persia),
                mode: None,
            },
            CampaignEvent::BuildingCompleted {
                province: home,
                building: id("rome:farm_1"),
            },
            CampaignEvent::RegimentRecruited {
                army,
                unit: id("rome:velites"),
            },
            CampaignEvent::RebellionSpawned {
                province: far,
                army,
            },
        ];
        for (event, group) in &reported {
            assert_eq!(s.report_group(event), Some(*group), "{event:?}");
        }
        for event in &routine {
            assert_eq!(s.report_group(event), None, "{event:?}");
            assert!(
                s.event_line(event).is_some(),
                "the log has a line for {event:?}"
            );
        }

        // The turn's events, then the new turn: its report.
        let mut events: Vec<CampaignEvent> = reported.iter().map(|(e, _)| e.clone()).collect();
        events.extend(routine.iter().cloned());
        s.take_events(&events);
        assert_eq!(s.report, None, "the turn has not ended");
        assert_eq!(s.dialog(), Dialog::None);
        s.take_events(&[CampaignEvent::TurnStarted { turn: Turn(1) }]);
        let report = s.report.clone().expect("the new turn's report");
        assert_eq!(report.lines.len(), reported.len());
        for ((event, group), (in_group, line)) in reported.iter().zip(&report.lines) {
            assert_eq!(group, in_group, "{event:?}");
            assert_eq!(Some(line), s.event_line(event).as_ref());
        }
        assert_eq!(s.dialog(), Dialog::Report);
        assert!(s.screen.is_none());
        s.act(CampaignAction::CloseReport);
        assert_eq!(s.dialog(), Dialog::None);

        // A turn with nothing to report: no window.
        s.take_events(&[
            CampaignEvent::BuildingCompleted {
                province: home,
                building: id("rome:farm_1"),
            },
            CampaignEvent::TurnStarted { turn: Turn(2) },
        ]);
        assert_eq!(s.dialog(), Dialog::None);
        s.refresh();
        assert_eq!(s.report, None);
    }

    /// Ends Rome's first turn: Persia has proposed a trade, which the
    /// report of the second turn holds.
    fn to_persias_proposal(s: &mut CampaignSession) -> FactionId {
        let persia = s
            .world
            .faction_of(&ContentId::new("persia:persia").unwrap())
            .unwrap();
        s.act(CampaignAction::EndTurn);
        s.settle();
        assert_eq!(s.turn(), 1);
        assert_eq!(
            s.dialog(),
            Dialog::Report,
            "the new turn opens with its report"
        );
        assert!(
            il_ui::proposals_to(&s.view, s.faction).any(|p| p.from == persia),
            "{:?}",
            s.view.proposals
        );
        persia
    }

    fn relation_with(s: &CampaignSession, other: FactionId) -> (Relation, Option<il_core::S>) {
        let me = s.faction;
        s.view
            .relations
            .iter()
            .find_map(|r| {
                if r.a == other && r.b == me {
                    Some((r.state, r.attitude_ab))
                } else if r.a == me && r.b == other {
                    Some((r.state, r.attitude_ba))
                } else {
                    None
                }
            })
            .expect("the pair")
    }

    /// T5-054: an engine faction's proposal is answered in the report.
    /// The answer waits for the turn's end like any order and is
    /// withdrawn until then; accepted, the treaty stands the turn after
    /// and that turn's report says so.
    #[test]
    fn a_proposal_is_accepted_in_the_report_and_the_treaty_stands() {
        let mut s = session();
        let persia = to_persias_proposal(&mut s);
        assert_eq!(relation_with(&s, persia).0, Relation::Peace);
        let accept = CampaignAction::Diplomacy {
            target: persia,
            action: DiplomacyAction::Accept,
            gold: 0,
        };
        s.act(accept.clone());
        assert_eq!(s.log.last().unwrap().key, "il.campaign.log.diplomacy");
        assert_eq!(
            s.dialog(),
            Dialog::Report,
            "the report stays until Continue"
        );
        assert_eq!(
            relation_with(&s, persia).0,
            Relation::Peace,
            "at the turn's end"
        );
        s.act(CampaignAction::Withdraw { target: persia });
        assert_eq!(s.log.last().unwrap().key, "il.campaign.log.withdraw");
        s.act(accept);
        s.act(CampaignAction::CloseReport);
        assert_eq!(s.dialog(), Dialog::None);
        assert!(s.may_order());

        s.act(CampaignAction::EndTurn);
        s.settle();
        assert_eq!(s.turn(), 2);
        assert_eq!(relation_with(&s, persia).0, Relation::Trade);
        let report = s.report.as_ref().expect("the treaty is news");
        assert!(
            report
                .lines
                .iter()
                .any(|(g, l)| *g == ReportGroup::Powers
                    && l.key == "il.campaign.log.treaty_signed"),
            "{report:?}"
        );
        assert!(!has(&s, "il.campaign.refused.other"), "{:?}", s.log);
    }

    /// T5-054 (SIM-CAMP-031, decision of 2026-12-18): a decline costs
    /// nothing. Persia regards Rome the same the turn after whether its
    /// proposal was declined or left to lapse, and no treaty stands.
    #[test]
    fn a_declined_proposal_moves_no_attitude() {
        let after = |decline: bool| {
            let mut s = session();
            let persia = to_persias_proposal(&mut s);
            if decline {
                s.act(CampaignAction::Diplomacy {
                    target: persia,
                    action: DiplomacyAction::Decline,
                    gold: 0,
                });
                assert_eq!(s.log.last().unwrap().key, "il.campaign.log.diplomacy");
            }
            s.act(CampaignAction::CloseReport);
            s.act(CampaignAction::EndTurn);
            s.settle();
            assert_eq!(s.turn(), 2);
            relation_with(&s, persia)
        };
        let declined = after(true);
        let lapsed = after(false);
        assert_eq!(declined.0, Relation::Peace);
        assert_eq!(declined, lapsed, "the same relation and the same attitude");
    }

    /// The orders of T5-070's first turn: a research, a trade proposed to
    /// Greece with the gold that tips it, and a war on Persia declared and
    /// taken back.
    fn first_orders(s: &mut CampaignSession) -> (FactionId, FactionId) {
        let id = |text: &str| ContentId::new(text).unwrap();
        let greece = s.world.faction_of(&id("greece:greece")).unwrap();
        let persia = s.world.faction_of(&id("persia:persia")).unwrap();
        s.act(CampaignAction::Research {
            tech: id("rome:roads"),
        });
        let tips = s.world.offer_needs(s.faction, greece)[0]
            .gold_needed
            .expect("an engine faction says what it takes");
        assert!(tips > 0, "Greece wants gold for a trade at the start");
        s.act(CampaignAction::Diplomacy {
            target: greece,
            action: DiplomacyAction::ProposeTrade,
            gold: tips,
        });
        s.act(CampaignAction::Diplomacy {
            target: persia,
            action: DiplomacyAction::DeclareWar,
            gold: 0,
        });
        s.act(CampaignAction::Withdraw { target: persia });
        let ordered = s.me().and_then(|f| f.own.clone()).unwrap().ordered;
        assert_eq!(ordered.len(), 1, "the proposal waits; the war does not");
        (greece, persia)
    }

    /// What follows the battle of T5-070's campaign: the report closed,
    /// what the first turn's orders came to, the research switched, and a
    /// second turn played. The campaign's hash at the end.
    fn after_the_battle(
        s: &mut CampaignSession,
        greece: FactionId,
        persia: FactionId,
    ) -> StateHash {
        let id = |text: &str| ContentId::new(text).unwrap();
        let close = |s: &mut CampaignSession| {
            if s.dialog() == Dialog::Report {
                s.act(CampaignAction::CloseReport);
            }
            assert_eq!(s.dialog(), Dialog::None, "{:?}", s.log.last());
        };
        s.settle();
        close(s);
        assert_eq!(s.turn(), 1, "the battle's turn has ended");
        assert_eq!(
            relation_with(s, greece).0,
            Relation::Trade,
            "the gold tipped it"
        );
        assert_eq!(
            relation_with(s, persia).0,
            Relation::Peace,
            "the war was taken back"
        );

        // The research gathered points in that turn, and a switch loses
        // them: the rule a window asks about first.
        let own = s.me().and_then(|f| f.own.clone()).unwrap();
        let (tech, points) = own.research.clone().expect("a research is under way");
        assert_eq!(tech, id("rome:roads"));
        assert!(points > 0, "a turn of research gathers points");
        let other = own
            .researchable
            .iter()
            .find(|t| **t != tech)
            .expect("another technology to research")
            .clone();
        s.act(CampaignAction::Research {
            tech: other.clone(),
        });
        let own = s.me().and_then(|f| f.own.clone()).unwrap();
        assert_eq!(own.research, Some((other, 0)), "the points are lost");

        s.act(CampaignAction::EndTurn);
        s.settle();
        close(s);
        assert_eq!(s.turn(), 2);
        assert!(
            // The prefix is not written as a literal of its own: `locale_keys` reads every
            // `"il.…"` literal in this crate as a key that must have a string.
            !s.log.iter().any(|l| l.key.contains(".refused.")),
            "{:?}",
            s.log
        );
        s.hash()
    }

    /// T5-070 (REQ-TEST-001, 004): a campaign from its start through a
    /// research, a proposal, a war declared and withdrawn, a march into a
    /// hostile province and the battle it asks for, resolved each of the
    /// three ways; then the result applied, the research switched and a
    /// second turn. The campaign is saved at the battle's choice and
    /// loaded on content read anew, and the loaded campaign, taken the
    /// same way, has the same hash after the battle and at the end.
    #[test]
    fn a_campaign_goes_through_its_orders_and_each_way_of_a_battle_the_same_across_a_save() {
        let dir = scratch("three_ways");
        let mut ends = Vec::new();
        for way in [
            BattleChoice::Fight,
            BattleChoice::Simulate,
            BattleChoice::Formula,
        ] {
            let mut s = session();
            let (greece, persia) = first_orders(&mut s);
            let samnium = to_the_battle(&mut s);
            assert_eq!(s.turn(), 0, "the first turn stops at the battle");

            // Saved in the middle of the turn, at the choice, and loaded.
            let file = dir.join(format!("{way:?}.ilsave"));
            crate::campaign_saves::write(&file, s.world(), None).expect("the save is written");
            let loaded = crate::campaign_saves::load(&file, &regs(), 1, false).expect("it loads");
            assert!(
                loaded.battle.is_none(),
                "saved before the battle was opened"
            );
            let mut s2 = *loaded.session;
            assert_eq!(s2.hash(), s.hash(), "{way:?}");
            assert_eq!(s2.dialog(), Dialog::Choice);
            assert!(!has(&s2, "il.campaign.log.load_warning"), "{:?}", s2.log);

            // The battle, the same way in both.
            let winner = match way {
                BattleChoice::Fight => {
                    // Fought once, the engine commanding the player's side
                    // too; its result is given to both campaigns.
                    s.choose(way);
                    assert!(std::mem::take(&mut s.wants_fight));
                    let (mut fight, id) = s.open_battle(1, &[PlayerId(0)]).expect("it opens");
                    let limit = il_cli::autoresolve::default_max_ticks(&fight.world);
                    fight.step_headless_to(Tick(limit));
                    assert_eq!(fight.world.phase(), il_sim_battle::BattlePhase::Ended);
                    let result = fight.world.result();
                    s2.choose(way);
                    assert!(std::mem::take(&mut s2.wants_fight));
                    let (_, id2) = s2.open_battle(1, &[PlayerId(0)]).expect("it opens");
                    assert_eq!(id2, id);
                    s.fought(id, result.clone());
                    s2.fought(id2, result.clone());
                    result.winner
                }
                _ => {
                    let mut winners = Vec::new();
                    for c in [&mut s, &mut s2] {
                        c.choose(way);
                        for _ in 0..400 {
                            if c.dialog() == Dialog::Outcome {
                                break;
                            }
                            c.advance(0.0);
                        }
                        let Stage::Outcome(outcome) = &c.stage else {
                            panic!("{way:?}: the battle did not end")
                        };
                        winners.push(outcome.result.winner);
                        c.continue_outcome();
                    }
                    assert_eq!(winners[0], winners[1], "{way:?}");
                    winners[0]
                }
            };
            s.settle();
            s2.settle();
            assert_eq!(s2.hash(), s.hash(), "{way:?}: after the battle");
            let key = match way {
                BattleChoice::Fight => "il.campaign.log.fight",
                BattleChoice::Simulate => "il.campaign.log.simulate",
                BattleChoice::Formula => "il.campaign.log.formula",
            };
            assert!(has(&s, key) && has(&s2, key), "{way:?}");

            // The result applied: the province follows the winner.
            let owner = s.view.provinces[usize::from(samnium.0)].owner;
            assert_eq!(owner == s.faction, winner == Some(0), "{way:?}");

            let end = after_the_battle(&mut s, greece, persia);
            let end2 = after_the_battle(&mut s2, greece, persia);
            assert_eq!(end2, end, "{way:?}: at the end");
            ends.push(end);
        }
        assert_eq!(ends.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T5-053's first criterion: every command the campaign takes is
    /// built somewhere in the window's session, so each is reachable from
    /// a panel, a screen or the map. The kinds are read from the
    /// simulation's source, so a new one fails here until it has its way.
    #[test]
    fn every_campaign_command_is_given_from_the_window() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |path: &str| {
            std::fs::read_to_string(root.join(path))
                .unwrap_or_else(|e| panic!("{path}: {e}"))
                .replace("\r\n", "\n")
        };
        let commands = read("crates/il_sim_campaign/src/command.rs");
        let body = commands
            .split_once("pub enum CampaignCommandKind {")
            .expect("the enum")
            .1
            .split_once("\n}\n")
            .expect("its end")
            .0;
        let kinds: Vec<&str> = body
            .lines()
            .filter(|l| l.starts_with("    ") && !l.starts_with("     "))
            .map(str::trim)
            .filter(|l| l.chars().next().is_some_and(char::is_uppercase))
            .map(|l| l.trim_end_matches(['{', ',', ' ']).trim())
            .collect();
        assert_eq!(kinds.len(), 15, "{kinds:?}");
        let session = read("crates/il_app/src/campaign.rs");
        let session = session
            .split_once("#[cfg(test)]")
            .expect("the tests come last")
            .0;
        for kind in kinds {
            assert!(
                session.contains(&format!("CampaignCommandKind::{kind}")),
                "nothing in the window gives {kind}"
            );
        }
    }
}
