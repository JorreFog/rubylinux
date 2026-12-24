# 04: HDR consumers, verification, safety and packaging

> **Background as of 2026-12-24.** The [main README](../../README.md) wins where they differ.

Scope: what apps check, how to prove HDR works, and how to ship changes without damaging a device.
Targets: AYN Odin 2 Portal and AYN Thor, stock Android 13. The user owns both; neither is rooted.
Research date 2026-12-24. **Nothing here was run on either device.**

Tags: **CONFIRMED** = I read the source at the linked file. **REPORTED** = someone else's claim, not checked.
**INFERRED** = my deduction, reasoning given.

Source caveat: `source.android.com`, `android.googlesource.com` and `wiki.lineageos.org` are blocked in this
session. Android facts come from GitHub copies: `aosp-mirror/platform_frameworks_base` branch `android13-release`
[FB] and LineageOS `android_frameworks_native` / `_av` branch `lineage-20.0` (Android 13) [FN]/[FAV]. AYN's build is
Qualcomm-derived and may differ. "CONFIRMED" for Android means "in that source", not "on the device".

## 1. Bottom line

1. **There is a no-root experiment worth doing first.** Android 13's SurfaceFlinger (SF) has a per-display HDR-type
   override. The adb shell user requests the permission it needs. A small program run through `app_process` from adb
   should make stock Moonlight offer HDR, with SF tone-mapping PQ to SDR on the GPU. INFERRED from source, untested (section 3.1).
2. **That is correct tone mapping, not HDR.** It cannot raise panel brightness or switch the panel to a PQ mode.
3. **AOSP's built-in result will look dim:** 203-nit white lands at sRGB code 171 of 255. A client-side tone mapper
   with an adjustable white level can do better (section 3.3).
4. **Mainline Moonlight, Artemis, Sunshine and Apollo never tell the host the client's peak luminance.** Apollo's virtual
   display declares about 3805 nits, so games will grade for a display that does not exist (section 2.3).
5. **A falsely advertised HDR10 is worse than none.** If the hardware composer (HWC) claims HDR10, SF stops tone-mapping
   and the panel may show raw PQ: grey, flat and dim (section 2.5).
6. **No single test settles it.** Compare a pre-turned picture with ordinary landscape, and run HDR check. Correction: this
   page first made a 1000-nit patch beside SDR white the deciding test. Real HDR can tie with SDR-layer white, and tone-mapped
   SDR still shows 1000 nits brighter than 203 nits, so neither patch decides alone.

## 2. What consumers check and request

### 2.1 Moonlight Android and Artemis

[ML] = moonlight-android `4a73faff`; [AR] = Artemis `c5cf27f4`.

| Step | Behaviour | Tag |
|---|---|---|
| Display gate | `display.getHdrCapabilities()` must contain `HDR_TYPE_HDR10` (2), else toast "Display does not support HDR10" and SDR. No luminance, colour-mode or wide-gamut check. | CONFIRMED [ML Game.java] |
| Settings gate | The "Enable HDR" checkbox is **removed** when HDR10 is not listed; the preference defaults to off. | CONFIRMED [ML StreamSettings.java], same in [AR] |
| Decoder gate | Needs `HEVCProfileMain10HDR10` or `AV1ProfileMain10HDR10`; 10-bit formats are only offered if the display gate passed. | CONFIRMED [ML MediaCodecDecoderRenderer.java] |
| Host gate | `serverCodecModeSupport & 0x20200` must be non-zero. | CONFIRMED [ML NvConnection.java] |
| Output | MediaCodec renders straight to a `SurfaceView`. No `setColorMode`, no `setFormat`, no explicit dataspace. | CONFIRMED (no such calls found) |
| Colour keys | For 10-bit streams it deliberately sets no transfer/standard keys, so the decoder reads them from the bitstream. | CONFIRMED |
| Static metadata | 25-byte `KEY_HDR_STATIC_INFO`: type byte 0, then little-endian u16 RGB primaries, white, max/min mastering luminance, MaxCLL, MaxFALL, copied from the host message. A change restarts the codec. | CONFIRMED |

Artemis differs in one way: if the stream's display id is not `DEFAULT_DISPLAY`, it skips the HDR capability check
("Enforce HDR on unsupported hardware can still enable 10bit streaming"). CONFIRMED [AR Game.java]. The settings checkbox
is still removed when the settings screen's display lacks HDR10, so this path may be unreachable from the UI.
The Thor's second screen might count as non-default. INFERRED.

`moonlight-vplus` `e0f4c7df` (GPL-3) also gates on `getHdrCapabilities()`, but adds an explicit BT2020 PQ/HLG dataspace via
`ANativeWindow_setBuffersDataSpace`, `COLOR_MODE_HDR`, an optional full-brightness override, and fallback metadata of
1000/0.001 nits, MaxCLL 1000, MaxFALL 400. CONFIRMED [VP].

### 2.2 Other consumers

