//! Deterministic ABR and pacing regression simulator: Rubylight's own controllers in a closed
//! loop with models of the link, the host's sender and the client's reports.
//!
//! Adapted from Punktfunk's `abr/sim` (<https://github.com/punktfunk/punktfunk>, Copyright (c)
//! 2026 unom - Enrico Bühler, used under the MIT license); modified for Rubylight in 2026. The
//! method is Punktfunk's: integer arithmetic (kbps, bytes, µs) and an inline splitmix64 seeded
//! per scenario, a 1 ms tick, an `Instant` that is `base + Duration`, a table of recorded and
//! modelled links ([`scenarios`]), and a checked-in numeric baseline ([`baseline`]) compared
//! for equality. What runs in the loop is Rubylight's: [`LinkRate`] (loss after FEC, standing
//! queues and probes, over [`WireBudget`]), the packet-level [`Congestion`] controller fed
//! per-packet arrival feedback, the route pacing of [`network_pacing::rate_bps`] (Wi-Fi keeps
//! twice the bitrate, a wired route 800 Mbps) or the controller's own pace, and Moonlight's
//! FEC block layout from [`VideoPacketizer`].
//!
//! Nothing here changes production behaviour. The controllers are the fixed point: a change
//! that moves a cell re-blesses `baseline.tsv` in the same diff
//! (`ABR_SIM_BLESS=1 python tools/dev.py cargo -- test -p butterpollo-media-policy --lib
//! abr_sim`) and the reviewer reads which rows moved and why.
//!
//! The controllers keep a few floating-point terms (`powf`, `exp`), whose last bit may differ
//! on another C library: the baseline is compared on x86_64 Windows, where the host builds and
//! where it was blessed; every target still checks that a run is reproducible and the
//! behavioural assertions in [`baseline`].

mod baseline;
mod link;
mod scenarios;

use std::time::{Duration, Instant};

use crate::adaptive_bitrate::WireBudget;
use crate::congestion::{self, Congestion, Feedback, PacketResult};
use crate::link_rate::{self, LinkRate};
use crate::network_pacing;
use crate::packet::VideoPacketizer;
use crate::rtsp::{FEC_STATUS_FEATURE, Negotiated};
use link::{Fate, Link, LinkCfg};
use rubylight_wire::fec_status::Status;

/// The FEC share every simulated stream sends with.
const FEC: usize = 20;
/// Payload bytes per video packet, and the bytes each one puts on the wire (payload, video
/// header, encryption tag and IPv6/UDP framing).
const PACKET_SIZE: usize = 1024;
const DATAGRAM: u64 = 1024 + 16 + 86;
/// How often the stream tick runs the controllers, and how often the client pings.
const TICK_MS: u64 = 8;
const PING_MS: u64 = 100;
/// A frame that would wait this long behind the send thread's backlog is abandoned: the
/// host's own send loss (`LinkRate::on_send_loss`).
const SEND_BACKLOG_US: u64 = 100_000;

/// splitmix64: one word of state, no dependency, identical everywhere.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform over `0..n`.
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next_u64() % n }
    }

    fn chance_ppm(&mut self, ppm: u32) -> bool {
        self.below(1_000_000) < u64::from(ppm)
    }
}

/// What the source hands the encoder until `until_ms`.
#[derive(Clone, Copy, Debug)]
struct ContentPhase {
    until_ms: u64,
    /// Share of the per-frame allowance a frame fills.
    fill_pct: u32,
    /// Still picture: frames are a few packets and the controllers are told it is idle.
    idle: bool,
}

impl Default for ContentPhase {
    fn default() -> Self {
        ContentPhase {
            until_ms: u64::MAX,
            fill_pct: 90,
            idle: false,
        }
    }
}

/// The stream the host sends: what the client negotiated, and which controllers run.
#[derive(Clone, Debug)]
struct StreamCfg {
    requested_kbps: u32,
    width: u32,
    height: u32,
    fps: u32,
    /// The client's route is Wi-Fi (`clientWireless`): route pacing keeps twice the bitrate.
    wireless: bool,
    /// `link_rate_adaptation` (on by default).
    link_rate: bool,
    /// `congestion_control` with 0x5547 arrival feedback.
    congestion: bool,
    content: Vec<ContentPhase>,
    /// Frame sizes vary ± this much.
    size_jitter_pct: u32,
    /// The stream's first keyframe, in percent of an ordinary frame.
    keyframe_pct: u32,
    /// A long-term reference repair answering a reference invalidation, in percent of an
    /// ordinary frame: it predicts from an older picture, so it codes more than one frame of
    /// change. The host answers invalidations with these, not keyframes (`ltr.rs`).
    repair_pct: u32,
    /// Delay from a frame's last packet to the host reading the client's report.
    feedback_ms: u64,
}

