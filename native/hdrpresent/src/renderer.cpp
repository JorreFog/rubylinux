// Public API: device setup and the per-frame path.
#include "internal.h"
#include "shaders_spv.h"

#include <math.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static uint64_t now_us() {
    timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u;
}

static bool has_extension(const VkExtensionProperties *list, uint32_t n, const char *name) {
    for (uint32_t i = 0; i < n; i++)
        if (!strcmp(list[i].extensionName, name)) return true;
    return false;
}

static hp_result check_config(const hp_config *c) {
    if (!c) return fail(HP_ERR_INVALID, "config is NULL");
    if (c->output != HP_OUTPUT_HDR10 && c->output != HP_OUTPUT_SDR) return fail(HP_ERR_INVALID, "unknown output %d", (int)c->output);
    if (!(c->sdr_white_nits > 0 && c->sdr_white_nits <= 10000)) return fail(HP_ERR_INVALID, "sdr_white_nits must be above 0, at most 10000");
    if (!(c->peak_nits >= 0 && c->peak_nits <= 10000)) return fail(HP_ERR_INVALID, "peak_nits must be 0 to 10000");
    if (!(c->metadata_max_nits >= 0 && c->metadata_max_nits <= 10000) || !(c->metadata_min_nits >= 0 && c->metadata_min_nits <= 10000))
        return fail(HP_ERR_INVALID, "metadata nits must be 0 to 10000");
    if (!(c->metadata_max_cll >= 0 && c->metadata_max_cll <= 10000) || !(c->metadata_max_fall >= 0 && c->metadata_max_fall <= 10000))
        return fail(HP_ERR_INVALID, "metadata light levels must be 0 to 10000");
    return HP_OK;
}

// ---- setup ----

static hp_result create_instance(hp_renderer *r) {
    VkApi &vk = r->vk;
    const char *missing = vk_load_global(&vk, platform_vulkan());
    if (missing) return fail(HP_ERR_UNSUPPORTED, "Vulkan is not available (%s)", missing);
    platform_vulkan_loaded(&vk);

    static const uint32_t MAX = 64;
    VkExtensionProperties have[MAX];
    uint32_t n = MAX;
    VkResult res = vk.vkEnumerateInstanceExtensionProperties(nullptr, &n, have);
    if (res && res != VK_INCOMPLETE) return fail_vk(res, "vkEnumerateInstanceExtensionProperties");
    const char *want[3] = {VK_KHR_SURFACE_EXTENSION_NAME, VK_KHR_ANDROID_SURFACE_EXTENSION_NAME};
    uint32_t count = 2;
    for (uint32_t i = 0; i < 2; i++)
        if (!has_extension(have, n, want[i])) return fail(HP_ERR_UNSUPPORTED, "%s is missing", want[i]);
    // Without this the loader hides wide-gamut and HDR colour spaces from the format list.
    if (has_extension(have, n, VK_EXT_SWAPCHAIN_COLOR_SPACE_EXTENSION_NAME)) want[count++] = VK_EXT_SWAPCHAIN_COLOR_SPACE_EXTENSION_NAME;

    VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.pApplicationName = "hdrpresent";
    app.apiVersion = VK_API_VERSION_1_1;
    VkInstanceCreateInfo ci = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    ci.pApplicationInfo = &app;
    ci.enabledExtensionCount = count;
    ci.ppEnabledExtensionNames = want;
    res = vk.vkCreateInstance(&ci, nullptr, &r->instance);
    if (res) return fail_vk(res, "vkCreateInstance");
    missing = vk_load_instance(&vk, r->instance);
    if (missing) return fail(HP_ERR_UNSUPPORTED, "Vulkan 1.1 is required (%s)", missing);
    platform_vulkan_loaded(&vk);

    VkAndroidSurfaceCreateInfoKHR si = {VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR};
    si.window = r->window;
    res = vk.vkCreateAndroidSurfaceKHR(r->instance, &si, nullptr, &r->surface);
    return res ? fail_vk(res, "vkCreateAndroidSurface") : HP_OK;
}

