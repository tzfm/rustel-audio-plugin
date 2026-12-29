#!/bin/sh
# Build a self-contained Live project without installing anything into Live.
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "Build this device in a native arm64 macOS shell." >&2
    exit 1
fi
out=target/ableton-live
mkdir -p "$out"
sh prepare.sh
sh max/external/check.sh "$out/native"
node --test max/device/test.mjs

# Always build the archive from an empty directory. Live may have an
# earlier extracted project open, including its mapped Max external.
stage=$(mktemp -d "$out/project.XXXXXX")
trap 'rm -rf "$stage"' EXIT
project="rustel Live Project"
mkdir -p "$stage/$project/Ableton Project Info"
node max/device/build.mjs "$stage/$project/Devices"
cp -R "$out/native/rustel.player~.mxo" "$stage/$project/Devices/"
node max/notices.mjs "$stage/$project"
cp "max/example/rustel Example.als" max/INSTALL.txt "$stage/$project/"
codesign --verify --strict "$stage/$project/Devices/rustel.player~.mxo"
(cd "$stage" && zip -Xqr rustel-Live-arm64.zip "$project")
mv "$stage/rustel-Live-arm64.zip" "$out/"
echo "$out/rustel-Live-arm64.zip"
