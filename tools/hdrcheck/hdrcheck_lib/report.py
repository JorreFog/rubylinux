"""Turns the findings into plain text. ASCII only, so any Windows console can show it."""

import textwrap

from . import VERSION
from .capture import PREROTATED, TURNED, VIDEO_WIDTH
from .parse import HDR_TYPE_NAMES
from .verdict import DISABLED, EIGHT_BIT, FLATTENED, NOT_ADVERTISED, UNKNOWN, WORKS

TITLES = {
    WORKS: "HDR GETS THROUGH, as far as software can tell",
    FLATTENED: "HDR IS LOST ON THE WAY",
    NOT_ADVERTISED: "HDR IS NOT OFFERED on this screen",
    DISABLED: "HDR IS TURNED OFF in the settings",
    UNKNOWN: "CAN'T TELL",
}
LIMIT = ("This check reads what the software says. It can't see light, so it can't prove that the"
         " screen really shows HDR. To check that, compare the paths in HDR Lab: show the same test"
         " card through each path and compare the brightness steps, smoothness, colours and"
         " brightness by eye. No single result there proves light output either.")
THERMAL = {0: "normal", 1: "light", 2: "moderate", 3: "severe", 4: "critical", 5: "emergency",
           6: "shutdown"}
STATUS_WORDS = {
    "denied": "Android refused", "missing": "not present on this device", "timeout": "took too long",
    "error": "failed", "empty": "gave no output", "partial": "was cut short",
    "disconnected": "the handheld was disconnected",
}


def _wrap(text, indent="  "):
    return textwrap.wrap(text, 78, initial_indent=indent, subsequent_indent=indent,
                         break_on_hyphens=False)


def _was_prerotated(label, result):
    """Had the app already turned the picture? What was measured beats what was picked."""
    if result["turned"] is not None:
        return not result["turned"]
    return label == PREROTATED


def _wrong_label(label, result):
    """A warning if the picture's size or direction doesn't fit the test that was picked."""
    want = VIDEO_WIDTH.get(label)
    if want and result["width"] and abs(result["width"] - want) > 64:  # sizes may be aligned
        return ("Check: you picked the %s test, but this picture was %d pixels wide. Another path may"
                " have been showing." % ("1080p" if want == 1920 else "4K", result["width"]))
    if result["turned"] is None:
        return None
    if label == PREROTATED and result["turned"]:
        return ("Check: you picked pre-rotated, but Android had to turn this picture. Another path"
                " may have been showing.")
    if label in TURNED and not result["turned"]:
        return ("Check: you picked a path that Android has to turn, but this picture was already"
                " turned. Another path may have been showing.")
    return None


def next_step(screen):
    verdict = screen["verdict"]
    outcome, cause = verdict["outcome"], verdict["cause"]
    tried = {r["outcome"] for label, r in screen["rounds"] if _was_prerotated(label, r)
             and r["cause"] != "no_hdr"}
    eight_bit = any(r["cause"] in EIGHT_BIT and r["outcome"] == UNKNOWN for _, r in screen["rounds"])
    if outcome == NOT_ADVERTISED:
        return "Stop here and share this report. Changing app settings won't fix this."
    if outcome == DISABLED:
        return ("Look for HDR in the Android display settings and turn HDR10 back on, then run this"
                " again. This tool never changes settings.")
    if any(_wrong_label(label, r) for label, r in screen["rounds"]):
        return ("Repeat the test marked 'Check' above. Make sure that the path you hold in HDR Lab is"
                " the one you pick here.")
    if outcome == WORKS and verdict.get("mixed"):
        if tried == {WORKS} and not any(r["outcome"] == WORKS and not _was_prerotated(label, r)
                                        for label, r in screen["rounds"]):
            return ("Only pre-rotated pictures got through, so use the patched Moonlight with"
                    " 'Pre-rotated HDR' turned on.")
        return "Use the kind of picture that got through."
    if outcome == WORKS and eight_bit:
        return ("One test may have lost colour steps on the way. Compare that path with the one that"
                " got through in HDR Lab, by eye, and use the smoother one.")
    if outcome == WORKS:
        return ("Compare the paths in HDR Lab to check it by eye. If HDR works but looks no brighter,"
                " raise the brightness slider.")
    if outcome == FLATTENED and tried:
        if FLATTENED in tried:
            return ("The pre-rotated picture was lost too, so the patched Moonlight is unlikely to"
                    " help. Share report.txt before you change anything.")
        return ("The pre-rotated test gave no clear answer. Repeat only that one, full screen, with"
                " no menus showing and other apps closed. If it stays unclear, share report.txt.")
    if outcome == FLATTENED and cause == "sdr_mode":
        return ("Run the pre-rotated test in HDR Lab and record it with this tool, to see whether the"
                " screen enters HDR mode for it.")
    if outcome == FLATTENED:
        return ("Try the pre-rotated test in HDR Lab. If that gets through, use the patched Moonlight"
                " with 'Pre-rotated HDR' turned on. It is also worth trying a 1080p stream if you"
                " were using a larger one.")
    if cause == "no_hdr":
        return ("If you wanted to test this screen, start HDR on it, keep it full screen, and run"
                " this again. In Moonlight, check that HDR is on in its settings and on the PC.")
    if cause in EIGHT_BIT and tried:
        return ("Compare the paths you tested in HDR Lab by eye, and use the one with the smoothest"
                " steps. This tool can't tell more than that, so share report.txt.")
    if cause in EIGHT_BIT:
        return ("Record the pre-rotated test in HDR Lab too, and compare it with this one by eye. If"
                " it is smoother, use the patched Moonlight with 'Pre-rotated HDR' turned on.")
    if cause == "too_few":
        return "Repeat this test, and press Enter only when the HDR picture is already showing."
    if cause == "no_mode":
        return "Share report.txt. Until then, compare the paths in HDR Lab by eye."
    return "Run it again with the HDR picture full screen, no menus showing and other apps closed."


