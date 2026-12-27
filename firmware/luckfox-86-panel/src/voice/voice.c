#include "driver.h"

static const voice_driver_t *driver = &session_driver;

void voice_use(const voice_driver_t *d) { driver = d; }

void voice_tap(void) { driver->tap(); }
bool voice_speak(const char *text) { return driver->speak(text); }
bool voice_read(char (*text)[SPEAK_MAX], int n) { return driver->read(text, n); }
void voice_read_skip(void) { driver->read_skip(); }
void voice_read_stop(void) { driver->read_stop(); }
int  voice_level(void) { return driver->level(); }
bool voice_tap_only(void) { return driver->tap_only(); }
