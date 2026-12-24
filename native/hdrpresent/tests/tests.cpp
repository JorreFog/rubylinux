// Drives the public API and looks at the pixels that were presented.
// Reference values: docs/research/04-apps-verification-safety.md, section 4.3.
#include "fake_android.h"
#include "hdrpresent.h"

#include <dirent.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <set>

static int g_checks, g_failures;
#define CHECK(ok, ...) do { g_checks++; if (!(ok)) { if (++g_failures <= 40) { \
    fprintf(stderr, "  FAIL %s:%d: ", __FILE_NAME__, __LINE__); fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); } } } while (0)
#define OK(call) do { hp_result r_ = (call); CHECK(r_ == HP_OK, "%s = %d: %s", #call, r_, hp_last_error()); } while (0)

// ---- independent reference maths, in double ----
static double pq(double nits) {
    const double m1 = 2610.0 / 16384, m2 = 78.84375, c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
    const double y = pow(nits / 10000, m1);
    return pow((c1 + c2 * y) / (1 + c3 * y), m2);
}
static double nits_of(double e) {
    const double m1 = 2610.0 / 16384, m2 = 78.84375, c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
    const double p = pow(e, 1 / m2);
    return 10000 * pow(fmax(p - c1, 0) / (c2 - c3 * p), 1 / m1);
}
static double g_worst; // largest shader error seen, in 10-bit codes
static int code(double nits) { return (int)lround(1023 * pq(nits)); }

struct Rgb {
    int r, g, b;
    bool operator==(const Rgb &o) const { return r == o.r && g == o.g && b == o.b; }
};
static Rgb split10(uint32_t p) { return {(int)(p & 1023), (int)(p >> 10 & 1023), (int)(p >> 20 & 1023)}; }
static Rgb split8(uint32_t p) { return {(int)(p & 255), (int)(p >> 8 & 255), (int)(p >> 16 & 255)}; }
static bool near(Rgb a, Rgb b, int d) { return abs(a.r - b.r) <= d && abs(a.g - b.g) <= d && abs(a.b - b.b) <= d; }
#define RGB(c) (c).r, (c).g, (c).b

static ANativeWindow window(uint32_t w, uint32_t h, VkSurfaceTransformFlagBitsKHR t = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR) {
    ANativeWindow x;
    x.width = w;
    x.height = h;
    x.transform = t;
    return x;
}
static hp_config config() { return {HP_OUTPUT_HDR10, 1, 1, 203, 0, 0, 0}; }

// What a viewer sees at upright position (x, y), derived separately from the shader: the image
// was turned clockwise by the window's transform, so look where that corner ended up.
static uint32_t seen(const ANativeWindow &w, uint32_t x, uint32_t y) {
    uint32_t px = x, py = y;
    if (w.last_create.preTransform == VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR) px = w.image_w - 1 - y, py = x;
    if (w.last_create.preTransform == VK_SURFACE_TRANSFORM_ROTATE_180_BIT_KHR) px = w.image_w - 1 - x, py = w.image_h - 1 - y;
    if (w.last_create.preTransform == VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR) px = y, py = w.image_h - 1 - x;
    return w.pixels.at(py * w.image_w + px);
}
static Rgb at(const ANativeWindow &w, uint32_t x, uint32_t y) { return split10(seen(w, x, y)); }

static int open_fds() {
    int n = 0;
    DIR *d = opendir("/proc/self/fd");
    while (readdir(d)) n++;
    closedir(d);
    return n;
}

static hp_renderer *start(ANativeWindow &w, const hp_config &c) {
    hp_renderer *r = nullptr;
    OK(hp_create(&w, &c, &r));
    if (!r) fprintf(stderr, "cannot go on: %s\n", hp_last_error()), exit(1);
    return r;
}
static void stop(ANativeWindow &w, hp_renderer *r) {
    hp_destroy(r);
    CHECK(w.refs == 1 && w.surfaces == 0 && w.swapchains == 0, "window not released: refs %d, surfaces %d, swapchains %d", w.refs, w.surfaces, w.swapchains);
}

// ---- tests ----