def _outcome_words(result):
    return {WORKS: "gets through", FLATTENED: "lost"}.get(result["outcome"], "can't tell")


def _direction(result):
    if result["turned"] is None:
        return None
    if result["turned"]:
        return "ordinary landscape: the device had to turn the picture sideways"
    return "panel-native: the app had already turned the picture"


def summary(found):
    device = found["device"]
    lines = ["HDR CHECK", "=" * 9, ""]
    if device["family"] == "lite":
        lines += _wrap("WARNING: this has the SM8250 chip, so it looks like a Thor Lite. The Lite"
                       " works differently from the Portal and the other Thors. This project's"
                       " findings and fixes don't carry over to it.", "") + [""]
    elif device["family"] != "8550":
        lines += _wrap("WARNING: I could not confirm that this has the chip this tool was written"
                       " for (QCS8550 / SM8550). Treat the answers with care.", "") + [""]
    lines.append("Handheld: %s%s, Android %s" % (
        device["model"] or "unknown model", " (%s)" % device["chip"] if device["chip"] else "",
        device["android"] or "version unknown"))
    if device["android"] and device["android"] != "13":
        lines += _wrap("Note: this tool was written for Android 13. Other versions may print things"
                       " differently.", "")
    lines.append("")
    if not found["screens"]:
        lines += _wrap("No screens could be read. See 'What could not be read' below.", "")
    for screen in found["screens"]:
        verdict = screen["verdict"]
        title = TITLES[verdict["outcome"]]
        if verdict.get("mixed"):
            title = "HDR GETS THROUGH ONLY SOMETIMES, as far as software can tell"
        lines += ["%s: %s" % (screen["name"], title)]
        if verdict["outcome"] != UNKNOWN:
            lines.append("  How sure: %s" % verdict["confidence"])
        lines += _wrap("Why: " + verdict["why"])
        if screen["rounds"]:
            lines.append("  Tests:")
            for label, result in screen["rounds"]:
                lines.append("    - %s: %s" % (label, _outcome_words(result)))
                direction = _direction(result)
                if direction:
                    lines += _wrap("Picture direction, " + direction + ".", "      ")
                if _wrong_label(label, result):
                    lines += _wrap(_wrong_label(label, result), "      ")
        for note in list(dict.fromkeys(screen["notes"] + verdict["notes"])):
            lines += _wrap("Note: " + note)
        lines += _wrap("Next: " + next_step(screen))
        lines.append("")
    lines += _wrap(LIMIT, "")
    return "\n".join(lines) + "\n"


def _yes(value):
    return {True: "yes", False: "no"}.get(value, "not reported")


def _timing(props):
    """A plain fact for the patched Moonlight. It plays no part in any verdict.

    [FN] vulkan/libvulkan/driver.cpp offers VK_GOOGLE_display_timing only if
    GetBoolProperty("service.sf.present_timestamp") is true.
    """
    value = props.get("service.sf.present_timestamp")
    if value is None or value == "(hidden)":
        return "not recorded"
    if value in ("1", "y", "yes", "on", "true"):
        return "offered, so the patched Moonlight's normal low-delay method should work"
    return "%s, so the patched Moonlight will use its fallback" % (
        "not offered" if value else "not reported as on")


