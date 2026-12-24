"""Reads Android 13 `dumpsys` text. Each pattern names the source that prints it.

[FN] LineageOS/android_frameworks_native, lineage-20.0
     (SF = services/surfaceflinger, CE = SF/CompositionEngine/src)
[FB] aosp-mirror/platform_frameworks_base, android13-release
     (DISP = services/core/java/com/android/server/display)
[AV] LineageOS/android_frameworks_av, lineage-20.0
[QC] LineageOS/android_hardware_qcom_display, lineage-20.0-caf-sm8550

AYN's build may differ. Numbers are used in preference to names, because enum
names vary between builds. A field that is missing or odd becomes None. These run on
text that redact.py has rebuilt, and every run of digits is bounded.
"""

import re

HDR_TYPE_NAMES = {1: "Dolby Vision", 2: "HDR10", 3: "HLG", 4: "HDR10+"}


def transfer(dataspace):
    """'pq', 'hlg', 'sdr', or None if unknown.

    The transfer function is bits 22-26 of an Android dataspace: ST2084 is 7 and HLG
    is 8. So BT2020_PQ is 163971072 and BT2020_ITU_PQ is 298188800.
    """
    if dataspace is None:
        return None
    return {7: "pq", 8: "hlg"}.get((dataspace >> 22) & 0x1F, "sdr")


def is_hdr(dataspace):
    return transfer(dataspace) in ("pq", "hlg")


def is_extended_range(dataspace):
    """scRGB: range bits (27-29) equal 3."""
    return dataspace is not None and ((dataspace >> 27) & 7) == 3


def format_bits(name):
    """Bits per colour for a name from [QC] sdm/libs/utils/formats.cpp GetFormatString()."""
    if not name or name == "UNKNOWN":
        return None
    if "16161616F" in name:
        return 16
    if re.search(r"1010102|2101010|P010|TP10", name):
        return 10
    if re.match(r"(?:ARGB|RGBA|BGRA|XRGB|RGBX|BGRX)_8888|(?:RGB|BGR)_888|Y_C", name):
        return 8
    return None


def _int(text):
    try:
        return int(text, 0) if len(text) <= 24 else None
    except (TypeError, ValueError):
        return None


def _num(pattern, text):
    m = re.search(pattern, text)
    return _int(m.group(1)) if m else None


def _float(pattern, text):
    m = re.search(pattern, text)
    try:
        return float(m.group(1)) if m else None
    except ValueError:
        return None


def _bool(pattern, text):
    m = re.search(pattern, text)
    return {"true": True, "1": True, "false": False, "0": False}.get(m.group(1)) if m else None


def _enum(key, text):
    """The number in 'key=NAME (123) ', as [FN] CE/DumpHelpers.cpp dumpVal() prints enums."""
    return _num(r"(?:^|\s)%s=[^=()]*\((-?\d{1,20})\)" % re.escape(key), text)


# [FN] OutputLayerCompositionState.cpp dumpHwc(): composer Composition enum.
COMPOSITION = {1: "gpu", 2: "display", 3: "display", 4: "display", 5: "display", 6: "display"}


