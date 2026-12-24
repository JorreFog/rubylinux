#include "vk_api.h"

#define LOAD(n) vk->n = (PFN_##n)GET(#n); if (!vk->n) return #n;
#define LOAD_OPTIONAL(n) vk->n = (PFN_##n)GET(#n);

const char *vk_load_global(VkApi *vk, PFN_vkGetInstanceProcAddr gipa) {
    vk->vkGetInstanceProcAddr = gipa;
    if (!gipa) return "vkGetInstanceProcAddr";
#define GET(name) gipa(VK_NULL_HANDLE, name)
    HP_VK_GLOBAL(LOAD)
#undef GET
    return nullptr;
}

const char *vk_load_instance(VkApi *vk, VkInstance instance) {
#define GET(name) vk->vkGetInstanceProcAddr(instance, name)
    HP_VK_INSTANCE(LOAD)
    HP_VK_INSTANCE_OPTIONAL(LOAD_OPTIONAL)
#undef GET
    return nullptr;
}

const char *vk_load_device(VkApi *vk, VkDevice device) {
#define GET(name) vk->vkGetDeviceProcAddr(device, name)
    HP_VK_DEVICE(LOAD)
    HP_VK_DEVICE_OPTIONAL(LOAD_OPTIONAL)
#undef GET
    return nullptr;
}
