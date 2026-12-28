#include "quick.h"
#include "bloom.h"
#include "city.h"
#include "glass.h"
#include "home.h"
#include "lang.h"
#include "land.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "setup.h"
#include "skin.h"
#include "slider.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"
#include "wifi.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define BLUE 0x8fd3ff
#define OFF 0x30294f
#define PANEL 620
#define RIPPLE 14                             /* mép sóng dưới tấm */
#define H (PANEL + RIPPLE)
#define SLOP 10                               /* đi quá chừng này mới biết là kéo dọc hay ngang */
#define FLICK 0.4f                            /* px mỗi ms: hất nhanh thì không xét quãng đường */
#define FULL_MS 260                           /* chạy hết cả tấm */

/* cover phủ cả màn để chạm phần còn hở thì đóng; roll chạy lên xuống, gồm tấm và mép sóng.
 * Lúc chạy thì hiện hai ảnh chụp sẵn (dưới và tấm), nên mỗi khung chỉ chép điểm ảnh. Hết bộ nhớ để chụp thì vẽ thẳng */
static lv_obj_t *cover, *roll, *panel, *under_img, *panel_img;
static lv_draw_buf_t *under, *shot;
static lv_timer_t *timer;
static int y;                                 /* phần tấm đã hiện, 0..H */
static bool opened, moving;                   /* đã mở hẳn; đang tự chạy nốt */

static lv_obj_t *clock_lbl, *date_lbl, *wifi_tile, *wake_tile, *quiet_tile;
static slider_t volume, bright;
static struct { uint32_t bg, ink, off, on, warm, dark; } look;           /* màu theo theme; dark: chữ trên ô đang bật */
static bool no_clock;                         /* vừa bật không làm phiền mà panel chưa có giờ */

bool quick_covered(void)
{
    lv_obj_t *top = lv_layer_top();
    for (uint32_t i = 0; i < lv_obj_get_child_count(top); i++)
        if (!lv_obj_has_flag(lv_obj_get_child(top, (int32_t)i), LV_OBJ_FLAG_HIDDEN)) return true;
    return false;
}

/* ---- bên trong tấm ---- */

static lv_obj_t *tile(int i, const char *icon, const char *name, lv_event_cb_t cb)
{
    lv_obj_t *o = box(panel, 330, 116, lv_color_hex(look.off));
    if (city_on()) city_glass(o, 0xffffff, false);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_pos(o, 24 + i % 2 * 342, 124 + i / 2 * 128);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, NULL);
    ink(lbl(o, icon_font(56), C_TEXT, 26, 30, icon_utf8(icon)));
    lv_obj_set_style_text_opa(squeeze(ink(text_at(o, fonts_make(22), C_TEXT, 104, 43, name)), 210), 215, 0);
    lv_obj_t *v = ink(text_at(o, fonts_make(30), C_TEXT, 104, 82, ""));
    lv_label_set_long_mode(v, LV_LABEL_LONG_DOT);
    lv_obj_set_size(v, 210, fonts_make(30)->line_height);
    return o;
}

/* color: màu khi đang bật, 0 = tắt */
static void tile_update(lv_obj_t *o, uint32_t color, const char *value)
{
    lv_obj_t *v = lv_obj_get_child(o, 2);
    if (strcmp(lv_label_get_text(v), value)) {
        lv_label_set_text(v, value);
        use_font(v, fonts_make(30));
        squeeze(v, 210);
    }
    lv_color_t bg = lv_color_hex(color ? color : look.off);
    if (city_on()) { if (!city_glass(o, color ? color : 0xffffff, color)) return; }
    else if (lv_color_eq(lv_obj_get_style_bg_color(o, 0), bg)) return;
    else lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(color ? look.dark : look.ink), 0);
}

