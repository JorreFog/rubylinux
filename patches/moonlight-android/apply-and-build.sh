#!/bin/sh
# Downloads Moonlight for Android at the pinned commit, adds the pre-rotated HDR patches and the
# renderer, runs the unit tests and builds an installable debug APK.
#
# Needs git, JDK 17 or later, and the Android SDK with ANDROID_HOME set. See README.md.
set -eu

COMMIT=4a73faff34d4e6850c12a9a2dbf23274de2b6876
UPSTREAM=https://github.com/moonlight-stream/moonlight-android.git

here=$(cd "$(dirname "$0")" && pwd)
renderer=$here/../../native/hdrpresent
dir=$PWD/moonlight-hdr
build=1

usage() {
    cat <<EOF
Usage: apply-and-build.sh [options] [-- extra Gradle arguments]

  --dir DIR         where to put the source (default: ./moonlight-hdr). Must not exist yet.
  --upstream URL    clone from here instead, for example a local copy
  --renderer DIR    the hdrpresent directory (default: native/hdrpresent in this repository)
  --no-build        only prepare the source

Set GRADLE to use an installed Gradle instead of the project's own wrapper.
EOF
}

while [ $# -gt 0 ]; do
    case $1 in
        --dir) dir=${2:?--dir needs a value}; shift 2 ;;
        --upstream) UPSTREAM=${2:?--upstream needs a value}; shift 2 ;;
        --renderer) renderer=${2:?--renderer needs a value}; shift 2 ;;
        --no-build) build=0; shift ;;
        -h|--help) usage; exit 0 ;;
        --) shift; break ;;
        *) usage >&2; exit 2 ;;
    esac
done

die() { echo "error: $*" >&2; exit 1; }

[ ! -e "$dir" ] || die "$dir already exists. Remove it or choose another with --dir."
[ -f "$renderer/include/hdrpresent.h" ] && [ -d "$renderer/src" ] || die "no renderer source in $renderer"
if [ $build = 1 ]; then
    [ -d "${ANDROID_HOME:-}" ] || die "set ANDROID_HOME to your Android SDK"
fi

echo "== Getting Moonlight $COMMIT"
git clone --quiet --no-checkout "$UPSTREAM" "$dir"
dir=$(cd "$dir" && pwd)
git -C "$dir" -c advice.detachedHead=false checkout --quiet "$COMMIT"
git -C "$dir" submodule --quiet update --init --recursive

echo "== Applying patches"
git -C "$dir" -c user.name="Local build" -c user.email="local-build@localhost" \
    -c commit.gpgsign=false am --quiet "$here"/0*.patch

echo "== Adding the renderer"
target=$dir/app/src/main/jni/hdr-presenter/hdrpresent
mkdir -p "$target"
cp -R "$renderer/include" "$renderer/src" "$target/"

if [ $build = 0 ]; then
    echo "Ready in $dir"
    exit 0
fi

echo "== Testing and building"
cd "$dir"
"${GRADLE:-./gradlew}" "$@" testNonRootDebugUnitTest assembleNonRootDebug

apk=$dir/app/build/outputs/apk/nonRoot/debug/app-nonRoot-debug.apk
[ -f "$apk" ] || die "the build finished, but there's no APK at $apk"
# Without the renderer the app still builds, only without the setting, so check
unzip -l "$apk" | grep -q 'lib/arm64-v8a/libhdrpresenter.so' || die "the APK doesn't contain the HDR renderer"

echo
echo "Built $apk"
echo "Install it with: adb install -r \"$apk\""
