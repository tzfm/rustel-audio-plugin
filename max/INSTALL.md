# rustel for Max for Live

Extract the Windows x64 or macOS ZIP and open the “Max for Live” folder. Use Live 12 with Max for Live enabled. On Mac, the device requires Apple silicon. The instrument runs without the VST3 or CLAP plugin or a separate Max install. On Windows, install the Microsoft Visual C++ x64 runtime if missing. Windows N also needs the Media Feature Pack. The Mac build is ad hoc signed.

Use **Ctrl** on Windows wherever **⌘** appears below.

1. Double-click the file named “rustel Example.als” and press Space. The two-bar loop runs at 150 BPM. The empty Arrangement clip marks the render range. The code produces the notes.
2. With Live stopped, press the device's **Play** to preview from the beginning. **Stop** lets the sound ring out according to **Tail**. Click **Cut** during the release to silence it. When Live plays, both preview buttons and the preview shortcut are disabled. Stopping Live leaves preview off.
3. Pick **Pattern** 1–16. Click a note to edit it. The skull, rustel logo and arrow all open and close the same editor. Drag the top edge to resize the editor above the device. It covers part of Live while open. Scroll with the wheel or trackpad, use **⌘ +** and **⌘ −** for text size, and **⌘ Return** to preview or stop. Pause for about two seconds to hear your changes. The last valid pattern keeps playing while you type or fix an error. Press **Esc** to close, then save the Set.
4. The compact score scrolls with the wheel, arrows or scrollbar. Manual scrolling pauses event following until playback or pattern changes.
5. For another Set, copy the **Devices** folder as a unit into your User Library. Keep **rustel.amxd**, **rustel.score.js**, and **rustel.preview.js** next to **rustel.player~.mxe64** on Windows or **rustel.player~.mxo** on Mac. Drag the AMXD onto a MIDI track.

**Sync** follows Live at four quarter notes per cycle. With Sync off, the running transport drives a 120 BPM clock. **Output** adjusts gain in dB. **Tail** defaults to 100 ms and allows a natural release at maximum.

If the display says **Play off**, turn the **Play** parameter back on in Arrangement automation. The pattern continues beyond the last clip. For a fixed ending, automate the **Play** parameter off in Arrangement View and allow for **Tail**, or export a fixed range. Let edits play before freezing or exporting.

**Route** puts the mix or a single orbit on 1/2. On another audio track choose **Audio From → 1-rustel → 3/4-rustel** for orbit 0, up to **33/34-rustel** for orbit 15. Set Monitor to In. Avoid monitoring both the mix and the same stems.

Arm the instrument for MIDI input. To capture a pattern such as `note("c3*4").midichan(2).midi("Instrument")`, choose **MIDI From → 1-rustel → rustel** on a second MIDI track and record it.

The example uses built-in synths and works offline. Sample patterns such as `s("hh*16")` need a cached sample or access to the configured sample pack.
