import ast
import contextlib
import glob
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import unittest
import zipfile
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path[:0] = [ROOT, HERE]

import hdrcheck                                             # noqa: E402
import synth                                                # noqa: E402
from hdrcheck_lib import adb, capture, parse, redact, report, verdict  # noqa: E402

FAKE = [sys.executable, os.path.join(HERE, "fake_adb.py")]
DEVICE = synth.SERIAL + "  device usb:1-1 product:kalama model:AYN_Thor transport_id:1"


def clean(key, text):
    return redact.Redactor([synth.SERIAL]).clean(key, text)


def snap(*screens, **kw):
    return parse.parse_surfaceflinger(clean("surfaceflinger", synth.surfaceflinger(screens, **kw)))


def judge(s, **kw):
    return verdict.judge_snapshot(snap(s, **kw), s["id"])


class Verdicts(unittest.TestCase):
    def check(self, result, outcome, confidence=None, cause=None):
        self.assertEqual(result["outcome"], outcome, result["why"])
        if confidence:
            self.assertEqual(result["confidence"], confidence)
        if cause:
            self.assertEqual(result["cause"], cause)
        self.assertTrue(result["why"])
        if outcome != verdict.UNKNOWN:
            self.assertTrue(result["evidence"])

    def test_hardware_hdr_works(self):
        r = judge(synth.works())
        self.check(r, verdict.WORKS, "high", "direct")
        self.assertTrue(r["turned"])

    def test_prerotated_works_and_direction_is_seen(self):
        r = judge(synth.prerotated())
        self.check(r, verdict.WORKS, "high")
        self.assertIs(r["turned"], False)

    def test_rotator_to_8_bit(self):
        self.check(judge(synth.rotator_8bit()), verdict.FLATTENED, "high", "rotator")

    def test_8_bit_rotator_in_hdr_mode_is_cant_tell(self):
        # For inline rotation the format may be an unset default (hw_device_drm.cpp uses
        # the output buffer only for offline rotation), so it must never be called lost.
        offline = dict(synth.rotator_8bit(), sdm="HDR")
        for s in (synth.inline_unclear(), offline):
            r = judge(s)
            self.check(r, verdict.UNKNOWN, cause="rotator")
            self.assertIn("may have been cut to 8-bit", r["why"])

    def test_inline_rotator_format_is_not_used_to_call_it_lost(self):
        s = synth.screen(layers=[synth.hdr_layer(after="RGBA_8888")])
        self.check(judge(s), verdict.FLATTENED, "medium", "sdr_mode")

    def test_unset_inline_buffer_is_not_an_8_bit_step(self):
        r = judge(synth.inline_unset())
        self.check(r, verdict.WORKS, "medium", "direct")
        self.assertIn("format blank", " ".join(r["notes"]))
        # A real size, or offline rotation, still leaves doubt.
        for kw in ({"after_size": (1080, 1920)}, {"after_size": (0, 0), "rotator": "off"}):
            s = synth.screen(layers=[synth.hdr_layer(after="RGBA_8888", **kw)], mode="HDR")
            self.check(judge(s), verdict.UNKNOWN, cause="rotator")

    def test_8_bit_gpu_target_is_not_a_clean_pass(self):
        s = synth.screen(layers=[synth.hdr_layer(route="CLIENT")], target=synth.PQ, mode="HDR")
        text = synth.surfaceflinger([s]).replace("format: RGBA_1010102_UBWC dataspace",
                                                 "format: RGBA_8888_UBWC dataspace")
        self.check(verdict.judge_snapshot(parse.parse_surfaceflinger(text), synth.TOP),
                   verdict.UNKNOWN, cause="gpu_8bit")

    def test_snapshot_rule_is_the_same_both_ways(self):
        works, lost = snap(synth.works()), snap(synth.gpu())
        doubt, none = snap(synth.inline_unclear()), snap(synth.screen())
        unclear = snap(synth.works(), composer=False)
        for firm, outcome in ((works, verdict.WORKS), (lost, verdict.FLATTENED)):
            other = lost if firm is works else works
            for group, want in (((firm, firm, firm), outcome), ((firm, firm, unclear), outcome),
                                ((firm, firm, none), outcome), ((firm, unclear, unclear), None),
                                ((firm, none, none), None), ((firm,), None),
                                ((firm, unclear, none), None), ((firm, firm, other), None),
                                ((firm, firm, doubt), None), ((firm, doubt, doubt), None)):
                for order in (group, group[::-1]):
                    got = verdict.judge_round(order, synth.TOP)["outcome"]
                    self.assertEqual(got, want or verdict.UNKNOWN)

    def test_one_snapshot_is_not_enough(self):
        none = snap(synth.screen())
        for s in (synth.works(), synth.gpu()):
            for group in ([snap(s)], [none, none, snap(s)]):
                self.check(verdict.judge_round(group, synth.TOP), verdict.UNKNOWN, cause="too_few")

    def test_unclear_rotator_beats_a_clean_looking_snapshot(self):
        r = verdict.judge_round([snap(synth.works()), snap(synth.inline_unclear())], synth.TOP)
        self.check(r, verdict.UNKNOWN, cause="rotator")

    def test_gpu(self):
        self.check(judge(synth.gpu()), verdict.FLATTENED, "high", "gpu_turned")
        flat = synth.screen(layers=[synth.hdr_layer(route="CLIENT", transform=0)])
        self.check(judge(flat), verdict.FLATTENED, "high", "gpu")

    def test_gpu_into_sdr_is_lost_whatever_mode_the_screen_is_in(self):
        layers = [synth.hdr_layer(route="CLIENT")]
        for hwc in ("SDR", "HDR"):
            for sdm in ("SDR", "HDR"):
                if (hwc, sdm) != ("SDR", "HDR"):
                    s = synth.screen(layers=layers, mode=hwc, sdm_mode=sdm)
                    self.check(judge(s), verdict.FLATTENED, "high", "gpu_turned")

    def test_gpu_target_reports_disagree(self):
        text = synth.surfaceflinger([synth.gpu()]).replace(
            "format: RGBA_8888_UBWC dataspace:0x088a0000", "format: RGBA_8888_UBWC dataspace:0x09c60000")
        self.check(verdict.judge_snapshot(parse.parse_surfaceflinger(text), synth.TOP),
                   verdict.UNKNOWN, cause="conflict")

    def test_gpu_without_composer_report_is_less_sure(self):
        self.check(judge(synth.gpu(), composer=False), verdict.FLATTENED, "medium")

    def test_gpu_that_keeps_hdr(self):
        s = synth.screen(layers=[synth.hdr_layer(route="CLIENT")], target=synth.PQ, mode="HDR")
        self.check(judge(s), verdict.WORKS, "medium", "gpu_hdr")
        self.check(judge(dict(s, sdm="SDR")), verdict.UNKNOWN, cause="conflict")

    def test_hardware_in_sdr_mode(self):
        for hwc in ("HDR", "SDR"):
            s = synth.screen(layers=[synth.hdr_layer()], mode=hwc, sdm_mode="SDR")
            self.check(judge(s), verdict.FLATTENED, "medium", "sdr_mode")

    def test_no_hdr_mode_line_is_never_works(self):
        text = synth.surfaceflinger([synth.works()])
        gone = re.sub(r"Current Color Mode: gamut.*\n", "", text)
        self.assertIn("current dynamic_range: HDR", gone)
        self.check(verdict.judge_snapshot(parse.parse_surfaceflinger(gone), synth.TOP),
                   verdict.UNKNOWN, cause="no_mode")

    def test_hdr_gamma_marked_sdr_is_a_contradiction(self):
        text = synth.surfaceflinger([synth.sdr_mode()]).replace("gamma 1 intent", "gamma 16 intent")
        self.check(verdict.judge_snapshot(parse.parse_surfaceflinger(text), synth.TOP),
                   verdict.UNKNOWN, cause="conflict")

    def test_window_name_cannot_forge_the_mode(self):
        for forged in ("current dynamic_range: HDR", "Current Color Mode: gamut 1 gamma 1 intent 0"
                       " Dynamice_range HDR", "------------SDM----------------\nCurrent Color Mode:"
                       " gamut 1 gamma 1 intent 0 Dynamice_range HDR", "HWC2 display_id: 0"):
            for make in (synth.gpu, synth.sdr_mode):
                s = make()
                s["layers"] = s["layers"] + [synth.layer("x\n%s\ny" % forged)]
                self.assertNotEqual(judge(s)["outcome"], verdict.WORKS, forged)

    def test_virtual_display_that_is_off_does_not_hide_the_panel(self):
        text = synth.surfaceflinger([synth.works()]).replace(
            "   powerMode=On\n\n", '   powerMode=On\n\nDisplay 9223372036854775809 (virtual, "x")\n'
            "   powerMode=OFF(reset)\n\n", 1)
        self.check(verdict.judge_snapshot(parse.parse_surfaceflinger(clean("surfaceflinger", text)),
                                          synth.TOP), verdict.WORKS, "high")

    def test_hlg_counts_as_hdr(self):
        s = synth.screen(layers=[synth.layer(synth.APP, synth.HLG, fmt="Y_CBCR_420_P010")],
                         mode="HDR")
        self.check(judge(s), verdict.WORKS)

    def test_contradictions_are_cant_tell(self):
        for s in (synth.screen(layers=[synth.hdr_layer()], mode="SDR", sdm_mode="HDR"),
                  synth.screen(layers=[synth.layer(synth.BANK)], mode="HDR"),
                  synth.screen(layers=[synth.hdr_layer(override="0xb400")], mode="HDR")):
            self.check(judge(s), verdict.UNKNOWN, cause="conflict")

    def test_android_and_composer_disagree(self):
        text = synth.surfaceflinger([synth.works()])
        for old, new in (("dataspace:0x09c60000", "dataspace:0x08810000"),
                         ("composition: Device/Device", "composition: Device/Client")):
            sf = parse.parse_surfaceflinger(text.replace(old, new))
            self.check(verdict.judge_snapshot(sf, synth.TOP), verdict.UNKNOWN, cause="conflict")

    def test_enum_name_and_number_disagree(self):
        text = synth.surfaceflinger([synth.works()]).replace("composition=DEVICE (2)",
                                                            "composition=CLIENT (2)")
        r = verdict.judge_snapshot(parse.parse_surfaceflinger(text), synth.TOP)
        self.check(r, verdict.UNKNOWN)

    def test_missing_evidence_is_cant_tell(self):
        self.check(judge(synth.works(), composer=False), verdict.UNKNOWN, cause="missing")
        self.check(judge(dict(synth.works(), power="Off")), verdict.UNKNOWN)
        self.check(verdict.judge_snapshot(snap(synth.works()), 5), verdict.UNKNOWN)
        self.check(verdict.judge_snapshot(None, 5), verdict.UNKNOWN)
        self.check(judge(synth.screen(layers=[synth.layer(synth.APP)])), verdict.UNKNOWN,
                   cause="no_hdr")

    def test_second_screen_cut_off_by_the_16k_limit(self):
        low = synth.bottom(layers=[synth.hdr_layer(frame=(0, 0, 1080, 1240))], mode="HDR")
        full = snap(synth.works(), low)
        self.check(verdict.judge_snapshot(full, synth.BOTTOM), verdict.WORKS)
        size = len(synth._composer(synth.works()))
        for cut in range(size, size + 2200, 150):
            r = verdict.judge_snapshot(snap(synth.works(), low, cut=cut), synth.BOTTOM)
            self.assertIn(r["outcome"], (verdict.UNKNOWN, verdict.WORKS), cut)
        self.check(verdict.judge_snapshot(snap(synth.works(), low, cut=size + 20), synth.BOTTOM),
                   verdict.UNKNOWN, cause="missing")

    def test_truncation_never_turns_into_a_wrong_firm_answer(self):
        for make, right in ((synth.works, verdict.WORKS), (synth.gpu, verdict.FLATTENED),
                            (synth.rotator_8bit, verdict.FLATTENED)):
            for cut in range(1, len(synth._composer(make())), 97):
                got = judge(make(), cut=cut)["outcome"]
                self.assertIn(got, (right, verdict.UNKNOWN), (make.__name__, cut))

    def test_every_sample_cut_at_every_line(self):
        """Losing the end of a report must never turn another answer into "gets through"."""
        gpu_hdr_mode = synth.screen(layers=[synth.hdr_layer(route="CLIENT")], mode="HDR")
        texts = {n: make() for n, make in synth.SAMPLES.items() if n.startswith("surfaceflinger")}
        texts["gpu, screen in HDR mode"] = synth.surfaceflinger([gpu_hdr_mode])
        firm = 0
        for name, text in texts.items():
            whole = verdict.judge_snapshot(
                parse.parse_surfaceflinger(clean("surfaceflinger", text)), synth.TOP)["outcome"]
            firm += whole == verdict.WORKS
            lines = text.splitlines(True)
            for n in range(len(lines)):
                cut = parse.parse_surfaceflinger(clean("surfaceflinger", "".join(lines[:n])))
                got = verdict.judge_snapshot(cut, synth.TOP)["outcome"]
                self.assertIn(got, (whole, verdict.UNKNOWN), (name, n))
                self.assertNotEqual(verdict.judge_snapshot(cut, synth.BOTTOM)["outcome"],
                                    verdict.WORKS)
        self.assertEqual(firm, 2)

    def test_composer_part_cut_at_every_byte(self):
        for make in (synth.sdr_mode, synth.inline_unclear):
            text = synth.surfaceflinger([make()])
            start = text.index("------------HWC")
            for end in range(text.index("Color Modes", start), text.index("GraphicBuffer"), 7):
                sf = parse.parse_surfaceflinger(clean("surfaceflinger", text[:end]))
                self.assertNotEqual(verdict.judge_snapshot(sf, synth.TOP)["outcome"], verdict.WORKS,
                                    (make.__name__, end))

    def test_snapshots_must_agree(self):
        a, b, none = snap(synth.works()), snap(synth.gpu()), snap(synth.screen())
        self.check(verdict.judge_round([a, a, a], synth.TOP), verdict.WORKS, "high")
        self.check(verdict.judge_round([a, b, a], synth.TOP), verdict.UNKNOWN, cause="conflict")
        self.check(verdict.judge_round([a, none, a], synth.TOP), verdict.WORKS, "medium")
        self.check(verdict.judge_round([], synth.TOP), verdict.UNKNOWN)

    def screen_verdict(self, types=(2, 3), disabled=(), snapshot=None):
        info = list(synth.PORTAL[0])
        info[3], info[5] = types, disabled
        d = parse.parse_display(clean("display", synth.display([tuple(info)])))
        state, lines = verdict.advertised(d["devices"][synth.TOP], d["logical"][0])
        rounds = [("t", verdict.judge_round([snapshot or snap(synth.gpu())] * 2, synth.TOP))]
        return verdict.judge_screen(state, lines, rounds)

    def test_not_advertised_and_disabled(self):
        self.check(self.screen_verdict(types=(3,)), verdict.NOT_ADVERTISED, "high")
        self.check(self.screen_verdict(types=()), verdict.NOT_ADVERTISED, "high")
        self.check(self.screen_verdict(disabled=(2,)), verdict.DISABLED, "high")
        self.check(self.screen_verdict(disabled=(1,)), verdict.FLATTENED)

    def test_works_while_not_advertised_is_a_contradiction(self):
        for kw in ({"types": ()}, {"disabled": (2,)}):
            self.check(self.screen_verdict(snapshot=snap(synth.works()), **kw), verdict.UNKNOWN,
                       cause="conflict")


