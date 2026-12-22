//! D3D12 NVENC pre-registered input/READBACK ring tracking, GPU-GPU fence
//! chaining (`inputFencePoint` -> encode -> `outputFencePoint`), bounded async
//! submission overlap (`max_in_flight = 1..=2`), and sticky D3D11 demotion on
//! fence timeout or `NV_ENC_ERR_DEVICE_NOT_EXIST`.
//!
//! All D3D12 ABI structs and version macros are verified against
//! `rust/windows/abi/include/nvEncodeAPI.h` (SDK 13.0):
//! - `NV_ENC_FENCE_POINT_D3D12` / `NV_ENC_FENCE_POINT_D3D12_VER` (lines 2771-2784)
//! - `NV_ENC_INPUT_RESOURCE_D3D12` / `NV_ENC_INPUT_RESOURCE_D3D12_VER` (lines 2791-2802)
//! - `NV_ENC_OUTPUT_RESOURCE_D3D12` / `NV_ENC_OUTPUT_RESOURCE_D3D12_VER` (lines 2809-2820)
//! - `NV_ENC_ERR_DEVICE_NOT_EXIST` (line 535)

use super::{COMPLETION_TIMEOUT, MAX_PENDING, Session, drain, runtime};
use anyhow::{Result, bail};
use butterpollo_media_policy::{
    WarningSink as Warnings,
    nvenc::{ApiVersion, d3d12_max_in_flight},
};
use butterpollo_win_abi::nvenc::*;
use std::{
    ffi::c_void,
    fmt,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

/// What a D3D12 slot registers: the conversion's texture as its input, the
/// conversion fence value the driver waits for if registration touches the
/// resource on the GPU, and a READBACK buffer the driver writes the bitstream
/// into.
pub(super) struct D3d12Input {
    pub(super) _resource: Option<ID3D12Resource>,
    pub(super) wait: Option<(*mut c_void, u64)>,
    pub(super) output: *mut c_void,
    pub(super) size: u32,
    pub(super) _output: Option<ID3D12Resource>,
}

/// A D3D12 session's output fence, the next value to assign, the highest value
/// accepted by `nvEncEncodePicture`, and its pre-registered async ring tracker.
pub(super) struct D3d12 {
    pub(super) fence: Rc<dyn runtime::Fence>,
    pub(super) value: u64,
    pub(super) submitted: u64,
    pub(super) ring: D3d12AsyncRing,
}

/// A D3D12 slot's output registration and mapping, and the resource structures
/// each picture passes in place of buffers. Boxed so the driver's pointers to
/// them stay stable while frames are in flight.
#[derive(Default)]
pub(super) struct D3d12Slot {
    pub(super) registered: NV_ENC_REGISTERED_PTR,
    pub(super) mapped: NV_ENC_INPUT_PTR,
    pub(super) input: NV_ENC_INPUT_RESOURCE_D3D12,
    pub(super) output: NV_ENC_OUTPUT_RESOURCE_D3D12,
}

/// Snapshot of pre-registered D3D12 ring reuse and overlap-drain counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct D3d12RingStats {
    pub(super) max_in_flight: usize,
    pub(super) registered_slots: usize,
    pub(super) registrations: u64,
    pub(super) ring_hits: u64,
    pub(super) overlap_drains: u64,
    pub(super) demoted: bool,
}

/// Tracks pre-registered D3D12 input/READBACK slot pairs and enforces bounded
/// async submission overlap (`1..=2` frames in flight).
#[derive(Clone, Debug)]
pub(super) struct D3d12AsyncRing {
    max_in_flight: usize,
    registered_keys: Vec<usize>,
    registrations: u64,
    ring_hits: u64,
    overlap_drains: u64,
    demoted: bool,
}

impl D3d12AsyncRing {
    pub(super) fn new(lowest_latency: bool) -> Self {
        Self {
            max_in_flight: d3d12_max_in_flight(lowest_latency),
            registered_keys: Vec::with_capacity(MAX_PENDING),
            registrations: 0,
            ring_hits: 0,
            overlap_drains: 0,
            demoted: false,
        }
    }

    pub(super) fn max_in_flight(&self) -> usize {
        self.max_in_flight
    }

    /// Record reuse of an already-registered D3D12 input/READBACK pair without
    /// calling `nvEncRegisterResource` again.
    pub(super) fn record_hit(&mut self, key: usize) {
        if key != 0 {
            self.ring_hits += 1;
        }
    }

    /// Record a new pre-registered D3D12 input/READBACK slot pair entering the ring.
    pub(super) fn record_registered(&mut self, key: usize) {
        if key != 0 && !self.registered_keys.contains(&key) {
            self.registered_keys.push(key);
        }
        self.registrations += 1;
    }

    pub(super) fn record_overlap_drain(&mut self) {
        self.overlap_drains += 1;
    }

    pub(super) fn clear(&mut self) {
        self.registered_keys.clear();
    }

