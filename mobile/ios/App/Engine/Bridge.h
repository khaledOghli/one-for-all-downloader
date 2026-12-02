#pragma once
#include <stdbool.h>
#include "../../../lame/include/lame.h"

// What Python may ask of the app. Strings handed back are freed by the bridge.
typedef struct {
    void (*emit)(const char *json);
    char *(*javascript)(const char *code);
    bool (*canceled)(const char *id);
} OFAHost;

// Starts Python. Returns NULL, or why it did not start.
const char *ofa_start(OFAHost host, const char *home, const char *paths, const char *cache);
// engine.<name>(json), on the thread that started Python. The caller frees the result.
char *ofa_call(const char *name, const char *json);
