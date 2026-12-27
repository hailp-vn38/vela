#ifdef APP_SIM
/* Bản chạy thử trên máy tính: cửa sổ SDL2 720x720, chuột thay cảm ứng.
 * VELA_SHOT=f.raw: chụp màn hình (BGRX) sau VELA_SHOT_MS (mặc định 1500) rồi thoát.
 * Phím 1..9, R, D, T, L: diễn câu thoại, lời nhắc, hết giờ, lỗi ở chế độ demo (VELA_DEMO, xem demo.h).
 * Giữ Shift rồi kéo chuột: hai ngón cách nhau 160 px.
 * VELA_TAP=1: tự chạm nút micro lúc khởi động. */
#include "hal.h"
#include "lvgl.h"
#include "voice.h"
#include <SDL2/SDL.h>
#include <stdio.h>
#include <stdlib.h>

void hal_init(void)
{
    SDL_SetHint(SDL_HINT_RENDER_VSYNC, "1");          /* vẽ theo nhịp màn hình như bản cho bo (drm_disp.c), không thì chuyển động bị giật */
    lv_display_t *d = lv_sdl_window_create(720, 720);
    lv_timer_set_period(lv_display_get_refr_timer(d), 5);
    lv_timer_set_period(lv_anim_get_timer(), 5);
    lv_sdl_window_set_title(d, "Vela - Luckfox 86 Panel");
    lv_sdl_mouse_create();
}

void hal_fingers(fingers_t *f)
{
    int x, y;
    bool down = SDL_GetMouseState(&x, &y) & SDL_BUTTON(SDL_BUTTON_LEFT), two = down && (SDL_GetModState() & KMOD_SHIFT);
    for (int i = 0; i < 2; i++) {
        fingers_feed(f, FEV_ABS, FABS_SLOT, i);
        fingers_feed(f, FEV_ABS, FABS_ID, (i ? two : down) ? i : -1);
        fingers_feed(f, FEV_ABS, FABS_X, x + 160 * i);
        fingers_feed(f, FEV_ABS, FABS_Y, y);
    }
    fingers_feed(f, FEV_SYN, FSYN_REPORT, 0);
}

static void shot(lv_timer_t *t)
{
    (void)t;
    lv_draw_buf_t *b = lv_snapshot_take(lv_screen_active(), LV_COLOR_FORMAT_XRGB8888);
    lv_draw_buf_t *top = lv_snapshot_take(lv_layer_top(), LV_COLOR_FORMAT_ARGB8888);   /* thanh trạng thái, màn chờ */
    FILE *f = fopen(getenv("VELA_SHOT"), "wb");
    if (!b || !top || !f) exit(1);
    for (uint32_t y = 0; y < b->header.h; y++) {
        uint8_t *d = b->data + y * b->header.stride;
        const uint8_t *o = top->data + y * top->header.stride;
        for (uint32_t x = 0; x < b->header.w * 4; x += 4)
            for (int c = 0; c < 3; c++) d[x + c] = (uint8_t)((o[x + c] * o[x + 3] + d[x + c] * (255 - o[x + 3])) / 255);
        fwrite(d, 4, b->header.w, f);
    }
    fclose(f);
    exit(0);
}

static void (*key_cb)(char);

static void keys(lv_timer_t *t)
{
    (void)t;
    static int held;
    const Uint8 *down = SDL_GetKeyboardState(NULL);
    int now = 0;
    for (int i = 0; i < 9; i++) if (down[SDL_SCANCODE_1 + i]) now = '1' + i;
    static const struct { SDL_Scancode key; char what; } EVENT[] = {
        { SDL_SCANCODE_R, 'r' }, { SDL_SCANCODE_D, 'd' }, { SDL_SCANCODE_T, 't' }, { SDL_SCANCODE_L, 'l' } };
    for (int i = 0; i < 4; i++) if (down[EVENT[i].key]) now = EVENT[i].what;
    if (now && now != held) key_cb((char)now);
    held = now;
}

void hal_debug_init(void (*on_key)(char key))
{
    key_cb = on_key;
    lv_timer_create(keys, 30, NULL);
    if (getenv("VELA_TAP")) voice_tap();
    const char *ms = getenv("VELA_SHOT_MS");
    if (getenv("VELA_SHOT")) lv_timer_create(shot, ms ? (uint32_t)atoi(ms) : 1500, NULL);
}
#endif