static hp_result create_device(hp_renderer *r) {
    VkApi &vk = r->vk;
    uint32_t n = 1;
    VkResult res = vk.vkEnumeratePhysicalDevices(r->instance, &n, &r->phys);
    if ((res && res != VK_INCOMPLETE) || !n) return fail(HP_ERR_UNSUPPORTED, "no Vulkan device");

    VkPhysicalDeviceProperties props;
    vk.vkGetPhysicalDeviceProperties(r->phys, &props);
    if (props.apiVersion < VK_API_VERSION_1_1) return fail(HP_ERR_UNSUPPORTED, "the GPU driver is older than Vulkan 1.1");
    VkPhysicalDeviceSamplerYcbcrConversionFeatures ycbcr = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES};
    VkPhysicalDeviceFeatures2 features = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, &ycbcr};
    vk.vkGetPhysicalDeviceFeatures2(r->phys, &features);
    if (!ycbcr.samplerYcbcrConversion) return fail(HP_ERR_UNSUPPORTED, "the GPU driver cannot sample YCbCr");

    VkQueueFamilyProperties families[16];
    n = 16;
    vk.vkGetPhysicalDeviceQueueFamilyProperties(r->phys, &n, families);
    r->family = UINT32_MAX;
    for (uint32_t i = 0; i < n && r->family == UINT32_MAX; i++) {
        VkBool32 present = VK_FALSE;
        vk.vkGetPhysicalDeviceSurfaceSupportKHR(r->phys, i, r->surface, &present);
        if (present && (families[i].queueFlags & VK_QUEUE_GRAPHICS_BIT)) r->family = i;
    }
    if (r->family == UINT32_MAX) return fail(HP_ERR_UNSUPPORTED, "no queue can draw to this window");
    const uint32_t bits = families[r->family].timestampValidBits;
    r->timestamp_period = bits ? props.limits.timestampPeriod : 0;
    r->timestamp_mask = bits >= 64 ? ~0ull : (1ull << bits) - 1;

    // Drivers list a few hundred extensions; this is setup, so the heap is fine.
    n = 0;
    vk.vkEnumerateDeviceExtensionProperties(r->phys, nullptr, &n, nullptr);
    VkExtensionProperties *have = (VkExtensionProperties *)calloc(n ? n : 1, sizeof *have);
    if (!have) return fail(HP_ERR_INTERNAL, "out of memory");
    vk.vkEnumerateDeviceExtensionProperties(r->phys, nullptr, &n, have);
    const char *want[8] = {VK_KHR_SWAPCHAIN_EXTENSION_NAME, VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME,
                           VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME};
    uint32_t count = 3;
    const char *missing = nullptr;
    for (uint32_t i = 0; i < 3 && !missing; i++)
        if (!has_extension(have, n, want[i])) missing = want[i];
    r->has_fence_fd = has_extension(have, n, VK_KHR_EXTERNAL_SEMAPHORE_FD_EXTENSION_NAME);
    r->has_hdr_metadata = has_extension(have, n, VK_EXT_HDR_METADATA_EXTENSION_NAME);
    r->has_display_timing = has_extension(have, n, VK_GOOGLE_DISPLAY_TIMING_EXTENSION_NAME);
    free(have);
    if (missing) return fail(HP_ERR_UNSUPPORTED, "%s is missing", missing);

    if (r->has_fence_fd) {
        VkPhysicalDeviceExternalSemaphoreInfo info = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_INFO};
        info.handleType = VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT;
        VkExternalSemaphoreProperties sp = {VK_STRUCTURE_TYPE_EXTERNAL_SEMAPHORE_PROPERTIES};
        vk.vkGetPhysicalDeviceExternalSemaphoreProperties(r->phys, &info, &sp);
        const VkExternalSemaphoreFeatureFlags both =
            VK_EXTERNAL_SEMAPHORE_FEATURE_EXPORTABLE_BIT | VK_EXTERNAL_SEMAPHORE_FEATURE_IMPORTABLE_BIT;
        r->has_fence_fd = (sp.externalSemaphoreFeatures & both) == both;
    }
    if (r->has_fence_fd) want[count++] = VK_KHR_EXTERNAL_SEMAPHORE_FD_EXTENSION_NAME;
    if (r->has_hdr_metadata) want[count++] = VK_EXT_HDR_METADATA_EXTENSION_NAME;
    if (r->has_display_timing) want[count++] = VK_GOOGLE_DISPLAY_TIMING_EXTENSION_NAME;

    const float priority = 1.0f;
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
    qi.queueFamilyIndex = r->family;
    qi.queueCount = 1;
    qi.pQueuePriorities = &priority;
    ycbcr.pNext = nullptr;
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, &ycbcr};
    di.queueCreateInfoCount = 1;
    di.pQueueCreateInfos = &qi;
    di.enabledExtensionCount = count;
    di.ppEnabledExtensionNames = want;
    res = vk.vkCreateDevice(r->phys, &di, nullptr, &r->device);
    if (res) return fail_vk(res, "vkCreateDevice");
    missing = vk_load_device(&vk, r->device);
    if (missing) {
        // Without the full table the device can't be used, only destroyed.
        if (vk.vkDestroyDevice) vk.vkDestroyDevice(r->device, nullptr);
        r->device = VK_NULL_HANDLE;
        return fail(HP_ERR_UNSUPPORTED, "the GPU driver lacks %s", missing);
    }
    platform_vulkan_loaded(&vk);
    r->has_fence_fd = r->has_fence_fd && vk.vkImportSemaphoreFdKHR && vk.vkGetSemaphoreFdKHR;
    r->has_hdr_metadata = r->has_hdr_metadata && vk.vkSetHdrMetadataEXT;
    vk.vkGetDeviceQueue(r->device, r->family, 0, &r->queue);
    return HP_OK;
}

