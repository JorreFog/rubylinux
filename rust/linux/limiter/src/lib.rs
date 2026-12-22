//! Vulkan layer that holds a game to the host's frame limit.
//!
//! The host starts its games with this layer switched on ([`file`] has the limit). After each
//! `vkQueuePresentKHR` the game's thread waits until the frame's time is over ([`grid`]). Every
//! other call goes to the next layer unchanged. A limiter that reads a settings file anew for each
//! change cannot be steered while a game draws; here a change is one number in shared memory.
//!
//! All entry points are called by the Vulkan loader, which keeps to the rules of `vk_layer.h` for
//! its pointers; each `unsafe` block relies on that.
#![cfg(target_os = "linux")]
#![warn(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]
mod file;
mod grid;

use std::{
    ffi::{CStr, c_char, c_void},
    os::fd::AsRawFd,
    ptr,
    sync::{
        Mutex, OnceLock, PoisonError, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

type Handle = *mut c_void;
type Function = Option<unsafe extern "system" fn()>;
type GetProc = unsafe extern "system" fn(Handle, *const c_char) -> Function;
type CreateInstance = unsafe extern "system" fn(*const Head, *const c_void, *mut Handle) -> i32;
type CreateDevice =
    unsafe extern "system" fn(Handle, *const Head, *const c_void, *mut Handle) -> i32;
type Destroy = unsafe extern "system" fn(Handle, *const c_void);
type Present = unsafe extern "system" fn(Handle, *const c_void) -> i32;

const FAILED: i32 = -3;
const INSTANCE_LINK: u32 = 47;
const DEVICE_LINK: u32 = 48;

/// What every Vulkan structure starts with.
#[repr(C)]
struct Head {
    kind: u32,
    next: *const Head,
}
/// `VkLayerInstanceCreateInfo` and `VkLayerDeviceCreateInfo`.
#[repr(C)]
struct LoaderInfo {
    head: Head,
    function: u32,
    link: *mut Link,
}
/// `VkLayerInstanceLink` and `VkLayerDeviceLink`, which name the second function differently.
#[repr(C)]
struct Link {
    next: *mut Link,
    instance_proc: GetProc,
    second_proc: Option<GetProc>,
}
/// `VkNegotiateLayerInterface`.
#[repr(C)]
pub struct Negotiate {
    kind: u32,
    next: *const c_void,
    version: u32,
    instance_proc: Option<GetProc>,
    device_proc: Option<GetProc>,
    physical_device_proc: Option<GetProc>,
}

struct Instance {
    key: usize,
    proc: GetProc,
    destroy: Option<Destroy>,
}
#[derive(Clone, Copy)]
struct Device {
    key: usize,
    proc: GetProc,
    destroy: Option<Destroy>,
    present: Option<Present>,
}
static INSTANCES: RwLock<Vec<Instance>> = RwLock::new(Vec::new());
static DEVICES: RwLock<Vec<Device>> = RwLock::new(Vec::new());

/// The loader's table, which an instance or device shares with all that belongs to it.
///
/// # Safety
/// `handle` is a dispatchable handle.
unsafe fn key(handle: Handle) -> usize {
    // SAFETY: a dispatchable handle points to its table's address.
    unsafe { *handle.cast::<usize>() }
}
fn instance_proc(key: usize) -> Option<GetProc> {
    let instances = INSTANCES.read().unwrap_or_else(PoisonError::into_inner);
    let instance = instances.iter().find(|instance| instance.key == key)?;
    Some(instance.proc)
}
fn device(key: usize) -> Option<Device> {
    let devices = DEVICES.read().unwrap_or_else(PoisonError::into_inner);
    devices.iter().find(|device| device.key == key).copied()
}

/// The next layer's functions, and the loader's list moved on for that layer.
///
/// # Safety
/// `info` is the create info the loader passed.
unsafe fn take_link(info: *const Head, kind: u32) -> Option<(GetProc, Option<GetProc>)> {
    // SAFETY: the loader's chain is valid, and its own entries are there to be written.
    unsafe {
        let mut entry = (*info).next;
        while !entry.is_null() {
            if (*entry).kind == kind {
                let info = entry.cast_mut().cast::<LoaderInfo>();
                if (*info).function == 0 && !(*info).link.is_null() {
                    let link = (*info).link;
                    (*info).link = (*link).next;
                    return Some(((*link).instance_proc, (*link).second_proc));
                }
            }
            entry = (*entry).next;
        }
        None
    }
}

unsafe extern "system" fn create_instance(
    info: *const Head,
    allocator: *const c_void,
    out: *mut Handle,
) -> i32 {
    // SAFETY: the loader's pointers are valid, and each function has the type its name says.
    unsafe {
        let Some((proc, _)) = take_link(info, INSTANCE_LINK) else {
            return FAILED;
        };
        let Some(create) = proc(ptr::null_mut(), c"vkCreateInstance".as_ptr()) else {
            return FAILED;
        };
        let create: CreateInstance = std::mem::transmute(create);
        let result = create(info, allocator, out);
        if result == 0 {
            let destroy = proc(*out, c"vkDestroyInstance".as_ptr());
            INSTANCES
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Instance {
                    key: key(*out),
                    proc,
                    destroy: std::mem::transmute::<Function, Option<Destroy>>(destroy),
                });
        }
        result
    }
}
unsafe extern "system" fn destroy_instance(instance: Handle, allocator: *const c_void) {
    if instance.is_null() {
        return;
    }
    // SAFETY: a live instance, until the call below.
    let key = unsafe { key(instance) };
    let mut instances = INSTANCES.write().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = instances.iter().position(|instance| instance.key == key) else {
        return;
    };
    let destroy = instances.swap_remove(at).destroy;
    drop(instances);
    if let Some(destroy) = destroy {
        // SAFETY: passes the caller's arguments on.
        unsafe { destroy(instance, allocator) };
    }
}
unsafe extern "system" fn create_device(
    physical: Handle,
    info: *const Head,
    allocator: *const c_void,
    out: *mut Handle,
) -> i32 {
    // SAFETY: as in `create_instance`.
    unsafe {
        let Some((instance_proc, Some(proc))) = take_link(info, DEVICE_LINK) else {
            return FAILED;
        };
        let Some(create) =
            instance_proc(ptr::null_mut(), c"vkCreateDevice".as_ptr()).or_else(|| {
                self::instance_proc(key(physical))?(ptr::null_mut(), c"vkCreateDevice".as_ptr())
            })
        else {
            return FAILED;
        };
        let create: CreateDevice = std::mem::transmute(create);
        let result = create(physical, info, allocator, out);
        if result == 0 {
            let destroy = proc(*out, c"vkDestroyDevice".as_ptr());
            let present = proc(*out, c"vkQueuePresentKHR".as_ptr());
            DEVICES
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Device {
                    key: key(*out),
                    proc,
                    destroy: std::mem::transmute::<Function, Option<Destroy>>(destroy),
                    present: std::mem::transmute::<Function, Option<Present>>(present),
                });
        }
        result
    }
}
unsafe extern "system" fn destroy_device(device: Handle, allocator: *const c_void) {
    if device.is_null() {
        return;
    }
    // SAFETY: a live device, until the call below.
    let key = unsafe { key(device) };
    let mut devices = DEVICES.write().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = devices.iter().position(|device| device.key == key) else {
        return;
    };
    let destroy = devices.swap_remove(at).destroy;
    drop(devices);
    if let Some(destroy) = destroy {
        // SAFETY: passes the caller's arguments on.
        unsafe { destroy(device, allocator) };
    }
}

