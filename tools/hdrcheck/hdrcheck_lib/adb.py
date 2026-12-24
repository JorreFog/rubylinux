"""The only module that starts another program, and only from fixed lists.

Callers name a command by its key in SHELL_COMMANDS. They cannot supply
arguments, so nothing typed by the user, read from a file or reported by the
device can ever become part of a command that runs on the device.
"""

import ntpath
import os
import posixpath
import re
import subprocess
from collections import namedtuple

# Only these properties are read, one at a time. The full list is never read,
# because it contains serial numbers and network details.
PROPS = (
    "ro.product.manufacturer",
    "ro.product.model",
    "ro.product.device",
    "ro.board.platform",
    "ro.soc.model",
    "ro.build.version.release",
    "ro.build.version.sdk",
    "ro.build.version.security_patch",
    "ro.build.display.id",
    "ro.boot.flash.locked",
    "ro.boot.verifiedbootstate",
    "ro.boot.vbmeta.device_state",
    "ro.boot.slot_suffix",
    "ro.boot.dtbo_idx",
    "ro.surface_flinger.has_HDR_display",
    "ro.surface_flinger.has_wide_color_display",
    "ro.surface_flinger.use_color_management",
    "ro.surface_flinger.primary_display_orientation",
    "persist.sys.sf.color_mode",
    "persist.sys.sf.native_mode",
    "vendor.display.enable_hdr10_gpu_target",
    "vendor.display.hwc_disable_hdr",
    "service.sf.present_timestamp",
)

# key -> arguments given to "adb shell". Every one only reads state.
#
# Never add these: "dumpsys SurfaceFlinger --latency-clear" and "--timestats"
# (they change SurfaceFlinger's counters), "cmd display set-*", "settings put",
# "setprop", "wm", or anything that writes a file on the device.
SHELL_COMMANDS = {
    "surfaceflinger": ("dumpsys", "SurfaceFlinger"),
    "display": ("dumpsys", "display"),
    "disabled-hdr": ("cmd", "display", "get-user-disabled-hdr-types"),
    "thermal": ("dumpsys", "thermalservice"),
    "media": ("dumpsys", "media.player"),
    "vendor-display-files": ("ls", "/vendor/etc/display"),
    "vendor-displayconfig-files": ("ls", "/vendor/etc/displayconfig"),
    "product-displayconfig-files": ("ls", "/product/etc/displayconfig"),
}
SHELL_COMMANDS.update({"prop:" + p: ("getprop", p) for p in PROPS})

# Commands that adb itself answers on the computer.
HOST_COMMANDS = {"devices": ("devices", "-l")}

TIMEOUTS = {"surfaceflinger": 40, "display": 30, "media": 30}
DEFAULT_TIMEOUT = 15
MAX_OUTPUT = 32 * 1024 * 1024

Result = namedtuple("Result", "status text")
Device = namedtuple("Device", "serial state model")


class AdbError(Exception):
    """A problem the user can fix. The message is written for them."""


def _candidates(windows, env, here, home):
    """Full paths where adb may be, best first.

    shutil.which() is not used, because on Windows it looks in the current folder
    before PATH, so a downloaded folder with its own adb.exe could get it started.
    Relative PATH entries are skipped for the same reason. The platform-tools folder
    beside this tool is included because the README tells people to put it there.
    """
    paths = ntpath if windows else posixpath
    folders = [p.strip().strip('"') for p in env.get("PATH", "").split(";" if windows else ":")]
    folders.append(paths.join(here, "platform-tools"))
    for var in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        if env.get(var):
            folders.append(paths.join(env[var], "platform-tools"))
    if env.get("LOCALAPPDATA"):
        folders.append(paths.join(env["LOCALAPPDATA"], "Android", "Sdk", "platform-tools"))
    folders.append(paths.join(home, "Android", "Sdk", "platform-tools"))
    exe = "adb.exe" if windows else "adb"
    # "\\tools" is absolute to some Python versions but depends on the current drive.
    return [paths.join(f, exe) for f in folders
            if paths.isabs(f) and (not windows or paths.splitdrive(f)[0])]


def find_adb(explicit=None):
    windows = os.name == "nt"
    if explicit:
        path = os.path.abspath(os.path.expanduser(explicit))
        if os.path.isdir(path):
            path = os.path.join(path, "adb.exe" if windows else "adb")
        if os.path.isfile(path):
            return path
        raise AdbError("There is no adb program at the place given with --adb.")
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    for path in _candidates(windows, os.environ, here, os.path.expanduser("~")):
        if os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    raise AdbError(
        "I can't find adb, the tool that talks to the handheld.\n"
        "Download 'SDK Platform-Tools' from\n"
        "  https://developer.android.com/tools/releases/platform-tools\n"
        "unzip it, then run this again with --adb and the path of the unzipped folder.")