static hp_result create_shader(hp_renderer *r, const uint32_t *code, size_t size, VkShaderModule *out) {
    VkShaderModuleCreateInfo ci = {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
    ci.codeSize = size;
    ci.pCode = code;
    VkResult res = r->vk.vkCreateShaderModule(r->device, &ci, nullptr, out);
    return res ? fail_vk(res, "vkCreateShaderModule") : HP_OK;
}

static hp_result create_objects(hp_renderer *r) {
    const VkApi &vk = r->vk;
    hp_result hr;
    if ((hr = create_shader(r, spv_fullscreen_vert, sizeof spv_fullscreen_vert, &r->vert))) return hr;
    if ((hr = create_shader(r, spv_video_frag, sizeof spv_video_frag, &r->video_frag))) return hr;
    if ((hr = create_shader(r, spv_pattern_frag, sizeof spv_pattern_frag, &r->pattern_frag))) return hr;

    VkPushConstantRange range = {VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(Push)};
    VkPipelineLayoutCreateInfo li = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    li.pushConstantRangeCount = 1;
    li.pPushConstantRanges = &range;
    VkResult res = vk.vkCreatePipelineLayout(r->device, &li, nullptr, &r->pattern_layout);
    if (res) return fail_vk(res, "vkCreatePipelineLayout");

    VkCommandPoolCreateInfo pi = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    pi.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT | VK_COMMAND_POOL_CREATE_TRANSIENT_BIT;
    pi.queueFamilyIndex = r->family;
    res = vk.vkCreateCommandPool(r->device, &pi, nullptr, &r->cmd_pool);
    if (res) return fail_vk(res, "vkCreateCommandPool");
    if (r->timestamp_period > 0) {
        VkQueryPoolCreateInfo qi = {VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO};
        qi.queryType = VK_QUERY_TYPE_TIMESTAMP;
        qi.queryCount = FRAME_SLOTS * 2;
        if (vk.vkCreateQueryPool(r->device, &qi, nullptr, &r->queries)) r->timestamp_period = 0; // only a statistic
    }
    for (Slot &s : r->slots) {
        VkCommandBufferAllocateInfo ai = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
        ai.commandPool = r->cmd_pool;
        ai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        ai.commandBufferCount = 1;
        VkFenceCreateInfo fi = {VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
        VkSemaphoreCreateInfo si = {VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
        VkExportSemaphoreCreateInfo ei = {VK_STRUCTURE_TYPE_EXPORT_SEMAPHORE_CREATE_INFO};
        ei.handleTypes = VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT;
        VkSemaphoreCreateInfo xi = si;
        if (r->has_fence_fd) xi.pNext = &ei;
        if ((res = vk.vkAllocateCommandBuffers(r->device, &ai, &s.cmd)) || (res = vk.vkCreateFence(r->device, &fi, nullptr, &s.fence)) ||
            (res = vk.vkCreateSemaphore(r->device, &si, nullptr, &s.acquired)) ||
            (res = vk.vkCreateSemaphore(r->device, &si, nullptr, &s.buffer_ready)) ||
            (res = vk.vkCreateSemaphore(r->device, &xi, nullptr, &s.released)))
            return fail_vk(res, "creating frame resources");
    }
    return HP_OK;
}

hp_result hp_create(ANativeWindow *window, const hp_config *config, hp_renderer **out) {
    clear_error();
    if (!out) return fail(HP_ERR_INVALID, "out is NULL");
    *out = nullptr;
    if (!window) return fail(HP_ERR_INVALID, "window is NULL");
    hp_result res = check_config(config);
    if (res) return res;
    hp_renderer *r = (hp_renderer *)calloc(1, sizeof *r); // all handles start as NULL
    if (!r) return fail(HP_ERR_INTERNAL, "out of memory");
    platform_window_acquire(window);
    r->window = window;
    r->config = *config;
    res = create_instance(r);
    if (!res) res = create_device(r);
    if (!res) res = create_objects(r);
    if (!res) res = swapchain_create(r);
    if (!res && !r->swapchain) res = fail(HP_ERR_INVALID, "the window has no area yet");
    if (res) {
        hp_destroy(r); // leaves hp_last_error() alone
        return res;
    }
    *out = r;
    return HP_OK;
}

void hp_destroy(hp_renderer *r) {
    if (!r) return;
    const VkApi &vk = r->vk;
    if (r->device) {
        vk.vkDeviceWaitIdle(r->device);
        swapchain_destroy(r);
        video_destroy(r);
        pipeline_destroy_pass(r);
        for (Slot &s : r->slots) {
            vk.vkDestroyFence(r->device, s.fence, nullptr);
            vk.vkDestroySemaphore(r->device, s.acquired, nullptr);
            vk.vkDestroySemaphore(r->device, s.buffer_ready, nullptr);
            vk.vkDestroySemaphore(r->device, s.released, nullptr);
        }
        vk.vkDestroyQueryPool(r->device, r->queries, nullptr);
        vk.vkDestroyCommandPool(r->device, r->cmd_pool, nullptr);
        vk.vkDestroyPipelineLayout(r->device, r->pattern_layout, nullptr);
        vk.vkDestroyShaderModule(r->device, r->vert, nullptr);
        vk.vkDestroyShaderModule(r->device, r->video_frag, nullptr);
        vk.vkDestroyShaderModule(r->device, r->pattern_frag, nullptr);
        vk.vkDestroyDevice(r->device, nullptr);
    }
    if (r->surface) vk.vkDestroySurfaceKHR(r->instance, r->surface, nullptr);
    if (r->instance && vk.vkDestroyInstance) vk.vkDestroyInstance(r->instance, nullptr);
    platform_window_release(r->window);
    free(r);
}

hp_result hp_set_config(hp_renderer *r, const hp_config *config) {
    clear_error();
    if (!r) return fail(HP_ERR_INVALID, "renderer is NULL");
    hp_result res = check_config(config);
    if (res) return res;
    const hp_config old = r->config;
    r->config = *config;
    if (old.output != config->output || !old.prerotate != !config->prerotate || !old.low_latency != !config->low_latency)
        return swapchain_create(r);
    if (old.metadata_max_nits != config->metadata_max_nits || old.metadata_min_nits != config->metadata_min_nits ||
        old.metadata_max_cll != config->metadata_max_cll || old.metadata_max_fall != config->metadata_max_fall)
        swapchain_send_metadata(r);
    return HP_OK;
}

// Leaves hp_last_error() alone, so the reason for a skipped frame can still be read after it.
hp_result hp_get_status(hp_renderer *r, hp_status *out) {
    if (!r || !out) return fail(HP_ERR_INVALID, "NULL argument");
    memset(out, 0, sizeof *out);
    out->transform = r->surface_transform;
    out->hdr10_listed = r->hdr10_listed;
    if (r->swapchain) {
        out->width = r->extent.width;
        out->height = r->extent.height;
        out->vk_format = r->format.format;
        out->dataspace = r->dataspace;
        out->ten_bit = r->format.format == VK_FORMAT_A2B10G10R10_UNORM_PACK32 || r->format.format == VK_FORMAT_A2R10G10B10_UNORM_PACK32;
        out->prerotated = r->pre_transform == r->surface_transform;
    }
    out->frames_presented = r->frames_presented;
    out->last_cpu_us = r->last_cpu_us;
    out->last_gpu_us = r->last_gpu_us;
    out->metadata_sent = r->swapchain && r->metadata_sent;
    out->display_timing = r->has_display_timing;
    return HP_OK;
}

// ---- one frame ----

struct Frame {
    AHardwareBuffer *buffer; // NULL: draw a pattern
    int acquire_fd;          // owned; -1 once handed over
    int full_range;
    int32_t left, top, right, bottom;
    int64_t present_ns;
    int *release_fd;
    hp_pattern pattern;
    float param;
};

static hp_result skipped(const char *why) { return fail(HP_OK, "frame skipped: %s", why); }

static hp_result fatal(hp_renderer *r, VkResult res, const char *what) {
    if (res == VK_ERROR_DEVICE_LOST) r->device_lost = true;
    return fail_vk(res, what);
}

static void read_timestamps(hp_renderer *r, uint32_t slot) {
    if (r->timestamp_period <= 0) return;
    uint64_t t[2];
    if (r->vk.vkGetQueryPoolResults(r->device, r->queries, slot * 2, 2, sizeof t, t, sizeof t[0], VK_QUERY_RESULT_64_BIT)) return;
    const uint64_t ticks = (t[1] - t[0]) & r->timestamp_mask;
    r->last_gpu_us = (uint64_t)((double)ticks * r->timestamp_period / 1000.0);
}

// *busy is set if the GPU has not finished with the slot in time.
static hp_result wait_slot(hp_renderer *r, uint32_t index, uint64_t timeout, bool *busy) {
    Slot &s = r->slots[index];
    *busy = false;
    if (s.serial <= r->completed) return HP_OK;
    VkResult res = r->vk.vkWaitForFences(r->device, 1, &s.fence, VK_TRUE, timeout);
    if (res == VK_TIMEOUT) return *busy = true, HP_OK;
    if (res) return fatal(r, res, "vkWaitForFences");
    r->completed = s.serial;
    read_timestamps(r, index);
    return HP_OK;
}

// Hands the decoder's fence to the GPU, or waits here if that is not possible.
static bool take_acquire_fence(hp_renderer *r, Slot &s, Frame *f) {
    if (f->acquire_fd < 0) return false;
    if (r->has_fence_fd) {
        VkImportSemaphoreFdInfoKHR info = {VK_STRUCTURE_TYPE_IMPORT_SEMAPHORE_FD_INFO_KHR};
        info.semaphore = s.buffer_ready;
        info.flags = VK_SEMAPHORE_IMPORT_TEMPORARY_BIT;
        info.handleType = VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT;
        info.fd = f->acquire_fd;
        if (!r->vk.vkImportSemaphoreFdKHR(r->device, &info)) {
            f->acquire_fd = -1; // the driver owns it now
            return true;
        }
    }
    pollfd p = {f->acquire_fd, POLLIN, 0};
    poll(&p, 1, (int)(WAIT_NS / 1000000));
    return false;
}

static void fill_push(hp_renderer *r, const Frame &f, const Import *import, Push *p) {
    *p = {};
    transform_push(r->pre_transform, r->extent.width, r->extent.height, p);
    tone_push(&r->config, p);
    if (!import) {
        p->mode[1] = f.pattern;
        p->tone[3] = f.param;
        return;
    }
    const float bw = (float)import->width, bh = (float)import->height;
    const float l = (float)f.left, t = (float)f.top, rt = (float)f.right, b = (float)f.bottom;
    p->uv_rect[0] = l / bw;
    p->uv_rect[1] = t / bh;
    p->uv_rect[2] = (rt - l) / bw / p->logical[2];
    p->uv_rect[3] = (b - t) / bh / p->logical[3];
    // Where the crop stops short of the buffer, keep the filter off the padding. The limit is
    // the centre of the last chroma sample inside: 1 pixel from the edge if chroma sits
    // between luma samples, 1.5 on the far side (0.5 on the near side) if it sits on them.
    const ConversionKey &k = import->conv->key;
    const bool linear = k.filter == VK_FILTER_LINEAR;
    const bool mid_x = k.x_offset == VK_CHROMA_LOCATION_MIDPOINT, mid_y = k.y_offset == VK_CHROMA_LOCATION_MIDPOINT;
    const float near_x = linear && mid_x ? 1.0f : 0.5f, far_x = !linear ? 0.5f : mid_x ? 1.0f : 1.5f;
    const float near_y = linear && mid_y ? 1.0f : 0.5f, far_y = !linear ? 0.5f : mid_y ? 1.0f : 1.5f;
    p->uv_clamp[0] = (l > 0 ? l + near_x : 0.0f) / bw;
    p->uv_clamp[1] = (t > 0 ? t + near_y : 0.0f) / bh;
    p->uv_clamp[2] = (rt < bw ? rt - far_x : bw) / bw;
    p->uv_clamp[3] = (b < bh ? b - far_y : bh) / bh;
}

static void buffer_barrier(hp_renderer *r, VkCommandBuffer cmd, const Import &i, bool acquire) {
    VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER};
    b.image = i.image;
    b.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    VkPipelineStageFlags from, to;
    if (acquire) {
        b.oldLayout = i.seen ? VK_IMAGE_LAYOUT_GENERAL : VK_IMAGE_LAYOUT_UNDEFINED;
        b.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        b.srcQueueFamilyIndex = VK_QUEUE_FAMILY_FOREIGN_EXT;
        b.dstQueueFamilyIndex = r->family;
        b.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        from = to = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT; // where buffer_ready is waited for
    } else {
        b.oldLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        b.newLayout = VK_IMAGE_LAYOUT_GENERAL;
        b.srcQueueFamilyIndex = r->family;
        b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_FOREIGN_EXT;
        from = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
        to = VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT;
    }
    r->vk.vkCmdPipelineBarrier(cmd, from, to, 0, 0, nullptr, 0, nullptr, 1, &b);
}

static VkResult record(hp_renderer *r, const Frame &f, Import *import, uint32_t image) {
    const VkApi &vk = r->vk;
    const uint32_t query = r->slot * 2;
    VkCommandBuffer cmd = r->slots[r->slot].cmd;
    VkCommandBufferBeginInfo bi = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    VkResult res = vk.vkBeginCommandBuffer(cmd, &bi);
    if (res) return res;
    if (r->timestamp_period > 0) {
        vk.vkCmdResetQueryPool(cmd, r->queries, query, 2);
        vk.vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, r->queries, query);
    }
    if (import) buffer_barrier(r, cmd, *import, true);

    VkRenderPassBeginInfo ri = {VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO};
    ri.renderPass = r->pass;
    ri.framebuffer = r->framebuffers[image];
    ri.renderArea.extent = r->extent;
    vk.vkCmdBeginRenderPass(cmd, &ri, VK_SUBPASS_CONTENTS_INLINE);
    const VkViewport viewport = {0, 0, (float)r->extent.width, (float)r->extent.height, 0, 1};
    const VkRect2D scissor = {{0, 0}, r->extent};
    vk.vkCmdSetViewport(cmd, 0, 1, &viewport);
    vk.vkCmdSetScissor(cmd, 0, 1, &scissor);
    VkPipelineLayout layout = import ? import->conv->layout : r->pattern_layout;
    vk.vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, import ? import->conv->pipeline : r->pattern_pipeline);
    if (import) vk.vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout, 0, 1, &import->set, 0, nullptr);
    Push push;
    fill_push(r, f, import, &push);
    vk.vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof push, &push);
    vk.vkCmdDraw(cmd, 3, 1, 0, 0);
    vk.vkCmdEndRenderPass(cmd);

    if (import) buffer_barrier(r, cmd, *import, false);
    if (r->timestamp_period > 0) vk.vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, r->queries, query + 1);
    return vk.vkEndCommandBuffer(cmd);
}