def parse_surfaceflinger(text):
    sf = {
        "outputs": {},      # display id -> what SurfaceFlinger decided
        "hwc_ids": {},      # display id -> composer's own display number
        "panel_names": {},  # display id -> name in the EDID
        "power": {},
        "composer": {},     # composer display number -> Qualcomm's own report
        "evidence": {},
        "unknown_lines": [],
        "color_modes": {},
    }
    out = layer = None
    for line in text.splitlines():
        if line.startswith("~ "):
            sf["unknown_lines"].append(line)
            continue
        # [FN] SF/SurfaceFlinger.cpp dumpDisplayIdentificationData()
        m = re.match(r"Display (\d{1,20}) \(HWC display (\d{1,20})\):(.*)", line)
        if m:
            sf["hwc_ids"][int(m.group(1))] = int(m.group(2))
            name = re.search(r'displayName="([^"]*)"', m.group(3))
            if name and name.group(1) != "<name>":
                sf["panel_names"][int(m.group(1))] = name.group(1)
            continue
        # [FN] SF/SurfaceFlinger.cpp dumpWideColorInfo()
        m = re.match(r"Display (\d{1,20}) color modes:", line)
        if m:
            modes = sf["color_modes"].setdefault(int(m.group(1)), [])
            continue
        m = re.match(r"    ColorMode::(\w+) \((\d{1,20})\)", line)
        if m and sf["color_modes"]:
            modes.append(m.group(1))
            continue
        # [FN] SF/DisplayDevice.cpp getDebugName() and dump(). A virtual display has the
        # same heading in both dumps, so note its id here and carry on below.
        m = re.match(r"Display (\d{1,20}) \(virtual, ", line)
        if m:
            power_id = int(m.group(1))
            sf["power"].setdefault(power_id, None)
        m = re.match(r"Display (\d{1,20}) \((?:internal|external)(?:, primary)?, ", line)
        if m:
            power_id, out, layer = int(m.group(1)), None, None
            sf["power"].setdefault(power_id, None)
            continue
        m = re.match(r"   powerMode=(\w+)", line)
        if m and sf["power"]:
            sf["power"][power_id] = m.group(1)
            sf["evidence"][("power", power_id)] = line
            continue
        # [FN] CE/Display.cpp dump()
        m = re.match(r"Display (\d{1,20}) \((physical|virtual), ", line)
        if m:
            layer = None
            out = {"physical": m.group(2) == "physical", "layers": [], "color_mode": None,
                   "dataspace": None, "client_composition": None, "hdr10": None,
                   "enabled": None, "orientation": None, "client_format": None, "line": {}}
            sf["outputs"][int(m.group(1))] = out
            continue
        if re.match(r"-+HWC-+$", line) or re.match(r"Display \d{1,20} \(\w+\) HWC layers:", line):
            out = layer = None
        if out is None:
            continue
        # [FN] CE/OutputLayer.cpp dump()
        m = re.match(r"  - Output Layer \w+\((.*)\)$", line)
        if m:
            layer = {"name": m.group(1), "dataspace": None, "composition": None,
                     "transform": None, "frame": None, "crop": None, "overridden": False,
                     "lines": [line]}
            out["layers"].append(layer)
            continue
        if layer is not None:
            # [FN] CE/OutputLayerCompositionState.cpp dump()
            if line.startswith("      forceClientComposition="):
                layer["dataspace"] = _enum("dataspace", line.split("override ")[0])
                layer["transform"] = _enum("bufferTransform", line)
                m = re.search(r"displayFrame=\[(-?\d{1,20}) (-?\d{1,20}) (-?\d{1,20}) (-?\d{1,20})\]", line)
                if m:
                    layer["frame"] = tuple(int(v) for v in m.groups())
                m = re.search(r"sourceCrop=\[([-\d.]+) ([-\d.]+) ([-\d.]+) ([-\d.]+)\]", line)
                if m:
                    layer["crop"] = tuple(float(v) for v in m.groups())
                m = re.search(r"override buffer=(\S+)", line)
                layer["overridden"] = bool(m) and m.group(1) != "0x0"
                layer["lines"].append(line)
            elif line.startswith("      hwc: "):
                number = _enum("composition", line)
                name = re.search(r"composition=([A-Za-z_]+)", line)
                kind = COMPOSITION.get(number)
                # If the name and number disagree, trust neither.
                if name and kind and (name.group(1).upper() == "CLIENT") != (kind == "gpu"):
                    kind = None
                layer["composition"] = None if "No layer" in line else kind
                layer["lines"].append(line)
            continue
        # [FN] CE/OutputCompositionState.cpp dump()
        if line.startswith("   isEnabled="):
            out["enabled"] = _bool(r"isEnabled=(\w+)", line)
        elif line.startswith("   usesClientComposition="):
            out["client_composition"] = _bool(r"usesClientComposition=(\w+)", line)
            out["line"]["client"] = line
        elif line.startswith("   transform "):
            m = re.search(r"\((ROT_\w+|FLIP_\w)\)", line)
            out["orientation"] = m.group(1) if m else None
        elif line.startswith("   colorMode="):
            out["color_mode"] = _enum("colorMode", line)
            out["dataspace"] = _enum("dataspace", line)
            out["line"]["color"] = line
        # [FN] CE/DisplayColorProfile.cpp dump()
        elif line.startswith("   HWC Support: "):
            out["hdr10"] = _bool(r"\bhdr10=(\w+)", line)
            out["line"]["support"] = line
        # [FN] CE/RenderSurface.cpp dump()
        elif line.startswith("   size="):
            out["client_format"] = _num(r"\(format (\d{1,20})\)", line)
    _parse_composer(text, sf["composer"])
    return sf


