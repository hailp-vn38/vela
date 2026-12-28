#ifdef APP_SIM
/* Bản chạy thử trên máy tính: cửa sổ SDL2 720x720, chuột thay cảm ứng.
 * VELA_SHOT=f.raw: chụp màn hình (BGRX) sau VELA_SHOT_MS (mặc định 1500) rồi thoát.
 * Phím 1..9, R, D, T, L: diễn câu thoại, lời nhắc, hết giờ, lỗi ở chế độ demo (VELA_DEMO, xem demo.h).
 * Giữ Shift rồi kéo chuột: hai ngón cách nhau 160 px.
 * VELA_TOUCH="800:360,400 1900:360,600>360,200 3000:90,300+1200": ngón tay giả. Mỗi mục là <mili giây>:<x>,<y>, thêm ><x>,<y> là
 *   kéo tới đó trong 250 ms, thêm +<mili giây> là giữ yên bấy lâu rồi mới nhả. Giữ dài hơn VELA_SHOT_MS thì chụp được lúc đang kéo.
 * VELA_TAP=1: tự chạm nút micro lúc khởi động. */
#include "hal.h"
#include "lvgl.h"
#include "voice.h"
#include <SDL2/SDL.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* true: đang chạm. Không có VELA_TOUCH thì là chuột */
static bool finger(int *px, int *py)
{
    const char *s = getenv("VELA_TOUCH");
    if (!s) return SDL_GetMouseState(px, py) & SDL_BUTTON(SDL_BUTTON_LEFT);
    static int x, y;
    static uint32_t start;                    /* từ lúc vòng lặp chính chạy, dựng màn đầu có khi mất cả giây */
    if (!start) start = lv_tick_get();
    bool down = false;
    for (; s; s = strchr(s, ' ')) {
        int at, x1, y1, x2, y2, used = 0, hold = 60;
        if (sscanf(s, " %d:%d,%d%n", &at, &x1, &y1, &used) < 3) break;
        s += used;
        bool drag = sscanf(s, ">%d,%d%n", &x2, &y2, &used) == 2;
        if (drag) s += used;
        sscanf(s, "+%d", &hold);
        int ms = (int)lv_tick_elaps(start) - at, part = drag ? LV_CLAMP(0, ms - 60, 250) : 0;     /* đứng yên 60 ms đầu cho kịp thấy điểm đặt tay */
        if (ms < 0 || ms > (drag ? 310 : 0) + hold) continue;
        x = drag ? x1 + (x2 - x1) * part / 250 : x1;
        y = drag ? y1 + (y2 - y1) * part / 250 : y1;
        down = true;
    }
    *px = x;
    *py = y;
    return down;
}

static void read_script(lv_indev_t *indev, lv_indev_data_t *data)
{
    (void)indev;
    int x, y;
    data->state = finger(&x, &y) ? LV_INDEV_STATE_PRESSED : LV_INDEV_STATE_RELEASED;
    data->point = (lv_point_t){ x, y };
}

void hal_init(void)
{
    SDL_SetHint(SDL_HINT_RENDER_VSYNC, "1");          /* vẽ theo nhịp màn hình như bản cho bo (drm_disp.c), không thì chuyển động bị giật */
    lv_display_t *d = lv_sdl_window_create(720, 720);
    lv_timer_set_period(lv_display_get_refr_timer(d), 5);
    lv_timer_set_period(lv_anim_get_timer(), 5);
    lv_sdl_window_set_title(d, "Vela - Luckfox 86 Panel");
    lv_indev_t *mouse = lv_sdl_mouse_create();
    if (getenv("VELA_TOUCH")) {
        lv_indev_set_read_cb(mouse, read_script);
        lv_indev_set_mode(mouse, LV_INDEV_MODE_TIMER);       /* chuột SDL chỉ đọc khi có sự kiện */
    }
}

void hal_fingers(fingers_t *f)
{
    int x, y;
    bool down = finger(&x, &y), two = down && (SDL_GetModState() & KMOD_SHIFT);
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