unsafe extern "system" fn present(queue: Handle, info: *const c_void) -> i32 {
    // SAFETY: a queue has its device's table.
    let Some(present) = device(unsafe { key(queue) }).and_then(|device| device.present) else {
        return FAILED;
    };
    // SAFETY: passes the caller's arguments on.
    let result = unsafe { present(queue, info) };
    wait();
    result
}
/// Holds the game's thread until the frame's time is over.
fn wait() {
    static GRID: Mutex<grid::Grid> = Mutex::new(grid::Grid { due: 0 });
    let period = limit().map_or(0, |limit| limit.load(Ordering::Relaxed));
    let until = GRID
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .next(now(), period);
    if let Some(until) = until {
        let until = libc::timespec {
            tv_sec: (until / 1_000_000_000) as libc::time_t,
            tv_nsec: (until % 1_000_000_000) as libc::c_long,
        };
        // SAFETY: the time is a live local. A signal ends the wait early, which costs nothing.
        unsafe {
            libc::clock_nanosleep(
                libc::CLOCK_MONOTONIC,
                libc::TIMER_ABSTIME,
                &until,
                ptr::null_mut(),
            )
        };
    }
}
fn now() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the out-pointer is a live local.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}
/// The period in the host's file, mapped once for the life of the process.
fn limit() -> Option<&'static AtomicU64> {
    static LIMIT: OnceLock<Option<&'static AtomicU64>> = OnceLock::new();
    *LIMIT.get_or_init(|| map(&std::env::var_os("RUBYLIGHT_LIMITER_FILE")?))
}
fn map(path: &std::ffi::OsStr) -> Option<&'static AtomicU64> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() < file::LENGTH as u64 {
        return None;
    }
    // SAFETY: a new read-only mapping that is never undone. The host keeps the file's length, and
    // a page is aligned for the numbers in it.
    unsafe {
        let start = libc::mmap(
            ptr::null_mut(),
            file::LENGTH,
            libc::PROT_READ,
            libc::MAP_SHARED,
            file.as_raw_fd(),
            0,
        );
        if start == libc::MAP_FAILED || !file::is_ours(*start.cast::<[u8; 8]>()) {
            return None;
        }
        Some(&*start.cast::<AtomicU64>().add(1))
    }
}

