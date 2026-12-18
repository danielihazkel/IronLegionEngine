//! Music (TDD §12, REQ-AUD-004; T5-060): a small state machine beside the
//! event router. The application tells it once a frame where the player is
//! (a menu, the campaign map, a battle and how much of it is fighting), and
//! it asks the sink for a track whenever the state changes or a track of a
//! longer playlist has run out. Nothing here is random and nothing reads a
//! clock, so the sound log of a scripted run is the same every time.

use std::collections::BTreeMap;

use il_data::{ContentId, MusicSet, Registries};

use crate::router::{RouteDecision, RouteLog};
use crate::sink::{AudioSink, MusicRequest, MusicTrack};

/// What the music follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MusicState {
    Menu,
    Campaign,
    BattleCalm,
    BattleFight,
    Victory,
    Defeat,
}

impl MusicState {
    pub const ALL: [MusicState; 6] = [
        MusicState::Menu,
        MusicState::Campaign,
        MusicState::BattleCalm,
        MusicState::BattleFight,
        MusicState::Victory,
        MusicState::Defeat,
    ];

    /// The state's key in a music set and in the sound log.
    pub fn name(self) -> &'static str {
        match self {
            MusicState::Menu => "menu",
            MusicState::Campaign => "campaign",
            MusicState::BattleCalm => "battle_calm",
            MusicState::BattleFight => "battle_fight",
            MusicState::Victory => "victory",
            MusicState::Defeat => "defeat",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Where the player is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicScene {
    /// The main menu, its screens, the map editor.
    Menu,
    /// The campaign map and everything shown over it.
    Campaign,
    /// A battle, from Deployment to its result.
    Battle,
}

/// What the director is told of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicInput<'a> {
    pub scene: MusicScene,
    /// The faction of the player, whose music set is heard; without one,
    /// or when it names no set, the first set by Content ID.
    pub faction: Option<&'a ContentId>,
    /// In a battle, the soldiers of the regiments that are fighting.
    pub engaged: u32,
    /// In a battle, true while calm and fight may not change (the pursuit:
    /// the music that plays is kept until the result).
    pub hold: bool,
    /// In a battle that has ended, whether the player's side won; `None`
    /// before the end, for a draw, and when nobody's side is the player's.
    pub ended: Option<bool>,
    /// The application's time.
    pub now_ms: u64,
}

/// One music set as the director reads it.
#[derive(Clone, Debug, PartialEq)]
struct Plan {
    id: String,
    tracks: [Vec<MusicTrack>; 6],
    crossfade_ms: u32,
    fight_on: u32,
    fight_off: u32,
    calm_hold_ms: u32,
    gain: f32,
}

/// The music of a game: every track its music sets name, each once, and
/// the sets in Content ID order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicLibrary {
    paths: Vec<String>,
    lengths_ms: Vec<u32>,
    sets: Vec<Plan>,
    /// The set a faction names, by the faction's id.
    by_faction: BTreeMap<ContentId, usize>,
}

impl MusicLibrary {
    pub fn new(regs: &Registries) -> Self {
        let mut sets: Vec<&MusicSet> = regs.music_sets.iter().map(|(_, s)| s).collect();
        sets.sort_by(|a, b| a.id.cmp(&b.id));
        let mut paths: Vec<String> = Vec::new();
        let mut track = |path: &String| {
            let at = paths.iter().position(|p| p == path).unwrap_or_else(|| {
                paths.push(path.clone());
                paths.len() - 1
            });
            MusicTrack(at as u16)
        };
        let plans: Vec<Plan> = sets
            .iter()
            .map(|set| {
                let s = &set.states;
                let lists = [
                    &s.menu,
                    &s.campaign,
                    &s.battle_calm,
                    &s.battle_fight,
                    &s.victory,
                    &s.defeat,
                ];
                Plan {
                    id: set.id.as_str().to_string(),
                    tracks: lists.map(|list| list.iter().map(&mut track).collect()),
                    crossfade_ms: set.crossfade_ms,
                    fight_on: u32::from(set.fight_on),
                    fight_off: u32::from(set.fight_off),
                    calm_hold_ms: set.calm_hold_ms,
                    gain: set.gain,
                }
            })
            .collect();
        let by_faction = regs
            .factions
            .iter()
            .filter_map(|(_, f)| {
                let named = f.music_set.as_ref()?;
                let at = sets.iter().position(|s| &s.id == named)?;
                Some((f.id.clone(), at))
            })
            .collect();
        Self {
            lengths_ms: vec![0; paths.len()],
            paths,
            sets: plans,
            by_faction,
        }
    }

