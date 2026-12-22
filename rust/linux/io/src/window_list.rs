//! The desktop's windows. Wayland tells no client which process a window is of, so only an X11
//! session lists any.
pub struct TopWindow {
    pub pid: u32,
    pub title: String,
    pub foreground: bool,
    pub minimized: bool,
    pub owned: bool,
    pub tool: bool,
    pub cloaked: bool,
}
pub fn visible() -> Vec<TopWindow> {
    vec![]
}
pub fn audio_windows() -> anyhow::Result<Vec<butterpollo_session::audio_scope::DisplayWindow>> {
    anyhow::bail!("this desktop does not say which program a window belongs to")
}
/// Brings a window of `pid` to the front; whether it is there.
pub(crate) fn activate(_pid: u32) -> bool {
    false
}
