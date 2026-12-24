#include "fake_android.h"
#include "platform.h"

#include <dlfcn.h>
#include <math.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <unistd.h>

FakeDevice g_fake;

#define CHECK_VK(x) do { VkResult r_ = (x); if (r_) { fprintf(stderr, "fake: %s -> %d\n", #x, r_); abort(); } } while (0)

static VkApi real;
#define EXTRA(X) \
    X(vkGetPhysicalDeviceMemoryProperties) X(vkGetImageMemoryRequirements) X(vkGetBufferMemoryRequirements) \
    X(vkCreateBuffer) X(vkDestroyBuffer) X(vkBindBufferMemory) X(vkMapMemory) X(vkCmdCopyImageToBuffer) \
    X(vkCmdCopyBufferToImage) X(vkQueueWaitIdle) X(vkFreeCommandBuffers) \
    X(vkCreateDebugUtilsMessengerEXT) X(vkDestroyDebugUtilsMessengerEXT)
static struct {
#define X(n) PFN_##n n;
    EXTRA(X)
#undef X
} ex;

static VkInstance g_instance;
static VkPhysicalDevice g_phys;
static VkDevice g_device;
static VkQueue g_queue;
static VkCommandPool g_pool;
static VkDebugUtilsMessengerEXT g_messenger;
static bool g_real_foreign; // the driver itself has VK_EXT_queue_family_foreign

int fake_signalled_fd() { return eventfd(1, EFD_CLOEXEC); }

// ---- small helpers on the real driver ----
static uint32_t memory_type(uint32_t bits, VkMemoryPropertyFlags want) {
    VkPhysicalDeviceMemoryProperties p;
    ex.vkGetPhysicalDeviceMemoryProperties(g_phys, &p);
    for (uint32_t i = 0; i < p.memoryTypeCount; i++)
        if ((bits >> i & 1) && (p.memoryTypes[i].propertyFlags & want) == want) return i;
    abort();
}

struct Staging {
    VkBuffer buffer;
    VkDeviceMemory memory;
    void *map;
};
static Staging staging(size_t size) {
    Staging s;
    VkBufferCreateInfo bi = {VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
    bi.size = size;
    bi.usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT;
    CHECK_VK(ex.vkCreateBuffer(g_device, &bi, nullptr, &s.buffer));
    VkMemoryRequirements req;
    ex.vkGetBufferMemoryRequirements(g_device, s.buffer, &req);
    VkMemoryAllocateInfo ai = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, req.size,
                               memory_type(req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT)};
    CHECK_VK(real.vkAllocateMemory(g_device, &ai, nullptr, &s.memory));
    CHECK_VK(ex.vkBindBufferMemory(g_device, s.buffer, s.memory, 0));
    CHECK_VK(ex.vkMapMemory(g_device, s.memory, 0, VK_WHOLE_SIZE, 0, &s.map));
    return s;
}
static void free_staging(Staging &s) {
    ex.vkDestroyBuffer(g_device, s.buffer, nullptr);
    real.vkFreeMemory(g_device, s.memory, nullptr);
}

static VkCommandBuffer begin() {
    VkCommandBufferAllocateInfo ai = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, nullptr, g_pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1};
    VkCommandBuffer c;
    CHECK_VK(real.vkAllocateCommandBuffers(g_device, &ai, &c));
    VkCommandBufferBeginInfo bi = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CHECK_VK(real.vkBeginCommandBuffer(c, &bi));
    return c;
}
static void submit(VkCommandBuffer c, uint32_t waits, const VkSemaphore *wait, VkSemaphore signal) {
    if (c) CHECK_VK(real.vkEndCommandBuffer(c));
    VkPipelineStageFlags stages[4] = {VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                                      VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT};
    VkSubmitInfo si = {VK_STRUCTURE_TYPE_SUBMIT_INFO};
    si.waitSemaphoreCount = waits;
    si.pWaitSemaphores = wait;
    si.pWaitDstStageMask = stages;
    si.commandBufferCount = c ? 1 : 0;
    si.pCommandBuffers = &c;
    si.signalSemaphoreCount = signal ? 1 : 0;
    si.pSignalSemaphores = &signal;
    CHECK_VK(real.vkQueueSubmit(g_queue, 1, &si, VK_NULL_HANDLE));
    if (c) {
        CHECK_VK(ex.vkQueueWaitIdle(g_queue));
        ex.vkFreeCommandBuffers(g_device, g_pool, 1, &c);
    }
}
static void layout(VkCommandBuffer c, VkImage image, VkImageLayout from, VkImageLayout to) {
    VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER};
    b.srcAccessMask = b.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;
    b.oldLayout = from;
    b.newLayout = to;
    b.srcQueueFamilyIndex = b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    b.image = image;
    b.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    real.vkCmdPipelineBarrier(c, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, nullptr, 0, nullptr, 1, &b);
}

