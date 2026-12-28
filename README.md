<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
  <img src="docs/assets/logo-light.svg" alt="Rustel Audio Plugin" width="296">
</picture>

### Live coding in your DAW

A VST3 instrument for Strudel, Tidal, Mondo, mini-notation and SuperCollider.

[Download](https://github.com/tzfm/rustel-audio-plugin/releases) ·
[Outputs](#stereo-outputs) · [Inputs](#live-input) · [MIDI](#midi) ·
[Automation](#automation-and-rendering) · [Hydra](#hydra) · [Build](#build)

<img src="docs/assets/rustel.gif" width="812" alt="rustel follows the DAW at 144 BPM as the pattern changes from Shiver to Red Shift. Notes light up above the orbit meters.">

</div>

## Start playing

1. Quit your DAW. Extract the ZIP for Windows x64, Linux x64 or universal macOS.
2. Copy the entire `Rustel.vst3` folder to your VST3 directory. Replace the old folder when updating.
3. Rescan plugins, load rustel as an instrument and start the DAW transport.

Choose a language below the editor. Each pattern saves its language and last playable code.
SuperCollider runs inside rustel, as a score or an inline `scd` block in Strudel.

## Stereo outputs

Open Settings → Routing to see which orbits and MIDI channels the current pattern uses.

| Output | DAW channels |
| --- | --- |
| Mix of all orbits | 1/2 |
| Orbit 0 | 3/4 |
| Orbit 1 | 5/6 |
| Orbit 2 | 7/8 |
| Orbits 3–15 | 9/10 through 33/34 |

In REAPER, disable the rustel track’s Master send when mixing separate orbits to avoid doubling the signal. Set MIDI to None on audio sends.

Buses are internal. Route a bus return to an orbit to give it a DAW output.

```js
$: s("bd*4").bus(3).dry(0)
$: s("bus:3").orbit(2)
```

For this return, set the rustel track to eight channels and send 7/8 → 1/2 to another track.

## Live input

Route a microphone or track send to the plugin in your DAW. Samples → Inputs lists each channel when it receives audio. Plugin inputs 1–34 map to `in:0`–`in:33`. Your DAW can expose fewer channels.

Click + for one centered channel. In Strudel, Tidal or Mondo, click a pair such as 3/4 to insert `in:2` on the left and `in:3` on the right.

Use a separate return for kick repeats in REAPER.

1. Create a four-channel rustel track.
2. Send the kick to it with Audio 1/2 → 3/4 and MIDI None.
3. In the pin connector, map only inputs 3/4 to track channels 3/4 and Mix to 1/2.

This reads the left side of 3/4. The original kick stays on its own track.

```js
$: s("in:2").dry(0).delay(0.8).delaysync(1/32).delayfeedback(0.65)
```

## MIDI

MIDI input accepts all channels, even when stopped. Choose an orbit to play its sound.

```js
note("~ f1 ~ f1").midichan(2).midi("ReaSynth")
```

`ReaSynth` is a label. In REAPER, send the rustel track to the instrument track with Audio None and MIDI 2 → 2. Starting inside a held note triggers it immediately.

## Automation and rendering

One cycle spans four quarter notes. Automate Pattern to switch among 16 slots without resetting the cycle. Select an empty slot at the end to keep new notes out of the render tail.

Wait for samples to load before freezing. Previews use only the mix. Avoid previewing during export.

## Hydra

Drag the picture to move it, even before playback. Drag the bottom-right corner to resize. Move the pointer over the picture to pin it above other windows or close it.

Closing Hydra keeps it hidden for that instance. Reopen it in Settings → Hydra. The DAW must keep the plugin loaded.

## Build

Use Git Bash on Windows or a Unix shell. The first command checks out the pinned engine and applies the host API patch.

```sh
sh prepare.sh
cargo build --locked --release
```

[Release guide](https://github.com/tzfm/rustel-audio-plugin/blob/main/RELEASE.md) · [License](LICENSE)
