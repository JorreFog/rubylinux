# Moonlight with pre-rotated HDR

Patches for [Moonlight for Android](https://github.com/moonlight-stream/moonlight-android) that add one optional setting. With it on, each HDR frame is drawn already turned to match the panel, so the system has no rotation left to do. That rotation is where landscape HDR is probably flattened to SDR on the Odin 2 Portal and Thor.

**Status: builds and passes its tests on a computer. It has never run on a device.** Whether it gives real HDR, and how much delay it adds, is unknown until you try it.

**Try normal Moonlight HDR at 1080p first.** From driver source, the display hardware can probably rotate HDR video up to 1088 lines by itself. To decide, compare paths A and C in [HDR Lab](../../apps/hdrlab/README.md) and run [HDR check](../../tools/hdrcheck/README.md). If ordinary landscape already keeps HDR, you don't need this, and normal Moonlight will be faster. A highlight brighter than white isn't enough to decide, because SDR conversion can show that too.

## Build and install

You need git, unzip, JDK 17 or later, and the Android SDK with `ANDROID_HOME` set. Gradle downloads the rest. The script needs a Unix-style shell: on Windows, run it in WSL or Git Bash (neither tested).

```sh
patches/moonlight-android/apply-and-build.sh --dir ~/moonlight-hdr
adb install -r ~/moonlight-hdr/app/build/outputs/apk/nonRoot/debug/app-nonRoot-debug.apk
```

The script clones the pinned commit (`4a73faff34d4e6850c12a9a2dbf23274de2b6876`), applies the patches, copies in the renderer from `native/hdrpresent`, runs the unit tests and builds. Run it with `--help` for options. Arguments after `--` go to Gradle.

The Gradle download is checked against the SHA-256 that Gradle publishes; the build stops if it doesn't match. One dependency, `com.github.cgutman:ShieldControllerExtensions:1.0.1`, comes from JitPack without a pinned hash, as in upstream. JitPack wasn't reachable where this was built, so there was no trustworthy value to pin.

The app is called **HDR Stream Test (Debug)** and installs next to normal Moonlight. It counts as a new client, so pair it with your PC again. No root is needed.

## Use

1. In Settings, under advanced settings, turn on **Enable HDR** and then **Pre-rotated HDR (experimental)**. It only appears on Android 13 or later on arm64, when the screen reports HDR10.
2. Also turn on **Show performance stats while streaming** for the first tests.
3. Turn on HDR on the PC and start a stream.

| Setting | Default | What it does |
|---|---|---|
| Normal white brightness | 203 nits (unchanged) | Dims or brightens the whole picture, highlights included |
| Peak brightness | Off (unchanged) | Eases highlights off so they fit below this. Values under 1.5 times normal white are raised to that. |

### Reading the performance stats

| Line | Meaning |
|---|---|
| `HDR path: pre-rotated renderer, rotated 90° in advance, 1080x1920, 10-bit, marked as HDR10` | The new path is running and the rotation really was done in advance |
| `... NOT rotated (Android says the screen isn't turned)` | The new path is running, but there was no rotation to remove. It's only adding delay, so turn it off. |
| `... NOT marked as HDR` | Android didn't accept the HDR label, so the picture will look wrong or be SDR. Turn it off. |
| `HDR path: normal (waiting for an HDR picture from the PC)` | The stream is SDR right now, so upstream's direct path is in use |
| `HDR path: normal, because pre-rotated HDR failed: ...` | It gave up for this stream, and this is why |
| `Pre-rotated HDR, decoder to Android: X ms per frame (CPU work Y ms). GPU work: Z ms. The wait for the screen isn't included. Frames skipped: N` | Measured on your device, from the decoder handing over a frame until Android has it. Skipped frames include those replaced while waiting; the total can trail by up to 3 |
| `Pre-rotated HDR timing: ...` | How frames are being timed: least delay, even motion, every frame shown, or no present times on this device |

The same details go to the Android log every 10 seconds. These lines describe what the app did, not what the panel shows. A bright highlight next to normal white doesn't prove HDR either. Compare the stream with this setting on and off, and run HDR check during each.

## Delay

The direct path hands frames from the decoder straight to the screen. This one adds a thread hand-off and a GPU pass. The stats show the size of that work, but **not** the full added delay:

- If the extra work makes a frame miss the screen's deadline, that frame appears a whole refresh later: 8.3 ms at 120 Hz, 16.7 ms at 60 Hz.
- Moonlight's own latency figures don't include the added step.

If the system is already using the GPU to rotate the direct path, the real difference could be smaller. Compare both with a slow-motion camera if it matters to you.

| Frame pacing setting | On the pre-rotated path |
|---|---|
| Prefer lowest latency | Draws the newest frame and shows it as soon as possible, like upstream. The least delay, but when frames finish close to the screen's deadline, some are repeated and others dropped, so motion can be uneven. |
| Balanced | Shows each frame a fixed number of refreshes after Moonlight releases it, picking the smallest number that nearly every frame can make. It's meant to keep motion as even as on the direct path at up to 120 Hz, for at most one extra refresh of delay on average (8.3 ms at 120 Hz, 16.7 ms at 60 Hz). After a run of slow frames it can add one more refresh for a few seconds. |
| Balanced with FPS limit, or Prefer smoothest video | Every frame is drawn, in order. Delay can build up after a hiccup and stay. |

In a simulation of Android 13's rules at 120 fps on 120 Hz, with uneven frame arrival and a 2-4 ms draw time, Balanced added about 4 ms on average over the direct path and repeated no frames. With a 5-7 ms draw time it added about 6 ms and repeated up to 1.3% of refreshes. Lowest latency added about 3 ms and repeated about 7% of refreshes, against 6% on the direct path. At an unlucky alignment both reach 23-25%. **These are simulated figures, not device measurements.**

Above 120 Hz, don't count on even motion with Balanced. Android 13 can report too short a deadline there, depending on how the device is set up. With LineageOS's display timing, the simulation repeated up to 24% of refreshes at 144 Hz and 25% at 165 Hz, against 0% and 12% on the direct path. The stats say so when it applies. Use 120 Hz or lower.

Lowest latency and Balanced need the Vulkan extension `VK_GOOGLE_display_timing`, which Android offers when its display driver reports reliable timing. Without it, the app sends about one frame per refresh and leaves one refresh free about every 120 frames, so delay drains. After a hiccup that can take several seconds.

## What happens when something goes wrong

- The stream always starts on upstream's direct path and moves over once the PC says HDR is on. Each move restarts the decoder, so expect a brief hitch. Upstream already restarts it for most HDR changes.
- When HDR goes off, it moves back. SDR frames are never sent through the HDR renderer.
- If the renderer can't start, or drawing keeps failing after one restart, the stream returns to the direct path until it ends. You get one message.
- The same happens if frames stop reaching the screen for 2 seconds, or if the stream keeps flipping between HDR and SDR.
- A driver that hangs or crashes the whole app can't be caught this way.

With the setting off, the new code is skipped. Upstream's native library came out byte-identical when built with and without the patches in the same folder.

## Check on a device

None of this can be tested without one:

- [ ] HDR check finds an HDR layer reaching the display hardware, highlights look at least as good as on the direct path, and colours match the direct path at 203 nits and peak off
- [ ] The picture is the right way up, and stays so when the device is turned 180 degrees
- [ ] No green or blurred line along the bottom edge at 1080p
- [ ] 1440p and 4K streams, and "Stretch video to full-screen"
- [ ] Each frame pacing mode, at 60 and 120 FPS
- [ ] Turning HDR on and off on the PC during a stream
- [ ] Leaving the app, picture-in-picture, and locking the screen during a stream
- [ ] Both Thor screens
- [ ] Temperature and battery use over a long session

## Tests

| What | Run |
|---|---|
| Path choice, giving up, settings and metadata | `./gradlew testNonRootDebugUnitTest` in the patched source. The build script does this too. |
| Presenter threads, buffer return, crop, errors, shutdown, and a simulation of frame timing | `app/src/main/jni/hdr-presenter/tests/run-host-tests.sh`. Uses a fake NDK and a fake renderer, and repeats under address and thread sanitizers. Needs `g++`. |

## How it fits together

```
off, or SDR:  MediaCodec ───────────────────────────────> SurfaceView
on, and HDR:  MediaCodec ──> AImageReader ──> hdrpresent ──> SurfaceView
```

| Patch | Contents |
|---|---|
| 0001 | Own application ID and name, as upstream asks of modified versions |
| 0002 | Native presenter, and its tests |
| 0003 | Path choice, settings mapping and glue, and unit tests |
| 0004 | Changes to `MediaCodecDecoderRenderer.java` and `Game.java` |
| 0005 | The settings screen |
| 0006 | Checks the Gradle download against its published checksum |

Details that aren't obvious, from Android 13 source:

- The decoder is moved to the image queue before Vulkan takes the screen. Android 13 already disconnects a stopped `MediaCodec` from its surface, but this order doesn't rely on that, and it leaves the screen alone if the decoder rejects the new setup.
- `AImage_getCropRect` is a stub that never returns the decoder's crop. The crop comes from the decoder's output format instead, which matters because 1080p arrives in 1088-line buffers.

To change the series, commit on top of a patched checkout and run `make-patches.sh <checkout>`.

## Licence

Moonlight for Android is GPL-3.0, and so are these patches. An APK built from them must be offered under GPL-3.0 with its source, including the renderer's.