// ---- instance and device ----
static VKAPI_ATTR VkBool32 VKAPI_CALL on_message(VkDebugUtilsMessageSeverityFlagBitsEXT, VkDebugUtilsMessageTypeFlagsEXT,
                                                 const VkDebugUtilsMessengerCallbackDataEXT *d, void *) {
    if (!g_real_foreign && strstr(d->pMessage, "VK_QUEUE_FAMILY_FOREIGN_EXT")) return VK_FALSE;
    // Midpoint chroma is claimed on lavapipe's behalf, see formatFeatures below.
    if (strstr(d->pMessage, "VkSamplerYcbcrConversionCreateInfo-xChromaOffset-01652")) return VK_FALSE;
    if (g_fake.validation_errors++ < 10) fprintf(stderr, "validation: %s\n", d->pMessage);
    return VK_FALSE;
}

static VkResult fake_vkEnumerateInstanceExtensionProperties(const char *layer, uint32_t *n, VkExtensionProperties *p) {
    const uint32_t room = *n;
    VkResult r = real.vkEnumerateInstanceExtensionProperties(layer, n, p);
    if (p && *n < room) snprintf(p[*n].extensionName, sizeof p[*n].extensionName, "%s", VK_KHR_ANDROID_SURFACE_EXTENSION_NAME), ++*n;
    return r;
}
static VkResult fake_vkCreateInstance(const VkInstanceCreateInfo *ci, const VkAllocationCallbacks *a, VkInstance *out) {
    const bool validate = getenv("HP_VALIDATION");
    const char *ext[8];
    VkInstanceCreateInfo c = *ci;
    c.enabledExtensionCount = 0;
    for (uint32_t i = 0; i < ci->enabledExtensionCount; i++)
        if (strcmp(ci->ppEnabledExtensionNames[i], VK_KHR_ANDROID_SURFACE_EXTENSION_NAME)) ext[c.enabledExtensionCount++] = ci->ppEnabledExtensionNames[i];
    const char *layer = "VK_LAYER_KHRONOS_validation";
    if (validate) ext[c.enabledExtensionCount++] = VK_EXT_DEBUG_UTILS_EXTENSION_NAME, c.enabledLayerCount = 1, c.ppEnabledLayerNames = &layer;
    c.ppEnabledExtensionNames = ext;
    VkResult r = real.vkCreateInstance(&c, a, out);
    if (r && validate) {
        fprintf(stderr, "The Khronos validation layer could not be loaded (%d). README.md, Test, says how to install it.\n", r);
        exit(1);
    }
    g_instance = *out;
    return r;
}
static void fake_vkDestroyInstance(VkInstance i, const VkAllocationCallbacks *a) {
    if (g_messenger) ex.vkDestroyDebugUtilsMessengerEXT(i, g_messenger, nullptr);
    g_messenger = VK_NULL_HANDLE;
    real.vkDestroyInstance(i, a);
}
static ANativeWindow *g_window; // the last one given a surface; enough for device-level queries
static VkResult fake_vkEnumerateDeviceExtensionProperties(VkPhysicalDevice p, const char *l, uint32_t *n, VkExtensionProperties *e) {
    g_phys = p;
    std::vector<VkExtensionProperties> list;
    uint32_t have = 0;
    real.vkEnumerateDeviceExtensionProperties(p, l, &have, nullptr);
    list.resize(have);
    real.vkEnumerateDeviceExtensionProperties(p, l, &have, list.data());
    std::vector<VkExtensionProperties> out;
    for (auto &x : list) g_real_foreign |= !strcmp(x.extensionName, VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME);
    auto simulated = [](const char *s) {
        return !strcmp(s, VK_EXT_HDR_METADATA_EXTENSION_NAME) || !strcmp(s, VK_GOOGLE_DISPLAY_TIMING_EXTENSION_NAME) ||
               !strcmp(s, VK_KHR_EXTERNAL_SEMAPHORE_FD_EXTENSION_NAME) || !strcmp(s, VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME) ||
               !strcmp(s, VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME);
    };
    for (auto &x : list)
        if (!simulated(x.extensionName)) out.push_back(x);
    auto add = [&](const char *s) {
        VkExtensionProperties x = {};
        snprintf(x.extensionName, sizeof x.extensionName, "%s", s);
        out.push_back(x);
    };
    add(VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME);
    if (g_fake.display_timing) add(VK_GOOGLE_DISPLAY_TIMING_EXTENSION_NAME);
    if (g_fake.buffer_extension) add(VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME);
    if (g_fake.sync_fd) add(VK_KHR_EXTERNAL_SEMAPHORE_FD_EXTENSION_NAME);
    if (g_window && g_window->metadata) add(VK_EXT_HDR_METADATA_EXTENSION_NAME);
    if (e) {
        if (*n > out.size()) *n = (uint32_t)out.size();
        memcpy(e, out.data(), *n * sizeof *e);
    } else {
        *n = (uint32_t)out.size();
    }
    return VK_SUCCESS;
}
static VkResult fake_vkCreateDevice(VkPhysicalDevice p, const VkDeviceCreateInfo *ci, const VkAllocationCallbacks *a, VkDevice *out) {
    VkDeviceCreateInfo c = *ci;
    // Enabled for real: they define the PRESENT_SRC layout and the FOREIGN queue family.
    const char *ext[2] = {VK_KHR_SWAPCHAIN_EXTENSION_NAME, VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME};
    c.enabledExtensionCount = g_real_foreign ? 2 : 1;
    c.ppEnabledExtensionNames = ext;
    VkResult r = real.vkCreateDevice(p, &c, a, out);
    g_device = *out;
    return r;
}
static void fake_vkDestroyDevice(VkDevice d, const VkAllocationCallbacks *a) {
    real.vkDestroyCommandPool(d, g_pool, nullptr);
    real.vkDestroyDevice(d, a);
}
static void fake_vkGetDeviceQueue(VkDevice d, uint32_t f, uint32_t i, VkQueue *q) {
    real.vkGetDeviceQueue(d, f, i, q);
    g_queue = *q;
    VkCommandPoolCreateInfo pi = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, nullptr, 0, f};
    CHECK_VK(real.vkCreateCommandPool(d, &pi, nullptr, &g_pool));
}

