<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
  <img src="docs/assets/logo-light.svg" alt="Rustel Audio Plugin" width="296">
</picture>

### Live coding in your DAW

Write patterns in Strudel, Tidal, Mondo, mini-notation and SuperCollider with the VST3 or CLAP plugin.
In Ableton Live, you can also code directly in the Max for Live instrument.

[Download](https://github.com/tzfm/rustel-audio-plugin/releases) ·
[Outputs](#stereo-outputs) · [Inputs](#live-input) · [MIDI](#midi) ·
[Automation](#automation-and-rendering) · [Hydra](#hydra) · [Build](#build) · [Ableton Live](#ableton-live)

<img src="docs/assets/rustel.gif" width="896" alt="rustel switches from Flux to Bloom at 150 BPM. Notes light up, a third orbit joins and Hydra changes from blue waves to a gold and pink kaleidoscope.">

</div>

## Ableton Live

**Play a loop. Click a note. Rewrite the beat while it plays.**

Drop `rustel.amxd` on a MIDI track and click the skull to open the resizable editor above Device View. Watch the active notes light up in both views. Here the kick moves to its own output with `.orbit(2)`.

<p align="center">
  <img src="docs/assets/rustel-live.gif" width="877" alt="The rustel editor above Device View. Play switches to Stop, notes light up, and typing .orbit(2) moves the kick to its own meter.">
</p>

Preview a pattern while Live is stopped, then hit Space to bring in the rest of the Set. Automate up to 16 patterns and mix individual orbits on separate tracks.

The Windows x64 and macOS ZIPs include a Max for Live folder. Use Live 12 with Max for Live on Windows x64 or Apple silicon. Copy the entire `Devices` folder into your User Library and drag `rustel.amxd` onto a MIDI track. The Windows build still needs a test inside Live.

[Install and play](max/INSTALL.md) · [Build the device](max/README.md) · [Test notes](max/VERIFICATION.md)

## Start playing with VST3 or CLAP

1. Quit your DAW. Extract the ZIP for Windows x64, Linux x64 or universal macOS.
2. Copy `VST3/Rustel.vst3` or `CLAP/Rustel.clap` to the matching plugin directory. Keep bundles intact. Existing projects need the format they were saved with.
3. Rescan plugins, load rustel as an instrument and start the DAW transport.

Choose a language below the editor. Each pattern saves its language and last playable code.
SuperCollider runs inside rustel, as a score or an inline `scd` block in Strudel.

With the DAW stopped, click Play beside Cycle or press Ctrl+Enter (Cmd+Enter on macOS) to preview from cycle zero. Keep the audio engine on. Stop lets the sound ring out. Press Stop again to cut the tail.

Starting the DAW ends the preview and disables the preview controls. Automate Play/Stop in the DAW to start or stop the pattern on the timeline.

The logo shows the left spectrum above the waveform and the right below. Bass is on the left.

Format applies to selected Strudel statements or the whole pattern. Settings → General previews your code font and size. Pick Theme default to follow each theme’s font. Edit while playing applies valid changes after a short pause in typing.

## Samples and permissions

Click the waveform to preview sounds and add them to your pattern. The gear opens Settings for all instances.

- Samples starts with the default packs. Add a URL or folder. Used remote samples are cached automatically. Cache downloads a pack. Cache all downloads every enabled remote pack.
- Imports keeps separate permissions for scripts and `.orc` files. Click Review on a blocked pattern to approve or reject its requests. Click a saved address to edit it or × to remove it.

Approve only trusted Csound code. It can read files and run programs. Approval stays on this computer. Changed orchestra text needs approval again. Install double-precision Csound 6.18 or a later 6.x version to use it.

## Stereo outputs

Open Settings → Routing to see which orbits and MIDI channels the current pattern uses.

| Output | DAW channels |
| --- | --- |
| Mix of all orbits | 1/2 |
| Orbit 0 | 3/4 |
| Orbit 1 | 5/6 |
| Orbit 2 | 7/8 |
| Orbits 3–15 | 9/10 through 33/34 |

In Bitwig Studio, open the plugin’s multi-out chain selector and click Add Missing Chains. Mute Mix (1/2) when you mix the orbit chains separately.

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

One cycle spans four quarter notes. Automate Pattern to switch among 16 slots on the DAW timeline. The new pattern starts at full level.

In Bitwig Studio, open Remote Controls → Performance on the CLAP device for Pattern, Play/Stop, Tail, Output, Host sync, Tempo and MIDI input. Use the device power button for bypass.

- Play/Stop turns pattern triggers on or off. Play resumes at the current DAW position. Stop sends MIDI note-offs.
- Tail sets the fade for the outgoing sound at a stop or pattern change. Set it before the change. The default is 100 ms. Zero cuts with a short ramp. Turn past 8 seconds to ∞ for natural decay. Only the most recent tail plays.
- Output sets the level of the mix and orbit outputs, including the tail.

Leave space after the last stop in your render. The DAW must keep processing audio to hear the tail.

Offline renders wait for the pattern and its samples. If rustel cannot prepare the pattern, it reports a render error to the host. Sample previews use only the mix. Pattern previews use the regular audio and MIDI routes.

## Hydra

Click the tab beside Settings to open or collapse Hydra. The icon moves when a pattern uses Hydra during playback.

Hover over the picture to pop it out. Drag the picture to move it or drag its bottom right corner to resize. Pin it to keep it on top. Close the window to dock it again.

If the host keeps the editor at a fixed size, use Settings → Hydra → Pop out.

## Build

Use Git Bash on Windows or a Unix shell. The first command fetches the pinned engine and plugin wrapper and applies their patches. If you built an earlier version with a different `host-api.patch`, rename the generated `.rustel` directory first.

```sh
sh prepare.sh
cargo build --locked --release
```

[Release guide](https://github.com/tzfm/rustel-audio-plugin/blob/main/RELEASE.md) · [License](LICENSE)