class Parsers(unittest.TestCase):
    def test_dataspaces(self):
        # Values from Android's data_space.h
        self.assertEqual(parse.transfer(163971072), "pq")
        self.assertEqual(parse.transfer(298188800), "pq")
        self.assertEqual(parse.transfer(0x0A060000), "hlg")
        self.assertEqual(parse.transfer(142671872), "sdr")
        self.assertIsNone(parse.transfer(None))
        self.assertTrue(parse.is_extended_range(411107328))  # V0_SCRGB

    def test_formats(self):
        for name, bits in (("RGBA_1010102_UBWC", 10), ("Y_CBCR_420_P010_VENUS", 10),
                           ("Y_CBCR_420_TP10_UBWC", 10), ("RGBA_8888_UBWC", 8),
                           ("Y_CBCR_420_VENUS_UBWC", 8), ("RGBA16161616F", 16), ("UNKNOWN", None),
                           ("NEW_FORMAT", None), (None, None)):
            self.assertEqual(parse.format_bits(name), bits, name)

    def test_display_dump(self):
        for text in (synth.display(synth.THOR), clean("display", synth.display(synth.THOR))):
            d = parse.parse_display(text)
            self.assertEqual(list(d["devices"]), [synth.TOP, synth.BOTTOM])
            self.assertEqual(d["devices"][synth.BOTTOM]["size"], (1080, 1240))
            self.assertEqual(d["logical"][4]["physical"], synth.BOTTOM)
            self.assertEqual(d["logical"][0]["rotation"], 1)
            caps = d["devices"][synth.TOP]["caps"]
            self.assertEqual((caps["types"], caps["max"], caps["min"]), ([2, 3], 420.0, 0.323))
            self.assertEqual((d["hbm"][4]["configured"], d["hbm"][4]["mode"]), (False, "off"))
            self.assertTrue(d["config"][synth.TOP]["loaded_from"].endswith(".xml"))
        on = parse.parse_display(clean("display", synth.display(synth.THOR, hbm=True)))
        self.assertTrue(on["hbm"][0]["configured"] and on["config"][synth.TOP]["hbm"])

    def test_high_brightness_lines_after_another_display_id(self):
        text = ("Display Power Controller:\n mDisplayId=0\nHighBrightnessModeController:\n"
                "  mHbmMode=off\nmDisplayId=4\n  mHbmMode=hdr\n")
        hbm = parse.parse_display(text)["hbm"]
        self.assertEqual((list(hbm), hbm[0]["mode"]), ([0], "off"))

    def test_negative_java_display_id_matches_unsigned(self):
        big = 2 ** 63 + 131
        text = 'DisplayDeviceInfo{"Built-in Screen": uniqueId="local:%d", 1 x 2, modeId 1}' % (
            big - 2 ** 64)
        self.assertEqual(list(parse.parse_display(text)["devices"]), [big])

    def test_luminance_notes(self):
        d = parse.parse_display(synth.display(synth.THOR))["devices"]
        self.assertIn("template", parse.luminance_note(d[synth.TOP]["caps"]))
        self.assertIn("stand-in", parse.luminance_note(d[synth.BOTTOM]["caps"]))
        self.assertIsNone(parse.luminance_note({"max": 786.4, "avg": 393.0, "min": 0.35}))
        self.assertIsNone(parse.luminance_note(None))

    def test_media_and_thermal(self):
        m = parse.parse_media(clean("media", synth.MEDIA))
        self.assertEqual(set(m), {"video/hevc", "video/av01"})
        self.assertTrue(m["video/hevc"]["hw_hdr10"])
        self.assertFalse(m["video/av01"]["hw_hdr10"])
        self.assertTrue(m["video/av01"]["sw_hdr10"])
        t = parse.parse_thermal(clean("thermal", synth.THERMAL))
        self.assertEqual(t, {"status": 0, "skin": 33.5})

    def test_disabled(self):
        self.assertEqual(parse.parse_disabled("User disabled HDR types: [2, 3]\n"), [2, 3])
        self.assertEqual(parse.parse_disabled("User disabled HDR types: []"), [])
        self.assertIsNone(parse.parse_disabled("nonsense"))

    def test_device(self):
        thor = parse.parse_device(synth.PROPS)
        self.assertEqual((thor["family"], thor["kind"], thor["lock"], thor["slot"]),
                         ("8550", "Thor", "unlocked", "a"))
        lite = parse.parse_device({"ro.soc.model": "SM8250", "ro.product.model": "AYN Thor Lite"})
        self.assertEqual(lite["family"], "lite")
        odd = parse.parse_device({"ro.boot.flash.locked": "1",
                                  "ro.boot.vbmeta.device_state": "unlocked"})
        self.assertIn("unclear", odd["lock"])
        self.assertIsNone(odd["family"])

    def test_published_portal_properties(self):
        # GENUINE, not synthetic: property lines from a stock Portal's public report,
        # github.com/asa07-salihg/AynRamScript research/data/report_odin2portal_v90_1214.txt
        real = parse.parse_device({
            "ro.product.manufacturer": "AYN", "ro.product.model": "Odin2 Portal",
            "ro.product.device": "kalama", "ro.build.version.release": "13",
            "ro.build.display.id": "Odin2Portal_V1.0.0.130_20250312_205701_user",
            "ro.soc.model": "QCS8550"})
        self.assertEqual((real["family"], real["kind"]), ("8550", "Portal"))
        self.assertEqual(clean("prop:ro.build.display.id", real["build"]).strip(), real["build"])

    def test_panels(self):
        for name in redact.PANEL_CHIPS:
            self.assertTrue(parse.panel_from_name(name))
        self.assertIsNone(parse.panel_from_name("<name>"))

    def test_garbage_never_crashes(self):
        base = synth.surfaceflinger([synth.works(), synth.bottom()])
        for i in range(0, len(base), 1501):
            for text in (base[i:], base[:i], base[:i] + "\0\ufffd|||\n" + base[i + 40:]):
                sf = parse.parse_surfaceflinger(clean("surfaceflinger", text))
                verdict.judge_snapshot(sf, synth.TOP)
        text = synth.display(synth.THOR)
        for i in range(0, len(text), 301):
            parse.parse_display(clean("display", text[i:]))
            parse.parse_display(text[:i])


