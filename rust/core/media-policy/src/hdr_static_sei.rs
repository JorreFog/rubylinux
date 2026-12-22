//! Static HDR10 bitstream metadata (SMPTE ST 2086 mastering display colour volume
//! and CTA-861.3 content light level) for HEVC Annex B prefix SEIs and AV1 metadata
//! OBUs.
//!
//! Ensures HDR10 PQ keyframes carry in-band static mastering metadata even when a
//! hardware encoder path (such as NVENC on D3D12 or pre-13.0 drivers) omits it
//! despite configuration flags, preventing client decoders that ignore out-of-band
//! `KEY_HDR_STATIC_INFO` (such as NVIDIA Tegra `OMX.Nvidia.h265.decode`,
//! `nightjar#7`) from restarting after 60 frames and dropping SMPTE 2086 output.

use crate::hdr::Metadata;
use crate::hdr_dynamic::{self, Codec};

const HEVC_PREFIX_SEI: u8 = 39;
const HEVC_LAST_VCL: u8 = 31;
/// ITU-T H.265 D.2.28 `mastering_display_colour_volume`.
pub const HEVC_SEI_MASTERING_DISPLAY: usize = 137;
/// ITU-T H.265 D.2.35 `content_light_level_info`.
pub const HEVC_SEI_CONTENT_LIGHT_LEVEL: usize = 144;

const OBU_FRAME_HEADER: u8 = 3;
const OBU_TILE_GROUP: u8 = 4;
const OBU_METADATA: u8 = 5;
const OBU_FRAME: u8 = 6;
const OBU_REDUNDANT_FRAME_HEADER: u8 = 7;
/// AV1 6.7.3 `METADATA_TYPE_HDR_CLL`.
pub const AV1_METADATA_HDR_CLL: u64 = 1;
/// AV1 6.7.4 `METADATA_TYPE_HDR_MDCV`.
pub const AV1_METADATA_HDR_MDCV: u64 = 2;

/// Builds an Annex B HEVC prefix SEI NAL unit carrying ITU-T H.265 D.2.28
/// `mastering_display_colour_volume` (`payloadType = 137`).
///
/// H.265 Table D.28 orders primaries as Green, Blue, Red (`c = 0, 1, 2`), while
/// [`Metadata::primaries`] stores Red, Green, Blue.
pub fn hevc_mastering_display_sei(metadata: &Metadata) -> Vec<u8> {
    let mut payload = Vec::with_capacity(24);
    for point in [
        metadata.primaries[1], // Green (c = 0)
        metadata.primaries[2], // Blue  (c = 1)
        metadata.primaries[0], // Red   (c = 2)
        metadata.white,
    ] {
        payload.extend_from_slice(&point[0].to_be_bytes());
        payload.extend_from_slice(&point[1].to_be_bytes());
    }
    let max_luma = u32::from(metadata.maximum_nits).saturating_mul(10_000);
    let min_luma = u32::from(metadata.minimum);
    payload.extend_from_slice(&max_luma.to_be_bytes());
    payload.extend_from_slice(&min_luma.to_be_bytes());
    hevc_prefix_sei(HEVC_SEI_MASTERING_DISPLAY, &payload)
}

/// Builds an Annex B HEVC prefix SEI NAL unit carrying ITU-T H.265 D.2.35
/// `content_light_level_info` (`payloadType = 144`).
pub fn hevc_content_light_level_sei(metadata: &Metadata) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4);
    payload.extend_from_slice(&metadata.max_cll.to_be_bytes());
    payload.extend_from_slice(&metadata.max_fall.to_be_bytes());
    hevc_prefix_sei(HEVC_SEI_CONTENT_LIGHT_LEVEL, &payload)
}

