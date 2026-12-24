"""Decides, per screen, where HDR stops.

Rule: a definite answer needs agreeing evidence. Anything missing or contradictory
becomes "can't tell", with the reason. No outcome claims that the panel really got
brighter, because software cannot see light.
"""

import re

from . import parse

WORKS = "works"
FLATTENED = "flattened"
NOT_ADVERTISED = "not_advertised"
DISABLED = "user_disabled"
UNKNOWN = "cant_tell"

ORDER = {"low": 0, "medium": 1, "high": 2}


def _result(outcome, why, confidence="low", cause=None, evidence=(), notes=(), turned=None):
    return {"outcome": outcome, "why": why, "confidence": confidence, "cause": cause,
            "evidence": [e for e in evidence if e], "notes": list(notes), "turned": turned,
            "width": None}


def _area(layer):
    if not layer["frame"]:
        return 0
    left, top, right, bottom = layer["frame"]
    return max(0, right - left) * max(0, bottom - top)


def _hardware_rows(composer):
    """Rows of the hardware table that carry an HDR layer, grouped by layer.

    Two ways to find them: the Tr column (16 is ST2084 and 18 is HLG in Qualcomm's
    colour metadata) and the row's index into the layer list. If both are usable and
    disagree, return None, because the table cannot be trusted.
    """
    groups = {}
    for row in composer["rows"]:
        if row["type"] in ("SDE", "CURSOR"):
            groups.setdefault(row["index"], []).append(row)
    by_transfer = {i for i, rows in groups.items()
                   if any(r["transfer"] in (16, 18) for r in rows)}
    by_index = {i for i, layer in enumerate(composer["layers"])
                if parse.is_hdr(layer["dataspace"]) and i in groups}
    if by_transfer and by_index and not by_transfer & by_index:
        return None
    chosen = (by_transfer & by_index) or by_transfer or by_index
    return [groups[i] for i in sorted(chosen)]


def judge_snapshot(sf, display_id):
    """Look at one `dumpsys SurfaceFlinger` for one screen."""
    result = _judge_snapshot(sf, display_id)
    out = sf["outputs"].get(display_id) if sf else None
    layers = [x for x in out["layers"] if parse.is_hdr(x["dataspace"])] if out else []
    crop = max(layers, key=_area)["crop"] if layers else None
    if crop:  # the long side of the picture the app sent, before any scaling
        result["width"] = round(max(crop[2] - crop[0], crop[3] - crop[1]))
    return result


