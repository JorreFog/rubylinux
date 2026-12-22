//! Minimal pre-encoded black IDR keyframes for `Role::InputOnly` sessions.
//!
//! Stock Moonlight and Voidlink clients launch the Remote Input entry like an
//! ordinary stream and run `moonlight-common-c`'s `VideoReceiveThreadProc`,
//! which terminates the session with `ML_ERROR_NO_VIDEO_TRAFFIC` (-100) after
//! `FIRST_FRAME_TIMEOUT_SEC` if no complete IDR frame ever arrives over UDP.
//! Sending a single minimal 64x64 black keyframe once the client's video peer
//! pings (plus one safety repeat 500 ms later for lossy VPN links, and resends
//! on roam or explicit IDR request) satisfies the client's video receiver with
//! zero GPU usage and zero steady-state bandwidth.

use butterpollo_media_policy::packet::VideoPacketizer;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// Safety repeat delay after the initial black IDR in case UDP packet #1 drops
/// over Wi-Fi or a VPN tunnel (e.g. Meshnet).
const REPEAT_DELAY: Duration = Duration::from_millis(500);

/// Minimal 64x64 Constrained Baseline H.264 8-bit 4:2:0 black IDR (Annex-B: SPS + PPS + IDR).
const H264_8: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xd9, 0x04, 0x26, 0xc0, 0x44, 0x00, 0x00, 0x03,
    0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x48, 0x99, 0x20, 0x00, 0x00, 0x00, 0x01, 0x68,
    0xcb, 0x83, 0xcb, 0x20, 0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x0a, 0xf2, 0x62, 0x80, 0x00,
    0xa7, 0xbc, 0x9c, 0x9c, 0x9d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5e,
];

/// Minimal 64x64 Main-profile HEVC 8-bit 4:2:0 black IDR (Annex-B: VPS + SPS + PPS + IDR).
const HEVC_8: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00,
    0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x98, 0x09, 0x00, 0x00, 0x00, 0x01,
    0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x1e, 0xa0, 0x20, 0x81, 0x05, 0x96, 0x56, 0x69, 0x24, 0xca, 0xf0, 0x16, 0x80, 0x80, 0x00,
    0x00, 0x03, 0x00, 0x80, 0x00, 0x00, 0x0c, 0x84, 0x00, 0x00, 0x00, 0x01, 0x44, 0x01, 0xc1, 0x72,
    0xb4, 0x22, 0x40, 0x00, 0x00, 0x01, 0x28, 0x01, 0xaf, 0x1d, 0x80, 0xf7, 0x01, 0x5b, 0xff, 0xf2,
    0x4e, 0xfe, 0xcc, 0xf0,
];

/// Minimal 64x64 Main10-profile HEVC 10-bit 4:2:0 black IDR (Annex-B: VPS + SPS + PPS + IDR).
const HEVC_10: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x02, 0x20, 0x00, 0x00, 0x03, 0x00,
    0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x98, 0x09, 0x00, 0x00, 0x00, 0x01,
    0x42, 0x01, 0x01, 0x02, 0x20, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03,
    0x00, 0x1e, 0xa0, 0x20, 0x81, 0x04, 0xd9, 0x65, 0x66, 0x92, 0x4c, 0xaf, 0x01, 0x68, 0x08, 0x00,
    0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x40, 0x00, 0x00, 0x00, 0x01, 0x44, 0x01,
    0xc1, 0x72, 0xb4, 0x22, 0x40, 0x00, 0x00, 0x01, 0x28, 0x01, 0xaf, 0x1d, 0x80, 0xf7, 0x01, 0x5b,
    0xff, 0xf2, 0x4e, 0xfe, 0xcc, 0xf0,
];

/// Minimal 64x64 Main-profile AV1 8-bit 4:2:0 black keyframe OBU (Temporal Delimiter + SeqHdr + Frame).
const AV1_8: &[u8] = &[
    0x12, 0x00, 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x02, 0xaf, 0xff, 0x9b, 0x5f, 0x20, 0x08, 0x32, 0x0e,
    0x10, 0x00, 0xc0, 0x00, 0x00, 0x02, 0x80, 0x00, 0x00, 0x0a, 0x05, 0x77, 0x64, 0x80,
];

/// Minimal 64x64 Main-profile AV1 10-bit 4:2:0 black keyframe OBU (Temporal Delimiter + SeqHdr + Frame).
const AV1_10: &[u8] = &[
    0x12, 0x00, 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x02, 0xaf, 0xff, 0x9b, 0x5f, 0x28, 0x08, 0x32, 0x0e,
    0x10, 0x00, 0xc0, 0x00, 0x00, 0x02, 0x80, 0x00, 0x00, 0x0a, 0x05, 0x77, 0x64, 0x80,
];

