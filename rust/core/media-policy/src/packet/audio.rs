//! Moonlight audio RTP packetization with cached AES-128-CBC and 4+2 Reed-Solomon FEC, and the
//! optional repeat of each data packet that loss-gated audio redundancy turns on
//! ([`AudioPacketizer::set_redundant`], `crate::audio_passthrough::AudioRedundancy`).
use anyhow::Result;
use butterpollo_crypto::{
    aead_media::{AudioAeadSealer, MediaSuite},
    crypto,
};
use rubylight_wire::crypto::CbcKey;

pub struct AudioPacketizer {
    pub sequence: u16,
    pub timestamp: u32,
    pub key: [u8; 16],
    pub key_id: u32,
    pub encrypted: bool,
    /// What the RTP timestamp steps by after each packet: milliseconds, or sample frames for
    /// Hi-Res PCM (`crate::audio_passthrough::pcm_packeting`).
    pub packet_ms: u32,
    /// Pre-expanded AES-128 key schedule, refreshed only if `self.key` changes.
    cbc: Option<([u8; 16], CbcKey)>,
    /// Optional AEAD sealer when `x-rl-audio.aead:1` was negotiated; `None` keeps legacy CBC.
    aead: Option<Box<AudioAeadSealer>>,
    pending: Vec<Vec<u8>>,
    /// The RTP timestamp of the FEC block's first packet.
    block_timestamp: u32,
    /// The AEAD rollover counter (`ssrc` field) of the FEC block's packets; 0 for legacy CBC.
    block_roc: u32,
    /// The buffers earlier packets came in, reused for the next: a stream sends
    /// one packet after another, and none of them allocates its own buffer.
    spare: Vec<Vec<u8>>,
    /// Each data packet is sent again after the next one ([`Self::set_redundant`]).
    redundant: bool,
    /// The last data packet as sent, for the repeat; empty while not redundant.
    previous: Vec<u8>,
}

impl AudioPacketizer {
    pub fn new(key: [u8; 16], key_id: u32, encrypted: bool, packet_ms: u32) -> Self {
        Self {
            sequence: 0,
            timestamp: 0,
            key,
            key_id,
            encrypted,
            packet_ms,
            cbc: encrypted.then(|| (key, CbcKey::new(&key))),
            aead: None,
            pending: vec![],
            block_timestamp: 0,
            block_roc: 0,
            spare: vec![],
            redundant: false,
            previous: Vec::new(),
        }
    }

    /// Authenticated AEAD audio packetizer (`x-rl-audio.aead:1`), using `suite` (AES-128-GCM
    /// or ChaCha20-Poly1305) with the 12-byte RTP header (carrying the 32-bit ROC in SSRC) bound
    /// as AAD while keeping Moonlight's 4+2 FEC and optional packet repeats intact.
    pub fn with_aead(key: [u8; 16], key_id: u32, suite: MediaSuite, packet_ms: u32) -> Self {
        Self {
            sequence: 0,
            timestamp: 0,
            key,
            key_id,
            encrypted: true,
            packet_ms,
            cbc: None,
            aead: Some(Box::new(AudioAeadSealer::new(suite, &key, key_id))),
            pending: vec![],
            block_timestamp: 0,
            block_roc: 0,
            spare: vec![],
            redundant: false,
            previous: Vec::new(),
        }
    }

    /// Repeat each data packet once more, right after the next packet, so a single lost
    /// datagram or a short burst is filled from its repeat. Only for a client that takes
    /// repeats (`x-rl-audio.redundancy:1`): Moonlight's audio queue drops a packet it already
    /// holds, so a repeat costs bandwidth and nothing else. Off sends each packet once, as
    /// before.
    pub fn set_redundant(&mut self, on: bool) {
        self.redundant = on;
        if !on {
            self.previous.clear();
        }
    }

    /// Whether data packets are repeated.
    pub fn redundant(&self) -> bool {
        self.redundant
    }

