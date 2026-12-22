//! The frame limiter. RTSS, which caps games from outside on Windows, has no counterpart: a
//! running game takes a cap only from MangoHud inside it or from gamescope around it.
use anyhow::Result;
use butterpollo_config::config::Config;
use butterpollo_media_policy::framegen::{Policy, Rate};
use serde_json::{Value as Json, json};
use std::path::Path;

#[path = "../../../windows/io/src/limiter/hooks.rs"]
pub mod hooks;

pub fn take_stale_nvidia(_directory: &Path) -> Option<String> {
    None
}
pub fn recover(_directory: &Path) -> Result<()> {
    Ok(())
}
/// Whether the configured limiter can apply a cap now.
pub fn provider_usable(_config: &Config) -> bool {
    false
}
pub fn warn_automatic_cap_needs_rtss_once(_config: &Config) {}
/// Only a cap the user asked for is missed.
pub fn current_warning(policy: &Policy, explicit: bool) -> Option<String> {
    (explicit && policy.enabled).then(|| {
        "The frame limiter is not available on Linux. Limit the game with MangoHud or gamescope."
            .to_owned()
    })
}
pub struct Lease;
impl Lease {
    pub fn warning(&self, policy: &Policy, explicit: bool) -> Option<String> {
        current_warning(policy, explicit)
    }
    pub fn acquire(_directory: &Path, _config: &Config, _policy: &Policy) -> Result<Self> {
        Ok(Self)
    }
}
pub fn retarget_rate(
    _config: &Config,
    _policy: &Policy,
    on_done: impl FnOnce() + Send + 'static,
) {
    on_done();
}
pub fn active_rate() -> Option<Rate> {
    None
}
pub fn status(config: &Config) -> Json {
    let on = butterpollo_media_policy::framegen::limiter_mode(config)
        != butterpollo_media_policy::framegen::LimiterMode::Off;
    json!({"status":true,"enabled":on,"configured_provider":if on {"auto"} else {"none"},
        "active_provider":"none","rtss_available":false,"configured_path":"","path_configured":false,
        "resolved_path":"","path_exists":false,"hooks_found":false,"rtss_version":null,
        "profile_found":false,"can_bootstrap_profile":false,"process_running":false,
        "message":"RTSS needs Windows. Limit the game with MangoHud or gamescope."})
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
