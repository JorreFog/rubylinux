//! The frame limiter. RTSS, which caps games from outside on Windows, has no counterpart: a
//! game takes a cap only from MangoHud inside it or from gamescope around it. The host starts
//! its games with MangoHud and a settings file of its own, which MangoHud reads again whenever
//! it changes, so the cap follows the stream. Without a stream the file sets no cap.
use anyhow::{Context, Result};
use butterpollo_config::config::Config;
use butterpollo_media_policy::framegen::{Policy, Rate};
use serde_json::{Value as Json, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

#[path = "../../../windows/io/src/limiter/hooks.rs"]
pub mod hooks;

const FILE: &str = "mangohud.conf";
const MISSING: &str = "The frame limiter needs MangoHud, which is not installed. Install it, or limit the game itself.";

/// Written in place, for MangoHud watches this file, not its name; and never emptied first, for it
/// may read the file between the two and take off the cap. Its length is set only where it changed:
/// MangoHud starts its limiter anew for each change it sees.
fn write(file: &Path, rate: Option<Rate>) -> Result<()> {
    let settings = settings(rate);
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .and_then(|mut open| {
            open.write_all(settings.as_bytes())?;
            let length = settings.len() as u64;
            if open.metadata()?.len() == length {
                return Ok(());
            }
            open.set_len(length)
        })
        .with_context(|| format!("could not write {}", file.display()))
}

/// A smaller change is not worth writing the file for: 0.04 ms a second at 120 fps, and each time
/// MangoHud lets one frame through without a wait.
const STEER_MHZ: u32 = 5;

struct State {
    file: Option<PathBuf>,
    /// The cap [`steer`] wrote in place of `rate`.
    steered: Option<Rate>,
    leases: usize,
    rate: Option<Rate>,
}
static STATE: Mutex<State> = Mutex::new(State {
    file: None,
    steered: None,
    leases: 0,
    rate: None,
});
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What MangoHud reads: the cap, 0 for none, and no overlay.
fn settings(rate: Option<Rate>) -> String {
    let rate = rate.map_or(0, |rate| rate.0);
    format!("fps_limit={}.{:03}\nno_display\n", rate / 1000, rate % 1000)
}
impl State {
    fn set(&mut self, rate: Option<Rate>) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        write(file, rate)?;
        self.steered = None;
        if self.rate != rate {
            tracing::info!(limit_mhz = rate.map_or(0, |rate| rate.0), file = %file.display(), "game frame limit");
        }
        self.rate = rate;
        Ok(())
    }
}