    /// With redundancy on, a copy of the data packet before `packet`, and `packet` kept for the
    /// next call. Nothing while it is off.
    fn repeat_previous(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        if !self.redundant {
            return None;
        }
        let repeat = if self.previous.is_empty() {
            None
        } else {
            let mut copy = self.room(0);
            copy.extend_from_slice(&self.previous);
            Some(copy)
        };
        self.previous.clear();
        self.previous.extend_from_slice(packet);
        repeat
    }

    fn cbc_key(&mut self) -> &CbcKey {
        let key = self.key;
        if self
            .cbc
            .as_ref()
            .is_some_and(|(cached, _)| !crypto::equal(cached, &key))
        {
            self.cbc = None;
        }
        &self.cbc.get_or_insert_with(|| (key, CbcKey::new(&key))).1
    }

    /// One Opus or PCM packet, `packet_ms` after the last.
    pub fn encode(&mut self, opus: &[u8]) -> Result<Vec<Vec<u8>>> {
        self.encode_part(opus, true)
    }

    /// One piece of a frame. Every piece of a frame carries its timestamp, which moves on by
    /// `packet_ms` after the `last` piece (AC3 and E-AC3 frames take several packets).
    pub fn encode_part(&mut self, opus: &[u8], last: bool) -> Result<Vec<Vec<u8>>> {
        let mut output = Vec::new();
        self.encode_part_into(opus, last, &mut output)?;
        Ok(output)
    }

    /// [`Self::encode`] into `output`, whose buffers this packetizer reuses: pass the same
    /// `output` every call and each packet comes in the previous one's room. The caller
    /// sends between calls; this first takes the buffers of the packets already sent.
    pub fn encode_into(&mut self, opus: &[u8], output: &mut Vec<Vec<u8>>) -> Result<()> {
        self.encode_part_into(opus, true, output)
    }

    /// [`Self::encode_part`] into `output`, reused the same way as [`Self::encode_into`].
    pub fn encode_part_into(
        &mut self,
        opus: &[u8],
        last: bool,
        output: &mut Vec<Vec<u8>>,
    ) -> Result<()> {
        // The previous call's packets, handed back, become this one's buffers.
        self.spare.append(output);
        if self.pending.is_empty() {
            self.block_timestamp = self.timestamp;
            self.block_roc = self
                .aead
                .as_deref()
                .map_or(0, |sealer| (sealer.next_seq() >> 16) as u32);
        }
        let seq = self.sequence;
        let mut iv = [0; 16];
        iv[..4].copy_from_slice(&self.key_id.wrapping_add(u32::from(seq)).to_be_bytes());
        let mut p = self.room(12);
        if let Some(sealer) = self.aead.as_deref_mut() {
            sealer.seal_rtp(97, self.timestamp, opus, &mut p)?;
        } else {
            p[0] = 0x80;
            p[1] = 97;
            p[2..4].copy_from_slice(&seq.to_be_bytes());
            p[4..8].copy_from_slice(&self.timestamp.to_be_bytes());
        }
        if self.pending.len() == 3 {
            // 4th packet of the FEC block: write encrypted/plain bytes straight
            // into `p[12..]` and read them directly for the two FEC rows instead
            // of copying into a spare buffer that would drain right afterwards.
            if self.aead.is_none() {
                if self.encrypted {
                    self.cbc_key().seal_append(&iv, opus, &mut p);
                } else {
                    p.extend_from_slice(opus);
                }
            }
            self.sequence = self.sequence.wrapping_add(1);
            if last {
                self.timestamp = self.timestamp.wrapping_add(self.packet_ms);
            }
            let fourth = &p[12..];
            let len = self
                .pending
                .iter()
                .map(Vec::len)
                .fold(fourth.len(), usize::max);
            let matrix = [[0x77, 0x40, 0x38, 0x0e], [0xc7, 0xa7, 0x0d, 0x6c]];
            let mut fec = [Vec::new(), Vec::new()];
            for (index, (row, slot)) in matrix.iter().zip(fec.iter_mut()).enumerate() {
                let mut f = self.room(24 + len);
                f[0] = 0x80;
                f[1] = 127;
                f[2..4].copy_from_slice(&self.sequence.wrapping_add(index as u16).to_be_bytes());
                f[4..8].copy_from_slice(&self.timestamp.to_be_bytes());
                f[12] = index as u8;
                f[13] = 97;
                f[14..16].copy_from_slice(&seq.wrapping_sub(3).to_be_bytes());
                f[16..20].copy_from_slice(&self.block_timestamp.to_be_bytes());
                f[20..24].copy_from_slice(&self.block_roc.to_be_bytes());
                for (j, b) in self.pending.iter().enumerate() {
                    super::axpy(&mut f[24..24 + b.len()], b, row[j]);
                }
                super::axpy(&mut f[24..24 + fourth.len()], fourth, row[3]);
                *slot = f;
            }
            let repeat = self.repeat_previous(&p);
            output.push(p);
            output.extend(fec);
            output.extend(repeat);
            // The block's payloads become the next packets' buffers too.
            self.spare.append(&mut self.pending);
        } else {
            let mut data = self.spare.pop().unwrap_or_default();
            if self.aead.is_some() {
                data.clear();
                data.extend_from_slice(&p[12..]);
            } else {
                if self.encrypted {
                    self.cbc_key().seal_into(&iv, opus, &mut data);
                } else {
                    data.clear();
                    data.extend_from_slice(opus);
                }
                p.extend_from_slice(&data);
            }
            let repeat = self.repeat_previous(&p);
            output.push(p);
            output.extend(repeat);
            self.pending.push(data);
            self.sequence = self.sequence.wrapping_add(1);
            if last {
                self.timestamp = self.timestamp.wrapping_add(self.packet_ms);
            }
        }
        Ok(())
    }

