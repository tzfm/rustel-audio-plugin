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

Check that each ZIP opens directly to `Rustel.vst3` and `LICENSE.txt`.
Windows uses a single plugin file. Linux and macOS use bundles.
