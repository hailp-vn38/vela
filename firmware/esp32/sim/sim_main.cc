// PC simulator for the device LCD UI: compiles the real LcdDisplay/LvglDisplay
// code against ESP-IDF shims and renders into an SDL2 window.
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <SDL2/SDL.h>
#include "application.h"
#include "board.h"
#include "lcd_display.h"
#include "lvgl_theme.h"
#include "esp_lvgl_port.h"

#ifndef SIM_WIDTH
#define SIM_WIDTH 240
#define SIM_HEIGHT 320
#endif

class SimLcdDisplay : public LcdDisplay {
public:
    SimLcdDisplay() : LcdDisplay(nullptr, nullptr, SIM_WIDTH, SIM_HEIGHT) {
        lv_init();
        lv_tick_set_cb([]() -> uint32_t { return SDL_GetTicks(); });
        display_ = lv_sdl_window_create(SIM_WIDTH, SIM_HEIGHT);
        lv_sdl_window_set_title(display_, "Vela UI simulator");
        lv_sdl_mouse_create();
    }
};

struct Step { double at; void (*fn)(SimLcdDisplay&); };

int main(int argc, char** argv) {
    const char* shot = nullptr;
    for (int i = 1; i < argc; i++) if (!strcmp(argv[i], "--shot") && i + 1 < argc) shot = argv[++i];

    SimLcdDisplay d;
    d.SetupUI();
    auto& app = Application::GetInstance();

    static const Step script[] = {
        {0.5, [](SimLcdDisplay& d) { d.SetStatus("Sẵn sàng"); d.SetEmotion("neutral"); }},
        {2.0, [](SimLcdDisplay& d) { Application::GetInstance().state = kDeviceStateListening; d.SetStatus("Đang nghe"); d.SetEmotion("thinking"); }},
        {3.5, [](SimLcdDisplay& d) { d.SetChatMessage("user", "Hôm nay thời tiết thế nào?"); }},
        {4.5, [](SimLcdDisplay& d) { Application::GetInstance().state = kDeviceStateSpeaking; d.SetStatus("Đang nói"); d.SetEmotion("happy");
                                      d.SetChatMessage("assistant", "Hôm nay trời nắng nhẹ, khoảng 28 độ."); }},
        {7.0, [](SimLcdDisplay& d) { Application::GetInstance().state = kDeviceStateIdle; d.SetStatus("Sẵn sàng"); d.SetEmotion("neutral"); d.ShowNotification("Đã kết nối Wi-Fi"); }},
    };
    size_t next = 0;
    uint32_t t0 = SDL_GetTicks();
    bool shot_done = false;
    for (;;) {
        double t = (SDL_GetTicks() - t0) / 1000.0;
        while (next < sizeof(script) / sizeof(script[0]) && t >= script[next].at) script[next++].fn(d);
        {
            lvgl_port_lock(0);
            uint32_t wait = lv_timer_handler();
            lvgl_port_unlock();
            if (shot && !shot_done && t > 5.5) {
                lvgl_port_lock(0);
                lv_draw_buf_t* buf = lv_snapshot_take(lv_screen_active(), LV_COLOR_FORMAT_ARGB8888);
                lvgl_port_unlock();
                if (buf) {
                    SDL_Surface* s = SDL_CreateRGBSurfaceWithFormatFrom(buf->data, buf->header.w, buf->header.h, 32, buf->header.stride, SDL_PIXELFORMAT_ARGB8888);
                    SDL_SaveBMP(s, shot);
                    fprintf(stderr, "screenshot saved: %s\n", shot);
                }
                return 0;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(wait > 30 ? 30 : wait));
        }
    }
}
