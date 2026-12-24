#include "internal.h"

static bool is_10bit(VkFormat f) {
    return f == VK_FORMAT_A2B10G10R10_UNORM_PACK32 || f == VK_FORMAT_A2R10G10B10_UNORM_PACK32;
}

// HDR10 wants a 10-bit format; which colour space it is listed with matters less, because the
// window is tagged afterwards. SDR wants 8-bit sRGB.
static hp_result choose_format(hp_renderer *r) {
    VkSurfaceFormatKHR list[64];
    uint32_t n = 64;
    VkResult res = r->vk.vkGetPhysicalDeviceSurfaceFormatsKHR(r->phys, r->surface, &n, list);
    if (res && res != VK_INCOMPLETE) return fail_vk(res, "vkGetPhysicalDeviceSurfaceFormats");
    const bool hdr = r->config.output == HP_OUTPUT_HDR10;
    int best = 0;
    r->hdr10_listed = false;
    for (uint32_t i = 0; i < n; i++) {
        const VkSurfaceFormatKHR &f = list[i];
        const bool pq = f.colorSpace == VK_COLOR_SPACE_HDR10_ST2084_EXT;
        const bool srgb = f.colorSpace == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR;
        if (pq) r->hdr10_listed = true;
        int score = 0;
        if (hdr && is_10bit(f.format)) score = pq ? 3 : srgb ? 2 : 1;
        if (!hdr && srgb && (f.format == VK_FORMAT_R8G8B8A8_UNORM || f.format == VK_FORMAT_B8G8R8A8_UNORM)) score = 3;
        if (score > best) best = score, r->format = f;
    }
    if (best) return HP_OK;
    return fail(HP_ERR_UNSUPPORTED, hdr ? "the window offers no 10-bit format" : "the window offers no 8-bit sRGB format");
}

static VkPresentModeKHR choose_present_mode(hp_renderer *r) {
    if (!r->config.low_latency) return VK_PRESENT_MODE_FIFO_KHR;
    VkPresentModeKHR list[16];
    uint32_t n = 16;
    VkResult res = r->vk.vkGetPhysicalDeviceSurfacePresentModesKHR(r->phys, r->surface, &n, list);
    if (res == VK_SUCCESS || res == VK_INCOMPLETE)
        for (uint32_t i = 0; i < n; i++)
            if (list[i] == VK_PRESENT_MODE_MAILBOX_KHR) return list[i];
    return VK_PRESENT_MODE_FIFO_KHR;
}

static void destroy_views(hp_renderer *r) {
    for (uint32_t i = 0; i < r->image_count; i++) {
        r->vk.vkDestroyFramebuffer(r->device, r->framebuffers[i], nullptr);
        r->vk.vkDestroyImageView(r->device, r->views[i], nullptr);
        r->vk.vkDestroySemaphore(r->device, r->rendered[i], nullptr);
        r->framebuffers[i] = VK_NULL_HANDLE;
        r->views[i] = VK_NULL_HANDLE;
        r->rendered[i] = VK_NULL_HANDLE;
    }
    r->image_count = 0;
}

void swapchain_destroy(hp_renderer *r) {
    if (!r->swapchain) return;
    r->vk.vkDeviceWaitIdle(r->device);
    destroy_views(r);
    r->vk.vkDestroySwapchainKHR(r->device, r->swapchain, nullptr);
    r->swapchain = VK_NULL_HANDLE;
}

// Android's loader tags the window itself, from the colour space, while it creates the
// swapchain. Since it does not list HDR10 on Android 13 we ask for sRGB and replace the tag.
static hp_result tag_window(hp_renderer *r) {
    if (r->config.output != HP_OUTPUT_HDR10) return HP_OK;
    const int err = platform_window_set_dataspace(r->window, HP_DATASPACE_BT2020_PQ);
    if (!err) return HP_OK;
    // The loader already did it if it accepted the real HDR10 colour space.
    if (r->format.colorSpace == VK_COLOR_SPACE_HDR10_ST2084_EXT) return HP_OK;
    return fail(HP_ERR_UNSUPPORTED, "could not mark the window as BT.2020 PQ (error %d)", err);
}

