//! The Steam client: where it is, whether it runs, and the user's artwork.
use std::path::{Path, PathBuf};

fn home() -> Option<PathBuf> {
    std::env::home_dir()
}
/// Whether Steam is the Flatpak one.
pub fn flatpak_installed() -> bool {
    let app = "app/com.valvesoftware.Steam";
    Path::new("/var/lib/flatpak").join(app).is_dir()
        || home().is_some_and(|h| h.join(".local/share/flatpak").join(app).is_dir())
}
/// Whether the Steam client runs, so that a `steam://` command never starts it by accident.
pub fn is_running() -> bool {
    crate::process::processes()
        .is_ok_and(|list| list.iter().any(|p| p.started != 0 && p.name == "steam"))
}
/// Steam installations of this user: the native client's data folders, then Flatpak's and
/// Snap's. Links between them (`~/.steam/root`) count once.
pub fn roots() -> Vec<PathBuf> {
    let Some(home) = home() else { return vec![] };
    let mut found: Vec<PathBuf> = Vec::new();
    for folder in [
        ".local/share/Steam",
        ".steam/root",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        ".var/app/com.valvesoftware.Steam/data/Steam",
        "snap/steam/common/.local/share/Steam",
    ] {
        if let Ok(path) = home.join(folder).canonicalize()
            && path.join("steamapps").is_dir()
            && !found.contains(&path)
        {
            found.push(path);
        }
    }
    found
}
pub fn as_session_user_strict<T>(work: impl FnOnce() -> T) -> Option<T> {
    Some(work())
}
fn open_artwork(path: &Path, max_bytes: u64) -> Option<(std::fs::File, std::fs::Metadata)> {
    let file = crate::process::open_unfollowed(path, false).ok()?;
    let meta = file.metadata().ok()?;
    (meta.len() <= max_bytes).then_some((file, meta))
}
/// `(size, modified_unix_secs)` of a local artwork file; links and oversized files are refused.
pub fn stat_user_artwork(path: &Path, max_bytes: u64) -> Option<(u64, u64)> {
    let (_, meta) = open_artwork(path, max_bytes)?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Some((meta.len(), modified))
}
pub fn read_user_artwork(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let (file, _) = open_artwork(path, max_bytes)?;
    let mut bytes = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max_bytes).then_some(bytes)
}