static hp_result draw(hp_renderer *r, Frame *f) {
    const VkApi &vk = r->vk;
    if (r->device_lost) return fail(HP_ERR_DEVICE_LOST, "the GPU device was lost earlier");

    // Rotation and resize do not reliably show up as errors, so ask every time. The query
    // stays inside this process and takes microseconds.
    bool stale;
    hp_result hr = swapchain_check(r, &stale);
    if (hr) return hr;
    if (stale && (hr = swapchain_create(r))) return hr;
    if (!r->swapchain) return skipped("the window has no area");

    Import *import = nullptr;
    if (f->buffer && (hr = video_import(r, f->buffer, f->full_range, &import))) return hr;
    if (import) {
        if (f->right == 0) f->left = f->top = 0, f->right = (int32_t)import->width, f->bottom = (int32_t)import->height;
        if (f->left < 0 || f->top < 0 || f->right <= f->left || f->bottom <= f->top || f->right > (int32_t)import->width ||
            f->bottom > (int32_t)import->height)
            return fail(HP_ERR_INVALID, "crop %d,%d-%d,%d does not fit a %ux%u buffer", f->left, f->top, f->right, f->bottom,
                        import->width, import->height);
    }

    bool busy;
    if ((hr = wait_slot(r, r->slot, WAIT_NS, &busy))) return hr;
    if (busy) return skipped("the GPU is still busy with an earlier frame");
    Slot &s = r->slots[r->slot];

    uint32_t image = 0;
    VkResult res = vk.vkAcquireNextImageKHR(r->device, r->swapchain, WAIT_NS, s.acquired, VK_NULL_HANDLE, &image);
    if (res == VK_ERROR_OUT_OF_DATE_KHR) {
        if ((hr = swapchain_create(r))) return hr;
        if (!r->swapchain) return skipped("the window has no area");
        if (import && !import->conv->pipeline && (hr = video_import(r, f->buffer, f->full_range, &import))) return hr;
        res = vk.vkAcquireNextImageKHR(r->device, r->swapchain, WAIT_NS, s.acquired, VK_NULL_HANDLE, &image);
        if (res == VK_ERROR_OUT_OF_DATE_KHR) return skipped("the window is changing");
    }
    if (res == VK_TIMEOUT || res == VK_NOT_READY) return skipped("no free window buffer");
    if (res && res != VK_SUBOPTIMAL_KHR) return fatal(r, res, "vkAcquireNextImage");

    res = record(r, *f, import, image);
    if (res) return fatal(r, res, "recording commands");

    VkSemaphore waits[2] = {s.acquired}, signals[2] = {r->rendered[image]};
    const VkPipelineStageFlags stages[2] = {VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT};
    VkSubmitInfo si = {VK_STRUCTURE_TYPE_SUBMIT_INFO};
    si.waitSemaphoreCount = si.signalSemaphoreCount = si.commandBufferCount = 1;
    if (take_acquire_fence(r, s, f)) waits[si.waitSemaphoreCount++] = s.buffer_ready;
    const bool export_release = import && f->release_fd && r->has_fence_fd;
    if (export_release) signals[si.signalSemaphoreCount++] = s.released;
    si.pWaitSemaphores = waits;
    si.pWaitDstStageMask = stages;
    si.pCommandBuffers = &s.cmd;
    si.pSignalSemaphores = signals;
    const uint64_t start = now_us();
    vk.vkResetFences(r->device, 1, &s.fence);
    res = vk.vkQueueSubmit(r->queue, 1, &si, s.fence);
    if (res) return r->device_lost = true, fatal(r, res, "vkQueueSubmit");
    s.serial = ++r->submitted;
    if (import) import->last_used = s.serial, import->seen = true;

    bool must_wait = import && !export_release;
    if (export_release) {
        VkSemaphoreGetFdInfoKHR gi = {VK_STRUCTURE_TYPE_SEMAPHORE_GET_FD_INFO_KHR};
        gi.semaphore = s.released;
        gi.handleType = VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT;
        int fd = -1; // the driver may also return -1, meaning "already finished"
        if (vk.vkGetSemaphoreFdKHR(r->device, &gi, &fd)) {
            // The semaphore stays signalled, so it can't be used again. Wait from now on.
            r->has_fence_fd = false;
            must_wait = true;
        } else {
            *f->release_fd = fd;
        }
    }

    VkPresentTimeGOOGLE time = {(uint32_t)s.serial, (uint64_t)f->present_ns};
    VkPresentTimesInfoGOOGLE times = {VK_STRUCTURE_TYPE_PRESENT_TIMES_INFO_GOOGLE, nullptr, 1, &time};
    VkPresentInfoKHR pi = {VK_STRUCTURE_TYPE_PRESENT_INFO_KHR};
    if (r->has_display_timing && f->present_ns > 0) pi.pNext = &times;
    pi.waitSemaphoreCount = 1;
    pi.pWaitSemaphores = &r->rendered[image];
    pi.swapchainCount = 1;
    pi.pSwapchains = &r->swapchain;
    pi.pImageIndices = &image;
    res = vk.vkQueuePresentKHR(r->queue, &pi);
    r->last_cpu_us = now_us() - start;
    const uint32_t used = r->slot;
    r->slot = (r->slot + 1) % FRAME_SLOTS;

    if (must_wait) {
        hr = wait_slot(r, used, 10 * WAIT_NS, &busy);
        if (hr) return hr;
        if (busy) return r->device_lost = true, fail(HP_ERR_DEVICE_LOST, "the GPU did not finish within a second");
    }
    video_trim(r);

    // SUBOPTIMAL comes back on every frame when the compositor does the rotation; that is
    // expected with prerotate = 0. Real changes are caught by swapchain_check() next time.
    if (res == VK_ERROR_OUT_OF_DATE_KHR) {
        hr = swapchain_create(r);
        return hr ? hr : skipped("the window changed while presenting");
    }
    if (res && res != VK_SUBOPTIMAL_KHR) return fatal(r, res, "vkQueuePresent");
    r->frames_presented++;
    if (!r->dataspace_read) {
        r->dataspace = platform_window_get_dataspace(r->window);
        r->dataspace_read = true;
        if (r->config.output == HP_OUTPUT_HDR10 && r->dataspace != HP_DATASPACE_BT2020_PQ)
            fail(HP_OK, "the window reports data space %d, not BT.2020 PQ", (int)r->dataspace);
    }
    return HP_OK;
}

