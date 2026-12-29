// Exercise the exact native callback that MSP uses, with no Live installation.
// Signal vectors cross beat boundaries. Timing and routing are checked in audio.
#include "bridge.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif

static void sleep_ms(unsigned ms) {
#ifdef _WIN32
    Sleep(ms);
#else
    const struct timespec delay = {ms / 1000, (ms % 1000) * 1000000L};
    nanosleep(&delay, NULL);
#endif
}

#define CHECK(condition) do { if (!(condition)) { \
    fprintf(stderr, "%d: failed %s\n", __LINE__, #condition); exit(1); \
} } while (0)

enum { rate = 48000, vector = 128, channels = 34 };
typedef struct {
    rustel_bank *bank;
    rustel_audio *audio;
    double samples[channels][vector];
    transport t;
} harness;

static void block(harness *h, long frame, long n) {
    double phase[vector], *outs[channels];
    for (int i = 0; i < channels; ++i)
        outs[i] = h->samples[i];
    h->t.beat = frame / h->t.tempo;
    for (int i = 0; i < n; ++i)
        phase[i] = h->t.running ? fmod((frame + i) / h->t.tempo, 1.) : 0.;
    CHECK(rustel_render(h->audio, &h->t, phase, outs, channels, n) >= 0);
}

static double peak(double *v, long n) {
    double result = 0.;
    for (long i = 0; i < n; ++i) {
        CHECK(isfinite(v[i]));
        result = fmax(fabs(v[i]), result);
    }
    return result;
}

static report status(harness *h) {
    report r = {0};
    rustel_report(h->bank, h->t.pattern, &r);
    return r;
}

static void preview_check(harness *h) {
    const transport saved = h->t;
    enum { quarter = 19200, parked = 9 * quarter };
    h->t.tempo = quarter;
    h->t.play = h->t.sync = h->t.running = 0;
    // The local audition ignores the automation gate and the parked beat.
    rustel_preview(h->bank, 1);
    block(h, parked, vector);
    report r = status(h);
    CHECK(r.running && r.previewing && !r.host_running && r.beat == 0.);
    CHECK(r.tempo == 150. && peak(h->samples[0], vector) > .01);
    rustel_preview(h->bank, 1);
    for (int i = vector; i <= quarter; i += vector)
        block(h, parked, vector);
    CHECK(fabs(status(h).beat - 1.) < 1e-9);
    CHECK(peak(h->samples[0], vector) > .01);
    rustel_preview(h->bank, 0);
    block(h, parked, vector);
    r = status(h);
    CHECK(!r.running && !r.previewing && r.tailing);
    CHECK(peak(h->samples[0], vector) > .01);
    // Repeating stop cuts the release with a click-safe 3 ms fade.
    rustel_preview(h->bank, 0);
    block(h, parked, vector);
    block(h, parked, vector);
    CHECK(peak(h->samples[0], 16) > 0. && peak(h->samples[0] + 16, vector - 16) == 0.);
    CHECK(!status(h).tailing);
    // Host takeover must not leak released preview audio into a muted bounce.
    rustel_preview(h->bank, 1);
    block(h, parked, vector);
    CHECK(status(h).beat == 0.);
    rustel_preview(h->bank, 0);
    block(h, parked, vector);
    h->t.running = h->t.sync = 1;
    block(h, 0, vector);
    r = status(h);
    CHECK(r.host_running && !r.previewing && !r.running && !r.tailing);
    CHECK(peak(h->samples[0], vector) == 0.);
    rustel_preview(h->bank, 1);
    block(h, vector, vector);
    // A click just before Live stops must not start a queued preview.
    rustel_preview(h->bank, 1);
    h->t.running = 0;
    block(h, parked, vector);
    CHECK(!status(h).running && peak(h->samples[0], vector) == 0.);
    rustel_preview(h->bank, 1);
    block(h, parked, vector);
    h->t.running = h->t.play = 1;
    block(h, parked, vector);
    r = status(h);
    CHECK(r.host_running && !r.previewing && r.running && r.beat == 9.);
    CHECK(peak(h->samples[0], vector) > .01);
    h->t = saved;
    for (int i = 0; i < 40; ++i)
        block(h, 0, vector);
    CHECK(!status(h).running && peak(h->samples[0], vector) == 0.);
    puts("Stopped preview, restart, tail cut, muted bounce and Live takeover passed.");
}