    /// A packet buffer off the free list, zeroed to `len`.
    fn room(&mut self, len: usize) -> Vec<u8> {
        let mut room = self.spare.pop().unwrap_or_default();
        room.clear();
        room.resize(len, 0);
        room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(redundant: bool, encrypted: bool) -> Vec<Vec<u8>> {
        let mut packetizer = AudioPacketizer::new(*b"0123456789abcdef", 3, encrypted, 200);
        packetizer.set_redundant(redundant);
        let mut out = Vec::new();
        for n in 0..9u8 {
            out.extend(packetizer.encode(&[n; 1200]).unwrap());
        }
        out
    }

    #[test]
    fn redundancy_repeats_each_data_packet_after_the_next_and_off_changes_nothing() {
        for encrypted in [false, true] {
            let plain = stream(false, encrypted);
            let repeated = stream(true, encrypted);
            // Nine packets and two blocks of parity; the repeats add eight copies.
            assert_eq!(plain.len(), 9 + 4);
            assert_eq!(repeated.len(), plain.len() + 8);
            let data = |packets: &[Vec<u8>]| -> Vec<Vec<u8>> {
                packets.iter().filter(|p| p[1] == 97).cloned().collect()
            };
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for packet in data(&repeated) {
                if !seen.contains(&packet) {
                    seen.push(packet);
                } else {
                    // A repeat is the packet before the one just sent, byte for byte.
                    assert_eq!(seen[seen.len() - 2], packet);
                }
            }
            assert_eq!(seen, data(&plain), "encrypted={encrypted}");
            let parity = |packets: &[Vec<u8>]| -> Vec<Vec<u8>> {
                packets.iter().filter(|p| p[1] == 127).cloned().collect()
            };
            assert_eq!(parity(&repeated), parity(&plain));
        }
    }

    #[test]
    fn hires_pcm_packets_step_the_timestamp_by_sample_frames() {
        // 176.4 kHz 24-bit stereo: 200 frames, 1200 bytes, the timestamp steps by 200.
        let timestamp = |packet: &[u8]| u32::from_be_bytes(packet[4..8].try_into().unwrap());
        let packets = stream(false, false);
        let data: Vec<_> = packets.iter().filter(|p| p[1] == 97).collect();
        for (n, packet) in data.iter().enumerate() {
            assert_eq!(timestamp(packet), 200 * n as u32);
            assert_eq!(packet.len(), 12 + 1200);
        }
        let parity: Vec<_> = packets.iter().filter(|p| p[1] == 127).collect();
        assert!(parity.iter().all(|p| p.len() == 24 + 1200));
        assert_eq!(timestamp(parity[0]), 800);
    }
}