def _judge_snapshot(sf, display_id):
    if not sf:
        return _result(UNKNOWN, "Android's display report could not be read.")
    out = sf["outputs"].get(display_id)
    power = sf["power"].get(display_id)
    if power and power.upper().startswith("OFF"):
        return _result(UNKNOWN, "The screen was off.",
                       evidence=[sf["evidence"].get(("power", display_id))])
    if out is None:
        return _result(UNKNOWN, "Android's display report has no section for this screen.")
    if out["enabled"] is False:
        return _result(UNKNOWN, "The screen was switched off.")

    composer = sf["composer"].get(sf["hwc_ids"].get(display_id, -1))
    # `applied` is the mode the display driver was really given. `present` only says that
    # an HDR layer exists somewhere, even one the graphics chip draws, so it can never
    # show that HDR got through. See _parse_composer().
    applied = composer["sdm_dynamic_range"] if composer else None
    present = composer["dynamic_range"] if composer else None
    range_lines = [composer["line"].get(k) for k in ("range", "sdm_range")] if composer else []
    if composer and (composer["conflict"] or (present == "SDR" and applied == "HDR")):
        return _result(UNKNOWN, "The display hardware's report contradicts itself about the"
                       " screen's mode.", cause="conflict", evidence=range_lines)

    layers = [x for x in out["layers"] if parse.is_hdr(x["dataspace"])]
    if not layers:
        extended = any(parse.is_extended_range(x["dataspace"]) for x in out["layers"])
        if applied == "HDR" or (present == "HDR" and not extended):
            return _result(UNKNOWN, "The display hardware reports HDR, but no HDR picture was found"
                           " on this screen.", cause="conflict", evidence=range_lines)
        notes = []
        if extended:
            notes.append("An app is sending scRGB, a different kind of HDR. Android 13 treats it"
                         " as SDR and clips the highlights.")
        if any(re.search("limelight|hdrlab|prerotatedhdr", x["name"]) for x in out["layers"]):
            notes.append("The app was on this screen but was sending a normal (SDR) picture.")
        return _result(UNKNOWN, "No HDR picture was playing on this screen.", cause="no_hdr",
                       evidence=[y for x in out["layers"][:3] for y in x["lines"][:1]], notes=notes)

    layer = max(layers, key=_area)
    evidence = list(layer["lines"])
    notes = []
    turned = bool(layer["transform"] & 4) if layer["transform"] is not None else None

    if layer["overridden"]:
        return _result(UNKNOWN, "Android had replaced the HDR picture with a stored copy, so its"
                       " real route can't be seen.", cause="conflict", evidence=evidence)
    if layer["composition"] is None:
        return _result(UNKNOWN, "Android did not say whether the HDR picture went to the display"
                       " hardware or the graphics chip.", evidence=evidence, turned=turned)

    # Cross-check against the composer's own list.
    usable = bool(composer and composer["layers"]) and not composer["stale"]
    if usable:
        theirs = [x for x in composer["layers"] if parse.is_hdr(x["dataspace"])]
        if not theirs:
            return _result(UNKNOWN, "Android and the display hardware disagree: only Android lists"
                           " an HDR picture.", cause="conflict",
                           evidence=evidence + [x["line"] for x in composer["layers"][:3]])
        evidence += [x["line"] for x in theirs]
        routes = {"gpu" if x["selected"].lower() == "client" else "display" for x in theirs}
        if layer["composition"] not in routes:
            return _result(UNKNOWN, "Android and the display hardware disagree about which chip"
                           " drew the HDR picture.", cause="conflict", evidence=evidence)
        turns = {x["rotation"] % 180 == 90 for x in theirs if x["rotation"] is not None}
        if turned is not None and turns and turned not in turns:
            turned = None
            notes.append("Android and the display hardware disagree about the picture's direction.")
        if all(parse.format_bits(x["format"]) == 8 for x in theirs):
            notes.append("The app's HDR picture was only 8-bit, so expect banding.")
    evidence += [x for x in range_lines if x]

    if layer["composition"] == "gpu":
        return _judge_gpu(out, composer, usable, applied, evidence, notes, turned)
    return _judge_hardware(composer, applied, evidence, notes, turned)


def _judge_gpu(out, composer, usable, applied, evidence, notes, turned):
    """The graphics chip drew the HDR layer. What counts is what it drew into.

    SurfaceFlinger's own output dataspace says that. The composer's mode does not:
    [QC] HWCDisplay::BuildLayerStack() sets hdr_present for every HDR layer, including
    those left to the graphics chip, so the screen can be in HDR mode while it shows a
    picture that has already become SDR.
    """
    target = composer["client_target"] if composer else None
    evidence.append(out["line"].get("color"))
    if target:
        evidence.append(target["line"])
    if out["dataspace"] is None:
        return _result(UNKNOWN, "The graphics chip drew the HDR picture, and the report doesn't say"
                       " whether the result was still HDR.", cause="missing", evidence=evidence,
                       notes=notes, turned=turned)
    kept = parse.is_hdr(out["dataspace"])
    if target and target["dataspace"] is not None and parse.is_hdr(target["dataspace"]) != kept:
        return _result(UNKNOWN, "The graphics chip drew the HDR picture, and the reports disagree"
                       " about whether the result was still HDR.", cause="conflict",
                       evidence=evidence, notes=notes, turned=turned)
    if not kept:
        if applied == "HDR":
            notes.append("The screen itself was in HDR mode, but the picture it was given was"
                         " already SDR.")
        return _result(FLATTENED, "The graphics chip redrew the HDR picture as SDR"
                       + (", probably because it had to be turned sideways." if turned else "."),
                       "high" if usable else "medium", "gpu_turned" if turned else "gpu", evidence,
                       notes, turned)
    if applied == "HDR":
        bits = parse.format_bits(target["format"]) if target else None
        if bits == 8:
            return _result(UNKNOWN, "The screen was in HDR mode, but the graphics chip redrew the"
                           " picture with only 8 bits per colour. Expect coarse steps.",
                           cause="gpu_8bit", evidence=evidence, notes=notes, turned=turned)
        notes.append("The graphics chip redrew the picture but kept it in HDR."
                     + ("" if bits else " The report doesn't say with how many colour steps."))
        return _result(WORKS, "The HDR picture reached the display hardware in HDR mode, by way"
                       " of the graphics chip.", "medium", "gpu_hdr", evidence, notes, turned)
    return _result(UNKNOWN, "The graphics chip kept the picture in HDR, but the screen "
                   + ("was in SDR mode." if applied else "did not report its mode."),
                   cause="conflict" if applied else "missing", evidence=evidence, notes=notes,
                   turned=turned)