// Ramp the tempo with one-vector-late BPM messages and jitter the phase.
// A seek would cut the sustained voice and retrigger MIDI note chasing.
static void tempo_check(harness *h) {
    const transport saved = h->t;
    double phase[vector], *outs[] = {h->samples[0], h->samples[1]};
    double beat = 0., span = 64. / 24000., previous_bpm = 120.;
    h->t.running = 1;
    h->t.pattern = 6;
    int notes = 0;
    for (int i = 0; i < 4096; ++i) {
        const int n = i % 7 == 5 ? 128 : 64;
        const double bpm = i < 37 ? 120. : i < 50 ? 120. + (i - 37) * 30. / 13.
            : i < 111 ? 150. : i < 129 ? 150. - (i - 111) * 30. / 18. : 120.;
        const double step = bpm / (rate * 60.);
        h->t.tempo = previous_bpm;
        h->t.beat = beat - span;
        previous_bpm = bpm;
        span = n * step;
        const double jitter = i % 73 == 55 ? (i % 2 ? .97 : -.97) * span : 0.;
        for (int j = 0; j < n; ++j) {
            phase[j] = fmod(beat + jitter + j * step, 1.);
            if (beat > .5 && fabs(beat - round(beat)) <= span * .82)
                phase[j] = 1.000000000000003;
        }
        CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, n) >= 0);
        CHECK(fabs(status(h).beat - beat) < step * .001);
        CHECK(peak(outs[0], n) > .0001);
        int on = 0, byte;
        while ((byte = rustel_midi_out(h->bank)) >= 0)
            on += byte == 0x91;
        CHECK(on == (notes * .25 <= beat + (n - 1 + 1e-6) * step));
        notes += on;
        beat += span;
    }
    h->t = saved;
    block(h, 0, vector);
    while (rustel_midi_out(h->bank) >= 0) {}
    printf("120 to 150 to 120 BPM: sustained audio and all %d MIDI attacks stayed on grid.\n", notes);
}

static void clock_check(harness *h, int bpm) {
    const int quarter = rate * 60 / bpm;
    h->t.tempo = quarter;
    h->t.running = 1;
    int attacks = 0, below = 0;
    for (int start = 0; start < 4 * quarter; start += vector) {
        int n = 4 * quarter - start;
        if (n > vector) n = vector;
        block(h, start, n);
        for (int j = 0; j < n; ++j) {
            int frame = start + j;
            if (fabs(h->samples[0][j]) > .01) {
                if (!attacks || below > 1000) {
                    CHECK(abs(frame - quarter * attacks) < 50);
                    attacks++;
                }
                below = 0;
            } else {
                below++;
            }
        }
    }
    CHECK(attacks == 4);
    report state = status(h);
    // The first poll consumes the peak. Highlight metadata is published
    // under a nonblocking lock, so the UI may get it on a later poll.
    const float orbit = state.meters[1];
    CHECK(orbit > .01);
    for (int i = 0; i < 50 && !state.error[0] && !state.count; ++i) {
        sleep_ms(1);
        state = status(h);
    }
    CHECK(!state.error[0] && state.running && state.count > 0);
    CHECK(fabs(state.tempo - bpm) < .001);
    CHECK(state.beat > 3.9 && state.beat < 4.);
    printf("%d BPM: 4 attacks spaced by %d samples, highlighted, orbit 1 peak %.4f\n",
            bpm, quarter, orbit);
}

