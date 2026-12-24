#include "internal.h"

bool transform_swaps_axes(VkSurfaceTransformFlagBitsKHR t) {
    return t == VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR || t == VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR;
}

// Vulkan's ROTATE_90 means "content is turned 90 degrees clockwise". An upright point (x, y)
// in a W x H picture then lands at (H - y, x). Below is the inverse, from target to upright.
bool transform_push(VkSurfaceTransformFlagBitsKHR t, uint32_t w, uint32_t h, Push *p) {
    const float fw = (float)w, fh = (float)h;
    float m[6] = {}; // x = m0*fx + m1*fy + m4,  y = m2*fx + m3*fy + m5
    switch (t) {
    case VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR: m[0] = 1, m[3] = 1; break;
    case VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR: m[1] = 1, m[2] = -1, m[5] = fw; break;
    case VK_SURFACE_TRANSFORM_ROTATE_180_BIT_KHR: m[0] = -1, m[3] = -1, m[4] = fw, m[5] = fh; break;
    case VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR: m[1] = -1, m[2] = 1, m[4] = fh; break;
    default: return false;
    }
    for (int i = 0; i < 4; i++) p->fc_to_logical[i] = m[i];
    const bool swap = transform_swaps_axes(t);
    p->logical[0] = m[4];
    p->logical[1] = m[5];
    p->logical[2] = swap ? fh : fw;
    p->logical[3] = swap ? fw : fh;
    return true;
}

void tone_push(const hp_config *c, Push *p) {
    const float white = c->sdr_white_nits, peak = c->peak_nits;
    p->mode[0] = c->output == HP_OUTPUT_SDR ? OUT_SDR
               : white == 203.0f && peak == 0.0f ? OUT_PQ_PASSTHROUGH
                                                 : OUT_PQ_PROCESSED;
    // The knee sits at half the peak, or at reference white if that is higher, so that
    // ordinary SDR-level content is left alone, but always leaves 10% of room to roll off in.
    float knee = peak * 0.5f;
    if (knee < white) knee = white;
    if (knee > peak * 0.9f) knee = peak * 0.9f;
    p->tone[0] = white / 203.0f;
    p->tone[1] = knee;
    p->tone[2] = peak;
}
