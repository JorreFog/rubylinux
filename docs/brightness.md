# Brightness: use the slider, not a system module

**If HDR colours look right but highlights aren't bright, turn the brightness slider up.** It needs no root and gives the same peak a brightness module would.

Nothing here was tested on a device. It comes from reading Android 13 source, and AYN's build may differ.

## What to do

1. Turn off automatic brightness, if your device has it.
2. Put the slider high, near maximum, for HDR streaming. At a low slider there is little or no room left for highlights.
3. Set normal white **lower** than the peak, in the game or in the app. For example: white at 200 nits, peak at 650-800. Highlights stand out because white is lower, not because the screen makes extra light.
4. If the device feels hot, turn the slider down or stop. OLED burn-in is permanent, and fixed game HUDs at high brightness are a bad case.

## What Android's HDR boost really does

Android 13 has a feature called `highBrightnessMode`. A display file can switch it on, which normally needs root. We planned a module for this and dropped it.

- **It adds no light.** It lowers the slider's normal maximum to a "transition point", then returns to the old maximum while HDR is on screen. [A1, A2]
- With the transition point at 60%, the slider at full gives 60% normally and 100% during HDR. Without the module, the slider at full already gives 100%.
- **It brightens more than the highlights.** Android tries to dim normal layers to compensate, but that call does nothing with the older (HIDL) display interface. LineageOS's display code for this chip uses that interface; stock is unconfirmed. [A3, A4]

## Why it was left out

- **It could stop the device starting.** An invalid transition point throws an error that the file loader doesn't catch. [A5] An unreadable file is caught but leaves settings empty, which could also crash the system (our deduction).
- **Its limits don't cover HDR.** The time, temperature and battery-saver limits apply to the sunlight boost. The HDR branch skips them. [A6]
- The benefit is only convenience: not having to move the slider.

## Could a script stop the boost while it runs?

**Not directly.** We found no command that switches the HDR boost off while HDR is on screen. `cmd display set-user-disabled-hdr-types` changes what apps are told; we found nothing in it that ends a boost already running.

Two indirect ways exist in the source, both untested. Here T is the transition point on Android's 0-1 brightness scale:

- **Lower the brightness setting.** HDR brightness is the setting divided by T, so the setting must be at or below **T x T** to bring HDR back to the normal maximum.
- **Add a temperature limit to the same display file.** The system then lowers brightness itself when the skin sensor reports heat. [A7]

**Trap for anyone building this:** limiting brightness to T does nothing useful. Android applies the limit first and scales up for HDR afterwards, so a limit of T still becomes full brightness. The limit has to be T x T. [A2, A8]

## Sources

LineageOS `lineage-20.0` (Android 13), read 2026-12-24. Framework commit `1e98e743`, native commit `366f0d22`, display code commit `d5f57380`.

- A1 `getNormalBrightnessMax()`, [HighBrightnessModeController.java L175](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/HighBrightnessModeController.java#L175)
- A2 `getHdrBrightnessValue()`, [same file, L179](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/HighBrightnessModeController.java#L179)
- A3 `setLayerBrightness()`, [HidlComposerHal.cpp L1321](https://github.com/LineageOS/android_frameworks_native/blob/366f0d22a2af53aa7ed02aa8ae77ee59108a51ef/services/surfaceflinger/DisplayHardware/HidlComposerHal.cpp#L1321)
- A4 [composer/Android.bp](https://github.com/LineageOS/android_hardware_qcom_display/blob/d5f57380e8c920f851919c52599ec8ed81251bd5/composer/Android.bp), which links composer 2.1 to 2.4
- A5 `loadHighBrightnessModeData()` and `initFromFile()`, [DisplayDeviceConfig.java L2191 and L1546](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/DisplayDeviceConfig.java#L2191)
- A6 `calculateHighBrightnessMode()`, [HighBrightnessModeController.java L569](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/HighBrightnessModeController.java#L569)
- A7 [BrightnessThrottler.java](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/BrightnessThrottler.java)
- A8 Limit at L1621, HDR scaling at L1744, [DisplayPowerController.java](https://github.com/LineageOS/android_frameworks_base/blob/1e98e743ad0498b80e0f4a2b168ad2ad64858da0/services/core/java/com/android/server/display/DisplayPowerController.java#L1621)
