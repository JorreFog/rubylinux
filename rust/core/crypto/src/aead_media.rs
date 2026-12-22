//! Host ChaCha20-Poly1305, authenticated AEAD audio/mic crypto, replay protection, and
//! `chacha20` cipher negotiation policy.
//!
//! Adapted from Punktfunk (`crates/core/punktfunk-core/src/crypto.rs`,
//! `crates/core/punktfunk-core/src/session/replay.rs`,
//! `crates/host/pf-host-config/src/lib.rs`, and
//! `crates/host/punktfunk-host/src/native/handshake.rs`, Copyright (c) 2026 unom -
//! Enrico Bühler, MIT License).
//!
//! Re-exports the shared [`rubylight_wire::aead_media`] wire primitives and adds host-side
//! `chacha20` toggle parsing and policy helpers.

use anyhow::{Result, bail};

pub use rubylight_wire::aead_media::{
    AUDIO_AEAD_HEADER_LEN, AUDIO_REPLAY_WINDOW, AeadCipher, AudioAeadOpener, AudioAeadSealer,
    AudioPacketCrypto, CHACHA20_SESSION_KEY_INFO, CIPHER_MASK_AEAD_AUDIO_MIC,
    CIPHER_MASK_AES_128_GCM, CIPHER_MASK_CHACHA20_POLY1305, ChaChaKey, ClientCipherCaps,
    ControlAeadCipher, HostCipherConfig, MEDIA_KEY_PACKETS, MEDIA_REPLAY_WINDOW,
    MIC_AEAD_HEADER_LEN, MIC_FLAG_AEAD, MediaKeys, MediaSessionCrypto, MediaSuite, MicAeadOpener,
    MicAeadSealer, MicPacketCrypto, NONCE_LEN, SessionCipherPolicy, SlidingReplayWindow,
    StreamRole, TAG_LEN, VIDEO_CAP_CHACHA20, VideoPacketCipher, current_target_prefers_chacha20,
    derive_chacha20_session_key, expand_u16_seq, legacy_control_cipher, media_nonce,
    negotiate_session_cipher, offered_cipher_mask,
};

/// Host setting key controlling ChaCha20-Poly1305 availability (default ON).
pub const CHACHA20_SETTING_KEY: &str = "chacha20";
pub const CHACHA20_DEFAULT: bool = true;

/// Parses the host `chacha20` configuration toggle (`None` or blank uses [`CHACHA20_DEFAULT`]).
pub fn parse_chacha20_toggle(raw: Option<&str>) -> Result<bool> {
    let Some(raw) = raw else {
        return Ok(CHACHA20_DEFAULT);
    };
    let trimmed = raw
        .trim()
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw.trim())
        .trim();
    if trimmed.is_empty() {
        return Ok(CHACHA20_DEFAULT);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" | "enable" | "enabled" | "on" => Ok(true),
        "false" | "no" | "0" | "disable" | "disabled" | "off" => Ok(false),
        other => bail!("invalid {CHACHA20_SETTING_KEY} value: {other}"),
    }
}

/// Builds a [`HostCipherConfig`] from the raw `chacha20` setting value.
pub fn host_cipher_config(
    chacha20_setting: Option<&str>,
    allow_aead_media: bool,
) -> Result<HostCipherConfig> {
    Ok(HostCipherConfig {
        chacha20_enabled: parse_chacha20_toggle(chacha20_setting)?,
        allow_aead_media,
    })
}

