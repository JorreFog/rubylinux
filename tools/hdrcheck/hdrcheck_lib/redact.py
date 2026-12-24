"""Cuts raw command output down to HDR facts before anything reaches the disk.

This works by rebuilding, not by removing. Each kept line is written out again from
typed fields: a number, true/false, or a word from a fixed list. Text that was not
asked for has no way through. The result stays in Android's own format, so the
parsers read a saved report and live output the same way. Running it twice changes
nothing, and `analyse` runs it again on whatever it is given.

Sources, all Android 13:
  [FN] LineageOS/android_frameworks_native, lineage-20.0
  [FB] aosp-mirror/platform_frameworks_base, android13-release
  [AV] LineageOS/android_frameworks_av, lineage-20.0
  [QC] LineageOS/android_hardware_qcom_display, lineage-20.0-caf-sm8550
"""

import itertools
import re

MAX_TEXT = 8 * 1024 * 1024
MAX_LINE = 20000     # one `dumpsys display` line lists every mode of a screen
MAX_KEPT = 20000     # lines per file
MAX_LINES = 100000   # lines looked at per file, blank ones not counted

ALLOWED_PACKAGE = (r"(?:io\.github\.rubylinux\.hdrlab(?:\.debug)?"
                   # the patched build made by this project's patches/moonlight-android
                   r"|unofficial\.moonlight\.prerotatedhdr(?:\.root)?(?:\.(?:debug|unofficial))?"
                   r"|com\.limelight(?:\.root)?(?:\.(?:debug|unofficial|noir|noirdebug))?)")
_ALLOWED_NAME = re.compile(r"(?<![\w.])(%s)(?![\w.])" % ALLOWED_PACKAGE)
_LABEL = re.compile(r"(other-app-(\d{1,4}))(?: SurfaceView)?|system-ui|wallpaper")
_PACKAGE = re.compile(r"(?<![\w.])[A-Za-z]\w{0,60}(?:\.\w{1,60}){1,8}")

# Built-in panels by the first word of their name. The kernel copies the first 13
# characters into a made-up EDID: dsi_drm_update_edid_name() in
# LineageOS/android_kernel_ayn_qcs8550-modules, msm/dsi/dsi_drm.c. Only that word is
# kept, and only on an internal display, because [FN] parseEdid() can put another
# monitor's serial number in the same place.
PANEL_CHIPS = ("icna3512", "vtdr6130", "icna3520", "ch13726a")
_SCREEN = re.compile(r"Built-in Screen|HDMI Screen|Screen-\d{1,3}|<name>")

INT = r"-?\d{1,20}"
NUM = r"-?\d{1,20}(?:\.\d{1,20})?(?:E-?\d{1,3})?"
JNUM = r"(?:-?\d{1,5}(?:\.\d{1,9})?(?:E-?\d{1,2})?|NaN|-?Infinity)"
TYPES = r"\[(?:\d{1,2}(?:, ?\d{1,2}){0,9})?\]"  # a short list of HDR type numbers
BOOL = r"(?:true|false)"

# Names Android and Qualcomm print beside a number. Others become "?".
ENUMS = set("""
UNKNOWN ARBITRARY NATIVE SRGB V0_SRGB SRGB_LINEAR V0_SRGB_LINEAR V0_SCRGB V0_SCRGB_LINEAR V0_BT709
V0_BT601_625 V0_BT601_525 V0_JFIF BT709 DCI_P3 DCI_P3_LINEAR DISPLAY_P3 DISPLAY_P3_LINEAR ADOBE_RGB
BT2020 BT2020_LINEAR BT2020_ITU BT2020_PQ BT2020_ITU_PQ BT2020_HLG BT2020_ITU_HLG DISPLAY_BT2020
BT2100_PQ BT2100_HLG COLORIMETRIC ENHANCE TONE_MAP_COLORIMETRIC TONE_MAP_ENHANCE
INVALID CLIENT DEVICE SOLID_COLOR CURSOR SIDEBAND DISPLAY_DECORATION
NONE FLIP_H FLIP_V ROT_0 ROT_90 ROT_180 ROT_270 ROT_INVALID 0x0
""".split())
COMPOSITIONS = {"Invalid", "Client", "Device", "SolidColor", "Cursor", "Sideband"}
# [QC] sdm/libs/utils/utils.cpp GetCompositionName()
HW_TYPES = {"", "GPU", "SDE", "CURSOR", "STITCH", "GPU_TARGET", "STITCH_TARGET", "DEMURA",
            "CWB_TARGET", "IWE", "UNKNOWN"}