// ---- surface ----
static ANativeWindow *win(VkSurfaceKHR s) { return (ANativeWindow *)s; }

static VkResult fake_vkCreateAndroidSurfaceKHR(VkInstance, const VkAndroidSurfaceCreateInfoKHR *ci, const VkAllocationCallbacks *, VkSurfaceKHR *out) {
    g_window = (ANativeWindow *)ci->window;
    if (g_window->surfaces) return VK_ERROR_NATIVE_WINDOW_IN_USE_KHR;
    g_window->surfaces++;
    g_window->refs++;
    *out = (VkSurfaceKHR)g_window;
    return VK_SUCCESS;
}
static void fake_vkDestroySurfaceKHR(VkInstance, VkSurfaceKHR s, const VkAllocationCallbacks *) {
    if (win(s)->swapchains) fprintf(stderr, "fake: surface destroyed before its swapchain\n"), abort();
    win(s)->surfaces--;
    win(s)->refs--;
}
static VkResult fake_vkGetPhysicalDeviceSurfaceSupportKHR(VkPhysicalDevice, uint32_t, VkSurfaceKHR, VkBool32 *b) { return *b = VK_TRUE, VK_SUCCESS; }
static VkResult fake_vkGetPhysicalDeviceSurfaceCapabilitiesKHR(VkPhysicalDevice, VkSurfaceKHR s, VkSurfaceCapabilitiesKHR *c) {
    *c = {};
    c->minImageCount = 3;
    c->maxImageCount = 10;
    c->currentExtent = {win(s)->width, win(s)->height};
    c->minImageExtent = {1, 1};
    c->maxImageExtent = {4096, 4096};
    c->maxImageArrayLayers = 1;
    c->supportedTransforms = 0xF;
    c->currentTransform = win(s)->transform;
    c->supportedCompositeAlpha = VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR;
    c->supportedUsageFlags = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
    return VK_SUCCESS;
}
static VkResult fake_vkGetPhysicalDeviceSurfaceFormatsKHR(VkPhysicalDevice, VkSurfaceKHR s, uint32_t *n, VkSurfaceFormatKHR *f) {
    std::vector<VkSurfaceFormatKHR> l = {{VK_FORMAT_R8G8B8A8_UNORM, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR},
                                         {VK_FORMAT_R8G8B8A8_SRGB, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR},
                                         {VK_FORMAT_R16G16B16A16_SFLOAT, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR}};
    if (win(s)->ten_bit) l.push_back({VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_COLOR_SPACE_DISPLAY_P3_NONLINEAR_EXT}),
                         l.push_back({VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR});
    if (win(s)->list_hdr10) l.push_back({VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_COLOR_SPACE_HDR10_ST2084_EXT});
    if (*n > l.size()) *n = (uint32_t)l.size();
    memcpy(f, l.data(), *n * sizeof *f);
    return VK_SUCCESS;
}
static VkResult fake_vkGetPhysicalDeviceSurfacePresentModesKHR(VkPhysicalDevice, VkSurfaceKHR s, uint32_t *n, VkPresentModeKHR *m) {
    *n = 0;
    if (win(s)->mailbox) m[(*n)++] = VK_PRESENT_MODE_MAILBOX_KHR;
    m[(*n)++] = VK_PRESENT_MODE_FIFO_KHR;
    return VK_SUCCESS;
}