| App | Finding | Tag |
|---|---|---|
| Media3/ExoPlayer `c2ad13e8` | The renderer checks display HDR types **only for Dolby Vision**. HDR10 plays regardless, and the platform handles output. | CONFIRMED [M3 MediaCodecVideoRenderer.java] |
| Media3 effects/transformer | Has an OpenGL PQ to SDR path (500-nit SDR peak, assumes 1000-nit mastering), and a MediaCodec path using `KEY_COLOR_TRANSFER_REQUEST`. | CONFIRMED |
| Dolphin | HDR option wants `R16G16B16A16_SFLOAT` + `EXTENDED_SRGB_LINEAR`; otherwise falls back to 10-bit or 8-bit SDR. | CONFIRMED [DOL] |
| Android 13 Vulkan loader | Lists scRGB formats only if wide colour is supported. **Never lists `HDR10_ST2084`.** | CONFIRMED [FN vulkan/libvulkan/swapchain.cpp] |
| RetroArch | Vulkan HDR code sits behind `VULKAN_HDR_SWAPCHAIN`. I found no definition in its Android.mk, Makefile.common or griffin.c. A search snippet reports an HDR option appearing in Android 1.20. | Code CONFIRMED; Android availability **unresolved** |
| PPSSPP | `VulkanContext.cpp` names HDR colour spaces only in a string table; no HDR selection there. | CONFIRMED for that file only |
| Kodi | Has HDR capability plumbing and passes static metadata to MediaCodec. Exact gate not read. | Partial |

Consequence: enabling only the HDR10 type does nothing for Vulkan emulators. They also need wide colour
(`ro.surface_flinger.has_wide_color_display` and matching HWC colour modes). INFERRED.

### 2.3 Host path: Sunshine and Apollo with an RTX 4080 Super

- **Client luminance reaching the host: none.** Moonlight and Artemis send the literal
  `clientHdrCapDisplayData=0x0x0x0x0x0x0x0x0x0x0`. No `clientHdrCap*` name appears in Sunshine or Apollo source.
  CONFIRMED [ML NvHTTP.java], [AR NvHTTP.java], [SUN], [AP].
- The host reads only `hdrMode` and `dynamicRangeMode`. HDR encoding needs the client request **and** the captured display in
  HDR mode; otherwise the stream is 10-bit SDR. CONFIRMED [AP video_colorspace.cpp].
- Metadata sent to the client describes the **host display** (DXGI min/max/full-frame luminance), with BT.2020 primaries
  hard-coded and MaxCLL/MaxFALL = 0. CONFIRMED [SUN, AP display_base.cpp].
- Windows capture is scRGB FP16 (1.0 = 80 nits), converted 709 to 2020, then PQ. NVENC gets 10-bit depth and BT.2020/ST 2084
  signalling. I found no mastering-metadata SEI in the NVENC path; it travels on the control channel. CONFIRMED [SUN, AP].
- **Apollo's virtual display (SudoVDA)** has a fixed EDID with HDR block `e6 06 0f 01 c8 c8 00`. Code 0xC8 = 200, and CTA-861
  defines max luminance as 50 x 2^(code/32) = **3805 nits**, for both peak and frame-average. Bytes CONFIRMED [SV edid.h];
  formula from CTA-861 knowledge, not opened. That Windows/DXGI passes this on unchanged is INFERRED.

**Making the host aim at the right peak, no root:**

1. Run Microsoft's Windows HDR Calibration app on the virtual display, or set in-game peak brightness by hand. INFERRED.
2. Use `moonlight-vplus` with `foundation-sunshine` `8da550c7`. The client adds `&minBrightness=&maxBrightness=&maxAverageBrightness=`
   to the launch URL and has a manual peak override clamped to 300-4000. The host parses them, falls back to 1000/0.001/1000, and
   can apply them to its virtual display. CONFIRMED [VP HdrBrightness.kt], [FS nvhttp.cpp, vdd_utils.cpp]. Not security-reviewed.

### 2.4 How Android 13 decides what to do with a PQ layer

All CONFIRMED in [FN] SurfaceFlinger / CompositionEngine / libtonemap:

- `Display.getHdrCapabilities()` comes from SF. The types are the HWC's, **or the override list if non-empty**.
- If the display has wide colour but HWC lacks HDR10/HLG, SF adds them itself and composites on the GPU.
  So a stock device that lists no HDR types probably has wide colour off too (INFERRED).
- If HWC does not support HDR10, a PQ layer is forced to `CLIENT` (GPU) composition. With colour management on,
  RenderEngine tone-maps PQ to SDR.
- The Android 13 curve: identity up to 65% of display max, then a knee up to a fixed 4000-nit input peak, driven by max(R,G,B).
  It **ignores the stream's metadata**. If HWC reports no max luminance, SF assumes 500 nits.

### 2.5 What a false HDR10 claim does

| Situation | Result | Tag |
|---|---|---|
| A. Types overridden in SF only; HWC does not claim HDR10 | GPU tone mapping to SDR. Colours broadly right, dim. | INFERRED from the code above |
| B. Same, but `Device uses color management: 0` | No tone mapping. Washed out. | INFERRED |
| C. HWC claims HDR10, no `BT2100_PQ` colour mode | Layer goes to HWC; the vendor display pipeline must tone-map. Quality unknown. | INFERRED |
| D. HWC claims HDR10 and `BT2100_PQ`, panel stays in gamma mode | Raw PQ shown as gamma: 203 nits at about 30% of peak, 1000 nits at about 53%, 0.1 nit black lifted to 0.2%. Grey and flat. | INFERRED, arithmetic in section 4.3 |
| E. As D, panel really switched to PQ/HDR | Real HDR. | - |

