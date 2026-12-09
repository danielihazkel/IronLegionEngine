//! T2-071: the result reconciles with the initial counts for every
//! scenario in the test set (REQ-SIM-061, SIM-FLOW-018): every scenario
//! under `tests/scenarios/` and every band file, run to its end or 3,000
//! ticks, per regiment `initial == survivors + fled + killed`, per side the
//! sum of `initial` equals the setup's soldiers (the general included) plus
//! the pending reinforcements, and the summary equals the sums.
//!
//! The check itself is `il_cli::checks::result` (T4-050): `il_cli accept`
//! holds a game's scenarios to the same sums.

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
