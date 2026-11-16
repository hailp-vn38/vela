#include <mutex>
#include <lvgl.h>
#include "esp_lvgl_port.h"
static std::recursive_mutex g_lock;
void lvgl_port_init(const lvgl_port_cfg_t*) {}
void lvgl_port_deinit() {}
lv_display_t* lvgl_port_add_disp(const lvgl_port_display_cfg_t*) { return nullptr; }
lv_display_t* lvgl_port_add_disp_rgb(const lvgl_port_display_cfg_t*, const lvgl_port_display_rgb_cfg_t*) { return nullptr; }
lv_display_t* lvgl_port_add_disp_dsi(const lvgl_port_display_cfg_t*, const lvgl_port_display_dsi_cfg_t*) { return nullptr; }
bool lvgl_port_lock(int) { g_lock.lock(); return true; }
void lvgl_port_unlock() { g_lock.unlock(); }

#define OGG(n) char sim_ogg_##n##_s[1] __asm__("_binary_" #n "_ogg_start"); char sim_ogg_##n##_e[1] __asm__("_binary_" #n "_ogg_end");
char sim_0_ogg_s[1] __asm__("_binary_0_ogg_start"); char sim_0_ogg_e[1] __asm__("_binary_0_ogg_end");
char sim_1_ogg_s[1] __asm__("_binary_1_ogg_start"); char sim_1_ogg_e[1] __asm__("_binary_1_ogg_end");
char sim_2_ogg_s[1] __asm__("_binary_2_ogg_start"); char sim_2_ogg_e[1] __asm__("_binary_2_ogg_end");
char sim_3_ogg_s[1] __asm__("_binary_3_ogg_start"); char sim_3_ogg_e[1] __asm__("_binary_3_ogg_end");
char sim_4_ogg_s[1] __asm__("_binary_4_ogg_start"); char sim_4_ogg_e[1] __asm__("_binary_4_ogg_end");
char sim_5_ogg_s[1] __asm__("_binary_5_ogg_start"); char sim_5_ogg_e[1] __asm__("_binary_5_ogg_end");
char sim_6_ogg_s[1] __asm__("_binary_6_ogg_start"); char sim_6_ogg_e[1] __asm__("_binary_6_ogg_end");
char sim_7_ogg_s[1] __asm__("_binary_7_ogg_start"); char sim_7_ogg_e[1] __asm__("_binary_7_ogg_end");
char sim_8_ogg_s[1] __asm__("_binary_8_ogg_start"); char sim_8_ogg_e[1] __asm__("_binary_8_ogg_end");
char sim_9_ogg_s[1] __asm__("_binary_9_ogg_start"); char sim_9_ogg_e[1] __asm__("_binary_9_ogg_end");
char sim_activation_ogg_s[1] __asm__("_binary_activation_ogg_start"); char sim_activation_ogg_e[1] __asm__("_binary_activation_ogg_end");
char sim_err_pin_ogg_s[1] __asm__("_binary_err_pin_ogg_start"); char sim_err_pin_ogg_e[1] __asm__("_binary_err_pin_ogg_end");
char sim_err_reg_ogg_s[1] __asm__("_binary_err_reg_ogg_start"); char sim_err_reg_ogg_e[1] __asm__("_binary_err_reg_ogg_end");
char sim_exclamation_ogg_s[1] __asm__("_binary_exclamation_ogg_start"); char sim_exclamation_ogg_e[1] __asm__("_binary_exclamation_ogg_end");
char sim_low_battery_ogg_s[1] __asm__("_binary_low_battery_ogg_start"); char sim_low_battery_ogg_e[1] __asm__("_binary_low_battery_ogg_end");
char sim_popup_ogg_s[1] __asm__("_binary_popup_ogg_start"); char sim_popup_ogg_e[1] __asm__("_binary_popup_ogg_end");
char sim_success_ogg_s[1] __asm__("_binary_success_ogg_start"); char sim_success_ogg_e[1] __asm__("_binary_success_ogg_end");
char sim_upgrade_ogg_s[1] __asm__("_binary_upgrade_ogg_start"); char sim_upgrade_ogg_e[1] __asm__("_binary_upgrade_ogg_end");
char sim_vibration_ogg_s[1] __asm__("_binary_vibration_ogg_start"); char sim_vibration_ogg_e[1] __asm__("_binary_vibration_ogg_end");
char sim_welcome_ogg_s[1] __asm__("_binary_welcome_ogg_start"); char sim_welcome_ogg_e[1] __asm__("_binary_welcome_ogg_end");
char sim_wificonfig_ogg_s[1] __asm__("_binary_wificonfig_ogg_start"); char sim_wificonfig_ogg_e[1] __asm__("_binary_wificonfig_ogg_end");
