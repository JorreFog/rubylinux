#!/bin/sh
# Builds the library for this machine and runs the tests on Mesa's software Vulkan driver.
#   tests/run.sh [build directory]
# LAVAPIPE_ICD: driver manifest (default /opt/lavapipe/lvp_icd.json, else the system's lavapipe).
# HP_VALIDATION=1: also check every Vulkan call with the Khronos validation layer. README.md says how to get it.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
build=${1:-$here/build-host}
: "${ANDROID_HOME:?set ANDROID_HOME: Vulkan headers and glslc come from the NDK}"
ndk=$(ls -d "$ANDROID_HOME"/ndk/* | tail -1)
# Only the vulkan folders; the rest of that directory belongs to Android's C library.
mkdir -p "$build/include"
for d in vulkan vk_video; do
    ln -sfn "$ndk/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/include/$d" "$build/include/$d"
done
python3 "$here/tools/shaders.py" --check
if [ -n "${HP_VALIDATION:-}" ]; then
    found=
    for d in $(echo "${VK_LAYER_PATH:-}:${VK_ADD_LAYER_PATH:-}" | tr : ' ') /usr/share/vulkan/explicit_layer.d \
             /usr/local/share/vulkan/explicit_layer.d /etc/vulkan/explicit_layer.d "$HOME/.local/share/vulkan/explicit_layer.d"; do
        [ -f "$d/VkLayer_khronos_validation.json" ] && found=1
    done
    [ -n "$found" ] || { echo "HP_VALIDATION is set, but the Khronos validation layer isn't installed. Run: sudo apt install vulkan-validationlayers
Or unpack it anywhere, as README.md describes under Test, and set VK_LAYER_PATH." >&2; exit 1; }
fi
cmake -S "$here" -B "$build" -DCMAKE_BUILD_TYPE=Debug -DVULKAN_HEADERS="$build/include" >/dev/null
cmake --build "$build" --parallel 2
for icd in "${LAVAPIPE_ICD:-}" /opt/lavapipe/lvp_icd.json /usr/share/vulkan/icd.d/lvp_icd*.json; do
    [ -f "$icd" ] && break
done
[ -f "$icd" ] || { echo "no lavapipe driver found: set LAVAPIPE_ICD" >&2; exit 1; }
unset VK_DRIVER_FILES
VK_ICD_FILENAMES=$icd MESA_SHADER_CACHE_DISABLE=true exec "$build/hdrpresent_tests"
