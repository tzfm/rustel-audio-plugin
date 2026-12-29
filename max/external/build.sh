#!/bin/sh
# Run sh prepare.sh once, then sh max/external/build.sh [output-directory].
# Build a Max external separately from the VST3. Only ext_main is exported.
set -eu
cd "$(dirname "$0")/../.."
out=${1:-target/ableton-live}
name=rustel.player~
sdk=target/max-sdk-base
commit=c03a2922a2a8ff149165a1e2ea134e9321d6e202
mkdir -p "$out"
if [ ! -d "$sdk/.git" ]; then
    git init -q "$sdk"
    git -C "$sdk" fetch -q --depth=1 https://github.com/Cycling74/max-sdk-base.git "$commit"
    git -C "$sdk" checkout -q --detach "$commit"
fi
test "$(git -C "$sdk" rev-parse HEAD)" = "$commit"
mx="$sdk/c74support/max-includes"
msp="$sdk/c74support/msp-includes"
clang -std=c11 -Wall -O2 -I "$mx" -I "$msp" -c max/external/host.c -o "$out/host.o"
clang -fobjc-arc -Wall -O2 -c max/external/panel.m -o "$out/panel.o"
if ! cargo rustc --profile local --locked --lib --crate-type staticlib -- \
    --cfg rustel_max --print native-static-libs >"$out/static.log" 2>&1; then
    cat "$out/static.log" >&2
    exit 1
fi
libs=$(sed -n 's/^note: native-static-libs: //p' "$out/static.log")
test -n "$libs"
# Stage in a new bundle. A previous copy may be mapped into a running Live.
stage=$(mktemp -d "$out/stage.XXXXXX")
bundle="$stage/$name.mxo"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp LICENSE .rustel/NOTICE.md licenses/nice-plug.txt "$bundle/Contents/Resources/"
cp "$sdk/LICENSE.md" "$bundle/Contents/Resources/max-sdk-license.md"
clang -bundle -Wl,-dead_strip -Wl,-exported_symbol,_ext_main \
    "$out/host.o" "$out/panel.o" -framework AppKit target/local/librustel_plugin.a -F "$msp" -framework MaxAudioAPI $libs \
    $(cat "$mx/c74_linker_flags.txt") -o "$bundle/Contents/MacOS/$name"
plist="$bundle/Contents/Info.plist"
plutil -create xml1 "$plist"
plutil -insert CFBundleIdentifier -string com.tzfm.rustel.player "$plist"
plutil -insert CFBundleName -string "$name" "$plist"
plutil -insert CFBundleExecutable -string "$name" "$plist"
plutil -insert CFBundlePackageType -string iLaX "$plist"
plutil -insert CFBundleSignature -string max2 "$plist"
plutil -insert CFBundleShortVersionString -string 1.1.0 "$plist"
plutil -insert CFBundleVersion -string 2 "$plist"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
if [ -e "$out/$name.mxo" ]; then
    mv "$out/$name.mxo" "$stage/previous.mxo"
fi
mv "$bundle" "$out/"
# The previous binary is unlinked only after its signed replacement is in place.
if [ -d "$stage/previous.mxo" ]; then
    rm -rf "$stage/previous.mxo"
fi
rmdir "$stage"
echo "$out/$name.mxo"
