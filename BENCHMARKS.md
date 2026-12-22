# Benchmarks

Method: `tests/linux/bench.py`. Every number is measured by the client or the kernel, never taken from a host's own report.
A stamp drawn into each picture gives its true age when it comes out of the client's decoder.

**Environment, 22 December 2026, 04:29 to 04:47 UTC:** a container with 4 vCPU (Xeon 2.1 GHz) and **no GPU**. Host, client,
desktop and picture source share those cores, the desktop is headless sway, encoding is software (x264), client and host talk
over loopback. The numbers compare hosts with each other. **They say nothing about an RTX 4080 Super, a network or Windows.**

## Against Sunshine 2026.1214.917 (CachyOS package)

H.264, a game held to the stream's rate, 2 runs of 10 s each, hosts alternating, medians. Better values in bold.
The desktop runs at 240 Hz, as Rubylight's virtual display does for a 60 fps stream; Sunshine got the same desktop.

| | 720p60, 10 Mbps<br>Rubylight / Sunshine | 720p120, 15 Mbps<br>Rubylight / Sunshine | 1080p60, 20 Mbps<br>Rubylight / Sunshine |
| --- | ---: | ---: | ---: |
| Picture age, median, ms | **11.4** / 20.5 | **13.4** / 22.1 | **33.4** / 52.8 |
| Picture age, 95 %, ms | **13.3** / 24.6 | **17.3** / 29.8 | **44.7** / 66.6 |
| Picture age, 99 %, ms | **15.0** / 28.1 | **19.9** / 32.9 | **47.8** / 69.9 |
| New pictures a second | 60.1 / 60.0 | **119.6** / 104.4 | **56.7** / 44.6 |
| Gap between pictures, 99 %, ms | **20.1** / 21.5 | **12.6** / 14.2 | **24.4** / 29.4 |
| Launch to first picture, ms | **81** / 295 | **84** / 305 | **116** / 339 |
| Host CPU, % of one core | **72** / 90 | **130** / 156 | **148** / 171 |
| Host memory, MB | **165** / 237 | **158** / 241 | **210** / 278 |
| Used bitrate, Mbps | 6.5 / 6.6 | 9.7 / 8.8 | 12.2 / 9.8 |
| Luma PSNR, dB | 34.7 / 34.7 | 34.6 / 34.6 | 34.8 / 34.8 |
| Runs with unbroken sound | 2 / 2 | 2 / 2 | 2 / 2 |

- **1080p60 is not a full 60 fps for either host**: this CPU cannot encode it in time next to the client and the desktop.
- At 1080p Rubylight spends more bits a second because it delivers more pictures; bits a picture are the same.
- The same comparison on a **60 Hz desktop** (04:31): 20.3 / 24.5 ms median, 29.7 / 34.1 ms at 99 %, gaps 21.9 / 22.4 ms,
  58.6 / 58.8 new pictures a second. Much of the lead comes from the fast virtual display.
- Runs on a busier machine minutes earlier: 14.6 / 26.8 ms (720p60) and 38.9 / 53.9 ms (1080p60). Rubylight's sound had a gap
  in one of its two 1080p60 runs there, Sunshine's in one of two at 720p60.
- **Starting the program**: the first start ever takes 260 to 890 ms (Sunshine 390 to 690) and varies because it makes a
  certificate. Every later start took 118 and 129 ms; Sunshine's later starts were not measured.
- Two runs a case are few. The median age was lower than Sunshine's in every run since 03:40; the exact distance varied.

## Against other protocols, through a viewer's own window

`tests/linux/bench-viewer.sh`: the stamp is read from a second 240 Hz desktop on which the viewer draws, so its decoding and
drawing count too. 1280x720, 60 pictures a second. Not comparable with the table above.

| Host and viewer | Median, ms | 99 %, ms | Repeated / missed in 8 s | Bitrate |
| --- | ---: | ---: | ---: | ---: |
| Rubylight and Nightjar, 60 Hz desktop | 23.1, 28.9 | 40.1, 40.4 | 0 / 2 | about 6.5 Mbps |
| Rubylight and Nightjar, 240 Hz desktop | 22.5, 29.8 | **30.0**, 48.8 | 0 / 0, 5 / 1 | about 6.5 Mbps |
| wayvnc and TigerVNC, 60 Hz desktop | 28.0, 34.3 | 52.4, 57.1 | 61 / 5, 65 / 3 | 119 Mbps |
| wayvnc and TigerVNC, 240 Hz desktop | **16.7, 17.4, 17.7** | 36.4, 29.0, 37.3 | 43 / 0 to 67 / 0 | 120 Mbps |
| gnome-remote-desktop and FreeRDP | 31.3 | 53.5 | 503 / 0 | not measured |

**VNC has the lower median on a 240 Hz desktop.** It sends almost raw pictures at 18 times the bitrate and has no video encoder,
which only pays off over loopback or a fast wire; it also has no sound, controllers or HDR. Rubylight's own part of the way is
11 ms (first table); the rest is Nightjar's software decoding, pacing and drawing. Nightjar ran with `vsync` off, as the other
viewers do.

## Why the virtual display runs at four times the stream's rate

The largest part of the delay is the wait for the desktop to draw the game's picture. Age of the picture, median, 720p60:

| Desktop | Rubylight | Sunshine |
| --- | ---: | ---: |
| 60 Hz | 20.3 | 24.5 |
| 120 Hz (an earlier, busier run) | 17.6 | 28.0 |
| 240 Hz | 11.4 | 20.5 |
| 480 Hz (an earlier, busier run) | 12.1 | 23.1 |

Above 240 Hz nothing was gained here.

## Not measured

| Host | Why |
| --- | --- |
| **Vibepollo and Vibeshine for Linux (beta)** | The most direct competitors: made for CachyOS with KDE Plasma 6 on Wayland and NVIDIA. Their release download is blocked from here, and they run as system services with their own kernel module, which this container cannot load. **Nobody knows yet which is faster; compare them on the target PC first** |
| Rubylight on Windows, Apollo, Parsec's host, GeForce Experience | Windows only. **Whether this port matches Rubylight on Windows is therefore unknown** |
| RustDesk 1.5.5 | installed; its server ignored the settings for direct access given to it, so the viewer was refused |
| krdp 6.8.4 | installed; the server aborted at start in this environment |
| Moonshine, Wolf | need a GPU encoder or a container runtime with GPU access; not packaged by CachyOS |
| Steam Remote Play | closed client and login; no way to read the picture stamp |
| Any hardware encoder (NVENC, VA-API) | no GPU here |
