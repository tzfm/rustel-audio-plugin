# Max for Live instrument

[Install and play](INSTALL.md) · [Live test notes](VERIFICATION.md)

On Apple silicon, use the repository's Rust toolchain, Xcode Command Line Tools, Git and Node.js 20 or newer. Run from the repository root.

```sh
sh max/build.sh
```

This prepares the pinned engine, fetches the pinned Cycling '74 Max SDK headers and frameworks under `target`, builds and ad hoc signs the external, and runs the native and display checks. Unzip `target/ableton-live/rustel-Live-arm64.zip` and open the Set in Live. Restart Live before replacing a loaded external to avoid using its cached binary.

## How it works

- `device/build.mjs` writes the AMXD instrument, embeds the existing rustel artwork in the display script, and wires the Live parameters, transport, MIDI and 17 stereo outputs. The editable source bank is a per-instance hidden `pattr` parameter. The example Set references the device relative to the project.
- `device/display.js` runs inside Max's V8 UI. It draws the scrollable score using UTF-8 event offsets. The inline editor saves on Apply. Clicking the score opens the larger editor at the corresponding UTF-16 position.
- `external/panel.m` attaches a borderless AppKit child window above the device. Dragging its top edge changes the height. [Max for Live fixes device height at 169 pixels](https://docs.cycling74.com/userguide/m4l/live_userinterfaces/) and [Device.View](https://docs.cycling74.com/apiref/lom/device_view/) exposes only collapse state. The editor overlays Live's content. It cannot reserve vertical space like Wavetable. Text changes return to the same pattern bank after 180 ms of idle time or when the editor loses focus.
- `external/host.c` implements the MSP object. `external/live.rs` adapts the native clock, MIDI and buffers to the same compiler, synth and player as the VST3. The Max build alone sets `rustel_max`. Stopped preview is a transient audio command. Live playback takes priority. The clock uses the phasor between beat reports and splits audio at the [Arrangement loop boundary](https://docs.cycling74.com/apiref/lom/song/) before Live reports the new beat on the next block.

For a quicker iteration, run `node --test max/device/test.mjs` or, after preparation, `sh max/external/check.sh target/ableton-live/native`. The native checks exercise the same Rust entry points as MSP. Live is still needed to verify Set recall, routing and host rendering.
