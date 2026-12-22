//! HDR dynamic metadata statistics behind the D3D11 conversion
//! (`butterpollo_media_policy::hdr_dynamic`): the compute conversion's pass
//! (`compute_hdr_stats.rs`), the same shaders on the graphics context. A
//! conversion leaves its source and `Config` constants with [`HdrStats::queue`]
//! or [`HdrStats::queue_values`]; once the frame went to the encoder,
//! [`HdrStats::submit`] uploads any changed `Config` words into its own 80-byte
//! constant buffer, histograms PQ(maxRGB) of that source, and copies the words
//! into one of a ring of staging buffers. Nothing waits for it on the CPU:
//! [`HdrStats::latest`] maps the newest copy the GPU has finished, so a late
//! pass only keeps the previous one current.
use super::*;
use crate::compute::hdr_stats::{
    DesktopStatsKey, HdrStatsReadout, HdrStatsSample, WORDS, desktop_stats_key, grid,
    should_skip_cursor_only_stats,
};

/// Staging copies in flight. Submitting reuses the oldest; one the GPU has
/// not finished by then is dropped for the newer pass.
const RING: usize = 4;
const BYTES: u32 = 4 * WORDS as u32;

/// Tracks the last `[u32; 20]` uploaded into `HdrStats`'s owned 80-byte
/// `Config` constant buffer so redundant `UpdateSubresource` calls are skipped
/// while any change (`sourceSize`, `sdrWhiteScale`, `hdrScale`, `pointerMode`,
/// etc.) triggers a fresh upload.
#[derive(Default)]
struct ConfigCache {
    uploaded: Option<[u32; 20]>,
}
impl ConfigCache {
    fn should_upload(&mut self, next: [u32; 20]) -> bool {
        if self.uploaded == Some(next) {
            false
        } else {
            self.uploaded = Some(next);
            true
        }
    }
}

/// Ensures `cbuffer Config`'s pointer words (`12..17`, including `pointerMode`)
/// are cleared whenever the queued frame has no pointer SRV bound to `t1`.
fn sanitize_stats_constants(mut values: [u32; 20], has_pointer: bool) -> [u32; 20] {
    if !has_pointer {
        values[12..17].fill(0);
    }
    values
}

