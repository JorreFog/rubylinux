//! Stream-scoped Steam Big Picture policy, state transitions, and crash-recovery journal.
//!
//! When opted in (`steam_big_picture = true`, globally or via device/app overrides),
//! Steam-mediated library games open Steam Big Picture (`steam://open/bigpicture`) before
//! starting and exit Big Picture cleanly (`steam://close/bigpicture`) on terminal app teardown.
//! Resumable disconnects leave Big Picture open, and teardown never cold-starts Steam if
//! `steam.exe` is no longer running.

use crate::state::atomic_write;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Steam URI that enters Big Picture mode.
pub const OPEN_URI: &str = "steam://open/bigpicture";
/// Steam URI that exits Big Picture mode cleanly.
pub const CLOSE_URI: &str = "steam://close/bigpicture";
/// Crash-recovery journal written in the host profile while stream-scoped Big Picture is active.
pub const JOURNAL_FILE: &str = "steam-big-picture.json";

/// Action the host runtime should take in response to a lifecycle event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Leave Steam untouched.
    None,
    /// Open Steam Big Picture (`steam://open/bigpicture`) and persist the crash journal.
    Open,
    /// Close Steam Big Picture (`steam://close/bigpicture`) and clear the crash journal.
    Close,
    /// Steam is no longer running: clear the crash journal without sending a `steam://` URI
    /// so Windows never cold-starts Steam just to close Big Picture.
    SkipSteamNotRunning,
}

/// Crash-safe journal persisted while stream-scoped Steam Big Picture is active.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub app_id: u32,
    pub generation: String,
    pub entered_at_ms: u64,
}

impl Journal {
    pub fn path(profile_dir: &Path) -> PathBuf {
        profile_dir.join(JOURNAL_FILE)
    }

    pub fn write(&self, profile_dir: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        atomic_write(&Self::path(profile_dir), &bytes)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }

