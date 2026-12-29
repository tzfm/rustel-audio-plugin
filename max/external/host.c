// Max owns the object, its outlets and the DSP graph. A separate Rust handle
// owns the DSP state so messages never alias the audio callback's &mut Player.
#include "ext.h"
#include "ext_obex.h"
#include "z_dsp.h"

#include <limits.h>
#include <math.h>
#include <stdatomic.h>
#include <string.h>

#include "panel.h"

typedef struct {
    t_pxobject obj;
    rustel_bank *bank;
    rustel_audio *audio;
    void *status_out, *midi_out;
    t_clock *clock;
    void *editor;
    _Atomic double beat, tempo, tail, output;
    _Atomic int running, pattern, play, sync, route;
    _Atomic double loop_start, loop_length;
    _Atomic int loop_enabled;
    double sample_rate;
    long max_frames;
} instrument;

static t_class *rustel_class;

static void send_midi(instrument *x) {
    int byte;
    while ((byte = rustel_midi_out(x->bank)) >= 0)
        outlet_int(x->midi_out, byte);
}

static void render(t_object *object, t_object *chain, double **ins, long nin,
                   double **outs, long nout, long n, long flags, void *user) {
    instrument *x = (instrument *)object;
    transport t = {x->beat, x->tempo, x->tail, x->output, x->running,
                   x->pattern, x->play, x->sync, x->route,
                   x->loop_start, x->loop_length, x->loop_enabled};
    int result = -1;
    if (x->audio && !x->obj.z_disabled)
        result = rustel_render(x->audio, &t, ins[0], outs, nout, n);
    if (result < 0) {
        for (long i = 0; i < nout; ++i)
            memset(outs[i], 0, n * sizeof(double));
    }
    if (result > 0)
        clock_delay(x->clock, 0.);
}

static void dsp(instrument *x, t_object *chain, short *count, double rate,
                long max_frames, long flags) {
    if (!x->audio || rate != x->sample_rate || max_frames > x->max_frames) {
        rustel_release(x->audio);
        x->audio = rustel_prepare(x->bank, rate, max_frames);
        x->sample_rate = rate;
        x->max_frames = max_frames;
        if (!x->audio)
            object_error((t_object *)x, "could not prepare the rustel engine");
    }
    dsp_add64(chain, (t_object *)x, render, 0, NULL);
}

// Editor messages go back through the per-device v8ui bank so the
// playing code and the scores saved by pattr stay in sync.
static void editor_send(void *owner, const char *name, long slot, const char *text) {
    instrument *x = owner;
    t_atom a[2];
    atom_setlong(a, slot);
    if (text) atom_setsym(a + 1, gensym(text));
    outlet_anything(x->status_out, gensym(name), text ? 2 : slot ? 1 : 0, a);
}

// Max atoms are 64-bit on Win64, but C long is 32-bit there.
static long slot_number(t_atom *arg) {
    const t_atom_long slot = atom_getlong(arg);
    return slot >= 1 && slot <= 16 ? (long)slot : 0;
}

static void expand(instrument *x, t_symbol *selector, long argc, t_atom *argv) {
    if (argc < 12) return;
    const long slot = slot_number(argv);
    if (!slot) return;
    const t_atom_long offset = atom_getlong(argv + 1);
    const long caret = (long)CLAMP(offset, -1, LONG_MAX);
    double rgb[9];
    for (int i = 0; i < 9; ++i)
        rgb[i] = atom_getfloat(argv + i + 2);
    // If the click flushed an edit to this slot, argv still holds the
    // previous source. Keep the newer text (and its undo history).
    int edited = editor_poll(x->editor, slot, NULL, x, editor_send);
    const char *source = argc > 12 ? atom_getsym(argv + 12)->s_name : "";
    x->editor = editor_open(x->editor, slot, caret, rgb, edited ? NULL : source,
                            atom_getfloat(argv + 11));
    if (!x->editor) object_error((t_object *)x, "could not open the rustel editor");
}

static void collapse(instrument *x) {
    editor_poll(x->editor, x->pattern, NULL, x, editor_send);
    editor_close(x->editor);
}

static void code(instrument *x, t_symbol *selector, long argc, t_atom *argv) {
    if (argc == 1 || (argc == 2 && atom_gettype(argv + 1) == A_SYM)) {
        const long slot = slot_number(argv);
        if (!slot) return;
        const char *source = argc == 1 ? "" : atom_getsym(argv + 1)->s_name;
        rustel_code(x->bank, slot, source);
        editor_sync(x->editor, slot, source);
    } else {
        object_error((t_object *)x, "code needs a slot and one text symbol");
    }
}

static void midi(instrument *x, t_atom_long byte) {
    if (byte >= 0 && byte <= 255)
        rustel_midi(x->bank, (unsigned char)byte);
}