/// A conversion's pass, left for [`HdrStats::submit`].
struct Queued {
    /// The capture, held until the pass is on the context behind the
    /// conversion that read it.
    image: GpuImage,
    /// Snapshot of `cbuffer Config` for this frame, uploaded into
    /// [`Passes::config`] whenever it changes.
    values: [u32; 20],
    grid: (u32, u32),
    conversion: u64,
}
struct Readback {
    staging: ID3D11Buffer,
    /// The conversion it measured and its sample count.
    measured: Option<(u64, u64)>,
}
/// The pass's GPU objects, made by [`HdrStats::enable`].
struct Passes {
    clear: ID3D11ComputeShader,
    pass: ID3D11ComputeShader,
    /// The words the pass accumulates into (u7).
    words: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
    /// Owned 80-byte `cbuffer Config` (b0) and cache of the last uploaded words.
    config: ID3D11Buffer,
    config_cache: ConfigCache,
    /// `cbuffer Stats` (b3) and the grid it holds.
    grid: (ID3D11Buffer, (u32, u32)),
    ring: Vec<Readback>,
}
/// The statistics pass on the D3D11 conversion's device.
pub(crate) struct HdrStats {
    gpu: Device,
    /// The device's multithread lock, once [`HdrStats::enable`] has it.
    lock: Option<ID3D11Multithread>,
    passes: Option<Passes>,
    queued: Option<Queued>,
    /// The conversions numbered so far: [`HdrStatsReadout::conversion`] counts from 1.
    conversions: u64,
    /// [`HdrStats::stop`]: no more passes are queued.
    stopped: bool,
    /// Desktop signature of the last queued HDR statistics pass, used to skip
    /// redundant GPU histogram passes on cursor-only static-desktop frames.
    last_desktop: Option<DesktopStatsKey>,
    sources: SourceViews,
}
impl HdrStats {
    pub(crate) fn new(gpu: &Device) -> Self {
        Self {
            gpu: gpu.clone(),
            lock: None,
            passes: None,
            queued: None,
            conversions: 0,
            stopped: false,
            last_desktop: None,
            sources: Default::default(),
        }
    }
    /// Measure every HDR conversion from now on, for [`HdrStats::latest`].
    pub(crate) fn enable(&mut self) -> Result<()> {
        anyhow::ensure!(
            !self.stopped,
            "HDR statistics were stopped after a failed pass"
        );
        if self.passes.is_some() {
            return Ok(());
        }
        self.lock = Some(windows::core::Interface::cast(&self.gpu.context)?);
        let device = &self.gpu.device;
        // SAFETY: Calls on the live device; `compile` gets NUL-terminated names, and every
        // descriptor and initial value outlives the call that reads it.
        unsafe {
            let shader = |entry: &'static [u8]| -> Result<ID3D11ComputeShader> {
                let mut shader = None;
                device.CreateComputeShader(
                    &compile(entry, b"cs_5_0\0")?,
                    None,
                    Some(&mut shader),
                )?;
                shader.context("no HDR statistics shader")
            };
            let clear = shader(b"hdr_stats_clear_cs\0")?;
            let pass = shader(b"hdr_stats_cs\0")?;
            let structured = D3D11_BUFFER_DESC {
                ByteWidth: BYTES,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
                StructureByteStride: 4,
                ..Default::default()
            };
            let mut words = None;
            device.CreateBuffer(&structured, None, Some(&mut words))?;
            let words = words.context("no HDR statistics buffer")?;
            let mut view = None;
            device.CreateUnorderedAccessView(
                &words,
                Some(&D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_UNKNOWN,
                    ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D11_BUFFER_UAV {
                            FirstElement: 0,
                            NumElements: WORDS as u32,
                            Flags: 0,
                        },
                    },
                }),
                Some(&mut view),
            )?;
            let initial_config = [0u32; 20];
            let mut config = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 80,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: initial_config.as_ptr().cast(),
                    ..Default::default()
                }),
                Some(&mut config),
            )?;
            let initial = [0u32; 4];
            let mut constants = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: initial.as_ptr().cast(),
                    ..Default::default()
                }),
                Some(&mut constants),
            )?;
            let mut ring = Vec::with_capacity(RING);
            for _ in 0..RING {
                let mut staging = None;
                device.CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..structured
                    },
                    None,
                    Some(&mut staging),
                )?;
                ring.push(Readback {
                    staging: staging.context("no HDR statistics staging buffer")?,
                    measured: None,
                });
            }
            self.passes = Some(Passes {
                clear,
                pass,
                words,
                view: view.context("no HDR statistics view")?,
                config: config.context("no HDR statistics config buffer")?,
                config_cache: ConfigCache::default(),
                grid: (constants.context("no HDR statistics constants")?, (0, 0)),
                ring,
            });
        }
        Ok(())
    }
    /// No more statistics passes: dynamic metadata is off for the rest of
    /// the stream. Drops all GPU shaders, UAV, staging buffers, and source views
    /// immediately so stopped passes retain zero VRAM.
    pub(crate) fn stop(&mut self) {
        self.stopped = true;
        self.queued = None;
        self.passes = None;
        self.lock = None;
        self.last_desktop = None;
        self.sources = Default::default();
    }
    /// Queue a statistics pass for `image` with explicit `cbuffer Config`
    /// constants (from [`frame_constants`] or a converter's snapshot), when
    /// enabled and the stream is HDR. A pass still queued is dropped.
    pub(crate) fn queue_values(&mut self, image: &GpuImage, values: [u32; 20]) {
        // cbuffer Config: sourceSize=0..2, hdr=5.
        if self.passes.is_none() || self.stopped || values[5] == 0 {
            if values[5] == 0 {
                self.last_desktop = None;
            }
            self.queued = None;
            return;
        }
        if should_skip_cursor_only_stats(
            self.last_desktop,
            image.desktop_updated,
            image.origin,
            values,
        ) {
            self.queued = None;
            return;
        }
        self.last_desktop = desktop_stats_key(image.origin, values);
        let values = sanitize_stats_constants(values, image.cursor.is_some());
        self.conversions += 1;
        self.queued = Some(Queued {
            image: image.clone(),
            values,
            grid: grid(values[0], values[1]),
            conversion: self.conversions,
        });
    }
    /// After `converter` converted `image`: leave the pass over its source for
    /// [`HdrStats::submit`], when enabled and the stream is HDR. A pass still
    /// queued is dropped.
    pub(crate) fn queue(&mut self, image: &GpuImage, converter: &Converter) {
        self.queue_values(image, converter.values);
    }
    /// Run the pass the last conversion left. Call it once the frame went to
    /// the encoder: nothing in the conversion's path records, submits or
    /// waits for a pass. The context runs it after the conversion, which set
    /// up the capture's ordering (`GpuImage::order_d3d11`).
    pub(crate) fn submit(&mut self) -> Result<()> {
        let (Some(passes), Some(queued)) = (self.passes.as_mut(), self.queued.take()) else {
            return Ok(());
        };
        let copy = (0..RING)
            .min_by_key(|&copy| {
                passes.ring[copy]
                    .measured
                    .map_or(0, |(conversion, _)| conversion)
            })
            .unwrap_or(0);
        // On this device, as the conversion that read it was.
        let source = source_view(&mut self.sources, &self.gpu, &queued.image)?;
        let cursor_view = queued
            .image
            .cursor
            .as_ref()
            .map(|c| c.d3d11_view(&self.gpu))
            .transpose()?;
        let views = [Some(source), cursor_view];
        let lock = self.lock.as_ref().context("no D3D11 multithread lock")?;
        let grid = queued.grid;
        // SAFETY: The context is held from Enter to Leave with no early return between, every
        // bound object is on this device, and the 80-byte Config and 16-byte Stats arrays
        // outlive their UpdateSubresource calls.
        unsafe {
            let context = &self.gpu.context;
            lock.Enter();
            if passes.config_cache.should_upload(queued.values) {
                context.UpdateSubresource(
                    &passes.config,
                    0,
                    None,
                    queued.values.as_ptr().cast(),
                    0,
                    0,
                );
            }
            if passes.grid.1 != grid {
                let values = [grid.0, grid.1, 0, 0];
                context.UpdateSubresource(&passes.grid.0, 0, None, values.as_ptr().cast(), 0, 0);
                passes.grid.1 = grid;
            }
            context.CSSetShaderResources(0, Some(&views));
            context.CSSetConstantBuffers(0, Some(&[Some(passes.config.clone())]));
            context.CSSetConstantBuffers(3, Some(&[Some(passes.grid.0.clone())]));
            context.CSSetUnorderedAccessViews(
                7,
                1,
                Some([Some(passes.view.clone())].as_ptr()),
                None,
            );
            context.CSSetShader(&passes.clear, None);
            context.Dispatch((WORDS as u32).div_ceil(64), 1, 1);
            context.CSSetShader(&passes.pass, None);
            context.Dispatch(grid.0.div_ceil(16), grid.1.div_ceil(16), 1);
            context.CSSetUnorderedAccessViews(7, 1, Some([None].as_ptr()), None);
            context.CSSetConstantBuffers(3, Some(&[None]));
            context.CSSetConstantBuffers(0, Some(&[None]));
            context.CSSetShaderResources(0, Some(&[None, None]));
            context.CSSetShader(None, None);
            context.CopyResource(&passes.ring[copy].staging, &passes.words);
            context.Flush();
            lock.Leave();
        }
        passes.ring[copy].measured =
            Some((queued.conversion, u64::from(grid.0) * u64::from(grid.1)));
        Ok(())
    }
    /// The newest finished statistics whose conversion is above `newer_than`.
    /// Maps without waiting: a copy the GPU has not finished is skipped.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn latest(&self, newer_than: u64) -> Result<Option<HdrStatsReadout>> {
        self.latest_with(newer_than, HdrStatsReadout::parse)
    }
    /// Zero-allocation variant of [`Self::latest`] for the per-frame dynamic HDR hot path.
    pub(crate) fn latest_sample(&self, newer_than: u64) -> Result<Option<HdrStatsSample>> {
        self.latest_with(newer_than, HdrStatsSample::parse)
    }
    fn latest_with<T>(
        &self,
        newer_than: u64,
        parse: fn(u64, u64, &[u32]) -> Result<T>,
    ) -> Result<Option<T>> {
        let Some(passes) = self.passes.as_ref() else {
            return Ok(None);
        };
        let mut copies: [Option<(usize, u64, u64)>; RING] = [None; RING];
        let mut len = 0;
        for (index, copy) in passes.ring.iter().enumerate() {
            if let Some((conversion, samples)) = copy.measured
                && conversion > newer_than
            {
                copies[len] = Some((index, conversion, samples));
                len += 1;
            }
        }
        if len == 0 {
            return Ok(None);
        }
        copies[..len].sort_unstable_by_key(|entry| std::cmp::Reverse(entry.unwrap().1));
        let lock = self.lock.as_ref().context("no D3D11 multithread lock")?;
        let mut words = [0u32; WORDS];
        let mut ready = None;
        let mut map_error = None;
        // SAFETY: The context is held from Enter to Leave with no early return between; a
        // mapped staging buffer holds `BYTES`, copied into `words` before it is unmapped.
        unsafe {
            lock.Enter();
            for entry in &copies[..len] {
                let (index, conversion, samples) = entry.unwrap();
                let staging = &passes.ring[index].staging;
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                match self.gpu.context.Map(
                    staging,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&mut mapped),
                ) {
                    Ok(()) => {
                        let mapped_words =
                            std::slice::from_raw_parts(mapped.pData.cast::<u32>(), WORDS);
                        words.copy_from_slice(mapped_words);
                        self.gpu.context.Unmap(staging, 0);
                        ready = Some((conversion, samples));
                        break;
                    }
                    Err(error)
                        if error.code()
                            == windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING => {}
                    Err(error) => {
                        map_error = Some(error);
                        break;
                    }
                }
            }
            lock.Leave();
        }
        if let Some(error) = map_error {
            return Err(error).context("HDR statistics readback");
        }
        let Some((conversion, samples)) = ready else {
            return Ok(None);
        };
        parse(conversion, samples, &words).map(Some)
    }
}