    pub fn read(profile_dir: &Path) -> Option<Self> {
        let bytes = std::fs::read(Self::path(profile_dir)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn clear(profile_dir: &Path) -> std::io::Result<()> {
        match std::fs::remove_file(Self::path(profile_dir)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// Pure eligibility rule: whether an app launch should automatically enter stream-scoped
/// Steam Big Picture before starting.
///
/// Only Steam-mediated library games qualify (`steam::launched_through_steam`).
/// Excluded:
/// - Opt-in disabled (`!enabled`)
/// - Nucleus Co-op / background sessions (`is_nucleus` or `is_background`), which launch `.exe` directly
/// - Launcher-only entries or apps that already explicitly launch Big Picture (`steam://open/bigpicture`,
///   `-bigpicture`, `-gamepadui`), which manage their own Big Picture lifecycle
/// - Non-Steam apps and Desktop
pub fn should_enter(
    enabled: bool,
    app: &Value,
    is_nucleus: bool,
    is_background: bool,
    is_launcher_only: bool,
) -> bool {
    if !enabled || is_nucleus || is_background || is_launcher_only {
        return false;
    }
    if already_opens_big_picture(app) {
        return false;
    }
    crate::steam::launched_through_steam(app)
}

fn already_opens_big_picture(app: &Value) -> bool {
    let mentions_bp = |cmd: &str| {
        let lower = cmd.to_ascii_lowercase();
        lower.contains("steam://open/bigpicture")
            || lower.contains("-bigpicture")
            || lower.contains("-gamepadui")
    };
    app.get("cmd")
        .and_then(Value::as_str)
        .is_some_and(mentions_bp)
        || app
            .get("detached")
            .and_then(Value::as_array)
            .is_some_and(|cmds| cmds.iter().filter_map(Value::as_str).any(mentions_bp))
}

/// Pure lifecycle state machine for stream-scoped Steam Big Picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    active: Option<(u32, String)>,
}

impl State {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// App launch started: returns `Action::Open` when eligible and records the active launch.
    pub fn on_launch(&mut self, eligible: bool, app_id: u32, generation: &str) -> Action {
        if !eligible {
            self.active = None;
            return Action::None;
        }
        self.active = Some((app_id, generation.to_owned()));
        Action::Open
    }

    /// Transport disconnected while the game stays running (resumable): Big Picture stays open.
    pub fn on_disconnect(&self) -> Action {
        Action::None
    }

    /// Terminal app teardown (`/cancel`, Close game, Terminate, game exit, shutdown, failed launch):
    /// closes Big Picture only when we entered it AND Steam is still running.
    pub fn on_terminal_teardown(&mut self, steam_running: bool) -> Action {
        if self.active.take().is_none() {
            return Action::None;
        }
        if steam_running {
            Action::Close
        } else {
            Action::SkipSteamNotRunning
        }
    }

    /// Host startup crash recovery when a previous run left `steam-big-picture.json` behind.
    pub fn on_startup_recovery(journal_present: bool, steam_running: bool) -> Action {
        if !journal_present {
            return Action::None;
        }
        if steam_running {
            Action::Close
        } else {
            Action::SkipSteamNotRunning
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn eligibility_targets_only_steam_library_games() {
        let steam_game = json!({
            "name": "Hades",
            "cmd": "cmd /c start \"\" steam://rungameid/1145360",
            "steam-id": "1145360"
        });
        let steam_applaunch = json!({
            "name": "Portal 2",
            "cmd": r#""C:\Program Files (x86)\Steam\steam.exe" -applaunch 620"#
        });
        let desktop = json!({"name": "Desktop"});
        let non_steam = json!({"name": "Notepad", "cmd": r"C:\Windows\notepad.exe"});
        let standalone_bp = json!({
            "name": "Steam Big Picture",
            "detached": ["steam://open/bigpicture"]
        });
        let bp_flag = json!({
            "name": "Steam Gamepad UI",
            "cmd": r"C:\Program Files (x86)\Steam\steam.exe -gamepadui"
        });

        // Disabled setting never enters.
        assert!(!should_enter(false, &steam_game, false, false, false));
        // Eligible Steam library games enter when enabled.
        assert!(should_enter(true, &steam_game, false, false, false));
        assert!(should_enter(true, &steam_applaunch, false, false, false));
        // Nucleus Co-op, background streams, and launcher-only entries never enter.
        assert!(!should_enter(true, &steam_game, true, false, false));
        assert!(!should_enter(true, &steam_game, false, true, false));
        assert!(!should_enter(true, &steam_game, false, false, true));
        // Desktop, non-Steam games, and standalone Big Picture entries never enter.
        assert!(!should_enter(true, &desktop, false, false, false));
        assert!(!should_enter(true, &non_steam, false, false, false));
        assert!(!should_enter(true, &standalone_bp, false, false, false));
        assert!(!should_enter(true, &bp_flag, false, false, false));
    }

    #[test]
    fn lifecycle_handles_launch_resumable_disconnect_and_terminal_quit() {
        let mut state = State::default();
        assert!(!state.is_active());

        // Launch eligible Steam game -> Open.
        assert_eq!(state.on_launch(true, 42, "gen-1"), Action::Open);
        assert!(state.is_active());

        // Resumable disconnect -> untouched.
        assert_eq!(state.on_disconnect(), Action::None);
        assert!(state.is_active());

        // Terminal teardown while Steam is running -> Close.
        assert_eq!(state.on_terminal_teardown(true), Action::Close);
        assert!(!state.is_active());

        // Second teardown is a no-op.
        assert_eq!(state.on_terminal_teardown(true), Action::None);
    }

    #[test]
    fn terminal_quit_never_cold_starts_steam_when_steam_is_not_running() {
        let mut state = State::default();
        assert_eq!(state.on_launch(true, 99, "gen-2"), Action::Open);
        assert_eq!(
            state.on_terminal_teardown(false),
            Action::SkipSteamNotRunning
        );
        assert!(!state.is_active());
    }

    #[test]
    fn startup_recovery_and_journal_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(Journal::read(temp.path()), None);

        let journal = Journal {
            app_id: 570,
            generation: "gen-crash".into(),
            entered_at_ms: 1_700_000_000_000,
        };
        journal.write(temp.path()).unwrap();
        assert_eq!(Journal::read(temp.path()), Some(journal));

        assert_eq!(State::on_startup_recovery(true, true), Action::Close);
        assert_eq!(
            State::on_startup_recovery(true, false),
            Action::SkipSteamNotRunning
        );
        assert_eq!(State::on_startup_recovery(false, true), Action::None);

        Journal::clear(temp.path()).unwrap();
        assert_eq!(Journal::read(temp.path()), None);
        // Clearing twice is idempotent.
        Journal::clear(temp.path()).unwrap();
    }
}