impl Default for StreamCfg {
    fn default() -> Self {
        StreamCfg {
            requested_kbps: 50_000,
            width: 1920,
            height: 1080,
            fps: 60,
            wireless: false,
            link_rate: true,
            congestion: false,
            content: vec![ContentPhase::default()],
            size_jitter_pct: 20,
            keyframe_pct: 300,
            repair_pct: 150,
            feedback_ms: 2,
        }
    }
}

struct Scenario {
    name: &'static str,
    seed: u64,
    duration_ms: u64,
    link: LinkCfg,
    stream: StreamCfg,
    /// The encoder rate this link can hold, and the time from which the run is judged on
    /// reaching 90 % of it (`to90_s`): the start, or the last time capacity came back.
    achievable_kbps: u32,
    recover_from_ms: u64,
}

/// What one run did, every figure an integer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Metrics {
    mean_kbps: u32,
    delivered_kbps: u32,
    to90_s: u64,
    cuts: u32,
    probes: u32,
    failed_probes: u32,
    lost_10min: u64,
    queue_p95_ms: u64,
    over_link_pct: u32,
    decisions: u32,
}

const HEADER: &str = "scenario\tmean_kbps\tdelivered_kbps\tto90_s\tcuts\tprobes\tfailed_probes\tlost_10min\tqueue_p95_ms\tover_link_pct\tdecisions_fnv1a";

impl Metrics {
    fn row(&self, name: &str) -> String {
        format!(
            "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:08x}",
            self.mean_kbps,
            self.delivered_kbps,
            self.to90_s,
            self.cuts,
            self.probes,
            self.failed_probes,
            self.lost_10min,
            self.queue_p95_ms,
            self.over_link_pct,
            self.decisions,
        )
    }
}

/// 32-bit FNV-1a over every decision a controller logged: when, which, what and to where.
struct Fnv(u32);

impl Fnv {
    fn new() -> Self {
        Fnv(0x811c_9dc5)
    }

    fn eat(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u32::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0193);
        }
    }
}

/// A client report on its way to the host.
enum Report {
    Status(Status),
    /// The client could not rebuild the frame: Moonlight asks for a reference invalidation.
    Lost(u32),
    Arrivals(Vec<PacketResult>),
}

/// The client's reports in flight, delivered in due order (ties in the order sent).
#[derive(Default)]
struct Inbox {
    queue: Vec<(u64, u64, Report)>,
    seq: u64,
}

impl Inbox {
    fn push(&mut self, due_us: u64, report: Report) {
        self.seq += 1;
        self.queue.push((due_us, self.seq, report));
    }

    fn take_due(&mut self, now_us: u64, out: &mut Vec<Report>) {
        if !self.queue.iter().any(|(due, _, _)| *due <= now_us) {
            return;
        }
        self.queue.sort_by_key(|(due, seq, _)| (*due, *seq));
        let split = self.queue.partition_point(|(due, _, _)| *due <= now_us);
        out.extend(self.queue.drain(..split).map(|(_, _, report)| report));
    }
}

fn negotiated(stream: &StreamCfg) -> Negotiated {
    Negotiated {
        width: stream.width,
        height: stream.height,
        fps: stream.fps,
        bitrate_kbps: stream.requested_kbps,
        packet_size: PACKET_SIZE,
        client_wireless: stream.wireless,
        moonlight_features: FEC_STATUS_FEATURE,
        ..Default::default()
    }
}

/// The congestion controller as `congestion::Control` builds it: video wire bps of the floor
/// and the requested rate, with the headroom [`WireBudget::encoder_kbps`] takes back.
struct Cc {
    cc: Congestion,
    budget: WireBudget,
    floor_kbps: u32,
    ceiling_kbps: u32,
    wanted: Option<u32>,
    pace_bps: Option<u64>,
}