/// Builds an AV1 `OBU_METADATA` carrying AV1 6.7.4 `METADATA_TYPE_HDR_MDCV`
/// (`metadata_type = 2`, RGB primary order, 0.16 chromaticities, 24.8 max / 18.14 min nits).
pub fn av1_mastering_display_obu(metadata: &Metadata) -> Vec<u8> {
    let scale = |value: u16| -> u16 {
        ((u32::from(value) * 65_536 + 25_000) / 50_000).min(u32::from(u16::MAX)) as u16
    };
    let mut payload = Vec::with_capacity(27);
    push_leb128(AV1_METADATA_HDR_MDCV as usize, &mut payload);
    for point in [
        metadata.primaries[0], // Red   (i = 0)
        metadata.primaries[1], // Green (i = 1)
        metadata.primaries[2], // Blue  (i = 2)
        metadata.white,
    ] {
        payload.extend_from_slice(&scale(point[0]).to_be_bytes());
        payload.extend_from_slice(&scale(point[1]).to_be_bytes());
    }
    let max_luma = u32::from(metadata.maximum_nits).saturating_mul(256);
    let min_luma = (u32::from(metadata.minimum) * 16_384 + 5_000) / 10_000;
    payload.extend_from_slice(&max_luma.to_be_bytes());
    payload.extend_from_slice(&min_luma.to_be_bytes());
    payload.push(0x80); // trailing_bits
    av1_metadata_obu(&payload)
}

/// Builds an AV1 `OBU_METADATA` carrying AV1 6.7.3 `METADATA_TYPE_HDR_CLL`
/// (`metadata_type = 1`).
pub fn av1_content_light_level_obu(metadata: &Metadata) -> Vec<u8> {
    let mut payload = Vec::with_capacity(7);
    push_leb128(AV1_METADATA_HDR_CLL as usize, &mut payload);
    payload.extend_from_slice(&metadata.max_cll.to_be_bytes());
    payload.extend_from_slice(&metadata.max_fall.to_be_bytes());
    payload.push(0x80); // trailing_bits
    av1_metadata_obu(&payload)
}

/// Returns whether an Annex B HEVC access unit already contains a prefix SEI message
/// with `target_payload_type` before its first VCL NAL unit.
pub fn hevc_has_prefix_sei(frame: &[u8], target_payload_type: usize) -> bool {
    let mut from = 0;
    let mut rbsp = Vec::new();
    while let Some(code) = find_start_code(frame, from) {
        let Some(&header) = frame.get(code + 3) else {
            return false;
        };
        if header & 0x80 != 0 {
            return false;
        }
        let nal_type = (header >> 1) & 0x3F;
        if nal_type <= HEVC_LAST_VCL {
            return false;
        }
        let body_start = code + 5; // start code (3) + 2-byte HEVC NAL header
        let next = find_start_code(frame, body_start);
        if nal_type == HEVC_PREFIX_SEI && body_start <= frame.len() {
            let mut body_end = next.unwrap_or(frame.len());
            // Strip leading zero bytes that belong to the next four-byte start code.
            while body_end > body_start && frame[body_end - 1] == 0 {
                body_end -= 1;
            }
            unescape(&frame[body_start..body_end], &mut rbsp);
            if sei_rbsp_has_payload(&rbsp, target_payload_type) {
                return true;
            }
        }
        let Some(next) = next else {
            return false;
        };
        from = next;
    }
    false
}

/// Returns whether an AV1 OBU frame (size-delimited OBUs) already contains an
/// `OBU_METADATA` with `target_type` before its first frame/header/tile OBU.
pub fn av1_has_metadata_obu(frame: &[u8], target_type: u64) -> bool {
    let mut at = 0;
    while let Some(&header) = frame.get(at) {
        if header & 0x80 != 0 {
            return false;
        }
        let obu_type = (header >> 3) & 0x0F;
        if matches!(
            obu_type,
            OBU_FRAME_HEADER | OBU_TILE_GROUP | OBU_FRAME | OBU_REDUNDANT_FRAME_HEADER
        ) {
            return false;
        }
        if header & 0x02 == 0 {
            return false;
        }
        let mut payload_start = at + 1 + usize::from(header & 0x04 != 0);
        let Some(size) =
            read_leb128(frame, &mut payload_start).and_then(|s| usize::try_from(s).ok())
        else {
            return false;
        };
        let Some(payload_end) = payload_start
            .checked_add(size)
            .filter(|&end| end <= frame.len())
        else {
            return false;
        };
        if obu_type == OBU_METADATA {
            let mut cursor = payload_start;
            if let Some(kind) = read_leb128(&frame[..payload_end], &mut cursor)
                && kind == target_type
            {
                return true;
            }
        }
        at = payload_end;
    }
    false
}

