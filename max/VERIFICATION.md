# Live verification

Tested locally on an Apple M1 Max running native arm64 Live 12 Suite 12.4.6 with bundled Max 9.1.5 and working Max for Live access. Audio ran at 48 kHz with a 256-sample device buffer. The bridge also sees shorter MSP vectors.

## In Live

| Check | Observed result |
| --- | --- |
| First instrument | Before expanding the UI, saved with Output at −7 dB and reopened the Set. The 120 BPM offline render had 192,000 stereo frames over two bars. All eight attacks crossed 0.002 within 13 samples of the quarter-note grid. |
| Code and state | Typed `note("e4 d4 a3 g3").s("sine").orbit(15).gain(.3)` in Pattern 3, clicked Apply, saved and reopened. The code, active-note highlights and orbit 15 meter returned. |
| Transport | In an early build, the Play parameter silenced and restored the pattern during playback. The current UI separates automation from stopped preview. Seeking to bar two selected the second automated value. A two-bar loop wrapped to the first value. |
| Pattern automation | The 150 BPM offline export switched from Pattern 1 to 3 at the bar line. Quarter-note fundamentals were 131, 196, 311, 233 Hz in bar one and 330, 294, 220, 196 Hz in bar two. |
| Output automation | Switched from −6 dB to −18 dB at bar two. The last three quarter-note peaks fell by 12.00 dB relative to the corresponding first-bar peaks. Normalization was off. |
| Freeze and unfreeze | Froze the automated orbit 15 track after a playback stop. The first 153,600 stereo frames differed from the 24-bit export by at most 1.77 × 10⁻⁷ in full-scale units. Unfreeze restored the device. |
| Final example | Opened the portable Set using project-relative paths. Live showed Pattern 1, Mix, −6 dB and loop enabled. The normalized WAV contained 153,600 stereo frames at 150 BPM with all eight expected notes. Restored the original Normalize setting. |

The generator stays active as long as Live runs and Play is enabled. Live's freeze file included additional tail audio, with signal on all 168 quarter notes. Use a fixed render length or automate Play off to bound the phrase.

## Preview and editor

The README animation uses offscreen renders of the Mac editor, the generated score and preview scripts, and the Live device frame. The rustel engine supplies the active notes, transport and meter values as the kick moves to orbit 2. The native editor checks include pauses between keystrokes and committing a single draft after typing stops.

In Live 12.4.16, clicked Play → Stop → Play twice with Live stopped. The preview produced audio, highlights and meter activity. During Live playback the dimmed button ignored clicks, and the expanded editor disabled preview too. The logo opened Pattern 01. Escape and Collapse closed it. Changed `.gain(.4)` to `.gain(.37)` in a copy of the example, saved and quit Live. The new value survived reopening from disk and switching tracks.

In a separate native test, typed four fragments of an incomplete expression one second apart. The first diagnostic arrived 2.05 seconds after the final edit. The last valid pattern continued playing. Starting the correction cleared the error, and the new score produced highlights after the pause.

Pasted 29 lines into the resizable editor and scrolled with the wheel. The caret stayed on line 29. In Device View, the wheel scrolled the compact score. Clicking a visible character opened the editor at the expected position, line 4, column 7.

In native callback tests, preview started at beat zero while the simulated host was parked at beat nine. Host playback took over at beat nine. During a release, a second Stop faded the tail out over 3 ms. A simulated export with Play disabled stayed silent even when it began during the preview tail.

### Resizable editor above Device View

The final editor uses a borderless AppKit panel above the device. Its top edge changes the editor height. The area underneath remains part of Live's existing window. [Max for Live fixes the device height at 169 pixels](https://docs.cycling74.com/userguide/m4l/live_userinterfaces/).

Tested the panel offscreen in both palettes with a simulated parent window. The bottom edge stayed fixed over heights of 180–520 points and widths of 550–1,260 points. Checked UTF-8 highlighting on a 120-line score, manual scrolling through a slot change, wrapping, zoom to 32 points, undo and flushing the correct draft when changing slots. In Live 12.4.16 the expanded editor opened above Device View with a four-pixel gap on the Retina display. The compact display tests include caret placement, scroll handling and saved pattern recall. In Live, dragging the grip down by 166 screen pixels reduced the panel height from 600 to 434 pixels. Switching to A-Reverb dismissed the open editor. The separate inline Apply/Cancel editor used in the initial recall test has since been removed.

### Resize performance

The editor takes the latest drag position on each 50 ms UI poll and applies the release position immediately. The Windows toolbar only needs a new layout when the width or display scale changes.

In an offscreen Mac replay with a 120-line score, 1,000 pointer moves over 80 polls caused 80 frame changes, down from 1,000. The compact score requested zero additional paints across 100 identical idle reports. These tests count work in the editor. They do not measure total Live CPU usage or fan speed.

In Live on Mac, dragging the grip down and back took the editor from 600 to 386 pixels and back to 600. A second drag during preview kept the caret at column 33 and both views highlighted the same note.

