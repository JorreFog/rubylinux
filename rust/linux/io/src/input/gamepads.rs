//! Virtual controllers.
use super::*;
use anyhow::anyhow;

pub(super) const DEFAULT_MOTION_RATE_HZ: u16 = 200;
#[derive(Clone, Debug, Default)]
pub(super) struct PadMemory {
    pub(super) steam_at_arrival: BTreeMap<u16, bool>,
    pub(super) steam_fallbacks: BTreeSet<u16>,
}
pub struct Gamepads {}
/// Whether this user may make virtual controllers.
pub(super) fn available() -> bool {
    false
}
impl Gamepads {
    pub(super) fn open_options(
        _profile: u16,
        _policy: butterpollo_input_policy::input_policy::Policy,
        _warnings: std::sync::Arc<butterpollo_session::session::Warnings>,
    ) -> Result<Self> {
        Err(anyhow!("this build has none"))
    }
}
impl gamepad_thread::Pads for Gamepads {
    fn apply(&mut self, _event: &Event) -> Result<()> {
        Ok(())
    }
    fn refresh(&mut self) -> Result<()> {
        Ok(())
    }
    fn feedback(&mut self) -> Vec<(u16, u16, Vec<u8>)> {
        vec![]
    }
    fn motion_supported(&self, _id: u16) -> bool {
        false
    }
    fn plugged(&self) -> bool {
        false
    }
    fn release_all(&mut self) -> Result<()> {
        Ok(())
    }
}