#[cfg(test)]
mod hdr_stats_config_tests {
    use super::*;

    #[test]
    fn config_cache_uploads_on_first_use_and_every_constant_change() {
        let config = butterpollo_media_policy::rtsp::Negotiated {
            width: 1920,
            height: 1080,
            codec: 1,
            hdr: true,
            ..Default::default()
        };
        let mut cache = ConfigCache::default();

        // Simulate a prior shader-fallback frame with non-unit hdrScale and a cursor.
        let mut fallback = constants(&config, (1920, 1080, Pixel::RgbaF16), [240., 1.5], None);
        fallback[12..17].copy_from_slice(&[100, 200, 32, 32, pack_pointer_mode(false, Some(240.))]);
        assert!(cache.should_upload(fallback));
        assert!(!cache.should_upload(fallback));

        // Next frame runs through AMF VPE (no cursor, clean hdrScale = 1.0):
        // HdrStats owns its own Config buffer and must upload the fresh constants
        // with pointerMode = 0 and hdrScale = 1.0 instead of reusing stale values.
        let vpe = constants(&config, (1920, 1080, Pixel::RgbaF16), [240., 1.0], None);
        assert_eq!(vpe[10], 1.0f32.to_bits());
        assert_eq!(vpe[16], 0);
        assert!(cache.should_upload(vpe));
        assert!(!cache.should_upload(vpe));

        // Changing SDR white brightness or source size triggers an upload again.
        let brighter = constants(&config, (1920, 1080, Pixel::RgbaF16), [320., 1.0], None);
        assert!(cache.should_upload(brighter));
        let resized = constants(&config, (2560, 1440, Pixel::RgbaF16), [320., 1.0], None);
        assert!(cache.should_upload(resized));
    }

