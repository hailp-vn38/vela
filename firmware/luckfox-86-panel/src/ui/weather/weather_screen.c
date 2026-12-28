/* Màn thời tiết: đồi là đường nhiệt độ 24 giờ tới, mưa rơi đúng giờ có mưa, mặt nước là bảy ngày.
 * Kéo ngang trên đồi để xem từng giờ. Thiết kế: docs/giao-dien.md, docs/giao-dien/thoi-tiet.html */
#include "city.h"
#include "forecast.h"
#include "lang.h"
#include "land.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

#define SEA_Y 488
#define HILL_Y 336                            /* đỉnh đồi cao nhất 342, thấp nhất 408; dưới 412 là đất liền khối */
#define HILL_H 76
#define LABELS 6

static const struct { uint32_t sky[4], sun, hill, sea; bool stars; } LOOK[] = {
    [SCENE_DAY]   = { { 0x125f9e, 0x1f74b1, 0x3a8fc4, 0x69b1d6 }, 0xffd65e, 0x2c7f78, 0x155650, false },
    [SCENE_WET]   = { { 0x24506a, 0x356a80, 0x56889a, 0x8db0b3 }, 0xf6dfa4, 0x2b5c67, 0x153f49, false },
    [SCENE_DUSK]  = { { 0x38296b, 0x5b3279, 0x8b3c7d, 0xc04c70 }, 0xff8d5c, 0x4a2a68, 0x33265f, true },
    [SCENE_NIGHT] = { { 0x070a1c, 0x0b112b, 0x111a3e, 0x1a2755 }, 0xefe6c6, 0x1b2650, 0x0d1431, true },
};

static lv_obj_t *root_obj, *page, *hill, *temp_lbl, *say_lbl, *feels_lbl, *humid_lbl, *wind_lbl, *name_lbl, *mic_btn;
static lv_timer_t *timer;
static uint8_t *mask;                         /* hình dãy đồi, tô màu lúc vẽ */
static lv_image_dsc_t dsc;
static const wx_t *w;
static int now, pick;                         /* giờ hiện tại; giờ đang kéo tới, tính từ hiện tại */
static float top[24];                         /* độ cao đồi ở từng giờ */
static scene_t look;
static uint32_t shown;

static int hour_x(int i) { return 64 + i * 592 / 23; }

static scene_t look_of(int i)
{
    time_t t = w->start + i * 3600, up = w->day[i / 24].sunrise, down = w->day[i / 24].sunset;
    if (LV_ABS((long)(t - up)) <= 2700 || LV_ABS((long)(t - down)) <= 2700) return SCENE_DUSK;
    if (forecast_night(w, i)) return SCENE_NIGHT;
    return w->hour[i].kind >= WX_DRIZZLE ? SCENE_WET : SCENE_DAY;
}

/* ---- dãy đồi ---- */

static float hill_at(float x)                 /* cung bậc hai qua trung điểm hai giờ liền nhau */
{
    float u = (x - 64) * 23 / 592;
    int j = LV_CLAMP(0, (int)(u + 0.5f), 23);
    if (u <= -0.5f) return top[0];
    if (u >= 23.5f) return top[23];
    float a = (top[LV_MAX(j - 1, 0)] + top[j]) / 2, b = (top[j] + top[LV_MIN(j + 1, 23)]) / 2, t = u - (float)j + 0.5f;
    return (1 - t) * (1 - t) * a + 2 * t * (1 - t) * top[j] + t * t * b;
}

static void add_hill(void)                    /* theo top[] */
{
    for (int x = 0; x < 720; x++) {
        float y = hill_at((float)x + 0.5f) - HILL_Y;
        for (int r = 0; r < HILL_H; r++) mask[r * 720 + x] = (uint8_t)(LV_CLAMP(0.0f, (float)(r + 1) - y, 1.0f) * 255);
    }
    hill = lv_image_create(page);
    lv_image_set_src(hill, &dsc);
    lv_obj_set_y(hill, HILL_Y);
    lv_obj_set_style_image_recolor_opa(hill, LV_OPA_COVER, 0);
    if (theme_get() != THEME_BAY) lv_obj_add_flag(hill, LV_OBJ_FLAG_HIDDEN);       /* hai cảnh kia tự vẽ đồi, dùng chung mask */
}

