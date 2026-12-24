# PC setup for HDR streaming

For Moonlight on an Odin 2 Portal or Thor (Base, Pro or Max), with an RTX 4080 Super in the PC. Covers Windows and Linux hosts.

**Nothing here has been tested on these devices.** Numbers marked "starting point" are for you to adjust. Checked 2026-12-24.

## Real HDR or tone mapping?

- **SDR** is the ordinary, narrower brightness range. **PQ** is the brightness scale HDR10 uses, where each value stands for a number of nits.
- **Real HDR:** the screen shows highlights clearly brighter than normal white, with their detail intact.
- **Tone mapping:** a wide brightness range is squeezed to fit the screen. Every HDR screen does some, because games can go brighter than any panel.
- **The bad case** is squeezing everything into ordinary SDR on the way to the screen. The stream still says "HDR", but it looks flat or dim.

## Quick start

| Setting | Start with | Why |
|---|---|---|
| Resolution | **1920x1080** | See below |
| Codec | **HEVC** | Then compare AV1 |
| HDR | On, in Moonlight **and** on the PC | The host needs both, otherwise it sends SDR |
| Frame rate | 60 | Raise it once HDR looks right |
| Bitrate | 30 Mbps at 60 fps, 50 at 120 fps | Starting points |
| Frame pacing | Prefer lowest latency | Try Balanced if motion stutters |
| Handheld brightness | High | A low slider leaves little or no room for highlights |
| Game peak brightness | 800 (Portal), 650 (Thor top) | Starting points |
| Game normal white | 200 nits | Must be well below the peak |

If Moonlight has no **Enable HDR** checkbox, the device isn't telling apps it supports HDR10. Run HDR check before changing the PC.

## Resolution: why 1080p first

The panels are mounted in portrait, so a landscape stream has to be turned. The driver source lists compressed 10-bit pictures up to **1088 lines** as something the display hardware can turn. Larger ones probably go through the graphics chip, which may flatten HDR to SDR. One developer says the hardware route is 8-bit only, so 1080p isn't certain either. HDR check settles it ([research, section 3.3](research/02-android-hdr-stack.md)).

Both main screens are 1920x1080 in landscape, so 1440p or 4K can only add some smoothing. Try them after 1080p works, and go back if HDR looks flatter.

The Thor's bottom screen is 1240x1080. We found no evidence that its panel has extra HDR range, so judge HDR on the top screen.

## HEVC or AV1

The RTX 4080 Super can encode both in 10-bit. Moonlight's **Change codec settings** menu has "Prefer HEVC" and "Prefer AV1 (Experimental)".

- Start with **HEVC**. It is the simpler test, and Moonlight still labels AV1 experimental.
- Then try **AV1** at the same bitrate. Keep it if it looks cleaner and the decoding time is no worse.
- Never use H.264 for HDR. Moonlight only streams HDR in 10-bit HEVC or AV1.

A 10-bit stream doesn't guarantee a 10-bit screen. Every source we found shows an 8-bit link to the Thor's top panel, so expect some banding there.

## Bitrate

Moonlight's own formula gives 20 Mbps for 1080p60 and about 28 for 1080p120. It has no extra allowance for HDR, so the table starts higher.

1. Turn on **Show performance stats while streaming**.
2. Raise the bitrate in steps of 10-20 Mbps until the picture stops improving.
3. Step back if decoding time climbs, or if frames are dropped by the network.

Use Ethernet from the PC to the router, and 5 or 6 GHz Wi-Fi on the handheld.

## Refresh rate and frame pacing

| Screen | Rates found |
|---|---|
| Portal, ICNA3512 panel | 60, 90, 120, 144, 165 Hz in LineageOS; stock may differ |
| Portal, VTDR6130 panel | 60 and 120 Hz, from another device's files |
| Thor, both screens | 60 and 120 Hz, reported from a stock Thor |

- Make three numbers match: the PC display's refresh rate, Moonlight's frame rate, and the handheld's refresh rate.
- 60 or 120 fps is the safest choice on every screen.
- Cap the game's frame rate at the stream's rate if it can't hold steady.
- **Prefer lowest latency** shows frames as soon as possible. **Balanced** trades a little delay for smoother motion. **Prefer smoothest video** may add a lot of delay, by Moonlight's own description.

For NVENC (the video encoder in NVIDIA cards), leave Sunshine's preset at **P1**, the default and fastest. Sunshine's guide advises raising bitrate before raising the preset.

## Setting the right peak

Standard Moonlight never tells the PC how bright your screen is. Games therefore aim at whatever the **PC's display** claims. If that is far above your handheld's peak, highlights merge into flat white or the picture looks dim.