static void control(instrument *x, t_symbol *selector, long argc, t_atom *argv) {
    if (!argc)
        return;
    double v = atom_getfloat(argv);
    if (!isfinite(v))
        return;
    const char *name = selector->s_name;
    if (!strcmp(name, "beat")) x->beat = v;
    else if (!strcmp(name, "tempo")) x->tempo = v;
    else if (!strcmp(name, "running")) x->running = v != 0.;
    else if (!strcmp(name, "loop_start")) x->loop_start = v;
    else if (!strcmp(name, "loop_length")) x->loop_length = v;
    else if (!strcmp(name, "loop_enabled")) x->loop_enabled = v != 0.;
    else if (!strcmp(name, "sync")) x->sync = v != 0.;
    else if (!strcmp(name, "play")) x->play = v != 0.;
    else if (!strcmp(name, "preview")) rustel_preview(x->bank, v != 0.);
    else if (!strcmp(name, "pattern")) x->pattern = CLAMP(v, 1, 16);
    else if (!strcmp(name, "tail")) x->tail = CLAMP(v, 0, 8001);
    else if (!strcmp(name, "output")) x->output = CLAMP(v, -60, 6);
    else if (!strcmp(name, "route")) x->route = CLAMP(v, 0, 16);
}

static void poll(instrument *x) {
    report info = {0};
    const long slot = x->pattern;
    rustel_report(x->bank, slot, &info);
    // Feedback still belongs to the old source until the editor flushes.
    if (editor_pending(x->editor, slot)) {
        info.error[0] = 0;
        info.count = 0;
    }
    t_atom a[128];
    atom_setlong(a, info.running);
    atom_setfloat(a + 1, info.beat);
    atom_setfloat(a + 2, info.tempo);
    atom_setlong(a + 3, info.host_running);
    atom_setlong(a + 4, info.previewing);
    atom_setlong(a + 5, info.tailing);
    atom_setlong(a + 6, editor_visible(x->editor));
    outlet_anything(x->status_out, gensym("state"), 7, a);
    for (int i = 0; i < 16; ++i)
        atom_setfloat(a + i, info.meters[i]);
    outlet_anything(x->status_out, gensym("meters"), 16, a);
    for (int i = 0; i < info.count; ++i)
        atom_setlong(a + i, info.ranges[i]);
    outlet_anything(x->status_out, gensym("highlight"), info.count, a);
    if (info.error[0]) {
        atom_setsym(a, gensym(info.error));
        outlet_anything(x->status_out, gensym("error"), 1, a);
    }
    // The panel may synchronously send a toggle or change slots. Deliver
    // the current transport and the original slot's highlights first.
    editor_poll(x->editor, slot, &info, x, editor_send);
}

static void destroy(instrument *x) {
    dsp_free(&x->obj);
    editor_free(x->editor);
    if (x->clock) object_free(x->clock);
    rustel_release(x->audio);
    rustel_free(x->bank);
}

static void *create(t_atom_long orbits) {
    instrument *x = object_alloc(rustel_class);
    if (!x) return NULL;
    dsp_setup(&x->obj, 1);
    x->obj.z_misc |= Z_NO_INPLACE;
    x->midi_out = intout((t_object *)x);
    x->status_out = outlet_new((t_object *)x, NULL);
    for (int i = 0; i < 2 + 2 * CLAMP(orbits, 0, 16); ++i)
        outlet_new((t_object *)x, "signal");
    x->beat = x->tempo = 0.;
    x->loop_start = x->loop_length = 0.;
    x->loop_enabled = 0;
    x->tail = 100.;
    x->output = -6.;
    x->running = x->route = 0;
    x->pattern = x->play = x->sync = 1;
    x->audio = NULL;
    x->editor = NULL;
    x->clock = clock_new(x, (method)send_midi);
    x->bank = rustel_new();
    if (!x->bank || !x->clock) {
        object_free(x);
        return NULL;
    }
    return x;
}

void ext_main(void *module) {
    t_class *c = class_new("rustel.player~", (method)create, (method)destroy,
                           sizeof(instrument), NULL, A_DEFLONG, 0);
    class_addmethod(c, (method)dsp, "dsp64", A_CANT, 0);
    class_addmethod(c, (method)poll, "poll", 0);
    class_addmethod(c, (method)expand, "expand", A_GIMME, 0);
    class_addmethod(c, (method)collapse, "collapse", 0);
    class_addmethod(c, (method)code, "code", A_GIMME, 0);
    class_addmethod(c, (method)midi, "midi", A_LONG, 0);
    class_addmethod(c, (method)control, "anything", A_GIMME, 0);
    class_dspinit(c);
    class_register(CLASS_BOX, c);
    rustel_class = c;
}
