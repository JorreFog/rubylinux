// Vulkan entry points, loaded at run time. Going through a table keeps the library free of a
// link dependency on libvulkan and lets the host tests stand in for the Android window system.
#pragma once
#ifndef VK_NO_PROTOTYPES
#define VK_NO_PROTOTYPES
#endif
#include <vulkan/vulkan_core.h>
#include <stddef.h>
#include <stdint.h>
struct ANativeWindow;
struct AHardwareBuffer;
#include <vulkan/vulkan_android.h>

#define HP_VK_GLOBAL(X) \
    X(vkCreateInstance) X(vkEnumerateInstanceExtensionProperties)

#define HP_VK_INSTANCE(X) \
    X(vkDestroyInstance) X(vkEnumeratePhysicalDevices) X(vkGetPhysicalDeviceProperties) \
    X(vkGetPhysicalDeviceQueueFamilyProperties) X(vkGetPhysicalDeviceFeatures2) \
    X(vkGetPhysicalDeviceFormatProperties) X(vkEnumerateDeviceExtensionProperties) \
    X(vkGetPhysicalDeviceExternalSemaphoreProperties) \
    X(vkCreateDevice) X(vkGetDeviceProcAddr)

// May be missing: the window system part, and what tests replace.
#define HP_VK_INSTANCE_OPTIONAL(X) \
    X(vkCreateAndroidSurfaceKHR) X(vkDestroySurfaceKHR) X(vkGetPhysicalDeviceSurfaceSupportKHR) \
    X(vkGetPhysicalDeviceSurfaceCapabilitiesKHR) X(vkGetPhysicalDeviceSurfaceFormatsKHR) \
    X(vkGetPhysicalDeviceSurfacePresentModesKHR)

#define HP_VK_DEVICE(X) \
    X(vkDestroyDevice) X(vkGetDeviceQueue) X(vkDeviceWaitIdle) X(vkQueueSubmit) \
    X(vkCreateCommandPool) X(vkDestroyCommandPool) X(vkAllocateCommandBuffers) \
    X(vkBeginCommandBuffer) X(vkEndCommandBuffer) \
    X(vkCreateFence) X(vkDestroyFence) X(vkWaitForFences) X(vkResetFences) \
    X(vkCreateSemaphore) X(vkDestroySemaphore) \
    X(vkCreateQueryPool) X(vkDestroyQueryPool) X(vkGetQueryPoolResults) \
    X(vkCmdResetQueryPool) X(vkCmdWriteTimestamp) \
    X(vkCreateImage) X(vkDestroyImage) X(vkAllocateMemory) X(vkFreeMemory) X(vkBindImageMemory) \
    X(vkCreateImageView) X(vkDestroyImageView) \
    X(vkCreateSampler) X(vkDestroySampler) \
    X(vkCreateSamplerYcbcrConversion) X(vkDestroySamplerYcbcrConversion) \
    X(vkCreateShaderModule) X(vkDestroyShaderModule) \
    X(vkCreateDescriptorSetLayout) X(vkDestroyDescriptorSetLayout) \
    X(vkCreateDescriptorPool) X(vkDestroyDescriptorPool) \
    X(vkAllocateDescriptorSets) X(vkFreeDescriptorSets) X(vkUpdateDescriptorSets) \
    X(vkCreatePipelineLayout) X(vkDestroyPipelineLayout) \
    X(vkCreateGraphicsPipelines) X(vkDestroyPipeline) \
    X(vkCreateRenderPass) X(vkDestroyRenderPass) X(vkCreateFramebuffer) X(vkDestroyFramebuffer) \
    X(vkCmdPipelineBarrier) X(vkCmdBeginRenderPass) X(vkCmdEndRenderPass) \
    X(vkCmdBindPipeline) X(vkCmdBindDescriptorSets) X(vkCmdPushConstants) \
    X(vkCmdSetViewport) X(vkCmdSetScissor) X(vkCmdDraw)

#define HP_VK_DEVICE_OPTIONAL(X) \
    X(vkCreateSwapchainKHR) X(vkDestroySwapchainKHR) X(vkGetSwapchainImagesKHR) \
    X(vkAcquireNextImageKHR) X(vkQueuePresentKHR) \
    X(vkImportSemaphoreFdKHR) X(vkGetSemaphoreFdKHR) X(vkSetHdrMetadataEXT) \
    X(vkGetAndroidHardwareBufferPropertiesANDROID)

struct VkApi {
    PFN_vkGetInstanceProcAddr vkGetInstanceProcAddr;
#define X(n) PFN_##n n;
    HP_VK_GLOBAL(X) HP_VK_INSTANCE(X) HP_VK_INSTANCE_OPTIONAL(X)
    HP_VK_DEVICE(X) HP_VK_DEVICE_OPTIONAL(X)
#undef X
};

// Each returns the name of the first missing required function, or NULL.
const char *vk_load_global(VkApi *vk, PFN_vkGetInstanceProcAddr gipa);
const char *vk_load_instance(VkApi *vk, VkInstance instance);
const char *vk_load_device(VkApi *vk, VkDevice device);
