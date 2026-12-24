#!/usr/bin/env python3
"""HDR check: finds where HDR stops on an AYN Odin 2 Portal or Thor.

Runs on your PC and only reads from the handheld. See README.md.
"""

import argparse
import os
import sys
import time

if sys.version_info < (3, 9):
    sys.exit("hdrcheck needs Python 3.9 or newer.")

# "python3 -I" leaves out the script's own folder, so add exactly that one.
sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))

from hdrcheck_lib import adb as adblib            # noqa: E402
from hdrcheck_lib import capture as caplib        # noqa: E402
from hdrcheck_lib import report, verdict          # noqa: E402


def ask(prompt):
    """Return the answer, or None if there is nobody to answer."""
    try:
        return input(prompt).strip()
    except EOFError:
        print()
        return None


def ask_device(names):
    print("More than one device is connected:")
    for name in names:
        print("  " + name)
    answer = ask("Which one? Type its number: ")
    return int(answer) - 1 if answer and answer.isdecimal() else None


def ask_label():
    print("\nWhat will you show?")
    for i, label in enumerate(caplib.LABELS, 1):
        path = "  (path %s)" % caplib.PATHS[i - 1] if i <= len(caplib.PATHS) else ""
        print("  %d. %s%s" % (i, label, path))
    print("  0. Finish and show the result")
    while True:
        answer = ask("Type a number and press Enter: ")
        if answer is None or answer == "0":
            return None
        if answer.isdecimal() and 1 <= int(answer) <= len(caplib.LABELS):
            return int(answer) - 1
        print("Please type a number from the list.")


def do_capture(args):
    program = adblib.find_adb(args.adb)
    print("Using adb at: %s" % program)  # shown only, never saved: it can hold a user name
    adb = adblib.Adb(program)
    picker = (lambda names: args.device - 1) if args.device else ask_device
    if args.unattended is not None and not args.device:
        picker = (lambda names: None)
    adb.serial = adblib.choose_device(adb.devices(), picker).serial
    try:
        os.makedirs(args.out, exist_ok=True)
        if not os.access(args.out, os.W_OK):
            raise OSError
    except OSError:
        raise caplib.BadCapture("I can't save in that folder. Pick another one with --out.")
    cap = caplib.Capture(adb)

    print("Connected. This only reads information. Nothing on the handheld is changed.\n")
    if args.unattended is None:
        print("Step 1: on the handheld, set the screen timeout to 1 minute or more (Settings >"
              " Display).\nThen go to its home screen. Don't play anything yet.")
        ask("Press Enter here when ready. ")
    print("Reading (this can take a minute)...")
    cap.idle()

    if args.unattended is not None:
        print("Start HDR on the handheld now. Reading again in %d seconds." % args.unattended)
        time.sleep(args.unattended)
        cap.playing(len(caplib.LABELS) - 1)
    else:
        print("\nStep 2: show something in HDR. HDR Lab is best, because you can compare its paths.")
        print("In HDR Lab, open 'HDR check' and use the buttons under 'Hold for HDR check'. They"
              " keep the\npicture up for 60 seconds. Other cards vanish after 8 seconds, which is"
              " too short.")
        print("Test each path, and each screen on a Thor, one at a time.")
        while not cap.lost and len(cap.rounds) < caplib.MAX_ROUNDS:
            label = ask_label()
            if label is None:
                break
            print("You picked %d: %s." % (label + 1, caplib.LABELS[label]))
            print("Start it on the handheld, full screen, and leave it showing.")
            if ask("Press Enter here straight after the HDR picture appears. ") is None:
                break
            print("Reading. Leave the picture showing until this says Done (10 to 20 seconds)...")
            time.sleep(args.settle)
            cap.playing(label)
            print("Done.")
            if label < len(caplib.PATHS):
                print("Press B on the handheld to leave the picture before you hold the next path.")
    if cap.lost:
        print("\nThe handheld was disconnected, so this report is not complete.")
    elif not cap.rounds:
        print("\nNo HDR test was recorded. The report covers the settings only.")
    return cap


def make_report(cap):
    found = verdict.analyse(cap.data())
    return found, report.summary(found), report.details(found, cap.when)


def main(argv=None):
    parser = argparse.ArgumentParser(
        prog="hdrcheck.py", description="Find where HDR stops on an AYN Odin 2 Portal or Thor."
        " It only reads from the handheld.")
    parser.add_argument("action", nargs="?", choices=("run", "capture", "analyse"), default="run",
                        help="run: record and explain (default). capture: only record."
                        " analyse: explain a saved report")
    parser.add_argument("saved", nargs="?", help="report folder or zip, for analyse")
    parser.add_argument("--adb", help="path to adb or to the platform-tools folder")
    parser.add_argument("--device", type=int, metavar="N", help="use the Nth connected device")
    parser.add_argument("--out", default=".", help="where to put the report (default: here)")
    parser.add_argument("--zip", action="store_true", help="save one zip instead of a folder")
    parser.add_argument("--unattended", type=int, metavar="SECONDS",
                        help="ask nothing; wait this long between the idle and HDR readings")
    parser.add_argument("--settle", type=float, default=3, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(errors="replace")

    try:
        if args.action == "analyse":
            if not args.saved:
                parser.error("analyse needs the report folder or zip")
            _, short, full = make_report(caplib.load(args.saved))
            print(short + full)
            return 0
        if args.saved:
            parser.error("only analyse takes a saved report")
        cap = do_capture(args)
        # Save first, so that a problem while explaining can't lose the recording.
        model = cap.texts.get(("idle", "prop:ro.product.model", 1), "")
        path = caplib.save(cap.files(), args.out, model, args.zip)
        try:
            _, short, full = make_report(cap)
            caplib.add_report(path, short + full)
        except Exception as problem:  # a bug here must not look like a lost recording
            print("\nThe recording is saved, but I could not explain it (%s).\nSaved to: %s\n"
                  "Please share it." % (type(problem).__name__, path), file=sys.stderr)
            return 3
        if args.action == "run":
            print("\n" + short)
        print("Saved to: %s" % path)
        if not args.zip:
            print("The file to share is report.txt in that folder.")
        return 1 if cap.lost else 0
    except (adblib.AdbError, caplib.BadCapture) as problem:
        print("\n%s" % problem, file=sys.stderr)
        return 2
    except OSError as problem:
        print("\nI could not read or save a file (%s)." % type(problem).__name__, file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("\nStopped. Nothing was saved.", file=sys.stderr)
        return 130


if __name__ == "__main__":
    sys.exit(main())