Apps cannot tell these apart. Moonlight behaves identically in A to E.

## 3. The no-root route

### 3.1 Candidate 1: override HDR types from adb (try first)

Evidence, all CONFIRMED in source:

- `SurfaceControl.overrideHdrTypes(IBinder, int[])` is a `@TestApi` in Android 13 [FB SurfaceControl.java].
- SF requires `ACCESS_SURFACE_FLINGER` (signature level) for `OVERRIDE_HDR_TYPES` [FN SurfaceFlinger.cpp, FB core manifest].
- `com.android.shell` **requests that permission** [FB packages/Shell/AndroidManifest.xml].
- SF stores the override per display, then sends a hotplug event so the framework re-reads capabilities.
- scrcpy already calls hidden `SurfaceControl` methods from an adb-launched process, including `getInternalDisplayToken()` and
  `getPhysicalDisplayIds()/Token()`, which exist on Android 13 [SC].

A web-search summary said shell "typically lacks" this permission. It cited no source, and the Shell manifest contradicts it.
Check on the device before writing any code:

```
adb shell dumpsys package com.android.shell | grep ACCESS_SURFACE_FLINGER
```

Good: a line with `granted=true`.

Method: a small dex run with `CLASSPATH=... app_process / Main` that gets each display token and calls
`overrideHdrTypes(token, new int[]{2})`. An empty array restores the original list.

- **Lifetime:** held in SF memory, so gone on reboot or SF restart. INFERRED. It needs re-running each boot from a PC, or on-device
  through something like Shizuku (suggestion, not tested).
- **Risk:** low and reversible. It writes nothing to storage. INFERRED.
- **Watch for:** AOSP treats any PQ layer as "HDR present". If AYN configured `highBrightnessMode`, this may raise panel
  brightness (section 6). Check `mHbmMode` during the test.
- **Side effect:** HDR video in other apps may also change path.

### 3.2 Candidate 2: patched Moonlight client

Skip the display gate and either (a) let SF tone-map, as in 3.1, or (b) tone-map in the client. Works without adb and survives
reboots. All the clients read here are GPL-3, so distributed builds must ship source.

For (b), Media3's shader is a working model: sample 10-bit YUV through `GL_EXT_YUV_target` (`__samplerExternal2DY2YEXT`), apply the
PQ EOTF, tone-map, convert 2020 to 709, output sRGB. CONFIRMED [M3 `fragment_shader_transformation_external_yuv_es3.glsl`, Apache-2.0].
Three things to change: it assumes 1000-nit mastering, normalises to 500 nits, and uses the green channel as "nits".
Device support for `GL_EXT_YUV_target` with P010 is unknown. This path adds a GPU pass and probably some latency; not measured.

`KEY_COLOR_TRANSFER_REQUEST` = `COLOR_TRANSFER_SDR_VIDEO` (API 31) asks the decoder to tone-map. After `configure()`, the input format
holds the same value if supported, or 0 if not. CONFIRMED [FB MediaFormat.java]. It is a one-line probe; Qualcomm support is unknown.

### 3.3 What it can and cannot deliver

| | SDR stream today | No-root tone-mapped PQ | Real panel HDR |
|---|---|---|---|
| Works unrooted | yes | likely | possibly: stock is reported to offer HDR10, and one app got it out pre-turned ([01](01-devices.md), [02](02-android-hdr-stack.md)) |
| Highlight detail | clipped or graded by the host | kept, compressed | kept |
| Highlights brighter than SDR white | no | **no** | yes |
| Peak brightness gain | no | **no**, unless HBM is triggered separately | yes |
| Colours beyond sRGB | no | only with wide colour, or a P3 output path | yes |
| Less banding | 8-bit | 10-bit decode, but output is likely 8-bit | 10-bit if the link is 10-bit |
| Black level | OLED black | OLED black | OLED black |

**Honest comparison:** a well-made SDR stream from the PC can look as good as this. The host can tone-map before encoding, or the
game can run in SDR. The no-root route helps when a game's HDR grade is better, or when the user wants one HDR setup on the host.
It should be described as "HDR-to-SDR tone mapping", never as "HDR enabled".

Computed output (fraction of panel peak):

| Input nits | AOSP 13 curve, 500 nit | BT.2390, 1000 to 300 | BT.2390, 1000 to 203 |
|---:|---:|---:|---:|
| 10 | 0.020 | 0.033 | 0.049 |
| 100 | 0.200 | 0.333 | 0.489 |
| 203 | 0.406 (sRGB 171) | 0.659 | 0.783 |
| 500 | 0.732 | 0.965 | 0.980 |
| 1000 | 0.866 | 1.000 | 1.000 |
| 4000 | 1.000 | 1.000 | 1.000 |