static void set_top(void)
{
    int low = 1000, high = -1000;
    for (int i = 0; i < 24; i++) { low = LV_MIN(low, w->hour[now + i].temp); high = LV_MAX(high, w->hour[now + i].temp); }
    float base = land_on() ? 396 : 408, tall = land_on() ? 54 : 66;                     /* ruộng còn hai bờ nữa ở dưới */
    for (int i = 0; i < 24; i++) top[i] = base - (float)(w->hour[now + i].temp - low) * tall / (float)LV_MAX(high - low, 6);
}

/* ---- vẽ cảnh ---- */

static void rect(lv_layer_t *l, int x, int y, int width, int height, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x, y, x + width - 1, y + height - 1 };
    lv_draw_rect(l, &d, &a);
}

static void rain(lv_layer_t *l)
{
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_hex(0xd6ecff);
    d.opa = LV_OPA_80;
    d.width = 3;
    d.round_start = d.round_end = 1;
    for (int j = 0; j < 24; j++) {
        if (w->hour[now + j].kind < WX_DRIZZLE) continue;
        for (int q = 0; q < (w->hour[now + j].chance + 10) / 20; q++) {
            int x = hour_x(j) - 10 + q * 11 % 26, y = (int)top[j] - 22 - (q * 29 + j * 17) % 62;
            if (y < 308) continue;            /* chừa dòng chữ */
            d.p1 = (lv_point_precise_t){ x, y };
            d.p2 = (lv_point_precise_t){ x - 4, y + 18 };
            lv_draw_line(l, &d);
        }
    }
}

static void slope(lv_layer_t *l, int y, uint32_t color, int opa)       /* dãy đồi rồi đất liền khối tới đáy màn; opa % */
{
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = &dsc;
    d.recolor = lv_color_hex(color);
    d.recolor_opa = LV_OPA_COVER;
    d.opa = (lv_opa_t)(opa * 255 / 100);
    lv_area_t a = { 0, y, 719, y + HILL_H - 1 };
    lv_draw_image(l, &d, &a);
    city_shade(l, 0, y + HILL_H, 720, 720 - y - HILL_H, color, opa);
}

/* Đồi là ba bờ ruộng, mặt trời ở (x, y) */
static void draw_land(lv_layer_t *l, const land_t *c, int x, int y)
{
    static const int R[4] = { 430, 300, 185, 46 }, TIER[3] = { 1, 2, 4 };
    for (int i = 0; i < 4; i++) land_disc(l, x, y, R[i], i < 3 ? c->sky[i + 1] : c->sun);
    if (w) rain(l);
    land_house(l, 520, (int)hill_at(545) - 44, 45);
    for (int i = 0; i < 3; i++) {
        slope(l, HILL_Y + i * 13, c->bank, 100);
        slope(l, HILL_Y + i * 13 + 4, c->tier[TIER[i]], 100);
    }
    land_tier(l, c, SEA_Y, 1, c->tier[7]);
}

static void draw_city(lv_layer_t *l, int x, int y)
{
    if (w) rain(l);
    slope(l, HILL_Y, 0x121826, 55);
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_white();
    d.width = 4;
    d.round_start = d.round_end = 1;
    for (int i = 0; i < 720; i += 12) {
        d.p1 = (lv_point_precise_t){ i, hill_at((float)i) };
        d.p2 = (lv_point_precise_t){ i + 12, hill_at((float)i + 12) };
        lv_draw_line(l, &d);
    }
    land_disc(l, x, y, 15, 0xffffff);
    land_disc(l, x, y, 11, 0xffc15a);
    if (w) city_pane(l, 16, SEA_Y + 6, 688, 200, 28, 0xffffff, false);
}

