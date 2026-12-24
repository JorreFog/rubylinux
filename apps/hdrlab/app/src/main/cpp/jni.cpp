// Thin bridge from HdrPresent.java to the hdrpresent library, plus one Vulkan query.
#include <android/native_window_jni.h>
#include <hdrpresent.h>
#include <jni.h>
#include <stdio.h>
#include <string.h>
#define VK_USE_PLATFORM_ANDROID_KHR
#include <vulkan/vulkan.h>

#define JNI(ret, name) extern "C" JNIEXPORT ret JNICALL Java_io_github_rubylinux_hdrlab_HdrPresent_##name

JNI(jlong, open)(JNIEnv *env, jclass, jobject surface, jboolean prerotate, jboolean sdr, jfloat max_cll, jfloat max_fall) {
    ANativeWindow *window = ANativeWindow_fromSurface(env, surface);
    if (!window) return 0;
    // The same metadata as the video clips: mastered at 1000 nits, light levels per card.
    const hp_config config = {sdr ? HP_OUTPUT_SDR : HP_OUTPUT_HDR10, prerotate, 1, 203, 0, 1000, 0.005f, max_cll, max_fall};
    hp_renderer *r = nullptr;
    hp_create(window, &config, &r);
    ANativeWindow_release(window);
    return (jlong)r;
}

JNI(jboolean, draw)(JNIEnv *, jclass, jlong r, jint pattern, jfloat param) {
    return hp_draw_pattern((hp_renderer *)r, (hp_pattern)pattern, param) == HP_OK;
}

JNI(jstring, status)(JNIEnv *env, jclass, jlong r) {
    hp_status s;
    if (hp_get_status((hp_renderer *)r, &s)) return env->NewStringUTF(hp_last_error());
    const char *turn = s.transform == 1 ? "0" : s.transform == 2 ? "90" : s.transform == 4 ? "180" : s.transform == 8 ? "270" : "mirrored";
    char text[320];
    snprintf(text, sizeof text, "%ux%u image, %s-bit, screen turned %s degrees, %s, data space %s, HDR metadata %s, Vulkan lists HDR10: %s, GPU %.1f ms",
             s.width, s.height, s.ten_bit ? "10" : "8", turn, s.prerotated ? "nothing left to rotate" : "Android rotates it",
             s.dataspace == 163971072 ? "BT.2020 PQ" : s.dataspace == 142671872 ? "sRGB" : "other", s.metadata_sent ? "sent" : "not sent", s.hdr10_listed ? "yes" : "no",
             (double)s.last_gpu_us / 1000);
    return env->NewStringUTF(text);
}

JNI(void, close)(JNIEnv *, jclass, jlong r) { hp_destroy((hp_renderer *)r); }
JNI(jstring, lastError)(JNIEnv *env, jclass) { return env->NewStringUTF(hp_last_error()); }

static const char *format_name(VkFormat f) {
    switch (f) {
    case VK_FORMAT_R8G8B8A8_UNORM: return "RGBA 8-bit";
    case VK_FORMAT_R8G8B8A8_SRGB: return "RGBA 8-bit sRGB";
    case VK_FORMAT_R5G6B5_UNORM_PACK16: return "RGB 565";
    case VK_FORMAT_R16G16B16A16_SFLOAT: return "RGBA 16-bit float";
    case VK_FORMAT_A2B10G10R10_UNORM_PACK32: return "RGBA 10-bit";
    case VK_FORMAT_R8_UNORM: return "R 8-bit";
    default: return nullptr;
    }
}
static const char *space_name(VkColorSpaceKHR s) {
    switch (s) {
    case VK_COLOR_SPACE_SRGB_NONLINEAR_KHR: return "sRGB";
    case VK_COLOR_SPACE_DISPLAY_P3_NONLINEAR_EXT: return "Display P3";
    case VK_COLOR_SPACE_EXTENDED_SRGB_LINEAR_EXT: return "extended sRGB linear";
    case VK_COLOR_SPACE_EXTENDED_SRGB_NONLINEAR_EXT: return "extended sRGB";
    case VK_COLOR_SPACE_BT709_LINEAR_EXT: return "BT.709 linear";
    case VK_COLOR_SPACE_HDR10_ST2084_EXT: return "HDR10 PQ";
    case VK_COLOR_SPACE_HDR10_HLG_EXT: return "HLG";
    case VK_COLOR_SPACE_PASS_THROUGH_EXT: return "pass-through";
    default: return nullptr;
    }
}

// Every format Vulkan lists for this window, one per line. The window is free again afterwards.
JNI(jstring, surfaceFormats)(JNIEnv *env, jclass, jobject surface) {
    char text[4096] = "";
    size_t used = 0;
    ANativeWindow *window = ANativeWindow_fromSurface(env, surface);
    if (!window) return env->NewStringUTF("the window is gone");
    VkInstance instance = VK_NULL_HANDLE;
    VkSurfaceKHR vk_surface = VK_NULL_HANDLE;
    const char *ext[] = {VK_KHR_SURFACE_EXTENSION_NAME, VK_KHR_ANDROID_SURFACE_EXTENSION_NAME, VK_EXT_SWAPCHAIN_COLOR_SPACE_EXTENSION_NAME};
    VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.apiVersion = VK_API_VERSION_1_1;
    VkInstanceCreateInfo ci = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    ci.pApplicationInfo = &app;
    ci.enabledExtensionCount = 3;
    ci.ppEnabledExtensionNames = ext;
    VkAndroidSurfaceCreateInfoKHR si = {VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR};
    si.window = window;
    VkPhysicalDevice gpu;
    uint32_t n = 1;
    VkSurfaceFormatKHR formats[64];
    uint32_t count = 64;
    if (vkCreateInstance(&ci, nullptr, &instance) || vkCreateAndroidSurfaceKHR(instance, &si, nullptr, &vk_surface) ||
        vkEnumeratePhysicalDevices(instance, &n, &gpu) < 0 || !n || vkGetPhysicalDeviceSurfaceFormatsKHR(gpu, vk_surface, &count, formats) < 0) {
        snprintf(text, sizeof text, "Vulkan would not answer");
    } else {
        for (uint32_t i = 0; i < count && used < sizeof text - 80; i++) {
            const char *f = format_name(formats[i].format), *s = space_name(formats[i].colorSpace);
            char fn[32], sn[32];
            if (!f) snprintf(fn, sizeof fn, "format %d", (int)formats[i].format), f = fn;
            if (!s) snprintf(sn, sizeof sn, "colour space %d", (int)formats[i].colorSpace), s = sn;
            used += (size_t)snprintf(text + used, sizeof text - used, "%s%s, %s", i ? "\n" : "", f, s);
        }
    }
    if (vk_surface) vkDestroySurfaceKHR(instance, vk_surface, nullptr);
    if (instance) vkDestroyInstance(instance, nullptr);
    ANativeWindow_release(window);
    return env->NewStringUTF(text);
}
