//! Thread priority: `SCHED_RR` where the process may, else through rtkit, else a lower nice value.
use std::sync::{
    LazyLock, Mutex, Once,
    atomic::{AtomicI32, AtomicU32, Ordering},
};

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

/// Realtime threads of this process, for [`overrun`]; 0 is a free slot.
static REALTIME: [AtomicI32; 64] = [const { AtomicI32::new(0) }; 64];
/// How often a realtime thread ran too long without blocking.
static OVERRUNS: AtomicU32 = AtomicU32::new(0);
/// Uninterrupted realtime CPU after which a thread is put back to normal scheduling, and after
/// which the kernel kills the process. rtkit asks for a hard limit of at most 200 ms.
const RT_SOFT_US: u64 = 100_000;
const RT_HARD_US: u64 = 200_000;

/// SIGXCPU: some realtime thread ran [`RT_SOFT_US`] without blocking. The signal goes to the
/// process, so every raised thread is put back to normal scheduling, whichever one runs this.
extern "C" fn overrun(_signal: i32) {
    // SAFETY: only system calls and atomics, which a signal handler may use; errno is put back.
    unsafe {
        let errno = *libc::__errno_location();
        let param = libc::sched_param { sched_priority: 0 };
        for slot in &REALTIME {
            let thread = slot.load(Ordering::Acquire);
            if thread != 0 {
                libc::syscall(
                    libc::SYS_sched_setscheduler,
                    thread,
                    libc::SCHED_OTHER | RESET_ON_FORK,
                    &raw const param,
                );
            }
        }
        // The kernel moved the soft limit a second up when it sent the signal.
        let mut limit: libc::rlimit64 = std::mem::zeroed();
        let none = std::ptr::null::<libc::rlimit64>();
        if libc::syscall(
            libc::SYS_prlimit64,
            0,
            libc::RLIMIT_RTTIME,
            none,
            &raw mut limit,
        ) == 0
        {
            limit.rlim_cur = RT_SOFT_US;
            let unused = std::ptr::null_mut::<libc::rlimit64>();
            libc::syscall(
                libc::SYS_prlimit64,
                0,
                libc::RLIMIT_RTTIME,
                &raw const limit,
                unused,
            );
        }
        OVERRUNS.fetch_add(1, Ordering::Release);
        *libc::__errno_location() = errno;
    }
}
/// Bounds how long a realtime thread runs without blocking, before the first one is made. With
/// `hard` the kernel's own limit goes down too, which rtkit requires and which cannot be undone.
fn limit_realtime(hard: bool) -> std::io::Result<()> {
    static HANDLER: Once = Once::new();
    // SAFETY: the handler is async-signal-safe and the structures are live and initialised.
    unsafe {
        HANDLER.call_once(|| {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = overrun as extern "C" fn(i32) as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGXCPU, &action, std::ptr::null_mut());
        });
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_RTTIME, &mut limit) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if hard {
            limit.rlim_max = limit.rlim_max.min(RT_HARD_US);
        }
        limit.rlim_cur = RT_SOFT_US.min(limit.rlim_max);
        if libc::setrlimit(libc::RLIMIT_RTTIME, &limit) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
/// For a child between fork and exec: the games a host starts have no handler for the soft
/// limit, whose signal would end them.
pub(crate) fn restore_child_limit() {
    // SAFETY: async-signal-safe system calls on a live structure.
    unsafe {
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_RTTIME, &mut limit) == 0 && limit.rlim_cur < limit.rlim_max
        {
            limit.rlim_cur = limit.rlim_max;
            libc::setrlimit(libc::RLIMIT_RTTIME, &limit);
        }
    }
}