static hp_result create(hp_renderer *r) {
    const VkApi &vk = r->vk;
    VkSurfaceCapabilitiesKHR caps;
    VkResult res = vk.vkGetPhysicalDeviceSurfaceCapabilitiesKHR(r->phys, r->surface, &caps);
    if (res) return fail_vk(res, "vkGetPhysicalDeviceSurfaceCapabilities");
    r->surface_extent = caps.currentExtent;
    r->surface_transform = caps.currentTransform;
    if (!caps.currentExtent.width || !caps.currentExtent.height || caps.currentExtent.width == UINT32_MAX) {
        swapchain_destroy(r);
        return HP_OK;
    }
    hp_result hr = choose_format(r);
    if (hr) return hr;

    // Mirrored transforms are left to the compositor, and hp_status says so.
    Push unused;
    VkSurfaceTransformFlagBitsKHR pre = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
    if (r->config.prerotate && (caps.supportedTransforms & caps.currentTransform) &&
        transform_push(caps.currentTransform, 1, 1, &unused))
        pre = caps.currentTransform;
    if (!(caps.supportedTransforms & pre)) return fail(HP_ERR_UNSUPPORTED, "surface transform 0x%x not supported", (unsigned)pre);

    // currentExtent is the upright window size; images are in panel orientation.
    VkExtent2D extent = caps.currentExtent;
    if (transform_swaps_axes(pre)) extent = {caps.currentExtent.height, caps.currentExtent.width};

    VkCompositeAlphaFlagBitsKHR alpha = VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR; // all Android offers
    if (caps.supportedCompositeAlpha & VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR) alpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;

    const VkPresentModeKHR mode = choose_present_mode(r);
    uint32_t count = caps.minImageCount;
    if (mode == VK_PRESENT_MODE_MAILBOX_KHR && count < 3) count = 3;
    if (caps.maxImageCount && count > caps.maxImageCount) count = caps.maxImageCount;

    VkSwapchainKHR old = r->swapchain;
    VkSwapchainCreateInfoKHR ci = {VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR};
    ci.surface = r->surface;
    ci.minImageCount = count;
    ci.imageFormat = r->format.format;
    ci.imageColorSpace = r->format.colorSpace;
    ci.imageExtent = extent;
    ci.imageArrayLayers = 1;
    ci.imageUsage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
    ci.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
    ci.preTransform = pre;
    ci.compositeAlpha = alpha;
    ci.presentMode = mode;
    ci.clipped = VK_TRUE;
    ci.oldSwapchain = old;
    if (old) {
        vk.vkDeviceWaitIdle(r->device);
        destroy_views(r);
    }
    VkSwapchainKHR created = VK_NULL_HANDLE;
    res = vk.vkCreateSwapchainKHR(r->device, &ci, nullptr, &created);
    if (old) vk.vkDestroySwapchainKHR(r->device, old, nullptr);
    r->swapchain = res ? VK_NULL_HANDLE : created;
    r->metadata_sent = false;
    if (res) return fail_vk(res, "vkCreateSwapchain");
    r->extent = extent;
    r->pre_transform = pre;
    r->dataspace_read = false;
    r->dataspace = 0;

    hr = tag_window(r);
    if (hr) return hr;
    swapchain_send_metadata(r);
    hr = pipeline_ensure_pass(r, r->format.format);
    if (hr) return hr;

    uint32_t n = MAX_SWAP_IMAGES;
    res = vk.vkGetSwapchainImagesKHR(r->device, r->swapchain, &n, r->images);
    if (res) return fail_vk(res, "vkGetSwapchainImages");
    r->image_count = n;
    for (uint32_t i = 0; i < n; i++) {
        VkImageViewCreateInfo vi = {VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
        vi.image = r->images[i];
        vi.viewType = VK_IMAGE_VIEW_TYPE_2D;
        vi.format = r->format.format;
        vi.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        res = vk.vkCreateImageView(r->device, &vi, nullptr, &r->views[i]);
        if (res) return fail_vk(res, "vkCreateImageView");
        VkFramebufferCreateInfo fi = {VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO};
        fi.renderPass = r->pass;
        fi.attachmentCount = 1;
        fi.pAttachments = &r->views[i];
        fi.width = extent.width;
        fi.height = extent.height;
        fi.layers = 1;
        res = vk.vkCreateFramebuffer(r->device, &fi, nullptr, &r->framebuffers[i]);
        if (res) return fail_vk(res, "vkCreateFramebuffer");
        VkSemaphoreCreateInfo si = {VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
        res = vk.vkCreateSemaphore(r->device, &si, nullptr, &r->rendered[i]);
        if (res) return fail_vk(res, "vkCreateSemaphore");
    }
    return HP_OK;
}

hp_result swapchain_create(hp_renderer *r) {
    hp_result res = create(r);
    if (res) swapchain_destroy(r); // never leave a half-made one behind
    return res;
}

hp_result swapchain_check(hp_renderer *r, bool *stale) {
    VkSurfaceCapabilitiesKHR caps;
    VkResult res = r->vk.vkGetPhysicalDeviceSurfaceCapabilitiesKHR(r->phys, r->surface, &caps);
    if (res) return fail_vk(res, "vkGetPhysicalDeviceSurfaceCapabilities");
    *stale = !r->swapchain || caps.currentTransform != r->surface_transform ||
             caps.currentExtent.width != r->surface_extent.width || caps.currentExtent.height != r->surface_extent.height;
    return HP_OK;
}

void swapchain_send_metadata(hp_renderer *r) {
    const hp_config &c = r->config;
    if (!r->swapchain || !r->has_hdr_metadata || c.output != HP_OUTPUT_HDR10 || c.metadata_max_nits <= 0) return;
    VkHdrMetadataEXT m = {VK_STRUCTURE_TYPE_HDR_METADATA_EXT};
    m.displayPrimaryRed = {0.708f, 0.292f};
    m.displayPrimaryGreen = {0.170f, 0.797f};
    m.displayPrimaryBlue = {0.131f, 0.046f};
    m.whitePoint = {0.3127f, 0.3290f};
    m.maxLuminance = c.metadata_max_nits;
    m.minLuminance = c.metadata_min_nits;
    m.maxContentLightLevel = c.metadata_max_cll > 0 ? c.metadata_max_cll : c.metadata_max_nits;
    m.maxFrameAverageLightLevel = c.metadata_max_fall; // 0 = unknown
    r->vk.vkSetHdrMetadataEXT(r->device, 1, &r->swapchain, &m);
    r->metadata_sent = true;
}
