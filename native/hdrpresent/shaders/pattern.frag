#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

// Test cards, described in BT.2020 linear nits. Anything above 203 nits covers at most 10%
// of the target. Layout is in upright pixels.
layout(location = 0) out vec4 color;

vec2 P, S; // pixel, size

bool inside(vec2 centre, vec2 size) {
    vec2 d = P - (centre - floor(size * 0.5));
    return all(greaterThanEqual(d, vec2(0.0))) && all(lessThan(d, size));
}

// Two squares, 4% of the screen each: patch on the left, 203-nit white on the right.
vec3 patch_vs_white() {
    float a = floor(min(sqrt(0.04 * S.x * S.y), 0.4 * S.x));
    vec2 c = floor(S * 0.5), d = vec2(floor(a * 0.75), 0.0);
    if (inside(c - d, vec2(a))) return vec3(pc.tone.w);
    if (inside(c + d, vec2(a))) return vec3(203.0);
    return vec3(0.0);
}

// Nine touching squares. Where neighbours merge is where highlights stop.
vec3 luminance_steps() {
    const float nits[9] = float[](100.0, 203.0, 400.0, 600.0, 800.0, 1000.0, 2000.0, 4000.0, 10000.0);
    float a = floor(min(sqrt(0.011 * S.x * S.y), S.x / 10.0));
    float left = floor(S.x * 0.5) - floor(a * 4.5), top = floor((S.y - a) * 0.5);
    float i = floor((P.x - left) / a);
    if (i < 0.0 || i > 8.0 || P.y < top || P.y >= top + a) return vec3(0.0);
    return vec3(nits[int(i)]);
}

// Even steps of PQ signal from 80 to 203 nits, middle half of the height.
vec3 banding_ramp() {
    if (abs(P.y - S.y * 0.5) > S.y * 0.25) return vec3(0.0);
    vec3 a = nits_to_pq(vec3(80.0)), b = nits_to_pq(vec3(203.0));
    return pq_to_nits(mix(a, b, (P.x - 0.5) / (S.x - 1.0)));
}

// Three groups (red, green, blue). In each, left to right: BT.709, P3, BT.2020 at 100 nits.
vec3 primaries() {
    const vec3 swatch[9] = vec3[](
        vec3(0.627404, 0.069097, 0.016391), vec3(0.753833, 0.045744, -0.001210), vec3(1, 0, 0),
        vec3(0.329283, 0.919540, 0.088013), vec3(0.198597, 0.941777, 0.017602), vec3(0, 1, 0),
        vec3(0.043313, 0.011362, 0.895595), vec3(0.047570, 0.012479, 0.983609), vec3(0, 0, 1));
    float a = floor(min(S.x / 11.0, S.y * 0.5));
    float left = floor((S.x - 10.0 * a) * 0.5), top = floor((S.y - a) * 0.5);
    float x = P.x - left;
    if (x < 0.0 || P.y < top || P.y >= top + a) return vec3(0.0);
    // Groups start every 3.5 swatches: three swatches, then half a swatch of black.
    int group = int(x / (3.5 * a));
    int s = int((x - 3.5 * a * float(group)) / a);
    if (group > 2 || s > 2) return vec3(0.0);
    return max(swatch[group * 3 + s] * 100.0, 0.0);
}

vec3 near_black() {
    const float nits[4] = float[](0.005, 0.01, 0.1, 1.0);
    float a = floor(min(S.x / 6.0, S.y * 0.4));
    float left = floor(S.x * 0.5) - 2.0 * a, top = floor((S.y - a) * 0.5);
    float i = floor((P.x - left) / a);
    if (i < 0.0 || i > 3.0 || P.y < top || P.y >= top + a) return vec3(0.0);
    return vec3(nits[int(i)]);
}

// 3x5 letters, one bit per cell, top-left cell in bit 14.
const int GT = 0x7492, GL = 0x4927, GR = 0x6BAD, GB = 0x6BAE, GO = 0x7B6F, GP = 0x6BA4;

bool glyph(int bits, vec2 origin, float cell) {
    vec2 g = floor((P - origin) / cell);
    if (g.x < 0.0 || g.x > 2.0 || g.y < 0.0 || g.y > 4.0) return false;
    return ((bits >> (14 - int(g.y) * 3 - int(g.x))) & 1) == 1;
}

// Each corner has its own colour and a two-letter name; an arrow and TOP mark the top edge.
vec3 orientation() {
    float cell = floor(min(S.x, S.y) / 72.0);
    vec2 box = vec2(13.0, 11.0) * cell; // 2 cells of margin, 4 + 1 + 4 of letters and gaps
    bool right = P.x >= S.x * 0.5, bottom = P.y >= S.y * 0.5;
    vec2 o = vec2(right ? S.x - box.x : 0.0, bottom ? S.y - box.y : 0.0);
    vec2 d = P - o;
    if (all(greaterThanEqual(d, vec2(0.0))) && all(lessThan(d, box))) {
        vec2 t = o + vec2(3.0) * cell;
        if (glyph(bottom ? GB : GT, t, cell) || glyph(right ? GR : GL, t + vec2(4.0 * cell, 0.0), cell))
            return vec3(203.0);
        return bottom ? (right ? vec3(24, 24, 24) : vec3(6, 12, 60)) : (right ? vec3(6, 36, 8) : vec3(60, 6, 4));
    }
    float mid = floor(S.x * 0.5);
    vec2 a = vec2(abs(P.x - mid), P.y - 3.0 * cell);
    if (a.y >= 0.0 && a.y < 6.0 * cell && a.x < a.y) return vec3(100.0);
    if (a.y >= 6.0 * cell && a.y < 12.0 * cell && a.x < 2.0 * cell) return vec3(100.0);
    vec2 t = vec2(mid - 5.0 * cell - floor(cell * 0.5), 17.0 * cell);
    if (glyph(GT, t, cell) || glyph(GO, t + vec2(4.0 * cell, 0.0), cell) || glyph(GP, t + vec2(8.0 * cell, 0.0), cell))
        return vec3(100.0);
    return vec3(0.0);
}

void main() {
    P = logical_pixel();
    S = pc.logical.zw;
    vec3 nits = vec3(0.0);
    switch (pc.mode.y) {
    case 0: nits = patch_vs_white(); break;
    case 1: nits = luminance_steps(); break;
    case 2: nits = banding_ramp(); break;
    case 3: nits = primaries(); break;
    case 4: nits = near_black(); break;
    case 5: nits = orientation(); break;
    }
    color = vec4(output_from_nits(nits), 1.0);
}
