# 01 - Devices: AYN Odin 2 Portal and AYN Thor

> **Background as of 2026-12-24.** The [main README](../../README.md) wins where they differ.

Research date: 2026-12-24. Desk research only; nothing was run on a device.

**Tags.** CONFIRMED = I read the primary artifact (dts text, blob, script, config). REPORTED = someone says so, including other people's on-device readings and pages I only saw summarised. INFERRED = my reasoning.

**Access limits.** Not reachable from this session: xdaforums.com, wiki.lineageos.org, ayntec.com, notebookcheck.net, wiki.batocera.org, the red.ks32.dev Reddit mirror. For LineageOS I read the wiki's own source on GitHub instead. GitHub issue and PR pages were read through a summarising fetcher, so their details are REPORTED. Reddit, Discord and YouTube were seen only as search snippets.

## 1. Verdict on the premise

"The panels support HDR but the stock software doesn't implement it" is **mostly wrong as stated**.

1. **The stock Thor already advertises HDR10 and HLG on both screens**: top 420 nits peak / 210.16 average / 0.323 min; bottom 500 / 500. REPORTED, adb capture of 2026-10-22 [S1].
2. **The stock Thor already switches its composer into HDR.** A game that tagged its buffers BT.2020 PQ got `dataspace=BT2020_PQ`, `RGBA_1010102`, Device composition, and the Qualcomm composer's dynamic range going SDR to HDR and back. REPORTED [S2][S3].
3. **AYN's own changelog refers to HDR playback**: Thor v1.0.0.360 "Fixed washed-out icon and wallpaper colors on the upper screen after exiting HDR video playback or HDR streaming." REPORTED, community archive of AYN changelogs [S4].
4. **The stock Portal reports HDR capabilities to apps too**; one Android 13 game reads its levels from `Display.getHdrCapabilities()`. I found no raw Portal dump. REPORTED [S5].
5. **LineageOS device trees declare HDR on both primary panels**, not on the Thor's bottom panel. CONFIRMED [S6][S7][S8].

What does look broken on stock Android 13:

| Gap | Evidence |
|---|---|
| Vulkan offers **no** `HDR10_ST2084` colour space, only scRGB | REPORTED independently on Thor [S2][S9][S10] and Portal [S5] |
| scRGB above 1.0 is clipped to SDR white; headroom arrives in Android 14 | REPORTED [S3][S5] |
| **Rotation.** Panels are mounted portrait. On the Portal the compositor's rotation "only takes 8-bit buffers and tone-mapped HDR10 to SDR before it", washing the image out; the app fixed it by pre-rotating its swapchain | REPORTED, one developer [S5]. Strong lead for "HDR looks wrong" |
| Advertised peak looks like a placeholder (section 3) | INFERRED |

## 2. Identity and hardware

| | Odin 2 Portal | Thor Base / Pro / Max | Thor Lite |
|---|---|---|---|
| SoC | QCS8550, Adreno 740 [S11] CONFIRMED | QCS8550 [S12] CONFIRMED | SM8250 (dts compatible `qcom,sm8250`) [S13] CONFIRMED |
| Stock Android | 13 [S14] | 13, still so on v1.0.0.492 with the January 2024 patch level [S15] | unknown |
| `ro.product.device` | `kalama` [S14] REPORTED | platform `kalama` [S1] REPORTED | unknown |
| LineageOS codename | `odin2portal` | `odin2thor` | none found |
| Fingerprint seen | `qti/kalama/kalama:13/TKQ1.231222.001/eng.Odin2P.20250312.203450:user/release-keys` [S16] REPORTED | `qti/kalama/kalama:13/TKQ1.231222.001/eng.Thor.20260206.163241:user/release-keys` [S17] REPORTED | unknown |
| Builds seen | V1.0.0.130 (2025-03-12), .338 (2026-03-19) [S18]; .457 [S19]; EV1.0.0.473 [S20]; one dated 20261022 [S21] | .293, .360, .372, .377, .492 (2026-12-16) [S4] | unknown |
| Kernel | 5.15 [S11] | 5.15.123-android13-8 [S17] | unknown |

