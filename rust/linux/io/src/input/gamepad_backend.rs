//! What the shared gamepad thread asks of the Windows driver, for devices that need none.

/// The warning when virtual controllers cannot be made.
pub(super) fn unavailable(error: &anyhow::Error) -> String {
    format!(
        "Virtual controllers are unavailable: {error:#}. Keyboard and mouse input is not affected."
    )
}
pub(super) fn recover_driver() -> bool {
    false
}
pub(super) fn recovery_in_progress() -> bool {
    false
}
