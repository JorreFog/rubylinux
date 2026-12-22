//! Captures an output through its Wayland compositor. One copy is always asked for ahead of
//! time, so a picture is on its way the moment the compositor shows it.
use super::{
    Device, GpuImage, Picture, Pixel, for_cpu, instant,
    slot::{Runner, Slot},
};
use crate::timing::Signal;
use anyhow::{Context, Result, anyhow};
use butterpollo_config::config::Config;
use rubylight_linux_wlcapture::{self as wl, Error, Options};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long an output that changes its mode may refuse to be captured.
const SETTLE: Duration = Duration::from_secs(3);

pub(super) struct Session {
    runner: Runner,
    cursor: Arc<AtomicBool>,
}
impl Session {
    pub fn open(name: &str, config: &Config) -> Result<Self> {
        let device = Device::for_display(
            name,
            config.get("adapter_name", ""),
            config.get("adapter_pnp_id", ""),
        )?;
        let output = device.display.display_name.clone();
        let cursor = Arc::new(AtomicBool::new(config.boolean("wgc_cursor_capture", true)));
        let wanted = cursor.clone();
        let gpu = !for_cpu(config);
        let options = Options {
            output: (!output.is_empty()).then_some(output),
            cursor: cursor.load(Ordering::Relaxed),
            ten_bit: false,
            dmabuf: gpu.then(|| wl::DmaBuf {
                node: device.node.clone(),
                accepted: Vec::new(),
            }),
        };
        let (runner, ()) = Runner::start("wayland-capture", move |slot, ready| {
            let mut options = options;
            let mut capture = match open(&mut options) {
                Ok(capture) => {
                    tracing::info!(protocol = capture.protocol(), output = ?options.output, gpu_buffers = options.dmabuf.is_some(), "capturing through the compositor");
                    let _ = ready.send(Ok(()));
                    capture
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            while !slot.stopped() {
                let cursor = wanted.load(Ordering::Acquire);
                let step = if cursor == options.cursor {
                    step(&mut capture, &device, slot)
                } else {
                    options.cursor = cursor;
                    Err(Error::Changed)
                };
                let reopened = match step {
                    Ok(()) => continue,
                    Err(Error::Changed) => reopen(&mut options, slot),
                    Err(error) => Err(anyhow!(error)),
                };
                match reopened {
                    Ok(Some(next)) => {
                        capture = next;
                        refresh(&device);
                    }
                    Ok(None) => return,
                    Err(error) => return slot.fail(error),
                }
            }
        })?;
        Ok(Self { runner, cursor })
    }
    pub fn set_cursor(&self, enabled: bool) {
        if self.cursor.swap(enabled, Ordering::AcqRel) != enabled {
            self.runner.wake();
        }
    }
    pub fn take(&self, origin: u64) -> Result<Option<GpuImage>> {
        let mut image = self.runner.take()?;
        if let Some(image) = &mut image {
            image.origin = origin;
        }
        Ok(image)
    }
    pub fn signal(&self) -> &Signal {
        self.runner.signal()
    }
}

/// Opens the capture with GPU buffers when they are wanted. Where the compositor shares none,
/// pictures come through shared memory and the encoder uploads them.
fn open(options: &mut Options) -> Result<wl::Capture> {
    match wl::Capture::open(options) {
        Err(Error::Buffer(why)) if options.dmabuf.is_some() => {
            tracing::warn!(%why, "the compositor shares no GPU buffers with the encoder's GPU; pictures are copied through memory, which costs latency");
            options.dmabuf = None;
            wl::Capture::open(options)
        }
        opened => opened,
    }
    .map_err(|error| match error {
        Error::Unsupported => anyhow!(error).context(
            "this desktop lets programs capture its displays only through the screen-sharing portal",
        ),
        error => anyhow!(error),
    })
}
/// The capture after a mode change: the output may be off for a moment. `None` when stopped.
fn reopen(options: &mut Options, slot: &Slot) -> Result<Option<wl::Capture>> {
    let until = Instant::now() + SETTLE;
    loop {
        if slot.stopped() {
            return Ok(None);
        }
        match open(options) {
            Ok(capture) => return Ok(Some(capture)),
            Err(error) if Instant::now() >= until => {
                return Err(error).context("the capture did not come back after a mode change");
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}
fn refresh(device: &Device) {
    let outputs = rubylight_linux_desktop::outputs().unwrap_or_default();
    if let Some(output) = outputs
        .iter()
        .find(|output| output.name == device.display.display_name)
    {
        device.update(|shown| shown.refresh_mhz = output.refresh_mhz);
    }
}
/// Hands over what is there, else waits for the compositor.
fn step(capture: &mut wl::Capture, device: &Device, slot: &Slot) -> Result<(), Error> {
    let Some(frame) = capture.next(Some(Instant::now()))? else {
        slot.wait(capture.poll_fd());
        return Ok(());
    };
    let detected = Instant::now();
    let stamp = instant(frame.presented_ns, detected);
    let mut image = GpuImage::new(device.clone(), Picture::compositor(frame), Pixel::Bgra8);
    image.detected = detected;
    image.captured = stamp.unwrap_or(detected);
    image.wgc_stamp = stamp;
    slot.put(image);
    Ok(())
}