impl Cc {
    fn new(stream: &Negotiated, period: Duration) -> Self {
        let ceiling = stream.bitrate_kbps.max(1);
        let floor = congestion::FLOOR_KBPS.min(ceiling);
        let budget = WireBudget::of(stream);
        let (min, max) = Self::bounds(&budget, floor, ceiling, period);
        let mut cc = Congestion::new(min, max);
        cc.set_frame_period(period);
        Cc {
            cc,
            budget,
            floor_kbps: floor,
            ceiling_kbps: ceiling,
            wanted: None,
            pace_bps: None,
        }
    }

    fn bounds(budget: &WireBudget, floor: u32, ceiling: u32, period: Duration) -> (u64, u64) {
        let video = |kbps| {
            budget
                .total_bps(kbps, FEC, period)
                .saturating_sub(budget.audio_bps)
        };
        (video(floor), video(ceiling))
    }

    fn tick(&mut self, now_us: u64, rtt: Duration, period: Duration) {
        let decision = self.cc.tick(now_us, rtt, FEC as u32);
        let (budget, floor, ceiling) = (self.budget, self.floor_kbps, self.ceiling_kbps);
        self.wanted = decision.video_bps.map(|bps| {
            budget
                .encoder_kbps(bps + budget.audio_bps, ceiling, FEC, period)
                .clamp(floor, ceiling)
        });
        self.pace_bps = decision.pace_bps;
    }
}

/// Everything a run keeps for its metrics.
struct Trace {
    /// `(t_ms, encoder kbps)` per frame.
    frames: Vec<(u64, u32)>,
    lost_frames: u64,
    /// Wire bytes offered and delivered per second.
    offered: Vec<u64>,
    delivered_bytes: u64,
    /// Queue delay every [`PING_MS`], µs.
    queue: Vec<u64>,
    /// Capacity at the middle of every second, kbps.
    capacity: Vec<u32>,
    cuts: u32,
    probes: u32,
    failed_probes: u32,
    decisions: Fnv,
}

fn run(sc: &Scenario) -> Metrics {
    let trace = simulate(sc);
    metrics(sc, &trace)
}

