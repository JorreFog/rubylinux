"""SYNTHETIC Android 13 dumps.

No real capture from these devices exists yet. Everything here is composed from
the format strings in the Android and Qualcomm source files named beside each
function. Values such as 420 / 210.16 / 0.323 nits, the port numbers 131 and 132
and the Thor's screen sizes are figures an owner published for a real Thor
(github.com/mabencs/Dragon-Age-Origins-Recomp-Android-Duo, device/thor-profile.md).
They are single facts, not a dump. The names, serial and addresses are invented,
to test that they are removed.

Run this file to rewrite the readable samples in fixtures/.
"""

import os

LABEL = "SYNTHETIC: composed from source format strings, not captured from a device\n"

TOP, BOTTOM = 4630946441858561667, 4630946482288158084
PQ, HLG, P3, SRGB = 0x09C60000, 0x0A060000, 0x088A0000, 0x08810000
NAMES = {PQ: "BT2020_PQ", HLG: "BT2020_HLG", P3: "DISPLAY_P3", SRGB: "V0_SRGB", 0: "UNKNOWN"}

SERIAL = "a1b2c3d4SECRET"
PLANTED = ["com.secretbank.wallet", "Anna Andersson", "anna@example.com", "192.168.1.77",
           "AA:BB:CC:DD:EE:FF", SERIAL, "HOMEWIFI", "fe80:12:34:56:78:9a:bc:de", "SN-777-MONITOR",
           "secretbank"]

APP = "SurfaceView[com.limelight/com.limelight.Game](BLAST)#412"
BANK = "com.secretbank.wallet/com.secretbank.wallet.Main (Anna Andersson HDR z: 9 composition: x)#88"


def layer(name, dataspace=SRGB, route="DEVICE", transform=4, fmt="RGBA_8888_UBWC",
          frame=(0, 0, 1080, 1920), after=None, transfer=None, override="0x0", rotator="inl",
          after_size=(1080, 1920), crop=(1920, 1080)):
    """`after` is the format printed for the rotator's output, if the rotator is used.

    `rotator` is "inl" (inline) or "off" (offline). For inline rotation the real driver may
    leave that buffer unset, which prints as 0 x 0 and RGBA_8888.
    """
    return dict(name=name, ds=dataspace, route=route, tr=transform, fmt=fmt, frame=frame,
                after=after, override=override, rot=rotator, asize=after_size, crop=crop,
                transfer=transfer if transfer is not None else
                {PQ: 16, HLG: 18}.get(dataspace, 13))


def screen(ident=TOP, hwc=0, name="icna3520 amol", size=(1080, 1920), layers=(), mode=None,
           sdm_mode=None, color_mode=9, target=P3, hdr10=True, power="On", hdr_panel=True):
    """`mode` is what the composer prints, `sdm_mode` the mode really applied.

    By default the composer says HDR whenever an HDR layer exists, even one left to the
    graphics chip, as [QC] HWCDisplay::BuildLayerStack() does. The applied mode stays SDR.
    """
    present = "HDR" if any(x["ds"] in (PQ, HLG) for x in layers) else "SDR"
    return dict(id=ident, hwc=hwc, name=name, size=size, layers=list(layers),
                mode=mode or present, sdm=sdm_mode or mode or "SDR", cm=color_mode, target=target, hdr10=hdr10, power=power,
                hdr_panel=hdr_panel)


def _output_layer(i, x):
    # CompositionEngine/src/OutputLayer.cpp dump(), OutputLayerCompositionState.cpp dump()
    number = {"CLIENT": 1, "DEVICE": 2}[x["route"]]
    turn = {0: "0x0", 4: "ROT_90", 7: "ROT_270"}[x["tr"]]
    region = "        Region visibleRegion (this=0xb4000071, count=1)\n    [  0,   0, 1080, 1920]\n"
    return (
        "  - Output Layer 0xb40000712%03x(%s)\n" % (i, x["name"]) + region +
        "      forceClientComposition=false clearClientTarget=false displayFrame=[%d %d %d %d] "
        % x["frame"] +
        "sourceCrop=[0.000000 0.000000 %.6f %.6f] bufferTransform=%s (%d) "
        % (x["crop"] + (turn, x["tr"])) +
        "dataspace=%s (%d) whitePointNits=500.000000 dimmingRatio=1.000000 " % (
            NAMES[x["ds"]], x["ds"]) +
        "override buffer=%s override acquire fence=0x0 " % x["override"] +
        "override display frame=[0 0 -1 -1] override dataspace=UNKNOWN (0) \n"
        "      hwc: layer=0x08%x composition=%s (%d) \n" % (0x20 + i, x["route"], number))