| Screen | Start at | Basis |
|---|---|---|
| Portal, ICNA3512 | 800 nits, **unverified** | Marketing says about 800. A Linux HDR profile uses 780, not measured |
| Portal, VTDR6130 | 700 nits, **unverified** | One owner quotes a factory peak of 736.9. The Thor's calibration file has the same number, so it may be a template and not this panel's peak |
| Thor top | 650 nits, **unverified** | Marketing figure, also used by a Linux HDR profile |

**No light-meter reading of either device was found.** These figures assume the slider is near maximum. Use lower ones if you play dimmer.

To adjust in a game with an HDR screen:

1. Set normal white (often "paper white") to about 200 nits.
2. Set the peak from the table.
3. Lower the peak if bright clouds or lamps lose detail. Raise it if highlights look dull.
4. If the game shows a logo that should *just* disappear, adjust while looking at the **handheld**, not the PC monitor.

## Windows host

**Requirements:** HDR turned on in Settings > System > Display, for the display being captured. Sunshine calls HDR officially supported on Windows, and NVIDIA GPUs with 10-bit HEVC or AV1 encoding qualify ([guide][sun-hdr]).

### Sunshine, with a real monitor or dummy plug

1. Turn HDR on for that display.
2. Set it to 1920x1080 and your chosen refresh rate.
3. Start a stream with HDR on in Moonlight.
4. Stream the free **Windows HDR Calibration** app, and calibrate while looking at the handheld. Save it as a separate profile. Sunshine recommends this too.
5. Set the peak in each game as well. Not every game uses the Windows value.

### Apollo, with its virtual display

Apollo creates a display that matches the handheld. It says HDR generally works on Windows 11 24H2 and starts with 23H2 ([README][apollo]).

**Peak trap:** its virtual display declares about **3805 nits**, decoded from its source. Games that trust it will aim far too bright. Run Windows HDR Calibration *on the virtual display* while streaming, then check each game's own slider. That this fully corrects the value is our deduction, not a test.

## Linux host (including CachyOS)

**HDR with an NVIDIA card can work, but it is experimental.** Use a recent Sunshine, KDE Plasma on Wayland, and **KMS capture**, which reads the finished picture from the Linux graphics driver.