static void pq_codes_match_table() {
    const struct { float nits; int code; } table[] = {{0.1f, 64}, {1, 153}, {10, 307}, {80, 497}, {100, 520}, {203, 594}, {400, 668},
                                                      {600, 712}, {800, 744}, {1000, 769}, {4000, 923}, {10000, 1023}};
    ANativeWindow w = window(480, 270);
    hp_renderer *r = start(w, config());
    for (auto &t : table) {
        OK(hp_draw_pattern(r, HP_PATTERN_PATCH_VS_WHITE, t.nits));
        const Rgb patch = at(w, 190, 135), white = at(w, 290, 135);
        CHECK(patch == (Rgb{t.code, t.code, t.code}), "%g nits: got %d %d %d, want %d", t.nits, RGB(patch), t.code);
        g_worst = fmax(g_worst, fabs(w.exact[(135 * 480 + 190) * 4] - pq(t.nits)) * 1023);
        CHECK(white == (Rgb{594, 594, 594}), "white: got %d %d %d, want 594", RGB(white));
        CHECK(seen(w, 190, 135) >> 30 == 3, "alpha is not opaque");
        CHECK((at(w, 240, 135) == Rgb{0, 0, 0}) && (at(w, 0, 0) == Rgb{0, 0, 0}), "background is not true black");
    }
    stop(w, r);
}

// The real 10-bit format: channel order and scale. See native_target for the tolerance.
static void real_10bit_target() {
    ANativeWindow w = window(480, 270);
    w.native_target = true;
    hp_renderer *r = start(w, config());
    for (float nits : {1.f, 203.f, 1000.f, 10000.f}) {
        OK(hp_draw_pattern(r, HP_PATTERN_PATCH_VS_WHITE, nits));
        const int c = code(nits);
        CHECK(near(at(w, 190, 135), {c, c, c}, 1), "%g nits: got %d, want %d", nits, at(w, 190, 135).g, c);
    }
    OK(hp_draw_pattern(r, HP_PATTERN_PRIMARIES, 0));
    CHECK(near(at(w, 480 / 11 / 2 + 25, 135), {473, 278, 181}, 1), "channel order");
    stop(w, r);
}

static void patterns() {
    const uint32_t W = 480, H = 270;
    ANativeWindow w = window(W, H);
    hp_renderer *r = start(w, config());

    for (int p = HP_PATTERN_PATCH_VS_WHITE; p <= HP_PATTERN_ORIENTATION; p++) {
        OK(hp_draw_pattern(r, (hp_pattern)p, 10000));
        size_t bright = 0;
        for (uint32_t px : w.pixels) {
            const Rgb c = split10(px);
            if (c.r > 594 || c.g > 594 || c.b > 594) bright++;
        }
        CHECK(bright * 10 <= w.pixels.size(), "pattern %d: %zu of %zu pixels are above 203 nits", p, bright, w.pixels.size());
    }

    OK(hp_draw_pattern(r, HP_PATTERN_LUMINANCE_STEPS, 0));
    std::vector<int> steps;
    for (uint32_t x = 0; x < W; x++) {
        const int c = at(w, x, H / 2).g;
        if (c && (steps.empty() || steps.back() != c)) steps.push_back(c);
    }
    const std::vector<int> want = {520, 594, 668, 712, 744, 769, code(2000), 923, 1023};
    CHECK(steps == want, "luminance steps differ (%zu found)", steps.size());

    OK(hp_draw_pattern(r, HP_PATTERN_BANDING_RAMP, 0));
    std::set<int> codes;
    int last = 0;
    for (uint32_t x = 0; x < W; x++) {
        const Rgb c = at(w, x, H / 2);
        CHECK(c.r == c.g && c.g == c.b && c.g >= last && c.g <= last + (x ? 1 : 1023), "ramp at %u: %d %d %d after %d", x, RGB(c), last);
        codes.insert(last = c.g);
    }
    CHECK(codes.size() == 98 && *codes.begin() == 497 && *codes.rbegin() == 594, "ramp: %zu codes, %d to %d", codes.size(), *codes.begin(), *codes.rbegin());

    OK(hp_draw_pattern(r, HP_PATTERN_PRIMARIES, 0));
    const Rgb primaries[9] = {{473, 278, 181}, {491, 247, 0}, {520, 0, 0}, {411, 511, 296}, {365, 514, 185}, {0, 520, 0}, {243, 160, 508}, {250, 165, 518}, {0, 0, 520}};
    const uint32_t a = W / 11, left = (W - 10 * a) / 2;
    for (int i = 0; i < 9; i++) {
        const Rgb c = at(w, left + (uint32_t)((i % 3 + 0.5 + 3.5 * (i / 3)) * a), H / 2);
        CHECK(near(c, primaries[i], 1), "swatch %d: got %d %d %d, want %d %d %d", i, RGB(c), RGB(primaries[i]));
    }

    OK(hp_draw_pattern(r, HP_PATTERN_NEAR_BLACK, 0));
    const double dark[4] = {0.005, 0.01, 0.1, 1};
    for (int i = 0; i < 4; i++) {
        const Rgb c = at(w, W / 2 - 120 + i * 80 + 20, H / 2);
        CHECK(near(c, {code(dark[i]), code(dark[i]), code(dark[i])}, 0), "%g nits: got %d, want %d", dark[i], c.g, code(dark[i]));
    }
    stop(w, r);
}

