"""Stands in for adb. Behaviour comes from a JSON file named by FAKE_ADB_PLAN."""

import json
import os
import sys
import time

plan = json.load(open(os.environ["FAKE_ADB_PLAN"], encoding="utf-8"))
args = sys.argv[1:]
with open(plan["log"], "a", encoding="utf-8") as log:
    log.write(json.dumps(args) + "\n")

if args == ["devices", "-l"]:
    sys.stdout.write("List of devices attached\n" + plan["devices"] + "\n")
    sys.exit(0)
if args[:1] != ["-s"] or args[2] != "shell":
    sys.exit("fake adb: unexpected arguments")
command = " ".join(args[3:])
count_file = plan["log"] + ".count"
count = 0
if command == "dumpsys SurfaceFlinger":
    if os.path.exists(count_file):
        count = int(open(count_file).read())
    open(count_file, "w").write(str(count + 1))
answer = plan["answers"].get(command, {"out": ""})
if isinstance(answer, list):
    answer = answer[min(count, len(answer) - 1)]
time.sleep(answer.get("sleep", 0))
text = answer.get("out", "")
if plan.get("crlf"):
    text = text.replace("\n", "\r\n")
sys.stdout.buffer.write(text.encode("utf-8"))
sys.stderr.write(answer.get("err", ""))
sys.exit(answer.get("code", 0))