static void phasor_check(harness *h) {
    // Max may start each 64-frame ramp one sample ahead. A tiny phase
    // rounding error at the vector seam must not lose the next attack.
    enum { n = 64, quarter = 24000 };
    h->t.tempo = 120.; // Live 12 reports BPM directly.
    double phase[n], *outs[] = {h->samples[0], h->samples[1]};
    for (int beat = 0; beat < 8; ++beat) {
        double level = 0.;
        for (int i = 0; i < quarter; i += n) {
            h->t.beat = beat + (double)(i - n) / quarter;
            double lead = i == quarter - n ? .9999 : 1.;
            for (int j = 0; j < n; ++j)
                phase[j] = fmod((i + j + lead) / quarter, 1.);
            // Recorded in Live at vectors 375, 1125 and 1500.
            if (i == 0 && (beat == 1 || beat == 3 || beat == 4)) {
                for (int j = 0; j < n; ++j)
                    phase[j] = 1.000000000000003;
            }
            CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, n) >= 0);
            level = fmax(level, peak(outs[0], n));
        }
        CHECK(level > .01);
    }
    h->t.tempo = quarter;
    puts("All eight attacks survived flat phasors and jitter at 64-frame boundaries.");
}

// Live's first vector after a stop can retain the old phase. These
// positions came from an export and a subsequent freeze in Live 12.
static void restart_check(harness *h, int bpm) {
    enum { n = 64 };
    const double quarter = rate * 60. / bpm;
    const double stale[] = {0.866666666666667, 0.506666666666667};
    double phase[n], *outs[] = {h->samples[0], h->samples[1]};
    h->t.tempo = bpm;
    for (int pass = 0; pass < 2; ++pass) {
        h->t.beat = 0.;
        h->t.running = 0;
        for (int j = 0; j < n; ++j)
            phase[j] = stale[pass];
        CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, n) >= 0);
        h->t.running = 1;
        for (int i = 0; i < 2; ++i) {
            h->t.beat = (i - 1) * n / quarter;
            if (i)
                for (int j = 0; j < n; ++j)
                    phase[j] = (n + j) / quarter;
            CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, n) >= 0);
            report state = {0};
            rustel_report(h->bank, 1, &state);
            CHECK(fabs(state.beat - i * n / quarter) < 1e-9);
            CHECK(peak(outs[0], n) > .01);
        }
    }
    printf("%d BPM: export and freeze retained the first attack after stopping.\n", bpm);
}

// After a tempo change the loop can wrap partway through a 64-frame
// vector. Live sends the new PPQ on the following vector. Compare the
// full attack against a normal start, including both subsequent vectors.
static void loop_check(harness *h) {
    enum { n = 64, quarter = rate / 2 };
    const transport saved = h->t;
    const int overruns[] = {1, 13, 25, 63};
    double phase[n], *outs[] = {h->samples[0], h->samples[1]};
    for (int pass = 0; pass < 2; ++pass) {
        // The second loop returns to G3 instead of the C3 at its end.
        const int start = pass ? 5 : 0, length = pass ? 7 : 8;
        double attack[3 * n];
        h->t.tempo = quarter;
        h->t.loop_enabled = 0;
        for (int i = 0; i < 3; ++i) {
            block(h, start * quarter + i * n, n);
            memcpy(attack + i * n, outs[0], n * sizeof(double));
        }
        CHECK(peak(attack, n) > .01);
        h->t.tempo = 120.;
        h->t.loop_enabled = 1;
        h->t.loop_start = start;
        h->t.loop_length = length;
        for (size_t i = 0; i < sizeof overruns / sizeof *overruns; ++i) {
            // Two complete vectors establish the fractional beat before
            // the crossing, including the one-sample-before case.
            for (int v = -3; v <= 1; ++v) {
                const int frame = v * n + overruns[i];
                const int base = frame < 0 ? start + length : start;
                h->t.beat = base + (double)(frame - n) / quarter;
                for (int j = 0; j < n; ++j)
                    phase[j] = fmod(base + (double)(frame + j) / quarter, 1.);
                CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, n) >= 0);
                for (int j = 0; j < n; ++j) {
                    const int at = frame + j;
                    CHECK(fabs(outs[0][j] - (at < 0 ? 0. : attack[at])) < 1e-6);
                }
                if (frame >= 0) {
                    CHECK(fabs(status(h).beat - start - (double)frame / quarter) < 1e-9);
                    CHECK(peak(outs[0], n) > .01);
                }
            }
        }
    }
    h->t = saved;
    puts("Loop starts at beats 0 and 5 retained attacks across 1, 13, 25 and 63 frame overruns.");
}