class Privacy(unittest.TestCase):
    RAW = {"surfaceflinger": synth.surfaceflinger([synth.works(), synth.bottom()]),
           "display": synth.display(synth.THOR), "media": synth.MEDIA, "thermal": synth.THERMAL}

    def test_planted_secrets_are_removed(self):
        for key, raw in self.RAW.items():
            nasty = raw + "\n".join(
                ["HDR dynamic_range owner %s" % p for p in synth.PLANTED]
                + ["layer: 9 name: %s z: 1 composition: Device/Device format: X" % p
                   for p in synth.PLANTED]
                + ['Display 5 (HWC display 5): port=1 pnpId=DEL displayName="%s"' % p
                   for p in synth.PLANTED]
                + ["   HWC Support: hdr10=true x=%s" % p for p in synth.PLANTED])
            out = clean(key, nasty).lower()
            for secret in synth.PLANTED + ["andersson", "10231", "4321"]:
                self.assertNotIn(secret.lower(), out, (key, secret))

    def test_useful_facts_stay(self):
        out = clean("surfaceflinger", self.RAW["surfaceflinger"])
        for want in ("SurfaceView[com.limelight]", "BT2020_PQ (163971072)",
                     "Y_CBCR_420_TP10_UBWC", "Rot-inl-1", "Dynamice_range HDR", "other-app-1",
                     "hdr lut enabled"):
            self.assertIn(want, out)

    def test_cleaning_twice_changes_nothing(self):
        for key, raw in self.RAW.items():
            once = clean(key, raw)
            self.assertEqual(clean(key, once), once, key)

    def test_text_after_known_fields_is_dropped(self):
        words = "Anna Andersson SN7788990011 HOMEWIFI 0701234567 0xa1b2c3d5"
        inside = "------------HWC----------------\nHWC2 display_id: 0\n"
        lines = {
            "surfaceflinger": [inside + x for x in (
                "Current Color Mode: anna_andersson SN7788990011", " HDR Panel:true serial " + words,
                "DisplayColorSetting: " + words, "   isEnabled=true " + words,
                " Mode:Video owner " + words, "|  Anna |  HOMEWIFI | 0701234567 |",
                "| 0 | " + " | ".join(words.split() * 3) + " |", "current mode: 5 " + words,
                "Current Color Mode: gamut 1 gamma 1 intent 0 Dynamice_range HDR " + words,
                "format: RGBA_8888 dataspace:0x1 " + words, " MaxBrightness:9 " + words,
                "   colorMode=Anna (9) dataspace=HOMEWIFI (5) " + words,
                "      hwc: layer=0x1 composition=Anna (2) " + words,
                "layer: 1 name: x z: 1 composition: Anna/HOMEWIFI format: SN7788990011 " + words,
                "hdr wifi HOMEWIFI pin 48213", "AynHdr: panel serial 0xa1b2c3d5 imei 35209 90017 61481",
                "hdr " + words)],
            "display": ["HighBrightnessModeController:\n  mHbmMode=off " + words,
                        '  DisplayDeviceInfo{"%s": uniqueId="local:5", owner %s}' % (words, words),
                        "mDisplayDeviceConfig=DisplayDeviceConfig{mLoadedFrom=/data/%s, x}" % words],
            "thermal": ["\tTemperature{mValue=1.0, mType=3, mName=anna-andersson, mStatus=0}"],
            "disabled-hdr": ["User disabled HDR types: [2] " + words],
            "media": ["Media type 'video/hevc':\n      hw-accelerated: 1 " + words],
            "prop:ro.build.display.id": ["user anna on host HOMEPC 0701234567 \x1b[31m"],
            "prop:ro.product.model": ["Anna 0701234567"],
            "vendor-display-files": ["anna andersson.xml\n0701234567.json"]}
        for key, texts in lines.items():
            for text in texts:
                out = clean(key, text)
                self.assertNotRegex(out.lower(), r"anna|andersson|778899|homewifi|homepc|070123"
                                    r"|a1b2c3|48213|35209|90017|61481|\x1b", (key, text))
                self.assertEqual(clean(key, out), out)

    def test_numbers_survive_only_beside_a_unit(self):
        scrub = redact.Redactor.scrub_unknown
        self.assertEqual(scrub("hdr nits 420 id 48213"), "~ hdr nits 420 _ #")
        self.assertEqual(scrub("hdr 420 nits"), "~ hdr 420 nits")
        self.assertEqual(scrub("hdr 0701234567 nits 0701234567"), "~ hdr # nits #")

    def test_only_exact_panel_names_on_internal_screens(self):
        r = redact.Redactor()
        for name in ("Anna Andersson OLED TV", "Anna icna3520", "OLED S/N X", "SN12345-OLED-998877",
                     "\u00c5nna OLED", "icna3520x", "myicna3512"):
            self.assertEqual(r.panel(name, True), "<name>")
        self.assertEqual(r.panel("icna3520 amol Anna", True), "icna3520")
        self.assertEqual(r.panel("icna3520 amol", False), "<name>")
        text = synth.surfaceflinger([synth.works()]).replace("(internal", "(external")
        self.assertNotIn("icna3520", clean("surfaceflinger", text))

    def test_long_lines_do_not_stall(self):
        n = 100000
        start = time.monotonic()
        for key, unit in (("surfaceflinger", "   isEnabled=" + "a" * n),
                          ("surfaceflinger", "layer: 1 name: " + "com.a" * n),
                          ("surfaceflinger", "layer: 1 name: " + " z: 1 composition: a/b" * 170),
                          ("surfaceflinger", "------HWC------\nhdr " + "aA" * n),
                          ("display", "HighBrightnessModeController:\nmHbmMode=" + "1." * n),
                          ("surfaceflinger", "\n" * redact.MAX_TEXT), ("display", "\n" * n * 9),
                          ("display", 'DisplayInfo{"' * 1500),
                          ("thermal", "Temperature{mValue=" + "1" * n),
                          ("media", "Media type 'video/hevc':\n" + "1" * n + "/ 1 (")):
            clean(key, unit)
        self.assertLess(time.monotonic() - start, 5)

    def test_lookalike_packages_are_hidden(self):
        r = redact.Redactor()
        for name in ("com.limelightevil.app/.Main", "xcom.limelight/.Main",
                     "com.limelight.stolen.data/.Main"):
            self.assertTrue(r.layer(name).startswith("other-app-"), name)
        for name in ("com.limelight/com.limelight.Game#1", "com.limelight.noir/com.limelight.Game",
                     "unofficial.moonlight.prerotatedhdr/com.limelight.Game#3",
                     "io.github.rubylinux.hdrlab/.MainActivity#2"):
            self.assertFalse(r.layer(name).startswith("other-app-"), name)

    def test_full_property_list_is_never_requested(self):
        self.assertNotIn(("getprop",), adb.SHELL_COMMANDS.values())
        self.assertFalse([p for p in adb.PROPS if re.search(
            r"serial|imei|mac|wifi|dhcp|net\.|account|fingerprint", p)])