    /// Every track, by its path under the assets folder: a
    /// [`MusicTrack`] is an index into this.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// The sets' Content IDs, in the order a decision's `set` counts in.
    pub fn set_ids(&self) -> Vec<String> {
        self.sets.iter().map(|s| s.id.clone()).collect()
    }

    /// The tracks' lengths in milliseconds, in [`Self::paths`]' order; 0
    /// for a file that did not read. A playlist moves on when its track
    /// has run its length.
    pub fn set_lengths(&mut self, lengths_ms: &[u32]) {
        self.lengths_ms = lengths_ms.to_vec();
        self.lengths_ms.resize(self.paths.len(), 0);
    }

    /// The set a player of `faction` hears.
    fn set_for(&self, faction: Option<&ContentId>) -> Option<usize> {
        faction
            .and_then(|f| self.by_faction.get(f).copied())
            .or(if self.sets.is_empty() { None } else { Some(0) })
    }
}

/// The thresholds of a battle's music where no set gives them.
const DEFAULT_FIGHT: (u32, u32, u32) = (200, 50, 8000);
/// The fade to silence when the set that played is gone.
const DEFAULT_CROSSFADE_MS: u32 = 2000;

/// Decides what music plays (TDD §12).
#[derive(Clone, Debug, Default)]
pub struct MusicDirector {
    library: MusicLibrary,
    set: Option<usize>,
    state: Option<MusicState>,
    /// In a battle: past `fight_on`, and not yet calm again.
    fighting: bool,
    /// Since when the engaged count has been at or below `fight_off`.
    calm_since: Option<u64>,
    /// The track asked for last, and when.
    playing: Option<(MusicTrack, u64)>,
    /// How many tracks each state has started.
    plays: [u32; 6],
}

impl MusicDirector {
    pub fn new(library: MusicLibrary) -> Self {
        Self {
            library,
            ..Self::default()
        }
    }

    pub fn library(&self) -> &MusicLibrary {
        &self.library
    }

    pub fn library_mut(&mut self) -> &mut MusicLibrary {
        &mut self.library
    }

    /// The state the music is in; `None` before the first frame.
    pub fn state(&self) -> Option<MusicState> {
        self.state
    }

    /// One frame: asks `sink` for a track when the state or the set has
    /// changed, or a track of a playlist has run out, and tells `log`.
    pub fn update(
        &mut self,
        input: &MusicInput<'_>,
        sink: &mut dyn AudioSink,
        log: &mut dyn RouteLog,
    ) {
        let set = self.library.set_for(input.faction);
        let (fight_on, fight_off, calm_hold_ms) = set.map_or(DEFAULT_FIGHT, |i| {
            let p = &self.library.sets[i];
            (p.fight_on, p.fight_off, p.calm_hold_ms)
        });
        if input.scene != MusicScene::Battle || input.ended.is_some() {
            // Outside a battle, and once it is over, nothing is fighting:
            // the next battle starts calm.
            self.fighting = false;
            self.calm_since = None;
        } else if !input.hold {
            if !self.fighting {
                self.fighting = input.engaged >= fight_on;
                self.calm_since = None;
            } else if input.engaged > fight_off {
                self.calm_since = None;
            } else {
                let since = *self.calm_since.get_or_insert(input.now_ms);
                if input.now_ms.saturating_sub(since) >= u64::from(calm_hold_ms) {
                    self.fighting = false;
                    self.calm_since = None;
                }
            }
        }
        let state = match (input.scene, input.ended) {
            (MusicScene::Menu, _) => MusicState::Menu,
            (MusicScene::Campaign, _) => MusicState::Campaign,
            (MusicScene::Battle, Some(true)) => MusicState::Victory,
            (MusicScene::Battle, Some(false)) => MusicState::Defeat,
            (MusicScene::Battle, None) if self.fighting => MusicState::BattleFight,
            (MusicScene::Battle, None) => MusicState::BattleCalm,
        };
        if self.state != Some(state) || self.set != set {
            self.state = Some(state);
            self.set = set;
            self.start(state, false, input.now_ms, sink, log);
        } else if let (Some(i), Some((track, started))) = (set, self.playing) {
            // A playlist of several moves on when its track has run out;
            // a state's only track loops in the sink.
            let length = self
                .library
                .lengths_ms
                .get(usize::from(track.0))
                .copied()
                .unwrap_or(0);
            let several = self.library.sets[i].tracks[state.index()].len() > 1;
            if several && length > 0 && input.now_ms.saturating_sub(started) >= u64::from(length) {
                self.start(state, true, input.now_ms, sink, log);
            }
        }
    }

