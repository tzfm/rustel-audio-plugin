# Max for Live instrument

[Install and play](INSTALL.md) · [Live test notes](VERIFICATION.md)

Both packages use the repository's Rust toolchain and Node.js 20 or newer. Run the build from the repository root.

**Windows x64** requires Git for Windows with Git Bash, Visual Studio 2022 with the Desktop development with C++ workload, Windows SDK, LLVM (clang-cl) and 64-bit PowerShell 7.4 or newer.

```powershell
pwsh -File max/build-windows.ps1
```

Extract `target/ableton-live/windows/rustel-Live-windows-x64.zip`. The Max external is built separately from the VST3. The build checks the editor in a small Win32 host, runs the audio callback tests, and verifies that the final module exports Max's entry point.

**Apple silicon** requires Git and Xcode Command Line Tools.

```sh
sh max/build.sh
```

Extract `target/ableton-live/rustel-Live-arm64.zip`. The build ad hoc signs the external.

Both builds prepare the pinned engine and Cycling '74 Max SDK under the repository, then run native and display checks. Open the included Set in Live. Restart Live before replacing a loaded external to avoid using its cached binary.

## How it works

- `device/build.mjs` writes the AMXD instrument, embeds the existing rustel artwork in the display script, and wires the Live parameters, transport, MIDI and 17 stereo outputs. The editable source bank is a per-instance hidden `pattr` parameter. The example Set references the device relative to the project.
- `device/display.js` runs inside Max's V8 UI. It draws the scrollable score using UTF-8 event offsets. Clicking the score opens the editor at the corresponding UTF-16 position. `device/preview.js` draws Play, Stop or Cut from the engine report and disables preview while Live plays. The separate Play parameter remains available for automation.
- `external/panel.m` on Mac and `external/panel-win.cpp` on Windows place a borderless editor above the device using AppKit and Win32 RichEdit respectively. Dragging its top edge changes the height. [Max for Live fixes device height at 169 pixels](https://docs.cycling74.com/userguide/m4l/live_userinterfaces/) and [Device.View](https://docs.cycling74.com/apiref/lom/device_view/) exposes only collapse state. The editor overlays Live's content. It cannot reserve vertical space like Wavetable. After 1.35 seconds without typing the editor sends one draft to the bank. The shared compiler waits another 650 ms. Changing patterns, previewing or dismissing the editor flushes pending text. Stale diagnostics are suppressed until the compiler has checked the current draft.
- `external/host.c` implements the MSP object. `external/live.rs` adapts the native clock, MIDI and buffers to the same compiler, synth and player as the VST3. The Max build alone sets `rustel_max`. Stopped preview is a transient audio command. Live playback takes priority. The clock uses the phasor between beat reports and splits audio at the [Arrangement loop boundary](https://docs.cycling74.com/apiref/lom/song/) before Live reports the new beat on the next block.

For a quicker iteration on macOS, run `node --test max/device/test.mjs` or, after preparation, `sh max/external/check.sh target/ableton-live/native`. The native checks exercise the same Rust entry points as MSP. Live is still needed to verify Set recall, routing and host rendering.
