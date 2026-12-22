//! What upstream asks Windows about processes and sessions.

use anyhow::Result;

/// Names the account that a journal's entries belong to.
pub(crate) fn own_sid() -> Result<String> {
    // SAFETY: a query without arguments that cannot fail.
    Ok(format!("uid:{}", unsafe { libc::getuid() }))
}
/// The host runs in the user's own session here, never as a system service.
pub(crate) fn is_system() -> bool {
    false
}