static const VkSurfaceTransformFlagBitsKHR ROTATIONS[4] = {VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR, VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR,
                                                           VK_SURFACE_TRANSFORM_ROTATE_180_BIT_KHR, VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR};

static void rotation() {
    const uint32_t W = 480, H = 270;
    std::vector<uint32_t> upright_pattern, upright_video;
    AHardwareBuffer b(W, H + 2);
    for (uint32_t y = 0; y < b.height; y++)
        for (uint32_t x = 0; x < W; x++) b.y[y * W + x] = (uint16_t)(64 + (x * 3 + y * 7) % 877);
    // Upright corners, clockwise from top left.
    const Rgb corners[4] = {{code(60), code(6), code(4)}, {code(6), code(36), code(8)}, {code(24), code(24), code(24)}, {code(6), code(12), code(60)}};
    for (auto t : ROTATIONS) {
        const bool swap = t == VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR || t == VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR;
        ANativeWindow w = window(W, H, t);
        hp_renderer *r = start(w, config());
        OK(hp_draw_pattern(r, HP_PATTERN_ORIENTATION, 0));
        hp_status s;
        OK(hp_get_status(r, &s));
        CHECK(s.width == (swap ? H : W) && s.height == (swap ? W : H), "transform %d: image is %ux%u", t, s.width, s.height);
        CHECK(s.prerotated && s.transform == (uint32_t)t && w.last_create.preTransform == t, "transform %d not reported as pre-rotated", t);
        const Rgb c[4] = {at(w, 1, 1), at(w, W - 2, 1), at(w, W - 2, H - 2), at(w, 1, H - 2)};
        for (int i = 0; i < 4; i++) CHECK(near(c[i], corners[i], 1), "transform %d corner %d: %d %d %d", t, i, RGB(c[i]));
        // And in the raw image: turning clockwise moves the top left corner to the next corner.
        const uint32_t raw[4] = {w.pixels[w.image_w + 1], w.pixels[2 * w.image_w - 2], w.pixels[w.pixels.size() - w.image_w - 2], w.pixels[w.pixels.size() - 2 * w.image_w + 1]};
        const int turns = t == ROTATIONS[0] ? 0 : t == ROTATIONS[1] ? 1 : t == ROTATIONS[2] ? 2 : 3;
        CHECK(near(split10(raw[turns]), corners[0], 1), "transform %d: top-left marker is not at image corner %d", t, turns);

        auto compare = [&](std::vector<uint32_t> &ref, const char *what) {
            std::vector<uint32_t> up;
            for (uint32_t y = 0; y < H; y++)
                for (uint32_t x = 0; x < W; x++) up.push_back(seen(w, x, y));
            if (ref.empty()) ref = up;
            CHECK(up == ref, "transform %d: %s differs from the unrotated one", t, what);
        };
        compare(upright_pattern, "test card");
        OK(hp_draw_buffer(r, &b, -1, 0, 0, W, H, 0, 0, nullptr));
        compare(upright_video, "video");
        stop(w, r);
    }

    // Without pre-rotation the compositor turns the picture. The loader then answers
    // SUBOPTIMAL to every present, which must not cause a rebuild per frame.
    ANativeWindow w = window(W, H, VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR);
    hp_config c = config();
    c.prerotate = 0;
    hp_renderer *r = start(w, c);
    for (int i = 0; i < 5; i++) OK(hp_draw_pattern(r, HP_PATTERN_ORIENTATION, 0));
    hp_status s;
    OK(hp_get_status(r, &s));
    CHECK(!s.prerotated && s.width == W && s.height == H && w.last_create.preTransform == VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR, "should not be pre-rotated");
    CHECK(w.created == 1 && s.frames_presented == 5, "%d swapchains for %d frames", w.created, (int)s.frames_presented);
    CHECK(near(at(w, 1, 1), corners[0], 1), "unrotated card is not upright in the image");
    stop(w, r);
}

