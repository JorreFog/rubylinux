# HDR Lab

An Android test app for the AYN Odin 2 Portal and Thor (Base, Pro, Max). It shows the same test cards along five paths to the screen, so you can see which paths keep the highlights and which lose them. It needs no root, no permissions and no network.

**It has been built and tested on a computer only. It has not run on either device yet.**

| Path | What it is |
|---|---|
| A | 1080p HDR10 video, landscape, as most apps play it |
| B | The same at 4K |
| C | Drawn by `native/hdrpresent`, already turned to match the panel |
| D | The same drawing in landscape, so Android has to turn it |
| E | Plain 8-bit SDR, the reference to compare with |

## Use

1. Dim the room and set the brightness slider to about half. The app never changes it.
2. On the Thor, pick the top or bottom screen. If Android refuses to show a card there, the app offers to move itself to that screen.
3. Open **Highlight beside white** and choose **Show card**. Left and right (or L1 and R1, or a tap on a side) switch path. B, or a tap in the middle, goes back. Stay on each path for a second, or it doesn't count as shown.
4. Press Y, or hold a finger on the screen, and go through the paths again. This adds a white square from an ordinary SDR layer.
5. Answer both questions for each path. Do the same for **Highlight steps**, where you also have to look at E, the SDR reference. Paths A and C matter most.
6. Open **Compare paths** and say whether C looks better than A, and D better than C.
7. **Results** names the next step and saves a text report.

The other four cards are extra. **Right way up** matters if a picture is turned or mirrored: such a path is never recommended.

**Low run and high run.** Answers are kept apart by slider level, and each one is stored with the level at the time. The low run (slider about half) decides the result. The high run (slider near the top) is optional and only goes in the report.

The report contains the model, Android build, screen facts, slider levels, technical notes and your answers. It has no names, accounts or serial numbers.

**Thor:** if the buttons stop responding after a card closes, they have gone to the other screen. Tap HDR Lab once to bring them back.

## Reading the result

| Result | What was seen |
|---|---|
| Highlights kept | Brighter than white, more steps than SDR, and not much dimmer than the SDR square |
| Highlights lost | Cut off at white, like SDR |
| Decoded wrongly | Much dimmer than the SDR square. The screen is probably shown raw PQ, or the wrong HDR format |
| Unclear | Not all answered, answers that don't fit together, a turned picture, or a path that couldn't be shown |

- **"Highlights kept" doesn't mean HDR.** A good conversion to SDR looks the same to the eye. Only HDR check can tell them apart.
- A tie with the SDR square, or a little dimmer, is fine. Android 13 on these devices probably can't dim that layer, so it may already be as bright as the screen gets.
- If the last two steps (4000 and 10000 nits) look different, the app only notes it. Raw PQ does that, but so may a screen that follows the card's metadata.
- D against C is the fair test of what turning the picture costs, because nothing else differs. C against A also changes how the picture is decoded and drawn.
- Screenshots don't show HDR.

### What the app suggests

| Low run | Next step |
|---|---|
| A keeps highlights, C looks no better, or C is lost, wrong, turned or can't be shown | Stock Moonlight at 1080p |
| C keeps highlights, and looks better than A, or A lost them and Compare paths isn't answered | Patched Moonlight with Pre-rotated HDR |
| A lost highlights and C doesn't help, but B keeps them | Stock Moonlight at 4K |
| C keeps highlights that A lost, but C looks no better | Look again. If the answers stay the same, share both reports |
| A is decoded wrongly, or A, B and C all fail | Neither. Share both reports |

If B or D is decoded wrongly, that is only added as a note.

## Hold for HDR check

HDR check (`tools/hdrcheck`) runs on your computer and reads what Android did with the picture. It needs longer than 8 seconds, so **HDR check > Hold A, B, C or D** keeps one path up for up to 60 seconds, once per press. It only ever holds the ramp card, which is a real HDR10 picture but no brighter than SDR white. Set Android's screen timeout to 1 minute or more first, because the app doesn't keep the screen awake. In the tool, type the path's number first (A to D are 1 to 4), then hold the path, then press Enter. When the tool says Done, press B or tap the middle of the screen to leave.

## Protecting the screen

- A card is lit for 8 seconds in total. Switching path, pressing Y or leaving, or closing and reopening the app doesn't add time. Then it stays black for at least 5 seconds.
- After a hold, the next one waits for 10 seconds of black.
- The picture changes at most twice a second.
- Areas brighter than SDR white cover at most 10% of the card.
- The picture is hidden before the player is stopped, and a hung decoder or graphics driver is left behind after half a second.
- The app never keeps the screen awake, and stops showing a card when you leave.

## Build

You need the Android SDK with platform 37, build-tools 36, NDK 30.0.16248370, CMake 4.1.2, plus Gradle 9.9 and JDK 21. There is no Gradle wrapper.

```
gradle :app:assembleDebug        # app/build/outputs/apk/debug/app-debug.apk
gradle :app:testDebugUnitTest :app:lintDebug
```

The tests check the advice against simulated screens (HDR at 420 and 918 nits, tone-mapped, raw PQ, read as HLG, clipped) and drive the pages with gamepad keys on the computer. They can't test video decoding, Vulkan or HDR. Set `SCREENS=/some/folder` to save a picture of each page.

## Clips

`tools/make_clips.py` renders each card with the hdrpresent shader, encodes it losslessly as HEVC Main 10 HDR10, then decodes it and checks that every code, the HEVC level (4.1 and 5.1) and the HDR metadata are intact. The Vulkan paths send the same metadata if the driver allows it; the report says whether they did. The clips and thumbnails are checked in, so this is only needed after changing a card.