**The user's Thor is a Base, Pro or Max**, not a Lite (settled after this page was first written). A Lite shares nothing below the panel level with the others, so nothing here on dtbo, rooting or drivers should be applied to a Lite.

## 3. Panels

### 3.1 The Portal ships with two different panels

Newer Portals carry a **Visionox VTDR6130** instead of the **ICNA3512**. REPORTED by several owners [S20][S21][S22]. Stock Android selects it with `msm_drm.dsi_display0=qcom,mdss_dsi_vtdr6130_dsc_cmd`. How common each is, and any serial or date cutoff, is unknown. **Identify the panel before building anything Portal-specific.**

### 3.2 Table

Property values are from LineageOS source, not a stock dtbo dump. Brightness properties are in 1/10000 nit (INFERRED: 4200000 and 3230 match the 420 and 0.323 nits stock Thor reports).

| | Portal, ICNA3512 [S6] | Portal, VTDR6130 [S23] | Thor top, ICNA3520 [S7] | Thor bottom, CH13726A [S8] |
|---|---|---|---|---|
| dts node | `qcom,mdss_dsi_icna3512_dsc_cmd` | `qcom,mdss_dsi_vtdr6130_dsc_cmd` | `qcom,mdss_dsi_icna3520_dsc_cmd` | `qcom,mdss_dsi_ch13726a_amoled_video` |
| `panel-name` | `icna3512 amoled panel with DSC` | `vtdr6130 amoled cmd mode dsi visionox 1080p panel with DSC` | `icna3520 amoled panel with DSC` | `ch13726a video mode dsi boe panel with DSC` |
| Size, pixels | 7.0", 1080x1920 portrait | 7.0", 1080x1920 | 6.0", 1080x1920 portrait | 3.92", 1080x1240 |
| Mode | command | command | command | **video** |
| Rates in the tree | 165/144/120/90/60 | 120/60 | 120/60 | nominal 60, dfps list 120/60 |
| DSC | yes, **10 bpc / 10 bpp** | yes, **8 bpc / 8 bpp** | yes, **8 bpc / 8 bpp** | **none in the node**, despite the name |
| `mdss-dsi-bpp` | 24 | 24 | 24 | 24 |
| `panel-hdr-enabled` | yes | yes | yes | **absent** |
| `hdr-color-primaries` | 14500 15500 32000 17000 15500 30000 8000 3000 | same | same | absent |
| `panel-peak-brightness` | 7864300 | 4200000 | 4200000 | absent |
| `panel-blackness-level` | 3515 | 3230 | 3230 | absent |
| Backlight max (bl / UI) | 3515 / 8191 [S24] | DBV 100-3413 [S20] | 3413 / 4095 [S25] | 65535 / 4095 [S25] |
| Glass vendor | unknown | Visionox | unknown | BOE, by panel name |

The node, mode, DSC, HDR and brightness cells are CONFIRMED as LineageOS source. **Caveats:**

- **The VTDR6130 column comes from LineageOS's CQ8725S (Odin 3 family) tree**, which uses the same node name. A Portal owner instead quotes 736.9 nits as the factory peak [S26], so the Portal's stock values may differ. REPORTED.
- **The ICNA3512 10 bpc value is disputed.** The Lineage init commands carry a DSC parameter set encoding 10 bpc / 10 bpp, consistent with its own properties. The Linux driver Armbian ships uses 8/8 for the same chip [S27]. A patch author who read AYN's stock dtbo describes timing@0 as 60 Hz and timing@1 as 120 Hz [S28], unlike Lineage's five-rate table. Lineage also takes this panel's colour calibration from an **AYANEO Pocket EVO** [S29], so the node may not be AYN's either (INFERRED).
- **The HDR primaries and 420 nits are probably boilerplate.** Of 53 `peak-brightness` entries in that tree's panel files, 38 are exactly 4200000; the same primaries appear in 37 of 84 panel files. They are not measurements. INFERRED from a CONFIRMED count [S30].
- **The bottom screen contradicts itself**: no HDR property in Lineage's node, yet stock reports HDR10/HLG at 500/500 [S1]. Either AYN's dts differs or those are framework defaults.

### 3.3 DDIC and calibration