    pub(super) fn mark_demoted(&mut self) {
        self.demoted = true;
    }

    pub(super) fn stats(&self) -> D3d12RingStats {
        D3d12RingStats {
            max_in_flight: self.max_in_flight,
            registered_slots: self.registered_keys.len(),
            registrations: self.registrations,
            ring_hits: self.ring_hits,
            overlap_drains: self.overlap_drains,
            demoted: self.demoted,
        }
    }
}

/// Typed D3D12 runtime fault that triggers safe drain and sticky demotion to
/// the D3D11 graphics queue (never switching encoders).
#[derive(Debug)]
pub(super) enum D3d12DemoteReason {
    FenceTimeout(&'static str),
    #[cfg(test)]
    DeviceRemoved,
}

impl fmt::Display for D3d12DemoteReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FenceTimeout(detail) => write!(f, "{detail}"),
            #[cfg(test)]
            Self::DeviceRemoved => f.write_str("the D3D12 device was removed while NVENC encoded"),
        }
    }
}

impl std::error::Error for D3d12DemoteReason {}

/// Build `NV_ENC_INPUT_RESOURCE_D3D12` waiting on the compute conversion's GPU
/// fence (`nvEncodeAPI.h:2771-2802`: `bWait = 1`, `bSignal = 0`).
pub(super) fn input_resource_d3d12(
    api: ApiVersion,
    mapped_input: NV_ENC_INPUT_PTR,
    wait_fence: *mut c_void,
    wait_value: u64,
) -> NV_ENC_INPUT_RESOURCE_D3D12 {
    NV_ENC_INPUT_RESOURCE_D3D12 {
        version: api.structure(1, false),
        pInputBuffer: mapped_input,
        inputFencePoint: runtime::fence_point(api, wait_fence, wait_value, false),
        ..Default::default()
    }
}

/// Build `NV_ENC_OUTPUT_RESOURCE_D3D12` signalling the session's output fence
/// once the READBACK bitstream write finishes (`nvEncodeAPI.h:2771-2820`:
/// `bWait = 0`, `bSignal = 1`).
pub(super) fn output_resource_d3d12(
    api: ApiVersion,
    mapped_output: NV_ENC_INPUT_PTR,
    signal_fence: *mut c_void,
    signal_value: u64,
) -> NV_ENC_OUTPUT_RESOURCE_D3D12 {
    NV_ENC_OUTPUT_RESOURCE_D3D12 {
        version: api.structure(1, false),
        pOutputBuffer: mapped_output,
        outputFencePoint: runtime::fence_point(api, signal_fence, signal_value, true),
        ..Default::default()
    }
}

/// Wire a D3D12 slot's GPU-GPU fence chain (`inputFencePoint` -> encode ->
/// `outputFencePoint`) and return the `NV_ENC_INPUT_RESOURCE_D3D12*` pointer
/// for `NV_ENC_PIC_PARAMS::inputBuffer`.
#[allow(clippy::too_many_arguments)]
pub(super) fn chain_fence_points(
    api: ApiVersion,
    resources: &mut D3d12Slot,
    mapped_input: NV_ENC_INPUT_PTR,
    wait_fence: *mut c_void,
    wait_value: u64,
    mapped_output: NV_ENC_INPUT_PTR,
    signal_fence: *mut c_void,
    signal_value: u64,
) -> NV_ENC_INPUT_PTR {
    resources.mapped = mapped_output;
    resources.input = input_resource_d3d12(api, mapped_input, wait_fence, wait_value);
    resources.output = output_resource_d3d12(api, mapped_output, signal_fence, signal_value);
    (&mut resources.input as *mut NV_ENC_INPUT_RESOURCE_D3D12).cast()
}

/// Whether a runtime D3D12 NVENC error requires sticky demotion to the D3D11
/// graphics queue: fence completion/drain timeout, D3D12 device removal, or
/// `NV_ENC_ERR_DEVICE_NOT_EXIST` (`nvEncodeAPI.h:535`).
///
/// Session limits (`NV_ENC_ERR_OUT_OF_MEMORY` / `NV_ENC_ERR_INCOMPATIBLE_CLIENT_KEY`)
/// NEVER demote because D3D11 shares the same driver session cap.
pub(super) fn is_d3d12_demote_error(error: &anyhow::Error) -> bool {
    if runtime::session_limit(error) {
        return false;
    }
    if error.downcast_ref::<D3d12DemoteReason>().is_some() {
        return true;
    }
    if error
        .downcast_ref::<runtime::DriverError>()
        .is_some_and(|err| err.status() == _NVENCSTATUS_NV_ENC_ERR_DEVICE_NOT_EXIST)
    {
        return true;
    }
    let text = format!("{error:#}");
    text.contains("NVENC completion timed out")
        || text.contains("NVENC drain timed out")
        || text.contains("NVENC output lock timed out")
        || text.contains("D3D12 device was removed")
        || text.contains("NVENC D3D12 overlap drain timed out")
}

