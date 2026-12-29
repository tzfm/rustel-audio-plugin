// Exercise the exact native callback that MSP uses, with no Live installation.
// Signal vectors cross beat boundaries. Timing and routing are checked in audio.
#include "bridge.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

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
    report state = {0};
    rustel_report(h->bank, 1, &state);
    CHECK(!state.error[0] && state.running && state.count > 0);
    CHECK(state.meters[1] > .01);
    CHECK(fabs(state.tempo - bpm) < .001);
    CHECK(state.beat > 3.9 && state.beat < 4.);
    printf("%d BPM: 4 attacks spaced by %d samples, highlighted, orbit 1 peak %.4f\n",
            bpm, quarter, state.meters[1]);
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
    const struct timespec poll = {0, 25000000};
    h->t.pattern = 4;
    h->t.play = h->t.running = 1;
    // Use a slot that was empty at DSP setup and a distinct, isolated stem.
    rustel_code(h->bank, 4, "note(\"c4*4\").s(\"sine\").orbit(5)");
    for (int i = 0; i < 160; ++i) {
        block(h, 0, vector);
        if (peak(h->samples[12], vector) > .01) {
            report r = {0};
            rustel_report(h->bank, 4, &r);
            if (r.count && !r.error[0]) {
                puts("A code edit in an empty slot started audio on orbit 5.");
                return;
            }
        }
        nanosleep(&poll, NULL);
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
    rustel_code(h.bank, 2, "note(\"c4*4\").s(\"sine\").orbit(15).gain(.3)");
    rustel_code(h.bank, 3, "note(\"c3*4\").midichan(2).midi(\"Instrument\")");
    h.audio = rustel_prepare(h.bank, rate, vector);
    CHECK(h.audio);
    block(&h, 0, vector);
    CHECK(peak(h.samples[0], vector) == 0.);
    clock_check(&h, 120);
    clock_check(&h, 150);
    restart_check(&h, 120);
    restart_check(&h, 150);
    phasor_check(&h);
    seek_check(&h);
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