| Piece | State on 2026-12-24 |
|---|---|
| Sunshine HDR on Linux | "Experimentally supported" ([guide][sun-hdr]) |
| NVIDIA HDR encoding | **Fixed and extended** in [v2026.906.222525][sun-906] through [PR #5315][sun-5315]. Use that version or newer. We found no test on the PR page showing that the output is truly 10-bit |
| Proof it works | One CachyOS user with an RTX 5090, KMS capture and Plasma's calibration tool confirmed the expected HDR range after the fix ([issue #5298][sun-5298]). REPORTED, and not your card |
| KMS capture | Reads HDR state and brightness data from the display ([source][sun-kms]) |
| KMS capture's future | Sunshine says it "will soon be phased out" in favour of portal capture ([source][sun-trouble]). On KDE, portal capture currently has no HDR, so check before you update |
| KWin direct capture and portal capture on KDE | **No HDR.** KWin 6.8.4's screen-sharing code offers only 8-bit formats ([source][kwin-cast]) |
| X11 and NvFBC capture | No HDR, according to Sunshine |
| Apollo on Linux | **Not suitable.** Its virtual display is Windows-only, and its NVIDIA path is the older 8-bit (NV12) one ([source][apollo-cuda]) |
| Virtual or headless HDR display on NVIDIA | One guide's author couldn't enable HDR without a real HDMI 2.1 connection ([guide][headless]). REPORTED |

Two things may confuse you:

- Sunshine's guide still lists only Intel and AMD for Linux HDR. The release notes and source are newer.
- A Sunshine contributor said older NVIDIA builds sent an 8-bit picture **labelled** as 10-bit HDR. An "HDR" label alone proves nothing.

### Steps

1. Install Sunshine v2026.906.222525 or newer from a normal package. The AppImage and Flatpak versions can't do KMS capture. KMS capture needs the `cap_sys_admin` permission ([configuration guide, "capture"][sun-capture]).
   - On Arch, LizardByte (Sunshine's maker) has its own [package repository][sun-pacman]. Its package already includes CUDA, NVIDIA's GPU computing support, which Sunshine uses to encode straight from graphics memory. We haven't tried it on CachyOS.
   - If you build Sunshine yourself or use the AUR, install the CUDA Toolkit **before** building. Adding it later does nothing ([guide][sun-cuda]).
2. Connect a real HDR monitor or TV. A dummy plug may work, but the reports are unclear.
3. In Plasma, open System Settings > Display, turn HDR on, and run its HDR calibration.
4. In Sunshine's settings, set:

   ```
   capture = kms
   encoder = nvenc
   ```

5. Optional: tell Plasma your handheld's peak. Find the display's name with `kscreen-doctor -o`, then replace `HDMI-A-1`:

   ```
   kscreen-doctor output.HDMI-A-1.maxBrightnessOverride.800
   ```

   To undo it:

   ```
   kscreen-doctor output.HDMI-A-1.maxBrightnessOverride.disable
   ```

   The command exists in KDE's source. That games then aim at this value is our deduction.
6. Start the game with HDR on. Common Proton-GE and CachyOS options, from community reports, are:

   ```
   PROTON_ENABLE_WAYLAND=1 PROTON_ENABLE_HDR=1 %command%
   ```

   Older NVIDIA drivers (before 595.58.03) reportedly need an extra HDR layer for Vulkan, the graphics system many games use.
7. Set the peak and normal white in the game too.

Two known KMS problems, both from Sunshine's [troubleshooting page][sun-trouble]:

- **The stream is black on an NVIDIA card:** you may need `nvidia_drm.modeset=1` on the kernel command line.
- **Some windows flicker or vanish on Plasma 6.5 or newer:** KWin's overlays can interfere with KMS capture. Setting `KWIN_USE_OVERLAYS=0` for KWin may turn them off, at some cost in efficiency.

If Linux HDR won't start, test the same game from Windows. That shows whether the PC or the handheld is at fault.

## Forks that send the screen's peak

`moonlight-vplus` with `foundation-sunshine` can send the handheld's peak to the PC. We read that part of the code but haven't reviewed either for security, so we don't recommend them as a first step.

## Problems

| You see | Try |
|---|---|
| Grey and washed out | Check HDR is on in both Moonlight and the PC. Then run HDR check |
| Correct colours, dull highlights | Raise the handheld's slider, and set normal white lower than the peak. See [brightness](brightness.md) |
| Bright areas are flat white | Lower the game's peak |
| Whole picture too dark | Raise the slider, then normal white |
| Good at 1080p, flat at 4K | Stay at 1080p. This fits the rotation limit above |
| Flat at 1080p too | Compare the paths in HDR Lab, then consider the patched Moonlight |
| Bands in skies | Raise the bitrate. Some may remain on the Thor |
| Stutter | Match all three refresh rates, then try Balanced |

Screenshots can't settle any of this. Android converts them to SDR.

## Sources

Moonlight settings and bitrate formula: moonlight-android commit `4a73faff`. Panel, peak and virtual display figures: [01](research/01-devices.md), [02](research/02-android-hdr-stack.md), [03](research/03-linux-and-panels.md) and [04](research/04-apps-verification-safety.md). Proton options and driver note: search summaries of community threads and the Arch Wiki, not opened directly. Microsoft's pages couldn't be opened either.

[sun-hdr]: https://github.com/LizardByte/Sunshine/blob/75d5886528dd11aece7153979f2592e2a3bd3621/docs/getting_started.md#hdr-support
[sun-capture]: https://github.com/LizardByte/Sunshine/blob/75d5886528dd11aece7153979f2592e2a3bd3621/docs/configuration.md#capture
[sun-cuda]: https://github.com/LizardByte/Sunshine/blob/75d5886528dd11aece7153979f2592e2a3bd3621/docs/getting_started.md#linux
[sun-trouble]: https://github.com/LizardByte/Sunshine/blob/75d5886528dd11aece7153979f2592e2a3bd3621/docs/troubleshooting.md#kms-streaming-fails
[sun-pacman]: https://github.com/LizardByte/pacman-repo
[sun-906]: https://github.com/LizardByte/Sunshine/releases/tag/v2026.906.222525
[sun-5315]: https://github.com/LizardByte/Sunshine/pull/5315
[sun-5298]: https://github.com/LizardByte/Sunshine/issues/5298
[sun-kms]: https://github.com/LizardByte/Sunshine/blob/75d5886528dd11aece7153979f2592e2a3bd3621/src/platform/linux/kmsgrab.cpp#L1434
[kwin-cast]: https://github.com/KDE/kwin/blob/v6.8.4/src/plugins/screencast/screencaststream.cpp
[apollo]: https://github.com/ClassicOldSong/Apollo/blob/adc5c5a0bd80831ce495434bb16aee2cd4175fb8/README.md
[apollo-cuda]: https://github.com/ClassicOldSong/Apollo/blob/adc5c5a0bd80831ce495434bb16aee2cd4175fb8/src/platform/linux/cuda.cpp#L123
[headless]: https://gist.github.com/HarryAnkers/8dbf551d66f00e8156ef4dd2b2b090a0