/// This layer's own function called `name`.
fn ours(name: &CStr) -> Function {
    let function: *const () = match name.to_bytes() {
        b"vkGetInstanceProcAddr" => get_instance_proc as *const (),
        b"vkCreateInstance" => create_instance as *const (),
        b"vkDestroyInstance" => destroy_instance as *const (),
        b"vkCreateDevice" => create_device as *const (),
        _ => return ours_of_a_device(name),
    };
    // SAFETY: a function of this layer; the caller gives it back the type its name says.
    unsafe { std::mem::transmute::<*const (), Function>(function) }
}
fn ours_of_a_device(name: &CStr) -> Function {
    let function: *const () = match name.to_bytes() {
        b"vkGetDeviceProcAddr" => get_device_proc as *const (),
        b"vkDestroyDevice" => destroy_device as *const (),
        b"vkQueuePresentKHR" => present as *const (),
        _ => return None,
    };
    // SAFETY: as in `ours`.
    unsafe { std::mem::transmute::<*const (), Function>(function) }
}
unsafe extern "system" fn get_instance_proc(instance: Handle, name: *const c_char) -> Function {
    // SAFETY: the loader's name is a string, and its handle is null or an instance.
    unsafe {
        let ours = ours(CStr::from_ptr(name));
        if ours.is_some() || instance.is_null() {
            return ours;
        }
        instance_proc(key(instance))?(instance, name)
    }
}
unsafe extern "system" fn get_device_proc(handle: Handle, name: *const c_char) -> Function {
    // SAFETY: the caller's name is a string, and its handle is a device.
    unsafe {
        let next = device(key(handle))?.proc;
        let theirs = next(handle, name);
        // A device without a swapchain has no present, and must not seem to.
        theirs
            .and_then(|_| ours_of_a_device(CStr::from_ptr(name)))
            .or(theirs)
    }
}

/// # Safety
/// Called by the Vulkan loader with a valid pointer.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub unsafe extern "system" fn vkNegotiateLoaderLayerInterfaceVersion(info: *mut Negotiate) -> i32 {
    // SAFETY: see above.
    let Some(info) = (unsafe { info.as_mut() }) else {
        return FAILED;
    };
    if info.kind != 1 || info.version < 2 {
        return FAILED;
    }
    info.version = 2;
    info.instance_proc = Some(get_instance_proc);
    info.device_proc = Some(get_device_proc);
    info.physical_device_proc = None;
    0
}