Recommendation: a BT.2390-style curve, user "paper white" of 203-300 nits, default source peak 1000, manual override. Do not trust
host metadata for the peak: Apollo is expected to send about 3805. The BT.2390 formula is from knowledge; check it against the ITU text.

## 4. Verification

### 4.1 From plain `adb shell` (no root)

SF accepts dump requests from the shell uid, and Shell holds `DUMP`. CONFIRMED [FN, FB]. Capture each **before**, and
**during** full-screen PQ playback.

| Command | Look for | Good | Bad or not real |
|---|---|---|---|
| `dumpsys display \| grep -i hdrCapabilities` | `HdrCapabilities{mSupportedHdrTypes=[...], mMaxLuminance=..., mMaxAverageLuminance=..., mMinLuminance=...}` | contains 2, plausible luminance | `[]`; or 2 with exactly 500.0/500.0/0.0, the SF defaults |
| `dumpsys SurfaceFlinger --wide-color` | `Device has wide color built-in display: N`, `Device uses color management: N`, `DisplayColorSetting:`, mode list, `Current color mode:` | list includes `ColorMode::BT2100_PQ` and it is **current** during playback | only `NATIVE`/`SRGB` |
| `dumpsys SurfaceFlinger --comp-displays` | `HWC Support: wideColorGamut= hdr10plus= hdr10= hlg= dv= metadata=` | `hdr10=true` | `hdr10=false` while apps see HDR10 = override only |
| same | `colorMode= ... dataspace= ...`, `usesClientComposition=`, `displayBrightnessNits= sdrWhitePointNits=` | PQ colour mode; device composition | `usesClientComposition=true` = GPU tone mapping |
| same, video layer | `dataspace=`, `hwc: ... composition=` | BT2020 PQ, `DEVICE` | BT2020 PQ with `CLIENT` = tone-mapped |
| `dumpsys SurfaceFlinger` | layer table with "Comp Type" | video layer DEVICE | CLIENT |
| `dumpsys display \| grep -A35 HighBrightnessModeController` | `mHbmMode=`, `mIsHdrLayerPresent=`, `mHbmData=`, `remainingTime=` | HDR mode while playing | `mHbmData=null` = HBM not configured |
| `dumpsys media.player` | under `Media type 'video/hevc'` / `'video/av01'` | Main10 HDR10 profile | absent |
| `dumpsys thermalservice` | `Thermal Status:`, `Current temperatures from HAL:` | 0 | rising during patches |
| `cmd display get-user-disabled-hdr-types` | disabled list | empty | 2 listed |
| `logcat` | Moonlight: `Display HDR mode: enabled`, `Configuring with format:`, `Input format:` | color-transfer 6, standard 6 | toast "Display does not support HDR10" |
| `getprop \| grep -iE 'surface_flinger\|hdr\|color'` | wide-colour and colour-management flags | - | - |

- `hdr10=true` and even `Current color mode: BT2100_PQ` prove only that **software** believes it. Neither proves the panel changed.
- Numeric values: `BT2020_PQ` = 163971072 (0x09C60000); `BT2020_ITU_PQ` = 298188800 (0x11C60000). CONFIRMED [FN data_space.h].
- Exact enum text for dataspace and composition varies with the build; match on the number. INFERRED.
- Screenshots are not evidence: SF renders its own copy for capture. Use a camera with locked exposure.
- On the Thor, record which display id is which panel.

### 4.2 Needs root (or a custom kernel)

| Evidence | Why | Tag |
|---|---|---|
| `dmesg` / kernel log around the HDR switch | shows whether the display driver sent anything | INFERRED; path names belong to docs 02/03 |
| debugfs DRM state (`/sys/kernel/debug/dri/0/state`) | connector HDR property, plane format, bits per component | INFERRED; may be absent on user builds even with root |
| live device tree `/proc/device-tree` | whether the panel node has HDR properties and an HDR command set | INFERRED; shell access may be blocked by SELinux |
| backlight sysfs | level before and during HDR | INFERRED |
| read-back of panel registers | the only software proof of panel state | INFERRED; driver-dependent |

Try the read-only ones unrooted first and record "Permission denied" as a result.

### 4.3 ST 2084 and BT.2020 reference

Constants, matching AOSP libtonemap, Media3 and Sunshine (all CONFIRMED):

```
m1 = 2610/16384 = 0.1593017578125     m2 = 2523/4096*128 = 78.84375
c1 = 3424/4096  = 0.8359375           c2 = 2413/4096*32 = 18.8515625
c3 = 2392/4096*32 = 18.6875           (c1 = c3 - c2 + 1)

EOTF:  p = E^(1/m2);  L = 10000 * (max(p - c1, 0) / (c2 - c3*p))^(1/m1)
Inverse: y = (L/10000)^m1;  E = ((c1 + c2*y) / (1 + c3*y))^m2
Limited range 10-bit: Y = 64 + 876*E    8-bit: Y = 16 + 219*E
```

Computed by me; the round trip matches at 0.1, 100, 1000 and 10000 nits:

