# rustel for Max for Live

Use Live running natively on Apple silicon with Max for Live enabled. Tested on Live 12.4.6 Suite with bundled Max 9.1.5. The project includes an ad hoc signed arm64 external. No VST3, separate Max install or development tools are needed.

1. Open **rustel Example.als** and press **Space**. The two-bar loop runs at 150 BPM. The empty Arrangement clip marks the render range. The code produces the notes.
2. With Live stopped, press the device's **Play** to preview from the beginning. **Stop** lets the sound ring out according to **Tail**. Press again during the release to cut it. Starting Live takes over playback. Preview stays off when Live stops.
3. Pick **Pattern** 1–16. Click the code to edit at that position, or use the arrow beside the skull. Drag the top edge to resize the editor above the device. It covers part of Live while open. Scroll with the wheel or trackpad, use **⌘ +** and **⌘ −** for text size, and **⌘ Return** for Play/Stop. Changes apply as you type. Press **Esc** to close, then save the Set.
4. For small changes, **Edit Inline** offers **Apply** and **Cancel**. The compact score scrolls with the wheel, arrows or scrollbar. Manual scrolling pauses event following until playback or pattern changes.
5. For another Set, copy the **Devices** folder as a unit into your User Library. Keep **rustel.amxd**, **rustel.score.js** and **rustel.player~.mxo** together. Drag the AMXD onto a MIDI track.

**Sync** follows Live at four quarter notes per cycle. With Sync off, the running transport drives a 120 BPM clock. **Output** adjusts gain in dB. **Tail** defaults to 100 ms and allows a natural release at maximum.

The pattern continues beyond the last clip. For a fixed ending, automate **Play** off and allow for **Tail**, or export a fixed range. Let edits play before freezing or exporting.

**Route** puts the mix or a single orbit on 1/2. On another audio track choose **Audio From → 1-rustel → 3/4-rustel** for orbit 0, up to **33/34-rustel** for orbit 15. Set Monitor to In. Avoid monitoring both the mix and the same stems.

Arm the instrument for MIDI input. To capture a pattern such as `note("c3*4").midichan(2).midi("Instrument")`, choose **MIDI From → 1-rustel → rustel** on a second MIDI track and record it.

The example uses built-in synths and works offline. Sample patterns such as `s("hh*16")` need a cached sample or access to the configured sample pack.