static void update_clock(time_t now)
{
    char text[48];
    struct tm tm;
    localtime_r(&now, &tm);
    bool known = tm.tm_year + 1900 >= 2024;
    lv_snprintf(text, sizeof(text), "%02d:%02d", tm.tm_hour, tm.tm_min);
    set_text(clock_lbl, known ? text : "--:--");
    home_day(&tm, text, sizeof(text));
    if (!known) text[0] = 0;
    if (!strcmp(lv_label_get_text(date_lbl), text)) return;
    lv_label_set_text(date_lbl, text);
    lv_obj_update_layout(clock_lbl);
    int x = 28 + lv_obj_get_width(clock_lbl) + 22;
    lv_obj_set_x(date_lbl, x);
    use_font(date_lbl, fonts_make(24));
    squeeze(date_lbl, 600 - x);
}

static void update(void)
{
    char text[WIFI_SSID_MAX], clock[8];
    time_t now = time(NULL);
    update_clock(now);
    slider_update(&volume);
    slider_update(&bright);
    bool wifi = wifi_link(text, sizeof(text), NULL), wake = voice_wake_enabled(), quiet = quiet_at(now);
    tile_update(wifi_tile, wifi ? look.on : 0, wifi ? text : tr("Chưa kết nối"));
    set_text(lv_obj_get_child(wake_tile, 0), icon_utf8(wake ? "microphone" : "microphone-off"));
    tile_update(wake_tile, wake ? look.on : 0, wake ? tr("Bật") : tr("Tắt"));
    if (quiet) {
        reminder_clock(quiet_end(now), clock, sizeof(clock));
        lv_snprintf(text, sizeof(text), tr("Đến %s"), clock);
    }
    tile_update(quiet_tile, quiet ? land_on() ? look.on : 0xa78bff : 0, quiet ? text : no_clock ? tr("Chưa có giờ") : tr("Tắt"));
}

static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_all(lv_event_t *e) { (void)e; system_open(); }
static void rest(lv_event_t *e) { (void)e; screensaver_show(); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); update(); }
static void toggle_quiet(lv_event_t *e) { (void)e; no_clock = !quiet_set(!quiet_on(), 0, time(NULL)); update(); }

static void create_panel(void)
{
    char wake[32];
    clock_lbl = ink(text_at(panel, fonts_make(60), C_TEXT, 28, 84, ""));
    lv_obj_set_style_text_letter_space(clock_lbl, -2, 0);
    date_lbl = ink(text_at(panel, fonts_make(24), C_TEXT, 0, 84, ""));
    lv_obj_set_style_text_opa(date_lbl, 215, 0);
    lv_obj_t *all = box(panel, 80, 80, lv_color_hex(look.off));
    if (city_on()) city_glass(all, 0xffffff, false);
    lv_obj_set_pos(all, 616, 24);
    lv_obj_set_style_radius(all, 40, 0);
    lv_obj_set_style_opa(all, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(all, open_all, LV_EVENT_CLICKED, NULL);
    lv_obj_center(ink(lbl(all, icon_font(40), C_TEXT, 0, 0, icon_utf8("cog"))));
    lv_snprintf(wake, sizeof(wake), tr("Gọi bằng \"%s\""), WAKE_WORD);
    wifi_tile = tile(0, "wifi", "Wi-Fi", open_wifi);
    wake_tile = tile(1, "microphone", wake, toggle_wake);
    quiet_tile = tile(2, "moon-waning-crescent", tr("Không làm phiền"), toggle_quiet);
    tile_update(tile(3, "weather-night", tr("Màn hình"), rest), 0, tr("Nghỉ ngay"));
    /* chữ trên phần đầy của thanh luôn tối, nên ruộng đêm phải sáng lên */
    slider_create(panel, &volume, &level_volume, 24, 384, 108, look.off, look.dark == LAND_DARK || !land_on() ? look.on : scene_mix(look.on, 0xffffff, 40));
    slider_create(panel, &bright, &level_bright, 24, 504, 108, look.off, look.warm);
    if (city_on()) { city_glass(volume.meter.obj, look.on, false); city_glass(bright.meter.obj, look.warm, false); }
    no_clock = false;
    update();
}

/* Mép sóng: đặc ở trên, trong ở dưới */
static const lv_image_dsc_t *ripple(void)
{
    static uint8_t px[720 * RIPPLE];
    static const lv_image_dsc_t dsc = { .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = 720, .h = RIPPLE, .stride = 720 }, .data_size = sizeof(px), .data = px };
    if (px[0]) return &dsc;
    for (int x = 0; x < 720; x++) {
        float edge = RIPPLE / 2.0f + 5.5f * sinf(((float)x + 0.5f) * 6.2832f / 60);
        for (int r = 0; r < RIPPLE; r++) px[r * 720 + x] = (uint8_t)(LV_CLAMP(0.0f, edge - (float)r, 1.0f) * 255);
    }
    return &dsc;
}