| Nits | PQ signal | 10-bit full | 10-bit limited | 8-bit full |
|---:|---:|---:|---:|---:|
| 0.1 | 0.0623 | 64 | 119 | 16 |
| 1 | 0.1499 | 153 | 195 | 38 |
| 10 | 0.2997 | 307 | 327 | 76 |
| 80 | 0.4859 | 497 | 490 | 124 |
| 100 | 0.5081 | 520 | 509 | 130 |
| 203 | 0.5807 | 594 | 573 | 148 |
| 400 | 0.6526 | 668 | 636 | 166 |
| 600 | 0.6963 | 712 | 674 | 178 |
| 800 | 0.7275 | 744 | 701 | 186 |
| 1000 | 0.7518 | 769 | 723 | 192 |
| 4000 | 0.9026 | 923 | 855 | 230 |
| 10000 | 1.0000 | 1023 | 940 | 255 |

One code step at 100 nits is 0.98% of luminance in 10-bit and 3.98% in 8-bit. That is why 8-bit PQ bands.

Raw PQ wrongly shown through gamma 2.2, as a fraction of peak: 0.1 nit 0.0022, 100 nits 0.225, 203 nits 0.303, 1000 nits 0.534,
4000 nits 0.798, 10000 nits 1.0.

Primaries: BT.709 (.640,.330)(.300,.600)(.150,.060); P3 (.680,.320)(.265,.690)(.150,.060); BT.2020 (.708,.292)(.170,.797)(.131,.046);
D65 white (.3127,.3290). Linear-light matrices, computed from those:

```
709 -> 2020   0.627404  0.329283  0.043313
              0.069097  0.919540  0.011362
              0.016391  0.088013  0.895595
2020 -> 709   1.660491 -0.587641 -0.072850
             -0.124550  1.132900 -0.008349
             -0.018151 -0.100579  1.118730
2020 -> P3    1.343578 -0.282180 -0.061399
             -0.065297  1.075788 -0.010490
              0.002822 -0.019598  1.016777
```

Sunshine's 709 to 2020 matrix agrees to within about 2e-5 (CONFIRMED).

100-nit primary patches, 10-bit full-range PQ (R,G,B) in BT.2020:

| Patch | Red | Green | Blue |
|---|---|---|---|
| BT.709 | 473,278,181 | 411,511,296 | 243,160,508 |
| P3 | 491,247,0 (blue clipped, slightly negative) | 365,514,185 | 250,165,518 |
| BT.2020 | 520,0,0 | 0,520,0 | 0,0,520 |

### 4.4 Patterns, and how to read them

| Pattern | Real HDR | Tone-mapped SDR | Raw PQ on a gamma panel |
|---|---|---|---|
| 1000-nit PQ patch beside SDR-layer white (255), slider at 50% | patch brighter, **or a tie** if Android cannot dim the SDR layer | patch no brighter | patch dimmer |
| 1000-nit beside 203-nit white, same PQ picture, slider high | clearly brighter | **also brighter** (about 0.87 against 0.41 of peak) | brighter, grey |
| Steps 400/600/800/1000/2000/4000/10000 nits | merge above the panel's peak | all compressed; 4000 = 10000 | **all distinct up to 10000** |
| 203-nit patch | steady and comfortable | dim (about 40% of white, AOSP) | about 30% of peak, grey |
| Near-black 0.005/0.01/0.1/1 nit | black stays black | similar | blacks lifted |
| 10% window then full screen, same code | full screen may dim (panel power limiting) | little change | little change |
| 709 vs P3 vs 2020 red and green side by side | 709 and P3 differ | identical if output is sRGB | all desaturated |
| Neutral ramp, limited Y 490 to 573, 1920 px wide | 84 fine steps, hard to see | often about 24 visible bands | as output bit depth |

Neither patch row is a go/no-go test (corrected). Compare paths, and check the software state with HDR check. For numbers, use a phone camera with locked exposure and ISO, or better a colorimeter.
Dithering can hide an 8-bit step, so a smooth ramp does not prove a 10-bit panel link; visible bands do prove a loss somewhere.

**Generating files.** Tested here with ffmpeg 6.1.1 and libx265. Input is raw `yuv420p10le`; the result probed as Main 10,
bt2020nc/smpte2084, correct metadata, and all 84 luma codes survived. Not tested on a device decoder.

```
ffmpeg -f rawvideo -pix_fmt yuv420p10le -s 1920x1080 -r 30 -color_range tv -color_primaries bt2020 \
 -color_trc smpte2084 -colorspace bt2020nc -i - -c:v libx265 -pix_fmt yuv420p10le -tag:v hvc1 -x265-params \
"lossless=1:hdr10=1:repeat-headers=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(8500,39850)B(6550,2300)R(35400,14600)WP(15635,16450)L(10000000,1):max-cll=1000,400" ramp10.mp4
```

Play with a Media3-based player, since it does not gate HDR10 on the display. That also allows testing with **no** override at all.
SDR white from a floating window or player UI is for information only; a tie with it is not a failure.

## 5. Packaging

### 5.1 Magisk and KernelSU modules

CONFIRMED from their docs: [MG] Magisk `abfc6936`, [KS] KernelSU `a142d896`.