/// Ensures an HDR10 PQ keyframe carries in-band static mastering display metadata
/// (and content light level when non-zero) for `codec`, splicing only the missing
/// SEI NAL unit(s) or metadata OBU(s) before the first VCL/frame unit.
///
/// Leaves frames untouched and returns `0` when the encoder already embedded the
/// metadata, when `metadata.maximum_nits == 0` and light levels are zero, or when
/// the bitstream has no valid insertion point.
pub fn ensure_static_hdr_metadata(codec: Codec, frame: &mut Vec<u8>, metadata: &Metadata) -> usize {
    let has_light = metadata.max_cll > 0 || metadata.max_fall > 0;
    let units = match codec {
        Codec::Hevc => {
            let need_mastering = metadata.maximum_nits > 0
                && !hevc_has_prefix_sei(frame, HEVC_SEI_MASTERING_DISPLAY);
            let need_light = has_light && !hevc_has_prefix_sei(frame, HEVC_SEI_CONTENT_LIGHT_LEVEL);
            if !need_mastering && !need_light {
                return 0;
            }
            let mut out = Vec::with_capacity(48);
            if need_mastering {
                out.extend_from_slice(&hevc_mastering_display_sei(metadata));
            }
            if need_light {
                out.extend_from_slice(&hevc_content_light_level_sei(metadata));
            }
            out
        }
        Codec::Av1 => {
            let need_mastering =
                metadata.maximum_nits > 0 && !av1_has_metadata_obu(frame, AV1_METADATA_HDR_MDCV);
            let need_light = has_light && !av1_has_metadata_obu(frame, AV1_METADATA_HDR_CLL);
            if !need_mastering && !need_light {
                return 0;
            }
            let mut out = Vec::with_capacity(40);
            if need_mastering {
                out.extend_from_slice(&av1_mastering_display_obu(metadata));
            }
            if need_light {
                out.extend_from_slice(&av1_content_light_level_obu(metadata));
            }
            out
        }
    };
    if hdr_dynamic::splice(codec, frame, &units) {
        units.len()
    } else {
        0
    }
}

fn hevc_prefix_sei(payload_type: usize, payload: &[u8]) -> Vec<u8> {
    let mut rbsp = Vec::with_capacity(payload.len() + 6);
    push_ff_coded(payload_type, &mut rbsp);
    push_ff_coded(payload.len(), &mut rbsp);
    rbsp.extend_from_slice(payload);
    rbsp.push(0x80); // rbsp_trailing_bits
    let mut nal = Vec::with_capacity(6 + rbsp.len() + 4);
    nal.extend_from_slice(&[0, 0, 0, 1, HEVC_PREFIX_SEI << 1, 0x01]);
    hdr_dynamic::escape(&rbsp, &mut nal);
    nal
}

fn av1_metadata_obu(payload: &[u8]) -> Vec<u8> {
    let mut obu = Vec::with_capacity(2 + payload.len());
    obu.push((OBU_METADATA << 3) | 0x02);
    push_leb128(payload.len(), &mut obu);
    obu.extend_from_slice(payload);
    obu
}

fn sei_rbsp_has_payload(rbsp: &[u8], target_payload_type: usize) -> bool {
    let mut pos = 0;
    while pos < rbsp.len() {
        // rbsp_trailing_bits at end of SEI NAL (0x80 followed only by zero bytes).
        if rbsp[pos] == 0x80 && rbsp[pos + 1..].iter().all(|&b| b == 0) {
            break;
        }
        let Some(payload_type) = read_ff_coded(rbsp, &mut pos) else {
            break;
        };
        let Some(payload_size) = read_ff_coded(rbsp, &mut pos) else {
            break;
        };
        let Some(next) = pos.checked_add(payload_size) else {
            break;
        };
        if next > rbsp.len() {
            break;
        }
        if payload_type == target_payload_type {
            return true;
        }
        pos = next;
    }
    false
}