def _parse_composer(text, result):
    """[QC] composer/hwc_display.cpp HWCDisplay::Dump(), once per screen.

    [QC] composer/hwc_session.cpp HWCSession::Dump() cuts the whole report at 16384
    bytes. On a two-screen device the second screen can be missing or incomplete.
    """
    start = re.search(r"^-+HWC-+$", text, re.M)
    if not start:
        return
    disp = None
    section = None
    index = None
    for line in text[start.start():].splitlines():
        m = re.match(r"HWC2 display_id: (\d{1,20})", line)
        if m:
            again = int(m.group(1)) in result
            disp = {"layers": [], "client_target": None, "dynamic_range": None,
                    "sdm_dynamic_range": None, "hdr_panel": None, "max_brightness": None,
                    "rows": [], "table_done": False, "stale": False, "conflict": again,
                    "line": {}}
            result[int(m.group(1))] = disp
            section, index = "layers", None
            continue
        if disp is None:
            continue
        m = re.match(r"-+(client target|Color Modes|SDM|HWC)-+$", line)
        if m:
            # Each heading appears once, in this order. A window's name can hold a line
            # break and so imitate one, and then the report can't be trusted.
            order = ("HWC", "layers", "client target", "Color Modes", "SDM")
            if m.group(1) != "HWC" and order.index(m.group(1)) <= order.index(section):
                disp["conflict"] = True
            section = m.group(1)
            continue
        m = re.match(r"layer: +(\d{1,20}) name: (.*) z: (\d{1,20}) composition: (\w+)/(\w+) (.*)$", line)
        if m:
            rest = m.group(6)
            fmt = re.search(r"format: +(\w+)", rest)
            turn = re.search(r"transform: +([-\d.]+)/(\w+)/(\w+)", rest)
            disp["layers"].append({
                "name": m.group(2), "requested": m.group(4), "selected": m.group(5),
                "format": fmt.group(1) if fmt else None,
                "dataspace": _num(r"dataspace: *(0x[0-9a-fA-F]+)", rest),
                "rotation": float(turn.group(1)) if turn else None, "line": line})
            continue
        if section == "client target" and line.startswith("format:"):
            fmt = re.search(r"format: +(\w+)", line)
            disp["client_target"] = {
                "format": fmt.group(1), "line": line,
                "dataspace": _num(r"dataspace: *(0x[0-9a-fA-F]+)", line)}
            continue
        if line.startswith(" Layers added or removed"):
            disp["stale"] = True
            continue
        # [QC] HWCColorMode::Dump(). This says only that an HDR layer is present, even
        # one the GPU draws: ApplyCurrentColorModeWithRenderIntent() sets it from
        # hdr_present before looking for a mode, and keeps it if there is none.
        # It counts only in its own section, so a window's name can't imitate it.
        m = re.match(r"current dynamic_range: (HDR|SDR)$", line)
        if m and section == "Color Modes":
            disp["conflict"] |= disp["dynamic_range"] not in (None, m.group(1))
            disp["dynamic_range"] = m.group(1)
            disp["line"]["range"] = line
            continue
        # [QC] sdm/libs/core/display_builtin.cpp DisplayBuiltIn::Dump(). This is the mode
        # that was really applied. The source does spell it "Dynamice_range"; accept the
        # correct spelling too.
        m = re.match(r"Current Color Mode: gamut \d{1,10} gamma (\d{1,10}) intent \d{1,10} "
                     r"Dynamice?_range ?(HDR|SDR)\b", line)
        if m and section == "SDM":
            disp["conflict"] |= disp["sdm_dynamic_range"] not in (None, m.group(2))
            # It prints HDR only if the mode has an HDR tone table. A mode whose gamma is
            # ST2084 (16) or HLG (18) without one is HDR too, so "SDR" is unclear there.
            disp["conflict"] |= m.group(2) == "SDR" and m.group(1) in ("16", "18")
            disp["sdm_dynamic_range"] = m.group(2)
            disp["line"]["sdm_range"] = line
            continue
        if re.match(r" ?HDR Panel:", line):
            disp["hdr_panel"] = _bool(r"HDR Panel:(\w+)", line)
            disp["line"]["panel"] = line
            continue
        value = _num(r"MaxBrightness:(\d{1,20})", line)
        if value is not None:
            disp["max_brightness"] = value
        # The hardware table. Columns, from the same Dump(): Idx, Comp Type, Split, Pipe,
        # W x H, Format, Src Rect, Dst Rect, Z, Pipe Flags, Deci, CS, Rng, Tr. A blank
        # Idx continues the layer above. "Rot-inl" and "Rot-off" are the rotator, whose
        # own row comes first and has "-" for Z. A ruled line after the rows ends the table.
        if line.startswith("|--"):
            disp["table_done"] = bool(disp["rows"])
        elif line.startswith("|"):
            cells = [c.strip() for c in line.strip("|").split("|")]
            if len(cells) < 13 or cells[0] == "Idx":
                continue
            if cells[0]:
                index = _int(cells[0])
                kind = cells[1]
            if index is None:
                continue
            disp["rows"].append({
                "index": index, "type": kind, "split": cells[2], "format": cells[5],
                "size": cells[4], "bits": format_bits(cells[5]),
                "transfer": _int(cells[13]) if len(cells) > 13 else None, "line": line})