| Item | Rule |
|---|---|
| `module.prop` | `id` (`^[a-zA-Z][a-zA-Z0-9._-]+$`), `name`, `version`, `versionCode` (integer), `author`, `description`, optional `updateJson`. LF line endings. |
| `customize.sh` | **Sourced**, not executed. Use `abort`, never `exit`. Has `MODPATH`, `ARCH`, `API`, `BOOTMODE`, `ui_print`, `set_perm`. |
| `system/` | Overlay. Vendor files go in `system/vendor/...`. **KernelSU mounts it only if a metamodule such as `meta-overlayfs` is installed.** |
| `system.prop`, `sepolicy.rule` | Same on both. |
| `post-fs-data.sh` | **Blocks boot**, up to 40 s total, scripts capped at 35 s. `setprop` here deadlocks; use `resetprop -n`. |
| `service.sh` | Non-blocking; preferred. Wait with `resetprop -w sys.boot_completed 0`. |
| `action.sh` | User-tapped button; suits "capture diagnostics" and "restore". |
| `uninstall.sh` | Runs on removal. |
| Detection | `KSU=true` on KernelSU. It reports `MAGISK_VER_CODE` 25200, so do not test that. |
| `.replace` files | Magisk only. Use `REPLACE`/`REMOVE` in `customize.sh` for both. |

Bootloop safeguards:

- Current Magisk: after two failed boots in a row it enters Safe Mode and disables all modules. This is in the current docs; older
  versions may lack it. Manual: `adb shell magisk --remove-modules`, or volume-down early in boot.
- KernelSU: press volume-down more than three times after the first boot screen.
- **None of this helps with a bad dtbo.** Safe modes disable modules, not flashed partitions.
- Our own guard: write a "pending" flag in `post-fs-data.sh`, clear it in `service.sh` after boot completes, and if it is still set
  at next boot, create `$MODDIR/disable` and exit. INFERRED pattern, needs testing.

Module design rules: refuse to install unless the device model and a hash of the stock file match; never overwrite unknown
versions; put the dtbo step behind an explicit user action, not in `customize.sh`.

### 5.2 dtbo image format

CONFIRMED [UF] `dt_table.h`, `mkdtboimg.py` (LineageOS copy of AOSP libufdt). All header and entry fields are **big-endian** u32
(`struct.unpack('>8I')`).

```
dt_table_header (32 bytes): magic 0xd7b7ab1e, total_size, header_size, dt_entry_size,
                            dt_entry_count, dt_entries_offset, page_size (default 2048), version
dt_table_entry v0 (32 bytes): dt_size, dt_offset, id, rev, custom[4]
dt_table_entry v1 (32 bytes): dt_size, dt_offset, id, rev, flags, custom[3]
                              low 4 bits of flags: 0 none, 1 zlib, 2 gzip
```

Offsets are from the start of the image. Each entry is a flattened device tree: magic `0xd00dfeed`, ten big-endian u32 header fields,
version 17, last compatible 16. CONFIRMED [DT]. Order: `magic, totalsize, off_dt_struct, off_dt_strings, off_mem_rsvmap, version,
last_comp_version, boot_cpuid_phys, size_dt_strings, size_dt_struct`.

Safe edit rules (INFERRED):

- Keep entry count, order, `id`, `rev` and `custom` unchanged; the bootloader selects by them.
- Edit every entry that carries the target panel node, or prove which index is used (`androidboot.dtbo_idx` in `/proc/cmdline` or
  `/proc/bootconfig`, where readable).
- If an entry grows, rebuild all later offsets and `total_size`. Check the result fits the partition. LineageOS sets
  `BOARD_DTBOIMG_PARTITION_SIZE` to 12582912 for these devices (CONFIRMED [LC]); confirm on the stock device.
- An overlay is not a full tree. Decompile/recompile can alter `__fixups__` and phandles, so prefer in-place property edits with
  libfdt, then compare a decompiled dump of old and new.

### 5.3 AVB, slots, backup and restore

- With a **locked** bootloader, a modified dtbo fails verification and the device will not boot it. When **unlocked**, AVB verification
  errors are non-fatal by design. Unlocking **erases user data**; so does relocking. CONFIRMED [AVB README].
- **Never relock with a modified dtbo.** INFERRED from the above; possible brick.
- AVB metadata may sit at the end of the partition in a 64-byte footer (magic `AVBf`, big-endian, with original image size and vbmeta
  offset). Preserve partition length; an edited image will not match its stored hash. CONFIRMED structure [AVB avbtool.py].
- LineageOS supports both devices on official builds, needs Android 13 firmware first, and flashes `boot`, `dtbo`, `vbmeta`,
  `vendor_boot` by fastboot. Install method is `fastboot_unlocked`; both are A/B. LineageOS builds vbmeta with `--flags 3` unless
  `WITH_AVB=true`. CONFIRMED [LW, LC]. So modified dtbo images are known to boot on these models once the bootloader accepts them.
  Whether stock firmware with only dtbo changed needs a vbmeta change is **unknown**.
