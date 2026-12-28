/* Chọn nơi xem thời tiết: tám thành phố có sẵn, hoặc gõ tên rồi chọn trong các nơi tìm được */
#include "form.h"
#include "land.h"
#include "lang.h"
#include "screens.h"
#include "stage.h"
#include "weather.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define DARK lv_color_hex(0x1a1530)
#define TILE lv_color_hex(0x30294f)
#define SKY lv_color_hex(0x8fd3ff)
#define CITIES 8

static const place_t CITY[CITIES] = {
    { "Hà Nội", "", 21.02, 105.84 }, { "Hải Phòng", "", 20.86, 106.68 }, { "Hạ Long", "", 20.95, 107.07 },
    { "Huế", "", 16.46, 107.60 }, { "Đà Nẵng", "", 16.07, 108.22 }, { "Nha Trang", "", 12.25, 109.19 },
    { "Đà Lạt", "", 11.95, 108.44 }, { "TP.HCM", "", 10.82, 106.63 },
};

static const screen_t *origin;                /* mở từ đâu */
static lv_obj_t *page, *ta;
static lv_timer_t *timer;
static enum { TILES, TYPING, WAITING, RESULTS } step;
static place_t found[WX_FOUND];
static char typed[64];
static int asked;
static const char *title;

static void build(void *unused);

static void go(int next) { step = next; lv_async_call(build, NULL); }

static void back(lv_event_t *e)
{
    (void)e;
    if (step == TILES) screen_open(origin ? origin : &screen_home);
    else go(step == TYPING ? TILES : TYPING);
}

static void choose(lv_event_t *e)
{
    weather_set_place(lv_event_get_user_data(e));
    screen_open(origin ? origin : &screen_weather);
}

static void other(lv_event_t *e) { (void)e; typed[0] = 0; title = tr("Bạn ở đâu?"); go(TYPING); }
static void space(lv_event_t *e) { (void)e; lv_textarea_add_char(ta, ' '); }

static void search(lv_event_t *e)
{
    (void)e;
    snprintf(typed, sizeof(typed), "%s", lv_textarea_get_text(ta));
    if (strspn(typed, " ") == strlen(typed)) return;
    asked = weather_search(typed);
    go(WAITING);
}

static lv_obj_t *tile(int i, const char *icon, const char *name, bool on, lv_event_cb_t cb, const void *arg)
{
    lv_obj_t *o = box(page, 214, 168, on ? SKY : TILE);
    lv_color_t c = on ? DARK : STAGE_INK;
    lv_obj_set_pos(o, 24 + i % 3 * 229, 124 + i / 3 * 182);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, (void *)arg);
    lbl(o, icon_font(44), c, 20, 20, icon_utf8(icon));
    lv_obj_t *t = text_at(o, fonts_make(28), c, 22, 142, name);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, 180, fonts_make(28)->line_height);
    squeeze(t, 180);
    form_tile(o, i, on);
    return o;
}

static void build_tiles(void)
{
    char now[64];
    bool any = weather_place(now, sizeof(now));
    for (int i = 0; i < CITIES; i++) {
        bool on = !strcmp(now, CITY[i].name);
        if (on) any = false;
        tile(i, "map-marker", CITY[i].name, on, choose, &CITY[i]);
    }
    tile(CITIES, "magnify", any ? now : tr("Nơi khác"), any, other, NULL);
    lv_obj_t *t = text_at(page, FONT_SMALL, STAGE_INK, 40, land_on() ? 704 : 696, tr("Dữ liệu thời tiết của Open-Meteo.com"));
    lv_obj_set_style_text_opa(t, 179, 0);
}

static void build_typing(void)
{
    ta = stage_input(page, 104, 552, 112, 54, false);
    lv_textarea_set_max_length(ta, 40);
    lv_textarea_set_placeholder_text(ta, tr("Tên nơi ở"));
    lv_textarea_set_text(ta, typed);
    lv_obj_t *go = stage_button(page, 588, 104, 108, 112, lv_color_hex(0xffc15a), search);
    lv_obj_center(lbl(go, icon_font(50), DARK, 0, 0, icon_utf8("arrow-right")));
    lv_obj_t *b = stage_button(page, 24, 230, 672, 70, TILE, space);           /* bàn phím chung không có phím cách */
    lv_obj_set_style_radius(b, 20, 0);
    lv_obj_center(lbl(b, FONT_BODY, STAGE_INK, 0, 0, tr("dấu cách")));
    form_skin(ta, PART_INPUT);
    form_skin(go, PART_MAIN);
    form_skin(b, PART_SPACE);
    form_keyboard(page, ta, 0x443a78, 0x372f68, 0x30294f);
}

static void build_results(int n)
{
    for (int i = 0; i < n; i++) {
        lv_obj_t *o = stage_button(page, 24, 124 + i * 114, 672, 102, TILE, choose);
        lv_obj_remove_event_cb(o, choose);
        lv_obj_add_event_cb(o, choose, LV_EVENT_CLICKED, &found[i]);
        lv_obj_t *t = text_at(o, fonts_make(32), STAGE_INK, 28, found[i].area[0] ? 45 : 62, found[i].name);
        lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
        lv_obj_set_size(t, 616, fonts_make(32)->line_height);
        squeeze(t, 616);
        t = text_at(o, fonts_make(22), STAGE_INK, 28, 79, found[i].area);
        lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
        lv_obj_set_size(t, 616, fonts_make(22)->line_height);
        squeeze(t, 616);
        lv_obj_set_style_text_opa(t, 179, 0);
        form_row(o, i, 0x8fd3ff);
    }
}

static void build(void *unused)
{
    (void)unused;
    if (!page) return;                        /* đã rời màn này */
    lv_obj_clean(page);
    int n = step == RESULTS ? weather_found(asked, found) : 0;
    form_back(page, step == TILES ? FORM_TILES : step == TYPING ? FORM_TYPING : FORM_ROWS, (city_t){ .side = true });
    header_btn(page, 8, 8, "chevron-left", back);
    stage_title(page, step == TYPING ? 30 : 60, 92, step == TYPING ? 62 : 77, step == TILES ? tr("Bạn ở đâu?") : step == TYPING ? title : step == WAITING ? tr("Đang tìm") : tr("Chọn nơi"));
    if (step == TILES) build_tiles();
    if (step == TYPING) build_typing();
    if (step == RESULTS) build_results(n);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (step != WAITING) return;
    int n = weather_found(asked, found);
    if (n == -1) return;
    if (n <= 0) title = n ? tr("Chưa tìm được, kiểm tra Wi-Fi") : tr("Không thấy nơi này, thử tên khác");
    step = n > 0 ? RESULTS : TYPING;
    build(NULL);
}

static void create(lv_obj_t *root)
{
    page = box(root, 720, 720, DARK);
    lv_obj_set_style_text_color(page, STAGE_INK, 0);
    lv_obj_set_style_radius(page, 0, 0);
    step = TILES;
    build(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    page = NULL;
}

static bool busy(void) { return step != TILES; }

const screen_t screen_place = { .create = create, .destroy = destroy, .ring = { 0x5b9cc7, 0x8fd3ff }, .busy = busy };

void place_open(const screen_t *from)
{
    origin = from;
    screen_open(&screen_place);
}
