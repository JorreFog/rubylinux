#!/usr/bin/env bash
# Build and install the PyroWave C API (libpyrowave-shared-1.dll) with MSYS2 UCRT64 MinGW-w64
# (gcc, x86_64), or CLANGARM64 (clang and libc++, ARM64) for Nightjar's Windows ARM64 client.
#
# Usage (MSYS2 UCRT64 or CLANGARM64 shell):
#   rust/tools/build_pyrowave.sh [commit] [prefix]
#     commit  full SHA of https://github.com/Themaister/pyrowave
#             (default: the commit pinned below; API 1.0, wire-compatible with
#             the 186f0393 bitstream the PyroWave Moonlight clients decode)
#     prefix  install prefix (default: $PWD/pyrowave-install)
#
# Environment:
#   PYROWAVE_WORKDIR  sources + build tree (default: $PWD/pyrowave-work)
#   PYROWAVE_REPO     git URL (default: https://github.com/Themaister/pyrowave.git)
#   PYROWAVE_STRIP=0  keep debug symbols in the installed DLL (default: strip)
#   PYROWAVE_JOBS     parallel jobs (default: ninja's default)
#
# Needs git, gcc, cmake (>= 3.27) and ninja from UCRT64 (clang in place of gcc on
# CLANGARM64). Consumers of pyrowave.h
# also need Vulkan headers >= 1.4 (mingw-w64-ucrt-x86_64-vulkan-headers). The DLL
# loads vulkan-1.dll at runtime through volk, so no Vulkan loader is linked.
#
# The prefix gets bin/libpyrowave-shared-1.dll, lib/libpyrowave-shared.dll.a,
# include/pyrowave/pyrowave.h, share/pyrowave-shared/cmake (imported target
# pyrowave-shared) and share/licenses/pyrowave (MIT notices of PyroWave, Granite
# and volk). Re-runnable: the checkout is moved to the requested commit and the
# build tree is reused.

set -euo pipefail

PINNED_COMMIT=a32b05e03d70826b19d4d11ff74fe166ed74371b
COMMIT=${1:-$PINNED_COMMIT}
PREFIX=${2:-$PWD/pyrowave-install}
WORKDIR=${PYROWAVE_WORKDIR:-$PWD/pyrowave-work}
REPO=${PYROWAVE_REPO:-https://github.com/Themaister/pyrowave.git}

# Upstream links the GNU runtime statically only for gcc (CMAKE_COMPILER_IS_GNUCXX);
# with clang the same is asked of the driver here, so neither build needs a
# runtime DLL next to it (step 6 checks). Upstream's yuv4mpeg.cpp calls strtol
# without <cstdlib>, which libstdc++'s headers bring in and libc++'s do not, so
# clang gets it included up front.
case "${MSYSTEM:-}" in
UCRT64)
	COMPILER=gcc
	TOOLCHAIN=()
	;;
CLANGARM64)
	COMPILER=clang
	TOOLCHAIN=(-DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++
		"-DCMAKE_CXX_FLAGS=-include cstdlib"
		"-DCMAKE_SHARED_LINKER_FLAGS=-static-libstdc++ -static-libgcc -Wl,-Bstatic -lwinpthread -Wl,-Bdynamic")
	;;
*)
	echo "error: run this from an MSYS2 UCRT64 or CLANGARM64 shell, got MSYSTEM='${MSYSTEM:-unset}'" >&2
	exit 1
	;;