fn unescape(escaped: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(escaped.len());
    let mut zeros = 0u8;
    for &byte in escaped {
        if zeros == 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        out.push(byte);
        zeros = if byte == 0 {
            zeros.saturating_add(1)
        } else {
            0
        };
    }
}

fn find_start_code(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(3)
        .position(|window| window == [0, 0, 1])
        .map(|at| from + at)
}

fn push_ff_coded(mut value: usize, out: &mut Vec<u8>) {
    while value >= 0xFF {
        out.push(0xFF);
        value -= 0xFF;
    }
    out.push(value as u8);
}

fn read_ff_coded(data: &[u8], pos: &mut usize) -> Option<usize> {
    let mut total = 0usize;
    loop {
        let byte = *data.get(*pos)?;
        *pos += 1;
        total = total.checked_add(usize::from(byte))?;
        if byte != 0xFF {
            return Some(total);
        }
    }
}

fn push_leb128(mut value: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn read_leb128(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for index in 0..8 {
        let byte = *data.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7F) << (index * 7);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hevc_idr() -> Vec<u8> {
        let mut frame = Vec::new();
        // VPS (32), SPS (33), PPS (34), IDR_W_RADL (19)
        frame.extend_from_slice(&[0, 0, 0, 1, 32 << 1, 1, 0xAA, 0xBB]);
        frame.extend_from_slice(&[0, 0, 0, 1, 33 << 1, 1, 0xCC, 0xDD]);
        frame.extend_from_slice(&[0, 0, 0, 1, 34 << 1, 1, 0xEE]);
        frame.extend_from_slice(&[0, 0, 0, 1, 19 << 1, 1, 0x11, 0x22, 0x33]);
        frame
    }

    fn sample_av1_keyframe() -> Vec<u8> {
        let mut frame = Vec::new();
        // Temporal delimiter (type 2, size 0) + Sequence header (type 1, size 2) + Frame (type 6, size 3)
        frame.extend_from_slice(&[(2 << 3) | 0x02, 0]);
        frame.extend_from_slice(&[(1 << 3) | 0x02, 2, 0xAA, 0xBB]);
        frame.extend_from_slice(&[(6 << 3) | 0x02, 3, 0x11, 0x22, 0x33]);
        frame
    }

    #[test]
    fn hevc_mastering_and_cll_sei_encode_gbr_order_and_escape_zeros() {
        // Matches Shield C3 hwcomposer log values (BT.2020 + 1015 nits, min 0).
        let md = Metadata {
            maximum_nits: 1015,
            minimum: 0,
            max_cll: 1015,
            max_fall: 400,
            ..Metadata::default()
        };
        let sei = hevc_mastering_display_sei(&md);
        assert_eq!(&sei[..6], &[0, 0, 0, 1, 39 << 1, 0x01]);
        // Unescape and verify G, B, R, W, maxLuma (10150000), minLuma (0)
        let mut rbsp = Vec::new();
        unescape(&sei[6..], &mut rbsp);
        assert_eq!(rbsp[0], 137);
        assert_eq!(rbsp[1], 24);
        assert_eq!(u16::from_be_bytes([rbsp[2], rbsp[3]]), 8500); // Gx
        assert_eq!(u16::from_be_bytes([rbsp[4], rbsp[5]]), 39850); // Gy
        assert_eq!(u16::from_be_bytes([rbsp[6], rbsp[7]]), 6550); // Bx
        assert_eq!(u16::from_be_bytes([rbsp[8], rbsp[9]]), 2300); // By
        assert_eq!(u16::from_be_bytes([rbsp[10], rbsp[11]]), 35400); // Rx
        assert_eq!(u16::from_be_bytes([rbsp[12], rbsp[13]]), 14600); // Ry
        assert_eq!(u16::from_be_bytes([rbsp[14], rbsp[15]]), 15635); // Wx
        assert_eq!(u16::from_be_bytes([rbsp[16], rbsp[17]]), 16450); // Wy
        assert_eq!(
            u32::from_be_bytes([rbsp[18], rbsp[19], rbsp[20], rbsp[21]]),
            10_150_000
        );
        assert_eq!(
            u32::from_be_bytes([rbsp[22], rbsp[23], rbsp[24], rbsp[25]]),
            0
        );
        assert_eq!(rbsp[26], 0x80);
        // Zero minLuma (00 00 00 00) must have emulation-prevention bytes in the NAL.
        assert!(
            !sei[4..]
                .windows(3)
                .any(|w| w == [0, 0, 0] || w == [0, 0, 1]),
            "emulation prevention failed"
        );
    }

    #[test]
    fn ensure_hevc_static_sei_inserts_when_missing_and_is_idempotent() {
        let md = Metadata {
            maximum_nits: 1000,
            minimum: 1,
            max_cll: 1000,
            max_fall: 250,
            ..Metadata::default()
        };
        let mut frame = sample_hevc_idr();
        assert!(!hevc_has_prefix_sei(&frame, HEVC_SEI_MASTERING_DISPLAY));
        assert!(!hevc_has_prefix_sei(&frame, HEVC_SEI_CONTENT_LIGHT_LEVEL));

        let added = ensure_static_hdr_metadata(Codec::Hevc, &mut frame, &md);
        assert!(added > 0);
        assert!(hevc_has_prefix_sei(&frame, HEVC_SEI_MASTERING_DISPLAY));
        assert!(hevc_has_prefix_sei(&frame, HEVC_SEI_CONTENT_LIGHT_LEVEL));

        // Running again must not duplicate either SEI.
        let snapshot = frame.clone();
        assert_eq!(ensure_static_hdr_metadata(Codec::Hevc, &mut frame, &md), 0);
        assert_eq!(frame, snapshot);
    }

    #[test]
    fn ensure_hevc_omits_cll_when_light_levels_are_zero_and_detects_combined_sei() {
        let md_no_cll = Metadata {
            maximum_nits: 1000,
            minimum: 1,
            max_cll: 0,
            max_fall: 0,
            ..Metadata::default()
        };
        let mut frame = sample_hevc_idr();
        let added = ensure_static_hdr_metadata(Codec::Hevc, &mut frame, &md_no_cll);
        assert!(added > 0);
        assert!(hevc_has_prefix_sei(&frame, HEVC_SEI_MASTERING_DISPLAY));
        assert!(!hevc_has_prefix_sei(&frame, HEVC_SEI_CONTENT_LIGHT_LEVEL));

        // Packed single prefix SEI holding both payload 137 and payload 144.
        let mut packed_rbsp = vec![137u8, 24];
        packed_rbsp.extend_from_slice(&[0u8; 24]);
        packed_rbsp.extend_from_slice(&[144u8, 4, 0x03, 0xE8, 0x01, 0x90, 0x80]);
        let mut packed_nal = vec![0, 0, 0, 1, HEVC_PREFIX_SEI << 1, 0x01];
        hdr_dynamic::escape(&packed_rbsp, &mut packed_nal);

        let mut combined = sample_hevc_idr();
        hdr_dynamic::splice(Codec::Hevc, &mut combined, &packed_nal);
        let md_full = Metadata {
            max_cll: 1000,
            max_fall: 400,
            ..md_no_cll
        };
        assert_eq!(
            ensure_static_hdr_metadata(Codec::Hevc, &mut combined, &md_full),
            0
        );
    }

    #[test]
    fn ensure_av1_static_obu_inserts_when_missing_and_is_idempotent() {
        let md = Metadata {
            maximum_nits: 1000,
            minimum: 20,
            max_cll: 900,
            max_fall: 400,
            ..Metadata::default()
        };
        let mut frame = sample_av1_keyframe();
        assert!(!av1_has_metadata_obu(&frame, AV1_METADATA_HDR_MDCV));
        assert!(!av1_has_metadata_obu(&frame, AV1_METADATA_HDR_CLL));

        let added = ensure_static_hdr_metadata(Codec::Av1, &mut frame, &md);
        assert!(added > 0);
        assert!(av1_has_metadata_obu(&frame, AV1_METADATA_HDR_MDCV));
        assert!(av1_has_metadata_obu(&frame, AV1_METADATA_HDR_CLL));

        let snapshot = frame.clone();
        assert_eq!(ensure_static_hdr_metadata(Codec::Av1, &mut frame, &md), 0);
        assert_eq!(frame, snapshot);
    }
}