def _composer(s):
    # [QC] hwc_display.cpp HWCDisplay::Dump(), HWCColorMode::Dump()
    t = "\n------------HWC----------------\nHWC2 display_id: %d\n" % s["hwc"]
    client = any(x["route"] == "CLIENT" for x in s["layers"])
    for i, x in enumerate(s["layers"]):
        kind = x["route"].capitalize()
        t += "layer: %4d name: %100s z: %d composition: Device/%s alpha: 255 format: %22s" % (
            0x20 + i, x["name"], i, kind, x["fmt"])
        t += " dataspace:0x%08x transform: %d/0/0 buffer_id: 0x5f00%02x secure: 0\n" % (
            x["ds"], {0: 0, 4: 90, 7: 270}[x["tr"]], i)
    if client:
        ten = "RGBA_1010102_UBWC" if s["target"] in (PQ, HLG) else "RGBA_8888_UBWC"
        t += "\n---------client target---------\nformat: %14s dataspace:0x%08x" % (ten, s["target"])
        t += "  buffer_id: 0x5fff secure: 0\n"
    t += "\n----------Color Modes---------\ncolor modes supported: \n"
    t += "mode: 0 RIs { 0 dynamic_range [ 0 ] } \nmode: 9 RIs { 0 dynamic_range [ 0 1 ] } \n"
    t += "current mode: 9\ncurrent render_intent: 0\ncurrent dynamic_range: %s\n" % s["mode"]
    t += "current transform: \n  1.00   0.00   0.00   0.00 \n"
    # [QC] display_builtin.cpp DisplayBuiltIn::Dump()
    t += "\n------------SDM----------------\ndevice type:0 DrawMethod: 0\n"
    t += "state: 1 vsync on: 1 max. mixer stages: 11\nnum configs: 2 active config index: 1\n"
    t += "Display Attributes:\n Mode:Command Primary:true DynFPS:false\n HDR Panel:%s" % (
        str(s["hdr_panel"]).lower())
    t += " QSync:false DynBitclk:false\n Left Split:1080 Right Split:0\n PartialUpdate:false\n"
    t += " FPS min:120 max:120 cur:120 TransferTime: 0us MaxBrightness:3413\n"
    t += " Display WxH: %dx%d MixerWxH: %dx%d DPI: 369.3x369.8 LM_Split: false\n" % (s["size"] * 2)
    t += "Current Color Mode: gamut 1 gamma 1 intent 0 Dynamice_range %s\n\n" % s["sdm"]
    rule = ("|-----|---------------|-----------|------|-------------|--------------------------"
            "|---------------------|---------------------|----|------------|-----------|----|-----"
            "|----|\n")
    t += rule + ("| Idx |   Comp Type   |   Split   | Pipe |    W x H    |          Format       "
                 "   |  Src Rect (L T R B) |  Dst Rect (L T R B) |  Z | Pipe Flags | Deci(HxV) "
                 "| CS | Rng | Tr |\n") + rule
    form = ("| %3s | %13s | %9s | %4d | %4d x %4d | %24s | %4d %4d %4d %4d | %4d %4d %4d %4d "
            "| %2s | %10s | %9s | %2s | %3s | %2s |\n")
    src, dst = (0, 0, 1920, 1080), (0, 0) + s["size"]
    rows = [(i, x) for i, x in enumerate(s["layers"]) if x["route"] == "DEVICE"]
    for z, (i, x) in enumerate(rows):
        idx, kind, fmt, wide = str(i), "SDE", x["fmt"], (1920, 1080)
        if x["after"]:
            t += form % ((idx, kind, "Rot-%s-1" % x["rot"], 0, 1920, 1080, fmt) + src + dst +
                         ("-", "-    ", "-    ", "-", "-", "-"))
            idx, kind, fmt, wide = "", "", x["after"], x["asize"]
        t += form % ((idx, kind, "Rot-inl-1" if x["after"] and x["rot"] == "inl" else "Pipe-1",
                      60 + z) + wide + (fmt,)
                     + src + dst + (str(z), "0x00000004", "  0 x   0",
                                    "9" if x["ds"] in (PQ, HLG) else "1", "2", str(x["transfer"])))
    if client:
        t += form % (("%d" % len(s["layers"]), "GPU_TARGET", "Pipe-1", 70, 1080, 1920,
                      "RGBA_8888_UBWC") + dst + dst +
                     (str(len(rows)), "0x00000000", "  0 x   0", "1", "1", "13"))
    # A made-up vendor line, standing in for output of the closed resource manager.
    t += "AynToneMapper: hdr lut enabled for Anna Andersson com.secretbank.wallet nits 420\n"
    return t + rule + "\n"


