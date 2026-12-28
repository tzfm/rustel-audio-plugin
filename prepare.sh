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
