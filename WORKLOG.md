# Work log

- **Start:** 2026-12-22T00:39:04Z
- **Deadline:** 2026-12-22T05:39:04Z (five hours of wall-clock time)
- **Team:** main session (coordinator, integrator, reviewer), Agent A (application), Agent B (kernel display)

## Environment (detected)

| Item | Value |
| --- | --- |
| Distribution | Ubuntu 24.04.5 LTS container. **Not CachyOS.** |
| Kernel | 6.18.44-fc-v3140, x86_64, `CONFIG_MODULES` and `CONFIG_DRM` unset: no module can load on this host |
| CPU / RAM | 4 vCPU Xeon 2.10 GHz (AVX2, AVX-512), 15 GiB; no `/dev/kvm`, so VMs run under QEMU TCG |
| GPU | none: no `/dev/dri`, no hardware encoder |
| Desktop, audio, input | no session, no `/dev/snd`, no `/dev/uinput` |
| Client devices | none; upstream's interop client and moonlight-common-c serve as software clients |
| Target kernel | `linux-cachyos 7.3.9-1` and matching headers, from mirror.cachyos.org, run in a disposable QEMU guest |

GPU encoding, real-GPU DMA-BUF sharing and physical clients therefore cannot be validated here.

## Log

- 00:39 Start. Inspected environment and upstream, pinned `d2541088`.
- Decision: the host crates use Windows only through `butterpollo-win-{display,graphics,io}`
  (about 60 direct `windows::` lines elsewhere). The port supplies Linux crates with the same
  library API, so the host, console and protocol code stay upstream's.
- During the run the user added: the virtual display must be vastly better than Vibepollo's driver.
- 00:52 Upstream baseline tests recorded; `tests/linux` rig (headless sway, PipeWire, tone and picture check) passes.
- 00:55 User additions so far: beat Vibepollo's driver; perform at least as well as upstream; flawless with
  Nightjar; virtual display on/off "super quickly" (one persistent DRM device, connector hotplug only).
- 00:56 Packaging drafted (`packaging/arch`, user unit, udev rules). Not run through makepkg yet.
- 01:02 Checkpoint: the virtual display's uAPI and Rust crate merged after a rerun of its 8 unit tests and
  doc test. They run against the userspace fake; no kernel module exists yet.
- Decision (Agent A): `rust/windows/*` crates re-export `rust/linux/*` on Linux, so host crates keep one path.
- Decision: `encoder = auto` never falls back to software, as upstream; `software` is an explicit value.
- Decision: refresh rates up to 1000 Hz, as upstream's `vrr` value needs. Higher rates save under 0.5 ms.
- 01:05-01:20 Benchmark set up: Sunshine 2026.1214.917-1 from the CachyOS repository runs in an Arch root and
  streams to the same client from the same desktop. Method and numbers in `BENCHMARKS.md`.
- User additions: benchmark against every other host that can run, and improve until none is better; use the best
  tools available when looking for bugs.
- 01:20 Read-only review of the first module source: five findings sent to Agent B (work outliving the module,
  a flip's buffer after a timeout, a speculative index, period rounding, a missing hotplug), and of the I/O crate:
  three to Agent A (a scheduling class that could not be restored, a real-time limit that killed the process,
  a group check that missed primary members). The first two of A's were reproduced in C.
- 01:20-01:32 `rust/linux/convert` and `rust/linux/wlcapture` written by the integrator and tested.
- Decision: the integrator also writes `rust/linux/encode`. libx264 is called directly for slices as they finish,
  live bitrate and invalidated references; the rest goes through libavcodec. AV1 on the CPU uses libaom:
  libavcodec returns SVT-AV1's output only when the next picture comes, one picture of delay.
- 01:41 Checkpoint: `encode` tested; both agents' branches about to be merged.
- 01:50-02:05 Linux graphics services written by the integrator (timers, telemetry, windows of sway, Hyprland, X11
  and KWin, images, AC3, driver-panel glue); Agent A wrote capture, cursor and encoder glue on `encode`. Both merged.
- 01:55 Agent B: the module loads, streams test frames and unloads on `linux-cachyos` 7.3.9-1 in QEMU.

### 02:27 — first streams

- `butterpollo` links and runs on Linux (merged from `port/app`).
- Web console in Chromium against the Linux host: 14 pages on two screen sizes, 28 of 28 pass (`tests/linux/console.cjs`).
- First stream (debug build, x264, loaded machine): pairing, permissions, launch and input pass, 310 of 310 pictures decode;
  **fails** the frame rate (38 of 60) and the tone (39 % of the sound lost). Causes found: one slice, so one core coded each
  picture; and a 120-sample request that put PipeWire on 64-sample cycles. Both changed, not yet measured again.
- Nightjar pairs by PIN, streams H.264 and plays encrypted sound; same two causes, so also a **fail** on pictures shown.
- Frame Warp's motion pass has a CPU version; upstream's tests for the shader pass on it (11).

### 02:58 — first comparison with Sunshine

- `e2e.py` 720p60 H.264 software: **pass** (60 fps source, tone, input path, exit 0). Nightjar: **pass**, 527 pictures in 10 s.
- Web: 842 of 842 node tests pass; the Linux build of the console swaps 80 Windows terms and stops if upstream changes one.
- Agent A: seven kinds of virtual controller work on the real kernel drivers in the guest. Agent B: Sway and Weston render to
  the virtual display; no KASAN/lockdep report so far.
- Sunshine comparison (loaded PC, software x264): start 100 against 310-420 ms and 2-3 dB better pictures from the first run;
  latency 1-2 ms behind. Cause: a one-picture VBV made x264 code rows repeatedly (13.7 against 4.8 ms with 1.5 pictures).
- Found and fixed on the way: a restarted host could not take its port for a minute (`SO_REUSEADDR`); the encoder counted as
  finished just before its output was stored, so a probe could see "no packets"; one signal too many per picture.
- Test sessions now raise their scheduler group (`/proc/self/autogroup`): `nice` alone has no effect between sessions.

