//! RivaTuner Statistics Server is a Windows program; MangoHud limits frames on Linux
//! ([`crate::limiter`]).
pub fn worker(_name: &str, _parent: u32) -> anyhow::Result<()> {
    anyhow::bail!("RTSS does not run on Linux; the frame limiter uses MangoHud")
}
