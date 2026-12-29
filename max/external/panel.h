#pragma once
#include "bridge.h"

#ifdef __cplusplus
extern "C" {
#endif

// Only call from the low priority UI queue. No editor is allocated until
// the user expands a score. Events are delivered back to the owning patch.
typedef void (*editor_event)(void *, const char *, long, const char *);
void *editor_open(void *editor, long slot, long caret, double rgb[9], const char *source, double y);
void editor_sync(void *editor, long slot, const char *source);
// Wait for a typing pause before handing a draft to the compiler. Its
// 650 ms edit delay brings the total quiet period to about two seconds.
enum { EDIT_IDLE_MS = 1350 };
int editor_pending(void *editor, long slot);
// Returns true if the requested slot was just committed.
int editor_poll(void *editor, long slot, const report *info, void *owner, editor_event send);
int editor_visible(void *editor);
void editor_close(void *editor);
void editor_free(void *editor);

#ifdef __cplusplus
}
#endif