static void seek_check(harness *h) {
    // PPQ can arrive one vector late. Use the phase signal across the beat.
    double phase[vector], *outs[] = {h->samples[0], h->samples[1]};
    for (int pass = 0; pass < 2; ++pass) {
        const double to = pass ? 0. : 23.;
        for (int i = 0; i < vector; ++i)
            phase[i] = i / h->t.tempo;
        h->t.beat = to - vector / h->t.tempo;
        CHECK(rustel_render(h->audio, &h->t, phase, outs, 2, vector) >= 0);
        report state = {0};
        rustel_report(h->bank, 1, &state);
        CHECK(state.beat == to);
        CHECK(peak(outs[0], vector) > .01);
    }
    puts("Seek and loop landed on the intended beats with delayed PPQ.");
}

static void edit_check(harness *h) {
    h->t.pattern = 4;
    h->t.play = h->t.running = 1;
    // Use a slot that was empty at DSP setup and a distinct, isolated stem.
    rustel_code(h->bank, 4, "note(\"c4*4\").s(\"sine\").orbit(5)");
    for (int i = 0; i < 160; ++i) {
        // Seek to successive quarter notes while waiting for the edit.
        block(h, (i % 4) * 24000, vector);
        if (peak(h->samples[12], vector) > .01) {
            report r = {0};
            rustel_report(h->bank, 4, &r);
            if (r.count && !r.error[0]) {
                puts("A code edit in an empty slot started audio on orbit 5.");
                return;
            }
        }
        sleep_ms(25);
    }
    CHECK(0 && "timed out waiting for the edited pattern");
}

// Feed consecutive vectors without waiting for wall time, as during export.
// Reopen a fresh engine with the stored score and compare rendered samples.
static void offline_check(void) {
    enum { quarter = 24000, beats = 32, frames = quarter * beats };
    const char *source = "note(\"c3 g3 eb4 bb3\").s(\"sine\").decay(.12).sustain(0).gain(.4).orbit(0)";
    double *audio = calloc(frames, sizeof(*audio));
    CHECK(audio);
    for (int reopen = 0; reopen < 2; ++reopen) {
        harness h = {.bank = rustel_new(), .t = {.tempo = quarter, .pattern = 5,
            .play = 1, .sync = 1, .running = 1, .output = -6, .tail = 100}};
        CHECK(h.bank);
        rustel_code(h.bank, 5, source);
        h.audio = rustel_prepare(h.bank, rate, vector);
        CHECK(h.audio);
        for (int start = 0; start < frames; start += vector) {
            block(&h, start, vector);
            if (reopen)
                CHECK(!memcmp(audio + start, h.samples[0], sizeof h.samples[0]));
            else
                memcpy(audio + start, h.samples[0], sizeof h.samples[0]);
        }
        rustel_release(h.audio);
        rustel_free(h.bank);
    }
    for (int i = 0; i < beats; ++i) {
        CHECK(peak(audio + i * quarter, 500) > .01);
        CHECK(peak(audio + i * quarter + quarter - 500, 500) < .001);
    }
    free(audio);
    puts("Accelerated render matched after reopening. All 32 attacks present across eight bars.");
}

