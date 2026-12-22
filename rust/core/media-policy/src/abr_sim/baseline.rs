//! The checked-in baseline: what today's controllers do on every scenario, and the behaviour
//! every target checks whatever its floating-point library.
//!
//! Adapted from Punktfunk's `abr/sim/baseline.rs` (<https://github.com/punktfunk/punktfunk>,
//! Copyright (c) 2026 unom - Enrico Bühler, used under the MIT license); modified for Rubylight
//! in 2026. The simulator is integer-only and seeded, so the comparison is equality, not a
//! tolerance. A change that moves a cell re-blesses `baseline.tsv` in the same diff
//! (`ABR_SIM_BLESS=1`) and the reviewer reads which rows moved and why.

use super::{HEADER, run, scenarios};

const BASELINE: &str = include_str!("baseline.tsv");

fn table() -> String {
    let mut out = String::from(HEADER);
    for sc in scenarios::all() {
        out.push('\n');
        out.push_str(&run(&sc).row(sc.name));
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> super::super::Metrics {
        let sc = scenarios::all()
            .into_iter()
            .find(|sc| sc.name == name)
            .expect("a scenario of that name");
        run(&sc)
    }

    /// Every cell, compared for equality. `ABR_SIM_BLESS=1` rewrites the file.
    #[test]
    #[cfg_attr(
        not(all(target_os = "windows", target_arch = "x86_64")),
        ignore = "blessed on x86_64 Windows; another libm may move a controller's powf/exp by a bit"
    )]
    fn the_baseline_is_what_todays_controllers_do() {
        let got = table();
        if std::env::var("ABR_SIM_BLESS").is_ok_and(|v| v != "0") {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/abr_sim/baseline.tsv");
            std::fs::write(path, &got).expect("rewrite the baseline");
            return;
        }
        for (want, got) in BASELINE.lines().zip(got.lines()) {
            assert_eq!(want, got, "baseline row moved: re-bless it deliberately");
        }
        assert_eq!(
            BASELINE.lines().count(),
            got.lines().count(),
            "the scenario table and the baseline have different rows"
        );
    }

    #[test]
    fn a_run_is_reproducible() {
        let sc = scenarios::lan_1g();
        assert_eq!(run(&sc), run(&sc));
    }

    #[test]
    fn every_scenario_name_is_unique() {
        let mut names: Vec<_> = scenarios::all().iter().map(|sc| sc.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    /// A link that carries the stream sees exactly the path it took without any controller.
    #[test]
    fn a_clean_wired_link_is_never_touched() {
        let m = by_name("lan_1g");
        assert_eq!((m.cuts, m.lost_10min, m.mean_kbps), (0, 0, 80_000));
        assert_eq!(m.decisions, 0x811c_9dc5, "no decision at all");
    }

    /// Loss FEC repairs is not the rate's doing.
    #[test]
    fn loss_that_fec_repairs_keeps_the_rate() {
        let m = by_name("lan_random_loss");
        assert_eq!(m.cuts, 0);
        assert_eq!(m.mean_kbps, 80_000);
    }

    /// A link that drops under the stream is cut, and the rate comes back once it recovers.
    #[test]
    fn a_blip_is_cut_and_climbed_out_of() {
        let m = by_name("wifi_blip");
        assert!(m.cuts >= 1, "{m:?}");
        assert!(m.to90_s < 99_999, "never back at 90 %: {m:?}");
    }

    /// A stream over its path is held near the path and does not keep the queue full.
    #[test]
    fn a_wall_is_found_and_respected() {
        for name in ["shallow_wall", "deep_buffer"] {
            let m = by_name(name);
            assert!(m.cuts >= 1, "{name}: {m:?}");
            assert!(m.mean_kbps < 75_000, "{name}: {m:?}");
            assert!(m.over_link_pct < 50, "{name}: {m:?}");
        }
    }
}