- An OTA writes the other slot, so a patched dtbo is lost or mismatched after an update. Re-check hashes after each OTA. INFERRED.

Procedure (INFERRED, needs a dry run):

1. Before any change, get the full stock firmware for the exact model and build. Correction: AYN's
   **Run script as Root** setting is REPORTED to work unrooted ([01, section 5.1](01-devices.md)), so it may also dump stock dtbo.
2. After rooting, dump `dtbo_a`, `dtbo_b`, `vbmeta_a`, `vbmeta_b`, `boot`, `init_boot`, `vendor_boot`. Hash twice, copy off the device.
3. Prove recovery first: enter the bootloader (Volume Down + Power) and reflash the **unmodified** dtbo.
4. Check `getprop ro.boot.slot_suffix`. Patch **one slot only**; keep the other stock.
5. Refuse to flash unless the current partition hash equals the known stock hash. Read back and compare after writing.
6. Restore: `fastboot flash dtbo_<slot> stock_dtbo_<slot>.img`. Fastboot needs no working screen, which matters because a bad
   panel edit can leave the display black. A black screen with working `adb` still allows recovery.

### 5.4 Tools

| Tool | On device? | Licence |
|---|---|---|
| `magiskboot` | With Magisk, under `/data/adb/magisk`. Not on stock or by default on KernelSU. | GPL-3 |
| BusyBox | Bundled by both root managers. | GPL-2 |
| `resetprop` | Magisk; KernelSU documents `system.prop` through resetprop. | GPL-3 |
| `dtc` | **Do not assume.** | GPL |
| libfdt | Must be bundled or compiled in. | GPL or BSD-2-Clause, so the best choice |
| `mkdtboimg.py`, `avbtool` | Host only (Python). | Apache-2.0 / MIT-style (header read) |

`magiskboot dtb` can print, test, and patch **fstab only**. It cannot edit panel properties, and its documented actions do not include
unpacking a dtbo table. CONFIRMED [MG tools.md]. Best plan: patch on the PC with a script, and keep on-device logic to backup, hash,
write and verify. If on-device editing is needed, bundle a small static arm64 binary built on libfdt.

## 6. Panel and thermal safety

- **HBM and ageing.** Search snippets (papers not opened, REPORTED) give luminance-acceleration exponents of 1.5-1.6 for a phosphorescent
  OLED and about 3 for a blue fluorescent one. With 1.5-2, doubling luminance ages pixels about 2.8-4 times faster. No data was
  found for these panels.
- **Gaming is a bad case:** fixed HUDs, long sessions, and a handheld warmed by the SoC. INFERRED.
- **Thor:** two OLED panels. Apply limits per panel. A Thor display config in LineageOS maps full brightness to 500 nits for a
  1080x1240 panel (CONFIRMED [LT]); that is a configuration value, not a measurement.
- Android 13's framework has HBM limits for **ambient-light** use (time window, thermal status, low-power). The HDR branch in
  `HighBrightnessModeController` returns HDR mode whenever a large HDR layer is present and HBM is supported, **without** checking the
  time budget. CONFIRMED [FB]. So HDR-triggered HBM needs its own limits.

Rules for anything we ship:

1. Never exceed the highest level the stock firmware itself uses. Do not invent register values.
2. No HBM by default. Opt-in, with a time cap, and automatic exit when the HDR layer goes or thermal status rises above 0.
3. Test bright patches in small windows for a few seconds. No static full-screen peak patterns.
4. Always leave HBM on screen-off, crash and shutdown.
5. Tell the user plainly that burn-in is permanent and that unlocking may affect warranty.

## 7. Suggested order of work

1. **Unrooted capture** on both devices: all of 4.1, idle and during HDR10 playback in a Media3-based player.
2. **Shell permission check**, then the `overrideHdrTypes` test on the main panel. Compare paths and run HDR check.
3. If it tone-maps correctly, ship an adb helper plus host-peak instructions. If too dim, build the client-side tone mapper.
4. Only if docs 01-03 show the panel has an HDR command set: unlock, root, single-slot dtbo change, then 4.2 and 4.4.
5. Claim HDR only when three things agree: at a high slider 1000 nits is clearly brighter than 203 in the same picture, the path
   comparison supports it, and HDR check finds an HDR layer reaching the display hardware in an HDR mode.

## 8. Unknowns

- Wide colour, colour management and HBM on stock. HDR types are now REPORTED for a Thor and an Android 13 Portal
  ([01, section 1](01-devices.md)), but not checked on the user's devices.
- Whether AYN or Qualcomm changed SF's override, tone mapping or composition logic, and whether AYN's Shell app keeps the permission.
- Whether the override survives sleep, lid close (Thor), or resolution/refresh changes.
- Whether the 8 Gen 2-class decoder lists the HDR10 profiles, or honours `KEY_COLOR_TRANSFER_REQUEST`.
- GPU cost and added latency of client composition at 120/165 Hz.
- Which formats SF uses for its output buffer here, so whether 10-bit precision reaches the panel.
- Whether the user's bootloaders are locked. Reports mostly say unlocked ([01, section 5.2](01-devices.md)). Check unrooted with
  `getprop ro.boot.vbmeta.device_state`, `ro.boot.verifiedbootstate`, `ro.boot.flash.locked`.
