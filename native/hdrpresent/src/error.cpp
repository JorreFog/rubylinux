#include "internal.h"

#include <stdarg.h>
#include <stdio.h>

static thread_local char g_error[256];

const char *hp_last_error(void) { return g_error; }
void clear_error() { g_error[0] = 0; }

hp_result fail(hp_result code, const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    vsnprintf(g_error, sizeof g_error, fmt, args);
    va_end(args);
    platform_log(code != HP_OK, g_error);
    return code;
}

hp_result fail_vk(VkResult result, const char *what) {
    hp_result code = HP_ERR_INTERNAL;
    if (result == VK_ERROR_DEVICE_LOST) code = HP_ERR_DEVICE_LOST;
    if (result == VK_ERROR_SURFACE_LOST_KHR || result == VK_ERROR_NATIVE_WINDOW_IN_USE_KHR) code = HP_ERR_SURFACE_LOST;
    if (result == VK_ERROR_EXTENSION_NOT_PRESENT || result == VK_ERROR_FEATURE_NOT_PRESENT ||
        result == VK_ERROR_FORMAT_NOT_SUPPORTED || result == VK_ERROR_INCOMPATIBLE_DRIVER)
        code = HP_ERR_UNSUPPORTED;
    return fail(code, "%s failed (VkResult %d)", what, (int)result);
}
