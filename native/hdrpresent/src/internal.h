#pragma once
#include "hdrpresent.h"
#include "platform.h"

// Limits. Everything is a fixed array, so drawing never allocates.
enum {
    MAX_SWAP_IMAGES = 16,
    FRAME_SLOTS = 2,       // a third would only add queueing
    MAX_IMPORTS = 24,      // decoders use up to about 20 output buffers
    MAX_CONVERSIONS = 4,
    IMPORT_MAX_AGE = 240,  // frames without use before a cached buffer is let go
};
// No wait is unbounded. A frame that would need longer than this is skipped.
static const uint64_t WAIT_NS = 100000000ull;

// Push constants. Must match shaders/common.glsl.
struct Push {
    float fc_to_logical[4];
    float logical[4];
    float uv_rect[4];
    float uv_clamp[4];
    float tone[4];
    int32_t mode[4];
};
static_assert(sizeof(Push) == 96, "push constants");

enum OutputMode { OUT_PQ_PASSTHROUGH = 0, OUT_PQ_PROCESSED = 1, OUT_SDR = 2 };

// ---- transform.cpp: plain maths ----
// Fills the rotation and logical size for a target of w x h physical pixels whose content must
// be turned by `transform`. False for mirrored transforms.
bool transform_push(VkSurfaceTransformFlagBitsKHR transform, uint32_t w, uint32_t h, Push *p);
bool transform_swaps_axes(VkSurfaceTransformFlagBitsKHR transform);
void tone_push(const hp_config *c, Push *p);

// ---- renderer state ----
struct ConversionKey {
    VkFormat format;          // VK_FORMAT_UNDEFINED: use external_format
    uint64_t external_format;
    VkSamplerYcbcrRange range;
    VkChromaLocation x_offset, y_offset;
    VkFilter filter;
};

// Everything that depends on how a buffer format is turned into RGB.
struct Conversion {
    ConversionKey key;
    VkSamplerYcbcrConversion conversion;
    VkSampler sampler;
    VkDescriptorSetLayout set_layout;
    VkPipelineLayout layout;
    VkPipeline pipeline;
    VkDescriptorPool pool;    // room for every cached buffer
};

struct Import {
    AHardwareBuffer *buffer;  // NULL: free entry. We hold a reference, so the pointer stays unique.
    uint32_t width, height;
    int full_range;
    Conversion *conv;
    VkImage image;
    VkDeviceMemory memory;
    VkImageView view;
    VkDescriptorSet set;
    bool seen;                // the GPU has used it before
    uint64_t last_used;       // submission serial
};

struct Slot {
    VkCommandBuffer cmd;
    VkFence fence;
    VkSemaphore acquired;     // swapchain image ready
    VkSemaphore buffer_ready; // decoder finished (imported sync fd)
    VkSemaphore released;     // exported to the caller as a sync fd
    uint64_t serial;          // last submission made with this slot, 0 = never
};

struct hp_renderer {
    ANativeWindow *window;
    hp_config config;
    VkApi vk;
    VkInstance instance;
    VkSurfaceKHR surface;
    VkPhysicalDevice phys;
    VkDevice device;
    uint32_t family;
    VkQueue queue;
    bool has_fence_fd, has_hdr_metadata, has_display_timing, metadata_sent;
    float timestamp_period;   // 0: no timestamps
    uint64_t timestamp_mask;
    bool device_lost;

    VkCommandPool cmd_pool;
    VkQueryPool queries;
    Slot slots[FRAME_SLOTS];
    uint32_t slot;
    uint64_t submitted, completed; // serials

    // These depend on the swapchain format only and survive a resize.
    VkRenderPass pass;
    VkFormat pass_format;
    VkShaderModule vert, video_frag, pattern_frag;
    VkPipelineLayout pattern_layout;
    VkPipeline pattern_pipeline;
    Conversion conversions[MAX_CONVERSIONS];
    uint32_t conversion_count;
    Import imports[MAX_IMPORTS];

    VkSwapchainKHR swapchain;
    VkSurfaceFormatKHR format;
    VkExtent2D extent;             // physical; panel orientation when pre-rotated
    VkSurfaceTransformFlagBitsKHR surface_transform, pre_transform;
    VkExtent2D surface_extent;     // currentExtent when the swapchain was made
    uint32_t image_count;
    VkImage images[MAX_SWAP_IMAGES];
    VkImageView views[MAX_SWAP_IMAGES];
    VkFramebuffer framebuffers[MAX_SWAP_IMAGES];
    VkSemaphore rendered[MAX_SWAP_IMAGES];
    bool hdr10_listed, dataspace_read;
    int32_t dataspace;

    uint64_t frames_presented, last_cpu_us, last_gpu_us;
};

// ---- error.cpp ----
hp_result fail(hp_result code, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
hp_result fail_vk(VkResult result, const char *what);
void clear_error();

// ---- pipeline.cpp ----
hp_result pipeline_ensure_pass(hp_renderer *r, VkFormat format);
void pipeline_destroy_pass(hp_renderer *r);
hp_result pipeline_create(hp_renderer *r, VkShaderModule frag, VkPipelineLayout layout, VkPipeline *out);

// ---- video.cpp ----
hp_result video_import(hp_renderer *r, AHardwareBuffer *buffer, int full_range, Import **out);
void video_trim(hp_renderer *r);   // lets go of buffers that have not been used for a while
void video_destroy_pipelines(hp_renderer *r);
void video_destroy(hp_renderer *r);

// ---- swapchain.cpp ----
// On HP_OK the swapchain may still be absent (r->swapchain == NULL) if the window has no area.
hp_result swapchain_create(hp_renderer *r);
void swapchain_destroy(hp_renderer *r);
// Sets *stale when size or transform changed since the swapchain was made.
hp_result swapchain_check(hp_renderer *r, bool *stale);
void swapchain_send_metadata(hp_renderer *r);