def surfaceflinger(screens, composer=True, cut=None, virtual=True):
    # SurfaceFlinger.cpp dumpAllLocked()
    t = LABEL + "Build configuration: [sf PRESENT_TIME_OFFSET=0]\n\nDisplay identification data:\n"
    for s in screens:
        t += 'Display %d (HWC display %d): port=%d pnpId=QCM displayName="%s"\n' % (
            s["id"], s["hwc"], s["id"] & 255, s["name"])
    t += "\nWide-Color information:\nDevice has wide color built-in display: 1\n"
    t += "Device uses color management: 1\nDisplayColorSetting: Managed\n"
    for s in screens:
        t += "Display %d color modes:\n    ColorMode::NATIVE (0)\n    ColorMode::SRGB (7)\n" % s["id"]
        t += "    ColorMode::DISPLAY_P3 (9)\n    Current color mode: ColorMode::DISPLAY_P3 (9)\n"
    t += "\nVisible layers (count = 9)\nComposition layers\n"
    for s in screens:
        for i, x in enumerate(s["layers"]):
            t += "* Layer 0xb40000712%03x (%s)\n" % (i, x["name"])
            t += "      isOpaque=true hasProtectedContent=false isColorspaceAgnostic=false "
            t += "dataspace=%s (%d) hdr metadata types=3 dimming enabled=true \n" % (
                NAMES[x["ds"]], x["ds"])
    t += "Displays (%d entries)\n" % len(screens)
    for i, s in enumerate(screens):
        t += 'Display %d (internal%s, "%s")\n   deviceProductInfo={name="%s", ' % (
            s["id"], ", primary" if i == 0 else "", "Built-in Screen", SERIAL)
        t += "manufacturerPnpId=QCM, productId=1, manufactureYear=1990, relativeAddress=[]}\n"
        t += "   powerMode=%s\n\n" % s["power"]
    for s in screens:
        turned = any(x["tr"] for x in s["layers"])
        t += 'Display %d (physical, "%s")\n   Composition Display State:\n' % (
            s["id"], "Built-in Screen")
        t += "   isEnabled=true isSecure=true usesDeviceComposition=true \n"
        t += "   usesClientComposition=%s flipClientTarget=false reusedClientComposition=false \n" % (
            "true" if any(x["route"] == "CLIENT" for x in s["layers"]) else "false")
        t += "   layerFilter={layerStack=0 toInternalDisplay=true }\n"
        t += "   transform (%s) (%s)\n" % (("ROT_90", "ROTATE TRANSLATE") if turned else
                                           ("ROT_0", "IDENTITY"))
        t += "   needsFiltering=false \n   colorMode=DISPLAY_P3 (%d) renderIntent=COLORIMETRIC (0) " \
            % s["cm"]
        t += "dataspace=%s (%d) targetDataspace=UNKNOWN (0) \n" % (NAMES[s["target"]], s["target"])
        t += "   displayBrightnessNits=-1.000000 sdrWhitePointNits=-1.000000 \n\n"
        t += "   Composition Display Color State:\n   HWC Support: wideColorGamut=true "
        t += "hdr10plus=false hdr10=%s hlg=true dv=false metadata=7 \n\n" % (
            str(s["hdr10"]).lower())
        t += "   Composition RenderSurface State:\n   size=[%d %d] ANativeWindow=0xb400 (format 1) " \
            "flips=5 \n\n   %d Layers\n" % (s["size"] + (len(s["layers"]),))
        t += "".join(_output_layer(i, x) for i, x in enumerate(s["layers"])) + "\n"
    if virtual:
        t += 'Display 9223372036854775809 (virtual, "Anna Andersson TV")\n'
        t += "   Composition Display State:\n   isEnabled=true isSecure=false \n   0 Layers\n\n"
    t += "SurfaceFlinger global state:\n"
    dash = "-" * 176 + "\n"
    for s in screens:  # Layer.cpp miniDumpHeader(), miniDump()
        t += "Display %d (active) HWC layers:\n" % s["id"] + dash + " Layer name\n           Z | \n"
        t += dash
        for i, x in enumerate(s["layers"]):
            t += " %s\n  rel %6d |            1 | %10s | %10s | %4d %4d %4d %4d | " % (
                (x["name"], i, x["route"], "ROT_90" if x["tr"] else "0x0") + x["frame"])
            t += "   0.0    0.0 1920.0 1080.0 | %41s    [*]\n" % "" + dash
        t += "\n"
    t += "h/w composer state:\n  h/w composer enabled\n"
    if composer:
        # HWCSession::Dump() limits all screens together to 16384 bytes.
        t += "".join(_composer(s) for s in screens)[:cut or 16384]
    t += "\nGraphicBufferAllocator buffers:\n0xb400: 100 KiB | %s\n" % BANK
    for s in screens:  # LayerProtoParser.cpp Layer::to_string()
        for x in s["layers"]:
            t += "+ BufferStateLayer (%s) uid=10231\n  Region VisibleRegion (this=0 count=1)\n" \
                % x["name"]
            t += "      layerStack=   0, z=        1, pos=(0,0), size=(1920,1080), crop=[0], "
            t += "isProtected=0, dataspace=%s, defaultPixelFormat=%s, tr=[1.00]\n" % (
                "BT2020 SMPTE 2084 Limited range" if x["ds"] == PQ else "BT709 sRGB Full range",
                "RGBA_1010102" if x["ds"] == PQ else "RGBA_8888")
            t += "      parent=HDR %s\n      zOrderRelativeOf=none\n" % BANK
            t += "      activeBuffer=[1920x1080:1920,Unknown 0x7fa30c04], tr=[0] queued-frames=0"
            t += " metadata={ownerUID:10231, owner:com.secretbank.wallet},\n"
    return t