    /// Asks for the state's next track, or for silence when it has none.
    fn start(
        &mut self,
        state: MusicState,
        next: bool,
        now_ms: u64,
        sink: &mut dyn AudioSink,
        log: &mut dyn RouteLog,
    ) {
        let Some(set) = self.set else {
            // No set: whatever played fades out, and there is no set for
            // a line to name.
            if self.playing.take().is_some() {
                sink.play_music(&MusicRequest {
                    track: None,
                    crossfade_ms: DEFAULT_CROSSFADE_MS,
                    gain: 1.0,
                });
            }
            return;
        };
        let plan = &self.library.sets[set];
        let tracks = &plan.tracks[state.index()];
        let (track, index) = if tracks.is_empty() {
            (None, 0)
        } else {
            let index = self.plays[state.index()] % tracks.len() as u32;
            self.plays[state.index()] += 1;
            (Some(tracks[index as usize]), index)
        };
        sink.play_music(&MusicRequest {
            track,
            crossfade_ms: plan.crossfade_ms,
            gain: plan.gain,
        });
        self.playing = track.map(|t| (t, now_ms));
        log.record(&RouteDecision::Music {
            state,
            set: set as u16,
            track,
            index,
            crossfade_ms: plan.crossfade_ms,
            gain: plan.gain,
            next,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::NullSink;

    fn plan(id: &str, tracks: [&[u16]; 6]) -> Plan {
        Plan {
            id: id.to_string(),
            tracks: tracks.map(|list| list.iter().map(|t| MusicTrack(*t)).collect()),
            crossfade_ms: 2000,
            fight_on: 200,
            fight_off: 50,
            calm_hold_ms: 8000,
            gain: 0.8,
        }
    }

    /// One set with a track a state, numbered as [`MusicState::ALL`].
    fn library() -> MusicLibrary {
        MusicLibrary {
            paths: (0..6).map(|i| format!("music/{i}.wav")).collect(),
            lengths_ms: vec![20_000; 6],
            sets: vec![plan("t:score", [&[0], &[1], &[2], &[3], &[4], &[5]])],
            by_faction: BTreeMap::new(),
        }
    }

    struct Run {
        director: MusicDirector,
        sink: NullSink,
        log: Vec<RouteDecision>,
    }

    impl Run {
        fn new(library: MusicLibrary) -> Self {
            Self {
                director: MusicDirector::new(library),
                sink: NullSink::default(),
                log: Vec::new(),
            }
        }

        fn frame(&mut self, input: MusicInput<'_>) -> Option<MusicState> {
            self.director.update(&input, &mut self.sink, &mut self.log);
            self.director.state()
        }

        /// The states of the lines written, in order.
        fn states(&self) -> Vec<&'static str> {
            self.log
                .iter()
                .map(|d| match d {
                    RouteDecision::Music { state, .. } => state.name(),
                    other => panic!("{other:?}"),
                })
                .collect()
        }
    }

    fn at(scene: MusicScene, now_ms: u64) -> MusicInput<'static> {
        MusicInput {
            scene,
            faction: None,
            engaged: 0,
            hold: false,
            ended: None,
            now_ms,
        }
    }

    fn battle(engaged: u32, now_ms: u64) -> MusicInput<'static> {
        MusicInput {
            engaged,
            ..at(MusicScene::Battle, now_ms)
        }
    }

