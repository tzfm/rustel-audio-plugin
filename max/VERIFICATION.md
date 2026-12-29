# Live verification

Tested locally on an Apple M1 Max running native arm64 Live 12 Suite 12.4.6 with bundled Max 9.1.5 and working Max for Live access. Audio ran at 48 kHz with a 256-sample device buffer. The bridge also sees shorter MSP vectors.

## In Live

| Check | Observed result |
| --- | --- |
| First instrument | Before expanding the UI, saved with Output at −7 dB and reopened the Set. The 120 BPM offline render had 192,000 stereo frames over two bars. All eight attacks crossed 0.002 within 13 samples of the quarter-note grid. |
| Code and state | Typed `note("e4 d4 a3 g3").s("sine").orbit(15).gain(.3)` in Pattern 3, clicked Apply, saved and reopened. The code, active-note highlights and orbit 15 meter returned. |
| Transport | The device Stop control silenced the pattern with Live still playing. Enabling Play restored it. Seeking to bar two selected the second automated value. A two-bar loop wrapped to the first value. |
| Pattern automation | The 150 BPM offline export switched from Pattern 1 to 3 at the bar line. Quarter-note fundamentals were 131, 196, 311, 233 Hz in bar one and 330, 294, 220, 196 Hz in bar two. |
| Output automation | Switched from −6 dB to −18 dB at bar two. The last three quarter-note peaks fell by 12.00 dB relative to the corresponding first-bar peaks. Normalization was off. |
| Freeze and unfreeze | Froze the automated orbit 15 track after a playback stop. The first 153,600 stereo frames differed from the 24-bit export by at most 1.77 × 10⁻⁷ in full-scale units. Unfreeze restored the device. |
| Final example | Opened the portable Set using project-relative paths. Live showed Pattern 1, Mix, −6 dB and loop enabled. The normalized WAV contained 153,600 stereo frames at 150 BPM with all eight expected notes. Restored the original Normalize setting. |

The generator stays active as long as Live runs and Play is enabled. Live's freeze file included additional tail audio, with signal on all 168 quarter notes. Use a fixed render length or automate Play off to bound the phrase.

## Routing

- Armed the instrument and played Live's computer MIDI keyboard while transport was stopped. The track produced audio.
- Routed a pattern using `.midichan(2).midi("Instrument")` to a second MIDI track via **MIDI From → 1-rustel → rustel**. Live recorded six notes at pitch 48 on successive beats 0–5. The receiver had no external output. The Max bridge handles MIDI in blocks. External hardware, precise intra-block timestamps and channel preservation through Live were not verified.
- Monitored all 16 additional stereo pairs at once from **Audio From → 1-rustel**. The receivers on 3/4 through 33/34 carried orbits 0–15, in order. With linear gain steps, peaks in dB were −58.4, −52.4, −48.9, −46.4, −44.4, −42.9, −41.5, −40.4, −39.3, −38.4, −37.6, −36.8, −36.1, −35.5, −34.9 and −34.3. Orbit 0 was silent with only orbit 15 playing, then passed orbit 0. The main pair passed the mix and the selected orbit 15.

## Regressions and limits

Live revealed a phasor held at beat boundaries, delayed beat reports and a stale phase on restart. The native tests replay these cases, verify seek and loop behavior, measure a 100 ms tail, check MIDI note-on/off and compare two accelerated eight-bar renders across engine instances. Six Node tests check the generated patch and display behavior with a simulated Max UI.

A separate VST3 host probe matched the original parameters, audio on all 17 stereo pairs, onsets and state round trips. The VST3 did not expose the applied source and event ranges needed for the inline editor, so the device directly hosts the shared rustel engine.

Coverage is limited to the tested Mac and built-in synth patterns. Edits compile asynchronously. Wait for the new pattern to play before freezing or exporting. The bridge uses the engine's real-time lookahead during faster-than-real-time rendering. Very long or dense renders and uncached sample packs remain unverified. The Max instrument takes MIDI input and does not expose the VST3's audio inputs.