hp_result hp_draw_buffer(hp_renderer *r, AHardwareBuffer *buffer, int acquire_fence_fd, int32_t crop_left, int32_t crop_top,
                         int32_t crop_right, int32_t crop_bottom, int full_range, int64_t desired_present_ns, int *release_fence_fd) {
    clear_error();
    if (release_fence_fd) *release_fence_fd = -1;
    Frame f = {};
    f.buffer = buffer;
    f.acquire_fd = acquire_fence_fd;
    f.full_range = full_range;
    f.left = crop_left, f.top = crop_top, f.right = crop_right, f.bottom = crop_bottom;
    f.present_ns = desired_present_ns;
    f.release_fd = release_fence_fd;
    hp_result res = r && buffer ? draw(r, &f) : fail(HP_ERR_INVALID, "NULL argument");
    if (f.acquire_fd >= 0) close(f.acquire_fd);
    return res;
}

hp_result hp_draw_pattern(hp_renderer *r, hp_pattern pattern, float param) {
    clear_error();
    if (!r) return fail(HP_ERR_INVALID, "renderer is NULL");
    if (pattern < HP_PATTERN_PATCH_VS_WHITE || pattern > HP_PATTERN_ORIENTATION) return fail(HP_ERR_INVALID, "unknown pattern %d", (int)pattern);
    if (!(param >= 0 && param <= 10000)) return fail(HP_ERR_INVALID, "pattern parameter must be 0 to 10000");
    Frame f = {};
    f.acquire_fd = -1;
    f.pattern = pattern;
    f.param = param;
    return draw(r, &f);
}
