# Releasing

Pushing a `v*` tag starts the [release workflow](.github/workflows/release.yml).
Use a tag that matches the package version. A suffix such as `-alpha` marks a prerelease.

## Check the release commit

Set the package version in `Cargo.toml` without the leading `v`. Update
`Cargo.lock` and merge both changes into `main`.

```sh
tag=v0.0.3
git fetch origin --tags
git show --format=fuller origin/main
git tag --list "$tag"
```

Check the commit and its author details. The tag list must be empty.

Download the `platform-archives` artifact from the successful pull request run.
Open the example Sets in Live 12 on Windows x64 and Apple silicon. Check
preview, playback, editing, recall, looping, MIDI, freeze and export.
See [Live verification](max/VERIFICATION.md).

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

After all five builds succeed, the workflow packages and publishes three ZIPs.
Run `gh release view "$tag"` and check for `SHA256SUMS` and these archives.

- `Rustel-windows-x64.zip`
- `Rustel-linux-x64.zip`
- `Rustel-macos-universal.zip`

Verify the checksums in a new folder.

```sh
dir=$(mktemp -d)
gh release download "$tag" --dir "$dir"
(cd "$dir" && shasum -a 256 -c SHA256SUMS)
```

Each ZIP contains `VST3/Rustel.vst3`, `CLAP/Rustel.clap` and `LICENSE.txt`.
The Windows and macOS ZIPs also contain the `Max for Live` project.
The macOS plugins are universal. The Live device requires Apple silicon on Mac.
