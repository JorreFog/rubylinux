//! The simulator's scenario table: recorded links and modelled cases, each sized from the
//! reading or field note named beside it.
//!
//! Adapted from Punktfunk's `abr/sim/scenarios.rs` (<https://github.com/punktfunk/punktfunk>,
//! Copyright (c) 2026 unom - Enrico Bühler, used under the MIT license); modified for Rubylight
//! in 2026: Rubylight's stream shapes and the link cases its own controller notes describe.

use super::link::LinkCfg;
use super::{ContentPhase, Scenario, StreamCfg};

/// Every scenario, in baseline order. A new row goes at the end, so older rows keep their place.
pub(super) fn all() -> Vec<Scenario> {
    vec![
        lan_1g(),
        lan_10g_4k120(),
        lan_random_loss(),
        lan_burst_loss(),
        wifi_good(),
        wifi_airtime_stalls(),
        wifi_good_congestion(),
        wifi_blip(),
        wan_wg_12(),
        lte_variable(),
        shallow_wall(),
        deep_buffer(),
        cross_traffic_congestion(),
        static_then_motion(),
    ]
}

/// A wired 1080p60 stream on 1 GbE: the link is never the limit and nothing may move.
pub(super) fn lan_1g() -> Scenario {
    Scenario {
        name: "lan_1g",
        seed: 0x52_4C00,
        duration_ms: 60_000,
        link: LinkCfg {
            capacity: vec![(0, 1_000_000)],
            buffer_ms: 20,
            base_delay_ms: 1,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 80_000,
            ..StreamCfg::default()
        },
        achievable_kbps: 80_000,
        recover_from_ms: 0,
    }
}

/// 4K120 at 300 Mbps over 10 GbE.
fn lan_10g_4k120() -> Scenario {
    Scenario {
        name: "lan_10g_4k120",
        seed: 0x52_4C01,
        duration_ms: 30_000,
        link: LinkCfg {
            capacity: vec![(0, 10_000_000)],
            buffer_ms: 10,
            base_delay_ms: 1,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 300_000,
            width: 3840,
            height: 2160,
            fps: 120,
            ..StreamCfg::default()
        },
        achievable_kbps: 300_000,
        recover_from_ms: 0,
    }
}

/// 1 % random loss on a link with room: 20 % FEC repairs it, so the rate must hold.
fn lan_random_loss() -> Scenario {
    let mut sc = lan_1g();
    sc.name = "lan_random_loss";
    sc.seed = 0x52_4C02;
    sc.link.loss_ppm = 10_000;
    sc
}

/// Short bursts (about five packets) on 1 GbE: a burst longer than a block's parity loses a
/// frame, which is the recovery path's to answer and not a reason to stay cut.
fn lan_burst_loss() -> Scenario {
    let mut sc = lan_1g();
    sc.name = "lan_burst_loss";
    sc.seed = 0x52_4C03;
    sc.link.burst_in_ppm = 150;
    sc.link.burst_out_ppm = 200_000;
    sc.link.burst_loss_ppm = 600_000;
    sc
}

/// One wireless 1080p60 client on good 5 GHz Wi-Fi: 300 Mbps, a 60 ms aggregation queue and a
/// 100 ms airtime stall every 25 s (Punktfunk's C2 calibration).
fn wifi_good() -> Scenario {
    Scenario {
        name: "wifi_good",
        seed: 0x52_5700,
        duration_ms: 70_000,
        link: LinkCfg {
            capacity: vec![(0, 300_000)],
            buffer_ms: 60,
            base_delay_ms: 3,
            stall_every_ms: 25_000,
            stall_ms: 100,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 150_000,
            wireless: true,
            ..StreamCfg::default()
        },
        achievable_kbps: 150_000,
        recover_from_ms: 0,
    }
}

/// A busy channel: a 60 ms airtime stall every five seconds.
fn wifi_airtime_stalls() -> Scenario {
    let mut sc = wifi_good();
    sc.name = "wifi_airtime_stalls";
    sc.seed = 0x52_5701;
    sc.link.capacity = vec![(0, 200_000)];
    sc.link.stall_every_ms = 5_000;
    sc.link.stall_ms = 60;
    sc
}

/// [`wifi_good`] with packet-level congestion control and its pacing.
fn wifi_good_congestion() -> Scenario {
    let mut sc = wifi_good();
    sc.name = "wifi_good_congestion";
    sc.seed = 0x52_5702;
    sc.stream.congestion = true;
    sc
}

