# hdrpresent

A small Vulkan library that draws decoded HDR video, or test cards, into an Android window as 10-bit BT.2020 PQ, **already turned to match the panel**.

The AYN Odin 2 Portal and Thor have portrait panels used in landscape. One developer reported that on a Portal the compositor squeezes landscape HDR to 8-bit SDR while rotating it, and that a pre-rotated picture avoids this. This library does the pre-rotation. **It has not run on either device yet.**

The interface is [`include/hdrpresent.h`](include/hdrpresent.h). Users: `apps/hdrlab` and the Moonlight patch.

## Build

Android 11 (API 30) or later, arm64. It needs no C++ runtime and no shader compiler.

- **CMake:** `add_subdirectory(native/hdrpresent)`, then link `hdrpresent`.
- **ndk-build or anything else:** compile the eight `src/*.cpp` files as C++17 with `include/` and `src/` on the include path, and link `-lnativewindow -landroid -llog -ldl`.

After changing anything in `shaders/`, run `tools/shaders.py`. `tools/shaders.py --check` fails if the generated `src/shaders_spv.h` is out of date.

## Test

```
ANDROID_HOME=/path/to/sdk tests/run.sh
```

This takes about 10 seconds and needs the NDK, CMake, a C++ compiler and lavapipe (Mesa's software Vulkan driver).

To check every Vulkan call with the Khronos validation layer as well:

```
sudo apt install vulkan-validationlayers      # Debian, Ubuntu
HP_VALIDATION=1 ANDROID_HOME=/path/to/sdk tests/run.sh
```

Without root, unpack the package and point at it:

```
apt-get download vulkan-validationlayers && dpkg -x vulkan-validationlayers_*.deb layer
export VK_LAYER_PATH=$PWD/layer/usr/share/vulkan/explicit_layer.d LD_LIBRARY_PATH=$PWD/layer/usr/lib/x86_64-linux-gnu
HP_VALIDATION=1 ANDROID_HOME=/path/to/sdk tests/run.sh
```

The last line then ends in "(validation layer on)". Any message from the layer counts as a failure.

The tests use the public API and the real shaders, then read back the presented image. Only the Android parts are simulated (`tests/fake_android.cpp`): windows, hardware buffers and fences. They cover:

- exact 10-bit codes against the PQ table, and unchanged codes in pass-through
- all four rotations, checked by where the corner markers land
- white scaling and roll-off
- resize, flips, timeouts, missing formats and extensions, fence and buffer leaks

They can't show how Adreno's driver, the real compositor or the panel behaves.

## Behaviour worth knowing

- **Colour.** With `sdr_white_nits = 203` and `peak_nits = 0`, the decoded signal is written out unchanged. Otherwise the picture is converted to linear light, multiplied by `sdr_white_nits / 203`, rolled off, and encoded again.
- **Roll-off.** Below the knee nothing changes. Above it: `knee + (peak - knee) * (1 - exp(-(L - knee) / (peak - knee)))`. The knee is half the peak, or `sdr_white_nits` if that is higher, but at most 90% of the peak. The brightest channel sets the ratio for all three, so hue stays put.
- **SDR output** is for comparison: 203 nits becomes full white and anything brighter is cut off.
- **Scaling.** The cropped picture always fills the window. Keep the aspect ratio in the view. Where the crop stops short of the buffer edge, sampling stays 1 to 1.5 pixels inside it so padding never shows.
- **Waiting.** A frame that would wait more than 100 ms is skipped: `HP_OK`, `frames_presented` unchanged, reason in `hp_last_error()`. `hp_destroy` waits for the GPU to finish.
- **Rebuilding.** Size and rotation are checked on every frame, because Android 13 doesn't report either reliably. Without pre-rotation it also answers "suboptimal" to every frame, which is ignored on purpose.
- **Timestamps.** Android 13 shows frames without a timestamp one per refresh, so a burst can leave a live stream permanently late. Pass the time as `desired_present_ns` when `hp_status.display_timing` is 1, and pace the frames yourself when it is 0.
- **HDR metadata** goes to Android only if the driver has `VK_EXT_hdr_metadata`. `hp_status.metadata_sent` tells.
- **`hp_status.prerotated`** is 1 when the compositor has no rotation left to do, so also on an unrotated display.
- **Buffers.** Up to 24 decoder buffers stay referenced, and unused ones are let go after 240 frames.
- **Test cards** go through the same colour settings as video. Areas above 203 nits cover at most 10% of the picture.
