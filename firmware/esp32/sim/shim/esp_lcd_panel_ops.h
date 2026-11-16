#pragma once
#include "esp_err.h"
typedef void* esp_lcd_panel_handle_t;
inline esp_err_t esp_lcd_panel_del(esp_lcd_panel_handle_t) { return ESP_OK; }
inline esp_err_t esp_lcd_panel_draw_bitmap(esp_lcd_panel_handle_t, int, int, int, int, const void*) { return ESP_OK; }
inline esp_err_t esp_lcd_panel_disp_on_off(esp_lcd_panel_handle_t, bool) { return ESP_OK; }