static void draw(lv_event_t *e)
{
    static const int R[4] = { 430, 300, 185, 46 };
    lv_layer_t *l = lv_event_get_layer(e);
    int x = hour_x(pick), y = (int)top[pick] - 6;
    if (land_on()) { draw_land(l, land_of(look), x, y); return; }
    if (city_on()) { draw_city(l, x, y + 6); return; }
    for (int i = 0; i < 3; i++) rect(l, x - R[i], y - R[i], 2 * R[i], 2 * R[i], LV_RADIUS_CIRCLE, LOOK[look].sky[i + 1]);
    if (LOOK[look].stars) for (int i = 0; i < 16; i++) rect(l, (i * 197 + 40) % 700, (i * 83 + 14) % 250, i % 4 ? 4 : 6, i % 4 ? 4 : 6, LV_RADIUS_CIRCLE, 0xaeb9ec);
    rect(l, x - R[3], y - R[3], 2 * R[3], 2 * R[3], LV_RADIUS_CIRCLE, LOOK[look].sun);
    rain(l);
    rect(l, 0, HILL_Y + HILL_H, 720, SEA_Y - HILL_Y - HILL_H, 0, LOOK[look].hill);
    rect(l, 0, SEA_Y, 720, 720 - SEA_Y, 0, LOOK[look].sea);
}

/* ---- chữ ---- */

static void show_hour(void)
{
    char text[96];
    int i = now + pick;
    const wx_hour_t *h = &w->hour[i];
    lv_label_set_text_fmt(temp_lbl, "%d°", h->temp);
    lv_label_set_text_fmt(feels_lbl, "%d°", h->feels);
    lv_label_set_text_fmt(humid_lbl, "%d%%", h->humidity);
    lv_label_set_text_fmt(wind_lbl, "%d", h->wind);
    if (pick) snprintf(text, sizeof(text), "%02d:00. %s", i % 24, weather_name(h->kind, forecast_night(w, i)));
    else weather_summary(w, now, forecast_night(w, now), text, sizeof(text));
    lv_label_set_text(say_lbl, text);
    look = look_of(i);
    lv_obj_set_style_bg_color(page, lv_color_hex(land_on() ? land_of(look)->sky[0] : LOOK[look].sky[0]), 0);
    if (land_on()) lv_obj_set_style_text_color(page, lv_color_hex(land_of(look)->ink), 0);
    lv_obj_set_style_image_recolor(hill, lv_color_hex(LOOK[look].hill), 0);
    lv_obj_invalidate(page);
}