fn simulate(sc: &Scenario) -> Trace {
    let base = Instant::now();
    let at = |us: u64| base + Duration::from_micros(us);
    let stream = negotiated(&sc.stream);
    let period = crate::reconfigure::Mode::of(&stream).period();
    let mut link = Link::new(sc.link.clone(), sc.seed);
    let mut rng = Rng::new(sc.seed ^ 0x5157_0001);
    let mut lr = LinkRate::new(sc.stream.link_rate, &stream, 0, FEC);
    let mut cc = sc.stream.congestion.then(|| Cc::new(&stream, period));
    let requested = sc.stream.requested_kbps;
    let mut encoder_kbps = requested;
    let mut keyframe_due = true;
    let mut repair_due = false;
    let mut rc_debt = 0u64;
    let mut inbox = Inbox::default();
    let mut due = Vec::new();
    let seconds = sc.duration_ms.div_ceil(1_000) as usize;
    let mut t = Trace {
        frames: Vec::new(),
        lost_frames: 0,
        offered: vec![0; seconds],
        delivered_bytes: 0,
        queue: Vec::new(),
        capacity: (0..seconds as u64)
            .map(|s| link.nominal_kbps(s * 1_000 + 500))
            .collect(),
        cuts: 0,
        probes: 0,
        failed_probes: 0,
        decisions: Fnv::new(),
    };
    let fps = u64::from(sc.stream.fps.max(1));
    let mut index: u32 = 0;
    let mut sender_free_us = 0u64;
    for now_ms in 0..sc.duration_ms {
        let now_us = now_ms * 1_000;
        let phase = *sc
            .stream
            .content
            .iter()
            .find(|p| now_ms < p.until_ms)
            .unwrap_or(&sc.stream.content[sc.stream.content.len() - 1]);
        // Every frame due inside this millisecond, at its own µs.
        loop {
            let frame_us = u64::from(index) * 1_000_000 / fps;
            if frame_us >= now_us + 1_000 {
                break;
            }
            index += 1;
            let wire_frame = index;
            let idr = std::mem::take(&mut keyframe_due);
            let repair = !idr && std::mem::take(&mut repair_due);
            let allowance = u64::from(encoder_kbps) * 125 * period.as_micros() as u64 / 1_000_000;
            let jitter = sc.stream.size_jitter_pct;
            let scale = 100 + rng.below(u64::from(2 * jitter) + 1) - u64::from(jitter);
            let mut bytes = if phase.idle {
                1_500
            } else {
                allowance * u64::from(phase.fill_pct) / 100 * scale / 100
            };
            // Rate control holds the average: a large frame is paid back by the next ones,
            // half an allowance a frame at most.
            let big_pct = if idr {
                sc.stream.keyframe_pct
            } else if repair {
                sc.stream.repair_pct
            } else {
                0
            };
            if big_pct > 0 {
                let big = bytes.max(allowance) * u64::from(big_pct) / 100;
                rc_debt += big.saturating_sub(bytes);
                bytes = big;
            } else {
                let pay = rc_debt.min(bytes / 2);
                rc_debt -= pay;
                bytes -= pay;
            }
            let packetizer = VideoPacketizer {
                sequence: 0,
                frame: wire_frame,
                iv_counter: 0,
                packet_size: PACKET_SIZE,
                fec_percent: FEC,
                min_fec: 0,
                key: None,
            };
            let layout = packetizer.block_layout(bytes.max(1) as usize);
            let packets: u64 = layout.iter().map(|(d, p)| (d + p) as u64).sum();
            let pace_bps = cc.as_ref().and_then(|c| c.pace_bps).unwrap_or_else(|| {
                let needed =
                    network_pacing::video_wire_rate_bps(&packetizer, encoder_kbps, period, true);
                network_pacing::rate_bps(0, encoder_kbps, 0, sc.stream.wireless, needed)
            });
            let gap_us = DATAGRAM * 8 * 1_000_000 / pace_bps.max(1);
            t.frames.push((frame_us / 1_000, encoder_kbps));
            if sender_free_us > frame_us + SEND_BACKLOG_US {
                // Too far behind the send thread: nothing of it leaves, the client loses it
                // and the host recovers it as its own send loss.
                lr.on_sent(wire_frame, 0, 0, at(frame_us));
                lr.on_send_loss(wire_frame, at(frame_us));
                t.lost_frames += 1;
                keyframe_due = true;
                continue;
            }
            lr.on_sent(
                wire_frame,
                packets as u32,
                (packets * DATAGRAM) as u32,
                at(frame_us),
            );
            if idr {
                lr.on_keyframe_sent(wire_frame, at(frame_us));
            }
            t.offered[(frame_us / 1_000_000) as usize % seconds] += packets * DATAGRAM;
            let mut results = Vec::with_capacity(packets as usize);
            let mut last_arrival = frame_us;
            let mut complete = true;
            // The send thread is serial: a frame starts once the one before has left.
            let mut send_us = frame_us.max(sender_free_us);
            let blocks = layout.len() as u8;
            for (block, &(data, parity)) in layout.iter().enumerate() {
                let (mut got_data, mut got_parity) = (0u16, 0u16);
                for i in 0..data + parity {
                    let sent_us = send_us;
                    send_us += gap_us;
                    let fate = link.offer(sent_us, DATAGRAM);
                    let arrival = match fate {
                        Fate::Arrived(us) => {
                            last_arrival = last_arrival.max(us);
                            t.delivered_bytes += DATAGRAM;
                            if i < data {
                                got_data += 1;
                            } else {
                                got_parity += 1;
                            }
                            Some(us)
                        }
                        Fate::Lost | Fate::Refused => None,
                    };
                    results.push(PacketResult {
                        sent_us,
                        arrival_us: arrival,
                        wire_bytes: DATAGRAM as u32,
                    });
                }
                let received = got_data + got_parity;
                if usize::from(received) < data {
                    complete = false;
                }
                // Moonlight reports a block that lost packets, unless it lost all of them.
                if usize::from(received) < data + parity && received > 0 {
                    let status = Status {
                        frame: wire_frame,
                        highest_received: 0,
                        next_contiguous: 0,
                        missing_before_highest: 0,
                        data: data as u16,
                        parity: parity as u16,
                        received_data: got_data,
                        received_parity: got_parity,
                        percentage: FEC as u8,
                        block: block as u8,
                        blocks,
                    };
                    inbox.push(
                        last_arrival + sc.stream.feedback_ms * 1_000,
                        Report::Status(status),
                    );
                }
            }
            let report_at = last_arrival.max(frame_us + period.as_micros() as u64)
                + sc.stream.feedback_ms * 1_000;
            sender_free_us = send_us;
            if !complete {
                t.lost_frames += 1;
                inbox.push(report_at, Report::Lost(wire_frame));
            }
            if cc.is_some() {
                inbox.push(report_at, Report::Arrivals(results));
            }
        }
        // Reports that reached the host.
        due.clear();
        inbox.take_due(now_us, &mut due);
        for report in due.drain(..) {
            match report {
                Report::Status(status) => {
                    lr.on_status(&status, at(now_us));
                    if lr.frame_lost(&status) {
                        lr.on_unrecoverable(status.frame, false, at(now_us));
                    }
                }
                Report::Lost(frame) => {
                    // The host answers the invalidation with a long-term reference repair.
                    lr.on_invalidation(u64::from(frame), u64::from(frame), true, at(now_us));
                    repair_due = true;
                }
                Report::Arrivals(packets) => {
                    if let Some(c) = cc.as_mut() {
                        let feedback = Feedback {
                            packets: &packets,
                            stride: 1,
                            late: 0,
                            skipped: 0,
                        };
                        c.cc.on_feedback(now_us, feedback, 16 + packets.len() * 2);
                    }
                }
            }
        }
        let rtt = Duration::from_micros(
            2 * link.base_delay_us() + link.queue_us(now_us) + sc.stream.feedback_ms * 1_000,
        );
        if now_ms % PING_MS == 0 {
            lr.on_ping(at(now_us), &[4, 0, 0, 0, 0, 0, 0, 0]);
            t.queue.push(link.queue_us(now_us));
        }
        if now_ms % TICK_MS == 0 {
            let limited = lr.tick(at(now_us), rtt, FEC, period, encoder_kbps, !phase.idle);
            if let Some(change) = lr.take_change() {
                use link_rate::ChangeKind;
                match change.kind {
                    ChangeKind::StepDown | ChangeKind::Floor => t.cuts += 1,
                    ChangeKind::Probe => t.probes += 1,
                    ChangeKind::ProbeFailed => t.failed_probes += 1,
                    ChangeKind::EncoderFloor | ChangeKind::Full => {}
                }
                t.decisions.eat(&now_ms.to_le_bytes());
                t.decisions
                    .eat(format!("lr {:?} {}", change.kind, change.to_kbps).as_bytes());
            }
            let mut wanted = limited.unwrap_or(requested);
            if let Some(c) = cc.as_mut() {
                c.tick(now_us, rtt, period);
                if let Some(change) = c.cc.take_change() {
                    if matches!(
                        change.kind,
                        congestion::ChangeKind::Overuse | congestion::ChangeKind::Loss
                    ) {
                        t.cuts += 1;
                    }
                    t.decisions.eat(&now_ms.to_le_bytes());
                    t.decisions
                        .eat(format!("cc {:?} {}", change.kind, change.to_bps / 1_000).as_bytes());
                }
                if let Some(kbps) = c.wanted {
                    wanted = wanted.min(kbps);
                }
            }
            encoder_kbps = wanted;
        }
    }
    t
}

