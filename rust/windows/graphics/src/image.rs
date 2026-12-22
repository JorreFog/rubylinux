//! Cover images: any format Windows can decode, written as PNG for Moonlight.

use anyhow::{Context, Result};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream},
    },
    core::HSTRING,
};

/// Maximum source image file size decoded by WIC (16 MiB).
pub const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum single edge decoded into a PNG cover (8192 px).
const MAX_DIMENSION: u32 = 8192;
/// Maximum total pixel count decoded into a PNG cover (64 MP).
const MAX_PIXELS: u64 = 64_000_000;

/// Rejects image inputs larger than [`MAX_SOURCE_BYTES`] before opening in WIC.
fn check_source_size(bytes: u64) -> Result<()> {
    anyhow::ensure!(
        bytes <= MAX_SOURCE_BYTES,
        "image source is too large ({bytes} bytes, max {MAX_SOURCE_BYTES})"
    );
    Ok(())
}

/// Rejects zero or oversized frame dimensions before allocating decoded buffers or encoding.
fn check_dimensions(width: u32, height: u32) -> Result<()> {
    anyhow::ensure!(
        width > 0
            && height > 0
            && width <= MAX_DIMENSION
            && height <= MAX_DIMENSION
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "image dimensions {width}x{height} exceed safe decode limits"
    );
    Ok(())
}

fn factory() -> Result<IWICImagingFactory> {
    // SAFETY: CoCreateInstance only reads the static CLSID, and callers hold a ComGuard.
    Ok(unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? })
}
fn frame(factory: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapFrameDecode> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("inspecting {}", path.display()))?
        .len();
    check_source_size(size).with_context(|| format!("decoding {}", path.display()))?;
    // SAFETY: COM is initialised by the caller's ComGuard and the path HSTRING outlives the call.
    unsafe {
        let decoder = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .with_context(|| format!("decoding {}", path.display()))?;
        Ok(decoder.GetFrame(0)?)
    }
}
fn frame_from_bytes(
    factory: &IWICImagingFactory,
    bytes: &[u8],
) -> Result<(IWICStream, IWICBitmapFrameDecode)> {
    check_source_size(bytes.len() as u64)?;
    // SAFETY: COM is initialised by the caller's ComGuard; the returned `IWICStream` and
    // `IWICBitmapFrameDecode` must be dropped before `bytes` ends its borrow.
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let istream: &IStream = &stream;
        let decoder = factory.CreateDecoderFromStream(
            istream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        Ok((stream, frame))
    }
}
/// An image's width and height.
pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    let _com = crate::capture::ComGuard::new()?;
    let factory = factory()?;
    let frame = frame(&factory, path)?;
    let (mut width, mut height) = (0, 0);
    // SAFETY: COM is initialised by `_com`, and `width` and `height` are live out-pointers.
    unsafe { frame.GetSize(&mut width, &mut height)? };
    Ok((width, height))
}
/// An in-memory image's width and height.
pub fn dimensions_bytes(bytes: &[u8]) -> Result<(u32, u32)> {
    let _com = crate::capture::ComGuard::new()?;
    let factory = factory()?;
    let (_stream, frame) = frame_from_bytes(&factory, bytes)?;
    let (mut width, mut height) = (0, 0);
    // SAFETY: COM is initialised by `_com`, `bytes` outlives `_stream` and `frame`, and `width`
    // and `height` are live out-pointers.
    unsafe { frame.GetSize(&mut width, &mut height)? };
    Ok((width, height))
}

