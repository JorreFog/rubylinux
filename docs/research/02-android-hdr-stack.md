# Android HDR stack on the AYN Odin 2 Portal and Thor (SM8550, Android 13)

> **Background as of 2026-12-24.** The [main README](../../README.md) wins where they differ.

Scope: how HDR is advertised and rendered on Qualcomm Android 13, and the smallest set of changes that makes it work.
Device facts from forums, mainline Linux, and per-app behaviour are covered elsewhere.

No device was available. Everything below comes from source, extracted vendor blobs, and other people's reports.

Tags:

- **CONFIRMED**: the source or file was read; reference given.
- **REPORTED**: someone else says so; not reproduced here.
- **INFERRED**: a conclusion drawn from the above, not directly observed.

## 1. Conclusion

The starting assumption was that the panels can do HDR and Android lacks the software. The evidence points somewhere else:

1. **HDR is very probably already advertised on stock.** On sm8550 Android 13 the reported HDR types do not depend on the panel's device-tree HDR flag at all (section 3), and a third-party port reports HDR luminance from `dumpsys display` on an Android 13 Portal (section 6).
2. **The Thor's own calibration files contain HDR modes with tone-map curves**, extracted from stock firmware. The Portal file we read has them too, but it comes from an AYANEO Pocket EVO, so AYN's own Portal file is unknown (section 2.2).
3. **What is likely broken is delivery.** Four specific suspects, in order of how much evidence there is:
   - Landscape content on a portrait-mounted panel may be rotated through an 8-bit path and tone-mapped to SDR. Sources conflict (section 3.3).
   - Android 13's Vulkan loader never lists HDR10 colour spaces, so games and emulators that ask conclude there is no HDR.
   - No brightness boost for HDR was found in the files we read, so highlights are no brighter than the slider allows. Correction: the boost adds no light beyond a full slider, so the answer is the slider ([brightness](../brightness.md)).
   - The advertised peak (420 nits) is a Qualcomm template number, well under the 737 nits in the Thor's own calibration.

So the first deliverable should be a **read-only diagnostic**. A dtbo flash should be the last resort, because it cannot fix the first three.

## 2. What the devices ship

### 2.1 Panel device tree

