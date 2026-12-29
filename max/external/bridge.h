#pragma once
#include <stdint.h>

typedef struct rustel_bank rustel_bank;
typedef struct rustel_audio rustel_audio;

typedef struct {
    double beat, tempo, tail, output;
    int32_t running, pattern, play, sync, route;
    double loop_start, loop_length;
    int32_t loop_enabled;
} transport;

typedef struct {
    double beat, tempo;
    int32_t running, host_running, previewing, tailing, count;
    float meters[16];
    int32_t ranges[128];
    char error[512];
} report;

#ifdef __cplusplus
extern "C" {
#endif

extern rustel_bank *rustel_new(void);
extern void rustel_free(rustel_bank *);
extern rustel_audio *rustel_prepare(rustel_bank *, double, long);
extern void rustel_release(rustel_audio *);
extern int rustel_render(rustel_audio *, const transport *, const double *, double **, long, long);
extern void rustel_code(rustel_bank *, long, const char *);
extern void rustel_preview(rustel_bank *, int32_t);
extern void rustel_midi(rustel_bank *, unsigned char);
extern int rustel_midi_out(rustel_bank *);
extern void rustel_report(rustel_bank *, long, report *);

#ifdef __cplusplus
}
#endif
