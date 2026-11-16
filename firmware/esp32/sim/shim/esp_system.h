#pragma once
#include <cstdio>
#include <cstdlib>
[[noreturn]] inline void esp_system_abort(const char* m) { fprintf(stderr, "abort: %s\n", m); abort(); }
