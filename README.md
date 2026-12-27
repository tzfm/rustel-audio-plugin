# rustel VST3

Extract the ZIP for your system. Copy the entire `Rustel.vst3` folder into a VST3 folder that your DAW scans. Rescan, load rustel as an instrument and start playback.

## Patterns

Stop playback. Click + to create a pattern, enter a name and paste code from rustel studio or the web app. Select a pattern by name in the menu. The three-dot menu lets you duplicate or clear a slot.

The DAW saves 16 slots per instance. Automate Pattern to switch slots. Slot numbers stay the same when you rename or clear a pattern. An empty slot plays silence. To chain sections in one slot, use `arrange`.

```js
arrange([1, note("c3*4")], [1, note("g4*4")]).s("triangle").gain(0.3).room(0.2)
```

The editor checks changes after you pause typing. Hover over a short error message to read the full text. If a draft fails, the last valid version keeps playing. The project saves both versions. To change code during playback, turn on Edit while playing in Settings.

## Transport and automation

One cycle spans four quarter notes. HOST shows the DAW tempo in the theme color. A pattern change keeps the cycle position. Click HOST to set a tempo for this instance. Drag the BPM value or click to type. Click SYNC to follow the DAW again.

| Parameter | Range |
| --- | --- |
| Pattern | 1 to 16 |
| Host sync | On or off |
| Tempo | 20 to 400 BPM when Sync is off |
| Output | -60 to +6 dB. The minimum mutes the output. |
| Bypass | On or off |

Drag the output knob vertically. Hold Shift to make small changes. Double-click to reset. Use the DAW mixer to pan the track.

The top row shows the levels of orbits 0 to 15. Use `.orbit(2)` to send a lane to orbit 2. The waveform next to rustel follows the stereo output during playback. Click the padlock to open Settings.

rustel prepares up to 128 cycles or 2,048 notes in advance. A jump beyond that range can miss the first notes. For long or dense offline exports, check the result. The host can render faster than rustel can prepare the next section.

## Settings

Settings apply to all instances in the host. Choose a theme, text size and fading, solid or no event highlights. Optional Vim keys support insert, normal and visual modes with basic movement, selection and editing.

Open Samples to see the available sounds. Click a name to copy it. Click + to append a lane. To load the rustel sample banks, enable preload. Preload and sample declarations in code can download manifests and samples.

Paste a pattern to see its requests. Click Allow to approve one source or Review to see the list in Settings. Each approval takes effect across instances and retries the pattern. Remove revokes a permission.

Script access applies to the displayed origin. Only allow scripts you trust. Sample access applies to the displayed sample folder. Choose local folders separately for samples and relative scripts such as `./notes.mjs`. A project cannot grant these permissions.

The plugin stores settings in `plugin.json` in the rustel configuration folder. Set `RUSTEL_CONFIG_DIR` before starting the host to use a different folder.

## Build

```sh
cargo build --locked --profile local
cargo build --locked --release
```

A tag that starts with `v` builds VST3 bundles for Windows x64, Linux x64 and universal macOS. The release contains one ZIP per platform and SHA256SUMS. The macOS bundle has an ad hoc signature.