def display(infos, hbm=False):
    """infos: list of (physical id, logical id, (w, h), types, (max, avg, min), disabled)

    [FB] DisplayManagerService.dumpInternal() and the toString() methods it calls.
    """
    def caps(types, nits):
        return ("HdrCapabilities{mSupportedHdrTypes=%s, mMaxLuminance=%s, mMaxAverageLuminance=%s,"
                " mMinLuminance=%s}" % ((list(types),) + nits))
    data = ("HBM{minLux: 10000.0, transition: 0.8, timeWindow: 1800000ms, timeMax: 300000ms,"
            " timeMin: 60000ms, thermalStatusLimit: 2, allowInLowPowerMode: false,"
            " minimumHdrPercentOfScreen: 0.5} ") if hbm else "null"
    t = LABEL + "DISPLAY MANAGER (dumpsys display)\n  mOnlyCode=false\n\n"
    t += "Display Devices: size=%d\n" % (len(infos) + 1)
    for phys, _, size, types, nits, _ in infos:
        t += '  DisplayDeviceInfo{"%s": uniqueId="local:%d", %d x %d, modeId 2, defaultModeId 1, ' % (
            "Built-in Screen", phys, size[0], size[1])
        t += "supportedModes [{id=1, width=%d, height=%d, fps=120.0}], colorMode 9, " % size
        t += "supportedColorModes [0, 7, 9], hdrCapabilities %s, " % caps(types, nits)
        t += "allmSupported false, density 369, touch INTERNAL, rotation 0, type INTERNAL, "
        t += "address {port=%d, model=0x40446d40c8d6b6}, deviceProductInfo DeviceProductInfo{" % (
            phys & 255)
        t += "name=%s}, state ON, FLAG_SECURE, installOrientation 0}\n" % SERIAL
        t += "    mPhysicalDisplayId=%d\n    mActiveColorMode=9\n" % phys
        t += "    mDisplayDeviceConfig=DisplayDeviceConfig{mLoadedFrom=/vendor/etc/displayconfig/"
        t += "display_id_%d.xml, mNits=[2.0, 500.0], isHbmEnabled=%s, mHbmData=%s, mQuirks=[]}\n" % (
            phys, str(hbm).lower(), data)
    t += '  DisplayDeviceInfo{"Anna Andersson TV": uniqueId="virtual:com.secretbank.wallet,10231,'
    t += 'Anna,0", 1920 x 1080, modeId 9, hdrCapabilities null, touch NONE, rotation 0, '
    t += "type VIRTUAL, state ON, owner com.secretbank.wallet (uid 10231)}\n"
    t += "\nLogicalDisplayMapper:\n  Logical Displays: size=%d\n" % len(infos)
    for phys, logical, size, types, nits, disabled in infos:
        t += "  Display %d:\n    mDisplayId=%d\n    mLayerStack=%d\n" % (logical, logical, logical)
        for kind, real, turn in (("Base", size, 0), ("Override", size[::-1], 1)):
            t += '    m%sDisplayInfo=DisplayInfo{"Built-in Screen", displayId %d", ' % (kind, logical)
            t += "displayGroupId 0, FLAG_SECURE, real %d x %d, hdrCapabilities %s, " % (
                real + (caps(types, nits),))
            t += "userDisabledHdrTypes %s, minimalPostProcessingSupported false, rotation %d, " % (
                list(disabled), turn)
            t += 'state ON, type INTERNAL, uniqueId "local:%d", app 1920 x 1080, ' % phys
            t += "layerStack %d, colorMode 9, supportedColorModes [0, 7, 9], owner %s " % (
                logical, "com.secretbank.wallet")
            t += "(uid 10231), installOrientation ROTATION_0}\n"
    t += "\nDisplay Power Controllers: size=%d\n" % len(infos)
    for _, logical, *_ in infos:
        t += "\nDisplay Power Controller:\n  mDisplayId=%d\n  mLightSensor=null\n" % logical
        t += "HighBrightnessModeController:\n  mBrightness=0.5\n  mHbmMode=off\n"
        t += "  mHbmStatsState=HBM_OFF\n  mHbmData=%s\n  mIsHdrLayerPresent=false\n" % data
        t += "  mEvents=\n  SkinThermalStatusObserver:\n    mStarted: false\n"
    t += "BrightnessTracker state:\n  events: com.secretbank.wallet user anna@example.com\n"
    return t