static void passthrough() {
    for (int external = 0; external < 2; external++) {
        for (int full = 0; full < 2; full++) {
            // Every luma code once, in neutral grey, 1:1.
            const uint32_t W = 64, H = 16;
            AHardwareBuffer b(W, H, external);
            for (uint32_t i = 0; i < W * H; i++) b.y[i] = (uint16_t)i;
            ANativeWindow w = window(W, H, VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR);
            hp_renderer *r = start(w, config());
            OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, full, 0, nullptr));
            double worst = 0;
            for (uint32_t i = 0; i < W * H; i++) {
                const double e = full ? i / 1023.0 : ((int)i - 64) / 876.0;
                const double want = 1023 * fmin(fmax(e, 0), 1);
                // Unrounded, because some codes land exactly between two 10-bit steps.
                // Image is turned clockwise: upright (x, y) is stored at (H - 1 - y, x).
                const float *got = &w.exact[4 * ((i % W) * H + H - 1 - i / W)];
                for (int c = 0; c < 3; c++) worst = fmax(worst, fabs(1023 * fmin(fmax(got[c], 0), 1) - want));
            }
            CHECK(worst < 0.05, "external %d, full range %d: off by up to %.3f codes", external, full, worst);
            CHECK(g_fake.last_ycbcr_model == VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020, "wrong YCbCr matrix");
            CHECK(g_fake.last_ycbcr_range == (full ? VK_SAMPLER_YCBCR_RANGE_ITU_FULL : VK_SAMPLER_YCBCR_RANGE_ITU_NARROW), "wrong range");
            stop(w, r);
        }
    }
    // Colour: flat blocks, checked against the BT.2020 matrix.
    AHardwareBuffer b(128, 64);
    srand(1);
    struct { int y, u, v; } blocks[4][8];
    for (int j = 0; j < 4; j++)
        for (int i = 0; i < 8; i++) {
            auto &k = blocks[j][i];
            k = {200 + rand() % 500, 400 + rand() % 225, 400 + rand() % 225};
            for (int y = 0; y < 16; y++)
                for (int x = 0; x < 16; x++) {
                    b.y[(j * 16 + y) * 128 + i * 16 + x] = (uint16_t)k.y;
                    const size_t c = ((j * 16 + y) / 2) * 128 + ((i * 16 + x) / 2) * 2;
                    b.uv[c] = (uint16_t)k.u, b.uv[c + 1] = (uint16_t)k.v;
                }
        }
    ANativeWindow w = window(128, 64);
    hp_renderer *r = start(w, config());
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr));
    for (int j = 0; j < 4; j++)
        for (int i = 0; i < 8; i++) {
            const double y = (blocks[j][i].y - 64) / 876.0, u = (blocks[j][i].u - 512) / 896.0, v = (blocks[j][i].v - 512) / 896.0;
            const double rr = y + 1.4746 * v, bb = y + 1.8814 * u, gg = (y - 0.2627 * rr - 0.0593 * bb) / 0.6780;
            auto q = [](double e) { return (int)lround(1023 * fmin(fmax(e, 0), 1)); };
            const Rgb got = at(w, (uint32_t)i * 16 + 8, (uint32_t)j * 16 + 8), want = {q(rr), q(gg), q(bb)};
            CHECK(near(got, want, 1), "block %d,%d: got %d %d %d, want %d %d %d", i, j, RGB(got), RGB(want));
        }
    stop(w, r);
}

// 1080 lines in a 1088-line buffer: the padding must not show, chroma included.
static void crop() {
    for (int cosited = 0; cosited < 2; cosited++)
        for (int side = 0; side < 2; side++) {
            const uint32_t W = 64, H = 48, PAD = 8;
            AHardwareBuffer b(W + PAD, H + PAD);
            b.cosited = cosited;
            const uint32_t x0 = side ? PAD : 0, y0 = side ? PAD : 0;
            for (uint32_t y = 0; y < b.height; y++)
                for (uint32_t x = 0; x < b.width; x++) {
                    const bool in = x >= x0 && x < x0 + W && y >= y0 && y < y0 + H;
                    b.y[y * b.width + x] = in ? 500 : 940;
                    if (x % 2 == 0 && y % 2 == 0) b.uv[y / 2 * b.width + x] = b.uv[y / 2 * b.width + x + 1] = in ? 512 : 900;
                }
            ANativeWindow w = window(W * 2, H * 2); // enlarged, so the filter is at work
            hp_renderer *r = start(w, config());
            OK(hp_draw_buffer(r, &b, -1, (int)x0, (int)y0, (int)(x0 + W), (int)(y0 + H), 0, 0, nullptr));
            const std::set<uint32_t> colours(w.pixels.begin(), w.pixels.end());
            CHECK(colours.size() == 1 && near(split10(*colours.begin()), {509, 509, 509}, 0), "cosited %d side %d: padding bleeds in (%zu colours)", cosited, side, colours.size());
            CHECK(hp_draw_buffer(r, &b, -1, 0, 0, 4000, 10, 0, 0, nullptr) == HP_ERR_INVALID, "oversized crop accepted");
            stop(w, r);
        }
}

