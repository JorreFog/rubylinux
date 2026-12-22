//! Scheduling of the media threads: real-time where the user may use it, as MMCSS gives on
//! Windows, else a better nice value.
use rubylight_linux_io::sched::Raised;

/// Above other programs and below the audio server.
const MEDIA: i32 = 8;

/// The calling thread, raised until this is dropped.
pub struct Priority {
    _raised: Raised,
}
impl Default for Priority {
    fn default() -> Self {
        Self::new()
    }
}
impl Priority {
    pub fn new() -> Self {
        Self {
            _raised: Raised::realtime(MEDIA),
        }
    }
    /// For a borrowed thread: every guard puts its thread back.
    pub fn scoped() -> Self {
        Self::new()
    }
    /// For the threads none of ours may hold up, input first.
    pub fn input() -> Self {
        Self {
            _raised: Raised::realtime(MEDIA + 2),
        }
    }
}
