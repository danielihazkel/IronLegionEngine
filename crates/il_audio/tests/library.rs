//! The music library over real content (T5-060, TDD §12): the flagship's
//! one set with a track a state, and a mod whose faction names a set of
//! its own, which that faction's player hears in place of the first.

use std::path::{Path, PathBuf};

use il_audio::{
    MusicDirector, MusicInput, MusicLibrary, MusicScene, MusicState, NoLog, NullSink, RouteDecision,
};
use il_data::ContentId;

fn root(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn id(text: &str) -> ContentId {
    ContentId::new(text).expect("a content id")
}

fn campaign(faction: &ContentId, now_ms: u64) -> MusicInput<'_> {
    MusicInput {
        scene: MusicScene::Campaign,
        faction: Some(faction),
        engaged: 0,
        hold: false,
        ended: None,
        now_ms,
    }
}

#[test]
fn the_flagship_has_one_set_with_a_track_for_every_state() {
    let regs = il_data::Registries::load_root(&root("game")).expect("the flagship loads");
    let library = MusicLibrary::new(&regs);
    assert_eq!(library.set_ids(), ["rome:score"]);
    assert_eq!(
        library.paths(),
        [
            "music/menu.wav",
            "music/campaign.wav",
            "music/battle_calm.wav",
            "music/battle_fight.wav",
            "music/triumph.wav",
            "music/lament.wav"
        ],
        "in the order of the states"
    );
    // Every power hears it, and so does a menu, which has no faction.
    let mut director = MusicDirector::new(library);
    let mut sink = NullSink::default();
    let rome = id("rome:rome");
    director.update(&campaign(&rome, 0), &mut sink, &mut NoLog);
    assert_eq!(director.state(), Some(MusicState::Campaign));
    let asked = sink.music[0];
    assert_eq!(asked.track.map(|t| t.0), Some(1));
    assert_eq!((asked.crossfade_ms, asked.gain), (2500, 0.7));
}

#[test]
fn a_faction_that_names_a_set_is_heard_through_it() {
    let regs = il_data::load_roots(&[root("game"), root("tests/mods/score_own")])
        .expect("the mod loads over the flagship");
    let mut library = MusicLibrary::new(&regs);
    assert_eq!(library.set_ids(), ["rome:score", "score_own:greece"]);
    // The mod names files the flagship's set names too: each is one track.
    assert_eq!(library.paths().len(), 6);
    library.set_lengths(&[20_000; 6]);

    let mut director = MusicDirector::new(library);
    let mut sink = NullSink::default();
    let mut log: Vec<RouteDecision> = Vec::new();
    let (rome, greece) = (id("rome:rome"), id("greece:greece"));
    let menu = MusicInput {
        scene: MusicScene::Menu,
        faction: None,
        engaged: 0,
        hold: false,
        ended: None,
        now_ms: 0,
    };
    director.update(&menu, &mut sink, &mut log);
    director.update(&campaign(&rome, 1_000), &mut sink, &mut log);
    director.update(&campaign(&greece, 2_000), &mut sink, &mut log);
    // Greece's campaign has two tracks of twenty seconds: the second
    // follows the first.
    director.update(&campaign(&greece, 21_999), &mut sink, &mut log);
    director.update(&campaign(&greece, 22_000), &mut sink, &mut log);
    // Its menu has none: silence, where the flagship's set has a track.
    let greek_menu = MusicInput {
        faction: Some(&greece),
        now_ms: 30_000,
        ..menu
    };
    director.update(&greek_menu, &mut sink, &mut log);

    let lines: Vec<(u16, Option<u16>, bool)> = log
        .iter()
        .map(|d| match d {
            RouteDecision::Music {
                set, track, next, ..
            } => (*set, track.map(|t| t.0), *next),
            other => panic!("{other:?}"),
        })
        .collect();
    // A state counts the tracks it has started, whatever the set: the
    // campaign had started one for Rome, so Greece's list is entered at
    // its second track (the menu's file, track 0) and goes round to its
    // first (the lament, track 5).
    assert_eq!(
        lines,
        [
            (0, Some(0), false),
            (0, Some(1), false),
            (1, Some(0), false),
            (1, Some(5), true),
            (1, None, false),
        ]
    );
    // The set's own fade and gain go with its tracks.
    assert_eq!(
        (sink.music[2].crossfade_ms, sink.music[2].gain),
        (1000, 0.5)
    );
    assert_eq!(sink.music[4].track, None);
}