/// The Wi-Fi blip of the 2026-11-17 review: 80 Mbps, 10 Mbps from 20 s to 40 s, then 80
/// again, under a 40 Mbps stream; judged on how soon it is back at 90 %.
fn wifi_blip() -> Scenario {
    Scenario {
        name: "wifi_blip",
        seed: 0x52_5703,
        duration_ms: 90_000,
        link: LinkCfg {
            capacity: vec![(0, 80_000), (20_000, 10_000), (40_000, 80_000)],
            buffer_ms: 50,
            base_delay_ms: 2,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 40_000,
            wireless: true,
            feedback_ms: 20,
            ..StreamCfg::default()
        },
        achievable_kbps: 40_000,
        recover_from_ms: 40_000,
    }
}

/// A WireGuard tunnel: 12.5 Mbps wandering ±30 % every three minutes behind 450 ms of queue,
/// 0.7 % loss (Punktfunk's C5, from three nights of a reporter's wall at 12.0-12.6 Mbps).
fn wan_wg_12() -> Scenario {
    Scenario {
        name: "wan_wg_12",
        seed: 0x52_5800,
        duration_ms: 180_000,
        link: LinkCfg {
            capacity: vec![(0, 12_500)],
            wander_pct: 30,
            wander_ms: 180_000,
            buffer_ms: 450,
            base_delay_ms: 10,
            loss_ppm: 7_000,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 20_000,
            feedback_ms: 20,
            ..StreamCfg::default()
        },
        achievable_kbps: 7_500,
        recover_from_ms: 0,
    }
}

/// A cell between 2.5 and 50 Mbps with handover stalls and bursts (Punktfunk's
/// `lte_variable`).
fn lte_variable() -> Scenario {
    Scenario {
        name: "lte_variable",
        seed: 0x52_5801,
        duration_ms: 180_000,
        link: LinkCfg {
            capacity: vec![
                (0, 30_000),
                (40_000, 8_000),
                (75_000, 50_000),
                (110_000, 2_500),
                (140_000, 18_000),
            ],
            wander_pct: 20,
            wander_ms: 20_000,
            buffer_ms: 250,
            base_delay_ms: 30,
            loss_ppm: 3_000,
            burst_in_ppm: 50,
            burst_out_ppm: 100_000,
            burst_loss_ppm: 800_000,
            stall_every_ms: 30_000,
            stall_ms: 250,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 20_000,
            wireless: true,
            feedback_ms: 20,
            ..StreamCfg::default()
        },
        achievable_kbps: 10_000,
        recover_from_ms: 140_000,
    }
}

/// A policer: 50 Mbps with 8 ms of queue under a 75 Mbps stream, so an overshoot shows as
/// loss with the delay flat.
fn shallow_wall() -> Scenario {
    Scenario {
        name: "shallow_wall",
        seed: 0x52_5802,
        duration_ms: 120_000,
        link: LinkCfg {
            capacity: vec![(0, 50_000)],
            buffer_ms: 8,
            base_delay_ms: 2,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 75_000,
            feedback_ms: 20,
            ..StreamCfg::default()
        },
        achievable_kbps: 35_000,
        recover_from_ms: 0,
    }
}

/// The same 50 Mbps wall behind 400 ms of buffer: a standing queue long before any loss
/// (the 2026-11-17 sim's 400 ms at 50 Mbit/s).
fn deep_buffer() -> Scenario {
    let mut sc = shallow_wall();
    sc.name = "deep_buffer";
    sc.seed = 0x52_5803;
    sc.link.buffer_ms = 400;
    sc
}

/// 100 Mbps shared with 40 Mbps of someone else's traffic, congestion control on.
fn cross_traffic_congestion() -> Scenario {
    Scenario {
        name: "cross_traffic_congestion",
        seed: 0x52_5804,
        duration_ms: 90_000,
        link: LinkCfg {
            capacity: vec![(0, 100_000)],
            buffer_ms: 100,
            base_delay_ms: 5,
            cross_kbps: 40_000,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 80_000,
            congestion: true,
            feedback_ms: 10,
            ..StreamCfg::default()
        },
        achievable_kbps: 40_000,
        recover_from_ms: 0,
    }
}

/// A desktop left still for 20 s on a 30 Mbps path under a 50 Mbps stream, then a game: loss
/// while the picture is still must not cost the bitrate the game needs.
fn static_then_motion() -> Scenario {
    Scenario {
        name: "static_then_motion",
        seed: 0x52_5805,
        duration_ms: 60_000,
        link: LinkCfg {
            capacity: vec![(0, 30_000)],
            buffer_ms: 50,
            base_delay_ms: 2,
            ..LinkCfg::default()
        },
        stream: StreamCfg {
            requested_kbps: 50_000,
            content: vec![
                ContentPhase {
                    until_ms: 20_000,
                    idle: true,
                    ..ContentPhase::default()
                },
                ContentPhase::default(),
            ],
            feedback_ms: 5,
            ..StreamCfg::default()
        },
        achievable_kbps: 20_000,
        recover_from_ms: 20_000,
    }
}
