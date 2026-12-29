#!/bin/sh
set -eu
cd "$(dirname "$0")"
rev=e748fb5b6493b99bb92985409db450d286e0a55b
if [ ! -e .rustel ]; then
    git init -q .rustel
    git -C .rustel config core.autocrlf false
fi
if ! git -C .rustel rev-parse --verify -q HEAD >/dev/null; then
    git -C .rustel fetch -q --depth=1 https://github.com/tzfm/rustel.git "$rev"
    git -C .rustel checkout -q --detach "$rev"
fi
test "$(git -C .rustel rev-parse HEAD)" = "$rev"
if ! git -C .rustel apply --reverse --check ../host-api.patch 2>/dev/null; then
    git -C .rustel apply ../host-api.patch
fi

crate=nice-plug-0.4.2
checksum=3f47be74bed3e8aa17bb055d4ff89af1fb016aa0d2756cd9b6c029a3743676a5
if [ ! -f ".nice-plug/$crate.ready" ]; then
    mkdir -p .nice-plug
    (
        cd .nice-plug
        curl -fsSL --retry 3 -o "$crate.crate" "https://static.crates.io/crates/nice-plug/$crate.crate"
        if command -v sha256sum >/dev/null; then
            set -- sha256sum
        else
            set -- shasum -a 256
        fi
        printf '%s  %s\n' "$checksum" "$crate.crate" | "$@" -c -
        tar -xzf "$crate.crate" --strip-components=1
        rm "$crate.crate"
        touch "$crate.ready"
    )
fi
for patch in nice-plug.patch nice-plug-io.patch; do
    if ! git apply --directory=.nice-plug --reverse --check "$patch" 2>/dev/null; then
        git apply --directory=.nice-plug "$patch"
    fi
done