// ---- swapchain ----
static VkFormat target_format(VkFormat f) {
    return f == VK_FORMAT_A2B10G10R10_UNORM_PACK32 && !g_window->native_target ? VK_FORMAT_R32G32B32A32_SFLOAT : f;
}
static VkResult fake_vkCreateRenderPass(VkDevice d, const VkRenderPassCreateInfo *ci, const VkAllocationCallbacks *a, VkRenderPass *o) {
    VkAttachmentDescription at = ci->pAttachments[0];
    at.format = target_format(at.format);
    VkRenderPassCreateInfo c = *ci;
    c.pAttachments = &at;
    return real.vkCreateRenderPass(d, &c, a, o);
}
struct FakeSwapchain {
    ANativeWindow *w;
    VkSwapchainCreateInfoKHR info;
    std::vector<VkImage> images;
    std::vector<VkDeviceMemory> memory;
    uint32_t next = 0;
};
static VkResult fake_vkCreateSwapchainKHR(VkDevice d, const VkSwapchainCreateInfoKHR *ci, const VkAllocationCallbacks *, VkSwapchainKHR *out) {
    auto *s = new FakeSwapchain{win(ci->surface), *ci, {}, {}, 0};
    s->w->last_create = *ci;
    s->w->created++;
    s->w->swapchains++;
    // As on Android 13: creating a swapchain retags the window.
    s->w->dataspace = ci->imageColorSpace == VK_COLOR_SPACE_HDR10_ST2084_EXT ? HP_DATASPACE_BT2020_PQ : 142671872 /* V0_SRGB */;
    for (uint32_t i = 0; i < ci->minImageCount; i++) {
        VkImageCreateInfo ii = {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO};
        ii.imageType = VK_IMAGE_TYPE_2D;
        ii.format = target_format(ci->imageFormat);
        ii.extent = {ci->imageExtent.width, ci->imageExtent.height, 1};
        ii.mipLevels = ii.arrayLayers = 1;
        ii.samples = VK_SAMPLE_COUNT_1_BIT;
        ii.usage = ci->imageUsage | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
        VkImage image;
        CHECK_VK(real.vkCreateImage(d, &ii, nullptr, &image));
        VkMemoryRequirements req;
        ex.vkGetImageMemoryRequirements(d, image, &req);
        VkMemoryAllocateInfo ai = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, req.size, memory_type(req.memoryTypeBits, 0)};
        VkDeviceMemory m;
        CHECK_VK(real.vkAllocateMemory(d, &ai, nullptr, &m));
        CHECK_VK(real.vkBindImageMemory(d, image, m, 0));
        s->images.push_back(image);
        s->memory.push_back(m);
    }
    *out = (VkSwapchainKHR)s;
    return VK_SUCCESS;
}
static void fake_vkDestroySwapchainKHR(VkDevice d, VkSwapchainKHR h, const VkAllocationCallbacks *) {
    auto *s = (FakeSwapchain *)h;
    if (!s) return;
    for (VkImage i : s->images) real.vkDestroyImage(d, i, nullptr);
    for (VkDeviceMemory m : s->memory) real.vkFreeMemory(d, m, nullptr);
    s->w->swapchains--;
    delete s;
}
static VkResult fake_vkGetSwapchainImagesKHR(VkDevice, VkSwapchainKHR h, uint32_t *n, VkImage *i) {
    auto *s = (FakeSwapchain *)h;
    *n = (uint32_t)s->images.size();
    memcpy(i, s->images.data(), *n * sizeof *i);
    return VK_SUCCESS;
}
static VkResult fake_vkAcquireNextImageKHR(VkDevice, VkSwapchainKHR h, uint64_t timeout, VkSemaphore sem, VkFence, uint32_t *index) {
    auto *s = (FakeSwapchain *)h;
    if (timeout > 1000000000ull) fprintf(stderr, "fake: unbounded acquire\n"), abort();
    if (s->w->acquire_timeouts > 0) return s->w->acquire_timeouts--, VK_TIMEOUT;
    if (s->w->acquire_out_of_date > 0) return s->w->acquire_out_of_date--, VK_ERROR_OUT_OF_DATE_KHR;
    submit(VK_NULL_HANDLE, 0, nullptr, sem);
    *index = s->next;
    s->next = (s->next + 1) % (uint32_t)s->images.size();
    return VK_SUCCESS;
}
static VkResult fake_vkQueuePresentKHR(VkQueue, const VkPresentInfoKHR *pi) {
    auto *s = (FakeSwapchain *)pi->pSwapchains[0];
    ANativeWindow *w = s->w;
    const VkExtent2D e = s->info.imageExtent;
    const size_t count = (size_t)e.width * e.height;
    const bool exact = target_format(s->info.imageFormat) != s->info.imageFormat;
    Staging st = staging(count * (exact ? 16 : 4));
    VkImage image = s->images[pi->pImageIndices[0]];
    VkCommandBuffer c = begin();
    layout(c, image, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VkBufferImageCopy copy = {};
    copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    copy.imageExtent = {e.width, e.height, 1};
    ex.vkCmdCopyImageToBuffer(c, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, st.buffer, 1, &copy);
    submit(c, pi->waitSemaphoreCount, pi->pWaitSemaphores, VK_NULL_HANDLE);
    if (w->present_out_of_date > 0) return w->present_out_of_date--, free_staging(st), VK_ERROR_OUT_OF_DATE_KHR;
    if (exact) {
        w->exact.assign((float *)st.map, (float *)st.map + count * 4);
        w->pixels.resize(count);
        auto q = [](float v, float top) { return (uint32_t)lrintf(fminf(fmaxf(v, 0), 1) * top); };
        for (size_t i = 0; i < count; i++) {
            const float *f = &w->exact[i * 4];
            w->pixels[i] = q(f[0], 1023) | q(f[1], 1023) << 10 | q(f[2], 1023) << 20 | q(f[3], 3) << 30;
        }
    } else {
        w->exact.clear();
        w->pixels.assign((uint32_t *)st.map, (uint32_t *)st.map + count);
    }
    free_staging(st);
    w->image_w = e.width;
    w->image_h = e.height;
    w->presents++;
    w->last_present_time = 0;
    if (pi->pNext) w->last_present_time = ((const VkPresentTimesInfoGOOGLE *)pi->pNext)->pTimes[0].desiredPresentTime;
    return s->info.preTransform != w->transform ? VK_SUBOPTIMAL_KHR : VK_SUCCESS; // as the loader does
}
static void fake_vkSetHdrMetadataEXT(VkDevice, uint32_t, const VkSwapchainKHR *h, const VkHdrMetadataEXT *m) {
    auto *s = (FakeSwapchain *)h[0];
    s->w->metadata_calls++;
    s->w->last_metadata = *m;
}

// ---- hardware buffers ----
static const uint64_t EXTERNAL = 0x7FA30C09; // any number; stands for the P010 layout
static const VkFormat P010 = VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16;
static struct { VkImage image; AHardwareBuffer *buffer; } g_bound[64];

static const VkBaseInStructure *find(const void *chain, VkStructureType t) {
    for (auto *p = (const VkBaseInStructure *)chain; p; p = p->pNext)
        if (p->sType == t) return p;
    return nullptr;
}
static VkFormat resolve(VkFormat f, const void *chain) {
    if (f != VK_FORMAT_UNDEFINED) return f;
    auto *e = (const VkExternalFormatANDROID *)find(chain, VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID);
    if (!e || e->externalFormat != EXTERNAL) fprintf(stderr, "fake: external format not passed on\n"), abort();
    return P010;
}
static VkResult fake_vkGetAndroidHardwareBufferPropertiesANDROID(VkDevice, const AHardwareBuffer *b, VkAndroidHardwareBufferPropertiesANDROID *p) {
    auto *f = (VkAndroidHardwareBufferFormatPropertiesANDROID *)p->pNext;
    VkFormatProperties props;
    real.vkGetPhysicalDeviceFormatProperties(g_phys, P010, &props);
    f->format = b->external_format ? VK_FORMAT_UNDEFINED : P010;
    f->externalFormat = EXTERNAL;
    f->formatFeatures = props.optimalTilingFeatures | VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT;
    f->samplerYcbcrConversionComponents = {};
    f->suggestedYcbcrModel = VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709; // deliberately unhelpful
    f->suggestedYcbcrRange = VK_SAMPLER_YCBCR_RANGE_ITU_NARROW;
    f->suggestedXChromaOffset = f->suggestedYChromaOffset = b->cosited ? VK_CHROMA_LOCATION_COSITED_EVEN : VK_CHROMA_LOCATION_MIDPOINT;
    p->allocationSize = 1;
    p->memoryTypeBits = 1;
    return VK_SUCCESS;
}
static VkResult fake_vkCreateSamplerYcbcrConversion(VkDevice d, const VkSamplerYcbcrConversionCreateInfo *ci, const VkAllocationCallbacks *a, VkSamplerYcbcrConversion *o) {
    VkSamplerYcbcrConversionCreateInfo c = *ci;
    c.format = resolve(ci->format, ci->pNext);
    c.pNext = nullptr;
    g_fake.last_ycbcr_model = c.ycbcrModel;
    g_fake.last_ycbcr_range = c.ycbcrRange;
    return real.vkCreateSamplerYcbcrConversion(d, &c, a, o);
}
static VkResult fake_vkCreateImage(VkDevice d, const VkImageCreateInfo *ci, const VkAllocationCallbacks *a, VkImage *o) {
    if (!find(ci->pNext, VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO)) abort();
    VkImageCreateInfo c = *ci;
    c.format = resolve(ci->format, ci->pNext);
    c.pNext = nullptr;
    c.usage |= VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    return real.vkCreateImage(d, &c, a, o);
}
static VkResult fake_vkAllocateMemory(VkDevice d, const VkMemoryAllocateInfo *ai, const VkAllocationCallbacks *a, VkDeviceMemory *o) {
    auto *import = (const VkImportAndroidHardwareBufferInfoANDROID *)find(ai->pNext, VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID);
    auto *dedicated = (const VkMemoryDedicatedAllocateInfo *)find(ai->pNext, VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO);
    if (!import || !dedicated) abort();
    VkMemoryRequirements req;
    ex.vkGetImageMemoryRequirements(d, dedicated->image, &req);
    VkMemoryAllocateInfo c = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, req.size, memory_type(req.memoryTypeBits, 0)};
    for (auto &b : g_bound)
        if (!b.image) { b = {dedicated->image, import->buffer}; break; }
    g_fake.imports++;
    return real.vkAllocateMemory(d, &c, a, o);
}
static VkResult fake_vkBindImageMemory(VkDevice d, VkImage image, VkDeviceMemory m, VkDeviceSize o) {
    CHECK_VK(real.vkBindImageMemory(d, image, m, o));
    AHardwareBuffer *b = nullptr;
    for (auto &x : g_bound)
        if (x.image == image) b = x.buffer, x.image = VK_NULL_HANDLE;
    if (!b) abort();
    // Fill the image with the "decoded" picture, as if it had been there all along.
    const size_t luma = b->y.size();
    Staging st = staging(2 * (luma + b->uv.size()));
    // Vulkan says the low 6 bits are ignored, but lavapipe reads the sample as 16-bit UNORM, so
    // zeros there would lower every value by 0.1%. Repeating the top bits makes both readings agree.
    auto fill = [](uint16_t c) { return (uint16_t)(c << 6 | c >> 4); };
    auto *p = (uint16_t *)st.map;
    for (size_t i = 0; i < luma; i++) p[i] = fill(b->y[i]);
    for (size_t i = 0; i < b->uv.size(); i++) p[luma + i] = fill(b->uv[i]);
    VkCommandBuffer c = begin();
    layout(c, image, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
    VkBufferImageCopy copy[2] = {};
    copy[0].imageSubresource = {VK_IMAGE_ASPECT_PLANE_0_BIT, 0, 0, 1};
    copy[0].imageExtent = {b->width, b->height, 1};
    copy[1].bufferOffset = luma * 2;
    copy[1].imageSubresource = {VK_IMAGE_ASPECT_PLANE_1_BIT, 0, 0, 1};
    copy[1].imageExtent = {b->width / 2, b->height / 2, 1};
    ex.vkCmdCopyBufferToImage(c, st.buffer, image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 2, copy);
    layout(c, image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL);
    submit(c, 0, nullptr, VK_NULL_HANDLE);
    free_staging(st);
    return VK_SUCCESS;
}
static VkResult fake_vkCreateImageView(VkDevice d, const VkImageViewCreateInfo *ci, const VkAllocationCallbacks *a, VkImageView *o) {
    VkImageViewCreateInfo c = *ci;
    c.format = c.format == VK_FORMAT_UNDEFINED ? P010 : target_format(c.format);
    return real.vkCreateImageView(d, &c, a, o);
}

// ---- sync fds: a signalled fd stands for a finished fence ----
static void fake_vkGetPhysicalDeviceExternalSemaphoreProperties(VkPhysicalDevice, const VkPhysicalDeviceExternalSemaphoreInfo *, VkExternalSemaphoreProperties *p) {
    p->externalSemaphoreFeatures = VK_EXTERNAL_SEMAPHORE_FEATURE_EXPORTABLE_BIT | VK_EXTERNAL_SEMAPHORE_FEATURE_IMPORTABLE_BIT;
}
static VkResult fake_vkCreateSemaphore(VkDevice d, const VkSemaphoreCreateInfo *ci, const VkAllocationCallbacks *a, VkSemaphore *o) {
    VkSemaphoreCreateInfo c = *ci;
    c.pNext = nullptr;
    return real.vkCreateSemaphore(d, &c, a, o);
}
static VkResult fake_vkImportSemaphoreFdKHR(VkDevice, const VkImportSemaphoreFdInfoKHR *i) {
    pollfd p = {i->fd, POLLIN, 0};
    if (poll(&p, 1, 0) != 1 || !(p.revents & POLLIN)) return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    close(i->fd);
    submit(VK_NULL_HANDLE, 0, nullptr, i->semaphore);
    return VK_SUCCESS;
}
static VkResult fake_vkGetSemaphoreFdKHR(VkDevice, const VkSemaphoreGetFdInfoKHR *i, int *fd) {
    if (g_fake.fail_export) return VK_ERROR_TOO_MANY_OBJECTS;
    submit(VK_NULL_HANDLE, 1, &i->semaphore, VK_NULL_HANDLE);
    CHECK_VK(ex.vkQueueWaitIdle(g_queue));
    *fd = fake_signalled_fd();
    return VK_SUCCESS;
}

// ---- platform.h ----
PFN_vkGetInstanceProcAddr platform_vulkan() {
    void *lib = dlopen("libvulkan.so.1", RTLD_NOW);
    if (!lib) fprintf(stderr, "libvulkan.so.1 is needed to run the tests\n"), abort();
    return (PFN_vkGetInstanceProcAddr)dlsym(lib, "vkGetInstanceProcAddr");
}

// Keeps the driver's own function, also when the table is offered here a second time.
#define REPLACE(n) real.n = vk->n == fake_##n ? before.n : vk->n; vk->n = fake_##n;
void platform_vulkan_loaded(VkApi *vk) {
    const VkApi before = real;
    real = *vk;
    REPLACE(vkEnumerateInstanceExtensionProperties) REPLACE(vkCreateInstance)
    if (!vk->vkDestroyInstance) return; // global functions only so far
    if (!g_messenger && getenv("HP_VALIDATION") && !vk->vkDestroyDevice) {
        ex.vkCreateDebugUtilsMessengerEXT = (PFN_vkCreateDebugUtilsMessengerEXT)vk->vkGetInstanceProcAddr(g_instance, "vkCreateDebugUtilsMessengerEXT");
        ex.vkDestroyDebugUtilsMessengerEXT = (PFN_vkDestroyDebugUtilsMessengerEXT)vk->vkGetInstanceProcAddr(g_instance, "vkDestroyDebugUtilsMessengerEXT");
        VkDebugUtilsMessengerCreateInfoEXT mi = {VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT};
        mi.messageSeverity = VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT | VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT;
        mi.messageType = VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT;
        mi.pfnUserCallback = on_message;
        CHECK_VK(ex.vkCreateDebugUtilsMessengerEXT(g_instance, &mi, nullptr, &g_messenger));
    }
    REPLACE(vkDestroyInstance) REPLACE(vkEnumerateDeviceExtensionProperties) REPLACE(vkCreateDevice)
    REPLACE(vkCreateAndroidSurfaceKHR) REPLACE(vkDestroySurfaceKHR) REPLACE(vkGetPhysicalDeviceSurfaceSupportKHR)
    REPLACE(vkGetPhysicalDeviceSurfaceCapabilitiesKHR) REPLACE(vkGetPhysicalDeviceSurfaceFormatsKHR)
    REPLACE(vkGetPhysicalDeviceSurfacePresentModesKHR) REPLACE(vkGetPhysicalDeviceExternalSemaphoreProperties)
    if (!vk->vkDestroyDevice) return; // no device yet
#define X(n) if (!ex.n) ex.n = (PFN_##n)vk->vkGetInstanceProcAddr(g_instance, #n);
    EXTRA(X)
#undef X
    REPLACE(vkDestroyDevice) REPLACE(vkGetDeviceQueue)
    REPLACE(vkCreateSwapchainKHR) REPLACE(vkDestroySwapchainKHR) REPLACE(vkGetSwapchainImagesKHR)
    REPLACE(vkAcquireNextImageKHR) REPLACE(vkQueuePresentKHR)
    REPLACE(vkSetHdrMetadataEXT) REPLACE(vkGetAndroidHardwareBufferPropertiesANDROID)
    REPLACE(vkCreateSamplerYcbcrConversion) REPLACE(vkCreateImage) REPLACE(vkAllocateMemory)
    REPLACE(vkBindImageMemory) REPLACE(vkCreateImageView) REPLACE(vkCreateRenderPass)
    REPLACE(vkCreateSemaphore) REPLACE(vkImportSemaphoreFdKHR) REPLACE(vkGetSemaphoreFdKHR)
}

void platform_window_acquire(ANativeWindow *w) { w->refs++; }
void platform_window_release(ANativeWindow *w) { w->refs--; }
int platform_window_set_dataspace(ANativeWindow *w, int32_t d) {
    if (w->set_dataspace_error) return w->set_dataspace_error;
    w->dataspace = d;
    return 0;
}
int32_t platform_window_get_dataspace(ANativeWindow *w) { return w->dataspace; }
void platform_buffer_acquire(AHardwareBuffer *b) { b->refs++; }
void platform_buffer_release(AHardwareBuffer *b) { b->refs--; }
void platform_buffer_describe(AHardwareBuffer *b, BufferDesc *o) { *o = {b->width, b->height, 1}; }
void platform_log(int error, const char *m) {
    if (getenv("HP_VERBOSE")) fprintf(stderr, "[%s] %s\n", error ? "error" : "info", m);
}
