// hdrpresent: draws decoded video or test patterns into a pre-rotated,
// 10-bit, BT.2020 PQ window surface on Android 13 (arm64).
//
// "Pre-rotated" means the swapchain is created in the panel's native orientation
// with preTransform == currentTransform, so the display hardware has no rotation
// left to do. Vulkan on Android 13 does not list HDR10_ST2084, so the window's
// buffers are tagged with ANativeWindow_setBuffersDataSpace(ADATASPACE_BT2020_PQ).
//
// All calls for one hp_renderer must come from one thread unless noted.
#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct ANativeWindow;
struct AHardwareBuffer;
typedef struct hp_renderer hp_renderer;

typedef enum {
    HP_OK = 0,
    HP_ERR_UNSUPPORTED = -1,   // device, format or transform not usable; see hp_last_error()
    HP_ERR_SURFACE_LOST = -2,  // recreate the renderer with a new window
    HP_ERR_DEVICE_LOST = -3,
    HP_ERR_INVALID = -4,
    HP_ERR_INTERNAL = -5,
} hp_result;

typedef enum {
    HP_OUTPUT_HDR10 = 0,       // 10-bit, BT.2020 PQ
    HP_OUTPUT_SDR = 1,         // 8-bit sRGB, for comparison
} hp_output;

typedef struct {
    hp_output output;
    int prerotate;             // 1: preTransform = currentTransform. 0: identity, compositor rotates
    int low_latency;           // 1: MAILBOX if offered, else FIFO. 0: FIFO
    float sdr_white_nits;      // where reference white (203 nits in the source) lands. 203 = unchanged
    float peak_nits;           // highlights roll off to this. 0 = no roll-off (PQ passes through)
    float metadata_max_nits;   // for VK_EXT_hdr_metadata when available. 0 = do not send
    float metadata_min_nits;
    float metadata_max_cll;    // brightest pixel of the content (MaxCLL). 0 = metadata_max_nits
    float metadata_max_fall;   // brightest frame average (MaxFALL). 0 = unknown
} hp_config;

typedef struct {
    uint32_t width, height;    // swapchain size in panel orientation
    uint32_t transform;        // VkSurfaceTransformFlagBitsKHR of the surface (currentTransform)
    uint32_t vk_format;        // swapchain VkFormat
    int32_t dataspace;         // read back from the window after the first present
    int ten_bit;
    int prerotated;            // what was actually done, not what was asked for
    int hdr10_listed;          // 1 if Vulkan itself listed HDR10_ST2084
    uint64_t frames_presented;
    uint64_t last_cpu_us;      // submit-to-present-call CPU time of the last frame
    uint64_t last_gpu_us;      // GPU time of the last completed frame, 0 if unavailable
    int metadata_sent;         // 1 if HDR metadata was handed to Vulkan for the current swapchain
    int display_timing;        // 1 if desired_present_ns is honoured. Known right after hp_create()
} hp_status;

// Never returns a half-working renderer: on failure *out is NULL and the reason is in hp_last_error().
hp_result hp_create(struct ANativeWindow *window, const hp_config *config, hp_renderer **out);
void hp_destroy(hp_renderer *r);
hp_result hp_set_config(hp_renderer *r, const hp_config *config);
hp_result hp_get_status(hp_renderer *r, hp_status *out);

// Draw one decoded frame (BT.2020 PQ YUV, normally P010 or a vendor equivalent).
// acquire_fence_fd: -1 or a sync fd; ownership always passes to the renderer.
// crop is in source pixels; crop_right == 0 means the full buffer.
// release_fence_fd (optional) receives a sync fd that signals when the GPU has finished
// reading the buffer, or -1. The caller owns it and must keep the buffer until then.
// full_range: 0 limited, 1 full. desired_present_ns: CLOCK_MONOTONIC,
// 0 = as soon as possible. Ignored unless hp_status.display_timing is 1. Don't mix the two on one
// window: Android's loader never clears a timestamp, so 0 after a real time keeps the old one.
hp_result hp_draw_buffer(hp_renderer *r, struct AHardwareBuffer *buffer, int acquire_fence_fd,
                         int32_t crop_left, int32_t crop_top, int32_t crop_right, int32_t crop_bottom,
                         int full_range, int64_t desired_present_ns, int *release_fence_fd);

typedef enum {
    HP_PATTERN_PATCH_VS_WHITE = 0,  // param = patch nits, shown beside 203-nit white, small window
    HP_PATTERN_LUMINANCE_STEPS = 1, // 100..10000 nits
    HP_PATTERN_BANDING_RAMP = 2,
    HP_PATTERN_PRIMARIES = 3,       // BT.709 / P3 / BT.2020 side by side
    HP_PATTERN_NEAR_BLACK = 4,
    HP_PATTERN_ORIENTATION = 5,     // corner labels: proves pre-rotation is the right way up
} hp_pattern;
hp_result hp_draw_pattern(hp_renderer *r, hp_pattern pattern, float param);

// Thread-local, never NULL.
const char *hp_last_error(void);

#ifdef __cplusplus
}
#endif