THOR = [(TOP, 0, (1080, 1920), (2, 3), (420.0, 210.1615, 0.323), ()),
        (BOTTOM, 4, (1080, 1240), (2, 3), (500.0, 500.0, 0.0), ())]
PORTAL = [(TOP, 0, (1080, 1920), (2, 3), (420.0, 210.1615, 0.323), ())]

# ThermalManagerService.java dump()
THERMAL = LABEL + """IsStatusOverride: false
ThermalEventListeners:
\tcallbacks: 1
Thermal Status: 0
Cached temperatures:
\tTemperature{mValue=31.2, mType=3, mName=skin, mStatus=0}
HAL Ready: true
Current temperatures from HAL:
\tTemperature{mValue=33.5, mType=3, mName=skin, mStatus=0}
\tTemperature{mValue=45.0, mType=0, mName=CPU0, mStatus=0}
Current cooling devices from HAL:
"""

# MediaPlayerService.cpp dumpCodecDetails()
MEDIA = LABEL + """ Client
  pid(4321), connId(12), name com.secretbank.wallet
Decoder infos by media types:
=============================

Media type 'audio/mp4a-latm':
  Decoder "c2.android.aac.decoder" supports
    profile/levels: [
       4096/    0 (HE/??) ]

Media type 'video/av01':
  Decoder "c2.android.av1.decoder" supports
    aliases: []
    attributes: 0x2: [
      encoder: 0,
      vendor: 0,
      software-only: 1,
      hw-accelerated: 0 ]
    owner: "codec2::software"
    profile/levels: [
          2/  512 (Main10/5),
       4096/  512 (Main10HDR10/5) ]

Media type 'video/hevc':
  Decoder "c2.qti.hevc.decoder" supports
    attributes: 0xa: [
      encoder: 0,
      vendor: 1,
      software-only: 0,
      hw-accelerated: 1 ]
    profile/levels: [
          1/8388608 (Main/Main 5.2),
       4096/8388608 (Main10HDR10/Main 5.2) ]
"""