static void white_scaling() {
    hp_config c = config();
    c.sdr_white_nits = 300;
    ANativeWindow w = window(480, 270);
    hp_renderer *r = start(w, c);
    for (float nits : {1.f, 100.f, 203.f, 1000.f, 4000.f}) {
        OK(hp_draw_pattern(r, HP_PATTERN_PATCH_VS_WHITE, nits));
        CHECK(abs(at(w, 190, 135).g - code(nits * 300 / 203)) <= 1, "%g nits scaled: got %d, want %d", nits, at(w, 190, 135).g, code(nits * 300 / 203));
        CHECK(at(w, 290, 135).g == code(300), "white landed on %d, want %d", at(w, 290, 135).g, code(300));
    }
    // Same through the video path, decoded and encoded again.
    AHardwareBuffer b(64, 32);
    for (uint32_t i = 0; i < b.y.size(); i++) b.y[i] = (uint16_t)(64 + i % 877);
    w.width = 64, w.height = 32;
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr));
    for (uint32_t i = 0; i < 877; i++) {
        const int want = code(fmin(10000, nits_of(i / 876.0) * 300 / 203));
        CHECK(abs(at(w, i % 64, i / 64).g - want) <= 1, "video code %u: got %d, want %d", 64 + i, at(w, i % 64, i / 64).g, want);
    }
    stop(w, r);
}

static void roll_off() {
    for (float peak : {400.f, 800.f, 1000.f})
        for (float white : {100.f, 203.f, 390.f}) {
            hp_config c = config();
            c.peak_nits = peak;
            c.sdr_white_nits = white;
            // All 877 luma codes at once.
            AHardwareBuffer b(64, 32);
            for (uint32_t i = 0; i < b.y.size(); i++) b.y[i] = (uint16_t)(64 + (i < 877 ? i : 876));
            ANativeWindow w = window(64, 32, VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR);
            hp_renderer *r = start(w, c);
            OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr));
            const double knee = fmin(fmax(peak / 2, white), peak * 0.9);
            int last = -1, distinct = 0;
            for (uint32_t i = 0; i < 877; i++) {
                const int got = at(w, i % 64, i / 64).g;
                const double in = nits_of(i / 876.0) * white / 203;
                CHECK(got >= last, "peak %g white %g: falls at code %u", peak, white, i);
                CHECK(got <= code(peak), "peak %g white %g: %d is above the peak", peak, white, got);
                if (in < knee) CHECK(abs(got - code(in)) <= 1, "peak %g white %g: code %u changed below the knee", peak, white, i);
                distinct += got != last;
                last = got;
            }
            CHECK(last >= code(peak) - 1, "peak %g white %g: brightest input reaches only %d of %d", peak, white, last, code(peak));
            CHECK(distinct > 300, "peak %g white %g: only %d codes left", peak, white, distinct);
            // Hue: ratios between channels survive the curve.
            for (uint32_t i = 0; i < b.y.size(); i++) b.y[i] = 700;
            for (size_t i = 0; i < b.uv.size(); i += 2) b.uv[i] = 470, b.uv[i + 1] = 560;
            AHardwareBuffer coloured = b;
            coloured.refs = 1;
            OK(hp_draw_buffer(r, &coloured, -1, 0, 0, 0, 0, 0, 0, nullptr));
            const Rgb o = at(w, 5, 5);
            OK(hp_set_config(r, &(const hp_config &)config()));
            OK(hp_draw_buffer(r, &coloured, -1, 0, 0, 0, 0, 0, 0, nullptr));
            const Rgb s = at(w, 5, 5);
            const double rg = nits_of(o.r / 1023.0) / nits_of(o.g / 1023.0), srg = nits_of(s.r / 1023.0) / nits_of(s.g / 1023.0);
            const double bg = nits_of(o.b / 1023.0) / nits_of(o.g / 1023.0), sbg = nits_of(s.b / 1023.0) / nits_of(s.g / 1023.0);
            CHECK(fabs(rg / srg - 1) < 0.03 && fabs(bg / sbg - 1) < 0.03, "hue moved: %.3f %.3f to %.3f %.3f", srg, sbg, rg, bg);
            stop(w, r);
        }
}

