//! Clock sync (control message 0x5537): the client probes, the host answers at once with the
//! times it received the probe and sent the answer, on the video stream's RTP clock. The
//! client maps frame timestamps to its own clock with them, for VRR timestamp presentation
//! and end-to-end latency (`rubylight_protocol::present_clock`).
pub use rubylight_protocol::capture_latency::{
    CAPTURE_CLOCK_REPLY_BYTES, CAPTURE_CLOCK_REPLY_MESSAGE_TYPE, CAPTURE_CLOCK_REQUEST_BYTES,
    CAPTURE_CLOCK_REQUEST_MESSAGE_TYPE, CaptureClockReply, CaptureClockRequest,
};
pub use rubylight_protocol::control::{
    CLOCK_SYNC_MESSAGE_TYPE, CLOCK_SYNC_REPLY_BYTES, ClockSyncReply, ClockSyncRequest,
};
use std::time::Instant;

/// Microseconds on the RTP clock that starts at `epoch`.
fn micros(epoch: Instant, at: Instant) -> u64 {
    at.saturating_duration_since(epoch).as_micros() as u64
}

/// The reply to `payload`, received at `received` and sent now. `None` for a malformed
/// probe, or while no video clock runs (`epoch` unset): the client then keeps probing.
pub fn reply(
    epoch: Option<Instant>,
    received: Instant,
    payload: &[u8],
) -> Option<[u8; CLOCK_SYNC_REPLY_BYTES]> {
    let epoch = epoch?;
    let request = ClockSyncRequest::decode(payload)?;
    let host_receive_us = micros(epoch, received);
    Some(
        ClockSyncReply {
            sequence: request.sequence,
            client_us: request.client_us,
            host_receive_us,
            host_send_us: micros(epoch, Instant::now()).max(host_receive_us),
        }
        .encode(),
    )
}

/// The Vibepollo / Nonary Moonlight capture-clock reply (`0x5511`, 24 bytes LE) to a `0x5510`
/// request (`8` bytes LE), on the exact same video RTP monotonic clock `epoch` as `0x5537`.
/// Returns `None` for non-8-byte payloads (avoiding any collision with 12-byte `FecSummary`) or
/// before the video clock epoch is initialized.
pub fn capture_clock_reply(
    epoch: Option<Instant>,
    received: Instant,
    payload: &[u8],
) -> Option<[u8; CAPTURE_CLOCK_REPLY_BYTES]> {
    let epoch = epoch?;
    let request = CaptureClockRequest::decode(payload)?;
    let host_receive_us = micros(epoch, received);
    // Avoid returning 0 for host_receive_us since 0 denotes unavailable in Vibepollo's clock reply.
    let host_receive_us = host_receive_us.max(1);
    Some(
        CaptureClockReply {
            client_us: request.client_us,
            host_receive_us,
            host_send_us: micros(epoch, Instant::now()).max(host_receive_us),
        }
        .encode(),
    )
}

/// Host monotonic capture-start timestamp in microseconds on `epoch` for the 16-byte video
/// frame header (`0` when `epoch` is unset or `captured` predates `epoch`).
pub fn capture_timestamp_us(epoch: Option<Instant>, captured: Instant) -> u64 {
    let Some(epoch) = epoch else {
        return 0;
    };
    let Some(elapsed) = captured.checked_duration_since(epoch) else {
        return 0;
    };
    (elapsed.as_micros().min(u128::from(u64::MAX)) as u64).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn replies_on_the_rtp_clock_once_video_runs() {
        let probe = ClockSyncRequest {
            sequence: 9,
            client_us: 123_456,
        }
        .encode();
        let received = Instant::now();
        assert_eq!(reply(None, received, &probe), None, "no video clock yet");
        assert_eq!(reply(Some(received), received, &probe[..15]), None);
        let epoch = received - Duration::from_millis(1500);
        let answer =
            ClockSyncReply::decode(&reply(Some(epoch), received, &probe).unwrap()).unwrap();
        assert_eq!(answer.sequence, 9);
        assert_eq!(answer.client_us, 123_456);
        assert_eq!(answer.host_receive_us, 1_500_000);
        assert!(answer.host_send_us >= answer.host_receive_us);
        assert!(answer.host_send_us < 1_500_000 + 1_000_000);
        // The RTP timestamp of a frame stamped at the receive time.
        assert_eq!((answer.host_receive_us * 9 / 100) as u32, 135_000);
    }

    #[test]
    fn capture_clock_reply_encodes_vibepollo_0x5511_on_media_epoch() {
        let req = CaptureClockRequest { client_us: 987_654 }.encode();
        let received = Instant::now();
        assert_eq!(capture_clock_reply(None, received, &req), None);
        assert_eq!(
            capture_clock_reply(Some(received), received, &req[..7]),
            None
        );
        let epoch = received - Duration::from_millis(250);
        let raw = capture_clock_reply(Some(epoch), received, &req).unwrap();
        let decoded = CaptureClockReply::decode(&raw).unwrap();
        assert_eq!(decoded.client_us, 987_654);
        assert_eq!(decoded.host_receive_us, 250_000);
        assert!(decoded.host_send_us >= decoded.host_receive_us);
        assert!(capture_timestamp_us(Some(epoch), received) == 250_000);
        assert!(capture_timestamp_us(None, received) == 0);
    }
}
