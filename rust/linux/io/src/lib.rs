//! Linux audio, input, process lifecycle, launchers, networking and system I/O, behind the API of
//! `butterpollo-win-io`.
#![cfg(target_os = "linux")]
#![warn(clippy::undocumented_unsafe_blocks)]
#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod net;
pub mod os;
mod os_helpers;
pub mod process;
pub mod steam;

/// The host's folder for sockets, locks and other state that ends with the login:
/// `$XDG_RUNTIME_DIR/rubylight`, or a private folder under the temporary one.
pub fn runtime_dir() -> std::path::PathBuf {
    static DIR: std::sync::LazyLock<std::path::PathBuf> = std::sync::LazyLock::new(|| {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|dir| dir.is_absolute() && dir.is_dir());
        let dir = match base {
            Some(base) => base.join("rubylight"),
            None => std::env::temp_dir().join(format!("rubylight-{me}")),
        };
        let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
        // Another user's folder at a guessable name in /tmp is not used.
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() && meta.uid() == me => dir,
            _ => {
                let own =
                    std::env::temp_dir().join(format!("rubylight-{me}-{}", std::process::id()));
                let _ = std::fs::DirBuilder::new().mode(0o700).create(&own);
                own
            }
        }
    });
    DIR.clone()
}