def _judge_hardware(composer, applied, evidence, notes, turned):
    groups = _hardware_rows(composer) if composer else []
    if groups is None:
        groups = []
        notes.append("The hardware table did not match the layer list, so it was ignored.")
    checked = bool(groups) and composer["table_done"]
    offline_8 = inline_8 = unset = False
    for rows in groups:
        evidence += [r["line"] for r in rows]
        # The rotator's output buffer starts as 0 x 0 and kFormatRGBA8888 ([QC] LayerBuffer
        # in layer_buffer.h, HWRotatorSession in hw_info_types.h). hw_device_drm.cpp uses it
        # only when the mode is kRotatorOffline. So for inline rotation, 0 x 0 means that
        # nobody filled it in, and the format beside it says nothing.
        blank = [r for r in rows if r["split"].startswith("Rot-inl") and r["size"] == "0 x 0"]
        unset |= bool(blank)
        bits = [r["bits"] for r in rows if r not in blank]
        if None in bits or blank:
            checked = False
        elif bits[0] >= 10 and min(bits) == 8:
            offline_8 |= any(r["split"].startswith("Rot-off") for r in rows)
            inline_8 |= any(r["split"].startswith("Rot-inl") for r in rows)

    if applied is None:
        if composer and composer["rows"]:
            return _result(UNKNOWN, "The HDR picture went to the display hardware, but this system"
                           " version doesn't say which mode the screen was in.", cause="no_mode",
                           evidence=evidence, notes=notes, turned=turned)
        return _result(UNKNOWN, "The HDR picture went to the display hardware, but the part of the"
                       " report that gives the screen's mode is missing. Android cuts that part"
                       " short when many windows are open.", cause="missing",
                       evidence=evidence, notes=notes, turned=turned)
    if applied == "SDR":
        if offline_8:
            return _result(FLATTENED, "The display hardware's rotator cut the HDR picture to 8-bit"
                           " while turning it sideways, and the screen stayed in SDR mode.", "high",
                           "rotator", evidence, notes, turned)
        return _result(FLATTENED, "The HDR picture reached the display hardware, but the screen"
                       " stayed in SDR mode, so the hardware converted it.", "medium", "sdr_mode",
                       evidence, notes, turned)
    # The screen was in HDR mode, so an 8-bit step means coarser colours, not lost HDR.
    if offline_8 or inline_8:
        return _result(UNKNOWN, "The screen was in HDR mode, but the picture may have been cut to"
                       " 8-bit while it was turned sideways."
                       + ("" if offline_8 else " The report lists an 8-bit step there, but it may not"
                          " have been used."), cause="rotator", evidence=evidence,
                       notes=notes, turned=turned)
    if turned is not False and not (groups and composer["table_done"]):
        return _result(UNKNOWN, "The screen was in HDR mode, but the part of the report that shows"
                       " how the picture was turned sideways is missing or unclear.",
                       cause="missing", evidence=evidence, notes=notes, turned=turned)
    if unset:
        notes.append("The hardware turned the picture sideways. The report leaves that step's format"
                     " blank, so it can't show whether any colour steps were lost there.")
    return _result(WORKS, "The HDR picture went straight to the display hardware, which was in"
                   " HDR mode.", "high" if checked else "medium", "direct", evidence, notes, turned)


# Which reason to show when nothing gave a firm answer, most useful first.
RANK = {"rotator": 0, "gpu_8bit": 0, "conflict": 1, "too_few": 1, "no_mode": 2,
        "missing": 3, None: 4, "no_hdr": 5}
EIGHT_BIT = ("rotator", "gpu_8bit")


