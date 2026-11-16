#pragma once
#include <lvgl.h>
#include <cstdint>
#include "esp_lcd_panel_io.h"
#include "esp_lcd_panel_ops.h"
struct lvgl_port_cfg_t { int task_priority; int task_affinity; int timer_period_ms; };
#define ESP_LVGL_PORT_INIT_CONFIG() lvgl_port_cfg_t{4, -1, 5}
struct lvgl_port_display_cfg_t {
    esp_lcd_panel_io_handle_t io_handle; esp_lcd_panel_handle_t panel_handle; void* control_handle;
    uint32_t buffer_size; bool double_buffer; uint32_t trans_size; uint32_t hres; uint32_t vres; bool monochrome;
    struct { bool swap_xy, mirror_x, mirror_y; } rotation; lv_color_format_t color_format;
    struct { unsigned buff_dma:1, buff_spiram:1, sw_rotate:1, swap_bytes:1, full_refresh:1, direct_mode:1; } flags;
};
struct lvgl_port_display_rgb_cfg_t { struct { unsigned bb_mode:1, avoid_tearing:1; } flags; };
struct lvgl_port_display_dsi_cfg_t { struct { unsigned avoid_tearing:1; } flags; };
void lvgl_port_init(const lvgl_port_cfg_t*);
void lvgl_port_deinit();
lv_display_t* lvgl_port_add_disp(const lvgl_port_display_cfg_t*);
lv_display_t* lvgl_port_add_disp_rgb(const lvgl_port_display_cfg_t*, const lvgl_port_display_rgb_cfg_t*);
lv_display_t* lvgl_port_add_disp_dsi(const lvgl_port_display_cfg_t*, const lvgl_port_display_dsi_cfg_t*);
bool lvgl_port_lock(int timeout_ms);
void lvgl_port_unlock();