def details(found, when=""):
    device = found["device"]
    lines = ["", "DETAILS", "=" * 7, "", "Handheld"]
    chip = {"8550": "QCS8550 / SM8550 (kalama)", "lite": "SM8250 (Thor Lite)",
            "conflict": "unclear, properties disagree"}.get(device["family"], "not recognised")
    lines += ["  Chip family: " + chip,
              "  Build: %s, security patch %s" % (device["build"] or "?", device["patch"] or "?"),
              "  Bootloader: %s (verified boot: %s)" % (device["lock"],
                                                        device["boot_state"] or "not reported"),
              "  Active slot: %s" % (device["slot"] or "not reported")]
    thermal = found["thermal"]
    if thermal["status"] is not None:
        skin = ", skin sensor %.1f C" % thermal["skin"] if thermal["skin"] is not None else ""
        lines.append("  Temperature state: %s%s" % (THERMAL.get(thermal["status"], "unknown"), skin))
    else:
        lines.append("  Temperature state: not reported")
    for mime, label in (("video/hevc", "HEVC"), ("video/av01", "AV1")):
        codec = found["media"].get(mime)
        if not found["media"]:
            word = "not reported"
        elif not codec or not (codec["hw_hdr10"] or codec["sw_hdr10"]):
            word = "HDR10 not listed"
        else:
            word = "HDR10 in hardware" if codec["hw_hdr10"] else "HDR10 in software only (slow)"
        lines.append("  %s video decoder: %s" % (label, word))
    lines += _wrap("Frame timing feature: " + _timing(found["props"]))
    stored = found["disabled_stored"]
    if stored is None:
        lines.append("  HDR types turned off by the user: not reported")
    else:
        lines.append("  HDR types turned off by the user: %s" % (
            ", ".join(HDR_TYPE_NAMES.get(t, str(t)) for t in stored) or "none"))
    lines.append("")

    for screen in found["screens"]:
        lines.append(screen["name"])
        ids = "  Android display %s, physical id %s" % (
            "?" if screen["logical_id"] is None else screen["logical_id"], screen["display_id"])
        lines.append(ids)
        if screen["size"]:
            lines.append("  Panel size: %d x %d" % screen["size"])
        if screen["panel"]:
            lines.append("  Panel: " + screen["panel"])
        elif screen["panel_name"]:
            lines.append("  Panel: not recognised, reported as '%s'" % screen["panel_name"])
        else:
            lines.append("  Panel type: not visible without root")
        caps = screen["caps"]
        if caps:
            lines.append("  HDR types offered to apps: %s" % (
                ", ".join(HDR_TYPE_NAMES.get(t, str(t)) for t in caps["types"]) or "none"))
            lines.append("  Reported brightness, nits: max %s, average %s, min %s" % (
                caps["max"], caps["avg"], caps["min"]))
        else:
            lines.append("  HDR types offered to apps: not reported")
        if screen["luminance_note"]:
            lines += _wrap(screen["luminance_note"], "    ")
        lines.append("  Panel marked as HDR in the display driver: " + _yes(screen["hdr_panel_flag"]))
        hbm = screen["hbm"]
        if hbm and hbm["configured"] is not None:
            lines.append("  Android high-brightness mode: %s, state %s" % (
                "configured" if hbm["configured"] else "not configured", hbm["mode"] or "?"))
        else:
            lines.append("  Android high-brightness mode: not reported")
        if screen["config"] and screen["config"]["loaded_from"]:
            lines.append("  Brightness settings loaded from: " + screen["config"]["loaded_from"])
        for label, result in screen["rounds"] or [("headline", screen["verdict"])]:
            lines.append("  Evidence, %s (%s%s):" % (
                label, _outcome_words(result),
                "" if result["outcome"] == UNKNOWN else ", " + result["confidence"]))
            lines += _wrap(result["why"], "    ")
            for line in list(dict.fromkeys(result["evidence"]))[:14]:
                lines.append("    | " + _short(line))
        if screen["verdict"]["outcome"] in (NOT_ADVERTISED, DISABLED):
            for line in screen["verdict"]["evidence"][:2]:
                lines.append("    | " + _short(line))
        lines.append("")

    problems = ["  %s: %s" % (name, STATUS_WORDS[status])
                for name, status in sorted(found["statuses"].items()) if status in STATUS_WORDS
                and not (name.startswith(("idle/prop:", "idle/vendor", "idle/product"))
                         and status in ("empty", "missing"))]
    lines.append("What could not be read")
    lines += problems or ["  Nothing important."]
    lines.append("")
    if found["files"]:
        lines.append("Display files on the device (names only)")
        lines += ["  " + name for name in found["files"]] + [""]
    seen = [(k, v) for k, v in sorted(found["props"].items())
            if v and k.startswith(("ro.surface_flinger", "persist.sys.sf", "vendor.display"))]
    if seen:
        lines.append("Display properties")
        lines += ["  %s = %s" % pair for pair in seen] + [""]
    if found["unknown_lines"]:
        lines.append("HDR-related lines this tool did not recognise (words hidden)")
        lines += ["  " + _short(x) for x in found["unknown_lines"]] + [""]
    lines.append("hdrcheck %s%s" % (VERSION, ", captured " + when if when else ""))
    return "\n".join(lines) + "\n"


def _short(line):
    line = " ".join(line.split())
    if len(line) <= 330:
        return line
    # The long "Output Layer" line: keep the parts that matter.
    keep = [p for p in ("displayFrame", "sourceCrop", "bufferTransform", " dataspace")
            if p + "=" in line]
    if len(keep) >= 3:
        out = []
        for key in keep:
            rest = line.split(key + "=", 1)[1]
            end = rest.find("]") + 1 if rest.startswith("[") else rest.find(")") + 1
            out.append("%s=%s" % (key.strip(), rest[:end]))
        return " ".join(out)
    return line[:327] + "..."
