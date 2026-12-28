# rustel VST3

Copy the entire `Rustel.vst3` folder to your DAW’s VST3 directory. Load it as an instrument. To update, quit your DAW, replace the folder and rescan plugins.

Settings → Routing shows the active outputs and MIDI channels. General settings apply to all instances.

Select a pattern’s language below the editor. Each slot saves its own language and last playable code. Choose SuperCollider for a full score or use an inline `scd` block in Strudel. Both run in the plugin.

## Stereo outputs

| Output | DAW channels |
| --- | --- |
| Mix of all orbits | 1/2 |
| Orbit 0 | 3/4 |
| Orbit 1 | 5/6 |
| Orbit 2 | 7/8 |
| Orbits 3–15 | 9/10 through 33/34 |

In REAPER, disable the rustel track’s Master send when mixing separate orbits. Otherwise the mix doubles the routed orbits. Set MIDI to None on audio sends.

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

Run `sh prepare.sh` once from Git Bash or a Unix shell. This checks out the pinned rustel revision and applies the host API patch for native synths. Then run `cargo build --locked --release`.