/// Decode a local image file (PNG, JPEG, BMP, etc.) into top-down 32bpp BGRA pixels,
/// scaling down proportionally if either edge exceeds `max_dimension`.
pub fn decode_bgra(path: &Path, max_dimension: u32) -> Result<(u32, u32, Vec<u8>)> {
    let _com = crate::capture::ComGuard::new()?;
    let factory = factory()?;
    let frame = frame(&factory, path)?;
    // SAFETY: COM is initialised by `_com` for the entire block; all WIC interfaces and buffers
    // are sized from validated dimensions before `CopyPixels`.
    unsafe {
        let (mut src_w, mut src_h) = (0u32, 0u32);
        frame.GetSize(&mut src_w, &mut src_h)?;
        check_dimensions(src_w, src_h)?;
        let max_dim = max_dimension.max(1);
        let (dst_w, dst_h) = if src_w > max_dim || src_h > max_dim {
            if src_w >= src_h {
                let h = ((u64::from(src_h) * u64::from(max_dim)) / u64::from(src_w)).max(1) as u32;
                (max_dim, h)
            } else {
                let w = ((u64::from(src_w) * u64::from(max_dim)) / u64::from(src_h)).max(1) as u32;
                (w, max_dim)
            }
        } else {
            (src_w, src_h)
        };
        let source: IWICBitmapSource = if (dst_w, dst_h) != (src_w, src_h) {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)?;
            windows::core::Interface::cast(&scaler)?
        } else {
            windows::core::Interface::cast(&frame)?
        };
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let stride = dst_w
            .checked_mul(4)
            .context("decoded image stride overflow")?;
        let byte_len = usize::try_from(stride)
            .ok()
            .and_then(|s| s.checked_mul(dst_h as usize))
            .context("decoded image buffer size overflow")?;
        let mut pixels = vec![0u8; byte_len];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        Ok((dst_w, dst_h, pixels))
    }
}
fn encode_frame_to_png(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    destination: &Path,
) -> Result<(u32, u32)> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: Caller holds a live `ComGuard`, `frame` is live, and `width`/`height` are live locals.
    unsafe { frame.GetSize(&mut width, &mut height)? };
    check_dimensions(width, height)?;
    static PARTIAL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = PARTIAL_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut partial = destination.as_os_str().to_owned();
    partial.push(format!(".{}.{}.partial", std::process::id(), seq));
    let partial = std::path::PathBuf::from(partial);
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let result = (|| -> Result<(u32, u32)> {
        // SAFETY: COM is initialised by the caller's ComGuard for the whole closure, every
        // interface used is live, and the null pointers passed are the documented "no options" values.
        unsafe {
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(partial.as_os_str()), 0x4000_0000)?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut target = None;
            let mut options = None;
            encoder.CreateNewFrame(&mut target, &mut options)?;
            let target = target.context("PNG encoder frame")?;
            target.Initialize(options.as_ref())?;
            target.SetSize(width, height)?;
            let mut format = GUID_WICPixelFormat32bppBGRA;
            target.SetPixelFormat(&mut format)?;
            target.WriteSource(&converter, std::ptr::null())?;
            target.Commit()?;
            encoder.Commit()?;
            Ok((width, height))
        }
    })();
    match result {
        Ok(size) => {
            std::fs::rename(&partial, destination)?;
            Ok(size)
        }
        Err(error) => {
            let _ = std::fs::remove_file(&partial);
            Err(error)
        }
    }
}
/// Write `source` (JPEG, PNG, WebP with the Windows codec, ...) to
/// `destination` as a PNG, replacing it only once the new file is complete.
pub fn to_png(source: &Path, destination: &Path) -> Result<(u32, u32)> {
    let _com = crate::capture::ComGuard::new()?;
    let factory = factory()?;
    let frame = frame(&factory, source)?;
    encode_frame_to_png(&factory, &frame, destination)
}
/// Write in-memory encoded image `bytes` to `destination` as a PNG, enforcing the same
/// source size and decoded dimension limits as [`to_png`].
pub fn to_png_bytes(bytes: &[u8], destination: &Path) -> Result<(u32, u32)> {
    let _com = crate::capture::ComGuard::new()?;
    let factory = factory()?;
    let (_stream, frame) = frame_from_bytes(&factory, bytes)?;
    encode_frame_to_png(&factory, &frame, destination)
}

#[cfg(test)]
mod tests {
    use super::{MAX_DIMENSION, MAX_PIXELS, MAX_SOURCE_BYTES, check_dimensions, check_source_size};

    #[test]
    fn source_size_cap_enforces_16_mib_limit() {
        assert!(check_source_size(0).is_ok());
        assert!(check_source_size(1024).is_ok());
        assert!(check_source_size(MAX_SOURCE_BYTES).is_ok());
        assert!(check_source_size(MAX_SOURCE_BYTES + 1).is_err());
        assert!(check_source_size(u64::MAX).is_err());
    }

    #[test]
    fn dimension_cap_rejects_zero_oversized_edges_and_pixel_bombs() {
        assert!(check_dimensions(1, 1).is_ok());
        assert!(check_dimensions(600, 900).is_ok());
        assert!(check_dimensions(8000, 8000).is_ok());
        assert_eq!(8000u64 * 8000u64, MAX_PIXELS);
        assert!(check_dimensions(MAX_DIMENSION, 7812).is_ok());

        // Zero width or height.
        assert!(check_dimensions(0, 100).is_err());
        assert!(check_dimensions(100, 0).is_err());
        assert!(check_dimensions(0, 0).is_err());
        // Edge over 8192.
        assert!(check_dimensions(MAX_DIMENSION + 1, 1).is_err());
        assert!(check_dimensions(1, MAX_DIMENSION + 1).is_err());
        // Total pixel count over 64 MP (e.g. 8192x8192 = 67,108,864).
        assert!(check_dimensions(MAX_DIMENSION, MAX_DIMENSION).is_err());
        assert!(check_dimensions(8001, 8000).is_err());
    }
}
