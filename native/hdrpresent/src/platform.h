// The few things that differ between a device and the host tests.
// platform_android.cpp forwards to the NDK; tests/fake_android.cpp simulates it.
#pragma once
#include "vk_api.h"

#define HP_DATASPACE_BT2020_PQ 163971072 // ADATASPACE_BT2020_PQ: BT.2020, ST 2084, full range

struct BufferDesc {
    uint32_t width, height, layers;
};

PFN_vkGetInstanceProcAddr platform_vulkan();
// Called after the global, instance and device functions are loaded (three times).
void platform_vulkan_loaded(VkApi *vk);

void platform_window_acquire(ANativeWindow *w);
void platform_window_release(ANativeWindow *w);
int platform_window_set_dataspace(ANativeWindow *w, int32_t dataspace); // 0 = success
int32_t platform_window_get_dataspace(ANativeWindow *w);

void platform_buffer_acquire(AHardwareBuffer *b);
void platform_buffer_release(AHardwareBuffer *b);
void platform_buffer_describe(AHardwareBuffer *b, BufferDesc *out);

void platform_log(int error, const char *message);