def judge_round(snapshots, display_id):
    """Combine the snapshots of one test.

    The rule, the same for "gets through" and "lost": snapshots without an HDR picture
    don't count. Of the rest, at least two and more than half must give that answer, and
    none may point the other way. A possible 8-bit step was seen in HDR mode, so it points away from "lost",
    and it also takes the certainty out of "gets through".
    """
    results = [judge_snapshot(sf, display_id) for sf in snapshots]
    if not results:
        return _result(UNKNOWN, "Nothing was recorded.")
    seen = [r for r in results if r["cause"] != "no_hdr"]
    firm = [r for r in seen if r["outcome"] != UNKNOWN]
    doubt = [r for r in seen if r["outcome"] == UNKNOWN and r["cause"] in EIGHT_BIT]
    answers = {r["outcome"] for r in firm}
    if len(answers) > 1 or (FLATTENED in answers and doubt):
        return _result(UNKNOWN, "The answer changed from one moment to the next. Try again with the"
                       " picture full screen and no menus showing.", cause="conflict",
                       evidence=[line for r in firm + doubt for line in r["evidence"]])
    if len(firm) >= 2 and not doubt and 2 * len(firm) > len(seen):
        best = dict(min(firm, key=lambda r: ORDER[r["confidence"]]))
        if len(firm) < len(results):
            best["confidence"] = min(best["confidence"], "medium", key=ORDER.get)
            best["notes"] = best["notes"] + ["Only %d of %d snapshots gave a clear answer."
                                             % (len(firm), len(results))]
        if len({r["turned"] for r in firm}) > 1:
            best["turned"] = None
        if len({r["width"] for r in firm}) > 1:
            best["width"] = None
        return best
    if firm and len(seen) == 1:
        few = _result(UNKNOWN, "Only 1 of %d snapshots showed the HDR picture. One is not enough for"
                      " an answer." % len(results), cause="too_few", evidence=firm[0]["evidence"],
                      turned=firm[0]["turned"])
        few["width"] = firm[0]["width"]
        return few
    unclear = [r for r in results if r["outcome"] == UNKNOWN]
    best = dict(min(unclear, key=lambda r: RANK.get(r["cause"], 4)))
    if firm:
        best["notes"] = best["notes"] + ["Only %d of %d snapshots gave a clear answer, which is too"
                                         " few." % (len(firm), len(results))]
    return best


def advertised(device, logical):
    """(state, evidence) where state is yes, no, disabled, conflict or unknown."""
    caps = [x["caps"] for x in (device, logical) if x and x["caps"]]
    lines = [x["line"] for x in (device, logical) if x and x["caps"]]
    if not caps:
        return "unknown", lines
    if len({2 in c["types"] for c in caps}) > 1:
        return "conflict", lines
    if 2 not in caps[0]["types"]:
        return "no", lines
    if logical and logical["disabled"] and 2 in logical["disabled"]:
        return "disabled", lines
    return "yes", lines


def judge_screen(state, state_lines, rounds):
    """The headline for one screen. `rounds` is a list of (label, result)."""
    works = [r for _, r in rounds if r["outcome"] == WORKS]
    flat = [r for _, r in rounds if r["outcome"] == FLATTENED]
    if state in ("no", "disabled") and works:
        return _result(UNKNOWN, "HDR reached the screen even though Android says HDR is "
                       + ("not supported" if state == "no" else "turned off") + " there.",
                       cause="conflict", evidence=state_lines + works[0]["evidence"])
    if state == "disabled":
        return _result(DISABLED, "HDR10 is supported but has been turned off in Android's settings.",
                       "high", evidence=state_lines)
    if state == "no":
        return _result(NOT_ADVERTISED, "Android does not tell apps that this screen supports HDR10.",
                       "high", evidence=state_lines)
    if state == "conflict":
        return _result(UNKNOWN, "Android gives two different answers about HDR10 support.",
                       cause="conflict", evidence=state_lines)
    if works:
        best = dict(max(works, key=lambda r: ORDER[r["confidence"]]))
        best["mixed"] = bool(flat)
        if flat:
            best["why"] = "HDR got through in: %s. It was lost in: %s." % tuple(
                ", ".join(dict.fromkeys("'%s'" % label for label, r in rounds
                                        if r["outcome"] == kind)) for kind in (WORKS, FLATTENED))
        return best
    if flat:
        return dict(max(flat, key=lambda r: ORDER[r["confidence"]]))
    if rounds:
        return dict(min((r for _, r in rounds), key=lambda r: RANK.get(r["cause"], 4)))
    return _result(UNKNOWN, "No HDR test was recorded, so only the settings could be checked.",
                   cause="no_hdr", evidence=state_lines)