To check Windows 11, restart Live between builds and open the same example Set. Compare Live and Desktop Window Manager CPU and GPU usage while idle, while dragging the top edge up and down for ten seconds, and after release. Repeat during preview. Check that the bottom edge stays put and the last height, selection, scrolling and event highlights remain correct.

## Tempo changes and loop boundaries

Used the same three parts for the Live exports and loop trace, with a locally cached hi-hat sample.

```js
$: note("c3 g3 eb4 bb3").s("triangle").decay(.22).sustain(0).gain(.4)
$: s("sbd*4")
$: s("hh*16")
```

**Live exports with looping off.** Rendered 24 bars at a fixed 120 BPM and with a 120 → 147 → 120 BPM ramp. The ramp exports before and after the clock change each contained 2,270,516 stereo frames, compared with 2,304,000 at fixed tempo. The final 18 bars of all three renders had no silent sixteenth notes or silent 64-frame blocks in the left channel. Neither ramp export reproduced the recurring cut. These exports did not exercise a loop boundary.

**Live playback with looping on.** Captured 38,000 blocks of 64 frames across 12 wraps of a two-bar loop on a development build. Changing 120 → 121 → 120 BPM moved the downbeat inside a block. Live reported the wrap on the next block, and the bridge reset a note that had already started. Three wraps cut off the attack, including two after returning to 120. The cuts stopped after restarting at the beginning.

**Offline replay of that trace.** The original bridge reproduced the captured left-channel peak, first sample and last sample of every block exactly. The revised bridge splits the block at the loop boundary. The replay compared each wrap to continuous playback. It counted a lost attack when the block fell below a peak of 0.00001 while the control exceeded 0.01. A hard cut meant a jump greater than 0.15 between consecutive left-channel samples at the reported wrap while the control stayed below 0.15. Values are in full-scale units.

| Replay | Lost attacks | Hard cuts | Largest jump |
| --- | ---: | ---: | ---: |
| Original | 3 | 3 | 0.35673 |
| With block splitting | 0 | 0 | 0.01661 |

**Live playback after the fix.** In Live 12.4.16 at 44.1 kHz, captured 28,047 blocks of 64 frames with the same pattern and 120 → 121 → 120 BPM change. Across ten two-bar wraps, including seven after returning to 120, the minimum left-channel peak in a wrap block was 0.4076 and the largest jump at a reported wrap was 0.0173. No block fell below 0.000001. This checks the reported cut during loop playback on this Mac.

## Platform checks

The native Windows x64 build runs the renderer and Win32 editor tests on Windows Server 2022. The archive includes a 64-bit Max external exporting `ext_main`. Test opening, saving and rendering a Set inside Live on Windows before release. The native editor tests cover preview labels and reject actions during host playback on both platforms.

## Routing

- Armed the instrument and played Live's computer MIDI keyboard while transport was stopped. The track produced audio.
- Routed a pattern using `.midichan(2).midi("Instrument")` to a second MIDI track via **MIDI From → 1-rustel → rustel**. Live recorded six notes at pitch 48 on successive beats 0–5. The receiver had no external output. The Max bridge handles MIDI in blocks. External hardware, precise intra-block timestamps and channel preservation through Live were not verified.
- Monitored all 16 additional stereo pairs at once from **Audio From → 1-rustel**. The receivers on 3/4 through 33/34 carried orbits 0–15, in order. With linear gain steps, peaks in dB were −58.4, −52.4, −48.9, −46.4, −44.4, −42.9, −41.5, −40.4, −39.3, −38.4, −37.6, −36.8, −36.1, −35.5, −34.9 and −34.3. Orbit 0 was silent with only orbit 15 playing, then passed orbit 0. The main pair passed the mix and the selected orbit 15.

## Regressions and limits

Live revealed a phasor held at beat boundaries, delayed beat reports and a stale phase on restart. The native tests replay these cases, verify seeks, measure a 100 ms tail, check MIDI note-on/off and compare two accelerated eight-bar renders across engine instances. With delayed tempo reports during a simulated 120 → 150 → 120 BPM change, audio sustained and all 51 MIDI attacks stayed on the grid. Loops starting at beats 0 and 5 retained their attacks with 1, 13, 25 or 63 frames left in the block after the wrap.

In separate 13-second callback tests, the three-part pattern above produced identical left-channel samples to clean timing controls under five simulated timing disturbances, including held phases and late tempo reports. Repeating the tests without the hi-hat gave the same result. Node tests check the generated patch and simulate Max UI interactions, including scrolling and cursor placement across wrapped text and Unicode.

A separate VST3 host probe matched the original parameters, audio on all 17 stereo pairs, onsets and state round trips. The VST3 did not expose the applied source and event ranges needed for the inline editor, so the device directly hosts the shared rustel engine.

In-Live coverage is limited to the tested Mac, built-in synths and a cached hi-hat sample. Edits compile asynchronously. Wait for the new pattern to play before freezing or exporting. The bridge uses the engine's real-time lookahead during faster-than-real-time rendering. Very long or dense renders and uncached sample packs remain unverified. The Max instrument takes MIDI input and does not expose the VST3's audio inputs.