# -- dumpsys display ------------------------------------------------------

def _hdr_caps(text):
    """[FB] core/java/android/view/Display.java, HdrCapabilities.toString()"""
    m = re.search(r"hdrCapabilities (null|HdrCapabilities\{(.*?)\})", text)
    if not m:
        return None
    if m.group(1) == "null":
        return {"types": [], "max": None, "avg": None, "min": None}
    types = re.search(r"mSupportedHdrTypes=\[([\d, ]*)\]", m.group(2))
    if not types:
        return None
    return {"types": [int(t) for t in re.findall(r"\d{1,20}", types.group(1))],
            "max": _float(r"mMaxLuminance=([-\w.]+)", m.group(2)),
            "avg": _float(r"mMaxAverageLuminance=([-\w.]+)", m.group(2)),
            "min": _float(r"mMinLuminance=([-\w.]+)", m.group(2))}


def _physical_id(text):
    value = _num(r'uniqueId=?\s?"local:(-?\d{1,20})"', text)
    # Java prints the id as a signed number, SurfaceFlinger as an unsigned one.
    return None if value is None else value & 0xFFFFFFFFFFFFFFFF


def parse_display(text):
    devices, logical, hbm, config = {}, {}, {}, {}
    current = base = None
    context = None
    for line in text.splitlines():
        s = line.strip()
        # [FB] DISP/DisplayDeviceInfo.java toString()
        if s.startswith("DisplayDeviceInfo{"):
            current = _physical_id(s)
            size = re.search(r"\b(\d{1,20}) x (\d{1,20}), modeId", s)
            if current is not None:
                devices[current] = {
                    "size": tuple(int(v) for v in size.groups()) if size else None,
                    "caps": _hdr_caps(s), "line": s,
                    "external": bool(re.search(r"\btype EXTERNAL", s)),
                    "color_mode": _num(r"\bcolorMode (\d{1,20})", s)}
            continue
        if s.startswith("mDisplayDeviceConfig=") and current is not None:
            # [FB] DISP/DisplayDeviceConfig.java toString()
            loaded = re.search(r"mLoadedFrom=([^,}]+)", s)
            config[current] = {"loaded_from": loaded.group(1) if loaded else None,
                               "hbm": _bool(r"isHbmEnabled=(\w+)", s)}
            continue
        if s == "Display Power Controller:":
            context = "power"
            continue
        m = re.match(r"mDisplayId=(\d{1,20})$", s)
        if m:
            base = int(m.group(1))
            if context == "hbm":
                context = None  # what follows is about another display
            continue
        # [FB] DISP/LogicalDisplay.java dumpLocked(), core/java/android/view/DisplayInfo.java
        m = re.match(r"(mBaseDisplayInfo|mOverrideDisplayInfo)=DisplayInfo\{", s)
        if m and base is not None:
            entry = logical.setdefault(base, {
                "physical": None, "caps": None, "disabled": None, "rotation": None,
                "size": None, "line": None, "disabled_line": None})
            entry["rotation"] = _num(r"\brotation (\d)", s)
            real = re.search(r"\breal (\d{1,20}) x (\d{1,20})", s)
            entry["size"] = tuple(int(v) for v in real.groups()) if real else entry["size"]
            if m.group(1) == "mBaseDisplayInfo":
                off = re.search(r"userDisabledHdrTypes \[([\d, ]*)\]", s)
                entry.update(physical=_physical_id(s), caps=_hdr_caps(s), line=s,
                             disabled=[int(t) for t in re.findall(r"\d{1,20}", off.group(1))]
                             if off else None)
            continue
        # [FB] DISP/HighBrightnessModeController.java dumpLocal(), one per logical display
        if s == "HighBrightnessModeController:" and context == "power" and base is not None:
            context = "hbm"
            hbm[base] = {"mode": None, "configured": None, "hdr_layer": None, "lines": []}
            continue
        if context == "hbm":
            m = re.match(r"(mHbmMode|mHbmData|mIsHdrLayerPresent)=(.*)$", s)
            if m:
                entry = hbm[base]
                entry["lines"].append(s)
                if m.group(1) == "mHbmMode":
                    entry["mode"] = m.group(2)
                elif m.group(1) == "mHbmData":
                    entry["configured"] = m.group(2) != "null"
                else:
                    entry["hdr_layer"] = m.group(2) == "true"
    return {"devices": devices, "logical": logical, "hbm": hbm, "config": config}