# [QC] sdm/libs/utils/formats.cpp GetFormatString()
_FORMAT = re.compile(
    r"(?:ARGB|RGBA|BGRA|XRGB|RGBX|BGRX|ABGR|XBGR)_(?:8888|5551|4444|1010102|2101010)(?:_UBWC)?"
    r"|(?:RGB|BGR)_(?:888|565)(?:_UBWC)?|RGBA16161616F(?:_UBWC)?|UNKNOWN"
    r"|Y_(?:CBCR|CRCB|CB_CR|CR_CB)_42[02](?:_(?:STRIDE16|VENUS|UBWC|TILED|H1V2|H2V1|H2V2|P010"
    r"|TP10)){0,3}|(?:YCBYCR|CBYCRY)_422_H2V1")

# Words that may survive from a line no pattern recognised. See scrub_unknown().
_VOCABULARY = set("""
hdr sdr hdr10 hdr10plus hlg pq dv st2084 smpte bt2020 bt2100 bt709 display p3 srgb dci
tone map tonemap tonemapping mapping mapper dynamic range dynamice rotator rotation rot
inline inl offline pipe layer lut 3dlut gamut gamma color colour mode format transform
enabled disabled enable disable true false yes no on off none active inactive supported
unsupported present brightness nits luminance max min avg peak target client device gpu sde
dpu ubwc tp10 p010 rgba 8888 1010102 dataspace transfer primaries metadata type state current
bit bpc depth 8bit 10bit composition panel
""".split())
_UNITS = {"nits", "luminance", "brightness", "bit", "bpc", "depth", "max", "min", "avg", "peak"}
_INTERESTING = re.compile(r"hdr|tone.?map|dynamic.?range|rotator|inline.?rot|\bpq\b|2084|\bhlg\b",
                          re.I)


def _enum(name):
    return name if name in ENUMS else "?"


def _format(name):
    return name if _FORMAT.fullmatch(name) else "UNKNOWN"


def _pick(line, fields):
    """Rebuild "key=value" pairs. `fields` is a list of (key, value pattern)."""
    out = []
    for key, pattern in fields:
        m = re.search(r"(?<![\w.])(?<!override )%s=(%s)(?![\w.])" % (re.escape(key), pattern), line)
        if m:
            out.append("%s=%s" % (key, m.group(1)))
    return out


def _pick_enum(line, key):
    m = re.search(r"(?<!\w)(?<!override )%s=([\w?|]{1,60}) \((%s)\)" % (key, INT), line)
    return ["%s=%s (%s)" % (key, _enum(m.group(1)), m.group(2))] if m else []


# getprop: what each value may look like. Anything else is replaced by "(hidden)".
_WORD = r"[A-Za-z0-9]{1,16}"
_PROP_TYPES = (
    (r"ro\.product\.(?:manufacturer|model|device)", r"(?!.*\d{6})[A-Za-z0-9][A-Za-z0-9 ._-]{0,30}"),
    (r"ro\.board\.platform|ro\.soc\.model|ro\.boot\.verifiedbootstate", _WORD),
    (r"ro\.build\.version\.(?:release|sdk)", r"\d{1,3}(?:\.\d{1,2}){0,2}"),
    (r"ro\.build\.version\.security_patch", r"\d{4}-\d\d-\d\d"),
    (r"ro\.build\.display\.id",
     r"[A-Za-z0-9]{1,20}_E?V\d{1,3}(?:\.\d{1,4}){1,5}(?:_\d{8}(?:_\d{4,6})?)?"
     r"(?:_(?:user|userdebug|eng))?"),
    (r"ro\.boot\.vbmeta\.device_state", r"locked|unlocked"),
    (r"ro\.boot\.slot_suffix", r"_?[ab]"),
    (r"ro\.surface_flinger\.primary_display_orientation", r"ORIENTATION_\d{1,3}"),
    (r"service\.sf\.present_timestamp", r"[01]|y|n|yes|no|on|off|true|false"),
    (r".*", r"-?\d{1,3}|true|false"),
)