/* Đi theo ngón tay; thả tay thì về hiện tại */
static void drag(lv_event_t *e)
{
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    int i = lv_event_get_code(e) == LV_EVENT_PRESSING ? LV_CLAMP(0, ((p.x - 64) * 23 + 296) / 592, 23) : 0;
    if (i == pick) return;
    pick = i;
    show_hour();
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void change_place(lv_event_t *e) { (void)e; place_open(&screen_weather); }

static lv_obj_t *centered(int px, int x, int width, int baseline, lv_opa_t opa, const char *text)
{
    lv_obj_t *l = ink(text_at(page, fonts_make(px), C_TEXT, x, baseline, text));
    lv_obj_set_width(l, width);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_opa(l, opa, 0);
    return l;
}

/* Số canh phải ở x = 680, tên đứng trước nó */
static lv_obj_t *stat(int baseline, const char *name, const char *unit)
{
    lv_obj_t *row = lv_obj_create(page);
    lv_obj_remove_style_all(row);
    lv_obj_set_size(row, 300, 48);
    lv_obj_set_pos(row, 380, baseline - 36);
    lv_obj_remove_flag(row, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_flex_flow(row, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(row, LV_FLEX_ALIGN_END, LV_FLEX_ALIGN_END, LV_FLEX_ALIGN_END);
    lv_obj_t *l = ink(lbl(row, fonts_make(22), C_TEXT, 0, 0, name));
    lv_obj_set_style_text_opa(l, 204, 0);
    lv_obj_set_style_pad_right(l, 14, 0);
    lv_obj_set_style_pad_bottom(l, 3, 0);
    lv_obj_t *v = ink(lbl(row, fonts_make(36), C_TEXT, 0, 0, ""));
    if (unit[0]) {
        l = ink(lbl(row, fonts_make(22), C_TEXT, 0, 0, unit));
        lv_obj_set_style_pad_left(l, 6, 0);
        lv_obj_set_style_pad_bottom(l, 3, 0);
    }
    return v;
}

static void build_header(const char *place)
{
    lv_obj_set_style_text_color(page, city_on() ? lv_color_white() : land_on() ? lv_color_hex(land()->ink) : STAGE_INK, 0);
    header_btn(page, 8, 8, "chevron-left", back);
    lv_obj_t *hit = box(page, 440, 84, lv_color_black());
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_style_opa(hit, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_set_pos(hit, 92, 8);
    lv_obj_add_event_cb(hit, change_place, LV_EVENT_CLICKED, NULL);
    name_lbl = ink(text_at(hit, FONT_TITLE, C_TEXT, 0, 54, place));
    lv_label_set_long_mode(name_lbl, LV_LABEL_LONG_DOT);
    lv_obj_set_size(name_lbl, 440, FONT_TITLE->line_height);
    mic_btn = wake_mic(page, 544);
    header_btn(page, 624, 8, "cog-outline", change_place);
}

static void build_weather(const char *place)
{
    static const char *const DAY[] = { "CN", "T2", "T3", "T4", "T5", "T6", "T7" };
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN_END, NULL);
    set_top();
    add_hill();
    build_header(place);
    if (forecast_age() > 3600) {              /* mất mạng: vẫn dùng dự báo cũ, ghi giờ lấy */
        time_t t = time(NULL) - forecast_age() + w->offset;
        struct tm tm;
        gmtime_r(&t, &tm);
        lv_label_set_text_fmt(name_lbl, tr("%s, lúc %02d:%02d"), place, tm.tm_hour, tm.tm_min);
    }
    temp_lbl = ink(text_at(page, fonts_make(180), C_TEXT, 32, 232, ""));
    lv_obj_set_style_text_letter_space(temp_lbl, -8, 0);
    say_lbl = ink(text_at(page, FONT_TITLE, C_TEXT, 40, 292, ""));
    feels_lbl = stat(127, tr("cảm giác"), "");
    humid_lbl = stat(183, tr("độ ẩm"), "");
    wind_lbl = stat(239, tr("gió"), "km/h");
    for (int k = 0; k < LABELS; k++) {
        int i = now + 1 + 4 * k, x = hour_x(1 + 4 * k) - 50;
        char text[16];
        snprintf(text, sizeof(text), "%d°", w->hour[i].temp);
        centered(26, x, 100, 443, LV_OPA_COVER, text);
        snprintf(text, sizeof(text), "%02d:00", i % 24);
        centered(20, x, 100, 473, 191, text);
    }
    for (int k = 0; k < 7 && now / 24 + k < w->days; k++) {
        const wx_day_t *d = &w->day[now / 24 + k];
        time_t t = w->start + w->offset + (now / 24 + k) * 86400L;
        struct tm tm;
        char text[16];
        gmtime_r(&t, &tm);
        int x = 24 + k * 96;
        centered(24, x, 96, 529, k ? 204 : LV_OPA_COVER, k ? tr(DAY[tm.tm_wday]) : tr("Nay"));
        lv_obj_t *i = ink(lbl(page, icon_font(50), C_TEXT, x + 23, 546, icon_utf8(forecast_icon(d->kind, false))));
        lv_obj_remove_flag(i, LV_OBJ_FLAG_CLICKABLE);
        snprintf(text, sizeof(text), "%d°", d->high);
        centered(32, x, 96, 637, LV_OPA_COVER, text);
        snprintf(text, sizeof(text), "%d°", d->low);
        centered(24, x, 96, 671, 179, text);
    }
    lv_obj_t *hit = box(page, 720, 188, lv_color_black());
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_y(hit, 300);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_PRESSING, NULL);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_RELEASED, NULL);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_PRESS_LOST, NULL);
    show_hour();
}

