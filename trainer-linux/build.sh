#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "$0")"
dest=${1:?Supply an empty output folder outside the sources}
mkdir -p "$dest"
test ! -e "$dest/libastral.so" || { echo "Choose a new output directory." >&2;exit 1; }
export LC_ALL=C.UTF-8
printf '%s\n' '{ global: pengvin_mod_entry; local: *; };' > "$dest/exports.map"
"${CXX:-g++}" -std=c++20 -O2 -fstack-protector-strong -D_FORTIFY_SOURCE=3 -fvisibility=hidden -fno-gnu-unique -fPIC -shared -Wl,-z,relro,-z,now,-z,defs,-z,noexecstack -Wl,--version-script="$dest/exports.map" -ffile-prefix-map="$PWD"=. -Wall -Wextra -Wno-misleading-indentation -Wno-unused-parameter -Wno-class-memaccess -Wno-missing-field-initializers -o "$dest/libastral.so" trainer.cpp
test "$(nm -D --defined-only "$dest/libastral.so"|awk '{print $NF}')" = pengvin_mod_entry
cp mod.toml "$dest/"
sha256sum "$dest/libastral.so"