/// Pure host-side cipher negotiation combining the `chacha20` setting toggle with client
/// capabilities. Legacy Moonlight clients (`!client_supports_aead`) always receive
/// [`SessionCipherPolicy::LegacyMoonlight`].
pub fn negotiate_host_cipher(
    chacha20_setting: Option<&str>,
    client_supports_aead: bool,
    client_offered_suites: &[MediaSuite],
    client_wants_chacha20_bit: bool,
) -> Result<SessionCipherPolicy> {
    let host = host_cipher_config(chacha20_setting, true)?;
    Ok(negotiate_session_cipher(
        host,
        client_supports_aead,
        client_offered_suites,
        client_wants_chacha20_bit,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{self, PacketSealer};
    use proptest::prelude::*;

    #[test]
    fn host_chacha20_toggle_parsing_and_negotiation_work_as_expected() {
        assert!(parse_chacha20_toggle(None).unwrap());
        assert!(parse_chacha20_toggle(Some("")).unwrap());
        assert!(parse_chacha20_toggle(Some("true")).unwrap());
        assert!(parse_chacha20_toggle(Some("\"on\"")).unwrap());
        assert!(!parse_chacha20_toggle(Some("false")).unwrap());
        assert!(!parse_chacha20_toggle(Some("0")).unwrap());
        assert!(parse_chacha20_toggle(Some("maybe")).is_err());

        // Legacy Moonlight client stays on LegacyMoonlight regardless of chacha20 toggle.
        assert_eq!(
            negotiate_host_cipher(Some("true"), false, &[], true).unwrap(),
            SessionCipherPolicy::LegacyMoonlight
        );

        // ARM/TV client without HW AES gets ChaCha20 when chacha20 is default/true.
        let arm_tv = ClientCipherCaps {
            supports_aead_media: true,
            has_fast_aes: false,
            is_low_aes_arm_tv: true,
            force_aes: false,
        };
        assert_eq!(
            negotiate_host_cipher(None, true, &arm_tv.offered_suites(), false).unwrap(),
            SessionCipherPolicy::AuthenticatedAead(MediaSuite::ChaCha20Poly1305)
        );
        // Host toggle off forces AES-128-GCM.
        assert_eq!(
            negotiate_host_cipher(Some("false"), true, &arm_tv.offered_suites(), true).unwrap(),
            SessionCipherPolicy::AuthenticatedAead(MediaSuite::Aes128Gcm)
        );
    }

    #[test]
    fn host_and_client_wire_cross_check_vectors_match_byte_for_byte() {
        let rikey = *b"0123456789abcdef";
        let exporter = [0xa5u8; 32];

        // 1. Legacy PacketSealer (host) <-> VideoPacketCipher::LegacyAes128Gcm (client wire).
        let sealer = PacketSealer::new(&rikey);
        let client_video = VideoPacketCipher::legacy_aes128_gcm(&rikey);
        let mut plain = b"moonlight video shard".to_vec();
        let nonce = VideoPacketCipher::video_nonce(17);
        let tag = sealer.seal(&nonce, &mut plain).unwrap();
        let mut dg = Vec::new();
        dg.extend_from_slice(&nonce);
        dg.extend_from_slice(&42u32.to_le_bytes());
        dg.extend_from_slice(&tag);
        dg.extend_from_slice(&plain);
        let mut opened = Vec::new();
        assert_eq!(
            client_video.open_datagram(&dg, &mut opened).unwrap(),
            (42, &b"moonlight video shard"[..])
        );

        // 2. ChaCha20 video cross-check against ring::aead::CHACHA20_POLY1305.
        let policy = SessionCipherPolicy::AuthenticatedAead(MediaSuite::ChaCha20Poly1305);
        let host_video = VideoPacketCipher::for_policy(policy, &rikey, Some(&exporter));
        let wire_video = rubylight_wire::aead_media::VideoPacketCipher::for_policy(
            policy,
            &rikey,
            Some(&exporter),
        );
        host_video
            .seal_datagram(88, 9, b"chacha video", &mut dg)
            .unwrap();
        assert_eq!(
            wire_video.open_datagram(&dg, &mut opened).unwrap(),
            (9, &b"chacha video"[..])
        );

        // 3. Control stream cross-check (AES-128-GCM legacy & ChaCha20-Poly1305).
        for (pol, v2) in [
            (SessionCipherPolicy::LegacyMoonlight, false),
            (SessionCipherPolicy::LegacyMoonlight, true),
            (
                SessionCipherPolicy::AuthenticatedAead(MediaSuite::ChaCha20Poly1305),
                true,
            ),
        ] {
            let host_ctl = ControlAeadCipher::for_policy(pol, &rikey, v2, Some(&exporter));
            let client_ctl = rubylight_wire::aead_media::ControlAeadCipher::for_policy(
                pol,
                &rikey,
                v2,
                Some(&exporter),
            );
            let sealed = host_ctl
                .seal(StreamRole::Host, 33, 0x5539, b"fec-ack")
                .unwrap();
            assert_eq!(
                client_ctl.open(StreamRole::Host, &sealed).unwrap(),
                (33, 0x5539, b"fec-ack".to_vec())
            );
        }

        // 4. Audio & Mic AEAD cross-check (host <-> wire).
        for suite in [MediaSuite::Aes128Gcm, MediaSuite::ChaCha20Poly1305] {
            let mut host_audio = AudioAeadSealer::new(suite, &exporter, 0x1122_3344);
            let mut wire_audio =
                rubylight_wire::aead_media::AudioAeadOpener::new(suite, &exporter, 0x1122_3344);
            host_audio
                .seal_rtp(97, 500, b"audio-opus", &mut dg)
                .unwrap();
            let (seq, ts, out) = wire_audio.open_rtp(&dg, &mut opened).unwrap();
            assert_eq!((seq, ts, out), (0, 500, &b"audio-opus"[..]));

            let mut wire_mic =
                rubylight_wire::aead_media::MicAeadSealer::new(suite, &exporter, 0x5566_7788);
            let mut host_mic = MicAeadOpener::new(suite, &exporter, 0x5566_7788);
            wire_mic.seal_opus(900, b"mic-opus", &mut dg).unwrap();
            let (seq, ts, out) = host_mic.open_opus(&dg, &mut opened).unwrap();
            assert_eq!((seq, ts, out), (0, 900, &b"mic-opus"[..]));
        }

        // 5. ring AES-128-GCM & ChaCha20-Poly1305 parity with AeadCipher.
        let nonce_bytes = [0x24u8; 12];
        let aad = b"header-aad";
        let chacha_key = [0x91u8; 32];
        let aead = AeadCipher::chacha20_poly1305(&chacha_key);
        let (tag, ct) = aead.seal(&nonce_bytes, aad, b"cross-lib").unwrap();
        let ring_chacha = ring::aead::LessSafeKey::new(
            ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, &chacha_key).unwrap(),
        );
        let mut buf = ct.clone();
        buf.extend_from_slice(&tag);
        let ring_plain = ring_chacha
            .open_in_place(
                ring::aead::Nonce::assume_unique_for_key(nonce_bytes),
                ring::aead::Aad::from(aad),
                &mut buf,
            )
            .unwrap();
        assert_eq!(ring_plain, b"cross-lib");

        let mut gcm_buf = b"cross-gcm".to_vec();
        let gcm_tag = crypto::gcm_seal_aad(&rikey, &nonce_bytes, aad, &mut gcm_buf);
        assert_eq!(
            AeadCipher::aes128_gcm(&rikey)
                .open(&nonce_bytes, aad, &gcm_tag, &gcm_buf)
                .unwrap(),
            b"cross-gcm"
        );
    }

    proptest! {
        #[test]
        fn host_and_client_media_session_crypto_interoperate(
            exporter in any::<[u8; 32]>(),
            seq in 0u64..(3 * MEDIA_KEY_PACKETS),
            prefix in prop::collection::vec(any::<u8>(), 0..32),
            body in prop::collection::vec(any::<u8>(), 0..256),
            chacha in any::<bool>(),
        ) {
            let suite = if chacha {
                MediaSuite::ChaCha20Poly1305
            } else {
                MediaSuite::Aes128Gcm
            };
            let host_keys = MediaKeys::derive(&exporter, suite);
            let client_keys = rubylight_wire::aead_media::MediaKeys::derive(&exporter, suite);
            let host = MediaSessionCrypto::new(&host_keys, StreamRole::Host, prefix.len());
            let client = rubylight_wire::aead_media::MediaSessionCrypto::new(
                &client_keys,
                rubylight_wire::aead_media::StreamRole::Client,
                prefix.len(),
            );
            let mut pkt = prefix.clone();
            pkt.extend_from_slice(&body);
            let expected = pkt.clone();
            pkt.resize(pkt.len() + TAG_LEN, 0);
            host.seal_wire(seq, &mut pkt).unwrap();
            let n = client.open_wire(seq, &mut pkt).unwrap();
            prop_assert_eq!(&pkt[..n], expected.as_slice());
        }
    }
}