PROPS = {
    "ro.product.manufacturer": "AYN", "ro.product.model": "AYN Thor", "ro.product.device": "kalama",
    "ro.board.platform": "kalama", "ro.soc.model": "QCS8550", "ro.build.version.release": "13",
    "ro.build.version.sdk": "33", "ro.build.version.security_patch": "2024-01-05",
    "ro.build.display.id": "Thor_V1.0.0.492_20261216_000000_user", "ro.boot.flash.locked": "0",
    "ro.boot.verifiedbootstate": "orange", "ro.boot.vbmeta.device_state": "unlocked",
    "ro.boot.slot_suffix": "_a", "service.sf.present_timestamp": "1", "ro.serialno": SERIAL, "dhcp.wlan0.ipaddress": "192.168.1.77",
}


def hdr_layer(**kw):
    return layer(APP, PQ, **{**{"fmt": "Y_CBCR_420_TP10_UBWC", "after": "Y_CBCR_420_TP10_UBWC"},
                             **kw})


def works():
    return screen(layers=[hdr_layer(), layer(BANK)], mode="HDR")


def rotator_8bit():
    return screen(layers=[hdr_layer(after="RGBA_8888_UBWC", rotator="off")])


def inline_unset():
    """What the public driver prints for a normal inline rotation: an empty output buffer."""
    return screen(layers=[hdr_layer(after="RGBA_8888", after_size=(0, 0)), layer(BANK)], mode="HDR")


def inline_unclear():
    """HDR mode, and an inline rotator with a real 8-bit output buffer."""
    return screen(layers=[hdr_layer(after="RGBA_8888")], mode="HDR")


def sdr_mode():
    """The composer sees an HDR layer, but there was no HDR mode to apply."""
    return screen(layers=[hdr_layer()])


def gpu():
    return screen(layers=[hdr_layer(route="CLIENT"), layer(BANK, route="CLIENT")])


def prerotated():
    return screen(layers=[hdr_layer(transform=0, fmt="RGBA_1010102_UBWC", after=None)], mode="HDR")


def bottom(**kw):
    return screen(BOTTOM, 1, "ch13726a vide", (1080, 1240), hdr_panel=False,
                  **{**{"layers": [layer(BANK, frame=(0, 0, 1080, 1240))]}, **kw})


SAMPLES = {
    "surfaceflinger-hdr-gets-through.txt": lambda: surfaceflinger([works(), bottom()]),
    "surfaceflinger-lost-in-rotator.txt": lambda: surfaceflinger([rotator_8bit(), bottom()]),
    "surfaceflinger-hdr-turned-by-hardware.txt": lambda: surfaceflinger(
        [inline_unset(), bottom()]),
    "surfaceflinger-rotator-unclear.txt": lambda: surfaceflinger([inline_unclear(), bottom()]),
    "surfaceflinger-lost-in-sdr-mode.txt": lambda: surfaceflinger([sdr_mode(), bottom()]),
    "surfaceflinger-lost-in-gpu.txt": lambda: surfaceflinger([gpu(), bottom()]),
    "display-thor.txt": lambda: display(THOR),
}

if __name__ == "__main__":
    here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures")
    for sample, make in SAMPLES.items():
        with open(os.path.join(here, sample), "w", encoding="utf-8", newline="\n") as f:
            f.write(make())
