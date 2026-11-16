#pragma once
#include <cstdio>
#include <cstdlib>
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERR_NOT_SUPPORTED 0x10C
#define ESP_ERROR_CHECK(x) do { esp_err_t e__ = (x); if (e__ != ESP_OK) { fprintf(stderr, "ESP_ERROR_CHECK failed: %d at %s:%d\n", e__, __FILE__, __LINE__); abort(); } } while (0)