esac
# PowerShell and Visual Studio developer shells can put Windows find.exe and
# link.exe ahead of MSYS utilities. Use this MSYS installation's tools first.
export PATH="/${MSYSTEM,,}/bin:/usr/bin:$PATH"
if [[ ! "$COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
	echo "error: commit must be a full 40-character SHA, got '$COMMIT'" >&2
	exit 1
fi

mkdir -p "$WORKDIR" "$PREFIX"
WORKDIR=$(cd "$WORKDIR" && pwd)
PREFIX=$(cd "$PREFIX" && pwd)
SRC=$WORKDIR/pyrowave
BUILD=$WORKDIR/build
SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
PATCH_DIR=$SCRIPT_DIR/../codec-patches/pyrowave
PATCHES=$(for patch in "$PATCH_DIR"/*.patch; do basename "$patch" .patch; done | paste -sd,)
PATCH_SHA=$(cat "$PATCH_DIR"/*.patch | git hash-object --stdin)
INFO_FILE=$PREFIX/share/pyrowave-shared/build-info.txt
LICENSE_DIR=$PREFIX/share/licenses/pyrowave

check_installed_dll() {
	shopt -s nullglob
	local dlls=("$PREFIX"/bin/libpyrowave-shared-*.dll)
	if (( ${#dlls[@]} != 1 )); then
		echo "error: expected exactly one libpyrowave-shared-*.dll in $PREFIX/bin" >&2
		return 1
	fi
	DLL=${dlls[0]}
	local imports
	imports=$(objdump -p "$DLL" | sed -n 's/^[[:space:]]*DLL Name: //p')
	echo "Imports of $(basename "$DLL"):"
	sed 's/^/  /' <<<"$imports"
	if grep -Eiq '^(vulkan-1|libstdc\+\+-6|libgcc_s_.*|libwinpthread-1|libc\+\+|libunwind)\.dll$' <<<"$imports"; then
		echo "error: $(basename "$DLL") links a DLL that must not be a hard dependency" >&2
		return 1
	fi
	if objdump -h "$DLL" | grep -Eq ' \.(debug|zdebug)' && [[ "${PYROWAVE_STRIP:-1}" == "1" ]]; then
		echo "error: $(basename "$DLL") still carries debug sections" >&2
		return 1
	fi
}

# 0. A prefix that already holds this commit, patch set and toolchain (a later
#    gate or CI's SDK cache) is kept once its DLL imports check out, avoiding
#    recompiling C++ and bumping header/library mtimes.
if [[ -f "$INFO_FILE" && -f "$PREFIX/include/pyrowave/pyrowave.h" && -f "$PREFIX/lib/libpyrowave-shared.dll.a" && -f "$LICENSE_DIR/LICENSE" ]] &&
	grep -qxF "pyrowave_commit=$COMMIT" "$INFO_FILE" &&
	grep -qxF "patches=$PATCHES" "$INFO_FILE" &&
	grep -qxF "patch_sha256=$PATCH_SHA" "$INFO_FILE" &&
	grep -qxF "msystem=$MSYSTEM" "$INFO_FILE"; then
	check_installed_dll
	echo "PyroWave $COMMIT ($MSYSTEM) is already in $PREFIX"
	cat "$INFO_FILE"
	exit 0
fi

# 1. PyroWave at the exact commit (shallow; GitHub serves reachable SHAs directly).
if [[ ! -d "$SRC/.git" ]]; then
	git init -q "$SRC"
	git -C "$SRC" remote add origin "$REPO"
fi
git -C "$SRC" remote set-url origin "$REPO"
git -C "$SRC" fetch -q --depth 1 origin "$COMMIT"
git -C "$SRC" -c advice.detachedHead=false checkout -q --force FETCH_HEAD
PYROWAVE_SHA=$(git -C "$SRC" rev-parse HEAD)
if [[ "$PYROWAVE_SHA" != "$COMMIT" ]]; then
	echo "error: checked out $PYROWAVE_SHA, expected $COMMIT" >&2
	exit 1
fi
echo "pyrowave: $PYROWAVE_SHA"

# 2. The Granite subset exactly as upstream pins it: GRANITE_COMMIT from
#    checkout_granite.sh plus only its volk and Vulkan-Headers submodules.
GRANITE_COMMIT=$(sed -n 's/^GRANITE_COMMIT=//p' "$SRC/checkout_granite.sh")
if [[ ! "$GRANITE_COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
	echo "error: could not read GRANITE_COMMIT from checkout_granite.sh" >&2
	exit 1
fi
(cd "$SRC" && bash ./checkout_granite.sh)
GRANITE_SHA=$(git -C "$SRC/Granite" rev-parse HEAD)
if [[ "$GRANITE_SHA" != "$GRANITE_COMMIT" ]]; then
	echo "error: Granite is at $GRANITE_SHA, expected $GRANITE_COMMIT" >&2
	exit 1
fi
echo "Granite: $GRANITE_SHA"
for patch in "$PATCH_DIR"/*.patch; do
	git -C "$SRC" apply --check "$patch"
	git -C "$SRC" apply "$patch"
done

# 3. Configure. The defaults build the shared C API; PYROWAVE_DEVEL/UTILS would
#    pull in the full Granite (SDL, glslang, ...).
rm -f "$INFO_FILE"
cmake -S "$SRC" -B "$BUILD" -G Ninja \
	-DCMAKE_BUILD_TYPE=Release \
	-DCMAKE_INSTALL_PREFIX="$PREFIX" \
	-DPYROWAVE_DEVEL=OFF \
	-DPYROWAVE_UTILS=OFF \
	"${TOOLCHAIN[@]}"

# 4. Build and install.
cmake --build "$BUILD" ${PYROWAVE_JOBS:+--parallel "$PYROWAVE_JOBS"}
if [[ "${PYROWAVE_STRIP:-1}" == "1" ]]; then
	cmake --install "$BUILD" --strip
else
	cmake --install "$BUILD"
fi

# 5. MIT notices for everything linked into the DLL.
mkdir -p "$LICENSE_DIR"
cp "$SRC/LICENSE" "$LICENSE_DIR/LICENSE"
cp "$SRC/Granite/LICENSE" "$LICENSE_DIR/LICENSE.Granite"
cp "$SRC/Granite/third_party/volk/LICENSE.md" "$LICENSE_DIR/LICENSE.volk.md"

# 6. The DLL may only depend on Windows system DLLs and the UCRT: no Vulkan
#    loader link (volk loads it) and no MinGW runtime DLLs (upstream links
#    libstdc++/libgcc/winpthread statically; libc++ and libunwind with clang).
check_installed_dll

# Write build-info.txt last so step 0 reuses only a verified, finished build.
API_VERSION=$(sed -n 's/^#define PYROWAVE_API_VERSION_\(MAJOR\|MINOR\|PATCH\) \([0-9]*\)$/\2/p' "$SRC/pyrowave.h" | paste -sd.)
mkdir -p "$PREFIX/share/pyrowave-shared"
cat > "$INFO_FILE" <<EOF
pyrowave_commit=$PYROWAVE_SHA
granite_commit=$GRANITE_SHA
api_version=$API_VERSION
patches=$PATCHES
patch_sha256=$PATCH_SHA
msystem=$MSYSTEM
compiler=$("$COMPILER" --version | head -n1)
cmake=$(cmake --version | head -n1)
EOF

echo
echo "Installed PyroWave C API $API_VERSION ($PYROWAVE_SHA) to $PREFIX:"
(cd "$PREFIX" && find . -type f | sort | sed 's|^\./|  |')
