#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "$0")"
out=${1:?Specify the absolute build directory}
g++ -std=c++20 -O2 -Wall -Wextra host-check.cpp -ldl -o "$out/check"
"$out/check" "$out/libastral.so" "$(mktemp -d "$out/fixture-XXXXXX")"
