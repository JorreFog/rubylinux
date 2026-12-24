// Shared by video.frag and pattern.frag. Colour space here is BT.2020 primaries.
// Constants and matrices: docs/research/04-apps-verification-safety.md, section 4.3.

// Must match `struct Push` in src/internal.h.
layout(push_constant) uniform Push {
    vec4 fc_to_logical; // 2x2, row major: gl_FragCoord -> upright (logical) pixels
    vec4 logical;       // offset.xy, size.zw
    vec4 uv_rect;       // video: offset.xy, scale.zw from logical pixels to texture coordinates
    vec4 uv_clamp;      // video: min.xy, max.zw
    vec4 tone;          // scale, knee nits, peak nits (0 = no roll-off), pattern parameter
    ivec4 mode;         // output mode, pattern
} pc;

const int OUT_PQ_PASSTHROUGH = 0; // signal is written as it arrived
const int OUT_PQ_PROCESSED = 1;   // linear light: scale, roll off, PQ again
const int OUT_SDR = 2;            // BT.709, 203 nits = full white, clipped above

const float M1 = 2610.0 / 16384.0;
const float M2 = 2523.0 / 4096.0 * 128.0;
const float C1 = 3424.0 / 4096.0;
const float C2 = 2413.0 / 4096.0 * 32.0;
const float C3 = 2392.0 / 4096.0 * 32.0;

vec3 pq_to_nits(vec3 e) {
    vec3 p = pow(clamp(e, 0.0, 1.0), vec3(1.0 / M2));
    return 10000.0 * pow(max(p - C1, 0.0) / (C2 - C3 * p), vec3(1.0 / M1));
}

vec3 nits_to_pq(vec3 nits) {
    vec3 y = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(M1));
    return pow((C1 + C2 * y) / (1.0 + C3 * y), vec3(M2));
}

// Column-major, so each line below is one input channel's contribution.
const mat3 BT2020_TO_BT709 = mat3(
     1.660491, -0.124550, -0.018151,
    -0.587641,  1.132900, -0.100579,
    -0.072850, -0.008349,  1.118730);

// Scale, then roll off. The brightest channel goes through the curve and the other two
// follow by the same ratio, so chromaticity (hue and saturation) does not move.
//   L <= knee: unchanged
//   L >  knee: knee + (peak - knee) * (1 - exp(-(L - knee) / (peak - knee)))
// Value and slope both match at the knee, the result never exceeds peak, never decreases.
vec3 process_nits(vec3 nits) {
    nits *= pc.tone.x;
    float knee = pc.tone.y, peak = pc.tone.z;
    float m = max(nits.r, max(nits.g, nits.b));
    if (peak > 0.0 && m > knee) {
        float span = peak - knee;
        nits *= (knee + span * (1.0 - exp(-(m - knee) / span))) / m;
    }
    return nits;
}

vec3 nits_to_sdr(vec3 nits) {
    vec3 c = clamp(BT2020_TO_BT709 * nits / 203.0, 0.0, 1.0);
    return mix(12.92 * c, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

vec3 output_from_nits(vec3 nits) {
    if (pc.mode.x == OUT_SDR) return nits_to_sdr(nits);
    if (pc.mode.x == OUT_PQ_PROCESSED) nits = process_nits(nits);
    return nits_to_pq(nits);
}

vec3 output_from_pq(vec3 e) {
    if (pc.mode.x == OUT_PQ_PASSTHROUGH) return e;
    return output_from_nits(pq_to_nits(e));
}

// The one place rotation happens. gl_FragCoord is x.5, so this is exact in float.
vec2 logical_pixel() {
    vec2 f = gl_FragCoord.xy;
    return pc.logical.xy + vec2(dot(pc.fc_to_logical.xy, f), dot(pc.fc_to_logical.zw, f));
}
