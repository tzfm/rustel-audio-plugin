#!/bin/sh
# Both Max builds link against this exact SDK revision.
set -eu
cd "$(dirname "$0")/../.."
sdk=target/max-sdk-base
commit=c03a2922a2a8ff149165a1e2ea134e9321d6e202
if [ ! -d "$sdk/.git" ]; then
    git init -q "$sdk"
    git -C "$sdk" fetch -q --depth=1 https://github.com/Cycling74/max-sdk-base.git "$commit"
    git -C "$sdk" checkout -q --detach "$commit"
fi
test "$(git -C "$sdk" rev-parse HEAD)" = "$commit"
