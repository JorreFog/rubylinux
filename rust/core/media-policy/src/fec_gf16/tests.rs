//! GF(2^16) framing tests: Moonlight framing unchanged for clients that ask for nothing, blocks
//! past 255 shards and four blocks, loss recovery, even shard lengths, encryption and the
//! PyroWave bits-per-pixel ceiling.

use super::*;
use butterpollo_crypto::crypto;
use std::collections::HashMap;

fn packetizer(packet_size: usize, key: Option<[u8; 16]>) -> VideoPacketizer {
    VideoPacketizer {
        sequence: 0xFF_FFF0,
        iv_counter: 7,
        frame: 41,
        packet_size,
        fec_percent: 20,
        min_fec: 2,
        key,
    }
}

fn picture(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 + i / 977) as u8).collect()
}

/// The plaintext packets: opened when the stream is encrypted.
fn plain(packets: Vec<Vec<u8>>, key: Option<[u8; 16]>) -> Vec<Vec<u8>> {
    packets
        .into_iter()
        .map(|packet| match key {
            Some(key) => {
                crypto::gcm_open(&key, &packet[..12], &packet[16..32], &packet[32..]).unwrap()
            }
            None => packet,
        })
        .collect()
}

/// One block's header and the `(index, payload)` of its data and parity shards that arrived.
type Arrived<'a> = (BlockHeader, Vec<(usize, &'a [u8])>, Vec<(usize, &'a [u8])>);

/// What a client rebuilds from the packets that arrived (`lost` dropped): each block's data
/// shards, recovered with `reed_solomon_simd`, in order, less the frame header and padding.
fn reassemble(packets: &[Vec<u8>], lost: &dyn Fn(usize) -> bool) -> Result<Vec<u8>> {
    let mut blocks: HashMap<u8, Arrived> = HashMap::new();
    let mut count = 0;
    for (n, packet) in packets.iter().enumerate() {
        let (header, payload) =
            rubylight_protocol::fec_gf16::parse_packet(packet).context("not GF(2^16)")?;
        count = usize::from(header.block_count);
        if lost(n) {
            continue;
        }
        let entry = blocks
            .entry(header.block_index)
            .or_insert_with(|| (header, Vec::new(), Vec::new()));
        if header.is_parity() {
            let j = usize::from(header.shard_index - header.data_shards);
            entry.2.push((j, payload));
        } else {
            entry.1.push((usize::from(header.shard_index), payload));
        }
    }
    let mut bytes = Vec::new();
    for index in 0..count as u8 {
        let (header, data, parity) = blocks.remove(&index).context("block lost whole")?;
        let k = usize::from(header.data_shards);
        let mut shards: Vec<Option<Vec<u8>>> = vec![None; k];
        for &(i, payload) in &data {
            shards[i] = Some(payload.to_vec());
        }
        if data.len() < k {
            let restored = reed_solomon_simd::decode(
                k,
                usize::from(header.parity_shards),
                data.iter().copied(),
                parity.iter().copied(),
            )
            .map_err(|e| anyhow!("{e}"))?;
            for (i, shard) in restored {
                shards[i] = Some(shard);
            }
        }
        for shard in shards {
            bytes.extend(shard.context("shard not restored")?);
        }
    }
    let slice = packets[0].len() - PAYLOAD_OFFSET;
    let header = &bytes[..8];
    let last = usize::from(u16::from_le_bytes([header[4], header[5]]));
    let total = bytes.len() - slice + last;
    Ok(bytes[8..total].to_vec())
}

#[test]
fn a_client_that_asks_for_nothing_keeps_moonlight_framing_byte_for_byte() {
    assert_eq!(FecScheme::default(), FecScheme::Gf8);
    assert_eq!(FecScheme::negotiate(true, None).unwrap(), FecScheme::Gf8);
    assert_eq!(FecScheme::negotiate(false, None).unwrap(), FecScheme::Gf8);
    assert_eq!(
        FecScheme::negotiate(true, Some("0")).unwrap(),
        FecScheme::Gf8
    );
    for key in [None, Some([42; 16])] {
        for size in [1, 1376, 40_000, 290_000, 1_300_000] {
            let payload = picture(size);
            let mut legacy = packetizer(1392, key);
            let mut scheme = packetizer(1392, key);
            let expected = legacy
                .encode_recovery(&payload, false, true, 9000, 500)
                .unwrap();
            let actual = scheme
                .encode_scheme(FecScheme::Gf8, &payload, false, true, 9000, 500)
                .unwrap();
            assert_eq!(actual, expected, "size {size}");
            assert_eq!(
                (scheme.sequence, scheme.frame, scheme.iv_counter),
                (legacy.sequence, legacy.frame, legacy.iv_counter)
            );
            for packet in plain(actual, key) {
                // Moonlight's blocks: at most 255 shards and four blocks. Parity bytes are coded
                // over the flags byte, so only data shards keep it as written.
                let info = u32::from_le_bytes(packet[28..32].try_into().unwrap());
                let (data, percentage) = ((info >> 22) as usize, ((info >> 4) & 0xff) as usize);
                assert!(data + (data * percentage).div_ceil(100) <= 255);
                if ((info >> 12) & 0x3ff) < info >> 22 {
                    assert_eq!(packet[MULTI_FEC_FLAGS_OFFSET] & MULTI_FEC_FLAG_GF16, 0);
                }
            }
        }
    }
}

#[test]
fn asking_for_gf16_needs_the_offer_and_a_defined_value() {
    assert_eq!(
        FecScheme::negotiate(true, Some("1")).unwrap(),
        FecScheme::Gf16
    );
    assert_eq!(
        FecScheme::negotiate(true, Some(" 1 ")).unwrap(),
        FecScheme::Gf16
    );
    let refused = FecScheme::negotiate(false, Some("1"))
        .unwrap_err()
        .to_string();
    assert!(refused.contains(ANNOUNCE_ATTRIBUTE) && refused.contains("not offered"));
    for bad in ["2", "", "yes"] {
        assert!(FecScheme::negotiate(true, Some(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn the_plan_splits_past_255_shards_and_four_blocks() {
    let fec = Gf16Fec {
        percentage: 20,
        minimum: 2,
    };
    // Up to TARGET_BLOCK_DATA_SHARDS (512) stays in one block (>255 shards proves GF(2^16)).
    assert_eq!(
        plan(400, fec).unwrap(),
        [Gf16Block {
            data: 400,
            parity: 80
        }]
    );
    // Past TARGET_BLOCK_DATA_SHARDS, frames pipeline into balanced ~512-shard blocks for
    // low-latency early-block send and L2 cache locality (600 -> 2 x 300, both > 255).
    assert_eq!(
        plan(600, fec).unwrap(),
        [
            Gf16Block {
                data: 300,
                parity: 60
            },
            Gf16Block {
                data: 300,
                parity: 60
            },
        ]
    );
    // Huge frames past TARGET_BLOCK_DATA_SHARDS * MAX_BLOCKS scale up to MAX_BLOCK_DATA_SHARDS.
    let five = plan(4 * MAX_BLOCK_DATA_SHARDS + 1, fec).unwrap();
    assert_eq!(five.len(), MAX_BLOCKS);
    assert_eq!(
        five.iter().map(|b| b.data).sum::<usize>(),
        4 * MAX_BLOCK_DATA_SHARDS + 1
    );
    assert!(five.iter().all(|b| b.data <= MAX_BLOCK_DATA_SHARDS));
    assert_eq!(plan(MAX_FRAME_SHARDS, fec).unwrap().len(), MAX_BLOCKS);
    assert!(plan(MAX_FRAME_SHARDS + 1, fec).is_err());
    assert!(plan(0, fec).is_err());
    assert!(
        plan(
            10,
            Gf16Fec {
                percentage: 101,
                minimum: 0
            }
        )
        .is_err()
    );
    // The minimum lifts a small block's parity, never past its data; no parity asked, none sent.
    assert_eq!(fec.parity(3), 2);
    assert_eq!(
        Gf16Fec {
            percentage: 1,
            minimum: 9
        }
        .parity(4),
        4
    );
    assert_eq!(
        Gf16Fec {
            percentage: 0,
            minimum: 9
        }
        .parity(400),
        0
    );
    assert_eq!(
        Gf16Fec {
            percentage: 100,
            minimum: 0
        }
        .parity(MAX_BLOCK_DATA_SHARDS),
        MAX_BLOCK_PARITY_SHARDS
    );
}

#[test]
fn a_block_of_more_than_255_shards_recovers_its_lost_data() {
    for key in [None, Some([9; 16])] {
        let mut p = packetizer(1392, key);
        // 400 data shards of 1368 bytes, one block (>255 shards), 80 parity.
        let payload = picture(400 * 1368 - 8);
        let packets = plain(
            p.encode_scheme(FecScheme::Gf16, &payload, true, false, 9000, 500)
                .unwrap(),
            key,
        );
        assert_eq!(packets.len(), 480);
        assert_eq!(p.frame, 42);
        assert_eq!(p.sequence, 0xFF_FFF0u32.wrapping_add(480));
        if key.is_some() {
            assert_eq!(p.iv_counter, 7 + 480);
        }
        for (i, packet) in packets.iter().enumerate() {
            let (header, body) = rubylight_protocol::fec_gf16::parse_packet(packet).unwrap();
            assert_eq!(
                header,
                BlockHeader {
                    shard_index: i as u16,
                    data_shards: 400,
                    parity_shards: 80,
                    block_index: 0,
                    block_count: 1,
                }
            );
            assert_eq!(body.len(), 1368);
            let sequence = 0xFF_FFF0u32.wrapping_add(i as u32);
            assert_eq!(&packet[2..4], &(sequence as u16).to_be_bytes());
            assert_eq!(
                u32::from_le_bytes(packet[16..20].try_into().unwrap()) >> 8,
                sequence & 0xFF_FFFF
            );
            assert_eq!(u32::from_le_bytes(packet[20..24].try_into().unwrap()), 41);
            let flags = packet[24];
            match i {
                0 => assert_eq!(flags, 5),
                399 => assert_eq!(flags, 3),
                400.. => assert_eq!(flags, 0),
                _ => assert_eq!(flags, 1),
            }
        }
        // The frame header on the wire: IDR, 5 (500 us / 100), and a full last shard.
        assert_eq!(
            &packets[0][PAYLOAD_OFFSET..PAYLOAD_OFFSET + 8],
            &[1, 5, 0, 2, 0x58, 5, 0, 0]
        );
        assert_eq!(reassemble(&packets, &|_| false).unwrap(), payload);
        // 80 lost, 67 of them data: exactly the parity.
        let lost = |n: usize| (n < 400 && n % 6 == 1) || (400..413).contains(&n);
        assert_eq!(reassemble(&packets, &lost).unwrap(), payload);
        // One more and the block is gone.
        let too_many = |n: usize| lost(n) || n == 2;
        assert!(reassemble(&packets, &too_many).is_err());
    }
}

#[test]
fn a_frame_past_four_blocks_round_trips() {
    // 256-byte packets carry 232 bytes: 33 000 shards take five blocks.
    let mut p = VideoPacketizer {
        fec_percent: 5,
        min_fec: 0,
        ..packetizer(256, None)
    };
    let payload = picture(33_000 * 232 - 100);
    let packets = p
        .encode_gf16(&payload, false, false, 0, 0, Gf16Fec::of(&p))
        .unwrap();
    let blocks: Vec<BlockHeader> = packets
        .iter()
        .map(|packet| {
            rubylight_protocol::fec_gf16::parse_packet(packet)
                .unwrap()
                .0
        })
        .filter(|header| header.shard_index == 0)
        .collect();
    assert_eq!(blocks.len(), MAX_BLOCKS);
    assert!(
        blocks
            .iter()
            .all(|b| usize::from(b.block_count) == MAX_BLOCKS)
    );
    assert_eq!(
        blocks
            .iter()
            .map(|b| usize::from(b.data_shards))
            .sum::<usize>(),
        33_000
    );
    // A whole frame beyond Moonlight's 4092 shards, and a lost shard in every block.
    assert!(payload.len() > FecScheme::Gf8.max_frame_bytes(256));
    let lost = |n: usize| n % 7_000 == 3;
    assert_eq!(reassemble(&packets, &lost).unwrap(), payload);
}

#[test]
fn odd_shard_payloads_are_refused() {
    // 1393-byte packets would carry 1369-byte shards: Leopard-RS codes 16-bit symbols.
    let mut p = packetizer(1393, None);
    let error = p
        .encode_scheme(FecScheme::Gf16, &picture(5000), false, false, 0, 0)
        .unwrap_err()
        .to_string();
    assert!(error.contains("even"), "{error}");
    let mut odd = vec![vec![0u8; 41]; 3];
    assert!(encode_parity(&mut odd, 2, 0).is_err());
    let mut uneven = vec![vec![0u8; 40], vec![0u8; 42], vec![0u8; 40]];
    assert!(encode_parity(&mut uneven, 2, 0).is_err());
    let mut even = vec![vec![1u8; 40], vec![2u8; 40], vec![0u8; 40]];
    encode_parity(&mut even, 2, 0).unwrap();
    assert_ne!(even[2], vec![0u8; 40]);
}

#[test]
fn a_frame_past_the_gf16_limit_takes_its_index() {
    let mut p = packetizer(256, None);
    let limit = FecScheme::Gf16.max_frame_bytes(256);
    assert_eq!(limit, 232 * MAX_FRAME_SHARDS - 8);
    assert!(
        p.encode_gf16(&vec![0u8; limit + 1], false, false, 0, 0, Gf16Fec::of(&p))
            .is_err()
    );
    assert_eq!(p.frame, 42);
    assert!(
        p.encode_gf16(&[] as &[u8], false, false, 0, 0, Gf16Fec::of(&p))
            .is_err()
    );
}

#[test]
fn a_small_frame_carries_the_golden_header() {
    let mut p = VideoPacketizer {
        sequence: 0x1234,
        frame: 7,
        ..packetizer(1392, None)
    };
    let packets = p
        .encode_scheme(FecScheme::Gf16, &[0xAB; 10], false, true, 0x0102_0304, 1234)
        .unwrap();
    // One data shard; 20 % rounds up to one parity, and the minimum of 2 caps at the data.
    assert_eq!(packets.len(), 2);
    assert_eq!(
        &packets[0][..PAYLOAD_OFFSET + 18],
        &[
            0x90, 0, 0x12, 0x34, 1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, // RTP
            0, 0x34, 0x12, 0, 7, 0, 0, 0, 7, 0, 0x30, 0, 0x40, 1, 0, 0, // Moonlight
            0, 0, 1, 0, 1, 0, 0, 1, // block header
            1, 12, 0, 5, 18, 0, 0, 0, // frame header
            0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB,
        ][..]
    );
    assert_eq!(
        &packets[1][HEADER_OFFSET..PAYLOAD_OFFSET],
        &[1, 0, 1, 0, 1, 0, 0, 1]
    );
    assert_eq!(packets[1][24], 0);
    // One parity shard of one data shard is that shard.
    assert_eq!(packets[1][PAYLOAD_OFFSET..], packets[0][PAYLOAD_OFFSET..]);
}

#[test]
fn pyrowave_bpp_sizes_the_rate_and_gf16_lifts_the_ceiling_to_8_gbps() {
    // 4K120 4:2:0 8-bit at 1.6 bpp, rounded up.
    assert_eq!(bpp_kbps(3840, 2160, 120_000, false, false, 160), 1_592_525);
    // 0.5 bpp is Steam's 500 Mbit/s ceiling at 4K120.
    assert_eq!(bpp_kbps(3840, 2160, 120_000, false, false, 50), 497_664);
    // 4:4:4 at 1.625 times and 10-bit at 1.15 times: 4K240 at 2 bpp is 7.44 Gbit/s.
    assert_eq!(bpp_kbps(3840, 2160, 240_000, true, true, 200), 7_440_077);
    assert_eq!(bpp_kbps(1920, 1080, 59_940, false, false, 100), 124_292);
    assert_eq!(
        bpp_kbps(u32::MAX, u32::MAX, u32::MAX, true, true, u16::MAX),
        u32::MAX
    );
    assert_eq!(bpp_kbps(1920, 1080, 0, false, false, 160), 0);
    // Moonlight framing stays at the negotiation's 2 Gbit/s; GF(2^16) reaches 8.
    assert_eq!(
        pyrowave_max_kbps(FecScheme::Gf8),
        crate::rtsp::MAX_BITRATE_KBPS
    );
    assert_eq!(pyrowave_max_kbps(FecScheme::Gf16), 8_000_000);
    assert_eq!(
        pyrowave_kbps(3840, 2160, 240_000, true, true, 200, FecScheme::Gf8),
        2_000_000
    );
    assert_eq!(
        pyrowave_kbps(3840, 2160, 240_000, true, true, 200, FecScheme::Gf16),
        7_440_077
    );
    assert_eq!(
        pyrowave_kbps(7680, 4320, 240_000, true, true, 500, FecScheme::Gf16),
        8_000_000
    );
    assert_eq!(bpp_of_x100(0), None);
    assert_eq!(bpp_of_x100(160), Some(160));
    assert_eq!(bpp_of_x100(10), Some(BPP_FLOOR_X100));
    assert_eq!(bpp_of_x100(u16::MAX), Some(BPP_MAX_X100));
}

#[test]
fn an_8_gbps_frame_fits_gf16_and_not_moonlight_framing() {
    // 8 Gbit/s at 60 fps is 16.7 MB a frame.
    let frame = (u64::from(PYROWAVE_GF16_MAX_KBPS) * 125 / 60) as usize;
    assert_eq!(frame, 16_666_666);
    assert!(frame > FecScheme::Gf8.max_frame_bytes(1392));
    for packet_size in [1392, 8192] {
        assert!(
            frame <= FecScheme::Gf16.max_frame_bytes(packet_size),
            "{packet_size}"
        );
        let slice = slice_bytes(packet_size).unwrap();
        let blocks = plan(
            (frame + 8).div_ceil(slice),
            Gf16Fec {
                percentage: 20,
                minimum: 2,
            },
        )
        .unwrap();
        assert!(blocks.len() <= MAX_BLOCKS, "{packet_size}");
        assert!(
            blocks.len() > 1,
            "8 Gbps frames pipeline across multiple GF(2^16) blocks ({packet_size})"
        );
        assert!(blocks.iter().all(|b| b.data + b.parity > 255));
    }
    // The pyrowave module's limit follows the scheme.
    assert_eq!(
        crate::pyrowave::max_frame_bytes_for(1392, false, FecScheme::Gf8),
        crate::pyrowave::max_frame_bytes(1392, false)
    );
    assert_eq!(
        crate::pyrowave::max_frame_bytes_for(1392, true, FecScheme::Gf16),
        FecScheme::Gf16.max_frame_bytes(1392)
    );
}

#[test]
fn pooled_gf16_blocks_reuse_dirty_buffers_and_match_fresh_encoding_byte_for_byte() {
    for key in [None, Some([0x5Au8; 16])] {
        let mut fresh = packetizer(1392, key);
        let mut pooled = fresh.clone();
        let fec = Gf16Fec::of(&fresh);
        let frame_bytes = picture(37_123);
        let options = FrameOptions {
            extra_flags: 0x01,
            chacha_key: None,
            capture_start_us: Some(123_456_789),
        };
        let expected = fresh
            .encode_gf16_with_options(&frame_bytes, true, false, 9000, 350, fec, options)
            .unwrap();

        // Poison a pooled block with 0xAA bytes and more shards than needed so any
        // unzeroed header/tail byte or accidental truncation would fail immediately.
        let pool = BlockPool::default();
        let envelope = if key.is_some() { 32 } else { 0 };
        let packet_len = envelope + pooled.packet_size + 16;
        let dirty: PacketBlock = (0..expected.len() + 8)
            .map(|_| vec![0xAAu8; packet_len])
            .collect();
        let dirty_ptrs: Vec<*const u8> = dirty.iter().map(Vec::as_ptr).collect();
        let outer_ptr = dirty.as_ptr();
        pool.give(dirty);

        let (count, blocks) = pooled
            .gf16_blocks_pooled_with_options(
                &frame_bytes,
                true,
                false,
                9000,
                350,
                fec,
                Some(&pool),
                options,
            )
            .unwrap();
        assert_eq!(count, expected.len());
        let mut got = Vec::new();
        let mut reused_blocks = Vec::new();
        for item in blocks {
            let (block, filled) = item.unwrap();
            assert_eq!(block.as_ptr(), outer_ptr, "pooled outer Vec must be reused");
            assert_eq!(
                block.len(),
                dirty_ptrs.len(),
                "trailing pooled shards preserved"
            );
            for (i, ptr) in dirty_ptrs.iter().enumerate().take(filled) {
                assert_eq!(
                    block[i].as_ptr(),
                    *ptr,
                    "shard {i} buffer must be reused in place"
                );
            }
            got.extend_from_slice(&block[..filled]);
            reused_blocks.push(block);
        }
        assert_eq!(
            got,
            expected,
            "key={:?}: wire packets must match byte-for-byte",
            key.is_some()
        );
        assert_eq!(pooled.sequence, fresh.sequence);
        assert_eq!(pooled.iv_counter, fresh.iv_counter);
        assert_eq!(pooled.frame, fresh.frame);
        for block in reused_blocks {
            pool.give(block);
        }
    }
}