/* Mép dưới của tấm: sóng ở Vịnh biển, bờ ruộng, hoặc vạch sáng ở Thành phố */
static void create_edge(const land_t *land)
{
    if (city_on()) {
        lv_obj_set_y(box(roll, 720, 2, lv_color_hex(0x8a94a8)), PANEL);
        return;
    }
    if (land_on()) {
        for (int k = 0; k < 2; k++) {         /* đất nằm phía trên mép nên lật ngược phần đất, rồi vẽ đường bờ */
            lv_obj_t *o = lv_image_create(roll);
            lv_image_set_src(o, land_strip(0, k));
            lv_obj_set_y(o, PANEL - 1);
            if (!k) lv_image_set_rotation(o, 1800);
            lv_obj_set_style_image_recolor(o, lv_color_hex(k ? land->bank : look.bg), 0);
            lv_obj_set_style_image_recolor_opa(o, LV_OPA_COVER, 0);
        }
        return;
    }
    lv_obj_t *edge = lv_image_create(roll);
    lv_image_set_src(edge, ripple());
    lv_obj_set_y(edge, PANEL);
    lv_obj_set_style_image_recolor(edge, lv_color_hex(DARK), 0);
    lv_obj_set_style_image_recolor_opa(edge, LV_OPA_COVER, 0);
}

/* Nền kính: chính màn đang mở, làm mờ. Gọi trước khi dựng tấm; NULL thì tấm dùng màu đặc */
static lv_draw_buf_t *frosted(void)
{
    lv_draw_buf_t *b = city_on() ? bloom_shot(false) : NULL;
    if (b) glass_blur(b, 0, 720, b, 55, 40);
    return b;
}

static void free_back(lv_event_t *e) { lv_draw_buf_destroy(lv_event_get_user_data(e)); }

/* ---- chạy lên xuống ---- */

static void place(void *o, int32_t v)
{
    y = v;
    lv_obj_set_y(o, v - H);
}

static void drop(lv_obj_t **img, lv_draw_buf_t **buf)
{
    if (*img) lv_obj_delete(*img);
    *img = NULL;
    if (*buf) lv_draw_buf_destroy(*buf);
    *buf = NULL;
}

/* Bỏ ảnh chụp, hiện lại tấm thật và màn thật */
static void thaw(void)
{
    drop(&under_img, &under);
    drop(&panel_img, &shot);
    show(panel, true);
}

/* Chụp màn bên dưới và tấm, thay hai thứ đó bằng ảnh */
static void freeze(void)
{
    show(cover, false);
    under = bloom_shot(false);
    show(cover, true);
    shot = lv_snapshot_take(panel, LV_COLOR_FORMAT_XRGB8888);
    if (!under || !shot) { thaw(); return; }
    under_img = lv_image_create(cover);
    lv_image_set_src(under_img, under);
    lv_obj_move_to_index(under_img, 0);
    panel_img = lv_image_create(roll);
    lv_image_set_src(panel_img, shot);
    show(panel, false);
}

void quick_hide(void)
{
    if (!cover) return;
    lv_anim_delete(roll, place);
    thaw();
    lv_timer_delete(timer);
    lv_obj_delete(cover);
    cover = NULL;
    y = 0;
    opened = moving = false;
}

static void arrived(lv_anim_t *a)
{
    (void)a;
    moving = false;
    if (!y) { quick_hide(); return; }
    opened = true;
    thaw();
}

static void run_to(int to)
{
    opened = false;
    moving = true;
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, roll);
    lv_anim_set_exec_cb(&a, place);
    lv_anim_set_values(&a, y, to);
    lv_anim_set_duration(&a, (uint32_t)LV_MAX(120, abs(to - y) * FULL_MS / H));
    lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
    lv_anim_set_completed_cb(&a, arrived);
    lv_anim_start(&a);
}