# -- the small ones -------------------------------------------------------

def parse_disabled(text):
    """[FB] DISP/DisplayManagerShellCommand.java getUserDisabledHdrTypes()"""
    m = re.search(r"User disabled HDR types: \[([\d, ]*)\]", text)
    return [int(t) for t in re.findall(r"\d{1,20}", m.group(1))] if m else None


def parse_thermal(text):
    """[FB] ThermalManagerService.java dump()"""
    skin = re.findall(r"Temperature\{mValue=([-\d.E]+), mType=3,", text.split("HAL:")[-1])
    return {"status": _num(r"^Thermal Status: (\d{1,20})", text) if text.startswith("Thermal")
            else _num(r"\nThermal Status: (\d{1,20})", text),
            "skin": max((float(v) for v in skin), default=None)}


def parse_media(text):
    """[AV] MediaPlayerService.cpp dumpCodecDetails().

    Returns media type -> {'hw_hdr10': bool, 'sw_hdr10': bool}. HDR10 is profile 4096
    (0x1000) for both HEVC and AV1, and 4096/8192 for VP9: MediaCodecConstants.h.
    """
    found = {}
    mime = codec = None
    hardware = {}
    for line in text.splitlines():
        m = re.match(r"Media type '([^']+)':", line)
        if m:
            mime = m.group(1).lower()
            found[mime] = {"hw_hdr10": False, "sw_hdr10": False, "lines": []}
            codec = None
            continue
        m = re.match(r'  (\w+) "([^"]+)" supports', line)
        if m:
            codec = m.group(2) if m.group(1).lower() == "decoder" else None
            continue
        if not mime or not codec:
            continue
        m = re.match(r"\s+hw-accelerated: (\d)", line)
        if m:
            hardware[codec] = m.group(1) == "1"
            continue
        m = re.match(r"\s+(\d{1,20})/ *\d{1,20} \(", line)
        if m and int(m.group(1)) in ((4096, 8192) if "vp9" in mime else (4096,)):
            hw = hardware.get(codec, not re.match(r"c2\.android|OMX\.google", codec))
            found[mime]["hw_hdr10" if hw else "sw_hdr10"] = True
            found[mime]["lines"].append("%s %s: %s" % (mime, codec, line.strip()))
    return found


