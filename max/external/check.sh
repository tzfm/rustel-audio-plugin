#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
out=${1:-target/ableton-live}
sh max/external/build.sh "$out"
libs=$(sed -n 's/^note: native-static-libs: //p' "$out/static.log")
clang -Wall -std=c11 -O2 -Wl,-dead_strip max/external/test.c target/local/librustel_plugin.a $libs -o "$out/test"
RUSTEL_CONFIG_DIR="$(cd "$out" && pwd)/test-config" "$out/test"
clang -Wall -fobjc-arc -framework AppKit max/external/test-panel.m -o "$out/test-panel"
"$out/test-panel"
