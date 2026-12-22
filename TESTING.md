# Test ledger

Environment for everything below unless a row says otherwise: Ubuntu 24.04 container, 4 vCPU Xeon
2.1 GHz shared with other builds, no GPU, no DRM device, no KVM. **No result here is from physical
CachyOS hardware.** Kernel tests run linux-cachyos in QEMU with software CPU emulation (TCG).

## Upstream baseline (unmodified `d2541088`, Linux)

| Command | Outcome |
| --- | --- |
| `cargo test -p butterpollo-config -p butterpollo-crypto -p butterpollo-input-policy` | passed: 32 + 92 + 311 (crate order as built) |
| `cargo test -p butterpollo-media-policy` | passed: 1699, 4 ignored by upstream |
| `cargo test -p butterpollo-session` | passed: 1483, 1 ignored by upstream |
| `rust/web`: `npm ci && npm run build` | passed |
| `rust/web`: `node --test *.test.mjs` | passed: 842 of 842 |

## Integration rig

| Command | Outcome |
| --- | --- |
| `tests/linux/check-session.sh` (headless sway, PipeWire null sink) | passed: picture moves, 440 Hz tone measured |

## Virtual display crate (userspace fake, no kernel module)

| Command | Outcome |
| --- | --- |
| `cargo test -p rubylight-linux-vdisplay` | passed: 8 unit tests, 1 doc test. Simulated: the fake backend stands in for the driver |

## Capture, conversion and encoding crates

| Command | Outcome |
| --- | --- |
| `cargo test -p rubylight-linux-convert` | passed: 6 (portable, AVX2 and AVX-512 agree bit for bit), 2 measurements ignored |
| `cargo test -p rubylight-linux-wlcapture` | passed: 4 |
| `examples/probe.rs` with `tests/linux/motion.c`, 1080p60, sway 1.9 (wlr-screencopy) | passed: 0 repeated, 0 missed, pictures arrive 1.8 ms after the compositor's time |
| the same with Arch's sway (ext-image-copy-capture-v1) | passed: 0 repeated, 0 missed, 1.8 ms |
| `cargo test -p rubylight-linux-encode` | passed: 8 (AC3 and E-AC3 round trips). Decoded with FFmpeg: H.264 (slices, 10 bit, 4:4:4), HEVC and AV1 with HDR10 |
| `cargo test -p rubylight-linux-graphics --lib` | passed: 157, 3 ignored (hardware). Mostly upstream's own tests of the reused modules; new ones for timers, telemetry, images, windows, journal locks |
| `cargo test -p rubylight-linux-desktop --lib` | passed: 3 (recorded sway and Hyprland answers; the KWin script has not run in KWin yet) |
| capture into GPU buffers; VA-API, NVENC, Vulkan and Quick Sync encoding | not run: no GPU |

Again at 04:16 on the merged branch: `rubylight-linux-encode` passed 10, 2 ignored; `-wlcapture` passed 7. The conversion
shader for NVENC and Vulkan gives the exact codes on FFmpeg 6.1 and 9.1 with a software Vulkan driver (lavapipe), without a
message from Khronos' validation layer. **Not run:** NVENC, CUDA, and importing a real GPU's buffer.

Valgrind over the encode crate's test program (04:54 to 04:59; sound, lost picture, panic, slices, refused settings, bitrate
change; stopped before the last test had ended, so no leak summary for it): no invalid access and no uninitialised value from our code. x265
itself reads 8 bytes past its own buffers in its vector code, and x264 reports values that this one test leaves unwritten on
purpose (it draws every third sample).

## Hosts compared, and Nightjar

[BENCHMARKS.md](BENCHMARKS.md) has the numbers. Nightjar 8.0.1 (unmodified, software decoder) showed 59.9 to 60.1 new pictures
a second in the last six complete streams with vsync off. **One further start of Nightjar crashed** (04:41): its bundled SDL 3 used a missing
PipeWire buffer in `PIPEWIRE_PlayDevice` (`SDL_pipewire.c:964`) before it had paired. The fault is in the client's library, not
in the host. Seen once; not reproduced on purpose.

## Console and browser streaming

| Command | Outcome |
| --- | --- |
| `console.cjs`: every console page in Chromium, desktop and phone size, with the Linux wording | passed: 28 of 28 pages |
| `webrtc.cjs`: Chromium signs in, picks H.264 at 720p, starts the desktop | passed: moving picture and sound, no packet lost. 40 fps with the PC full of other builds; rate to be repeated |
| Browser keyboard and mouse reaching a window | not run |

## A 30-minute stream

04:48:03 to 05:18:33 UTC, `bench.py --seconds 1830`, 1280x720 at 60 fps, H.264 in software, 10 Mbps, 240 Hz headless sway, over loopback, while
the machine also ran virtual machines and builds (load 4 to 15).

| | |
| --- | --- |
| Pictures | 110,169 decoded, none failed; 59.98 new ones a second; 37 of the source's pictures left out |
| Picture age | median 13.2 ms, 99 % 27.7, worst 121; first third 13.5, last third 12.8: no drift |
| Time between pictures | 99 % 21.5 ms, longest 69; two over 50 ms |
| Host memory | 171 MB after the first minute, 171 MB at the end; 54 threads and 61 descriptors throughout |
| **Sound** | **failed**: all 365,911 packets came (30.5 minutes of sound), but the tone was not whole: at least one block was almost silent. The client reports only the worst block, so neither the number of gaps nor who caused them (host, test tone or load) is known |