PANELS = (
    ("icna3512", "ICNA3512, the Portal's original panel"),
    ("vtdr6130", "VTDR6130 (Visionox), used in newer Portals"),
    ("icna3520", "ICNA3520, the Thor's top screen"),
    ("ch13726", "CH13726A, the Thor's bottom screen"),
)


def panel_from_name(name):
    for key, label in PANELS:
        if key in (name or "").lower():
            return label
    return None


def parse_device(props):
    """Facts about the handheld from the fixed property list."""
    def get(name):
        return props.get(name) or None
    chip = (get("ro.soc.model") or "").upper()
    board = " ".join(filter(None, (get("ro.board.platform"), get("ro.product.device")))).lower()
    lite = "SM8250" in chip or "kona" in board
    main = "8550" in chip or "kalama" in board
    names = " ".join(filter(None, (get("ro.product.model"), get("ro.build.display.id")))).lower()
    kind = "Thor" if "thor" in names else "Portal" if "portal" in names else None

    # Two properties describe the lock. If they disagree, say so.
    flash = {"1": "locked", "0": "unlocked"}.get(get("ro.boot.flash.locked"))
    vbmeta = get("ro.boot.vbmeta.device_state")
    vbmeta = vbmeta if vbmeta in ("locked", "unlocked") else None
    lock = flash or vbmeta or "not reported"
    if flash and vbmeta and flash != vbmeta:
        lock = "unclear, two properties disagree"
    slot = get("ro.boot.slot_suffix")
    return {"model": get("ro.product.model"), "maker": get("ro.product.manufacturer"),
            "kind": kind, "chip": chip or None,
            "family": "conflict" if lite and main else "lite" if lite else "8550" if main else None,
            "android": get("ro.build.version.release"), "build": get("ro.build.display.id"),
            "patch": get("ro.build.version.security_patch"), "lock": lock,
            "boot_state": get("ro.boot.verifiedbootstate"),
            "slot": slot.strip("_") if slot else None}


def luminance_note(caps):
    if not caps or caps["max"] is None:
        return None
    top, low = caps["max"], caps["min"]
    if abs(top - 420) < 0.5 and low is not None and abs(low - 0.323) < 0.002:
        return ("420 / 0.323 is a Qualcomm template that many phones report unchanged."
                " It is not a measurement of this screen.")
    # [FN] CE/DisplayColorProfile.cpp: sDefaultMaxLumiance is 500, the minimum is 0.
    if top == 500 and caps["avg"] == 500 and low == 0:
        return ("500 / 500 / 0 are Android's stand-in values. The screen gave no brightness"
                " figures of its own.")
    return None