int main(void) {
    harness h = {.bank = rustel_new(), .t = {.tempo = 24000, .pattern = 1,
        .play = 1, .sync = 1, .output = -6, .tail = 100}};
    CHECK(h.bank);
    CHECK(!rustel_prepare(h.bank, 0, vector));
    CHECK(!rustel_prepare(h.bank, rate, 0));
    rustel_code(h.bank, 2, "note(\"c4*4\").s(\"sine\").orbit(15).gain(.3)");
    rustel_code(h.bank, 3, "note(\"c3*4\").midichan(2).midi(\"Instrument\")");
    rustel_code(h.bank, 6, "$: note(\"c3*4\").s(\"sine\").sustain(1).gain(.3)\n"
                            "$: note(\"c3*16\").midichan(2).midi(\"Instrument\")");
    h.audio = rustel_prepare(h.bank, rate, vector);
    CHECK(h.audio);
    CHECK(rustel_render(h.audio, &h.t, NULL, NULL, channels, vector) < 0);
    report reused = {.count = 128, .error = "stale"};
    rustel_report(h.bank, 1, &reused);
    CHECK(!reused.count && !reused.error[0]);
    block(&h, 0, vector);
    CHECK(peak(h.samples[0], vector) == 0.);
    preview_check(&h);
    tempo_check(&h);
    clock_check(&h, 120);
    clock_check(&h, 150);
    restart_check(&h, 120);
    restart_check(&h, 150);
    phasor_check(&h);
    loop_check(&h);
    seek_check(&h);
    h.t.running = 0;
    block(&h, 0, vector);
    h.t.running = 1;
    h.t.pattern = 2;
    h.t.route = 16;
    block(&h, 0, vector);
    CHECK(peak(h.samples[32], vector) > .01);
    CHECK(peak(h.samples[2], vector) == 0.);
    CHECK(!memcmp(h.samples[0], h.samples[32], sizeof h.samples[0]));
    h.t.play = 0;
    block(&h, vector, vector);
    CHECK(peak(h.samples[0], vector) > .01);
    for (int i = 2; i <= 38; ++i)
        block(&h, i * vector, vector);
    // 100 ms at 48 kHz ends exactly halfway through the 38th vector.
    CHECK(peak(h.samples[0], 64) > 0.);
    CHECK(peak(h.samples[0] + 64, 64) == 0.);
    h.t.play = 1;
    block(&h, 0, vector);
    CHECK(peak(h.samples[0], vector) > .01);
    puts("Play automation stopped on a 100 ms tail and resumed on the next cue.");
    h.t.output = -60.;
    for (int i = 1; i <= 8; i++)
        block(&h, i * vector, vector);
    CHECK(peak(h.samples[0], vector) == 0.);
    h.t.output = -6.;
    h.t.route = 0;
    h.t.pattern = 3;
    block(&h, 0, vector);
    CHECK(rustel_midi_out(h.bank) == 0x91);
    CHECK(rustel_midi_out(h.bank) == 48);
    CHECK(rustel_midi_out(h.bank) > 0);
    h.t.play = 0;
    block(&h, vector, vector);
    CHECK(rustel_midi_out(h.bank) == 0x81);
    h.t.pattern = 2;
    h.t.running = 0;
    for (int i = 0; i < 16; ++i)
        block(&h, 0, vector);
    CHECK(peak(h.samples[0], vector) == 0.);
    rustel_midi(h.bank, 0x91);
    rustel_midi(h.bank, 60);
    rustel_midi(h.bank, 100);
    block(&h, 0, vector);
    CHECK(peak(h.samples[0], vector) > .01);
    rustel_midi(h.bank, 0x81);
    rustel_midi(h.bank, 60);
    rustel_midi(h.bank, 0);
    block(&h, 0, vector);
    edit_check(&h);
    rustel_release(h.audio);
    rustel_free(h.bank);
    puts("Slot switch, orbit 15, output automation, MIDI input and MIDI note-on/off passed.");
    offline_check();
}