## The CachyOS package

`packaging/arch/PKGBUILD` built by an ordinary user in an Arch root with CachyOS's packages (FFmpeg 9.1, kernel headers not needed), from
the committed source; 05:09 to 05:12 UTC.

| Step | Outcome |
| --- | --- |
| `makepkg` | passed (`--nodeps`: the dependencies were installed already, pacman's own check of them was skipped): 19 MB, `check()` included |
| `pacman -U` | passed. Its hooks could not reload udev or load modules, as nothing is booted in that root |
| Stream from the installed host: H.264, 1280x720x30, sound, 10 s | passed, host ends with 0 |
| Every console page, served from the package's own files | passed: 28 of 28 (a first run without `/sys` failed 3: no network card was visible) |
| `pacman -R` | passed: no program, console or unit left |
| The systemd user unit, udev rules and module loading on a booted CachyOS desktop | not run |

The driver's package was tested in a booted guest: [its ledger](docs/linux-vdisplay-testing.md).

## Two GPUs: the game on one, the encoder on the other

The decisions are pure functions and tested: `rubylight-linux-wlcapture` `share::tests`,
`rubylight-linux-graphics` `capture::route::tests` (passed). On hardware: **not run**, no GPU here.
Steps, on a PC with a discrete GPU (compositor and game) and an integrated one:

1. In the console choose the integrated GPU as **Graphics card**, `encoder = auto`, and stream a
   physical display. The log must show `tested whether the encoder's GPU reads the desktop's
   pictures` with `result="works"`, then `capturing through the compositor` with
   `route="linear GPU buffers, drawn on one GPU and encoded on another"`.
2. Compare the picture with the desktop: colours, no shifted rows (a wrong stride), no tiles.
3. `intel_gpu_top`, `amdgpu_top` or `nvidia-smi dmon`: the video engine of the chosen GPU works,
   the other one's does not.
4. Choose the discrete GPU again: `route="GPU buffers, drawn and encoded on one GPU"`, no test line.
5. Take the import away (`LIBVA_DRIVER_NAME=none` is too much; use a compositor without linear
   buffers, or an NVENC driver without DMA-BUF import): the stream must still start, with
   `route="shared memory, uploaded by the encoder"`.
6. The same with a Rubylight virtual display. Its frames come from the driver; when the encoder
   refuses them the capture must move to the compositor's without ending the stream.
7. Compare the age of pictures (`tests/linux/bench.py`) and the game's frame rate between 1 and 4.

## Codecs, and clients that come and go

Software encoders, headless sway, debug build, on a PC shared with other builds.

| Test | Result |
|---|---|
| `e2e.py --codec h264 --codec hevc --codec av1 --mode 640x360x30` | passed: 30 fps each |
| `e2e.py --codec hevc --codec av1 --mode 1280x720x60` | failed on the rate: 13 and 20 fps while the PC was overloaded; to be measured on an idle one |
| `clients.py`: pause, resume, back at once after the client vanished, back after 12 s without network, a second device beside the first, end session, launch again | passed; the host keeps its descriptors and ends with 0 |
| `nightjar.py --codec hevc`, `--codec av1` | not run: Nightjar offers only H.264 where no GPU decodes the others, and says so |

## GNOME and KDE capture, and the clipboard

| Test | Result |
|---|---|
| `e2e.py --mode 1280x720x30` on Mutter 46 headless, software encoder, debug build | passed: picture and 440 Hz tone; first picture 74 ms after the capture opened |
| `examples/cast.rs` on the same Mutter, 720p60, PC overloaded | pictures arrive, 126 and 100 in 4 s; no rate measured on an idle PC |
| `examples/cast.rs kwin virtual:1280x720@120` on KWin 6.8.4 in the emulated guest, driver's card (`tests/linux/guest/cast.sh`) | KWin made the display, took the 120 Hz mode, delivered pictures and removed the display. The first run of two gave no stream within 5 s. Pictures came as 1920x1080; the size is now fixed and that was not run again |
| the same, whole stream (`tests/linux/guest/stream.sh`, `DESK=kwin`) | **failed**: `/launch` timed out, KWin needed over 10 s for the display |
| `tests/linux/guest/stream.sh`, `DESK=sway` with the driver | **failed**: the driver's frames were captured, none was decoded; the encoder watchdog restarted the unoptimised encoder |
| portal route with `xdg-desktop-portal-wlr` | **failed**: that portal needs GPU buffers |
| `cargo test -p rubylight-linux-io --lib clipboard` on headless sway | passed: 3 (text and files through the compositor; slow and endless owners) |
| GPU buffers from KWin or Mutter, real displays, HDR | not run: no GPU |

## Clients used for host tests

| Client | State |
| --- | --- |
| `rust/tests/moonlight_client.c` with moonlight-common-c | built; software decode |
| `nightjar-cli` (unmodified upstream, `ffmpeg` feature) | built; software decode |
| Nightjar desktop 8.0.1 (unmodified upstream) | built; its launcher opens and draws in the test desktop (OpenGL on llvmpipe). No stream yet |

No Android device, TV or physical PC client is available.
