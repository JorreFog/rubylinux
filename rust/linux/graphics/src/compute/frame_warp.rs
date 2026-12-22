//! Frame Warp's look at each capture. Upstream runs it on the capture GPU; without a pass for this
//! kind of image the stream goes on without the camera motion, as it does upstream for a capture
//! the GPU cannot read.
use crate::capture::GpuImage;
use anyhow::{Result, bail};

#[path = "../../../../windows/graphics/src/compute_frame_warp_spec.rs"]
#[allow(dead_code, reason = "the parts for the Direct3D pass")]
mod spec;
pub use spec::{
    HUD_SCORE, Hud, MAX_GRID_EDGE, MaskReadout, Pass, THUMBNAIL_EDGE, ThumbnailReadout, hud_grid,
};

pub struct FrameWarpGpu(std::convert::Infallible);
impl FrameWarpGpu {
    pub fn for_image(_image: &GpuImage) -> Result<Self> {
        bail!("Frame Warp has no motion pass on Linux yet")
    }
    pub fn accepts(&self, _image: &GpuImage) -> bool {
        match self.0 {}
    }
    pub fn can_read(&self, _image: &GpuImage) -> bool {
        match self.0 {}
    }
    pub fn submit(&mut self, _image: &GpuImage, _pass: &Pass, _at: u64) -> Result<Option<bool>> {
        match self.0 {}
    }
    pub fn poll(&mut self) -> Result<(Vec<ThumbnailReadout>, Option<MaskReadout>)> {
        match self.0 {}
    }
}