static void sdr_output() {
    hp_config c = config();
    c.output = HP_OUTPUT_SDR;
    ANativeWindow w = window(480, 270, VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR);
    w.ten_bit = false; // not needed for SDR
    hp_renderer *r = start(w, c);
    for (float nits : {50.f, 100.f, 203.f, 1000.f}) {
        OK(hp_draw_pattern(r, HP_PATTERN_PATCH_VS_WHITE, nits));
        const double l = fmin(nits / 203.0, 1);
        const int want = (int)lround(255 * (1.055 * pow(l, 1 / 2.4) - 0.055));
        const Rgb p = split8(seen(w, 190, 135)), white = split8(seen(w, 290, 135));
        CHECK(near(p, {want, want, want}, 1) && white == (Rgb{255, 255, 255}), "%g nits in SDR: %d, white %d", nits, p.g, white.g);
    }
    hp_status s;
    OK(hp_get_status(r, &s));
    CHECK(!s.ten_bit && s.dataspace != 163971072, "SDR output claims to be HDR");
    stop(w, r);
}

static void window_changes() {
    ANativeWindow w = window(480, 270, VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR);
    hp_renderer *r = start(w, config());
    hp_status s;
    auto draw = [&] { OK(hp_draw_pattern(r, HP_PATTERN_ORIENTATION, 0)); OK(hp_get_status(r, &s)); };
    const Rgb red = {code(60), code(6), code(4)};
    draw();
    CHECK(s.dataspace == 163971072 && s.ten_bit && !s.hdr10_listed, "status: data space %d, ten_bit %d", s.dataspace, s.ten_bit);

    w.transform = VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR; // device flipped: same size, no callback
    draw();
    CHECK(w.created == 2 && s.transform == 8 && near(at(w, 1, 1), red, 1), "flip not followed");
    w.width = 200, w.height = 112; // picture in picture
    draw();
    CHECK(w.created == 3 && s.width == 112 && s.height == 200 && near(at(w, 1, 1), red, 1), "resize not followed");
    CHECK(s.dataspace == 163971072, "HDR tag lost after a rebuild");

    const uint64_t before = s.frames_presented;
    w.acquire_timeouts = 1;
    draw();
    CHECK(s.frames_presented == before && strstr(hp_last_error(), "frame skipped") && w.created == 3, "a timeout should only skip the frame");
    draw();
    CHECK(s.frames_presented == before + 1, "no recovery after a timeout");
    w.acquire_out_of_date = 1;
    draw();
    CHECK(s.frames_presented == before + 2 && w.created == 4, "out of date on acquire");
    w.present_out_of_date = 1;
    draw();
    CHECK(s.frames_presented == before + 2 && w.created == 5, "out of date on present");
    draw();
    CHECK(s.frames_presented == before + 3, "no recovery after present");
    w.width = w.height = 0;
    draw();
    CHECK(s.frames_presented == before + 3 && s.width == 0, "a window without area should skip");
    w.width = 480, w.height = 270;
    draw();
    CHECK(s.frames_presented == before + 4 && s.width == 270, "window did not come back");
    CHECK(s.last_gpu_us > 0, "no GPU time");
    stop(w, r);
}

static void refusals() {
    hp_renderer *r = (hp_renderer *)1;
    hp_config c = config();
    auto refused = [&](ANativeWindow w, hp_result want, const char *what) {
        r = (hp_renderer *)1;
        const hp_result got = hp_create(&w, &c, &r);
        CHECK(got == want && !r && hp_last_error()[0], "%s: %d, renderer %p, \"%s\"", what, got, (void *)r, hp_last_error());
        CHECK(w.refs == 1 && !w.surfaces && !w.swapchains, "%s: window not released", what);
    };
    ANativeWindow w = window(480, 270);
    w.ten_bit = false;
    refused(w, HP_ERR_UNSUPPORTED, "no 10-bit format");
    w = window(480, 270);
    w.set_dataspace_error = -22;
    refused(w, HP_ERR_UNSUPPORTED, "data space refused");
    refused(window(0, 0), HP_ERR_INVALID, "no area");
    g_fake.buffer_extension = false;
    refused(window(480, 270), HP_ERR_UNSUPPORTED, "no hardware buffer import");
    g_fake.buffer_extension = true;
    c.sdr_white_nits = NAN;
    refused(window(480, 270), HP_ERR_INVALID, "NaN white");
    c = config();
    CHECK(hp_create(nullptr, &c, &r) == HP_ERR_INVALID && !r, "NULL window accepted");
    const int fds = open_fds();
    CHECK(hp_draw_buffer(nullptr, nullptr, fake_signalled_fd(), 0, 0, 0, 0, 0, 0, nullptr) == HP_ERR_INVALID, "NULL renderer accepted");
    CHECK(open_fds() == fds, "fence leaked on error");

    // A mirrored window is left to the compositor and reported as such.
    w = window(480, 270, VK_SURFACE_TRANSFORM_HORIZONTAL_MIRROR_BIT_KHR);
    r = start(w, c);
    OK(hp_draw_pattern(r, HP_PATTERN_ORIENTATION, 0));
    hp_status s;
    OK(hp_get_status(r, &s));
    CHECK(!s.prerotated, "claims to have undone a mirror");
    stop(w, r);

    // Android 14 and later list HDR10 themselves.
    w = window(480, 270);
    w.list_hdr10 = true;
    r = start(w, c);
    OK(hp_get_status(r, &s));
    CHECK(s.hdr10_listed && w.last_create.imageColorSpace == VK_COLOR_SPACE_HDR10_ST2084_EXT, "listed HDR10 not used");
    stop(w, r);
}