static void draw_empty(lv_event_t *e)
{
    static const int R[4] = { 430, 300, 185, 46 };
    lv_layer_t *l = lv_event_get_layer(e);
    if (land_on()) { draw_land(l, land(), 560, 396); return; }
    if (city_on()) { draw_city(l, 560, (int)hill_at(560)); return; }
    for (int i = 0; i < 4; i++) rect(l, 560 - R[i], 396 - R[i], 2 * R[i], 2 * R[i], LV_RADIUS_CIRCLE, i < 3 ? LOOK[SCENE_DAY].sky[i + 1] : LOOK[SCENE_DAY].sun);
    rect(l, 0, HILL_Y + HILL_H, 720, SEA_Y - HILL_Y - HILL_H, 0, LOOK[SCENE_DAY].hill);
    rect(l, 0, SEA_Y, 720, 720 - SEA_Y, 0, LOOK[SCENE_DAY].sea);
}

static void build_empty(const char *place)
{
    int age;
    static wx_t unused;
    bool failed = weather_get(&unused, &age) != WX_LOADING;
    lv_obj_set_style_bg_color(page, lv_color_hex(land_on() ? land()->sky[0] : LOOK[SCENE_DAY].sky[0]), 0);
    lv_obj_add_event_cb(page, draw_empty, LV_EVENT_DRAW_MAIN_END, NULL);
    for (int i = 0; i < 24; i++) top[i] = 382 - 20 * sinf((float)i / 3.6f);
    add_hill();
    lv_obj_set_style_image_recolor(hill, lv_color_hex(LOOK[SCENE_DAY].hill), 0);
    build_header(place);
    lv_obj_t *t = stage_title(page, 60, 38, 174, failed ? tr("Chưa lấy được") : tr("Đang lấy"));
    lv_obj_remove_flag(t, LV_OBJ_FLAG_CLICKABLE);
    stage_title(page, 60, 38, 242, tr("thời tiết"));
    if (failed) stage_text(page, 40, 562, tr("Mình đang tự thử lại.\nKiểm tra Wi-Fi nếu chờ lâu."));
}

static void build(void)
{
    char place[64];
    forecast_place(place, sizeof(place));
    shown = forecast_version();
    w = forecast_get(&now);
    pick = 0;
    lv_obj_clean(root_obj);
    if (city_on()) city_back(root_obj, (city_t){ .clear = 720, .dim = 30 });
    page = box(root_obj, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    if (city_on()) lv_obj_set_style_bg_opa(page, 0, 0);
    if (w) build_weather(place);
    else build_empty(place);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (shown != forecast_version() && !pick) build();                /* đang kéo thì để thả tay đã */
    wake_mic_update(mic_btn);
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    mask = lv_malloc(720 * HILL_H);
    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = 720, .h = HILL_H, .stride = 720 },
                            .data_size = 720 * HILL_H, .data = mask };
    build();
    wake_mic_update(mic_btn);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_free(mask);
}

const screen_t screen_weather = { .create = create, .destroy = destroy, .ring = { 0x5b9cc7, 0x8fd3ff } };

void weather_open(void)
{
    char place[64];
    if (forecast_place(place, sizeof(place))) screen_open(&screen_weather);
    else place_open(NULL);
}