- The ICNA3512 init sequence writes registers Lineage comments as "HDR Control" (B5=61), "HDR Dimming Control" (B6=01), and "PWM HBM Area Control". CONFIRMED text [S6]; what they do is unknown.
- ICNA3520 init writes `53 E0`, commented "HBM_EN = Off". CONFIRMED [S7]. No HBM entry command was seen for either panel.
- Thor vendor blobs include QDCM calibration files for **both** panels, each with a `DynamicRange = HDR` mode (P3 primaries, sRGB transfer). CONFIRMED [S31]. The Portal file also has one, but it is the AYANEO file [S29].
- The Lineage common tree sets `ro.surface_flinger.has_HDR_display=true`, `has_wide_color_display=true`, `vendor.display.enable_hdr10_gpu_target=1`. CONFIRMED for Lineage [S32]; stock values not seen.

### 3.4 Brightness and gamut

- **No colorimeter measurement of either device was found**, SDR, HBM or HDR.
- Portal marketing: about 800 nits, 155% sRGB in most listings, 400 nits in one retailer's. REPORTED, search snippets.
- Thor marketing: top 650 nits, bottom 550. REPORTED, search snippets.
- Linux distributions use nominal DCI-P3 marked "not measured", with 780 nits (ICNA3512) and 650 (ICNA3520) [S33]. CONFIRMED as config values, not as panel facts. The reviewer believed the values came from Android [S34].
- On the related Odin 3 Portal, a profile of 750 nits gave a black panel in an fp16 HDR game while 650 worked [S35]. REPORTED. Raising peak values can fail visibly.
- **Official AYN HDR statement**: only the changelog line above. AYN's product pages were unreachable.

## 4. HDR reports by use

| Use | Finding |
|---|---|
| Vulkan games, Thor | Ask for HDR10 and get SDR or washed-out output unless the app falls back to scRGB; the RetroArch fix was tested on both screens [S9][S10]. REPORTED |
| Vulkan games, workaround | Create a 10-bit swapchain, then call `ANativeWindow_setBuffersDataSpace` with BT.2020 PQ. Works on stock Thor [S2] and Portal [S5]. REPORTED |
| Streaming, Android | AYN's changelog confirms people do HDR streaming on the Thor [S4]. No Moonlight/Artemis report describing the actual picture was found |
| Streaming, Linux on Portal | AV1 10-bit with an HDR10 surface verified, on both panel types [S36]. REPORTED |
| Linux, Thor | Armada enables HDR, but many games don't see it and one looks washed out [S37]. REPORTED |
| Someone modifying stock Android to enable or fix HDR | **None found** |

Portal OTA notes: the changelog archive has no Portal page, so whether the Portal got the Thor's HDR fix is unknown.

## 5. Rooting from stock, and going back

### 5.1 Root without flashing

Both devices have **Run script as Root** in AYN's settings (Handheld / Odin / Thor Settings, sometimes under Advanced). It works on **unrooted** devices: it hands each line of the chosen file to AYN's root service `pservice`. REPORTED by several independent projects, with `uid=0` shown on Thor [S38][S39] and a stock-build Portal [S14]. One repository says it needs prior root [S40]; that contradicts the rest.

- Each line runs separately, and lines of about 256+ characters fail. Use one short line that starts a real script [S38][S39].
- All 64 Thors and 5 Portals in one dataset had SELinux permissive [S19]. REPORTED.
- **For us:** every "needs root" read below can probably be done this way, with no flashing, unlock or wipe. INFERRED.

### 5.2 Permanent root (Magisk)

| | Portal | Thor (QCS8550) |
|---|---|---|
| Bootloader as shipped | Unlocked/orange on owners' units, all 5 in the dataset [S19][S41] | Usually unlocked: **62 unlocked, 2 locked** of 64 [S19] |
| Unlock needed? | Not if unlocked | Not if unlocked |
| Data wipe? | **No** if unlocked | **No** if unlocked. **Yes, full factory reset** if locked and you run `fastboot flashing unlock` [S42] |
| Partition written | `init_boot`, active slot only | same |
| On-device route | O2P Tweaks EZ Root (Portal listed as confirmed) [S43]; The412Banner kit, tested end to end on a Portal [S18] | Not listed as tested by either tool |
| PC route | same as Thor | Dump `init_boot_a/b` with Run script as Root, patch in Magisk, `fastboot flash init_boot` [S42] |