fn metrics(sc: &Scenario, t: &Trace) -> Metrics {
    let frames = t.frames.len().max(1) as u64;
    let mean_kbps = (t.frames.iter().map(|(_, k)| u64::from(*k)).sum::<u64>() / frames) as u32;
    let target = u64::from(sc.achievable_kbps) * 9 / 10;
    let to90_s = t
        .frames
        .iter()
        .find(|(ms, kbps)| *ms >= sc.recover_from_ms && u64::from(*kbps) >= target)
        .map_or(99_999, |(ms, _)| (ms - sc.recover_from_ms) / 1_000);
    let mut queue = t.queue.clone();
    queue.sort_unstable();
    let queue_p95_ms = queue
        .get((queue.len() * 95 / 100).min(queue.len().saturating_sub(1)))
        .map_or(0, |us| us / 1_000);
    let over = t
        .offered
        .iter()
        .zip(&t.capacity)
        .filter(|(bytes, kbps)| **bytes * 8 > u64::from(**kbps) * 1_000)
        .count();
    Metrics {
        mean_kbps,
        delivered_kbps: (t.delivered_bytes * 8 / sc.duration_ms.max(1)) as u32,
        to90_s,
        cuts: t.cuts,
        probes: t.probes,
        failed_probes: t.failed_probes,
        lost_10min: t.lost_frames * 600_000 / sc.duration_ms.max(1),
        queue_p95_ms,
        over_link_pct: (over * 100 / t.offered.len().max(1)) as u32,
        decisions: t.decisions.0,
    }
}
