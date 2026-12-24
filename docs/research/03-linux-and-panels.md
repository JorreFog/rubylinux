# Linux kernel side: panels and HDR (Odin 2 Portal, Thor)

> **Background as of 2026-12-24.** The [main README](../../README.md) wins where they differ.

Researched 2026-12-24. Source reading only: nothing here was built, booted or measured by us.

**Tags.** CONFIRMED: I read the source, so the *source says this*. REPORTED: someone else's claim or measurement. INFERRED: my reasoning.

## 1. Verdict: is this real HDR hardware?

| Panel | Link depth in known sources | Range above normal maximum | Verdict |
| --- | --- | --- | --- |
| Portal, Chipone ICNA3512 | Linux 8-bit; LineageOS 10-bit; stock unknown | Suggested, unverified (section 2.1) | **Best candidate for real HDR**, because LineageOS drives it at 10-bit |
| Portal, Visionox VTDR6130 (some newer units) | 8-bit | Register range exists above the 3413 cap; effect not known | HDR by tone mapping only, on present evidence |
| Thor top, Chipone ICNA3520 | 8-bit in every source | Likely: +73% panel power on the related Odin 3 | HDR by tone mapping only, on present evidence |
| Thor bottom, ChipWealth CH13726A | 8-bit, uncompressed | None found | Treat as SDR / wide gamut |

**The user's belief is plausible for the ICNA3512 Portal, partly right for the Thor top screen, and unsupported for the Thor bottom screen.**

### For
- A vendor document we can't reproduce suggests about 800 nits normally and about 1000 nits in a high-brightness mode (HBM) for a similar panel. Unverified.
- LineageOS drives the Portal at 10 bpc / 10 bpp and writes HDR-related registers.
- Linux stops at brightness code 3413 of 4095, so the top of the range is unused.
- An OLED with SDR white at 200 nits and a 750-nit peak already has about 3.7x highlight headroom. HBM is not needed for a visible HDR effect. INFERRED.
- Armada OS already ships HDR on the Portal and the Thor top screen (section 4).

### Against
- The suggested high-brightness figure is only about 1.25x the normal one. With the slider at maximum, an **SDR** white already uses nearly all of the light. An HDR picture still has headroom there, because its normal white (for example 203 nits) sits well below the peak.
- Only the ICNA3512 has any evidence of a 10-bit link, and no Linux tree uses it.
- Nothing ties that document to the panel AYN fitted, and no public source shows that the panel decodes PQ.
- The 420-nit HDR properties on the Thor are a Qualcomm template value, so they prove nothing about the panel.
- **No light-meter measurement of either device was found.** The only related data are a brightness-curve fit and a power reading (section 2.1, 2.3).

## 2. Panels

Pinned sources used below:

| Short name | Repository and commit |
| --- | --- |
| ROCKNIX | `ROCKNIX/distribution` @ `9990fefc4789bbc56d4642f8020efb2f58851d38` |
| Armada | `armada-os/armada` @ `840e62fbee748ea64559217fa8a837ef7bd19662` |
| Batocera | `batocera-linux/batocera.linux` @ `cae6b1ec551ea21729217f3bbf2f3db076305eb4` |
| Armbian | `armbian/build` @ `64bb57ec76dd282a621f4e6f0764ad82aadcc4fe` |
| Mainline | `torvalds/linux` @ `82b2a2eebcde98efd5791b269cb9b037b57da4f9` (7.4-rc) |
| LineageOS DT | `LineageOS/android_kernel_ayn_qcs8550-devicetrees` @ `a4c9c5429e88f03e865e1b9ee1830e5d72408693` |

Link pattern: `https://github.com/<repo>/blob/<commit>/<path>#L<line>`. Main files:

- [ROCKNIX ICNA35XX patch](https://github.com/ROCKNIX/distribution/blob/9990fefc4789bbc56d4642f8020efb2f58851d38/projects/ROCKNIX/devices/SM8550/patches/linux/0057_Chipone-ICNA35XX-panel.patch) (line numbers below are lines of the patch file). Armbian (`patch/kernel/archive/sm8550-7.2/`) and Batocera (`board/batocera/qualcomm/sm8550/linux_patches/`) carry a patch with the same name.
- [Mainline ICNA35xx driver](https://github.com/torvalds/linux/blob/82b2a2eebcde98efd5791b269cb9b037b57da4f9/drivers/gpu/drm/panel/panel-chipone-icna35xx.c) and [CH13726A driver](https://github.com/torvalds/linux/blob/82b2a2eebcde98efd5791b269cb9b037b57da4f9/drivers/gpu/drm/panel/panel-chipwealth-ch13726a.c)
- [LineageOS ICNA3512 dtsi](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/a4c9c5429e88f03e865e1b9ee1830e5d72408693/qcom/display/display/dsi-panel-icna3512-1080p-dsc-cmd.dtsi) and [ICNA3520 dtsi](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/a4c9c5429e88f03e865e1b9ee1830e5d72408693/qcom/display/display/dsi-panel-icna3520-1080p-dsc-cmd.dtsi)

Settings as used by Linux. All CONFIRMED:

| | Portal ICNA3512 | Portal VTDR6130 | Thor top ICNA3520 | Thor bottom CH13726A |
| --- | --- | --- | --- | --- |
| Resolution | 1080x1920 | 1080x1920 | 1080x1920 | 1080x1240 |
| Mode | command | command | command | **video** |
| Lanes / format | 4 / RGB888 | 4 / RGB888 | 4 / RGB888 | 4 / RGB888 |
| DSC bpc / bpp | 8 / 8 | 8 / 8 | 8 / 8 | **no DSC** |
| DSC slices | 2 x (540x20) | 2 x (540x12) | 2 x (540x12) | n/a |
| Refresh | 120, 60 (ROCKNIX); 165 only (mainline) | 120, 60 | 120, 60 (ROCKNIX); 120 only (mainline) | 60 (LineageOS base); mainline lists 120 and 60 |
| Horizontal fp/sync/bp | 156/1/23 | 44/10/100 | 24/1/24 | 28/4/36 |
| Vertical fp/sync/bp, 120 Hz | 412/1/15 | 18/4/14 | 28/1/28 | 16/4/8 |
| Vertical fp, 60 Hz | 2760 | 1974 | 2006 | 16 |
| Brightness | 0x51, 16-bit | 0x51, 16-bit | 0x51, 16-bit | 0x51, **8-bit, 0 to 255** |
| Highest code sent | 3413 (ROCKNIX) | 3413 | 3413 (ROCKNIX) | 255 |
| 0x53 | `E0` | `20` | `E0` | not written |

The mainline ICNA35xx driver exposes a sysfs range of 0 to 4096 (L343). ROCKNIX keeps that range but maps it through a table that ends at 3413.

### 2.1 Portal, ICNA3512

**Linux init sequence** (ROCKNIX patch L201 to L264, CONFIRMED). In order:

```
9C A5 A5 | FD 5A 5A                        unlock
53 E0 | 35 00                              control display, tearing effect on
sleep out, wait 120 ms
9F 0F: CE 22
9F 01: B3 <timing bytes>
9F 07: B5, D9, CE (120 Hz)  or  B2, D3, CB (60 Hz)
48 30 (120 Hz)  or  48 00 (60 Hz)
DSC PPS packet, wait 20 ms, display on
```

It writes no gamma, colour-matrix or HDR register. Bytes for B2 to D9 are in the patch. Their meaning is unknown to me except where noted below.

**What LineageOS does differently** (CONFIRMED; the file was added by a LineageOS developer in April 2026 and is *not* proven to equal AYN's stock dtbo):

| Item | Value | Line |
| --- | --- | --- |
| HDR properties | enabled, peak 7864300 (786 nits), black 3515 | L48 to L52 |
| DSC | **10 bpc / 10 bpp**, version 0x12, one 1080x20 slice | L156 to L162 |
| DSC registers | `C6 11 88`, then the PPS in `C7`, `C8`, `C9` | L120 to L123 |
| Group 14 ("CE Control" and others) | `B5 61` "HDR Control", `B6 01` "HDR Dimming Control", plus contrast, edge, paper mode | L125 to L132 |
| Group 7 `E5 ...` | "PWM HBM Area Control" | L116 to L117 |
| Brightness maximum | 3515 | [board file L7](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/a4c9c5429e88f03e865e1b9ee1830e5d72408693/moorechip/display/display/kalama-sde-display-ayn-odin2-portal.dtsi#L7) |

The "HDR" names are comments in that file. What those registers do to the picture is not known from any public source.

**Evidence that stock differs.** The Android agent's report (`02-android-hdr-stack.md`, sections 2.2 and 6) cites a Portal reporting 420 nits peak, not 786. So the stock tree probably has different HDR properties, and **the stock DSC depth is unknown**. Do not assume stock Android already sends 10 bits.

**Luminance.** A vendor document we can't reproduce suggests about 800 nits at the normal maximum and about 1000 nits in a high-brightness mode, for a panel that looks similar. **Unverified**, and not tied to AYN's panel by any part number.

**Correction:** this page first compared such figures with the 917.7 nits in a Portal colour calibration file. That file is from an AYANEO Pocket EVO (`02-android-hdr-stack.md`, section 2.2), so it does not support any figure for the Portal.

**Brightness curve.** The ROCKNIX patch (L483 to L494) says luminance follows (code/4096)^2.2, "measured" on the Odin 3 and Odin 2 Portal, and that 3413 is only the ceiling in vendor Android trees: "The DDIC does not enforce it: on the Odin 3, white-screen panel power at DBV 4095 is 73% above DBV 3413." REPORTED. No raw data is given, and power is not luminance.

### 2.2 Portal, VTDR6130

Some newer Portals have this Visionox panel and stay black with the ICNA3512 device tree. REPORTED by several owners: [Armada #845](https://github.com/armada-os/armada/issues/845), [ROCKNIX PR #3664](https://github.com/ROCKNIX/distribution/pull/3664) (open).

- Driver: Armada `packages/kernel/patches/1304-*` and `1308-drm-panel-vtdr6130-add-odin2portal.patch`; device tree `packages/kernel/dts/qcs8550-ayn-odin2portal-vtdr6130.dts`. CONFIRMED.
- Init: `03 01`, `35 00`, `53 20`, `51 04 00`, `59 09`, `6C`, `6F 02`, `70 <PPS>`, `72 00`, then vendor pages. No register is identified as HDR. CONFIRMED.
- The 8/8 DSC setting comes from the stock Android node, according to issue #845. REPORTED. The image is dark below about code 100. REPORTED.

**Every deliverable must detect which panel is fitted before changing anything.**

### 2.3 Thor top, ICNA3520

- Init (ROCKNIX patch L266 to L317, CONFIRMED): unlock, `53 E0`, `35 00`, sleep out, 120 ms, `48 00|10`, page 0 `B3`, page 1 `B2 00`, page 13 `B2 27, B6 03, BB 01, B2 24`, PPS, 20 ms, display on. No register is identified as HDR.
- LineageOS also uses DSC 8/8 (L118 to L119), a 420-nit template peak (L48 to L52) and a 3413 brightness maximum. CONFIRMED.
- Thor Lite (SM8250) uses the same controller. Its [Android tree](https://github.com/Onefac/android_kernel_ayn_sxr2130p) caps it at 3310. CONFIRMED.
- Whether it accepts 10-bit DSC is **unknown**.
- Predicted gain from 3413 to 4095 is about 1.49x if the 2.2 curve holds. INFERRED.

### 2.4 Thor bottom, CH13726A

- Init (mainline driver, `ch13726a_on()` from L60, CONFIRMED): `F0 50`, `B9 00`, sleep out, display on. Nothing else.
- `.bpc = 8` (L160), `.max_brightness = 255` (L237), RGB888 (L282).
- The [LineageOS dtsi](https://github.com/LineageOS/android_kernel_ayn_qcs8550-devicetrees/blob/a4c9c5429e88f03e865e1b9ee1830e5d72408693/qcom/display/display/dsi-panel-ch13726a-amoled-video.dtsi) has **no** HDR property. CONFIRMED.
- The stock colour file does contain an HDR mode for this panel, but with the same numbers as the top panel, so it looks copied (`02-android-hdr-stack.md`, section 2.2).

### 2.5 Other devices with these controllers

No phone using ICNA3512 or ICNA3520 was found. The ICNA3512 is also used in the AYANEO Pocket EVO, Pocket DS (top) and Mangmi Pocket Max (ceiling 3515); the ICNA3520 in the Odin 3; the VTDR6130 in the Retroid Pocket 6 and Odin 3 Portal. CONFIRMED from the Armada profiles and ROCKNIX patch.

## 3. HDR in mainline drm/msm

Paths are under `drivers/gpu/drm/` at the mainline commit above.

| Feature | State | Where |
| --- | --- | --- |
| 10-bit scanout | `ARGB/XRGB2101010` only. **`ABGR/XBGR2101010` missing**; Vulkan HDR10 swapchains commonly use it | `msm/disp/dpu1/dpu_plane.c` L65 to L66 |
| `HDR_OUTPUT_METADATA`, `Colorspace`, `max bpc` | Not used anywhere in `msm/` | grep, no hits |
| GAMMA_LUT and CTM | Present on the CRTC. No DEGAMMA_LUT | `dpu_crtc.c` L1941 to L1948 |
| Per-plane colour pipeline (`drm_colorop`) | Not used in `msm/` | grep, no hits |
| Dithering | Only for 6-bit panels, so 10-bit content is cut to 8 bits without dither | `dpu_encoder.c` L387 to L411 |
| 10 bpc DSC on DSI | Accepted (8, 10, 12) | `msm/dsi/dsi_host.c` L1892 to L1906 |
| RGB101010 on DSI | Accepted from controller 6G v2.1.0; warns if DSC is used without widebus | `dsi_host.c` L1738 to L1756 |
| DSC rate-control table | Always `DRM_DSC_1_1_PRE_SCR` | `dsi_host.c` L1914 |

SM8550 and SM8250 behave the same in the rows above, except that I did not check the SM8250 DSI controller version against the RGB101010 rule. Other panels already use 10 bpc DSC in mainline (`panel-novatek-nt36536.c` L283, `panel-visionox-rm692e5.c` L402, `panel-raydium-rm69220.c` L393), so the path itself is established.

**DSC trap for 10-bit.** I decoded the LineageOS PPS: 10 bpc, 10 bpp, and its 15 rate-control ranges equal the kernel's `rc_parameters_1_2_444` 10/10 row (`display/drm_dsc_helper.c` L624), not the `PRE_SCR` row (L414) that msm always picks. The last four ranges differ. Its `first_line_bpg_offset` is 13; the tables have 15 and 12. The panel must receive the same parameters the encoder uses, otherwise the picture corrupts. Sending the kernel's own PPS packet may be enough, as at 8/8 today, but this is untested.

### What compositors need

- **gamescope**: an HDR profile in Lua plus, on these EDID-less panels, a synthesized EDID. The panel keeps receiving ordinary gamma 2.2; gamescope maps PQ into it. Valve's own Steam Deck OLED profile works the same way (`eotf = gamma22`, 1000 nits). CONFIRMED. No HDR connector property is needed for this route.
- **KDE KWin**: requires `HDR_OUTPUT_METADATA`, a `Colorspace` property with BT.2020, and an EDID that advertises PQ and BT.2020. CONFIRMED in [`drm_output.cpp`](https://github.com/KDE/kwin/blob/master/src/backends/drm/drm_output.cpp) L221 to L234 on master, read 2026-12-24. For internal panels without that, KWin has a separate `Edr` capability (L256), which I did not investigate.
- **wlroots**: not established. The GitHub copy I read has no HDR code but looks like an outdated mirror.

These panels do not decode PQ as far as any source shows. Advertising PQ on the connector to satisfy KWin, without converting to gamma 2.2 in the kernel or display engine, would give wrong colours. INFERRED.

### What a kernel patch must add

Ordered by value for risk:

1. **8-bit dithering** for these panels. Small, no panel risk. Armada `0049` does it for the Thor; the Odin 2 Portal does **not** have it enabled.
2. **`ABGR/XBGR2101010`** scanout. Armada `0076`.
3. **Colour pipelines** (per-plane IGC and 3D LUT through LUTDMA) so HDR games skip GPU composition. Armada `0068` to `0070`, `0077`, `0077a`, `0077b`; SM8250 in `0113`.
4. **10 bpc / 10 bpp DSC for the ICNA3512 only.** New work; no Linux tree has it. Needs the panel descriptor, the matching rate-control table, probably the `C6` to `C9` registers, about 25% more link bandwidth, and dithering switched off.
5. **Brightness above 3413**, only while HDR is active and time-limited. New work. It raises power, heat and OLED wear, so it needs measurement first.

## 4. Existing work: Armada OS already ships HDR here

This changes the plan: the Linux side is mostly *improving* existing work, not starting it.

| Device | Profile | Origin of the number |
| --- | --- | --- |
| Odin 2 Portal (ICNA3512) | 780 nits peak, 390 average | Commit `4f7ed12`; no measurement given |
| Thor, **top screen only** | 650 / 650 nits, black 0.002 | Reuses the Odin 3 profile, commit `b2b914c`; no measurement given |
| Odin 2 Portal (VTDR6130) | **HDR off**: `ARMADA_HDR_NITS=0` | `ayn-odin-2-portal-v2-display.conf` |
| Thor Lite | no HDR setting | `ayn-thor-lite.conf` |

- Profiles: `system_files/usr/share/gamescope/scripts/10-armada/ayn.icna3512.oled.lua` and `ayn.icna3520.oled.lua`. The Portal file says its colorimetry is "nominal DCI-P3, not measured". CONFIRMED.
- [Release notes](https://github.com/armada-os/armada/releases): Thor HDR in 20260907, Portal HDR in 20261010, also direct scanout of HDR games on SM8550 in 20261010. REPORTED.
- Gamescope changes: `packages/gamescope/patches/` 0002 to 0006, 0010, 0017, 0021, 0037, 0038.
- Limits: 8-bit link, capped at code 3413, and the README calls the system "prototype software" whose bootloader changes "can brick a device".
- One downstream project turned HDR off by default on the Odin 3 because the overlay harmed frame pacing ([pocknix-odin3-support](https://github.com/arcadematicas/pocknix-odin3-support), `docs/HDR-OFF-POR-DEFECTO-2026-10-11.md`). REPORTED.
- I found no independent user report on how Portal or Thor HDR looks.

## 5. Distributions

| System | Devices | State | HDR | Where a kernel patch goes |
| --- | --- | --- | --- | --- |
| **Armada OS** | Portal (both panels), Thor, Thor Lite | Frequent releases; self-described prototype | **Yes** | `packages/kernel/patches/` plus `series` and `PATCHES.md`; built by `packages/kernel/build.sh` (kernel 7.2.6) |
| **ROCKNIX** | Portal, Thor, Thor Lite; VTDR6130 Portal pending | Active; the origin of most drivers used elsewhere | None found | `projects/ROCKNIX/devices/SM8550/patches/linux/` (kernel 7.3.5) or `SM8250/` (7.2); `make SM8550`; PR to `next` |
| **Batocera** | Portal since v42, Thor in v43 (REPORTED, project wiki) | Active | None found | `board/batocera/qualcomm/sm8550/linux_patches/` (kernel 7.4) |
| **Armbian** | `ayn-odin2portal`, `ayn-thor` | Community-supported (`.csc`) | None found | `patch/kernel/archive/sm8550-7.2/` |
| **Mainline** | Portal and Thor device trees and panel drivers merged | Portal panel at 165 Hz only | None | Patch series to dri-devel, linux-arm-msm and freedreno |
| **postmarketOS** | No port found in searches | Unknown | n/a | n/a |

Smaller projects seen: Nova-Deck and retroforge-linux `os-build`, Kettle Linux, pocknix, Thorch. AYN is also reported to publish its own Linux images; I did not verify that.

**Recommendation.** Target Armada first for a working result. Send items 1 and 2 from section 3 to ROCKNIX, which has no HDR groundwork. Keep 10-bit DSC as a separate experimental patch, and only for the ICNA3512.

## 6. Unknowns and how to settle them

Android commands need root unless noted. Read-only unless marked.

| Question | Command or test |
| --- | --- |
| Which panel is fitted? | `find /proc/device-tree/ -name qcom,mdss-dsi-panel-name -exec cat {} \; -exec echo \;` lists every *compiled-in* panel. The active one: `ls /sys/kernel/debug \| grep mdss_dsi` or `cat /proc/cmdline /proc/bootconfig \| tr ' ' '\n' \| grep -i dsi` |
| **Does stock Android send 10-bit to the ICNA3512?** (most important) | `find /proc/device-tree/ -name 'qcom,mdss-dsc-bit-per-*' -exec echo {} \; -exec xxd {} \;` and read the node of the active panel |
| Stock peak and brightness cap | Same `find` with `qcom,mdss-dsi-panel-peak-brightness` and `qcom,mdss-dsi-bl-max-level` |
| Peak nits without root | `adb shell dumpsys display \| grep -i hdr` (gives the claim, not the light output) |
| Real luminance at codes 3413, 3515, 4095 | Colorimeter on a 10% and a 100% white patch. **Writes brightness**; seconds only |
| Does the current link show 8-bit steps? | 10-bit grey ramp with dithering off, looked at closely |
| Linux connector and plane state | `cat /sys/kernel/debug/dri/*/state`; `modetest -M msm -c -p` |
| Linux brightness range | `cat /sys/class/backlight/*/max_brightness` |
| Does the ICNA3520 accept 10-bit DSC? | Test kernel with 10/10 DSC on the Thor top screen. **Changes panel setup**; a wrong value gives a corrupt or black screen |
| VTDR6130 above code 3413 | Colorimeter sweep. On the Odin 3 Portal, brightness reportedly stops rising at 84% of the range |
| Thor bottom peak | Colorimeter at 255 |

## 7. Limits of this research

- `rocknix.org`, `android.googlesource.com` and one kernel mailing-list mirror could not be opened from here.
- I found no kernel patch for 10 bpc on these panels, and no msm colour-pipeline series upstream. A web search is weak evidence for the second; check Patchwork before starting.
- Armada's patches describe themselves as verified on hardware. I read them; I did not test them.