Source: [LineageOS/android_kernel_ayn_qcs8550-devicetrees](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees) at `a4c9c542`, directory `qcom/display/display/`. SM8250 Thor Lite: [Onefac/android_kernel_ayn_sxr2130p](https://github.com/Onefac/android_kernel_ayn_sxr2130p) at `67196f37`, directory `arch/arm64/boot/dts/vendor/moorechip/`.

All values CONFIRMED as present in those trees. Neither tree states where its values came from, so **identity with the stock dtbo is unproven**.

| Panel | File | HDR flag | Peak (raw / nits) | Black (raw / nits) | DSC bpc/bpp | Backlight max |
| --- | --- | --- | --- | --- | --- | --- |
| Portal | `dsi-panel-icna3512-1080p-dsc-cmd.dtsi` | yes | 7864300 / 786.43 | 3515 / 0.3515 | 10/10 | 3515 |
| Thor top | `dsi-panel-icna3520-1080p-dsc-cmd.dtsi` | yes | 4200000 / 420 | 3230 / 0.323 | 8/8 | 3413 |
| Thor bottom | `dsi-panel-ch13726a-amoled-video.dtsi` | **no** | none | none | n/a | 65535 |
| Thor Lite top | `dsi-panel-icna3520-chipone-dsc-cmd.dtsi` | yes | 4200000 / 420 | 3230 / 0.323 | 8/8 | 3310 |
| Thor Lite bottom (default) | `dsi-panel-ch13726a-boe-video.dtsi` | **no** | none | none | n/a | 65535 |

Colour primaries are identical wherever present: `<14500 15500 32000 17000 15500 30000 8000 3000>`.

- 4200000 / 3230 is Qualcomm's stock template, not a measurement. A black level of 0.323 nits is not credible for an OLED. INFERRED.
- The Portal link carries 10 bits per component. The Thor top link is compressed from 8 bits per component, so the Thor can show the HDR range but not true 10-bit gradation; expect more visible banding. INFERRED from the DSC values.
- **Some Portals have a different panel.** One owner reports a Visionox VTDR6130 with the Android node `qcom,mdss_dsi_vtdr6130_dsc_cmd` and a factory peak of 737 nits ([Zaviya #91](https://github.com/hashtagbasit/Zaviya/issues/91)). REPORTED. Any panel-specific file must be keyed on the detected panel.

### 2.2 Vendor colour calibration (QDCM)

Source: [proprietary_vendor_ayn_odin2portal](https://github.com/TheMuppets/proprietary_vendor_ayn_odin2portal) (from stock `Odin2P.20260319.182423`) and [proprietary_vendor_ayn_odin2thor](https://github.com/TheMuppets/proprietary_vendor_ayn_odin2thor) (from stock `Thor.20261211.192957`), path `proprietary/vendor/etc/display/qdcm_calib_data_<panel>.json`. CONFIRMED by decoding the files.

**Correction:** the Portal file is **not AYN's**. LineageOS's [proprietary-files.txt](https://github.com/LineageOS/android_device_ayn_odin2portal/blob/52bc3d2fb89c0cac6c5b6aff1e2c858f1a47f461/proprietary-files.txt#L74-L75) says it was taken from an AYANEO Pocket EVO (`TKQ1.230811.002`) and renamed. It says nothing about AYN's stock Portal. The Thor files do come from Thor firmware.

| Panel | HDR mode name | Primaries / transfer | `panel_max_luminance` | `panel_min_luminance` | `SDR_peak_luminance` |
| --- | --- | --- | --- | --- | --- |
| Portal icna3512 (AYANEO file) | `standard_hdr` | P3 / sRGB, `DynamicRange: HDR` | 917.70 | 0.002 | 400 |
| Thor top icna3520 | `HDR` | same | 736.89 | 0.002 | 400 |
| Thor bottom ch13726a | `HDR` | same | 736.89 | 0.002 | 400 |

- Both Thor panels carry the same curve and luminance, so at least one is copied, not measured. INFERRED.
- No file has a BT.2020/PQ colour mode. **That is normal on Qualcomm.** The display engine converts PQ/BT.2020 to the panel's P3/2.2-gamma space per layer. "Correct" output here means a correct conversion, not a PQ signal on the wire.
- Each HDR blob sets `realtime_panel_luminance` enabled, clamped to 300 to 1500 nits. The tone mapper can therefore use the actual backlight level, but only if it can convert backlight to nits (section 3.4).

### 2.3 Display properties

Source: [android_device_ayn_qcs8550-common](https://github.com/LineageOS/android_device_ayn_qcs8550-common) `properties/vendor.prop`. CONFIRMED for LineageOS. Whether stock matches is unknown.

```
ro.surface_flinger.has_HDR_display=true
ro.surface_flinger.has_wide_color_display=true
ro.surface_flinger.use_color_management=true
persist.sys.sf.color_mode=9
vendor.display.enable_hdr10_gpu_target=1
vendor.display.disable_3d_adaptive_tm=1
vendor.display.disable_sdr_dimming=1
vendor.display.disable_stc_dimming=1
vendor.display.disable_sdr_histogram=1
vendor.display.disable_offline_rotator=1
```

The SM8250 Thor Lite common tree sets `color_mode=9` and `disable_offline_rotator=1`, but none of the `has_HDR_display`, `has_wide_color_display`, `use_color_management` or `enable_hdr10_gpu_target` lines. CONFIRMED ([android_device_ayn_sxr2130p-common](https://github.com/Onefac/android_device_ayn_sxr2130p-common)). It may set them elsewhere. **Thor Lite needs its own diagnosis; do not assume the SM8550 results carry over.**

## 3. How it works, layer by layer

### 3.1 Kernel

Source: [android_kernel_ayn_qcs8550-modules](https://github.com/LineageOS/android_kernel_ayn_qcs8550-modules) at `86462169`, `qcom/opensource/display-drivers/msm/`. All CONFIRMED.

`dsi/dsi_panel.c`, `dsi_panel_parse_hdr_config()` (line 3038):

| Property | Type | Unit |
| --- | --- | --- |
| `qcom,mdss-dsi-panel-hdr-enabled` | bool | none |
| `qcom,mdss-dsi-panel-hdr-color-primaries` | u32[8] | WX WY RX RY GX GY BX BY, each divided by 50000 |
| `qcom,mdss-dsi-panel-peak-brightness` | u32 | 1/10000 nit |
| `qcom,mdss-dsi-panel-blackness-level` | u32 | 1/10000 nit |

If any value is missing, the function turns HDR off for that panel.

- `sde/sde_connector.c` (about line 3110) then installs an immutable DRM connector blob named `hdr_properties`, only when HDR is enabled.
- `sde/sde_crtc.c` (line 6452) reports `has_hdr` from the **SoC** catalogue. `sde/sde_hw_catalog.c` sets it by default, and kalama also gets HDR10+.
- `dsi_panel_parse_bl_config()` reads `qcom,mdss-dsi-bl-min-level`, `qcom,mdss-dsi-bl-max-level`, `qcom,mdss-brightness-max-level` and `qcom,mdss-dsi-bl-inverted-dbv`. `dsi_display_set_backlight()` clamps to the maximum level.
- No device-tree property for a high-brightness mode was found. If the panels have range above 3515 or 3413, only a device-tree or kernel change reaches it. INFERRED, and whether that range exists or is safe is unknown.

### 3.2 Composer HAL

Source: [LineageOS/android_hardware_qcom_display](https://github.com/LineageOS/android_hardware_qcom_display/tree/lineage-20.0-caf-sm8550), branch `lineage-20.0-caf-sm8550`, at `d5f57380`. AYN's binary could differ. CONFIRMED for this source.

- **`sdm/libs/core/display_builtin.cpp`, `DisplayBuiltIn::GetConfig()`: `hdr_supported = hw_resource_info.has_hdr`.** This is the SoC flag. The panel flag is not consulted.
- `composer/hwc_display.cpp`, `HWCDisplay::GetHdrCapabilities()`: when supported, always returns HDR10 and HLG, plus HDR10+ and Dolby Vision if the closed library says so. There is no minimum-luminance check and no colour-mode requirement.
- `sdm/libs/dal/hw_device_drm.cpp` (lines 875 to 878): peak and black are divided by 10000; average is `(peak + black) / 2`. Without the panel properties these are 0.
- `composer/hwc_color_mode_stc.cpp`, `PopulateColorModes()`: a QDCM mode counts as HDR if it has an HDR blob or is a BT.2100 mode.
- `ApplyCurrentColorModeWithRenderIntent(hdr_present)`: with an HDR layer on screen it picks the HDR variant of the current mode, then falls back to colorimetric HDR, then to the SDR mode with a warning.
- **HDR advertised but no HDR mode in QDCM:** nothing is blocked. The layer is shown with SDR calibration.
- **Native colour mode has no HDR variant.** Setting the display to native/unmanaged colour drops HDR to the SDR native path.
- `vendor.display.hwc_disable_hdr` turns HDR handling off.
- `GetClientTargetProperty()` lets the display strategy ask SurfaceFlinger for an HDR10 composition buffer. `vendor.display.enable_hdr10_gpu_target` is defined in `include/display_properties.h:187` and has no reader in the open source. The closed `libsdmextension.so` contains the log string `hdr_present: %d enable_hdr10: %d client_target_bit_depth_ %d`, so that is probably the reader. INFERRED.

### 3.3 Rotation: the most likely practical failure

Both devices use portrait panels in landscape (`primary_display_orientation=ORIENTATION_90`), so ordinary landscape content always needs a 90-degree turn.

- The hardware inline rotator only accepts sources up to 1088 lines, in **UBWC-compressed** formats: NV12, ABGR8888, ABGR2101010, TP10, P010, ABGR16161616F. CONFIRMED: `sde/sde_plane.c` (about 1575 to 1660) and `true_inline_rot_v201_fmts` in `sde/sde_hw_catalog_format.h`.
- 4K HDR video (2160 lines) and uncompressed 10-bit buffers therefore cannot use it. INFERRED: they fall back to GPU composition.
- With no pixel-format override, SurfaceFlinger composes into RGBA_8888. HDR composed this way is tone-mapped to 8-bit SDR P3 unless the composer asked for an HDR10 target. `Display.cpp`, `applyClientTargetRequests()` honours that request when it is made.
- One developer observed this on an Android 13 Portal: a landscape layer "goes through an 8-bit rotator and is tone-mapped to SDR before it, so HDR10 only reaches the panel from a swapchain pre-rotated with the surface's `currentTransform`". REPORTED ([pinyon-shift lessons](https://raw.githubusercontent.com/arcanite24/pinyon-shift/HEAD/site/pages/lessons.md)).
- **These sources conflict.** That developer says the rotator takes only 8-bit, while the driver lists compressed 10-bit formats up to 1088 lines. The driver shows what the hardware may accept, not what stock Android chooses. HDR check, run on each device while HDR plays, settles it.

### 3.4 Tone mapping and backlight

- The curves live in closed code. `libhdr_tm.so` (common blobs, `Thor.20261211.192957`) contains these strings, CONFIRMED by listing them:
  - `Actual panel brightness feature is enabled, updating the TM curve LUT according to it.`
  - `Actual panel brightness feature is disabled, using peak luma from HDR color mode!`
- `libhdr_backlight_adapter.so` contains `Missing backlight calib XML for BacklightNits`, and `libbacklight-calib.so` refers to `/vendor/etc/display/`. INFERRED: if a `backlight_calib_<panel>.xml` is missing, the tone mapper assumes the fixed peak from the calibration file (737 nits on the Thor; unknown on a stock Portal) whatever the slider says, and HDR looks dark at low brightness.
- No such XML is in the extracted AYN blobs. **This does not prove stock lacks it**, because LineageOS extracts only listed files.
- Composer-side SDR dimming, which keeps the interface at normal brightness while HDR gets brighter, is off in the LineageOS properties.

### 3.5 SurfaceFlinger and native graphics

Source: [android_frameworks_native](https://github.com/LineageOS/android_frameworks_native/tree/lineage-20.0) `lineage-20.0` at `366f0d22`. All CONFIRMED for AOSP-derived code; AYN's build could differ.

- `CompositionEngine/src/DisplayColorProfile.cpp`, constructor (lines 199 to 227): on a wide-gamut display, HDR10 and HLG are **always added** to the reported types. Zero luminance is replaced by defaults (500 nits maximum).
- `hasLegacyHdrSupport()` (line 346): HDR10 without a BT.2100 PQ mode is "legacy HDR". `Output::pickColorProfile()` then selects Display P3 and passes the PQ layer to the composer. This is the correct path here.
- `ro.surface_flinger.has_HDR_display` does **not** affect composition. It only adds EGL BT.2020 extensions (`opengl/libs/EGL/egl_display.cpp`) and `VK_EXT_hdr_metadata` (`vulkan/libvulkan/driver.cpp:1042`).
- `ro.surface_flinger.has_wide_color_display` gates wide colour in SurfaceFlinger and EGL.
- `persist.sys.sf.color_mode` accepts only 7 (sRGB) or 9 (Display P3) as a forced mode. 9 is compatible with HDR.
- **Vulkan:** `vulkan/libvulkan/swapchain.cpp`, `GetPhysicalDeviceSurfaceFormatsKHR()` never lists `HDR10_ST2084` or `HDR10_HLG` on Android 13. `GetNativeDataspace()` (lines 496 to 527) does accept them when a swapchain is created. The `lineage-21.0` (Android 14) file does list them. An app that ignores the listing, or a Vulkan layer that adds the entries, can get HDR10 on Android 13.
- `HidlComposerHal`: per-layer brightness is a no-op, so Android 13 with this composer cannot dim SDR layers separately. When HDR raises the backlight, the interface brightens too.

### 3.6 Framework

Source: [android_frameworks_base](https://github.com/LineageOS/android_frameworks_base/tree/lineage-20.0) `lineage-20.0`. All CONFIRMED.

- Path to apps: `LocalDisplayAdapter`, `DisplayDeviceInfo`, `LogicalDisplay`, `DisplayInfo`, then `Display.getHdrCapabilities()`, which removes user-disabled types.
- `cmd display set-user-disabled-hdr-types` and `get-user-disabled-hdr-types` can only **disable** types. Worth checking that nothing is disabled.
- No `wm` override and no `config.xml` resource that enables HDR were found. **A resource overlay (RRO) cannot turn HDR on.**
- Brightness boost for HDR needs `<highBrightnessMode enabled="true">` in `etc/displayconfig/display_id_<id>.xml` on `/product` or `/vendor`. Without it, `HighBrightnessModeController` does nothing for HDR.
- With it, an HDR layer covering at least `minimumHdrPercentOfScreen` (default 0.5) switches to HDR brightness, including under manual brightness.
- LineageOS ships display configs for the Thor without `highBrightnessMode` (ids `4630946441858561667` and `4630946482288158084`).

**Boot-loop hazard.** `DisplayDeviceConfig.java` lines 2197 to 2203 throw `IllegalArgumentException` when `transitionPoint` is not below the backlight maximum, and the file loader does not catch it. INFERRED: a bad file crashes `system_server` on every boot.

Enabling the mode also lowers the normal slider maximum to `transitionPoint`. It re-divides the existing range; it does not add light.

## 4. What happens if a piece is missing

| Missing | Result |
| --- | --- |
| Panel HDR properties | Types still reported; luminance falls back to SurfaceFlinger defaults |
| HDR mode in QDCM | HDR layer shown with SDR calibration |
| `has_HDR_display` | Composition unaffected; no EGL BT.2020 or Vulkan metadata extension |
| `has_wide_color_display` | No wide-gamut path; forced HDR10/HLG reporting is lost |
| `highBrightnessMode` | Nothing lost at a full slider; below that, no automatic lift for HDR |
| Hardware rotation path | GPU composition, probably 8-bit SDR |
| Backlight-to-nits file | Probably a fixed tone curve, dark at low brightness |

## 5. Delivery options

**Can HDR capability be supplied without flashing a dtbo? Yes.** The types do not come from the dtbo. The dtbo supplies only the luminance numbers, the backlight ceiling, and link settings.

Ranked by benefit for the risk taken. All mounts assume a Magisk or KernelSU module.

| # | Option | Effect | Real output or appearance only | Risk |
| --- | --- | --- | --- | --- |
| 1 | Read-only diagnostic | Shows which layer fails | n/a | None |
| 2 | App outputs HDR10, compressed, pre-rotated to the panel | Avoids the rotation fallback | **Real** | None to the system |
| 3 | Vulkan layer or patched `libvulkan` that lists HDR10 | Games can select HDR10 | **Real**, if composition stays in hardware | Low as an app layer; medium system-wide |
| 4 | Properties by `resetprop` before SurfaceFlinger starts | Restores any that stock lacks | Mixed: exposes extensions, enables HDR10 GPU target | Low; removed with the module |
| 5 | Mounted displayconfig with `highBrightnessMode` | **Rejected.** Same peak as a full slider ([why](../brightness.md)) | No added light; interface brightens too | Medium: boot loop if invalid |
| 6 | Mounted `backlight_calib_<panel>.xml` | Tone curve follows the slider | **Real**, but needs measured nits | Medium: wrong data gives wrong tones |
| 7 | Mounted QDCM file | Changes curves or adds HDR intents | **Real** | Medium: wrong colours |
| 8 | LSPosed hook on `Display.getHdrCapabilities` | Corrects the luminance an app sees | **Appearance only** | Low |
| 9 | Patched SurfaceFlinger or wrapped composer | Can fix anything above the kernel | **Real** | High: no display if it crashes; breaks on each update |
| 10 | Patched dtbo | True luminance, backlight ceiling | Metadata only, unless backlight or link changes | **Highest**: black screen; per panel; verified-boot implications |

- Option 5 was planned, then dropped. Use the brightness slider instead.
- Raising the backlight ceiling (part of 10) risks heat, faster wear and burn-in. Nothing found supports a safe value above the shipped one.
- Forcing GPU composition (`service call SurfaceFlinger 1008`) is a diagnostic, not a fix. It can also break protected video (section 6).

### What a wrong setup looks like

| On screen | Likely cause |
| --- | --- |
| Grey, flat, washed out | PQ shown as if it were SDR |
| Highlights are flat white | Clipping, or an scRGB buffer treated as SDR |
| Whole picture too dark | Tone curve expects more nits than the backlight gives |
| Oversaturated | BT.2020 or P3 shown without gamut conversion |
| Banding in skies | 8-bit composition, or the Thor's 8-bit link |
| Picture shifts when rotated or in Recents | Switching between hardware and GPU composition |
| Interface brightens with video | Boost active without SDR dimming |

A screenshot proves nothing: `screencap` tone-maps to SDR. REPORTED by pinyon-shift, same source as section 3.3.

## 6. Precedents

| Project | What it did | Relevance |
| --- | --- | --- |
| [pinyon-shift](https://github.com/arcanite24/pinyon-shift/blob/HEAD/docs/ANDROID.md) (Portal, Android 13) | Reports `420 / 210.1615 / 0.323` nits in `dumpsys display`; got HDR10 output with a pre-rotated 10-bit swapchain ([#500](https://github.com/arcanite24/pinyon-shift/issues/500)) | **Strongest evidence.** No root, no dtbo. REPORTED, no light-meter data |
| [opd2403-native-hdr](https://github.com/AMOLSHUKL/opd2403-native-hdr) (OnePlus Pad 2, SD 8 Gen 3) | displayconfig, backlight calibration XML, HDR intents cloned in QDCM, patched SurfaceFlinger, LSPosed bridge | Closest full stack. Same missing-XML failure as section 3.4. Its forced GPU composition can break Widevine L1 video |
| [rmx3800-ab781-hdr-fix](https://github.com/denvizi/rmx3800-ab781-hdr-fix) (realme GT 6, SM8650) | Restored the panel's own display config so the HDR backlight boost starts | Shows the "HDR makes the screen dark" failure |
| [enable-hdr-oneplus13](https://github.com/oxford232/enable-hdr-oneplus13) | Extends a vendor app allow-list | Relevant only if AYN has such a list; none found |
| [video-hdr-enabler](https://github.com/Ian7672/video-hdr-enabler-magisk-module) | Properties only | **Counter-example.** Its README says it only spoofs properties and adds no HDR hardware capability |

The pinyon-shift numbers match the template exactly: `(420 + 0.323) / 2 = 210.1615`. That is the composer's own average formula applied to `4200000` and `3230`, so that unit's device tree already contained the HDR properties. It also differs from the 786.43 in the LineageOS Portal tree, so stock and LineageOS probably use different values. INFERRED. The report says Android 13 but not explicitly "stock firmware".

No project was found that enabled HDR on a Qualcomm device by adding the dtbo properties alone.

## 7. Recommended order of work

1. Build the diagnostic and run it on each device while an HDR10 clip plays, first full-screen landscape, then with the device turned to the panel's native portrait orientation.
2. If the types are reported and portrait enters HDR mode but landscape does not, the rotation path is the fault. Work on options 2 to 4.
3. If the types are missing, compare properties and user-disabled types before anything else.
4. If HDR composes in hardware but looks no brighter, raise the slider and set normal white lower than the peak ([brightness](../brightness.md)). Do not build option 5. Consider the backlight file (option 6) only if a meter is available.
5. Consider a dtbo only if the diagnostic shows the panel properties are absent or clearly wrong **and** that matters to a real app.

## 8. Unknowns and the commands that settle them

Commands marked (root) need root. All only read state.

| Unknown | Command |
| --- | --- |
| Are HDR types and luminance reported on stock? | `dumpsys display \| grep -i hdrCapabilities` |
| Has the user or vendor disabled any type? | `cmd display get-user-disabled-hdr-types` |
| Is the HDR layer composed by hardware or GPU, and in which format? | `dumpsys SurfaceFlinger` during HDR playback: composition type, dataspace, client target, dynamic range |
| Which properties does stock set? | `getprop \| grep -E 'surface_flinger\|persist.sys.sf\|vendor.display'` |
| Which panel is fitted? | `dumpsys SurfaceFlinger \| grep -i panel`; (root) `cat /proc/cmdline /proc/bootconfig` and look for `msm_drm.dsi_display0` |
| Does the stock dtbo have the HDR properties, and what values? | (root) `find /proc/device-tree/ -name '*hdr-enabled*' -o -name '*panel-peak-brightness*'`, then `xxd` each peak file |
| Does stock ship a backlight calibration file? | `ls -l /vendor/etc/display/` |
| Is there a displayconfig, with a high-brightness mode? | `ls /vendor/etc/displayconfig /product/etc/displayconfig`; `dumpsys display \| grep -iE 'hbm\|HighBrightness'` |
| What are the stable display ids? | `dumpsys SurfaceFlinger --display-id` |
| What is the backlight range? | (root) `cat /sys/class/backlight/*/brightness /sys/class/backlight/*/max_brightness` |
| Does the tone mapper use the real backlight level? | (root) `logcat -d \| grep -iE 'BackLight\|calib\|STC\|hdr'` just after starting HDR playback |
| Does an app see HDR10 in Vulkan? | `cmd gpu vkjson` shows extensions only; the surface-format list needs a small test app |
| True peak luminance, and any range above the shipped maximum | Needs a light meter. No command answers this |

## 9. Limits of this research

- `android.googlesource.com` and `source.android.com` were unreachable, so LineageOS mirrors were read in their place. They can differ from AYN's stock build.
- The stock `dtbo`, `surfaceflinger` and composer binaries were not examined.
- Closed libraries were only searched for text strings. The presence of a string shows that code exists, not that it runs.
- The SM8250 Thor Lite was checked only for panel properties and system properties. Its kernel driver, composer and QDCM files were not read.
- Section 3.3's fallback behaviour is supported by one developer's report on one Portal. It has not been verified on a Thor.