- Whether stock firmware boots with only dtbo modified, and stock dtbo version, entry count and size.
- Actual peak luminance and power-limiting behaviour of each panel.
- RetroArch's Android HDR status; Kodi's exact gate. Other emulators and frontends were not examined.

## 9. Sources

- [ML] https://github.com/moonlight-stream/moonlight-android/tree/4a73faff34d4e6850c12a9a2dbf23274de2b6876 (Game.java, StreamSettings.java, MediaCodecDecoderRenderer.java, NvHTTP.java, NvConnection.java under `app/src/main/java/com/limelight`)
- Moonlight protocol: https://github.com/moonlight-stream/moonlight-common-c/blob/master/src/Limelight.h and `ControlStream.c`
- [AR] https://github.com/ClassicOldSong/moonlight-android/tree/c5cf27f4dc822db0e863c4691e7a70c74bea977a
- [VP] https://github.com/qiin2333/moonlight-vplus/tree/e0f4c7dfac85638194fe6a4eacad6ba557165e22
- [SUN] https://github.com/LizardByte/Sunshine/tree/63ef8c9f4de307356b39a5df3fe466fffc7e6d31 (`src/platform/windows/display_base.cpp`, `src/nvenc/`)
- [AP] https://github.com/ClassicOldSong/Apollo/tree/adc5c5a0bd80831ce495434bb16aee2cd4175fb8 (`src/video_colorspace.cpp`, `src/video.cpp`, shaders `include/common.hlsl`)
- [FS] https://github.com/AlkaidLab/foundation-sunshine/tree/8da550c7484198feada2750469bd97edb3ad2dc9
- [SV] https://github.com/SudoMaker/SudoVDA/tree/a4b09fa2aa731a964d0cb5d139cb1e6240e4da12 (`edid.h`)
- [M3] https://github.com/androidx/media/tree/c2ad13e8f34b72c4b4bf63bfa0af811e0f129e14
- [DOL] https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoBackends/Vulkan/VKSwapChain.cpp
- RetroArch https://github.com/libretro/RetroArch/blob/master/gfx/common/vulkan_common.c ; PPSSPP https://github.com/hrydgard/ppsspp/blob/master/Common/GPU/Vulkan/VulkanContext.cpp ; Kodi https://github.com/xbmc/xbmc/blob/master/xbmc/windowing/android/WinSystemAndroid.cpp
- [SC] https://github.com/Genymobile/scrcpy/blob/master/server/src/main/java/com/genymobile/scrcpy/wrappers/SurfaceControl.java
- [FB] https://github.com/aosp-mirror/platform_frameworks_base/tree/android13-release (Display.java, SurfaceControl.java, MediaFormat.java, HighBrightnessModeController.java, DisplayManagerShellCommand.java, packages/Shell/AndroidManifest.xml)
- [FN] https://github.com/LineageOS/android_frameworks_native/tree/lineage-20.0 (`services/surfaceflinger/`, its `CompositionEngine/src/`, `libs/tonemap/tonemap.cpp`, `libs/shaders/shaders.cpp`, `vulkan/libvulkan/swapchain.cpp`, `libs/nativewindow/include/android/data_space.h`)
- [FAV] https://github.com/LineageOS/android_frameworks_av/blob/lineage-20.0/media/libmediaplayerservice/MediaPlayerService.cpp
- [MG] https://github.com/topjohnwu/Magisk/tree/abfc69364d5b8b9ea39c4cd2f0b3e13c534bc3d6/docs (guides.md, tools.md, faq.md, ota.md)
- [KS] https://github.com/tiann/KernelSU/tree/a142d89611cdc1accbb633da050fee30673f4a2b/website/docs/guide
- [UF] https://github.com/LineageOS/android_system_libufdt/tree/lineage-20.0/utils/src
- [DT] https://github.com/devicetree-org/devicetree-specification/blob/main/source/chapter5-flattened-format.rst ; dtc/libfdt licence https://github.com/dgibson/dtc/blob/main/README.license
- [AVB] https://github.com/LineageOS/android_external_avb/tree/lineage-20.0 (README.md, avbtool.py)
- [LW] https://github.com/LineageOS/lineage_wiki/tree/main/_data/devices (`odin2portal.yml`, `odin2thor.yml`)
- [LC] https://github.com/LineageOS/android_device_ayn_qcs8550-common/tree/3f76b01f7a2764e7d05f86c11ffdb85f6a444583 (BoardConfigCommon.mk)
- [LT] https://github.com/LineageOS/android_device_ayn_odin2thor/tree/972e2c4b83d779112cfc2b3c162f023ca46b092a (`configs/display/`)
- OLED ageing, search snippets only: https://amp.spie.org/news/4469-new-all-phosphorescent-organic-light-emitting-diodes and an MRS paper on blue fluorescent OLED reliability
- RetroArch 1.20 / Odin Portal thread, search snippet only: https://axebps-redlib.hf.space/r/EmulationOnAndroid/comments/1k9h0cs/hdr_in_retroarch_for_android