class ReadOnly(unittest.TestCase):
    def test_allowlist_is_exactly_this(self):
        fixed = {k: v for k, v in adb.SHELL_COMMANDS.items() if not k.startswith("prop:")}
        self.assertEqual(sorted(fixed.values()), sorted([
            ("dumpsys", "SurfaceFlinger"), ("dumpsys", "display"), ("dumpsys", "thermalservice"),
            ("dumpsys", "media.player"), ("cmd", "display", "get-user-disabled-hdr-types"),
            ("ls", "/vendor/etc/display"), ("ls", "/vendor/etc/displayconfig"),
            ("ls", "/product/etc/displayconfig")]))
        for args in adb.SHELL_COMMANDS.values():
            for a in args:
                self.assertRegex(a, r"\A[A-Za-z0-9_./-]+\Z")
                self.assertNotRegex(a, r"^(su|sh|set.*|settings|setprop|wm|rm|root|remount)$")

    def test_only_one_place_starts_programs(self):
        found = []
        for path in glob.glob(os.path.join(ROOT, "*.py")) + \
                glob.glob(os.path.join(ROOT, "hdrcheck_lib", "*.py")):
            with open(path, encoding="utf-8") as f:
                tree = ast.parse(f.read())
            for node in ast.walk(tree):
                if isinstance(node, (ast.Import, ast.ImportFrom)):
                    names = [n.name for n in node.names] + [getattr(node, "module", "") or ""]
                    if any(n.split(".")[0] in ("subprocess", "socket", "urllib", "http", "ctypes",
                                               "multiprocessing", "pty") for n in names):
                        found.append((os.path.basename(path), "import"))
                if isinstance(node, ast.Attribute) and (
                        node.attr in ("Popen", "check_output", "check_call", "system", "popen")
                        or node.attr.startswith(("exec", "spawn"))
                        or (node.attr == "run" and getattr(node.value, "id", "") == "subprocess")):
                    found.append((os.path.basename(path), node.attr))
                if isinstance(node, ast.Name) and node.id in ("eval", "exec", "__import__"):
                    found.append((os.path.basename(path), node.id))
        self.assertEqual(sorted(found), [("adb.py", "import"), ("adb.py", "run")])

    def test_unknown_commands_are_refused_before_anything_runs(self):
        with mock.patch.object(subprocess, "run") as run:
            device = adb.Adb("adb", "x")
            for bad in ("reboot", "dumpsys display; reboot", ("rm", "-rf"), "", None):
                with self.assertRaises((KeyError, TypeError)):
                    device.shell(bad)
            run.assert_not_called()


