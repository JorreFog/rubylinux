# HDR for PC streaming on the AYN Odin 2 Portal and Thor

Tools to find out whether HDR really reaches the screen, or is flattened to SDR (the ordinary brightness range) on the way. If it is, there's a patched Moonlight to try. No root needed.

**Status: built, not yet proven on a device.** The tools were tested on a computer only. Nobody has yet seen them give real HDR on a Portal or a Thor. Your results decide that.

For the **Odin 2 Portal** and the **Thor Base, Pro or Max**. The **Thor Lite isn't covered**: it uses a different chip.

## What we think is going on

- Stock Android 13 seems to offer HDR already. That was reported on a Thor and on a Portal.
- The panels are mounted in portrait, so landscape games must be turned. One developer saw a Portal flatten HDR to SDR while doing that, and avoided it by drawing the picture already turned.
- **Our sources disagree about 1080p.** That developer says the hardware that turns the picture handles only 8-bit. The driver's source also lists compressed 10-bit pictures up to 1088 lines, so 1080p might survive while 4K probably doesn't. HDR check settles it on your device.
- Normal Moonlight never tells the PC how bright your screen is, so games may aim far too bright.

## What to do, in order

### 1. Get ready

1. On the handheld, open Settings > About and tap **Build number** seven times.
2. In Settings > System > Developer options, turn on **USB debugging**.
3. Get `adb`, the tool that talks to the handheld:
   - **Windows:** download Google's [Platform-Tools](https://developer.android.com/tools/releases/platform-tools) and unzip it into `tools\hdrcheck`, so that `tools\hdrcheck\platform-tools\adb.exe` exists. HDR check finds it there.
   - **Arch or CachyOS:** `sudo pacman -S android-tools`. **Ubuntu or Debian:** `sudo apt install adb`.
4. Connect the handheld by USB and tap **Allow**. Open a terminal in the main folder of this repository and check that it's listed:

   ```
   adb devices
   ```

On Windows, open PowerShell there and type `.\tools\hdrcheck\platform-tools\adb.exe` wherever this page says `adb`.

### 2. Install HDR Lab

There are no ready-made downloads in this repository. You build the app yourself, and this is the hardest step.

**You need:** the Android SDK with platform 37, build-tools 36, NDK 30.0.16248370 and CMake 4.1.2, plus Gradle 9.9 and JDK 21. Its [README](apps/hdrlab/README.md) has the details.

**Run Gradle from `apps/hdrlab`**, not from the main folder:

```
cd apps/hdrlab
gradle :app:assembleDebug
```

Then go back to the main folder and install it:

```
cd ../..
adb install -r apps/hdrlab/app/build/outputs/apk/debug/app-debug.apk
```

### 3. Look at the test cards

HDR Lab shows the same card along several paths to the screen. The two that matter most are **A**, ordinary 1080p landscape video, and **C**, already turned to match the panel.

1. Dim the room and set the brightness slider to about half. The app never changes it.
2. On a Thor, choose the **top screen** first.
3. In the **Low run**, do the first two cards on every path, including **E**, the SDR reference, and answer the questions. Show the first card twice: once plain, once with Y pressed.
4. Open **Compare paths**. Say whether C looks better than A.
5. Raise the slider to near the top, switch to the **High run** and do the first two cards again. This is extra: the low run decides the app's advice, and the high run goes in the report.
6. Open **Results** and save the report.

Each path gets one of these:

| HDR Lab says | Meaning |
|---|---|
| **Highlights kept** | You could see detail above normal white. This can be HDR or a good conversion to SDR |
| **Highlights lost** | Bright detail was flattened to white |
| **Decoded wrongly** | The picture is much dimmer than the added SDR square, so the HDR signal was probably misread |
| **Unclear** | Answers are missing or don't fit together. The app says which |

### 4. Run HDR check

Your eyes can't tell HDR from a good conversion. HDR check reads what Android did with the picture. It runs on the PC and changes nothing on the handheld. You need Python 3.9 or newer.

```
cd tools/hdrcheck
python3 hdrcheck.py
```

On Windows, use `py hdrcheck.py`.

1. On the handheld, set the screen timeout to 1 minute or more. Go to its home screen.
2. On the PC, press Enter at `Press Enter here when ready.` Wait for the list headed `What will you show?`
3. **Path A:** type `1` and press Enter.
4. In HDR Lab, open the **HDR check** page. Under **Hold for HDR check**, press **Hold A, 1080p video**. It stays up for up to 60 seconds.
5. As soon as the picture appears, press Enter on the PC. Leave the picture showing until the PC says `Done.`, about 10 to 20 seconds.
6. **Path C:** when the list comes back, type `3` and press Enter. Press **B** on the handheld to leave the picture, then press **Hold C, Pre-rotated HDR10** in HDR Lab. If the screen is still black from the last hold, wait 10 seconds and try again.
7. Press Enter on the PC once the picture appears, and wait for `Done.` again.
8. Type `0` and press Enter to finish. The result appears, and `report.txt` is saved in a new folder.

On a Thor, stay on the top screen for both.

More help is in its [README](tools/hdrcheck/README.md).

### 5. Put three things together

**No single one proves HDR.**

| | Good sign |
|---|---|
| **a. Your eyes** | HDR Lab says **Highlights kept**, and with the slider high the 1000-nit square is clearly brighter than the 203-nit white beside it |
| **b. Comparing paths** | C looks better than A, which suggests A loses something. If both look equally good, that counts **only if HDR check agrees**, because both could be SDR |
| **c. HDR check** | It says HDR gets through: the picture reaches the display hardware in an HDR mode |

