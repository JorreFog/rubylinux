"""Records a capture, and loads a saved one."""

import json
import lzma
import os
import re
import struct
import time
import zipfile
import zlib

from . import VERSION
from .adb import PROPS, SHELL_COMMANDS
from .redact import Redactor

# The user picks a number, so no typed text is ever stored.
# The first four are HDR Lab's paths A to D. Its HDR check page and the main README give
# these numbers and words, so change all three together. Saved reports hold the position.
LABELS = (
    "HDR Lab, ordinary landscape at 1080p",
    "HDR Lab, ordinary landscape at 4K",
    "HDR Lab, pre-rotated",
    "HDR Lab, HDR10 turned by Android",
    "Moonlight or Artemis stream",
    "HDR video in another app",
    "Something else",
)
PATHS = "ABCD"
PREROTATED = LABELS[2]
VIDEO_WIDTH = {LABELS[0]: 1920, LABELS[1]: 3840}
TURNED = (LABELS[0], LABELS[1], LABELS[3])  # Android has to turn these
IDLE_KEYS = tuple("prop:" + p for p in PROPS) + (
    "display", "surfaceflinger", "disabled-hdr", "thermal", "media", "vendor-display-files",
    "vendor-displayconfig-files", "product-displayconfig-files")
PLAY_KEYS = ("display", "disabled-hdr", "thermal")
SNAPSHOTS = 3
MAX_ROUNDS = 12
# Limits for saved reports, which may come from a stranger. Real ones are far smaller.
MAX_FILE = 8 * 1024 * 1024
MAX_TOTAL = 32 * 1024 * 1024
MAX_ZIP = 16 * 1024 * 1024
MAX_MANIFEST = 256 * 1024
_FILE = re.compile(r"(idle|play\d{1,2})/([\w.-]{1,80})\.txt", re.ASCII)

STATUSES = ("ok", "empty", "denied", "missing", "partial", "error", "timeout", "disconnected")


class Capture:
    """Holds only redacted text. Raw output is dropped as soon as it is cleaned."""

    def __init__(self, adb):
        self.adb = adb
        self.redactor = Redactor([adb.serial] if adb else [])
        self.texts = {}
        self.statuses = {}
        self.rounds = []
        self.when = time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime())
        self.lost = False

    def _record(self, phase, key, n=1):
        if self.lost:
            return
        result = self.adb.shell(key)
        self.texts[(phase, key, n)] = self.redactor.clean(key, result.text) if result.text else ""
        name = "%s/%s%s" % (phase, key, "" if n == 1 else " snapshot %d" % n)
        self.statuses[name] = result.status
        self.lost = result.status == "disconnected"

    def idle(self):
        for key in IDLE_KEYS:
            self._record("idle", key)

    def playing(self, label_index, pause=1.5):
        phase = "play%d" % (len(self.rounds) + 1)
        self.rounds.append((phase, LABELS[label_index]))
        for n in range(1, SNAPSHOTS + 1):
            if n > 1 and not self.lost:
                time.sleep(pause)
            self._record(phase, "surfaceflinger", n)
        for key in PLAY_KEYS:
            self._record(phase, key)

    def data(self):
        return {"texts": self.texts, "statuses": self.statuses, "rounds": self.rounds}

    def files(self):
        """name -> text. Everything that will be written."""
        out = {}
        props = {}
        for (phase, key, n), text in sorted(self.texts.items()):
            if key.startswith("prop:"):
                props[key[5:]] = text.strip()
            elif text:
                out["%s/%s%s.txt" % (phase, key, "" if n == 1 else "-%d" % n)] = text
        manifest = {"tool": "hdrcheck", "version": VERSION, "captured": self.when,
                    "rounds": [LABELS.index(label) for _, label in self.rounds],
                    "statuses": self.statuses, "properties": props}
        out["manifest.json"] = json.dumps(manifest, indent=1, sort_keys=True) + "\n"
        return out


def save(files, folder, model, as_zip):
    """Write a new report. An existing one is never overwritten."""
    slug = re.sub(r"[^A-Za-z0-9]+", "-", model or "handheld").strip("-")[:30] or "handheld"
    base = "hdrcheck-%s-%s" % (slug, time.strftime("%Y%m%d-%H%M%S"))
    os.makedirs(folder, exist_ok=True)
    for extra in [""] + ["-%d" % i for i in range(2, 50)]:
        path = os.path.join(folder, base + extra + (".zip" if as_zip else ""))
        if not os.path.exists(path):
            break
    if as_zip:
        with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as z:
            for name, text in sorted(files.items()):
                z.writestr("%s/%s" % (base, name), text)
        return path
    os.mkdir(path)
    for name, text in sorted(files.items()):
        target = os.path.join(path, *name.split("/"))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    return path


def add_report(path, text):
    """Put report.txt in a folder or zip that save() has just made."""
    if os.path.isdir(path):
        with open(os.path.join(path, "report.txt"), "x", encoding="utf-8", newline="\n") as f:
            f.write(text)
    else:
        with zipfile.ZipFile(path, "a", zipfile.ZIP_DEFLATED) as z:
            z.writestr("%s/report.txt" % os.path.basename(path)[:-len(".zip")], text)