class EndToEnd(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.log = os.path.join(self.tmp.name, "log")
        self.out = os.path.join(self.tmp.name, "out")

    def answers(self, *snapshots):
        a = {"getprop " + k: {"out": v + "\n"} for k, v in synth.PROPS.items()}
        a.update({"dumpsys SurfaceFlinger": [{"out": s} for s in snapshots],
                  "dumpsys display": {"out": synth.display(synth.THOR)},
                  "dumpsys thermalservice": {"out": synth.THERMAL},
                  "dumpsys media.player": {"out": synth.MEDIA},
                  "cmd display get-user-disabled-hdr-types": {"out": "User disabled HDR types: []\n"},
                  "ls /vendor/etc/display": {"out": "qdcm_calib_data_icna3520.json\nnotes.txt\n"},
                  "ls /vendor/etc/displayconfig": {"out": "", "code": 1,
                                                   "err": "ls: x: Permission denied\n"}})
        return a

    def run_tool(self, argv, typed="", devices=DEVICE, answers=None, crlf=False):
        plan = os.path.join(self.tmp.name, "plan.json")
        with open(plan, "w", encoding="utf-8") as f:
            json.dump({"log": self.log, "devices": devices, "answers": answers or {},
                       "crlf": crlf}, f)
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.dict(os.environ, {"FAKE_ADB_PLAN": plan}), \
                mock.patch.object(adb, "find_adb", lambda _: FAKE), \
                mock.patch.object(capture.time, "sleep"), \
                mock.patch.object(sys, "stdin", io.StringIO(typed)), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = hdrcheck.main(argv + ["--out", self.out, "--settle", "0"])
        return code, out.getvalue(), err.getvalue()

    def three_tests(self):
        idle = synth.surfaceflinger([synth.screen(layers=[synth.layer(synth.BANK)]), synth.bottom()])
        flat = synth.surfaceflinger([synth.rotator_8bit(), synth.bottom()])
        good = synth.surfaceflinger([synth.prerotated(), synth.bottom()])
        return self.answers(idle, flat, flat, flat, good, good, good)

    def commands_sent(self):
        with open(self.log, encoding="utf-8") as f:
            return [json.loads(line) for line in f]

    def saved_text(self):
        text = ""
        for root, _, names in os.walk(self.out):
            for name in names:
                with open(os.path.join(root, name), encoding="utf-8") as f:
                    text += root + name + f.read()
        return text

    def test_guided_run(self):
        code, out, _ = self.run_tool([], "\n1\n\n3\n\n0\n", answers=self.three_tests(), crlf=True)
        self.assertEqual(code, 0)
        self.assertIn("Top screen: HDR GETS THROUGH ONLY SOMETIMES", out)
        self.assertIn("HDR Lab, ordinary landscape at 1080p: lost", out)
        self.assertIn("got through in: 'HDR Lab, pre-rotated'. It was lost in: 'HDR Lab, ordinary",
                      " ".join(out.split()))
        self.assertIn("HDR Lab, pre-rotated: gets through", out)
        self.assertIn("Using adb at:", out)
        self.assertIn("You picked 3: HDR Lab, pre-rotated.", out)
        self.assertEqual(out.count("Press B on the handheld to leave the picture"), 2)
        self.assertIn("Hold for HDR check", out)
        self.assertIn("Bottom screen: CAN'T TELL", out)
        self.assertIn("Pre-rotated HDR", out)
        self.assertNotIn("real HDR confirmed", out)
        saved = self.saved_text()
        for secret in synth.PLANTED + ["10231"]:
            self.assertNotIn(secret.lower(), saved.lower(), secret)
        self.assertNotIn("fake_adb", saved)
        self.assertIn("Android refused", saved)
        self.assertIn("ICNA3520", saved)
        # Every command that ran is on the fixed list.
        allowed = [list(a) for a in adb.SHELL_COMMANDS.values()]
        for args in self.commands_sent():
            if args != ["devices", "-l"]:
                self.assertEqual(args[:3], ["-s", synth.SERIAL, "shell"])
                self.assertIn(args[3:], allowed)

    def test_blank_answer_asks_again_and_0_finishes(self):
        code, out, _ = self.run_tool([], "\n\n\n3\n\n0\n", answers=self.three_tests())
        self.assertEqual(code, 0)
        self.assertEqual(out.count("Please type a number from the list."), 2)
        self.assertIn("HDR Lab, pre-rotated: ", out)
        self.assertLess(out.index("set the screen timeout to 1 minute"), out.index("Step 2"))
        for i, label in enumerate(capture.LABELS, 1):
            self.assertIn("  %d. %s" % (i, label), out)
        code, out, _ = self.run_tool([], "\n0\n", answers=self.three_tests())
        self.assertIn("No HDR test was recorded", out)

    def test_menu_matches_the_readme(self):
        with open(os.path.join(ROOT, "README.md"), encoding="utf-8") as f:
            text = f.read()
        for i, label in enumerate(capture.LABELS, 1):
            path = " (path %s)" % capture.PATHS[i - 1] if i <= 4 else ""
            self.assertIn("| %d | %s%s |" % (i, label, path), text)

    def test_a_crash_while_explaining_keeps_the_recording(self):
        for extra in ([], ["--zip"]):
            with mock.patch.object(verdict, "analyse", side_effect=KeyError("x")):
                code, _, err = self.run_tool(["--unattended", "0"] + extra,
                                             answers=self.three_tests())
            self.assertEqual(code, 3)
            path = re.search(r"Saved to: (.*)", err).group(1)
            self.assertTrue(verdict.analyse(capture.load(path).data())["screens"])

    def test_unwritable_place_is_found_before_recording(self):
        with open(self.out, "w"):
            pass
        code, _, err = self.run_tool(["--unattended", "0"], answers=self.three_tests())
        self.assertEqual((code, len(self.commands_sent())), (2, 1))
        self.assertIn("--out", err)

    def test_analyse_gives_the_same_answer(self):
        for extra in ([], ["--zip"]):
            with self.subTest(extra=extra):
                for f in (self.log + ".count",):
                    if os.path.exists(f):
                        os.remove(f)
                _, live, _ = self.run_tool(["run"] + extra, "\n1\n\n3\n\n0\n",
                                           answers=self.three_tests())
                path = re.search(r"Saved to: (.*)", live).group(1)
                code, again, err = self.run_tool(["analyse", path])
                self.assertEqual(code, 0, err)
                start = live.index("HDR CHECK\n")
                self.assertIn(live[start:live.index("Saved to:")].strip(), again)

    def test_unattended(self):
        code, out, _ = self.run_tool(["--unattended", "0"], answers=self.answers(
            synth.surfaceflinger([synth.works(), synth.bottom()])))
        self.assertEqual(code, 0)
        self.assertIn("Top screen: HDR GETS THROUGH, as far", out)
        self.assertIn("already showing during the idle check", out)

    def test_device_problems(self):
        for devices, words in (("", "No handheld found"),
                               ("X unauthorized usb:1", "tap Allow"),
                               ("X offline", "not ready"),
                               ("X no permissions (udev); see [http://x]", "udev")):
            code, _, err = self.run_tool([], devices=devices)
            self.assertEqual(code, 2)
            self.assertIn(words, err)
        self.assertFalse(os.path.exists(self.out))

    def test_several_devices(self):
        two = "OTHER device model:Phone\n" + DEVICE
        code, out, _ = self.run_tool(["capture"], "2\n\n0\n", devices=two, answers=self.three_tests())
        self.assertEqual(code, 0)
        self.assertNotIn(synth.SERIAL, out)
        self.assertEqual({a[1] for a in self.commands_sent()[1:]}, {synth.SERIAL})
        for typed in ("9\n", "abc\n", ""):
            code, _, err = self.run_tool([], typed, devices=two)
            self.assertEqual(code, 2)
            self.assertIn("--device 1", err)

    def test_everything_denied_is_a_result(self):
        denied = {"out": "Permission Denial: can't dump from pid=1, uid=2000\n"}
        answers = {k: denied for k in self.answers("")}
        code, out, _ = self.run_tool(["--unattended", "0"], answers=answers)
        self.assertEqual(code, 0)
        self.assertIn("No screens could be read", out)
        self.assertIn("Android refused", self.saved_text())

    def test_disconnect_midway(self):
        answers = self.three_tests()
        answers["dumpsys SurfaceFlinger"] = {"err": "adb: device '%s' not found\n" % synth.SERIAL,
                                             "code": 1}
        code, out, _ = self.run_tool([], "\n1\n\n0\n", answers=answers)
        self.assertEqual(code, 1)
        self.assertIn("not complete", out)
        self.assertNotIn(synth.SERIAL, out + self.saved_text())

    def test_timeout(self):
        plan = os.path.join(self.tmp.name, "p.json")
        with open(plan, "w", encoding="utf-8") as f:
            json.dump({"log": self.log, "devices": "",
                       "answers": {"dumpsys display": {"sleep": 5}}}, f)
        with mock.patch.dict(os.environ, {"FAKE_ADB_PLAN": plan}):
            self.assertEqual(adb.Adb(FAKE, "x").shell("display", timeout=0.5).status, "timeout")

    def test_adb_missing(self):
        with mock.patch.object(adb.os.path, "isfile", return_value=False):
            for given in (None, "/nowhere"):
                with self.assertRaises(adb.AdbError):
                    adb.find_adb(given)

    def test_adb_is_never_taken_from_the_current_folder(self):
        env = {"PATH": r'.;;tools;\tools;C:tools;"C:\sdk pt";D:\pt', "LOCALAPPDATA": r"C:\U\L",
               "ANDROID_HOME": "sdk"}
        self.assertEqual(adb._candidates(True, env, r"C:\hdrcheck", r"C:\U"), [
            r"C:\sdk pt\adb.exe", r"D:\pt\adb.exe", r"C:\hdrcheck\platform-tools\adb.exe",
            r"C:\U\L\Android\Sdk\platform-tools\adb.exe",
            r"C:\U\Android\Sdk\platform-tools\adb.exe"])
        # The same on this computer, with real files.
        here, good = os.path.join(self.tmp.name, "cwd"), os.path.join(self.tmp.name, "good")
        for folder in (here, good):
            os.mkdir(folder)
            for name in ("adb", "adb.exe"):
                with open(os.path.join(folder, name), "w"):
                    pass
                os.chmod(os.path.join(folder, name), 0o755)
        before = os.getcwd()
        self.addCleanup(os.chdir, before)
        os.chdir(here)
        with mock.patch.dict(os.environ, {"PATH": os.pathsep.join([".", "", good])}):
            self.assertEqual(os.path.dirname(adb.find_adb()), good)
        os.chdir(before)

    def load_zip(self, files, mangle=None):
        path = os.path.join(self.tmp.name, "h.zip")
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            for name, body in files:
                z.writestr(name, body)
        if mangle:
            with open(path, "rb") as f:
                body = bytearray(f.read())
            mangle(body)
            with open(path, "wb") as f:
                f.write(body)
        return capture.load(path)

    def test_more_hostile_reports(self):
        fine = ("manifest.json", '{"rounds": [0]}')
        for rounds in ("[1e999]", "[%s]" % ("9" * 5000), "[NaN]", "[" * 100000, "{}", "7", "null"):
            with self.subTest(rounds=rounds[:9]):
                try:
                    self.load_zip([("manifest.json", '{"rounds": %s}' % rounds)])
                except capture.BadCapture:
                    pass
        nines = "9" * 5000
        cap = self.load_zip([fine, ("play1/surfaceflinger.txt", "* Layer 0x1 (other-app-%s)\n"
                                    "Display %s color modes:\n  - Output Layer 0x1(other-app-%s)\n"
                                    % (nines, nines, nines)),
                             ("play1/display.txt", "    mDisplayId=%s\n" % nines)])
        report.details(verdict.analyse(cap.data()))

        def spoil(body):
            at = body.index(b"idle/display.txt") + len("idle/display.txt")
            body[at:at + 4] = b"\xff\xff\xff\xff"
        with self.assertRaises(capture.BadCapture):
            self.load_zip([fine, ("idle/display.txt", "a" * 3000)], spoil)
        # A small zip that unpacks to far more.
        big = "x" * (capture.MAX_FILE - 1)
        with self.assertRaises(capture.BadCapture):
            self.load_zip([fine] + [("play%d/surfaceflinger.txt" % i, big) for i in range(1, 7)])
        with self.assertRaises(capture.BadCapture):
            self.load_zip([fine, ("idle/display.txt", big + "xx")])
        # Files this tool never writes are not even read.
        with mock.patch.object(capture, "_take", wraps=capture._take) as take:
            cap = self.load_zip([fine, ("idle/x.txt", big), ("../../idle/display.txt", "hi"),
                                 ("a/../idle/display.txt", "hi"), ("../idle/media.txt", "hi")])
        self.assertEqual(take.call_count, 1)
        self.assertFalse([k for k in cap.texts if not k[1].startswith("prop:")])

    @unittest.skipUnless(hasattr(os, "mkfifo"), "needs named pipes")
    def test_folder_with_a_pipe_or_link(self):
        folder = os.path.join(self.tmp.name, "f")
        os.makedirs(os.path.join(folder, "idle"))
        os.mkfifo(os.path.join(folder, "idle", "display.txt"))
        os.symlink("/etc/passwd", os.path.join(folder, "idle", "media.txt"))
        with open(os.path.join(folder, "manifest.json"), "w") as f:
            f.write("{}")
        self.assertEqual(capture.load(folder).texts, {})
        with self.assertRaises(capture.BadCapture):
            capture.load(os.path.join(folder, "idle", "display.txt"))

    def test_hostile_saved_reports(self):
        good = {"rounds": [0], "statuses": {"x": "y"}, "properties": {"ro.soc.model": 5}}
        cases = {"no manifest": {}, "bad json": {"manifest.json": "{"},
                 "wrong shape": {"manifest.json": "[1]"},
                 "wrong rounds": {"manifest.json": '{"rounds": ["x"]}'}}
        for name, files in cases.items():
            path = os.path.join(self.tmp.name, name + ".zip")
            with zipfile.ZipFile(path, "w") as z:
                z.writestr("other.txt", "x")
                for n, t in files.items():
                    z.writestr(n, t)
            with self.assertRaises(capture.BadCapture, msg=name):
                capture.load(path)
        path = os.path.join(self.tmp.name, "raw.zip")
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("a/manifest.json", json.dumps(good))
            z.writestr("a/play1/surfaceflinger.txt", synth.surfaceflinger([synth.works()]))
            z.writestr("a/play1/surfaceflinger-2.txt", synth.surfaceflinger([synth.works()]))
        cap = capture.load(path)
        text = report.details(verdict.analyse(cap.data()))
        self.assertIn("gets through", text)
        for secret in synth.PLANTED:
            self.assertNotIn(secret.lower(), text.lower())
        with self.assertRaises(capture.BadCapture):
            capture.load(os.path.join(self.tmp.name, "missing"))

    def test_isolated_python_works(self):
        done = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "hdrcheck.py"), "--help"],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=self.tmp.name)
        self.assertEqual(done.returncode, 0, done.stderr)


