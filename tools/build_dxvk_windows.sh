#!/usr/bin/bash
# Builds DXVK (zlib license) for the Windows host exe's --renderer vulkan path.
#
# Run from MSYS2 (A:/msys64/usr/bin/bash) with the UCRT64 clang toolchain.
# Produces dxvk_d3d11.dll and dxvk_dxgi.dll in $FFXII_DXVK_WIN/bin.
# Configure the game with -DFFXII_DXVK_WIN_DIR=<that bin folder> and the build
# copies them to <exe dir>/dxvk, where SwARc dxvk.cpp HostD3d() loads them.
#
# The DLLs are renamed (dxvk_ prefix, LIBRARY lines in the .def files) and
# DXVK's d3d11 links DXVK's own dxgi instead of the system one, so the exe can
# keep importing the system d3d11.dll/dxgi.dll for --renderer d3d11 in the same
# process without a module-name clash.
#
# Needs: git, python (for a meson venv), ninja, glslangValidator, clang, lld.
set -euo pipefail

DXVK_REV="${DXVK_REV:-d9af36496fef7a5b24f0b916bfd578b9f875d9b1}"  # same pin as build_dxvk_native.sh
DEPS="${FFXII_DXVK_WIN:-/a/AI/ffxii-win/lanes/vulkan-deps}"
SRC="$DEPS/dxvk"
BUILD="$DEPS/build"

export MSYSTEM=UCRT64 PATH=/ucrt64/bin:/usr/bin:$PATH CC=clang CXX=clang++
# ld.bfd rejects clang's _M_replace_cold copies against static libstdc++.
export CC_LD=lld CXX_LD=lld
# meson needs a home folder for its cmake dependency probe.
export HOME="$DEPS/home" && mkdir -p "$HOME" && export USERPROFILE="$(cygpath -w "$HOME")"

mkdir -p "$DEPS"
if [ ! -d "$SRC/.git" ]; then
  git clone https://github.com/doitsujin/dxvk.git "$SRC"
fi
git -C "$SRC" checkout --quiet "$DXVK_REV"
git -C "$SRC" submodule update --init --recursive

# Rename the DLLs and link d3d11 against DXVK's dxgi (idempotent).
sed -i 's/^LIBRARY D3D11.DLL/LIBRARY DXVK_D3D11.DLL/' "$SRC/src/d3d11/d3d11.def"
sed -i 's/^LIBRARY DXGI.DLL/LIBRARY DXVK_DXGI.DLL/' "$SRC/src/dxgi/dxgi.def"
sed -i "134s/dxvk_name_prefix = ''/dxvk_name_prefix = 'dxvk_'/" "$SRC/meson.build"
sed -i "75s/d3d11_dxgi_deps = \[ lib_gdi32, lib_dxgi \]/d3d11_dxgi_deps = [ lib_gdi32, dxgi_dep ]/" \
  "$SRC/src/d3d11/meson.build"
grep -q "dxvk_name_prefix = 'dxvk_'" <(sed -n 134p "$SRC/meson.build") \
  || { echo "meson.build line 134 moved; update the rename" >&2; exit 1; }

cd "$DEPS"
[ -x venv/bin/meson ] || { python -m venv venv; venv/bin/pip install --quiet meson; }
if [ ! -f "$BUILD/build.ninja" ]; then
  venv/bin/meson setup "$BUILD" "$SRC" --buildtype=release \
    -Denable_d3d8=false -Denable_d3d9=false -Denable_d3d10=false \
    --force-fallback-for=libdisplay-info
fi
nice -n 10 ninja -C "$BUILD" src/dxgi/dxvk_dxgi.dll src/d3d11/dxvk_d3d11.dll
mkdir -p "$DEPS/bin"
cp "$BUILD/src/dxgi/dxvk_dxgi.dll" "$BUILD/src/d3d11/dxvk_d3d11.dll" "$DEPS/bin/"

echo "DXVK $DXVK_REV for Windows: $DEPS/bin"