- Sign **a** alone isn't enough. Android's SDR conversion also shows 1000 nits brighter than 203.
- HDR Lab can add a white square from a normal SDR layer. A tie with it isn't a failure.
- Real brightness in nits can only be measured with a light meter.

### 6. Decide

| Result | Next step |
|---|---|
| A keeps highlights, C looks no better, and HDR check says HDR gets through on A | Use normal Moonlight at 1080p with the [PC setup guide](docs/streaming-setup.md). You don't need the patch |
| A keeps highlights, but C loses them, is decoded wrongly, is turned or can't be shown | Use normal Moonlight at 1080p, not the patch |
| C keeps highlights and looks better than A, and HDR check says HDR gets through on C | Try the [patched Moonlight](patches/moonlight-android/README.md) |
| C keeps highlights and A loses them, but C doesn't look better | Those answers don't fit together. Look at Compare paths and the first two cards again. If nothing changes, share both reports |
| Highlights kept, but HDR check says HDR is lost on both | You're seeing a conversion to SDR. Share both reports |
| HDR gets through, but highlights look dull | Raise the slider and set normal white lower than the peak. See [brightness](docs/brightness.md) |
| A loses highlights and C is no help (lost or decoded wrongly), but B (4K video) keeps them | Try normal Moonlight at 4K |
| No path keeps highlights, or A is decoded wrongly | Neither Moonlight will help yet. Share both reports |
| HDR isn't offered to apps at all | Stop, and share the HDR check report before changing anything |
| Unclear | Repeat in a dark room, then share both reports |

If only B is decoded wrongly, follow the table and stay away from 4K. If only D is, just mention it when you share the report: Moonlight doesn't use that path.

### 7. Patched Moonlight, only if you need it

**You need:** git, unzip, JDK 17 or later, and the Android SDK with `ANDROID_HOME` set. The build script needs a Unix-style shell. On Windows, that means WSL or Git Bash, and we tested neither.

From the main folder, build and install it ([details](patches/moonlight-android/README.md)):

```
patches/moonlight-android/apply-and-build.sh --dir ~/moonlight-hdr
adb install -r ~/moonlight-hdr/app/build/outputs/apk/nonRoot/debug/app-nonRoot-debug.apk
```

It installs beside normal Moonlight as **HDR Stream Test (Debug)**. Pair it with your PC again, then turn on **Enable HDR** and **Pre-rotated HDR**. It adds some delay, so use it only if normal Moonlight fails.

### 8. Check a real stream

This is the test that counts for games, with normal or patched Moonlight.

1. Start HDR check as in step 4. Press Enter with the handheld on its home screen, then wait for the list.
2. Type `5` for `Moonlight or Artemis stream` and press Enter.
3. Start the stream with HDR on, and open a game that is showing HDR.
4. Press Enter on the PC running HDR check. Keep the game showing until it says `Done.`
5. Type `0` and press Enter to see the result.

If HDR check runs on the gaming PC, clicking its window can take the game out of full screen. This version asks nothing and gives you 90 seconds instead:

```
python3 hdrcheck.py --unattended 90
```

Start it with the handheld on its home screen. When it says `Start HDR on the handheld now`, start the stream and the game, and leave the game showing for two minutes.

## Good to know

- **HDR here is modest.** Marketing and Linux HDR profiles suggest peaks of roughly 650 to 800 nits. No light-meter reading was found.
- **The screens differ.** In every source we found, the Thor's top screen has an 8-bit link, so some banding is likely. We found no sign of extra HDR range in its bottom screen.
- **The Portal has two panel types.** Newer ones may have a Visionox VTDR6130 in place of the Chipone ICNA3512. Advice for one may not fit the other.
- **Screenshots prove nothing.** Android converts them to SDR.
- **An "HDR" label proves nothing either.** Apps and streams can say HDR while the screen shows SDR.
- **At a low slider there is little or no room for highlights.**

## Warnings

- **OLED burn-in is permanent.** Keep bright tests short. HDR Lab limits its bright areas and hides each card after 8 seconds. The 60-second hold uses a card no brighter than normal white.
- Long sessions at high brightness with a fixed game HUD are the worst case. Turn the slider down if the device gets hot.
- **Don't flash display files or raise brightness limits** to get HDR. Our research found no safe value above the stock limit, and a bad display partition can leave the screen black.
- **Don't unlock the bootloader for this.** Unlocking a locked one erases the device, and nothing here needs it.
- Turn off USB debugging when you're done.
- Read a report before you post it. HDR check removes serial numbers and other apps' names, but keeps the model and build.

## What's in here

| Folder | What it is | Root? |
|---|---|---|
| [`tools/hdrcheck`](tools/hdrcheck/README.md) | PC script that finds where HDR stops | No |
| [`apps/hdrlab`](apps/hdrlab/README.md) | Test app with HDR cards and five paths | No |
| [`patches/moonlight-android`](patches/moonlight-android/README.md) | Moonlight patches that draw the stream already turned | No |
| [`native/hdrpresent`](native/hdrpresent/README.md) | The drawing code both apps share | No |
| [`docs/streaming-setup.md`](docs/streaming-setup.md) | PC settings for Windows and Linux | - |
| [`docs/brightness.md`](docs/brightness.md) | Why the slider is the answer, not a system module | - |
| [`docs/research`](docs/research) | The evidence, with sources and how sure we are | - |

Some research pages describe root options. They are background, not instructions.

## Licences

- The Moonlight patches are **GPL-3.0**, like Moonlight. Anyone sharing an app built from them must offer the full source under GPL-3.0, including `native/hdrpresent`.
- **The owner hasn't chosen a licence for the rest.** Until then, others have no clear permission to reuse it. This also needs settling before anyone else shares a built copy of the patched Moonlight.