/// Safely collect completed D3D12 work and record sticky D3D11 demotion when a
/// D3D12 session encounters a fence timeout or `NV_ENC_ERR_DEVICE_NOT_EXIST`.
/// Returns `true` when sticky demotion was latched.
pub(super) fn safe_drain_and_demote(
    session: &mut Session,
    error: &anyhow::Error,
    warnings: &Arc<dyn Warnings>,
) -> bool {
    if session.d3d12.is_none() || !is_d3d12_demote_error(error) {
        return false;
    }
    // Harvest any already-completed frames without unregistering still-pending
    // slots (Session::close retains unfinished D3D12 resources safely on drop).
    if !session.pending.is_empty() {
        let _ = session.collect();
    }
    if let Some(d3d12) = session.d3d12.as_mut() {
        d3d12.ring.mark_demoted();
    }
    let detail = format!("{error:#}");
    tracing::warn!(
        error = %detail,
        pending = session.pending.len(),
        "NVENC D3D12 session hit fence timeout or device loss; draining safely and stickily demoting to the D3D11 graphics queue"
    );
    warnings.set(
        "encoder_conversion",
        &format!(
            "NVENC D3D12 compute encoding failed ({detail}); switching to the D3D11 graphics queue for the rest of this stream without changing encoders."
        ),
    );
    true
}

impl Session {
    /// Active D3D12 bounded async overlap limit (`1..=2`), or `MAX_PENDING` on
    /// non-D3D12 sessions.
    pub(super) fn d3d12_max_in_flight(&self) -> usize {
        self.d3d12
            .as_ref()
            .map_or(MAX_PENDING, |d3d12| d3d12.ring.max_in_flight())
    }

    pub(super) fn d3d12_ring_stats(&self) -> Option<D3d12RingStats> {
        self.d3d12.as_ref().map(|d3d12| d3d12.ring.stats())
    }

    /// Enforce bounded D3D12 async submission overlap (`max_in_flight = 1..=2`):
    /// before queuing another picture that would exceed `max_in_flight`, drain
    /// the oldest in-flight frame so GPU submission depth stays bounded while
    /// preserving overlap when `max_in_flight == 2`.
    ///
    /// Uses `COMPLETION_TIMEOUT` (3 s) rather than `DRAIN_TIMEOUT` (100 ms) so
    /// transient >100 ms 99%-GPU-load game spikes do not stickily demote D3D12
    /// compute encoding onto the D3D11 graphics queue.
    pub(super) fn ensure_d3d12_overlap(&mut self) -> Result<()> {
        self.ensure_d3d12_overlap_within(COMPLETION_TIMEOUT)
    }

    pub(super) fn ensure_d3d12_overlap_within(&mut self, budget: Duration) -> Result<()> {
        let Some(limit) = self.d3d12.as_ref().map(|d3d12| d3d12.ring.max_in_flight()) else {
            return Ok(());
        };
        if self.pending.len() < limit {
            return Ok(());
        }
        // First try a non-blocking collect so already-completed frames free a
        // slot with zero wait.
        self.collect()?;
        if self.pending.len() < limit {
            return Ok(());
        }
        if let Some(d3d12) = self.d3d12.as_mut() {
            d3d12.ring.record_overlap_drain();
        }
        let started = Instant::now();
        let mut ready_left = None;
        while self.pending.len() >= limit {
            let left = self.pending.len();
            if ready_left == Some(left) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let elapsed = started.elapsed();
            if elapsed >= budget {
                return Err(anyhow::Error::new(D3d12DemoteReason::FenceTimeout(
                    "NVENC D3D12 overlap drain timed out",
                )));
            }
            ready_left = None;
            match self.wait_oldest(budget - elapsed)? {
                drain::DrainWait::Waited => {}
                drain::DrainWait::Ready => ready_left = Some(left),
                drain::DrainWait::Unavailable => std::thread::sleep(Duration::from_millis(1)),
            }
            self.collect()?;
        }
        Ok(())
    }

    /// Helper enforcing non-D3D12 vs D3D12 pre-submission backlog discipline.
    pub(super) fn enforce_pending_bound(&mut self) -> Result<()> {
        if self.d3d12.is_some() {
            return self.ensure_d3d12_overlap();
        }
        if self.pending.len() >= MAX_PENDING {
            self.drain()?;
        }
        Ok(())
    }

    /// Verify a D3D12 session rejects `max_in_flight` overflow even if direct
    /// submission bypasses `enforce_pending_bound`.
    pub(super) fn check_d3d12_slot_capacity(&self) -> Result<()> {
        if let Some(d3d12) = &self.d3d12
            && self.pending.len() >= d3d12.ring.max_in_flight()
        {
            bail!(
                "NVENC D3D12 in-flight limit ({}) reached",
                d3d12.ring.max_in_flight()
            );
        }
        Ok(())
    }
}
