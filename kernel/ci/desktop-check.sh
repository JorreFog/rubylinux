#!/bin/bash
# In the guest: is what a real compositor shows what the consumer gets?
#
#   desktop-check.sh sway|weston|kwin VDISPLAY [mode]
#
# Shows a picture on the display, saves a frame through the crate's example and
# compares every pixel; then moves a uinput mouse and expects its movements in the
# cursor plane while the picture stays free of the pointer.
here=$(cd "$(dirname "$0")" && pwd)
vdisplay=$2 mode=${3:-1280x720@60}
size=${mode%@*}
check=$here/desktop-check.py
python3 "$check" image /tmp/test.png "${size%x*}" "${size#*x}"
export WESTON_IMAGE=/tmp/test.png
. "$here/compositor.sh" "$1" || exit 1

"$vdisplay" "$mode" --cursor --seconds "${CHECK_SECONDS:-45}" --ppm /tmp/shot.ppm > /tmp/vdisplay.log 2>&1 &
consumer=$!
sleep "${CHECK_START:-15}"
if [ "$1" != weston ]; then swaybg -m fill -i /tmp/test.png > /tmp/swaybg.log 2>&1 & fi
sleep 3
python3 "$check" mouse 10
wait $consumer
grep -E '^(first frame|[0-9]+ frames|Stats|Error)' /tmp/vdisplay.log | cut -c1-420
moves=$(grep -c 'visible: true' /tmp/vdisplay.log)
echo "$moves cursor updates seen by the consumer"
grep -A25 'visible: true' /tmp/vdisplay.log | tail -26 | grep -E 'width|height|hot|x:|y:' | tr -d '\n '
echo
python3 "$check" compare /tmp/shot.ppm "${CHECK_TOLERANCE:-0}"
status=$?
kill $compositor
wait $compositor 2>/dev/null
exit $status
