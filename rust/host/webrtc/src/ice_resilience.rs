//! WebRTC ICE disconnect grace, fast ICE restart state machine, client trickle ICE candidate
//! intake, and same-family local candidate collection.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use str0m::Candidate;

/// Total disconnect grace period before ending a WebRTC session. Gives browsers enough headroom
/// for Wi-Fi roaming, tab resume, and a fast ICE restart.
pub const DISCONNECT_GRACE: Duration = Duration::from_secs(12);
/// Wait after an ICE disconnect before asking the signalling layer for an ICE restart offer.
pub const ICE_RESTART_DELAY: Duration = Duration::from_secs(2);
/// Minimum spacing between successive ICE restart triggers within one outage.
pub const ICE_RESTART_COOLDOWN: Duration = Duration::from_secs(4);
/// Maximum ICE restart attempts allowed within a single disconnect grace window.
pub const MAX_ICE_RESTARTS: u32 = 2;

/// Action decided by [`IceRestartState::poll`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IceAction {
    None,
    /// Path stayed down past [`ICE_RESTART_DELAY`]: trigger a fast ICE restart.
    TriggerRestart,
    /// Path did not recover within [`DISCONNECT_GRACE`]: close the session.
    GraceExpired,
}

/// Tracks one session's ICE outage grace window and fast ICE restart retries.
#[derive(Clone, Debug, Default)]
pub struct IceRestartState {
    disconnected_since: Option<Instant>,
    restarts: u32,
    last_restart: Option<Instant>,
}

impl IceRestartState {
    pub fn disconnected_since(&self) -> Option<Instant> {
        self.disconnected_since
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected_since.is_some()
    }

    #[cfg(test)]
    pub fn restart_count(&self) -> u32 {
        self.restarts
    }

    /// Record that ICE entered a disconnected/checking state after previously being connected.
    /// Returns `true` when this transitions from connected to disconnected.
    pub fn on_disconnected(&mut self, now: Instant) -> bool {
        if self.disconnected_since.is_some() {
            return false;
        }
        self.disconnected_since = Some(now);
        self.restarts = 0;
        self.last_restart = None;
        true
    }

    /// Record that ICE re-established connectivity. Returns `true` if recovering from an outage.
    pub fn on_reconnected(&mut self) -> bool {
        let was = self.disconnected_since.take().is_some();
        self.restarts = 0;
        self.last_restart = None;
        was
    }

    /// Next instant when [`Self::poll`] needs to run while disconnected.
    pub fn next_deadline(&self) -> Option<Instant> {
        let since = self.disconnected_since?;
        let grace = since + DISCONNECT_GRACE;
        if self.restarts >= MAX_ICE_RESTARTS {
            return Some(grace);
        }
        let restart_at = match self.last_restart {
            None => since + ICE_RESTART_DELAY,
            Some(last) => last + ICE_RESTART_COOLDOWN,
        };
        Some(grace.min(restart_at))
    }

    /// Evaluate the outage timers at `now`.
    pub fn poll(&mut self, now: Instant) -> IceAction {
        let Some(since) = self.disconnected_since else {
            return IceAction::None;
        };
        if now >= since + DISCONNECT_GRACE {
            return IceAction::GraceExpired;
        }
        if self.restarts < MAX_ICE_RESTARTS {
            let restart_at = match self.last_restart {
                None => since + ICE_RESTART_DELAY,
                Some(last) => last + ICE_RESTART_COOLDOWN,
            };
            if now >= restart_at {
                self.restarts += 1;
                self.last_restart = Some(now);
                return IceAction::TriggerRestart;
            }
        }
        IceAction::None
    }
}

/// Outcome of parsing a client trickle ICE candidate message.
#[derive(Debug)]
pub enum TrickleCandidate {
    Candidate(Candidate),
    EndOfCandidates,
    Invalid(String),
}

/// Parse a client trickle ICE candidate line (accepting `candidate:...`, `a=candidate:...`, or
/// bare candidate payloads, and treating empty/end-of-candidates cleanly).
pub fn parse_trickle_candidate(raw: &str) -> TrickleCandidate {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("end-of-candidates")
        || trimmed.eq_ignore_ascii_case("a=end-of-candidates")
    {
        return TrickleCandidate::EndOfCandidates;
    }
    let stripped = trimmed.strip_prefix("a=").unwrap_or(trimmed);
    let normalized = if stripped.starts_with("candidate:") {
        stripped.to_owned()
    } else {
        format!("candidate:{stripped}")
    };
    match Candidate::from_sdp_string(&normalized) {
        Ok(candidate) => {
            if candidate.addr().ip().is_unspecified() || candidate.addr().port() == 0 {
                TrickleCandidate::Invalid("unspecified address or zero port".into())
            } else {
                TrickleCandidate::Candidate(candidate)
            }
        }
        Err(error) => TrickleCandidate::Invalid(error.to_string()),
    }
}

