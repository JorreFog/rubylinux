#!/usr/bin/env python3
"""Make HDR Lab's video clips and thumbnails, then decode the clips and check them.

  tools/make_clips.py RENDER_CARD         make and check
  tools/make_clips.py RENDER_CARD --check only check the clips already in assets

RENDER_CARD is the host tool from native/hdrpresent (built by its tests/run.sh). It draws each
card with the library's own shader, so video and Vulkan paths show the same picture.
Needs numpy, ffmpeg with libx265, and lavapipe (set VK_ICD_FILENAMES if it isn't in /opt/lavapipe).
Encoding follows docs/research/04-apps-verification-safety.md, section 4.4.
"""
import json, os, subprocess, sys
from fractions import Fraction
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "app/src/main/assets")
THUMBS = os.path.join(ROOT, "app/src/main/res/drawable-nodpi")
CARDS = {"highlight": (0, 1000), "steps": (1, 0), "ramp": (2, 0), "colours": (3, 0), "black": (4, 0), "upright": (5, 0)}
SIZES = {"1080p": (1920, 1080), "2160p": (3840, 2160)}
LEVELS = {"1080p": ("4.1", 123), "2160p": ("5.1", 153)}  # as declared in the stream: level times 30
# MaxCLL and MaxFALL. The same numbers are in Card.java, for the Vulkan paths.
LIGHT = dict.fromkeys(CARDS, (1000, 100)) | {"steps": (10000, 210)}
FRAMES, FPS = 30, 30
KR, KG, KB = 0.2627, 0.6780, 0.0593
MASTER = "G(8500,39850)B(6550,2300)R(35400,14600)WP(15635,16450)L(10000000,50)"
os.environ.setdefault("VK_ICD_FILENAMES", "/opt/lavapipe/lvp_icd.json")


def render(tool, card, w, h):
    pattern, param = CARDS[card]
    raw = subprocess.run([tool, str(pattern), str(param), str(w), str(h)], check=True, stdout=subprocess.PIPE).stdout
    return np.clip(np.frombuffer(raw, np.float32).reshape(h, w, 3).astype(np.float64), 0, 1)


def to_yuv(rgb):
    """Nonlinear RGB to limited-range 10-bit 4:2:0 (BT.2020 non-constant luminance)."""
    y = rgb @ [KR, KG, KB]
    cb, cr = (rgb[..., 2] - y) / (2 * (1 - KB)), (rgb[..., 0] - y) / (2 * (1 - KR))
    half = lambda c: (c[0::2, 0::2] + c[1::2, 0::2] + c[0::2, 1::2] + c[1::2, 1::2]) / 4
    code = lambda v, scale, zero: np.rint(zero + scale * v).astype("<u2")
    return code(y, 876, 64), code(half(cb), 896, 512), code(half(cr), 896, 512)


def nits_of(rgb):
    """PQ signal to nits."""
    p = rgb ** (1 / 78.84375)
    return 10000 * (np.maximum(p - 0.8359375, 0) / (18.8515625 - 18.6875 * p)) ** (16384 / 2610)


def encode(planes, w, h, path, light, level):
    frame = b"".join(p.tobytes() for p in planes)
    # x265 refuses to name a level for lossless video (and then says 8.5), so ffmpeg writes it afterwards.
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-s", f"{w}x{h}", "-r", str(FPS),
         "-color_range", "tv", "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc", "-i", "-",
         "-c:v", "libx265", "-bsf:v", f"hevc_metadata=level={level}", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-movflags", "+faststart", "-fflags", "+bitexact",
         "-x265-params", "log-level=error:lossless=1:hdr10=1:repeat-headers=1:info=0:colorprim=bt2020:transfer=smpte2084:"
         f"colormatrix=bt2020nc:master-display={MASTER}:max-cll={light[0]},{light[1]}", path],
        input=frame * FRAMES, check=True)


def check(planes, w, h, path, light_levels, level_idc):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-"],
                         check=True, stdout=subprocess.PIPE).stdout
    frame = b"".join(p.tobytes() for p in planes)
    assert raw == frame * FRAMES, f"{path}: decoded codes differ from the card"
    probe = json.loads(subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v", "-show_streams", "-show_frames", "-read_intervals", "%+#1", "-of", "json", path],
        check=True, stdout=subprocess.PIPE).stdout)
    s, side = probe["streams"][0], probe["frames"][0]["side_data_list"]
    want = dict(codec_name="hevc", profile="Main 10", codec_tag_string="hvc1", width=w, height=h, level=level_idc, pix_fmt="yuv420p10le",
                color_range="tv", color_space="bt2020nc", color_transfer="smpte2084", color_primaries="bt2020")
    for k, v in want.items():
        assert s[k] == v, f"{path}: {k} is {s[k]}, not {v}"
    light = next(d for d in side if d["side_data_type"] == "Content light level metadata")
    master = next(d for d in side if d["side_data_type"] == "Mastering display metadata")
    assert (light["max_content"], light["max_average"]) == light_levels, path
    assert Fraction(master["max_luminance"]) == 1000 and Fraction(master["red_x"]) == Fraction("0.708"), path


def thumbnail(rgb, path):
    """A small SDR impression: enough to recognise the card by."""
    nits = nits_of(rgb) @ np.array([[1.660491, -0.124550, -0.018151], [-0.587641, 1.132900, -0.100579], [-0.072850, -0.008349, 1.118730]])
    v = np.clip((nits / 1200), 0, 1) ** (1 / 2.6)
    small = v[: h_even(v, 0), : h_even(v, 1)].reshape(180, v.shape[0] // 180, 320, v.shape[1] // 320, 3).mean((1, 3))
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "320x180", "-i", "-",
                    "-frames:v", "1", "-fflags", "+bitexact", path],
                   input=np.rint(small * 255).astype(np.uint8).tobytes(), check=True)


def h_even(v, axis):
    unit = (180, 320)[axis]
    return v.shape[axis] // unit * unit


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    tool, only_check = sys.argv[1], "--check" in sys.argv[2:]
    os.makedirs(ASSETS, exist_ok=True)
    os.makedirs(THUMBS, exist_ok=True)
    total = 0
    for card in CARDS:
        for size, (w, h) in SIZES.items():
            rgb = render(tool, card, w, h)
            planes = to_yuv(rgb)
            light, (level, level_idc) = LIGHT[card], LEVELS[size]
            average = nits_of(rgb).max(2).mean()
            assert average <= light[1] * 1.005, f"{card}: average is {average:.1f} nits, above the declared MaxFALL"
            print(f"    {card} {size}: average {average:.1f} nits")
            path = os.path.join(ASSETS, f"{card}_{size}.mp4")
            if not only_check:
                encode(planes, w, h, path, light, level)
                if size == "1080p":
                    thumbnail(rgb, os.path.join(THUMBS, f"card_{card}.png"))
            check(planes, w, h, path, light, level_idc)
            total += os.path.getsize(path)
            print(f"ok  {os.path.basename(path):22} {os.path.getsize(path):7} bytes, luma codes {planes[0].min()} to {planes[0].max()}")
    print(f"{total / 1024:.0f} KiB in total")


main()
