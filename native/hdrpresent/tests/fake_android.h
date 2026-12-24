// A simulated Android window system on top of a real (software) Vulkan driver.
// The library runs unchanged; only the calls that touch windows, hardware buffers and sync fds
// are answered here. Behaviour follows Android 13's vulkan/libvulkan/swapchain.cpp.
#pragma once
#include "vk_api.h"
#include <vector>

struct ANativeWindow {
    // What the "device" looks like. Tests change these at will.
    uint32_t width = 0, height = 0;  // upright size, like SurfaceView reports it
    VkSurfaceTransformFlagBitsKHR transform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
    bool ten_bit = true, list_hdr10 = false, mailbox = true, metadata = true;
    int set_dataspace_error = 0;
    int acquire_timeouts = 0, acquire_out_of_date = 0, present_out_of_date = 0; // how many to return

    // Lavapipe writes 10-bit targets through 16 bits and cuts the rest off, where Vulkan asks for
    // round to nearest. So by default the shader draws into a float image and the rounding is
    // done here; set this to draw into the real 10-bit format instead (off by one at most).
    bool native_target = false;

    // What happened.
    int refs = 1, surfaces = 0, swapchains = 0, created = 0, presents = 0, metadata_calls = 0;
    int32_t dataspace = 0;
    VkSwapchainCreateInfoKHR last_create = {};
    VkHdrMetadataEXT last_metadata = {};
    uint64_t last_present_time = 0;
    uint32_t image_w = 0, image_h = 0;
    std::vector<uint32_t> pixels;    // last presented image, as stored (physical orientation)
    std::vector<float> exact;        // the same before rounding, RGBA; empty with native_target
};

// 4:2:0, 10 bits in the high end of 16, two planes: P010.
struct AHardwareBuffer {
    uint32_t width, height;
    bool external_format;            // hide the VkFormat, as Qualcomm does for compressed video
    bool cosited = false;
    int refs = 1;
    std::vector<uint16_t> y, uv;     // 10-bit codes, not shifted
    AHardwareBuffer(uint32_t w, uint32_t h, bool external = false)
        : width(w), height(h), external_format(external), y(w * h, 64), uv(w * h / 2, 512) {}
};

struct FakeDevice {
    bool display_timing = true;      // VK_GOOGLE_display_timing exists
    bool sync_fd = true;             // sync fd import and export work
    bool buffer_extension = true;    // VK_ANDROID_external_memory_android_hardware_buffer exists
    bool fail_export = false;
    int validation_errors = 0;
    int imports = 0;                 // hardware buffers imported so far
    uint32_t last_ycbcr_model = 0, last_ycbcr_range = 0;
};
extern FakeDevice g_fake;

int fake_signalled_fd();             // an fd that polls as ready, like a finished fence