class Wording(unittest.TestCase):
    def analyse(self, screens, **props):
        texts = {("play1", "surfaceflinger", 1): clean("surfaceflinger",
                                                       synth.surfaceflinger(screens)),
                 ("play1", "display", 1): clean("display", synth.display(synth.THOR))}
        texts[("play1", "surfaceflinger", 2)] = texts[("play1", "surfaceflinger", 1)]
        for k, v in dict(synth.PROPS, **props).items():
            texts[("idle", "prop:" + k, 1)] = v
        return verdict.analyse({"texts": texts, "statuses": {},
                                "rounds": [("play1", capture.LABELS[0])]})

    def test_every_report_is_ascii_and_makes_no_light_claim(self):
        for make in (synth.works, synth.gpu, synth.rotator_8bit, synth.inline_unclear,
                     synth.sdr_mode, synth.prerotated, synth.screen):
            found = self.analyse([make(), synth.bottom()])
            text = report.summary(found) + report.details(found)
            text.encode("ascii")
            self.assertIn("compare the paths in HDR Lab", " ".join(text.split()))
            self.assertIn("can't prove", " ".join(text.split()))
            self.assertNotRegex(text.lower(), r"confirmed|brightness module|magisk")

    def test_frame_timing_is_a_fact_and_changes_no_verdict(self):
        seen = set()
        for value, words in (("1", "normal low-delay method"), ("true", "normal low-delay method"),
                             ("0", "will use its fallback"), ("", "will use its fallback"),
                             ("(hidden)", "not recorded")):
            found = self.analyse([synth.works(), synth.bottom()],
                                 **{"service.sf.present_timestamp": value})
            self.assertIn(words, " ".join(report.details(found).split()), value)
            seen.add(report.summary(found))
        self.assertEqual(len(seen), 1)
        self.assertEqual(clean("prop:service.sf.present_timestamp", "Anna"), "(hidden)\n")

    def advice(self, *rounds, early=()):
        """Next step for the top screen after (label number, screen) rounds.

        Rounds in `early` show HDR only in the last snapshot, as if Enter came too soon.
        """
        texts = {("play1", "display", 1): clean("display", synth.display(synth.THOR))}
        for i, (_, s) in enumerate(rounds, 1):
            for n in (1, 2, 3):
                empty = i in early and n < 3
                texts[("play%d" % i, "surfaceflinger", n)] = clean(
                    "surfaceflinger", synth.surfaceflinger([synth.screen() if empty else s]))
        found = verdict.analyse({"texts": texts, "statuses": {}, "rounds": [
            ("play%d" % i, capture.LABELS[n - 1]) for i, (n, _) in enumerate(rounds, 1)]})
        return report.next_step(found["screens"][0]), " ".join(report.summary(found).split())

    def test_advice_does_not_loop(self):
        flat_c = synth.screen(layers=[synth.hdr_layer(route="CLIENT", transform=0)])
        sdr_c = synth.screen(layers=[synth.hdr_layer(transform=0, after=None)])
        self.assertIn("Try the pre-rotated test", self.advice((1, synth.gpu()))[0])
        self.assertIn("Run the pre-rotated test", self.advice((1, synth.sdr_mode()))[0])
        for c in (flat_c, sdr_c):
            for rounds in (((3, c),), ((1, synth.gpu()), (3, c)), ((1, synth.sdr_mode()), (3, c))):
                self.assertIn("was lost too", self.advice(*rounds)[0])
        self.assertIn("Only pre-rotated", self.advice((1, synth.gpu()), (3, synth.prerotated()))[0])
        self.assertIn("Record the pre-rotated", self.advice((1, synth.inline_unclear()))[0])
        both = self.advice((1, synth.inline_unclear()), (3, flat_c))[0]
        self.assertNotIn("Record the pre-rotated", both)

    def test_enter_pressed_too_early(self):
        step, text = self.advice((1, synth.gpu()), early=(1,))
        self.assertIn("already showing", step)
        self.assertIn("CAN'T TELL", text)
        self.assertNotIn("patched Moonlight", text)

    def test_label_and_video_size_disagree(self):
        def sized(*crop):
            return synth.screen(layers=[synth.hdr_layer(crop=crop)], mode="HDR")
        for n, crop, fits in ((1, (1920, 1080), True), (1, (1920, 1088), True),
                              (2, (3840, 2160), True), (2, (3840, 2176), True),
                              (2, (1920, 1080), False), (1, (3840, 2160), False),
                              (5, (3840, 2160), True), (4, (1920, 1080), True)):
            step, text = self.advice((n, sized(*crop)))
            self.assertEqual("Check: you picked" in text, not fits, (n, crop))
            self.assertEqual("Repeat the test marked" in step, not fits)

    def test_label_and_direction_disagree(self):
        for n, s in ((3, synth.works()), (1, synth.prerotated()), (4, synth.prerotated())):
            step, text = self.advice((n, s))
            self.assertIn("Check: you picked", text)
            self.assertIn("Repeat the test marked", step)
        for n, s in ((3, synth.prerotated()), (4, synth.works()), (5, synth.prerotated())):
            self.assertNotIn("Check: you picked", self.advice((n, s))[1])

    def test_bright_enough_advice(self):
        text = " ".join(report.summary(self.analyse([synth.works(), synth.bottom()])).split())
        self.assertIn("raise the brightness slider", text)

    def test_lite_and_unknown_chip_warnings(self):
        lite = self.analyse([synth.works()], **{"ro.soc.model": "SM8250", "ro.board.platform": "kona",
                                                "ro.product.device": "kona"})
        self.assertIn("don't carry over", " ".join(report.summary(lite).split()))
        other = self.analyse([synth.works()], **{"ro.soc.model": "X", "ro.board.platform": "x",
                                                 "ro.product.device": "x"})
        self.assertIn("could not confirm", report.summary(other))

    def test_fixture_files_match_the_generator_and_are_labelled(self):
        for name, make in synth.SAMPLES.items():
            with open(os.path.join(HERE, "fixtures", name), encoding="utf-8") as f:
                text = f.read()
            self.assertEqual(text, make(), name + ": run tests/synth.py to refresh")
            self.assertTrue(text.startswith("SYNTHETIC"))


if __name__ == "__main__":
    unittest.main()