def _clean(raw):
    text = raw[:MAX_OUTPUT].decode("utf-8", "replace")
    return text.replace("\r\n", "\n").replace("\r", "\n").replace("\0", "")


def classify_output(code, out, err):
    """Turn a finished command into a status. A refusal is a result, not a crash."""
    both = "\n".join(out.splitlines()[:5]) + "\n" + err
    if re.search(r"device (unauthorized|offline)|device '.*' not found|no devices/emulators"
                 r"|device not found|error: closed|protocol fault|connection reset", err, re.I):
        return "disconnected"
    # SurfaceFlinger.cpp doDump(), MediaPlayerService.cpp dump() and Android's
    # DumpUtils.checkDumpPermission() all begin with "Permission Denial".
    if re.search(r"Permission Denial|SecurityException|Permission denied", both, re.I):
        return "denied"
    if re.search(r"Can't find service|inaccessible or not found|No such file|not found"
                 r"|Unknown command", both, re.I):
        return "missing"
    if re.search(r"DUMP TIMEOUT|Dumping without lock after timeout", out):
        return "partial"
    if code != 0:
        return "error"
    return "ok" if out.strip() else "empty"


class Adb:
    """Runs allowlisted commands on one device."""

    def __init__(self, program, serial=None):
        # A list lets the tests put an interpreter in front of a fake adb.
        self.program = [program] if isinstance(program, str) else list(program)
        self.serial = serial

    def _run(self, args, timeout):
        try:
            done = subprocess.run(self.program + list(args), stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  timeout=timeout, shell=False, check=False)
        except subprocess.TimeoutExpired:
            return None, "", ""
        except OSError as exc:
            raise AdbError("adb is there but would not start (%s)." % type(exc).__name__)
        return done.returncode, _clean(done.stdout), _clean(done.stderr)

    def shell(self, key, timeout=None):
        """Run one allowlisted command by key. Unknown keys raise KeyError."""
        args = SHELL_COMMANDS[key]
        if not self.serial:
            raise AdbError("No handheld has been chosen yet.")
        limit = timeout or TIMEOUTS.get(key, DEFAULT_TIMEOUT)
        code, out, err = self._run(("-s", self.serial, "shell") + args, limit)
        if code is None:
            return Result("timeout", "")
        status = classify_output(code, out, err)
        return Result(status, out if status in ("ok", "partial") else "")

    def devices(self, timeout=30):
        code, out, _ = self._run(HOST_COMMANDS["devices"], timeout)
        if code is None:
            raise AdbError("adb did not answer. Unplug the handheld, plug it in and try again.")
        if code != 0:
            raise AdbError("adb could not list devices. Close other programs that use adb"
                           " and try again.")
        return parse_devices(out)


def parse_devices(text):
    """Parse "adb devices -l". Serials stay in memory and are never saved."""
    found = []
    for line in text.splitlines():
        m = re.match(r"(\S+)\s+(device|unauthorized|offline|no permissions|authorizing"
                     r"|connecting|recovery|sideload|bootloader|rescue|host)\b(.*)$", line)
        if not m:
            continue
        model = re.search(r"\bmodel:([\w.-]{1,40})", m.group(3))
        found.append(Device(m.group(1), m.group(2), model.group(1) if model else ""))
    return found


def choose_device(devices, ask):
    """Return one usable Device. `ask(names)` returns an index when there are several."""
    ready = [d for d in devices if d.state == "device"]
    if len(ready) == 1:
        return ready[0]
    if ready:
        names = ["%d: %s" % (i + 1, (d.model or "unnamed device").replace("_", " "))
                 for i, d in enumerate(ready)]
        index = ask(names)
        if index is None or not 0 <= index < len(ready):
            raise AdbError("No handheld was chosen. Plug in only one, or use --device 1,"
                           " --device 2 and so on:\n  " + "\n  ".join(names))
        return ready[index]
    states = {d.state for d in devices}
    if states & {"unauthorized", "authorizing"}:
        raise AdbError(
            "The handheld is connected but has not said yes to this computer.\n"
            "Look at its screen, tick 'Always allow' and tap Allow. If nothing shows,\n"
            "unplug it and plug it in again. Then run this again.")
    if "no permissions" in states:
        raise AdbError(
            "This computer is not allowed to use the USB device. On Linux, install your\n"
            "distribution's Android udev rules, then unplug the handheld and plug it in again.")
    if devices:
        raise AdbError("The handheld is connected but not ready (%s). Unplug it, wake it up"
                       " and plug it in again." % ", ".join(sorted(states)))
    raise AdbError(
        "No handheld found. Check that:\n"
        "  1. USB debugging is on (Settings > System > Developer options)\n"
        "  2. the cable carries data, not only power\n"
        "  3. the handheld is awake and unlocked")