static void fences() {
    for (int mode = 0; mode < 3; mode++) { // 0: sync fds, 1: no extension, 2: export fails
        g_fake.sync_fd = mode != 1;
        g_fake.fail_export = mode == 2;
        ANativeWindow w = window(64, 32);
        AHardwareBuffer b(64, 32);
        hp_renderer *r = start(w, config());
        const int before = open_fds();
        for (int i = 0; i < 6; i++) {
            int release = 77;
            if (i == 3) w.acquire_timeouts = 1;
            OK(hp_draw_buffer(r, &b, i % 2 ? fake_signalled_fd() : -1, 0, 0, 0, 0, 0, 0, &release));
            CHECK((release >= 0) == (mode == 0 && i != 3), "mode %d frame %d: release fence %d", mode, i, release);
            if (release >= 0) close(release);
        }
        CHECK(open_fds() == before, "mode %d: %d file descriptors leaked", mode, open_fds() - before);
        hp_status s;
        OK(hp_get_status(r, &s));
        CHECK(s.frames_presented == 5, "mode %d: %d frames", mode, (int)s.frames_presented);
        stop(w, r);
        CHECK(b.refs == 1, "buffer still referenced");
    }
    g_fake.sync_fd = true;
    g_fake.fail_export = false;
}

static void buffer_cache() {
    ANativeWindow w = window(64, 32);
    hp_renderer *r = start(w, config());
    std::vector<AHardwareBuffer> pool(40, AHardwareBuffer(64, 32));
    g_fake.imports = 0;
    for (int i = 0; i < 60; i++) OK(hp_draw_buffer(r, &pool[(size_t)i % 6], -1, 0, 0, 0, 0, 0, 0, nullptr));
    CHECK(g_fake.imports == 6, "%d imports for 6 buffers", g_fake.imports);
    for (size_t i = 6; i < 40; i++) {
        for (uint16_t &y : pool[i].y) y = (uint16_t)(64 + i * 20);
        OK(hp_draw_buffer(r, &pool[i], -1, 0, 0, 0, 0, 0, 0, nullptr));
        CHECK(at(w, 9, 9).g == (int)lround(1023 * (i * 20) / 876.0), "stale picture from buffer %zu", i);
    }
    int held = 0;
    for (auto &b : pool) held += b.refs - 1;
    CHECK(held == 24, "%d buffers held", held);
    // The codec restarts with another size and format; range changes too.
    AHardwareBuffer other(96, 64, true);
    for (uint16_t &y : other.y) y = 940;
    OK(hp_draw_buffer(r, &other, -1, 0, 0, 0, 0, 0, 0, nullptr));
    CHECK(at(w, 9, 9).g == 1023, "limited range white is %d", at(w, 9, 9).g);
    OK(hp_draw_buffer(r, &other, -1, 0, 0, 0, 0, 1, 0, nullptr));
    CHECK(at(w, 9, 9).g == 940, "full range code is %d", at(w, 9, 9).g);
    for (int i = 0; i < 250; i++) OK(hp_draw_buffer(r, &other, -1, 0, 0, 0, 0, 1, 0, nullptr));
    held = 0;
    for (auto &b : pool) held += b.refs - 1;
    CHECK(held == 0, "%d old buffers still held after 250 frames", held);
    stop(w, r);
    CHECK(other.refs == 1, "buffer still referenced");
}