LineageOS marks both devices `install_method: fastboot_unlocked`, and its instructions contain no unlock step. CONFIRMED [S11][S12].

Safe order (INFERRED from the sources above):
1. Check the lock state (section 7). **Stop if locked.**
2. Back up both slots of `boot init_boot vendor_boot dtbo vbmeta vbmeta_system recovery` and copy them to a PC, with checksums.
3. Patch the active slot's own `init_boot`. Never use someone else's image.
4. Flash the active slot only.

### 5.3 Going back to stock

1. **Undo root:** write the saved stock `init_boot` back, by fastboot or the tool's restore option. No wipe. REPORTED [S42][S43].
2. **Before any OTA:** restore stock first. A rooted Portal's update stopped with "Upgrade failed. code = 20"; after restoring, .130 to .338 installed and re-rooting worked [S18]. AYN's updates are patch updates that check `boot`, `init_boot` and `vendor_boot`. Whether a modified `dtbo` also blocks them is not stated; assume so (INFERRED).
3. **Full stock images:**
   - Thor: AYN's v1.0.0.492 OTA package is linked in the changelog archive, installed via Settings > System > Thor OTA > Local Update [S4]. An older `Thor_20251120_ota.zip` is reported on XDA; it may need `payload.bin` extracted and images flashed one by one [S42]. I did not download either.
   - Portal: **no public stock image found.** One developer captured build .130 but keeps the images private [S16]. Your own backup is the only sure restore path.
4. **EDL (last resort):**
   - No EDL package was found for either device [S41]. The DROIX package is for the plain Odin 2 only; don't use it.
   - One Thor owner says generic 8 Gen 2 firehose works, entered with both volume keys held while plugging in USB from power-off [S44]. Single report.

### 5.4 Partitions, AVB and risk

- Both devices are A/B, with separate `dtbo_a/b`. CONFIRMED in LineageOS config [S11][S12].
- Portal: `dtbo` is 24 MiB with 56 overlays, vbmeta flags are 0 (verification not disabled), and slot B was marked not bootable on the unit read [S41]. REPORTED. **Don't count on slot B as a fallback.**
- Thor: one unit used `dtbo` index 51 [S17]. REPORTED. A patcher must edit the entry the device really selects.
- Written by users: `init_boot` (both devices); `boot` and a DTB-patched `vendor_boot` on a Thor [S17]. LineageOS's normal install flashes `boot dtbo vbmeta vendor_boot recovery` on both [S11][S12].
- **No report of a hand-patched stock `dtbo` on either device was found.** Since patched `init_boot`, `boot` and `vendor_boot` start on unlocked units, it should too (INFERRED).
- `fastboot boot` starts a test kernel on the Thor without writing it [S17]; that doesn't by itself test a changed `dtbo` (INFERRED).
- Recoverable by fastboot: `boot dtbo vbmeta vendor_boot init_boot recovery`. **Never write** `abl xbl* uefi tz hyp devcfg aop* persist devinfo keystore` [S41].

## 6. Existing artifacts

