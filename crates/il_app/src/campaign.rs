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

use std::collections::BTreeSet;
use std::fmt::Display;
use std::sync::Arc;

use glam::Vec2;
use il_core::{ArmyId, FactionId, ProvinceId, StateHash};
use il_data::{ContentId, Registries};
use il_render::{
    ARMY_HALF, Camera, CampaignMesh, CampaignSnapshot, CampaignSnapshotInput, PolygonScene,
    army_marker, build_campaign_snapshot, campaign_scene, march_scene, settlement_half,
};
use il_sim_campaign::{
    CampaignCommandKind, CampaignEvent, CampaignStart, CampaignView, CampaignWorld,
    DiplomacyAction, RejectReason, SetupError, TreatyKind, Viewer, Waiting,
};
use il_ui::campaign::{
    building_name_key, faction_name_key, province_name_key, season_text, unit_name_key, year_text,
};
use il_ui::{
    Action, CampaignAction, CampaignModel, CampaignPick, Gesture, LogLine, MapLabel, UiContext,
    UiOutput, army_panel, campaign_ai_overlay, campaign_top_bar, end_turn_panel, map_labels,
    march_label, pick_campaign, pick_province, province_labels, province_panel, turn_log,
};
use winit::window::Window;

use crate::app::App;
use crate::state::AppState;

/// Map units kept free around the map by the camera a campaign opens with.
const FIT_MARGIN: f32 = 40.0;
/// The lines the turn log keeps.
const LOG_LINES: usize = 200;

/// The way an army of the player's would take to the province under the
/// pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preview {
    pub(crate) army: ArmyId,
    pub(crate) path: Vec<ProvinceId>,
    pub(crate) reach: u16,
    pub(crate) turns: u16,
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
        };
        let line = session.turn_line();
        session.push(line);
        // The capital is where a campaign begins: the first army's province.
        if let Some(army) = session.own_armies().first().copied() {
            session.select_army(army);
        }
        Ok(session)
    }

    pub fn turn(&self) -> u32 {
        self.world.turn().0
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
            if !il_cli::play_campaign::event_known(&self.world, event, &[self.faction]) {
                continue;
            }
            if let Some(line) = self.event_line(event) {
                self.push(line);
            }
        }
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
        matches!(&self.view.waiting, Waiting::Orders(f) if f.contains(&self.faction))
    }

    /// Ends the player's turn: the engine's factions order, every army
    /// marches, the economy turns. Until the battle's choice is built
    /// (T5-052) a battle the turn stops at is resolved by the formula.
    pub(crate) fn end_turn(&mut self) {
        if !self.may_order() {
            return;
        }
        let line = self.line("il.campaign.log.end_turn");
        if !self.order(CampaignCommandKind::EndTurn, line) {
            return;
        }
        while matches!(self.world.waiting(), Waiting::Battle(_)) {
            let output = self.world.resolve_waiting();
            self.take_events(&output.events);
        }
        self.refresh();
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

    /// A click on a panel.
    pub(crate) fn act(&mut self, action: CampaignAction) {
        let regs = self.regs().clone();
        match action {
            CampaignAction::EndTurn => self.end_turn(),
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
        if let Some(army) = self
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
    /// The campaign's part of a frame before the panels: the pointer and
    /// the keys, then the map's scenes.
    pub(crate) fn campaign_frame(&mut self, screen: Vec2) {
        let mut camera = *self.camera_mut();
        // The pointer over a panel is the panel's.
        let pointer = self
            .input
            .cursor()
            .filter(|_| !self.ui.as_ref().is_some_and(UiContext::wants_pointer));
        let AppState::Campaign(session) = &mut self.state else {
            return;
        };
        session.input(&self.input, &self.bindings, pointer, &mut camera, screen);
        session.scene(&camera, screen);
        self.camera = Some(camera);
    }

    /// The campaign's panels; the clicks on them are applied after the
    /// frame was drawn.
    pub(crate) fn campaign_panels(
        &mut self,
        ui: &mut UiContext,
        window: Option<&Window>,
    ) -> UiOutput {
        let camera = self.camera;
        let screen = self.screen();
        let AppState::Campaign(session) = &mut self.state else {
            return ui.run(window, |_| {});
        };
        let regs = session.world.regs().clone();
        let mut actions: Vec<CampaignAction> = Vec::new();
        let out = {
            let model = CampaignModel {
                view: &session.view,
                map: session.world.map(),
                regs: &regs,
                province: session.province,
                army: session.army,
                split: &session.split,
                log: &session.log,
                busy: false,
            };
            // Where the way under the pointer ends, and how long it takes.
            let march = session.preview.as_ref().and_then(|p| {
                let end = p.path.last()?;
                let at = session.mesh.provinces.get(usize::from(end.0))?.settlement;
                Some((camera?.world_to_screen(at, 0.0, screen), p.turns))
            });
            let labels = &session.labels;
            let debug = session.debug.as_ref().filter(|_| session.show_ai);
            ui.run(window, |ctx| {
                map_labels(ctx, &regs.locale, labels);
                if let Some((at, turns)) = march {
                    march_label(ctx, &regs.locale, turns, at);
                }
                campaign_top_bar(ctx, &model);
                actions.extend(province_panel(ctx, &model));
                actions.extend(army_panel(ctx, &model));
                actions.extend(end_turn_panel(ctx, &model));
                turn_log(ctx, &model);
                if let Some(debug) = debug {
                    campaign_ai_overlay(ctx, debug, &regs);
                }
            })
        };
        for action in actions {
            session.act(action);
        }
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
        assert_eq!(s.turn(), 1);
        assert_eq!(s.hashes.len(), 1);
        assert!(s.may_order(), "the next turn waits for the player");
        assert!(has(&s, "il.campaign.log.end_turn"));
        assert!(!has(&s, "il.campaign.refused.other"), "{:?}", s.log);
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
}
