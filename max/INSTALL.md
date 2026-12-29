# rustel for Max for Live

Use Live running natively on Apple silicon with Max for Live enabled. This local build was tested with Live 12.4.6 Suite and bundled Max 9.1.5. It includes an ad hoc signed arm64 external. You don't need a VST3, a separate Max install or any development tools.

1. Unzip the project, open **rustel Example.als** and press **Space**. The two-bar loop runs at 150 BPM. The empty Arrangement clip marks the render range. The code produces the notes.
2. To use it in another Set, copy the **Devices** folder as a unit into your User Library. Keep **rustel.amxd**, **rustel.js** and **rustel.audio~.mxo** together. Drag the AMXD onto a MIDI track.
3. Choose **Pattern** 1–16. Click the code or **Edit**, then **Apply** to save the edit with the Set. Let the change play before exporting. Click **Cancel** to discard a draft. During playback, the score highlights active events. Use **Earlier** and **Later** for longer patterns.

**Play** enables the pattern while Live runs. **Stop** releases it according to **Tail** (100 ms by default, natural at maximum). **Sync** follows Live at four quarter notes per cycle. Turning it off uses 120 BPM and still follows transport start and stop. **Output** adjusts gain in dB.

The pattern follows the transport beyond the last clip. For a fixed ending, automate **Play** off at the end of the phrase and allow for **Tail**, or export a fixed range.

**Route** puts the mix or a single orbit on 1/2. On another audio track, choose **Audio From → 1-rustel → 3/4-rustel** for orbit 0, up to **33/34-rustel** for orbit 15. Set Monitor to In. Avoid monitoring both the mix and the same stems.

Arm the instrument for MIDI input. To capture a pattern such as `note("c3*4").midichan(2).midi("Instrument")`, choose **MIDI From → 1-rustel → rustel** on a second MIDI track and record it.

The example uses built-in synths and works offline. Other patterns may need cached samples or access to configured sample packs.