class BadCapture(Exception):
    pass


def _wanted(name):
    """Is this one of the files that this tool writes?"""
    if name == "manifest.json":
        return True
    m = _FILE.fullmatch(name)
    return bool(m) and re.sub(r"^(surfaceflinger)-[2-9]$", r"\1", m.group(2)) in SHELL_COMMANDS


def _take(f, total):
    body = f.read(MAX_FILE + 1)
    if len(body) > MAX_FILE or total + len(body) > MAX_TOTAL:
        raise BadCapture("That report is far larger than any this tool makes, so I stopped.")
    return body


def _read_folder(path):
    raw, total = {}, 0
    for folder in [""] + ["idle"] + ["play%d" % i for i in range(1, MAX_ROUNDS + 1)]:
        base = os.path.join(path, folder) if folder else path
        if folder and (os.path.islink(base) or not os.path.isdir(base)):
            continue
        for name in sorted(os.listdir(base)):
            full = os.path.join(base, name)
            rel = "%s/%s" % (folder, name) if folder else name
            # A link or a pipe could point anywhere or never end.
            if _wanted(rel) and os.path.isfile(full) and not os.path.islink(full):
                with open(full, "rb") as f:
                    raw[rel] = _take(f, total)
                total += len(raw[rel])
    return raw


def _read_zip(path):
    if os.path.getsize(path) > MAX_ZIP:
        raise BadCapture("That zip is far larger than any this tool makes, so I stopped.")
    raw, total = {}, 0
    with zipfile.ZipFile(path) as z:
        for info in z.infolist():
            # save() puts everything in one folder. Nothing is unpacked to disk, and any
            # other name, such as one with "..", is skipped without being read.
            name = info.filename.replace("\\", "/")
            if len(name) > 200:
                continue
            m = re.fullmatch(r"(?:(?!\.\.?/)[^/]{1,100}/)?((?:idle|play\d{1,2})/[^/]{1,80}"
                             r"|manifest\.json)", name)
            if m and _wanted(m.group(1)) and m.group(1) not in raw:
                if info.file_size > MAX_FILE:
                    raise BadCapture("That report is far larger than any this tool makes, so I"
                                     " stopped.")
                with z.open(info) as f:
                    raw[m.group(1)] = _take(f, total)
                total += len(raw[m.group(1)])
    return raw


# Everything the standard library raises on a damaged zip or hostile JSON.
_DAMAGE = (zipfile.BadZipFile, zlib.error, lzma.LZMAError, struct.error, EOFError, OSError,
           ValueError, TypeError, AttributeError, ArithmeticError, RuntimeError, MemoryError)


def load(path):
    """Read a saved capture as untrusted data. It is redacted again before use."""
    try:
        if os.path.isdir(path):
            raw = _read_folder(path)
        elif os.path.isfile(path) and zipfile.is_zipfile(path):
            raw = _read_zip(path)
        else:
            raise BadCapture("Give me a report folder or zip made by this tool.")
    except _DAMAGE:
        raise BadCapture("That report is damaged or can't be read.")
    raw = {name: body.decode("utf-8", "replace") for name, body in raw.items()}
    try:
        text = raw.pop("manifest.json", "")
        manifest = json.loads(text if len(text) <= MAX_MANIFEST else "")
        picks = [int(i) for i in manifest.get("rounds", [])][:MAX_ROUNDS]
        statuses = {str(k): str(v) for k, v in dict(manifest.get("statuses", {})).items()}
        props = dict(manifest.get("properties", {}))
        when = str(manifest.get("captured", ""))
    except _DAMAGE:  # includes RecursionError
        raise BadCapture("The report's manifest.json is missing or damaged.")
    cap = Capture(None)
    cap.when = when if re.fullmatch(r"[\d: -]{10,20}UTC", when) else ""
    cap.rounds = [("play%d" % (i + 1), LABELS[p] if 0 <= p < len(LABELS) else LABELS[-1])
                  for i, p in enumerate(picks)]
    for name, status in statuses.items():
        m = re.fullmatch(r"(?:idle|play\d{1,2})/([\w.:-]{1,80})(?: snapshot \d)?", name, re.ASCII)
        if m and m.group(1) in SHELL_COMMANDS and status in STATUSES:
            cap.statuses[name] = status
    for prop in PROPS:
        if isinstance(props.get(prop), str):
            cap.texts[("idle", "prop:" + prop, 1)] = cap.redactor.clean("prop:" + prop, props[prop])
    for name, text in sorted(raw.items()):
        m = _FILE.fullmatch(name)
        key, n = m.group(2), 1
        extra = re.fullmatch(r"(surfaceflinger)-(\d)", key)
        if extra:
            key, n = extra.group(1), int(extra.group(2))
        if key in SHELL_COMMANDS:
            cap.texts[(m.group(1), key, n)] = cap.redactor.clean(key, text)
    return cap
