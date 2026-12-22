//! Pooled/pre-registered native 4:4:4 surface tracking (`AYUV` and stacked
//! `R16` -> `YUV444_10BIT` over CUDA) and zero-rebuild RTX HDR / RTX Video
//! pre-encode pool texture transition compatibility tracking.
//!
//! Verified against `rust/windows/abi/include/nvEncodeAPI.h` (SDK 13.0):
//! - `NV_ENC_BUFFER_FORMAT_YUV444_10BIT = 0x00100000` (line 394)
//! - `NV_ENC_BUFFER_FORMAT_AYUV = 0x04000000` (line 403)
//! - `NV_ENC_REGISTER_RESOURCE::pitch` alignment rules (lines 2836-2841):
//!   0 for `NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX`, multiple of 4 (`>= width * 2`)
//!   for `NV_ENC_INPUT_RESOURCE_TYPE_CUDADEVICEPTR`.

use crate::capture::{GpuImage, Pixel};
use anyhow::{Result, bail};
use butterpollo_media_policy::{
    nvenc::{Input444, input_444},
    rtsp::Negotiated,
};
use butterpollo_win_abi::nvenc::*;

/// One pre-registered 4:4:4 surface tracked in [`Surface444Pool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Surface444Entry {
    key: usize,
    width: u32,
    height: u32,
    pitch: u32,
    buffer_format: NV_ENC_BUFFER_FORMAT,
}

/// Snapshot of pooled 4:4:4 registration and copy-skip metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Surface444Stats {
    pub(super) mode: Option<Input444>,
    pub(super) pooled_slots: usize,
    pub(super) registrations: u64,
    pub(super) hits: u64,
    pub(super) cuda_copies_skipped: u64,
}

/// Tracks pre-registered native 4:4:4 surfaces (`AYUV` on DirectX and stacked
/// `R16` -> `YUV444_10BIT` on CUDA) across frames so warmed pool targets avoid
/// per-frame re-registration or CUDA reallocation churn.
#[derive(Clone, Debug, Default)]
pub(super) struct Surface444Pool {
    mode: Option<Input444>,
    entries: Vec<Surface444Entry>,
    registrations: u64,
    hits: u64,
    cuda_copies_skipped: u64,
}

impl Surface444Pool {
    pub(super) fn configure(&mut self, stream: &Negotiated) {
        self.mode = stream.yuv444.then(|| input_444(stream.ten_bit()));
        self.entries.clear();
    }

    pub(super) fn record_hit(&mut self, key: usize) {
        if self.mode.is_some() && key != 0 && self.entries.iter().any(|entry| entry.key == key) {
            self.hits += 1;
        }
    }

    pub(super) fn record_registered(
        &mut self,
        key: usize,
        width: u32,
        height: u32,
        pitch: u32,
        resource_type: NV_ENC_INPUT_RESOURCE_TYPE,
        buffer_format: NV_ENC_BUFFER_FORMAT,
    ) -> Result<()> {
        let Some(mode) = self.mode else {
            return Ok(());
        };
        validate_444_registration(mode, width, pitch, resource_type, buffer_format)?;
        if key != 0 && !self.entries.iter().any(|entry| entry.key == key) {
            self.entries.push(Surface444Entry {
                key,
                width,
                height,
                pitch,
                buffer_format,
            });
        }
        self.registrations += 1;
        Ok(())
    }