    /// The Done when of T5-060: menu → campaign → calm → fight → calm →
    /// victory, each change one request and one line, with the two
    /// thresholds and the hold.
    #[test]
    fn the_states_follow_the_scene_and_the_fight_with_its_hold() {
        use MusicState::*;
        let mut run = Run::new(library());
        assert_eq!(run.frame(at(MusicScene::Menu, 0)), Some(Menu));
        assert_eq!(run.frame(at(MusicScene::Menu, 16)), Some(Menu));
        assert_eq!(run.frame(at(MusicScene::Campaign, 1_000)), Some(Campaign));
        // Deployment and the first clashes: calm under `fight_on`.
        assert_eq!(run.frame(battle(0, 2_000)), Some(BattleCalm));
        assert_eq!(run.frame(battle(199, 3_000)), Some(BattleCalm));
        assert_eq!(run.frame(battle(200, 4_000)), Some(BattleFight));
        // Between the thresholds nothing changes, and a dip that does not
        // last the hold is not calm.
        assert_eq!(run.frame(battle(51, 5_000)), Some(BattleFight));
        assert_eq!(run.frame(battle(50, 6_000)), Some(BattleFight));
        assert_eq!(run.frame(battle(50, 13_999)), Some(BattleFight));
        assert_eq!(run.frame(battle(60, 14_000)), Some(BattleFight));
        assert_eq!(run.frame(battle(10, 15_000)), Some(BattleFight));
        assert_eq!(run.frame(battle(10, 22_999)), Some(BattleFight));
        assert_eq!(run.frame(battle(10, 23_000)), Some(BattleCalm));
        // Calm again, it takes `fight_on` to fight again.
        assert_eq!(run.frame(battle(120, 24_000)), Some(BattleCalm));
        let won = MusicInput {
            ended: Some(true),
            ..battle(0, 25_000)
        };
        assert_eq!(run.frame(won), Some(Victory));
        assert_eq!(run.frame(won), Some(Victory));
        assert_eq!(run.frame(at(MusicScene::Campaign, 30_000)), Some(Campaign));
        assert_eq!(
            run.states(),
            [
                "menu",
                "campaign",
                "battle_calm",
                "battle_fight",
                "battle_calm",
                "victory",
                "campaign"
            ]
        );
        let asked: Vec<u16> = run
            .sink
            .music
            .iter()
            .map(|r| r.track.expect("a track").0)
            .collect();
        assert_eq!(asked, [0, 1, 2, 3, 2, 4, 1]);
        assert!(
            run.sink
                .music
                .iter()
                .all(|r| r.crossfade_ms == 2000 && r.gain == 0.8)
        );
    }

    #[test]
    fn a_defeat_a_draw_and_the_pursuit() {
        use MusicState::*;
        let mut run = Run::new(library());
        assert_eq!(run.frame(battle(300, 0)), Some(BattleFight));
        // The pursuit: the count falls and the music is kept.
        let pursuit = MusicInput {
            hold: true,
            ..battle(0, 20_000)
        };
        assert_eq!(run.frame(pursuit), Some(BattleFight));
        let lost = MusicInput {
            ended: Some(false),
            ..battle(0, 21_000)
        };
        assert_eq!(run.frame(lost), Some(Defeat));
        // A battle that starts again from the result is calm.
        assert_eq!(run.frame(battle(0, 22_000)), Some(BattleCalm));
        // A draw is nobody's victory: the battle's own music stays.
        let mut run = Run::new(library());
        assert_eq!(run.frame(battle(0, 0)), Some(BattleCalm));
        assert_eq!(run.frame(battle(0, 60_000)), Some(BattleCalm));
        assert_eq!(run.states(), ["battle_calm"]);
    }

