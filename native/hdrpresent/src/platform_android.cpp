#include "platform.h"

#include <android/data_space.h>
#include <android/hardware_buffer.h>
#include <android/log.h>
#include <android/native_window.h>
#include <dlfcn.h>

static_assert(HP_DATASPACE_BT2020_PQ == ADATASPACE_BT2020_PQ, "data space constant");

PFN_vkGetInstanceProcAddr platform_vulkan() {
    // Never closed: the loader keeps process-wide state.
    void *lib = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
    return lib ? (PFN_vkGetInstanceProcAddr)dlsym(lib, "vkGetInstanceProcAddr") : nullptr;
}
void platform_vulkan_loaded(VkApi *) {}

void platform_window_acquire(ANativeWindow *w) { ANativeWindow_acquire(w); }
void platform_window_release(ANativeWindow *w) { ANativeWindow_release(w); }
int platform_window_set_dataspace(ANativeWindow *w, int32_t dataspace) {
    return ANativeWindow_setBuffersDataSpace(w, dataspace);
}
int32_t platform_window_get_dataspace(ANativeWindow *w) { return ANativeWindow_getBuffersDataSpace(w); }

void platform_buffer_acquire(AHardwareBuffer *b) { AHardwareBuffer_acquire(b); }
void platform_buffer_release(AHardwareBuffer *b) { AHardwareBuffer_release(b); }
void platform_buffer_describe(AHardwareBuffer *b, BufferDesc *out) {
    AHardwareBuffer_Desc d = {};
    AHardwareBuffer_describe(b, &d);
    out->width = d.width;
    out->height = d.height;
    out->layers = d.layers;
}

void platform_log(int error, const char *message) {
    __android_log_write(error ? ANDROID_LOG_ERROR : ANDROID_LOG_INFO, "hdrpresent", message);
}