/// Returns the pre-encoded black keyframe payload for negotiated Moonlight codec `codec`
/// (`0` = H.264, `1` = HEVC, `2` = AV1) and bit depth (`ten_bit`), or `None` for non-standard
/// transports (such as PyroWave).
pub(crate) fn black_idr(codec: u8, ten_bit: bool) -> Option<&'static [u8]> {
    match (codec, ten_bit) {
        (0, _) => Some(H264_8),
        (1, false) => Some(HEVC_8),
        (1, true) => Some(HEVC_10),
        (2, false) => Some(AV1_8),
        (2, true) => Some(AV1_10),
        _ => None,
    }
}

/// Tracks whether an input-only session should emit a minimal black IDR frame over UDP.
pub(crate) struct InputOnlyVideo {
    packetizer: VideoPacketizer,
    payload: &'static [u8],
    started: Instant,
    last_peer: Option<SocketAddr>,
    repeat_at: Option<Instant>,
}

impl InputOnlyVideo {
    pub(crate) fn new(
        codec: u8,
        ten_bit: bool,
        packet_size: usize,
        min_fec: usize,
        key: Option<[u8; 16]>,
        started: Instant,
    ) -> Option<Self> {
        let payload = black_idr(codec, ten_bit)?;
        Some(Self {
            packetizer: VideoPacketizer {
                sequence: 0,
                iv_counter: 0,
                frame: 1,
                packet_size: packet_size.max(64),
                fec_percent: 20,
                min_fec,
                key,
            },
            payload,
            started,
            last_peer: None,
            repeat_at: None,
        })
    }

    /// Returns RTP packets to transmit now when `peer` first arrives, roams, reaches the
    /// one-shot safety repeat deadline, or explicitly requests an IDR.
    pub(crate) fn poll(
        &mut self,
        now: Instant,
        peer: Option<SocketAddr>,
        idr_requested: bool,
    ) -> anyhow::Result<Option<(SocketAddr, Vec<Vec<u8>>)>> {
        let Some(peer) = peer else {
            return Ok(None);
        };
        let peer_changed = self.last_peer != Some(peer);
        let repeat_due = self.repeat_at.is_some_and(|at| now >= at);
        if !peer_changed && !repeat_due && !idr_requested {
            return Ok(None);
        }
        if peer_changed {
            self.last_peer = Some(peer);
            self.repeat_at = Some(now + REPEAT_DELAY);
        } else if repeat_due {
            self.repeat_at = None;
        }
        let timestamp =
            (now.saturating_duration_since(self.started).as_secs_f64() * 90_000.0) as u64 as u32;
        let packets = self.packetizer.encode(self.payload, true, timestamp, 0)?;
        Ok(Some((peer, packets)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_idr_covers_all_moonlight_codecs_and_packetizes_cleanly() {
        let start = Instant::now();
        let peer: SocketAddr = "127.0.0.1:47998".parse().unwrap();
        for (codec, ten_bit) in [
            (0, false),
            (0, true),
            (1, false),
            (1, true),
            (2, false),
            (2, true),
        ] {
            let bytes = black_idr(codec, ten_bit).expect("supported codec");
            if codec == 0 || codec == 1 {
                assert_eq!(&bytes[..4], &[0, 0, 0, 1], "Annex-B start code");
            } else {
                assert_eq!(&bytes[..2], &[0x12, 0x00], "AV1 Temporal Delimiter OBU");
            }
            for key in [None, Some([0x42u8; 16])] {
                let mut video = InputOnlyVideo::new(codec, ten_bit, 1392, 2, key, start).unwrap();
                // No video peer yet (e.g. Nightjar input-only): sends nothing.
                assert!(video.poll(start, None, true).unwrap().is_none());
                // First video ping arrives (e.g. Voidlink / Moonlight iOS): emits black IDR.
                let (dest, pkts) = video
                    .poll(start + Duration::from_millis(20), Some(peer), false)
                    .unwrap()
                    .expect("initial black IDR");
                assert_eq!(dest, peer);
                assert!(!pkts.is_empty());
                // Silent before the 500 ms safety repeat.
                assert!(
                    video
                        .poll(start + Duration::from_millis(200), Some(peer), false)
                        .unwrap()
                        .is_none()
                );
                // Emits one safety repeat at +500 ms.
                let (_, repeat_pkts) = video
                    .poll(start + Duration::from_millis(530), Some(peer), false)
                    .unwrap()
                    .expect("safety repeat IDR");
                assert!(!repeat_pkts.is_empty());
                // Completely silent afterward unless client requests IDR or roams.
                assert!(
                    video
                        .poll(start + Duration::from_secs(60), Some(peer), false)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    video
                        .poll(start + Duration::from_secs(61), Some(peer), true)
                        .unwrap()
                        .is_some()
                );
                let roamed: SocketAddr = "127.0.0.1:48000".parse().unwrap();
                let (dest2, _) = video
                    .poll(start + Duration::from_secs(62), Some(roamed), false)
                    .unwrap()
                    .expect("roamed peer IDR");
                assert_eq!(dest2, roamed);
            }
        }
        assert!(black_idr(3, false).is_none());
    }
}