    pub(super) fn record_cuda_copy_skipped(&mut self) {
        if self.mode == Some(Input444::Planar16) {
            self.cuda_copies_skipped += 1;
        }
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(super) fn stats(&self) -> Surface444Stats {
        Surface444Stats {
            mode: self.mode,
            pooled_slots: self.entries.len(),
            registrations: self.registrations,
            hits: self.hits,
            cuda_copies_skipped: self.cuda_copies_skipped,
        }
    }
}

/// Validate `NV_ENC_REGISTER_RESOURCE` resource type, format, and pitch rules
/// (`nvEncodeAPI.h:394,403,2836-2841`) for native 4:4:4 surfaces.
pub(super) fn validate_444_registration(
    mode: Input444,
    width: u32,
    pitch: u32,
    resource_type: NV_ENC_INPUT_RESOURCE_TYPE,
    buffer_format: NV_ENC_BUFFER_FORMAT,
) -> Result<()> {
    match mode {
        Input444::Ayuv => {
            if resource_type != _NV_ENC_INPUT_RESOURCE_TYPE_NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX {
                bail!("NVENC 8-bit 4:4:4 AYUV requires DIRECTX resource registration");
            }
            if buffer_format != _NV_ENC_BUFFER_FORMAT_NV_ENC_BUFFER_FORMAT_AYUV {
                bail!("NVENC 8-bit 4:4:4 requires NV_ENC_BUFFER_FORMAT_AYUV");
            }
            if pitch != 0 {
                bail!("NVENC DIRECTX resource registration requires pitch == 0 (got {pitch})");
            }
        }
        Input444::Planar16 => {
            if buffer_format != _NV_ENC_BUFFER_FORMAT_NV_ENC_BUFFER_FORMAT_YUV444_10BIT {
                bail!("NVENC 10-bit 4:4:4 requires NV_ENC_BUFFER_FORMAT_YUV444_10BIT");
            }
            if resource_type == _NV_ENC_INPUT_RESOURCE_TYPE_NV_ENC_INPUT_RESOURCE_TYPE_CUDADEVICEPTR
            {
                let min_pitch = width.saturating_mul(2);
                if pitch < min_pitch || !pitch.is_multiple_of(4) {
                    bail!(
                        "NVENC CUDA 10-bit 4:4:4 pitch ({pitch}) must be a multiple of 4 and >= {min_pitch}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Compatibility descriptor of a pre-encode capture or RTX HDR / RTX Video
/// output texture entering `Encoder::encode_gpu`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PoolSurfaceDesc {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixel: Pixel,
    pub(super) shareable: bool,
    pub(super) has_gpu_fence: bool,
}

impl PoolSurfaceDesc {
    pub(super) fn from_image(image: &GpuImage, shareable: bool) -> Self {
        Self {
            width: image.width,
            height: image.height,
            pixel: image.pixel,
            shareable,
            has_gpu_fence: image.ready.is_some(),
        }
    }
}

/// Deterministic action when a new pre-encode pool texture arrives (e.g., from
/// capture, `truehdr::Filter`, or `rtx_video::Filter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PoolAction {
    /// First texture seen for this encoder.
    Initial,
    /// Dimensions, pixel format, and shareability match the active surface:
    /// swap pool textures via GPU fence (`image.ready`) with zero drain and
    /// zero converter/session teardown.
    SwapViaFence,
    /// Dimensions or pixel format changed (for example SDR `Bgra8` <-> FP16
    /// `RgbaF16` when RTX HDR toggles mid-stream): drain pending frames and
    /// rebuild the converter deterministically.
    DrainAndRebuildConverter,
    /// Shareability dropped while running on D3D12 compute (e.g., a pre-encode
    /// filter fell back to a non-shared D3D11 pool): drain safely and require
    /// a visible session rebuild on the D3D11 graphics queue.
    DrainAndRebuildSession,
}

/// Snapshot of zero-rebuild pool swaps vs format-triggered rebuilds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RtxPoolStats {
    pub(super) swaps_via_fence: u64,
    pub(super) converter_rebuilds: u64,
    pub(super) session_rebuilds: u64,
}

/// Tracks pre-encode RTX HDR / RTX Video pool texture compatibility across
/// frames in `Encoder::encode_gpu`.
#[derive(Clone, Debug, Default)]
pub(super) struct RtxPoolTransition {
    active: Option<PoolSurfaceDesc>,
    swaps_via_fence: u64,
    converter_rebuilds: u64,
    session_rebuilds: u64,
}

impl RtxPoolTransition {
    pub(super) fn evaluate(&mut self, next: PoolSurfaceDesc, on_compute: bool) -> PoolAction {
        if on_compute && !next.shareable {
            self.session_rebuilds += 1;
            self.active = Some(next);
            return PoolAction::DrainAndRebuildSession;
        }
        let Some(prev) = self.active else {
            self.active = Some(next);
            return PoolAction::Initial;
        };
        if prev.width == next.width
            && prev.height == next.height
            && prev.pixel == next.pixel
            && (!on_compute || prev.shareable == next.shareable)
        {
            self.swaps_via_fence += 1;
            self.active = Some(next);
            PoolAction::SwapViaFence
        } else {
            self.converter_rebuilds += 1;
            self.active = Some(next);
            PoolAction::DrainAndRebuildConverter
        }
    }

    #[cfg(test)]
    pub(super) fn active(&self) -> Option<PoolSurfaceDesc> {
        self.active
    }

    pub(super) fn stats(&self) -> RtxPoolStats {
        RtxPoolStats {
            swaps_via_fence: self.swaps_via_fence,
            converter_rebuilds: self.converter_rebuilds,
            session_rebuilds: self.session_rebuilds,
        }
    }
}