/// Build local host candidates for `bound` and optional same-family reachable/forwarded addresses
/// (e.g. a router's forwarded address matching `bound`'s IP family). Cross-family addresses are
/// always filtered out so a single-family UDP socket never advertises an unreachable address family.
pub fn collect_local_candidates(bound: SocketAddr, extra_ips: &[IpAddr]) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    if let Ok(primary) = Candidate::host(bound, "udp") {
        seen.push(bound);
        out.push(primary);
    }
    let allow_loopback = bound.ip().is_loopback();
    for ip in extra_ips {
        let ip = ip.to_canonical();
        if ip.is_ipv4() != bound.is_ipv4()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (ip.is_loopback() && !allow_loopback)
        {
            continue;
        }
        let addr = SocketAddr::new(ip, bound.port());
        if seen.contains(&addr) {
            continue;
        }
        if let Ok(candidate) = Candidate::host(addr, "udp") {
            seen.push(addr);
            out.push(candidate);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn ice_restart_triggers_within_12s_grace_and_resets_on_reconnect() {
        let start = Instant::now();
        let mut state = IceRestartState::default();
        assert!(state.on_disconnected(start));
        assert!(!state.on_disconnected(start + Duration::from_secs(1)));

        assert_eq!(state.poll(start + Duration::from_secs(1)), IceAction::None);
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY),
            IceAction::TriggerRestart
        );
        assert_eq!(state.restart_count(), 1);
        // Cooldown holds back a second restart until 4 s later.
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY + Duration::from_secs(2)),
            IceAction::None
        );
        assert_eq!(
            state.poll(start + ICE_RESTART_DELAY + ICE_RESTART_COOLDOWN),
            IceAction::TriggerRestart
        );
        assert_eq!(state.restart_count(), 2);
        // No third restart; still alive until 12 s grace expires.
        assert_eq!(state.poll(start + Duration::from_secs(11)), IceAction::None);
        assert_eq!(
            state.poll(start + DISCONNECT_GRACE),
            IceAction::GraceExpired
        );

        assert!(state.on_reconnected());
        assert!(!state.is_disconnected());
        assert_eq!(state.restart_count(), 0);
    }

    #[test]
    fn trickle_candidate_parses_prefixes_end_marker_and_rejects_malformed() {
        let c1 =
            parse_trickle_candidate("candidate:1 1 udp 2113929471 192.168.1.40 50000 typ host");
        assert!(
            matches!(c1, TrickleCandidate::Candidate(c) if c.addr() == "192.168.1.40:50000".parse().unwrap())
        );

        let c2 =
            parse_trickle_candidate("a=candidate:2 1 udp 2113929471 2001:db8::5 51000 typ host");
        assert!(
            matches!(c2, TrickleCandidate::Candidate(c) if c.addr() == "[2001:db8::5]:51000".parse().unwrap())
        );

        assert!(matches!(
            parse_trickle_candidate(""),
            TrickleCandidate::EndOfCandidates
        ));
        assert!(matches!(
            parse_trickle_candidate("a=end-of-candidates"),
            TrickleCandidate::EndOfCandidates
        ));
        assert!(matches!(
            parse_trickle_candidate("not a candidate"),
            TrickleCandidate::Invalid(_)
        ));
    }

    #[test]
    fn collect_local_candidates_filters_wrong_family_and_keeps_same_family() {
        let bound: SocketAddr = "192.168.1.10:8001".parse().unwrap();
        let wrong_family_v6: IpAddr = "2001:db8::10".parse().unwrap();
        let forwarded_v4: IpAddr = "203.0.113.42".parse().unwrap();
        let candidates = collect_local_candidates(
            bound,
            &[
                wrong_family_v6,
                forwarded_v4,
                bound.ip(),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
            ],
        );
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].addr(), bound);
        assert_eq!(candidates[1].addr(), SocketAddr::new(forwarded_v4, 8001));
    }
}
