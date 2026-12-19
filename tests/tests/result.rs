//! T2-071: the result reconciles with the initial counts for every
//! scenario in the test set (REQ-SIM-061, SIM-FLOW-018): every scenario
//! under `tests/scenarios/` and every band file, run to its end or 3,000
//! ticks, per regiment `initial == survivors + fled + killed`, per side the
//! sum of `initial` equals the setup's soldiers (the general included) plus
//! the pending reinforcements, and the summary equals the sums.
//!
//! The check itself is `il_cli::checks::result` (T4-050): `il_cli accept`
//! holds a game's scenarios to the same sums.
//!
//! T5-070: the same for the battles a campaign builds. The flagship
//! campaign's opening battles (`il_cli::checks::opening_battles`: every
//! power's army into each province next to it that somebody defends), over
//! two seeds, each stepped by the campaign's simulated resolver and held
//! to the same sums and to what the campaign itself takes for a result
//! (`il_cli::checks::result_of_setup`).

#[test]
fn every_scenario_result_reconciles_with_its_setup() {
    let regs = il_tests::game_regs();
    let files: Vec<_> = il_tests::scenario_files()
        .into_iter()
        .chain(il_tests::band_scenario_files())
        .collect();
    assert!(files.len() >= 10, "{files:?}");
    for path in files {
        let scenario = il_tests::load_scenario(&path);
        il_cli::checks::result(&path, &scenario, &regs, 3_000).unwrap_or_else(|e| panic!("{e:#}"));
    }
}

/// T5-070: the flagship campaign's opening battles, to their end. Each
/// takes some seconds, so two seeds: the armies are the same in both and
/// the battles are not.
#[test]
fn the_flagship_campaigns_opening_battles_reconcile_with_their_setups() {
    let regs = il_tests::game_regs();
    let map = il_data::ContentId::new("rome:mediterranean").expect("a content id");
    let mut battles = 0;
    let mut garrisons = 0;
    for seed in 1..=2 {
        let opening =
            il_cli::checks::opening_battles(&regs, &map, seed).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(opening.len() >= 3, "seed {seed}: {} battles", opening.len());
        for (name, setup) in opening {
            assert_eq!(setup.sides.len(), 2, "{name}");
            let soldiers = |side: usize| -> u32 {
                setup.sides[side]
                    .regiments
                    .iter()
                    .map(|r| u32::from(r.total()))
                    .sum()
            };
            assert!(soldiers(0) > 0 && soldiers(1) > 0, "{name}");
            let seen = il_cli::checks::result_of_setup(
                std::path::Path::new(&name),
                &setup,
                &regs,
                u32::MAX,
            )
            .unwrap_or_else(|e| panic!("{e:#}"));
            // `cargo test -p il_tests --test result -- --nocapture` prints
            // the table.
            println!(
                "{name}: {} against {}, tick {}, {} killed, {} fled",
                soldiers(0),
                soldiers(1),
                seen.ticks,
                seen.killed,
                seen.fled
            );
            assert!(seen.ended, "{name}: the simulated battle ends");
            assert!(seen.killed + seen.fled > 0, "{name}: nobody fell or fled");
            battles += 1;
            garrisons += usize::from(setup.sides[1].regiments.len() <= 3);
        }
    }
    assert!(battles >= 6, "{battles} battles");
    assert!(garrisons > 0, "a settlement held by its garrison alone");
}