class Redactor:
    def __init__(self, secrets=()):
        self.secrets = [s for s in secrets if s and len(s) >= 4]
        self._apps = {}

    # -- names -----------------------------------------------------------
    def layer(self, name):
        """A window's name, unless it is one of our own test apps, becomes a number."""
        name = name.strip()[:300]
        m = _LABEL.fullmatch(name)
        if m:
            if m.group(1):  # keep numbers unique when more names follow
                self._apps.setdefault(m.group(1), int(m.group(2)))
            return name
        view = "SurfaceView" in name
        ours = _ALLOWED_NAME.search(name)
        if ours:
            return "SurfaceView[%s]" % ours.group(1) if view else ours.group(1)
        if re.match(r"(StatusBar|NavigationBar|ScreenDecor|NotificationShade|VolumeDialog)", name) \
                or "com.android.systemui" in name:
            return "system-ui"
        if "allpaper" in name:
            return "wallpaper"
        pack = _PACKAGE.search(name)
        key = pack.group() if pack else name
        if key not in self._apps:
            self._apps[key] = min(9999, max(self._apps.values(), default=0) + 1)
        return "other-app-%d%s" % (self._apps[key], " SurfaceView" if view else "")

    @staticmethod
    def screen(name):
        return name if _SCREEN.fullmatch(name) else "<name>"

    @staticmethod
    def panel(name, internal):
        first = name.split(" ")[0].lower()
        return first if internal and first in PANEL_CHIPS else "<name>"

    # -- last line of defence ---------------------------------------------
    def final(self, text):
        for secret in self.secrets:
            text = re.sub(re.escape(secret), "<removed>", text, flags=re.I)
        return text

    @staticmethod
    def scrub_unknown(line):
        """Keep the shape of an unrecognised HDR line, but only known words in it.

        AYN's composer may print things the public source does not. This shows that
        such a line exists. Words become "_" and numbers "#", except a short number
        next to a unit such as "nits".
        """
        text = line[2:] if line.startswith("~ ") else line
        text = text[:600].encode("ascii", "replace").decode("ascii")
        tokens = re.findall(r"[A-Za-z0-9_]+|[=:|,#]", text)[:40]

        def known(token):
            if token.lower() in _VOCABULARY:
                return True
            parts = re.findall(r"[A-Z]?[a-z]+|[A-Z]+(?![a-z])|\d+", token)
            return bool(parts) and all(p.lower() in _VOCABULARY for p in parts)
        words = [t for t in tokens if t not in "=:|,"]
        position, out = -1, []
        for token in tokens:
            if token in "=:|,":
                out.append(token)
                continue
            position += 1
            if re.fullmatch(r"\d{1,5}", token) and token not in ("8888", "1010102"):
                near = words[max(0, position - 1):position] + words[position + 1:position + 2]
                out.append(token if any(w.lower() in _UNITS for w in near) else "#")
            elif token == "#" or re.fullmatch(r"\d+", token) and token not in ("8888", "1010102"):
                out.append("#")
            else:
                out.append(token if known(token) else "_")
        return "~ " + " ".join(out)

    # -- one method per command -------------------------------------------
    def clean(self, key, text):
        text = text[:MAX_TEXT].replace("\r\n", "\n").replace("\r", "\n")
        if key.startswith("prop:"):
            lines = [self._prop(key[5:], text.strip().split("\n")[0].strip()[:200])]
        else:
            source = [m.group() for m in itertools.islice(re.finditer(r"[^\n]+", text), MAX_LINES)
                      if m.end() - m.start() <= MAX_LINE]
            handler = {"surfaceflinger": self._surfaceflinger, "display": self._display,
                       "media": self._media, "thermal": self._thermal,
                       "disabled-hdr": self._disabled}.get(key)
            if handler:
                lines = handler(source)[:MAX_KEPT]
            elif key.endswith("-files"):
                lines = [n for n in source if re.fullmatch(
                    r"(?:display_(?:id|port)_\d{1,20}|(?:qdcm_calib_data|backlight_calib|display|hdr"
                    r"|snapdragon_color)[A-Za-z0-9_.-]{0,80})\.(?:xml|json)", n)][:100]
            else:
                raise KeyError(key)
        return self.final("\n".join(lines) + ("\n" if lines else ""))

    @staticmethod
    def _prop(name, value):
        if not value:
            return ""
        for names, pattern in _PROP_TYPES:
            if re.fullmatch(names, name):
                return value if re.fullmatch(pattern, value, re.ASCII) else "(hidden)"
        return "(hidden)"

    # [FB] DisplayManagerShellCommand.getUserDisabledHdrTypes()
    @staticmethod
    def _disabled(source):
        return [m.group() for m in (re.match(r"User disabled HDR types: " + TYPES, x)
                                    for x in source) if m]

    # [FN] SurfaceFlinger.cpp dumpAllLocked() sets the order of these blocks.
    def _surfaceflinger(self, source):
        internal = set()
        for line in source:
            m = re.match(r"Display (\d{1,20}) \(internal[,)]", line)
            if m:
                internal.add(m.group(1))
        out = []
        composer = False
        unknown = 0
        for line in source:
            if re.fullmatch(r"-{3,60}HWC-{3,60}", line):
                composer = True
            elif line.startswith(("GraphicBufferAllocator", "+ ")):
                composer = False
            kept = self._sf_line(line, internal) if len(line) <= 4000 else None
            if kept is not None:
                out.append(kept)
            elif (composer or line.startswith("~ ")) and unknown < 60 \
                    and not re.match(r"mode: \d{1,4} RIs ", line) \
                    and (line.startswith("~ ") or _INTERESTING.search(line[:600])):
                unknown += 1
                out.append(self.scrub_unknown(line))
        return out

    def _sf_line(self, line, internal):
        # SurfaceFlinger.cpp dumpDisplayIdentificationData(). "Display" also begins the
        # headings printed by DisplayDevice.cpp getDebugName() and CompositionEngine's
        # Display.cpp dump().
        if line.startswith("Display "):
            m = re.fullmatch(r"(Display (\d{1,20}) \(HWC display \d{1,20}\): )(?:port=(\d{1,3}) "
                             r"(?:pnpId=\w{3} )?displayName=\"(.*)\"|.*)", line)
            if m:
                if not m.group(3):
                    return m.group(1) + "no identification data"
                return '%sport=%s displayName="%s"' % (
                    m.group(1), m.group(3), self.panel(m.group(4), m.group(2) in internal))
            m = re.fullmatch(r"(Display \d{1,20} \((?:internal|external|virtual|physical)"
                             r"(?:, primary)?, )\"(.*)\"\)", line)
            if m:
                return '%s"%s")' % (m.group(1), self.screen(m.group(2)))
            m = re.fullmatch(r"Display \d{1,20} color modes:", line)
            return line if m else None
        # SurfaceFlinger.cpp dumpWideColorInfo()
        m = re.fullmatch(r"    (Current color mode: )?(?:ColorMode::(\w{1,40})"
                         r"|Unknown color mode -?\d{1,9}) \((-?\d{1,9})\)", line)
        if m:
            return "    %sColorMode::%s (%s)" % (
                m.group(1) or "", m.group(2) if m.group(2) in ENUMS else "UNKNOWN", m.group(3))
        # DisplayDevice.cpp dump(), Hal.h to_string(PowerMode)
        m = re.fullmatch(r"   powerMode=(On|Off|OFF|Doze|DozeSuspend|OnSuspend|Unknown)(?:\(reset\))?",
                         line)
        if m:
            return "   powerMode=" + m.group(1)
        # OutputCompositionState.cpp dump(), one source line each
        if line.startswith("   isEnabled="):
            return "   " + " ".join(_pick(line, [("isEnabled", BOOL)]))
        if line.startswith("   usesClientComposition="):
            return "   " + " ".join(_pick(line, [("usesClientComposition", BOOL)]))
        m = re.match(r"   transform (?:0x\w{1,8} )?\((ROT_\w{1,8}|FLIP_[HV])\)", line)
        if m:
            return "   transform (%s)" % _enum(m.group(1))
        if line.startswith("   colorMode="):
            return "   " + " ".join(sum((_pick_enum(line, k) for k in (
                "colorMode", "renderIntent", "dataspace", "targetDataspace")), []))
        # DisplayColorProfile.cpp dump(), RenderSurface.cpp dump(), Output.cpp dumpBase()
        if line.startswith("   HWC Support: "):
            return "   HWC Support: " + " ".join(_pick(line, [
                (k, BOOL) for k in ("wideColorGamut", "hdr10plus", "hdr10", "hlg", "dv")]))
        m = re.match(r"   size=\[(\d{1,5}) (\d{1,5})\] ANativeWindow=\w{1,20} \(format (\d{1,9})\)",
                     line)
        if m:
            return "   size=[%s %s] ANativeWindow=_ (format %s)" % m.groups()
        # OutputLayer.cpp dump(), OutputLayerCompositionState.cpp dump() and dumpHwc()
        # A name with a line break in it still starts a new layer.
        m = re.match(r"  - Output Layer \w{1,20}\((.*)$", line)
        if m:
            name = m.group(1)
            return "  - Output Layer _(%s)" % self.layer(name[:-1] if name[-1:] == ")" else name)
        if line.startswith("      forceClientComposition="):
            rect = r"\[%s(?: %s){3}\]" % (NUM, NUM)
            got = _pick(line, [("forceClientComposition", BOOL), ("displayFrame", rect),
                               ("sourceCrop", rect)])
            got += _pick_enum(line, "bufferTransform") + _pick_enum(line, "dataspace")
            m = re.search(r" override buffer=(0x0|\(nil\)|\w{1,20})", line)
            if m:
                got.append("override buffer=" + (
                    "0x0" if m.group(1) in ("0x0", "0", "(nil)", "null") else "present"))
            return "      " + " ".join(got)
        m = re.match(r"      hwc: (No layer |layer=\w{1,40} )composition=(\w{1,40}|\?) \((\d{1,3})\)",
                     line)
        if m:
            return "      hwc: %scomposition=%s (%s)" % (
                "No layer " if m.group(1).startswith("No") else "layer=_ ", _enum(m.group(2)),
                m.group(3))
        return self._composer_line(line)

    def _composer_line(self, line):
        # [QC] composer/hwc_display.cpp HWCDisplay::Dump() and HWCColorMode::Dump()
        m = re.fullmatch(r"-{3,60}(HWC|client target|Color Modes|SDM)-{3,60}", line)
        if m:
            return "----%s----" % m.group(1)
        if re.fullmatch(r"HWC2 display_id: \d{1,20}|current (?:mode|render_intent): \d{1,4}"
                        r"|current dynamic_range: (?:HDR|SDR)|No hardware layers programmed", line):
            return line
        if line.startswith("layer: "):
            # The name can hold anything, so take the last match of what follows it.
            m = re.match(r"layer: {1,6}(\d{1,10}) name: (.*) z: (\d{1,9}) composition: "
                         r"([\w?]{1,20})/([\w?]{1,20}) (.*)$", line)
            if not m:
                return None
            rest = m.group(6)
            fmt = re.search(r"format: {1,40}(\w{1,40})", rest)
            space = re.search(r"dataspace: ?0x([0-9a-fA-F]{1,8})\b", rest)
            turn = re.search(r"transform: ?(%s)/([01])/([01])\b" % NUM, rest)
            text = "layer: %4s name: %s z: %s composition: %s/%s" % (
                m.group(1), self.layer(m.group(2)), m.group(3),
                *(c if c in COMPOSITIONS else "?" for c in m.group(4, 5)))
            text += " format: %s" % (_format(fmt.group(1)) if fmt else "UNKNOWN")
            text += " dataspace:0x%s" % space.group(1).lower() if space else ""
            return text + (" transform: %s/%s/%s" % turn.groups() if turn else "")
        m = re.match(r"format: {1,40}(\w{1,40}) dataspace: ?0x([0-9a-fA-F]{1,8})\b", line)
        if m:
            return "format: %s dataspace:0x%s" % (_format(m.group(1)), m.group(2).lower())
        if line.startswith(" Layers added or removed but not reflected"):
            return " Layers added or removed but not reflected to SDM's layer stack yet"
        # [QC] sdm/libs/core/display_builtin.cpp DisplayBuiltIn::Dump()
        m = re.match(r" ?HDR Panel:(true|false)\b", line)
        if m:
            return " HDR Panel:" + m.group(1)
        m = re.match(r" ?(?:FPS min:\d{1,4} .{0,300})?\bMaxBrightness:(\d{1,6})\b", line)
        if m:
            return " MaxBrightness:" + m.group(1)
        m = re.match(r"Current Color Mode: gamut (\d{1,10}) gamma (\d{1,10}) intent (\d{1,10}) "
                     r"Dynamice?_range ?(HDR|SDR)\b", line)
        if m:
            return "Current Color Mode: gamut %s gamma %s intent %s Dynamice_range %s" % m.groups()
        if line.startswith("|"):
            return self._table_row(line)
        return None

    @staticmethod
    def _table_row(line):
        if re.fullmatch(r"\|[-|]{3,400}\|", line) and "---" in line:
            return "|-----|"
        cells = [c.strip() for c in line[:600].strip().strip("|").split("|")]
        if len(cells) < 13 or not line.rstrip().endswith("|") or cells[0] == "Idx":
            return None
        size = re.fullmatch(r"(\d{1,5}) x {1,5}(\d{1,5})", cells[4])

        def number(text):
            return text if re.fullmatch(r"\d{1,4}|-", text) else ""
        split = cells[2] if re.fullmatch(r"(?:Pipe|Rot-inl|Rot-off)-\d", cells[2]) else "?"
        tail = [number(c) for c in cells[11:14]]
        return "| %s | %s | %s | %s | %s | %s | - | - | %s | - | - | %s |" % (
            cells[0] if re.fullmatch(r"\d{1,3}", cells[0]) else "" if not cells[0] else "?",
            cells[1] if cells[1] in HW_TYPES else "?", split, number(cells[3]),
            "%s x %s" % size.groups() if size else "?", _format(cells[5]), number(cells[8]),
            " | ".join(tail + [""] * (3 - len(tail))))

    # [FB] DisplayDeviceInfo.java toString() and DisplayInfo.java toString().
    _INFO_FIELDS = [re.compile(p) for p in (
        r"displayId \d{1,10}", r"\b\d{1,5} x \d{1,5}(?=, modeId)", r"modeId \d{1,6}",
        r"real \d{1,5} x \d{1,5}", r"\bcolorMode \d{1,6}",
        r"hdrCapabilities (?:null|HdrCapabilities\{mSupportedHdrTypes=%s, "
        r"mMaxLuminance=%s, mMaxAverageLuminance=%s, mMinLuminance=%s\})" % (TYPES, JNUM, JNUM, JNUM),
        r"userDisabledHdrTypes " + TYPES, r"\brotation \d",
        r"\bstate (?:ON|OFF|DOZE|DOZE_SUSPEND|ON_SUSPEND|VR|UNKNOWN)\b",
        r"\btype (?:INTERNAL|EXTERNAL|WIFI|OVERLAY|VIRTUAL|UNKNOWN)\b",
        r"uniqueId=?\s?\"local:-?\d{1,20}\"", r"layerStack \d{1,10}",
    )]

    def _display(self, source):
        out = []
        hbm = False
        for line in source:
            m = re.match(r"(\s{0,20})(m(?:Base|Override)DisplayInfo=)?(DisplayDeviceInfo|DisplayInfo)"
                         r"\{\"([^\"]{0,300})\"(.*)$", line)
            if m:
                got = [f.group() for f in (p.search(m.group(5)) for p in self._INFO_FIELDS) if f]
                out.append('%s%s%s{"%s": %s}' % (m.group(1), m.group(2) or "", m.group(3),
                                                 self.screen(m.group(4)), ", ".join(got)))
                continue
            s = line.strip()
            # DisplayManagerService.dumpInternal(), LogicalDisplay.dumpLocked(),
            # DisplayPowerController.dump()
            if re.fullmatch(r"mDisplayId=\d{1,10}|Display Power Controller:", s):
                out.append(s)
                hbm = False
            elif s == "HighBrightnessModeController:":
                out.append(s)
                hbm = True
            elif hbm:
                # HighBrightnessModeController.dumpLocal(), BrightnessInfo.hbmToString()
                m = re.match(r"mHbmMode=(?:off|hdr|sunlight|invalid)(?:\(%s\))?(?!\w)"
                             r"|mIsHdrLayerPresent=(?:true|false)\b|mHbmData=(?:null\b|HBM\{)" % NUM, s)
                if m:
                    text = m.group()
                    out.append("  " + (text + "}" if text.endswith("{") else text))
            elif s.startswith("mDisplayDeviceConfig=DisplayDeviceConfig{"):
                # DisplayDeviceConfig.java toString(): one very long line, two facts wanted
                got = [m.group() for m in (
                    re.search(r"mLoadedFrom=(?:/(?:vendor|product|system|odm)/etc/displayconfig/"
                              r"(?:display_(?:id|port)_\d{1,20}|default)\.xml|<config\.xml>"
                              r"|Static values)", s),
                    re.search(r"isHbmEnabled=(?:true|false)\b", s)) if m]
                out.append("mDisplayDeviceConfig=DisplayDeviceConfig{%s}" % ", ".join(got))
        return out

    # [AV] MediaPlayerService.cpp dumpCodecDetails()
    def _media(self, source):
        out = []
        wanted = False
        for line in source:
            m = re.fullmatch(r"Media type '([\w./+-]{1,60})':", line)
            if m:
                wanted = m.group(1).lower() in ("video/hevc", "video/av01", "video/x-vnd.on2.vp9")
                if wanted:
                    out.append(line)
                continue
            if not wanted:
                continue
            m = re.fullmatch(r"  (Decoder|Encoder) \"((?:c2|OMX)\.[A-Za-z0-9_.-]{1,60})\" supports",
                             line)
            if m:
                out.append(line)
                continue
            m = re.match(r"      hw-accelerated: ([01])\b", line)
            if m:
                out.append("      hw-accelerated: " + m.group(1))
                continue
            m = re.match(r" {6,12}(\d{1,10})/ {0,10}(\d{1,10}) \(", line)
            if m:
                out.append("      %s/%s (_)" % m.groups())
        return out

    # [FB] ThermalManagerService.java dump(), Temperature.java toString()
    def _thermal(self, source):
        out = []
        for line in source:
            if re.fullmatch(r"Thermal Status: \d{1,2}|Cached temperatures:"
                            r"|Current temperatures from HAL:", line):
                out.append(line)
                continue
            m = re.match(r"\s{0,8}Temperature\{mValue=(%s), mType=3, mName=.{1,80}, mStatus=(\d)\}$"
                         % r"-?\d{1,3}(?:\.\d{1,9})?|NaN", line)
            if m:
                out.append("\tTemperature{mValue=%s, mType=3, mName=skin, mStatus=%s}" % m.groups())
        return out
