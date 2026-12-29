# Releasing

Pushing a `v*` tag starts the [release workflow](.github/workflows/release.yml).
Use a tag that matches the package version. A suffix such as `-alpha` marks a prerelease.

## Check the release commit

Set the package version in `Cargo.toml` without the leading `v`. Update
`Cargo.lock` and merge both changes into `main`.

```sh
tag=v0.0.1
git fetch origin --tags
git show --format=fuller origin/main
git tag --list "$tag"
```

Check the commit and its author details. The tag list must be empty.

## Tag the reviewed commit

```sh
git tag -a "$tag" origin/main -m "Release $tag"
git show --format=fuller "$tag"
```

Check the tagger details and commit before pushing.

```sh
git push origin "refs/tags/$tag"
```

## Check the release

After all three builds succeed, the workflow publishes the release on GitHub.
Run `gh release view "$tag"` and check for `SHA256SUMS` and these archives.

- `Rustel-windows-x64.zip`
- `Rustel-linux-x64.zip`
- `Rustel-macos-universal.zip`

Check that each ZIP opens directly to `Rustel.vst3`, `Rustel.clap` and `LICENSE.txt`.
Keep both macOS bundles and the Linux VST3 bundle intact.

## Add the Max for Live projects

The separate [Max for Live workflow](.github/workflows/max-live.yml) builds two
projects on the same tag. Before publishing the device, test the downloaded
Sets in Live on Windows x64 and Apple silicon. Check stopped preview, disabled
preview during playback, editing and recall, looping, MIDI, freeze and export.
See [Live verification](max/VERIFICATION.md).

After the plugin release is available, download the successful Max run for the
exact tag and attach the projects with their own checksums.

```sh
gh run list --workflow max-live.yml --event push --commit "$(git rev-parse "$tag^{}")"
# Use the successful run ID for this tag.
dir=$(mktemp -d)
gh run download "$run_id" --dir "$dir"
cp "$dir"/rustel-Live-*/*.zip "$dir/"
(cd "$dir" && shasum -a 256 rustel-Live-arm64.zip rustel-Live-windows-x64.zip > Max-SHA256SUMS)
gh release upload "$tag" "$dir"/rustel-Live-arm64.zip "$dir"/rustel-Live-windows-x64.zip "$dir"/Max-SHA256SUMS
```

Keep the Max for Live ZIPs separate from the plugin archives. Link the
[Max for Live install guide](max/INSTALL.md) in the release notes.
