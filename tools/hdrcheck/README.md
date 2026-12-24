# HDR check

Finds out where HDR stops on an AYN Odin 2 Portal or AYN Thor (Base, Pro or Max).
It runs on your PC, needs no root, and only reads from the handheld. It never changes a setting or writes a file there.

For each screen it says one of these, with the evidence and how sure it is:

- HDR gets through, as far as software can tell
- HDR is lost on the way (in the graphics chip, while turning the picture, or because the screen stayed in SDR mode)
- HDR is not offered to apps
- HDR is turned off in the settings
- Can't tell, and why

It **can't prove that the screen really shows HDR**, because software can't see light. Use it together with HDR Lab, and compare the paths there by eye.

## Before you start

1. On the handheld, open Settings > About and tap **Build number** seven times.
2. In Settings > System > Developer options, turn on **USB debugging**.
3. Plug the handheld into the PC with a data cable. Tap **Allow** when it asks.

## Windows

1. Install Python 3.9 or newer from <https://www.python.org/downloads/>.
2. Download [SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) and unzip it into this folder, so that `platform-tools\adb.exe` sits next to `hdrcheck.py`. This is the same copy the [main README](../../README.md) uses, so skip this if you did it there.
3. Open PowerShell in this folder and run:

```
py hdrcheck.py
```

## Linux

```
sudo apt install adb python3
python3 hdrcheck.py
```

On other distributions, install the `android-tools` package instead.

## What happens

1. On the handheld, set the screen timeout to 1 minute or more (Settings > Display). Otherwise the screen can turn off during a test.
2. Go to the home screen and press Enter on the PC. It takes a first reading.
3. It asks what you will show. Type a number and press Enter:

| Number | Test |
|---|---|
| 1 | HDR Lab, ordinary landscape at 1080p (path A) |
| 2 | HDR Lab, ordinary landscape at 4K (path B) |
| 3 | HDR Lab, pre-rotated (path C) |
| 4 | HDR Lab, HDR10 turned by Android (path D) |
| 5 | Moonlight or Artemis stream |
| 6 | HDR video in another app |
| 7 | Something else |
| 0 | Finish and show the result |

4. Start that picture on the handheld. In HDR Lab, open **HDR check** and use the matching button under **Hold for HDR check**. It keeps the picture up for 60 seconds. Other cards vanish after 8 seconds, which is too short.
5. Press Enter on the PC straight after the picture appears, and leave it showing until the PC says Done. That should take 10 to 20 seconds. Then press **B** on the handheld to leave the picture.
6. The list comes back. Repeat for each path, and for each screen on a Thor. Type 0 to finish. Pressing Enter on its own only asks again.

You get a folder named `hdrcheck-<model>-<date>`. **`report.txt`** is the file to attach to a chat.

## Other commands

```
python3 hdrcheck.py capture                 only record, don't explain
python3 hdrcheck.py analyse FOLDER_OR_ZIP   explain a saved report, no handheld needed
python3 hdrcheck.py --zip                   save one zip
python3 hdrcheck.py --adb PATH              use this adb
python3 hdrcheck.py --unattended 20         no questions; reads again after 20 seconds
```

It prints which `adb` it uses. It looks in the folders on your PATH, then in `platform-tools` next to `hdrcheck.py`, then in the usual Android SDK folders. It never picks up an `adb` lying loose in the current folder.

For a report somebody else sent you, use `python3 -I hdrcheck.py analyse FILE`.

## Privacy

- The report never contains your serial number, accounts, network details or the full property list.
- Other apps become `other-app-1`, `other-app-2` and so on. Only HDR Lab, Moonlight and Artemis keep their names.
- This happens before anything is saved. Everything is stored as plain text, so you can check it.
- It does include the model, build number, bootloader lock state, and the screen's id, which belongs to the panel type.

## How far to trust it

- No recording from a real Portal or Thor was available while this was written. The parsers follow the public Android 13 and Qualcomm source code, and AYN's version may print things differently.
- Files in `tests/fixtures/` are **synthetic**. They were built from that source code, not recorded.
- If a line is missing or contradictory, the answer is "can't tell". Lines about HDR that it doesn't recognise are listed at the end of the report with unknown words hidden.
- "Gets through" needs the line that names the mode the screen was really given. If that line is missing, the answer is "can't tell".
- Each test takes three snapshots. At least two must show HDR and give the same answer, that must be more than half of those showing HDR, and none may contradict it. Otherwise it says "can't tell".
- If the screen was in HDR mode but the picture may have been cut to 8-bit on the way, the answer is "can't tell". Compare that path with pre-rotated in HDR Lab.
- Android limits the display hardware's report to 16 KB for all screens together. If it was cut short, close other apps and try again.

## Tests

```
python3 tests/test_hdrcheck.py
```