static void close_tap(lv_event_t *e)
{
    (void)e;
    if (!opened) return;
    freeze();
    run_to(0);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (quick_covered()) quick_hide();
    else if (opened) update();                /* đang chạy thì tấm thật không hiện */
}

static void create(void)
{
    const land_t *land = land_of(scene_now());
    lv_draw_buf_t *back = frosted();
    look.bg = skin_pick(DARK, land->tier[7], 0x0f1626);
    look.ink = skin_pick(CREAM, land->ink, 0xffffff);
    look.off = skin_pick(OFF, land->tier[5], OFF);
    look.on = skin_pick(BLUE, land->tier[1], BLUE);
    look.warm = skin_pick(0xffc15a, land->ripe, 0xffc15a);
    look.dark = skin_pick(DARK, land_ink(land, 1), DARK);
    cover = box(lv_screen_active(), 720, 720, lv_color_black());
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_set_style_bg_opa(cover, 0, 0);
    lv_obj_add_event_cb(cover, close_tap, LV_EVENT_CLICKED, NULL);
    roll = box(cover, 720, H, lv_color_black());
    lv_obj_set_style_radius(roll, 0, 0);
    lv_obj_set_style_bg_opa(roll, 0, 0);
    panel = box(roll, 720, PANEL, lv_color_hex(look.bg));
    lv_obj_set_style_radius(panel, 0, 0);
    lv_obj_set_style_text_color(panel, lv_color_hex(look.ink), 0);
    if (back) {
        lv_obj_t *img = lv_image_create(panel);
        lv_image_set_src(img, back);
        lv_obj_add_event_cb(img, free_back, LV_EVENT_DELETE, back);
    }
    create_edge(land);
    create_panel();
    place(roll, 0);
    timer = lv_timer_create(tick, 200, NULL);
}

/* ---- ngón tay ---- */

/* Màn chính kéo xuống từ đâu cũng được; màn khác phải đặt tay ở mép trên, kẻo tranh với danh sách và cột mức */
static bool may_open(int from) { return (home_main() || from < SCREEN_EDGE) && !setup_running() && !bloom_running() && !quick_covered(); }

bool quick_touch(bool down, lv_point_t p)
{
    static enum { UP, WAIT, PULL, IGNORE } mode;
    static lv_point_t from;
    static int base, last;                    /* tấm ở đâu khi ngón tay ở y = 0; lần đọc trước */
    static float speed;
    static uint32_t at;
    static bool was_open;
    if (!down) {
        bool pulled = mode == PULL;
        mode = UP;
        if (!pulled || !cover) return pulled;
        if (lv_tick_elaps(at) > 80) speed = 0;                       /* dừng tay rồi mới nhả */
        run_to(speed > FLICK || (speed >= -FLICK && y > (was_open ? H * 3 / 4 : H / 4)) ? H : 0);
        return true;
    }
    if (mode == UP) {
        from = p;
        mode = !moving && (opened || may_open(p.y)) ? WAIT : IGNORE;
        return false;
    }
    if (mode == WAIT) {
        int dx = abs(p.x - from.x), dy = p.y - from.y;
        if (LV_MAX(dx, abs(dy)) < SLOP) return false;
        was_open = opened;
        if (abs(dy) <= dx || (dy < 0) != was_open || (!was_open && !may_open(from.y))) { mode = IGNORE; return false; }
        if (!cover) create();
        opened = false;
        freeze();
        base = was_open ? H - from.y : from.y < SCREEN_EDGE ? 0 : -from.y;
        speed = 0;
        last = p.y;
        at = lv_tick_get();
        mode = PULL;
    }
    if (mode != PULL) return false;
    if (!cover) return true;                  /* bị cất giữa chừng: chờ nhấc tay */
    if (p.y != last) {
        speed = 0.6f * speed + 0.4f * (float)(p.y - last) / (float)LV_MAX(lv_tick_elaps(at), 1u);
        last = p.y;
        at = lv_tick_get();
    }
    int to = LV_CLAMP(0, base + p.y, H);
    if (to != y) place(roll, to);
    return true;
}
