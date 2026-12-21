#!/usr/bin/env bash
# Build ASTRAL's portable RADV from the upstream sources in the matching source kit.
# Run as a regular user with the recorded build environment. Never install to /usr.
set -euo pipefail
umask 022
export LC_ALL=C.UTF-8 SOURCE_DATE_EPOCH=1797811200 PYTHONDONTWRITEBYTECODE=1
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS C_INCLUDE_PATH CPLUS_INCLUDE_PATH
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE PKG_CONFIG_LIBDIR PKG_CONFIG_SYSROOT_DIR
export CC=gcc CXX=g++
if [[ $# != 2 || $EUID == 0 ]]; then
  echo 'Usage: tools/build_radv.sh upstream NEW_DIRECTORY (unprivileged account)' >&2
  exit 2
fi
src=$(realpath -e "$1")
out=$(realpath -m "$2")
[[ ! -e "$out" && "$out" != *" "* && -d "$src" && "$(uname -m)" == x86_64 ]]
(
  cd "$src"
  sha256sum -c - <<'PINNED'
704ce4fb7c4d2ed9fd515a158d8b14ac971deee1af9a1ddfa3631cf3fc8fd698  mesa-26.3.1.tar.gz
dc45ab334ab704d386ff825c082fa015c4c6eb51fb2daba2013c75565b20d052  mesa.patch
fc68f9d0ba2ea63c9432a299e14fea09fad7a8a66e8039fcd7802ca59f77b4f5  libdrm-2.4.133.tar.xz
ec4c8f74942d6dff7ace8b4ce4764f0ef9ff618a935d974ea77edee2ad240b14  wayland-protocols-1.49.tar.xz
PINNED
)
mkdir "$out"
cd "$out"
mkdir out pkgconfig
tar -xzf "$src/mesa-26.3.1.tar.gz" --no-same-owner
cd mesa-26.3.1
git apply --check "$src/mesa.patch"
git apply "$src/mesa.patch"
mkdir -p subprojects/packagecache
cp "$src"/{libdrm-2.4.133,wayland-protocols-1.49}.tar.xz subprojects/packagecache/
# Use the small static XCB helper in libxcb-keysyms1-dev, even without its runtime package.
keylib="$(pkg-config --variable=libdir xcb-keysyms)/libxcb-keysyms.a"
test -f "$keylib"
sed "s|^Libs:.*|Libs: $keylib|" "$(pkg-config --variable=pcfiledir xcb-keysyms)/xcb-keysyms.pc" > ../pkgconfig/xcb-keysyms.pc
export PKG_CONFIG_PATH="$out/pkgconfig"
flags="-march=x86-64-v3 -mtune=generic -ffile-prefix-map=$out=/build/astral-radv"
meson setup ../build --prefix=/opt/astral-linux --libdir=lib --buildtype=release \
  --wrap-mode=nodownload --force-fallback-for=libdrm,wayland-protocols \
  "-Dc_args=$flags" "-Dcpp_args=$flags" -Db_ndebug=true -Dvulkan-drivers=amd \
  -Dgallium-drivers= -Dplatforms=x11,wayland -Dllvm=disabled -Dgles1=disabled \
  -Dgles2=disabled -Dopengl=false -Dgbm=disabled -Dglx=disabled -Degl=disabled \
  -Dvideo-codecs= -Dvulkan-layers= -Dtools= -Dallow-fallback-for=libdrm -Dlibdrm:default_library=static
cd "$out"
ninja -C build -j "${JOBS:-6}" src/amd/vulkan/libvulkan_radeon.so
strip --strip-unneeded -o out/libvulkan_radeon.so build/src/amd/vulkan/libvulkan_radeon.so
chmod 644 out/libvulkan_radeon.so
if readelf -d out/libvulkan_radeon.so | grep -E 'RPATH|RUNPATH|libxcb-keysyms|libdrm'; then
  echo "Check static dependencies or unexpected search paths." >&2
  exit 1
fi
if LC_ALL=C grep -aFq "$out" out/libvulkan_radeon.so; then
  echo "Unexpected build path." >&2
  exit 1
fi
if grep -Fq -- '-march=native' build/compile_commands.json; then exit 1; fi
cat >out/radeon_icd.x86_64.json <<'MANIFEST'
{
  "file_format_version": "1.0.1",
  "ICD": {
    "api_version": "1.4.363",
    "library_arch": "64",
    "library_path": "./libvulkan_radeon.so"
  }
}
MANIFEST
cp mesa-26.3.1/subprojects/libdrm-2.4.133/data/amdgpu.ids out/
sha256sum out/*
