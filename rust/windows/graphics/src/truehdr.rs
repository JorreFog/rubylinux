//! RTX HDR (NVIDIA TrueHDR) through the NVIDIA component's NGX adapter: an SDR
//! capture turned into an FP16 HDR picture before encoding. Creation,
//! conversion and teardown stay on one thread.
use crate::capture::{Device, GpuImage, GpuPool, Pixel};
use crate::nvidia_enhance::describe;
use anyhow::{Context, Result, bail};
use std::{ffi::c_void, ptr};
use windows::{Win32::Graphics::Direct3D11::*, core::Interface};
type Create = unsafe extern "C" fn(*mut c_void, *mut u32) -> *mut c_void;
type Convert =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u32, u32, u32, *mut u32) -> *mut c_void;
type Destroy = unsafe extern "C" fn(*mut c_void);
pub struct Filter {
    state: *mut c_void,
    convert: Convert,
    destroy: Destroy,
    device: Device,
    lock: ID3D11Multithread,
    parameters: [u32; 4],
    pool: GpuPool,
    _dll: libloading::Library,
}
impl Filter {
    /// NGX's contrast, saturation, middle gray and peak
    /// (`butterpollo_media_policy::nvidia_enhance::rtx_parameters`).
    pub fn set_parameters(&mut self, parameters: [u32; 4]) {
        self.parameters = parameters;
    }
    /// The parameters the last conversion used.
    pub fn parameters(&self) -> [u32; 4] {
        self.parameters
    }
    /// A converter on the capture's device.
    pub fn new_gpu(image: &GpuImage, parameters: [u32; 4]) -> Result<Self> {
        Self::new_device(image.gpu.clone(), parameters)
    }
    fn new_device(device: Device, parameters: [u32; 4]) -> Result<Self> {
        if device.vendor != 0x10de {
            bail!("RTX HDR needs an NVIDIA GPU");
        }
        let lock: ID3D11Multithread = device.context.cast()?;
        let dll = crate::nvidia_enhance::load()?;
        // SAFETY: The adapter's ABI 3 (checked by `load`) exports these symbols with these types,
        // and Filter keeps `dll` and `device` while the pointers are used.
        unsafe {
            let create = *dll.get::<Create>(b"butterpollo_truehdr_create\0")?;
            let convert = *dll.get::<Convert>(b"butterpollo_truehdr_convert\0")?;
            let destroy = *dll.get::<Destroy>(b"butterpollo_truehdr_destroy\0")?;
            let mut error = 0;
            let state = create(device.device.as_raw(), &mut error);
            if state.is_null() {
                bail!("RTX HDR could not start: {}", describe(error));
            }
            Ok(Self {
                state,
                convert,
                destroy,
                device,
                lock,
                parameters,
                pool: GpuPool::shared(),
                _dll: dll,
            })
        }
    }
    /// The HDR picture for an SDR capture. NGX's output is copied into a
    /// bounded shared pool before another conversion can overwrite it.
    pub fn apply_gpu(&mut self, image: &GpuImage) -> Result<GpuImage> {
        if image.pixel != Pixel::Bgra8 || image.gpu.device.as_raw() != self.device.device.as_raw() {
            bail!("RTX HDR needs an SDR picture on the capture's GPU");
        }
        // Order D3D11 work after any external producer fence on the GPU without
        // stalling the stream thread on the CPU.
        image.order_d3d11()?;
        // SAFETY: `state` is the live NGX state, created on this device. The adapter takes its own
        // lock and then the device's multithread lock (ABI 3), so this thread holds neither while
        // it converts; the returned texture is only borrowed while it is copied into the pool,
        // under the cached device lock.
        unsafe {
            let [contrast, saturation, middle, peak] = self.parameters;
            let mut error = 0;
            let output = (self.convert)(
                self.state,
                image.texture.as_raw(),
                contrast,
                saturation,
                middle,
                peak,
                &mut error,
            );
            let texture = ID3D11Texture2D::from_raw_borrowed(&output)
                .with_context(|| format!("RTX HDR conversion failed: {}", describe(error)))?;
            self.lock.Enter();
            let result = (|| {
                let mut copy = self.pool.copy(&self.device, texture, None);
                if copy.is_err()
                    && self.pool.shared
                    && crate::device_loss::DeviceLost::d3d11(&self.device.device).is_none()
                {
                    self.pool = GpuPool::default();
                    copy = self.pool.copy(&self.device, texture, None);
                }
                let mut converted =
                    copy?.context("the RTX HDR pictures are all still being encoded")?;
                if self.pool.shared {
                    if converted.ready.is_none() {
                        // Downgrade and re-copy into a non-shared pool so even this transition
                        // frame is non-shareable instead of reaching D3D12 with `ready: None`.
                        self.pool = GpuPool::default();
                        converted = self
                            .pool
                            .copy(&self.device, texture, None)?
                            .context("the RTX HDR pictures are all still being encoded")?;
                        self.device.context.Flush();
                    }
                } else {
                    self.device.context.Flush();
                }
                inherit_rtx_hdr(&mut converted, image);
                Ok(converted)
            })();
            self.lock.Leave();
            result
        }
    }
}

/// Copies timing, pointer, focus, and content identity from an SDR source capture
/// onto its RTX HDR FP16 output, stripping any per-cursor `sdr_white_nits` so
/// `color.hlsl` composites the cursor with RTX HDR's `sdrWhiteScale` instead of an
/// 80-nit fallback.
fn inherit_rtx_hdr(converted: &mut GpuImage, source: &GpuImage) {
    converted.inherit(source);
    converted.clear_cursor_sdr_white();
}

impl Drop for Filter {
    fn drop(&mut self) {
        // Drain queued D3D11 work referencing the TrueHDR filter before releasing
        // its native state (matching `rtx_video::Filter::drop`).
        crate::rtx_video::drain_d3d11_work(&self.device, &self.lock);
        // SAFETY: `state` came from create and is destroyed once, here; `_dll` is dropped after
        // this.
        unsafe {
            (self.destroy)(self.state);
        }
        self.state = ptr::null_mut();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
    };

    fn make_texture(gpu: &Device, format: DXGI_FORMAT) -> Result<Arc<ID3D11Texture2D>> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 16,
            Height: 16,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        // SAFETY: `gpu.device` is live and `desc` describes a valid 16x16 texture.
        unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut tex))? };
        Ok(Arc::new(tex.context("WARP texture")?))
    }

    #[test]
    fn inherit_rtx_hdr_keeps_separated_cursor_and_clears_sdr_white_nits() -> Result<()> {
        let gpu = Device::warp_for_test()?;
        let src_tex = make_texture(&gpu, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        let dst_tex = make_texture(&gpu, DXGI_FORMAT_R16G16B16A16_FLOAT)?;

        let mut source = GpuImage::from_texture(gpu.clone(), src_tex, 16, 16, Pixel::Bgra8, None);
        source.origin = 42;
        source.desktop_updated = false;
        source.separated_cursor = true;
        source.cursor = Some(crate::cursor::Cursor::test_rgba(&gpu, [5, 6], Some(80.0))?);

        let mut converted = GpuImage::from_texture(gpu, dst_tex, 16, 16, Pixel::RgbaF16, None);
        inherit_rtx_hdr(&mut converted, &source);

        assert!(converted.cursor_separated());
        assert_eq!(converted.origin, 42);
        assert!(!converted.desktop_updated);
        let pointer = converted.pointer().expect("cursor inherited");
        assert_eq!(pointer.position, [5, 6]);
        assert_eq!(pointer.sdr_white_nits, None);
        Ok(())
    }
}