static void live_settings() {
    ANativeWindow w = window(64, 32);
    AHardwareBuffer b(64, 32);
    hp_config c = config();
    c.metadata_max_nits = 800, c.metadata_min_nits = 0.005f;
    hp_renderer *r = start(w, c);
    CHECK(w.metadata_calls == 1 && w.last_metadata.maxLuminance == 800, "metadata not sent");
    CHECK(w.last_metadata.maxContentLightLevel == 800 && w.last_metadata.maxFrameAverageLightLevel == 0, "default light levels");
    hp_status st;
    OK(hp_get_status(r, &st));
    CHECK(st.metadata_sent && st.display_timing && !st.frames_presented, "status before the first frame");
    CHECK(w.last_create.presentMode == VK_PRESENT_MODE_MAILBOX_KHR, "MAILBOX not used");
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 123456789, nullptr));
    CHECK(w.last_present_time == 123456789, "present time not passed on");
    c.sdr_white_nits = 250, c.peak_nits = 900, c.metadata_max_nits = 900;
    OK(hp_set_config(r, &c));
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr));
    CHECK(w.created == 1 && w.metadata_calls == 2, "changing nits rebuilt the swapchain");
    c.metadata_max_cll = 10000, c.metadata_max_fall = 211;
    OK(hp_set_config(r, &c));
    CHECK(w.created == 1 && w.metadata_calls == 3 && w.last_metadata.maxLuminance == 900 && w.last_metadata.maxContentLightLevel == 10000 &&
          w.last_metadata.maxFrameAverageLightLevel == 211, "light levels");
    hp_config bad = c;
    bad.peak_nits = -1;
    CHECK(hp_set_config(r, &bad) == HP_ERR_INVALID, "negative peak accepted");
    c.low_latency = 0;
    OK(hp_set_config(r, &c));
    CHECK(w.created == 2 && w.last_create.presentMode == VK_PRESENT_MODE_FIFO_KHR && w.metadata_calls == 4, "low latency off");
    c.output = HP_OUTPUT_SDR;
    OK(hp_set_config(r, &c));
    OK(hp_get_status(r, &st));
    CHECK(!st.metadata_sent, "SDR has no HDR metadata");
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr)); // pipelines follow the new format
    CHECK(split8(seen(w, 3, 3)) == (Rgb{0, 0, 0}), "SDR black");
    c.output = HP_OUTPUT_HDR10;
    OK(hp_set_config(r, &c));
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 0, nullptr));
    CHECK(w.dataspace == 163971072, "tag missing after going back to HDR");
    stop(w, r);
    w.metadata = false, g_fake.display_timing = false;
    r = start(w, c);
    OK(hp_draw_buffer(r, &b, -1, 0, 0, 0, 0, 0, 123, nullptr));
    OK(hp_get_status(r, &st));
    CHECK(!st.metadata_sent && !st.display_timing && !w.last_present_time, "missing extensions reported as present");
    w.metadata = g_fake.display_timing = true;
    stop(w, r);
}

int main() {
    const struct { const char *name; void (*run)(); } tests[] = {
        {"PQ codes match the reference table", pq_codes_match_table},
        {"real 10-bit render target", real_10bit_target},
        {"test cards: steps, ramp, primaries, near black, bright area", patterns},
        {"rotation: four transforms, and none", rotation},
        {"pass-through keeps every code", passthrough},
        {"crop keeps padding out", crop},
        {"white scaling", white_scaling},
        {"roll-off: monotonic, bounded, keeps hue", roll_off},
        {"SDR output", sdr_output},
        {"window changes and skipped frames", window_changes},
        {"refusals leave nothing behind", refusals},
        {"fences", fences},
        {"buffer cache", buffer_cache},
        {"settings while running", live_settings},
    };
    int failed = 0;
    for (auto &t : tests) {
        const int before = g_failures;
        timespec a, b;
        clock_gettime(CLOCK_MONOTONIC, &a);
        t.run();
        clock_gettime(CLOCK_MONOTONIC, &b);
        const bool ok = g_failures == before;
        failed += !ok;
        printf("%s  %-62s %5.2f s\n", ok ? "ok  " : "FAIL", t.name, (double)(b.tv_sec - a.tv_sec) + (double)(b.tv_nsec - a.tv_nsec) / 1e9);
        fflush(stdout);
    }
    printf("largest PQ error in the shader: %.4f of a 10-bit code\n", g_worst);
    CHECK(!g_fake.validation_errors, "%d Vulkan validation messages", g_fake.validation_errors);
    printf("%d checks, %d failed%s\n", g_checks, g_failures, getenv("HP_VALIDATION") ? " (validation layer on)" : "");
    return g_failures ? 1 : 0;
}
