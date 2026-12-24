#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// Immutable YCbCr sampler: the driver returns nonlinear BT.2020 PQ RGB.
layout(set = 0, binding = 0) uniform sampler2D frame;
layout(location = 0) out vec4 color;

void main() {
    vec2 uv = pc.uv_rect.xy + logical_pixel() * pc.uv_rect.zw;
    vec3 e = textureLod(frame, clamp(uv, pc.uv_clamp.xy, pc.uv_clamp.zw), 0.0).rgb;
    color = vec4(output_from_pq(e), 1.0);
}
