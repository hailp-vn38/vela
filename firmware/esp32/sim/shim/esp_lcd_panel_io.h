#pragma once
#include "esp_err.h"
typedef void* esp_lcd_panel_io_handle_t;
inline esp_err_t esp_lcd_panel_io_del(esp_lcd_panel_io_handle_t) { return ESP_OK; }
