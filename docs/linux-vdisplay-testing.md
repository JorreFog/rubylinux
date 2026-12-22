# Tests of the Linux virtual display

Run on 2026-12-22. Every row says what ran and what came out. *Not run* means nobody tried.

## Environment

| | |
|---|---|
| Host | Virtual machine, 4 vCPU of a 2.1 GHz Xeon, shared with other builds; **no KVM** |
| Guest | QEMU 8.2.2 with TCG (the processor is emulated), 2 vCPU, 3 GB, CachyOS packages |
| Kernels | 7.3.9-1-cachyos (clang), 6.18.68-1-cachyos-lts (gcc), and a 7.3.9 debug build with KASAN, UBSAN, lockdep, atomic-sleep checks, object debugging and kmemleak |
| Compositors | KWin 6.8.4, sway 1.12 (wlroots 0.20.3), weston 16; Mesa 26.3.2 llvmpipe or pixman |
| IGT | igt-gpu-tools 2.7, `fdd72b2` |

Emulation makes everything 10 to 50 times slower and adds pauses of milliseconds when the host
is busy. **No time on this page says how fast the driver is on real hardware.** Times show
only what is large compared with what, and that a limit already holds under emulation.

There was no GPU. Nothing here says that a buffer from an AMD, NVIDIA or Intel GPU works.

@@RESULTS@@