def screen_name(kind, size, external, number):
    if external:
        return "External display"
    pair = tuple(sorted(size)) if size else None
    if kind == "Thor" and pair == (1080, 1920):
        return "Top screen"
    if kind == "Thor" and pair == (1080, 1240):
        return "Bottom screen"
    if kind == "Portal" and pair == (1080, 1920):
        return "Main screen"
    return "Screen %d" % number


def analyse(capture):
    """capture: {'texts': {(phase, key, n): text}, 'statuses': {...}, 'rounds': [(phase, label)]}"""
    texts = capture["texts"]

    def latest(key):
        """The newest copy of a report, preferring one taken during playback."""
        for phase in [p for p, _ in reversed(capture["rounds"])] + ["idle"]:
            if texts.get((phase, key, 1)):
                return texts[(phase, key, 1)]
        return ""

    def snapshots(phase):
        return [parse.parse_surfaceflinger(texts[k]) for k in sorted(texts)
                if k[0] == phase and k[1] == "surfaceflinger" and texts[k].strip()]

    props = {k[1][5:]: v.strip() for k, v in texts.items() if k[1].startswith("prop:")}
    device = parse.parse_device(props)
    shown = parse.parse_display(latest("display"))
    idle = snapshots("idle")
    rounds = [(label, snapshots(phase)) for phase, label in capture["rounds"]]
    everything = [sf for _, group in rounds for sf in group] + idle

    # Virtual displays are left out: they have no panel.
    ids = list(shown["devices"])
    for sf in everything:
        ids += [i for i, o in sf["outputs"].items() if o["physical"] and i not in ids]
    logical_by_physical = {v["physical"]: (n, v) for n, v in shown["logical"].items()
                           if v["physical"] is not None}
    screens = []
    for number, display_id in enumerate(ids, 1):
        dev = shown["devices"].get(display_id)
        logical_id, logical = logical_by_physical.get(display_id, (None, None))
        state, lines = advertised(dev, logical)
        judged = [(label, judge_round(group, display_id)) for label, group in rounds]
        verdict = judge_screen(state, lines, judged)
        caps = (dev or {}).get("caps") or (logical or {}).get("caps")
        size = (dev or {}).get("size")
        panel_name = next((sf["panel_names"][display_id] for sf in everything
                           if display_id in sf["panel_names"]), None)
        composer = next((sf["composer"][sf["hwc_ids"][display_id]] for sf in everything
                         if sf["hwc_ids"].get(display_id) in sf["composer"]), None)
        output = next((sf["outputs"][display_id] for sf in everything
                       if display_id in sf["outputs"]), None)
        notes = []
        idle_result = judge_snapshot(idle[0], display_id) if idle else None
        if idle_result and idle_result["outcome"] in (WORKS, FLATTENED):
            notes.append("An HDR picture was already showing during the idle check.")
        if output and output["hdr10"] is False and state == "yes":
            notes.append("The display hardware does not claim HDR10; Android added it by itself.")
        screens.append({
            "name": screen_name(device["kind"], size, (dev or {}).get("external"), number),
            "display_id": display_id, "logical_id": logical_id, "size": size,
            "advertised": state, "caps": caps, "luminance_note": parse.luminance_note(caps),
            "panel_name": panel_name, "panel": parse.panel_from_name(panel_name),
            "hdr_panel_flag": composer["hdr_panel"] if composer else None,
            "hbm": shown["hbm"].get(logical_id), "config": shown["config"].get(display_id),
            "rounds": judged, "verdict": verdict, "notes": notes,
        })
    unknown = []
    for sf in everything:
        unknown += [x for x in sf["unknown_lines"] if x not in unknown]
    return {"device": device, "screens": screens, "props": props,
            "thermal": parse.parse_thermal(latest("thermal")),
            "media": parse.parse_media(latest("media")),
            "disabled_stored": parse.parse_disabled(latest("disabled-hdr")),
            "statuses": capture["statuses"], "unknown_lines": unknown[:40],
            "files": sorted(n for k, v in texts.items() if k[1].endswith("-files")
                            for n in v.split())}