| Artifact | What it gives |
|---|---|
| [LineageOS qcs8550-devicetrees](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees) | Buildable dts for Portal and Thor. No Portal VTDR6130 wiring seen in its history |
| [LineageOS cq8725s-devicetrees](https://github.com/LineageOS/android_kernel_ayn_cq8725s-devicetrees) | VTDR6130 node under the same name |
| LineageOS `android_kernel_ayn_qcs8550`, `-modules` | Kernel and display driver source |
| [TheMuppets odin2thor](https://github.com/TheMuppets/proprietary_vendor_ayn_odin2thor), [odin2portal](https://github.com/TheMuppets/proprietary_vendor_ayn_odin2portal) | Vendor blobs. Lists name Thor build 20261211 and Portal build 20260319. No stock dtbo seen |
| [OdinTools](https://github.com/langerhans/OdinTools), [ThorTune](https://github.com/androosio/thortune) | Saturation through SurfaceFlinger call 1022 and `persist.sys.sf.color_saturation`. No HDR features. CONFIRMED in source |
| [AYNTechnologies/u-boot](https://github.com/AYNTechnologies/u-boot) | The only AYN repository my search returned; no AYN Android kernel release found |

No public stock dtbo dump, decompiled stock dts, or raw `dumpsys` text was found for either device.

## 7. Not found / still unknown

"Plain adb" means expected to work from an unrooted `adb shell`. I could not test any of these. For "needs root", use Run script as Root, writing output to `/sdcard/Download`.

| Unknown | Command | Access |
|---|---|---|
| Thor variant | `getprop ro.soc.model; getprop ro.product.model; getprop ro.build.display.id` | plain adb |
| Lock and slot state | `getprop ro.boot.flash.locked; getprop ro.boot.verifiedbootstate; getprop ro.boot.slot_suffix` | plain adb |
| What stock Portal reports for HDR; whether this Thor matches [S1] | `dumpsys display \| grep -iE 'hdrCapabilities\|supportedColorModes\|uniqueId'` | plain adb |
| Which panel the Portal has | `dumpsys SurfaceFlinger \| grep -iE 'icna\|vtdr\|ch137\|panel'` | plain adb; may not print the name |
| Same, definitive | `cat /proc/cmdline /proc/bootconfig \| tr ' ' '\n' \| grep dsi_display` | needs root |
| Does HDR video switch the composer? | While HDR10 video plays: `dumpsys SurfaceFlinger \| grep -iE 'dataspace\|Dynamic\|range\|RGBA_1010102\|P010'` | plain adb |
| Is rotation forcing GPU or 8-bit composition? | Same moment: `dumpsys SurfaceFlinger \| grep -iE 'CLIENT\|DEVICE\|transform\|rot'` | plain adb |
| Stock HDR properties | `getprop \| grep -iE 'hdr\|wide_color\|wcg\|vendor.display'` | plain adb |
| Live panel properties: HDR, peak, DSC depth | `find /proc/device-tree/ -name 'qcom,mdss-dsi-panel-peak-brightness'`, then `xxd` the matches and their siblings | try plain adb (permissive SELinux may allow it), else root |
| Stock dtbo, both slots | `dd if=/dev/block/by-name/dtbo_a of=/sdcard/Download/dtbo_a.img` (repeat for `_b`) | needs root |
| Active dtbo entry | `getprop ro.boot.dtbo_idx`; else `grep dtbo_idx /proc/bootconfig` | plain adb first; else root |
| SELinux state | `getenforce` | plain adb |
| Backlight range and current level | `for f in /sys/class/backlight/*/; do echo $f; cat $f/max_brightness $f/brightness; done` | try plain adb, else root |
| Real SDR / HBM / HDR peak nits, gamut | No command. Needs a colorimeter | - |
| True panel bit depth (8, 8+FRC, 10) | No command. The DSC setting shows only the link depth | - |
| Thor Lite: OS build, panel properties, rooting | Same commands, on a Lite | as above |

## 8. Sources

- S1 https://github.com/mabencs/Dragon-Age-Origins-Recomp-Android-Duo/blob/HEAD/device/thor-profile.md
- S2 https://github.com/mabencs/Dragon-Age-Origins-Recomp-Android-Duo/blob/HEAD/docs/BUGS.md (BUG-025)
- S3 https://github.com/mabencs/Dragon-Age-Origins-Recomp-Android-Duo/blob/HEAD/STATUS.md
- S4 https://github.com/ChimeraGaming/AYN-OTA-Changelogs/blob/main/Thor.md
- S5 https://github.com/arcanite24/pinyon-shift/blob/HEAD/site/pages/renderer.md ("HDR")
- S6 https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/HEAD/qcom/display/display/dsi-panel-icna3512-1080p-dsc-cmd.dtsi
- S7 same repository, `qcom/display/display/dsi-panel-icna3520-1080p-dsc-cmd.dtsi`
- S8 same repository, `qcom/display/display/dsi-panel-ch13726a-amoled-video.dtsi`
- S9 https://github.com/Davey-Hughes/RetroArch/pull/101
- S10 https://github.com/libretro/RetroArch/pull/20246
- S11 https://github.com/LineageOS/lineage_wiki/blob/HEAD/_data/devices/odin2portal.yml
- S12 https://github.com/LineageOS/lineage_wiki/blob/HEAD/_data/devices/odin2thor.yml
- S13 https://github.com/batocera-linux/batocera.linux/blob/HEAD/board/batocera/qualcomm/sm8250/dts/qcom/sm8250-ayn-thorlite.dts (lists the same `icna3520` and `ch13726a,thor` panels)
- S14 https://github.com/asa07-salihg/AynRamScript/blob/HEAD/research/data/report_odin2portal_v90_1214.txt
- S15 https://github.com/bootible/bootible/blob/HEAD/docs/v2/research-ayn-thor.md
- S16 https://github.com/simonwjackson/korri/blob/HEAD/clients/android/firmware/odin2portal/ROLLBACK.md
- S17 https://github.com/lucker6/ayn-thor-gki/blob/HEAD/device/baseline/FINDINGS.md
- S18 https://github.com/The412Banner/Odin3Portal-Tools/blob/HEAD/README.md
- S19 https://github.com/daniel-h-0/thor-npu-kit/blob/HEAD/docs/FINDINGS.md
- S20 https://github.com/ROCKNIX/distribution/pull/3664
- S21 https://github.com/hashtagbasit/Zaviya/issues/91
- S22 https://github.com/armada-os/armada/pull/1021
- S23 https://github.com/LineageOS/android_kernel_ayn_cq8725s-devicetrees/blob/HEAD/moorechip/display/display/dsi-panel-vtdr6130-visionox-cog-1080p-dsc-cmd.dtsi
- S24 https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/HEAD/moorechip/display/display/kalama-sde-display-ayn-odin2-portal.dtsi
- S25 same directory, `kalama-sde-display-ayn-odin2-thor.dtsi`
- S26 https://github.com/hashtagbasit/Zaviya/pull/106
- S27 https://github.com/armbian/build/blob/HEAD/patch/kernel/archive/sm8550-7.2/0057_Chipone-ICNA35XX-panel.patch
- S28 https://github.com/Nova-Deck/os-build/blob/HEAD/kernel/patches/0531-drm-panel-icna35xx-use-the-portal-android-refresh-rate-setup.patch
- S29 https://github.com/LineageOS/android_device_ayn_odin2portal/blob/HEAD/proprietary-files.txt
- S30 https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/tree/HEAD/qcom/display/display
- S31 https://github.com/TheMuppets/proprietary_vendor_ayn_odin2thor/tree/HEAD/proprietary/vendor/etc/display
- S32 https://github.com/LineageOS/android_device_ayn_qcs8550-common/blob/HEAD/properties/vendor.prop
- S33 https://github.com/ArmadaOS-Freedom/armadaos-freedom/tree/HEAD/system_files/usr/share/gamescope/scripts/10-armada
- S34 https://github.com/armada-os/armada/pull/548
- S35 https://github.com/armada-os/armada/issues/948
- S36 https://github.com/hashtagbasit/Zaviya/pull/80
- S37 https://github.com/armada-os/armada/issues/284
- S38 https://github.com/daniel-h-0/thor-npu-kit/blob/HEAD/docs/LAB.md
- S39 https://github.com/asa07-salihg/AynRamScript/blob/HEAD/README.md
- S40 https://github.com/ChimeraGaming/AYN-OTA-Changelogs/blob/main/Extra/Scripts/Thor/README.md
- S41 https://github.com/kettlelinux/kettlelinux/blob/HEAD/docs/BOOT.md; second Portal unlock report: https://github.com/tdprinting/Ps-streaming-app-android/blob/HEAD/docs/HANDOFF.md
- S42 https://github.com/meltingscales/ayn-thor-root-guide/blob/HEAD/ayn-thor-root-guide.md
- S43 https://github.com/FeralAI/o2ptweaks.app/blob/HEAD/docs/EZROOT.md
- S44 https://github.com/dev-soragoto/dev-soragoto.github.io/blob/HEAD/content/posts/ayn-thor/index.md