/// rtkit on the system bus: it grants real-time priority to desktop processes that limit
/// themselves with RLIMIT_RTTIME, without any capability.
fn rtkit(priority: i32, thread: i32) -> Result<(), String> {
    static BUS: LazyLock<Mutex<Option<zbus::blocking::Connection>>> =
        LazyLock::new(|| Mutex::new(zbus::blocking::Connection::system().ok()));
    let bus = BUS.lock().unwrap_or_else(|e| e.into_inner());
    let bus = bus.as_ref().ok_or("no system bus")?;
    limit_realtime(true).map_err(|e| e.to_string())?;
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
    slot: Option<usize>,
}
impl Raised {
    /// `SCHED_RR` at `priority` (1 to 20 are what rtkit grants), else the nicest value allowed.
    pub fn realtime(priority: i32) -> Self {
        let thread = thread_id();
        let mut raised = Self {
            thread,
            realtime: false,
            nice: None,
            slot: None,
        };
        // In the table before it is realtime, so that an overrun always finds it. A thread the
        // table has no room for stays an ordinary one.
        raised.slot = REALTIME.iter().position(|slot| {
            slot.compare_exchange(0, thread, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        });
        raised.realtime = raised.slot.is_some()
            && ((limit_realtime(false).is_ok()
                && set_policy(libc::SCHED_RR | RESET_ON_FORK, priority).is_ok())
                || rtkit(priority, thread).is_ok());
        let overruns = OVERRUNS.swap(0, Ordering::AcqRel);
        if overruns > 0 {
            tracing::warn!(
                overruns,
                "stream threads ran over 100 ms without a pause and went back to normal priority: this PC is too slow for the stream's settings"
            );
        }
        if !raised.realtime {
            // SAFETY: both calls only take this thread's id.
            unsafe {
                let before = libc::getpriority(libc::PRIO_PROCESS, thread as u32);
                let raised_to = [-15, -11, -5].into_iter().find(|nice| {
                    *nice < before
                        && libc::setpriority(libc::PRIO_PROCESS, thread as u32, *nice) == 0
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
        // The guard may outlive a move to another thread only by mistake; then the thread keeps
        // its priority and its place in the table.
        if self.thread != thread_id() {
            return;
        }
        if self.realtime {
            // rtkit sets the reset-on-fork flag, which only a privileged process may clear.
            if let Err(error) = set_policy(libc::SCHED_OTHER | RESET_ON_FORK, 0) {
                tracing::warn!(%error, "a thread could not return to normal priority");
            }
        } else if let Some(nice) = self.nice {
            // SAFETY: restores this thread's own nice value.
            unsafe { libc::setpriority(libc::PRIO_PROCESS, self.thread as u32, nice) };
        }
        if let Some(slot) = self.slot {
            REALTIME[slot].store(0, Ordering::Release);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn policy() -> i32 {
        // SAFETY: 0 is the calling thread.
        unsafe { libc::sched_getscheduler(0) }
    }
    /// Skips, saying so, where neither the kernel nor rtkit grants realtime priority.
    #[test]
    fn a_busy_realtime_thread_is_demoted_and_the_process_lives() {
        // Twice: the kernel raises the soft limit each time, and the second overrun would kill
        // the process if the handler did not put it back.
        for _ in 0..2 {
            let ran = std::thread::spawn(|| {
                let raised = Raised::realtime(5);
                if !raised.is_realtime() {
                    return None;
                }
                assert_eq!(policy() & !RESET_ON_FORK, libc::SCHED_RR);
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(600) {
                    std::hint::black_box(0);
                }
                Some(policy() & !RESET_ON_FORK)
            })
            .join()
            .unwrap();
            match ran {
                None => eprintln!("not run: no realtime priority here"),
                Some(after) => assert_eq!(after, libc::SCHED_OTHER),
            }
        }
    }
    #[test]
    fn a_thread_returns_to_normal_priority() {
        std::thread::spawn(|| {
            drop(Raised::realtime(5));
            assert_eq!(policy() & !RESET_ON_FORK, libc::SCHED_OTHER);
        })
        .join()
        .unwrap();
    }
}