pub fn take_stale_nvidia(_directory: &Path) -> Option<String> {
    None
}
/// Takes off a cap that a host which ended without doing so left behind.
pub fn recover(directory: &Path) -> Result<()> {
    let file = directory.join(FILE);
    if file.exists() {
        std::fs::write(&file, settings(None))?;
    }
    Ok(())
}
/// Whether the configured limiter can apply a cap now.
pub fn provider_usable(_config: &Config) -> bool {
    crate::process::find_program("mangohud").is_some()
}
pub fn warn_automatic_cap_needs_rtss_once(_config: &Config) {}
/// Only a cap the user asked for is missed.
pub fn current_warning(policy: &Policy, explicit: bool) -> Option<String> {
    (explicit && policy.enabled && crate::process::find_program("mangohud").is_none())
        .then(|| MISSING.to_owned())
}
/// Holds the cap; the last one to go takes it off.
pub struct Lease;
impl Lease {
    pub fn warning(&self, policy: &Policy, explicit: bool) -> Option<String> {
        current_warning(policy, explicit)
    }
    pub fn acquire(directory: &Path, config: &Config, policy: &Policy) -> Result<Self> {
        let mut state = state();
        state.leases += 1;
        let lease = Self;
        if policy.enabled && provider_usable(config) {
            state.file = Some(directory.join(FILE));
            if let Err(error) = state.set(Some(policy.rate)) {
                tracing::warn!(error = %format!("{error:#}"), "the frame limit could not be set");
            }
        }
        drop(state);
        Ok(lease)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = state();
        state.leases = state.leases.saturating_sub(1);
        if state.leases == 0
            && let Err(error) = state.set(None)
        {
            tracing::warn!(error = %format!("{error:#}"), "the frame limit could not be taken off");
        }
    }
}
/// Moves a running cap to the policy's rate.
pub fn retarget_rate(_config: &Config, policy: &Policy, on_done: impl FnOnce() + Send + 'static) {
    {
        let mut state = state();
        if state.leases > 0
            && let Err(error) = state.set(policy.enabled.then_some(policy.rate))
        {
            tracing::warn!(error = %format!("{error:#}"), "the frame limit could not be changed");
        }
    }
    on_done();
}
/// Moves a running cap by a hair, to shift when the game's pictures come. The policy's rate stays
/// the one reported and returned to.
pub fn steer(rate: Rate) {
    let mut state = state();
    let Some(current) = state.steered.or(state.rate) else {
        return;
    };
    if state.leases == 0 || current.0.abs_diff(rate.0) < STEER_MHZ {
        return;
    }
    let Some(file) = &state.file else {
        return;
    };
    match write(file, Some(rate)) {
        Ok(()) => {
            tracing::debug!(limit_mhz = rate.0, "game frame limit steered to the latch");
            state.steered = Some(rate);
        }
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "the frame limit could not be steered");
        }
    }
}
pub fn active_rate() -> Option<Rate> {
    state().rate
}
/// What a game is started with to take the cap. Nothing where the app sets MangoHud up itself.
pub fn game_environment<'a>(
    mut own: impl Iterator<Item = &'a String>,
) -> Vec<(&'static str, String)> {
    let state = state();
    match &state.file {
        Some(file) if state.rate.is_some() && !own.any(|key| key.starts_with("MANGOHUD")) => vec![
            ("MANGOHUD", "1".to_owned()),
            ("MANGOHUD_CONFIGFILE", file.to_string_lossy().into_owned()),
        ],
        _ => Vec::new(),
    }
}
pub fn status(config: &Config) -> Json {
    let on = butterpollo_media_policy::framegen::limiter_mode(config)
        != butterpollo_media_policy::framegen::LimiterMode::Off;
    let installed = provider_usable(config);
    json!({"status":true,"enabled":on,"configured_provider":if on {"auto"} else {"none"},
        "active_provider":"none","rtss_available":false,"configured_path":"","path_configured":false,
        "resolved_path":"","path_exists":false,"hooks_found":false,"rtss_version":null,
        "profile_found":false,"can_bootstrap_profile":false,"process_running":false,
        "message":if installed {"MangoHud limits the games the host starts."} else {MISSING}})
}
pub fn follow_display(_display: Option<Rate>) {}
pub fn following() -> bool {
    false
}
pub fn queue_clamping() -> bool {
    false
}
pub fn pending_sign_in() -> bool {
    false
}
pub fn display_read_due(window_due: bool, following: bool) -> bool {
    window_due || following
}
pub fn follow_queue_clamp(_rendered_fps_milli: u32, _gpu_busy_percent: Option<u8>) {}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInApply {
    Idle,
    Finished,
}
pub fn try_apply_pending_sign_in() -> SignInApply {
    SignInApply::Idle
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test: the cap is the process's.
    #[test]
    fn the_cap_follows_the_stream_and_ends_with_it() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        let config = Config::parse("").unwrap();
        let mut policy = Policy::resolve(&config, Rate(119_730), true, "none", false).unwrap();
        *state() = State {
            file: Some(file.clone()),
            leases: 1,
            rate: None,
            steered: None,
        };
        let lease = Lease;
        retarget_rate(&config, &policy, || {});
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "fps_limit=119.730\nno_display\n"
        );
        assert_eq!(active_rate(), Some(Rate(119_730)));
        assert_eq!(game_environment(std::iter::empty()).len(), 2);
        // Steered by a hair, and back at the policy's rate with the next change.
        let limit = || std::fs::read_to_string(&file).unwrap();
        steer(Rate(119_733));
        assert!(limit().starts_with("fps_limit=119.730\n"), "not worth it");
        steer(Rate(99_000));
        assert_eq!(limit(), "fps_limit=99.000\nno_display\n");
        assert_eq!(active_rate(), Some(Rate(119_730)));
        let own = "MANGOHUD_CONFIG".to_owned();
        assert!(game_environment(std::iter::once(&own)).is_empty());
        policy.rate = Rate(59_865);
        retarget_rate(&config, &policy, || {});
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .starts_with("fps_limit=59.865\n")
        );
        drop(lease);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .starts_with("fps_limit=0.000\n")
        );
        assert_eq!(active_rate(), None);
        assert!(game_environment(std::iter::empty()).is_empty());
    }
}