    #[test]
    fn a_playlist_goes_round_and_a_single_track_is_left_to_loop() {
        let mut lib = library();
        // The campaign has two tracks of twenty and thirty seconds.
        lib.sets[0].tracks[1] = vec![MusicTrack(1), MusicTrack(5)];
        lib.lengths_ms[5] = 30_000;
        let mut run = Run::new(lib);
        let mut asked = Vec::new();
        for second in 0..=100u64 {
            let before = run.sink.music.len();
            run.frame(at(MusicScene::Campaign, second * 1000));
            if let Some(r) = run.sink.music.get(before) {
                asked.push((second, r.track.map(|t| t.0)));
            }
        }
        assert_eq!(
            asked,
            [
                (0, Some(1)),
                (20, Some(5)),
                (50, Some(1)),
                (70, Some(5)),
                (100, Some(1))
            ]
        );
        let next: Vec<bool> = run
            .log
            .iter()
            .map(|d| matches!(d, RouteDecision::Music { next: true, .. }))
            .collect();
        assert_eq!(next, [false, true, true, true, true]);
        // One track: asked for once in an hour, however long it is.
        let mut run = Run::new(library());
        for second in 0..3_600u64 {
            run.frame(at(MusicScene::Menu, second * 1000));
        }
        assert_eq!(run.sink.music.len(), 1);
        // A state played, left and come back to takes its next track.
        let mut lib = library();
        lib.sets[0].tracks[0] = vec![MusicTrack(0), MusicTrack(4)];
        let mut run = Run::new(lib);
        run.frame(at(MusicScene::Menu, 0));
        run.frame(at(MusicScene::Campaign, 1_000));
        run.frame(at(MusicScene::Menu, 2_000));
        let asked: Vec<u16> = run.sink.music.iter().map(|r| r.track.unwrap().0).collect();
        assert_eq!(asked, [0, 1, 4]);
    }

    #[test]
    fn a_state_with_no_track_is_silence_and_a_game_with_no_set_plays_none() {
        let mut lib = library();
        lib.sets[0].tracks[1].clear();
        let mut run = Run::new(lib);
        run.frame(at(MusicScene::Menu, 0));
        run.frame(at(MusicScene::Campaign, 1_000));
        assert_eq!(run.sink.music[1].track, None, "the menu's track fades out");
        assert_eq!(run.states(), ["menu", "campaign"]);
        let mut run = Run::new(MusicLibrary::default());
        assert_eq!(
            run.frame(at(MusicScene::Menu, 0)),
            Some(MusicState::Menu),
            "the state is kept all the same"
        );
        run.frame(battle(500, 1_000));
        assert!(run.sink.music.is_empty() && run.log.is_empty());
    }

    #[test]
    fn a_faction_that_names_a_set_hears_it_in_place_of_the_first() {
        let own = ContentId::new("t:persia").unwrap();
        let other = ContentId::new("t:rome").unwrap();
        let mut lib = library();
        lib.paths.push("music/persia.wav".to_string());
        lib.lengths_ms.push(20_000);
        lib.sets
            .push(plan("t:z_persia", [&[6], &[6], &[6], &[6], &[6], &[6]]));
        lib.by_faction.insert(own.clone(), 1);
        let mut run = Run::new(lib);
        let campaign = |faction| MusicInput {
            faction,
            ..at(MusicScene::Campaign, 0)
        };
        // The menu has no faction: the first set by Content ID.
        run.frame(at(MusicScene::Menu, 0));
        run.frame(campaign(Some(&other)));
        run.frame(campaign(Some(&own)));
        // The state did not change; the set did, and that is a change.
        let asked: Vec<u16> = run.sink.music.iter().map(|r| r.track.unwrap().0).collect();
        assert_eq!(asked, [0, 1, 6]);
        let sets: Vec<u16> = run
            .log
            .iter()
            .map(|d| match d {
                RouteDecision::Music { set, .. } => *set,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(sets, [0, 0, 1]);
    }
}
