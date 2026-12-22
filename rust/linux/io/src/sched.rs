//! Thread priority: `SCHED_RR` where the process may, else through rtkit, else a lower nice value.
use std::sync::{LazyLock, Mutex};

const RESET_ON_FORK: i32 = 0x4000_0000;

fn thread_id() -> i32 {
    // SAFETY: gettid has no preconditions.
    unsafe { libc::gettid() }
}

fn set_policy(policy: i32, priority: i32) -> std::io::Result<()> {
    let param = libc::sched_param {
        sched_priority: priority,
    };
    // SAFETY: the parameter is live; 0 is the calling thread.
    if unsafe { libc::sched_setscheduler(0, policy, &param) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// rtkit on the system bus: it grants real-time priority to desktop processes that limit
/// themselves with RLIMIT_RTTIME, without any capability.
fn rtkit(priority: i32, thread: i32) -> Result<(), String> {
    static BUS: LazyLock<Mutex<Option<zbus::blocking::Connection>>> =
        LazyLock::new(|| Mutex::new(zbus::blocking::Connection::system().ok()));
    let bus = BUS.lock().unwrap_or_else(|e| e.into_inner());
    let bus = bus.as_ref().ok_or("no system bus")?;
    // 200 ms of uninterrupted CPU is rtkit's own upper bound.
    let limit = libc::rlimit {
        rlim_cur: 200_000,
        rlim_max: 200_000,
    };
    // SAFETY: a live limit structure for this process.
    unsafe { libc::setrlimit(libc::RLIMIT_RTTIME, &limit) };
    let pid = u64::from(std::process::id());
    bus.call_method(
        Some("org.freedesktop.RealtimeKit1"),
        "/org/freedesktop/RealtimeKit1",
        Some("org.freedesktop.RealtimeKit1"),
        "MakeThreadRealtimeWithPID",
        &(pid, thread as u64, priority as u32),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The calling thread above ordinary work while this lives.
#[derive(Debug)]
pub struct Raised {
    thread: i32,
    realtime: bool,
    nice: Option<i32>,
}
impl Raised {
    /// `SCHED_RR` at `priority` (1 to 20 are what rtkit grants), else the nicest value allowed.
    pub fn realtime(priority: i32) -> Self {
        let thread = thread_id();
        let mut raised = Self {
            thread,
            realtime: false,
            nice: None,
        };
        raised.realtime = set_policy(libc::SCHED_RR | RESET_ON_FORK, priority).is_ok()
            || rtkit(priority, thread).is_ok();
        if !raised.realtime {
            // SAFETY: both calls only take this thread's id.
            unsafe {
                let before = libc::getpriority(libc::PRIO_PROCESS, thread as u32);
                let raised_to = [-15, -11, -5].into_iter().find(|nice| {
                    *nice < before && libc::setpriority(libc::PRIO_PROCESS, thread as u32, *nice) == 0
                });
                raised.nice = raised_to.map(|_| before);
            }
            static SAID: std::sync::Once = std::sync::Once::new();
            if raised.nice.is_none() {
                SAID.call_once(|| {
                    tracing::warn!(
                        "stream threads run at normal priority: neither CAP_SYS_NICE nor rtkit is available. Install rtkit, or give the service LimitRTPRIO, to keep frame pacing steady under load"
                    );
                });
            }
        }
        raised
    }
    pub fn is_realtime(&self) -> bool {
        self.realtime
    }
}
impl Drop for Raised {
    fn drop(&mut self) {
        // The guard may outlive a move to another thread only by mistake; then it does nothing.
        if self.thread != thread_id() {
            return;
        }
        if self.realtime {
            let _ = set_policy(libc::SCHED_OTHER, 0);
        } else if let Some(nice) = self.nice {
            // SAFETY: restores this thread's own nice value.
            unsafe { libc::setpriority(libc::PRIO_PROCESS, self.thread as u32, nice) };
        }
    }
}

/// Lowers the calling thread for good: nice 10, best-effort I/O at its lowest level.
pub fn lower_current_thread() {
    set_background(10, (2 << 13) | 7);
}
pub(crate) fn set_background(nice: i32, io: i32) {
    const IOPRIO_WHO_PROCESS: i32 = 1;
    // SAFETY: both calls only change the calling thread.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, thread_id() as u32, nice);
        libc::syscall(libc::SYS_ioprio_set, IOPRIO_WHO_PROCESS, 0, io);
    }
}