    #[test]
    fn sanitize_stats_constants_clears_pointer_words_when_no_pointer_bound() {
        let config = butterpollo_media_policy::rtsp::Negotiated {
            width: 1920,
            height: 1080,
            codec: 1,
            hdr: true,
            ..Default::default()
        };
        let mut values = constants(&config, (1920, 1080, Pixel::RgbaF16), [200., 1.0], None);
        values[12..17].copy_from_slice(&[50, 60, 32, 32, pack_pointer_mode(true, Some(200.))]);
        values[17] = 1;
        values[18] = 1;
        values[19] = tone_map_peak(1000);

        let with_pointer = sanitize_stats_constants(values, true);
        assert_eq!(with_pointer, values);

        let without_pointer = sanitize_stats_constants(values, false);
        assert_eq!(without_pointer[12..17], [0; 5]);
        assert_eq!(without_pointer[..12], values[..12]);
        assert_eq!(without_pointer[17..], values[17..]);
    }

    #[test]
    fn cursor_only_skip_clears_stale_unsubmitted_queued_pass() {
        let Ok(_com) = crate::capture::ComGuard::new() else {
            return;
        };
        let Ok(gpu) = crate::capture::Device::new("") else {
            return;
        };
        let mut stats = HdrStats::new(&gpu);
        if stats.enable().is_err() {
            return;
        }
        let mut image = crate::capture::GpuImage::upload_settled(
            &gpu,
            &crate::capture::Image {
                width: 64,
                height: 64,
                stride: 64 * 4,
                bytes: vec![128; 64 * 64 * 4],
                captured: std::time::Instant::now(),
                pixel: Pixel::Bgra8,
            },
        )
        .expect("upload test image");
        let config = butterpollo_media_policy::rtsp::Negotiated {
            width: 64,
            height: 64,
            codec: 1,
            hdr: true,
            ..Default::default()
        };
        let mut values = constants(&config, (64, 64, Pixel::RgbaF16), [200., 1.0], None);
        values[5] = 1;

        image.origin = 7;
        image.desktop_updated = true;
        stats.queue_values(&image, values);
        assert!(stats.queued.is_some());

        // Cursor-only follow-up before `submit()` must drop the stale queued pass
        // instead of leaving an older `GpuImage` reference queued.
        image.desktop_updated = false;
        values[12] = 12;
        values[13] = 24;
        stats.queue_values(&image, values);
        assert!(stats.queued.is_none());
    }
}
