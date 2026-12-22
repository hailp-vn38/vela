#include "apps.h"
#include "forecast.h"
#include "home.h"
#include "home_data.h"
#include "pins.h"
#include "screens.h"
#include "widgets.h"
#include <string.h>

#define COUNT 6
#define WALL 222
#define EAVES 8                               /* mái chìa ra hai bên */
#define ROOF 66
#define DARK 0x1a1530

typedef enum { GABLE, STEPS, ARCH, SHED } roof_t;

static void open_music(void) { screen_open(&screen_music); }
static void open_settings(void) { screen_open(&screen_settings); }
static void show_home(void) { home_show(PAGE_HOME); }       /* lời nhắc nằm ngay trên màn chính */
static void open_timer(void)
{
    if (pins_has_timer()) home_show(PAGE_PINS);
    else screen_open(&screen_pick);
}

static const struct { const char *name, *icon; uint32_t wall, ink, roof; roof_t shape; void (*open)(void); } APP[COUNT] = {
    { "Nhạc", "music", 0xc23a3f, 0xfff3e2, 0x8f2730, GABLE, open_music },
    { "Thời tiết", "weather-pouring", 0x8fd3ff, DARK, 0x5b9cc7, STEPS, weather_open },
    { "Lời nhắc", "bell", 0xffc15a, DARK, 0xd9943a, ARCH, show_home },
    { "Hẹn giờ", "timer-sand", 0x7fe0b8, DARK, 0x4b9c80, SHED, open_timer },
    { "Tin tức", "newspaper-variant", 0xfff3e2, DARK, 0xd8c3a5, GABLE, NULL },
    { "Cài đặt", "cog", 0xa78bff, DARK, 0x7259c9, STEPS, open_settings },
};

static lv_obj_t *street, *live[COUNT];
static int built;                             /* bit i: đang có nhà i */

/* Trả false nếu ứng dụng chưa có gì để mở; text: dòng nhỏ trên tường, có thể rỗng */
static bool status(int i, char *text, size_t cap)
{
    text[0] = 0;
    switch (i) {
    case 0: lv_strlcpy(text, home_data.music.title, cap); return home_data.music.on;
    case 1:
        if (home_data.weather.on) lv_snprintf(text, cap, "%d° %s", home_data.weather.temp, home_data.weather.text);
        else lv_strlcpy(text, forecast_place(text, cap) ? "Chưa có số" : "Chọn nơi", cap);
        return true;
    case 2: lv_strlcpy(text, home_data.reminder.at, cap); return home_data.reminder.on;
    case 3: countdown_text(text, cap); return true;
    case 4: lv_snprintf(text, cap, "%d tin mới", home_data.news.count); return home_data.news.on;
    default: return true;
    }
}

static void rect(lv_layer_t *l, int x, int y, int w, int h, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    lv_draw_rect(l, &d, &a);
}

static void triangle(lv_layer_t *l, int x1, int y1, int x2, int y2, int x3, int y3, uint32_t color)
{
    lv_draw_triangle_dsc_t d;
    lv_draw_triangle_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.p[0] = (lv_point_precise_t){ x1, y1 };
    d.p[1] = (lv_point_precise_t){ x2, y2 };
    d.p[2] = (lv_point_precise_t){ x3, y3 };
    lv_draw_triangle(l, &d);
}

static void draw_house(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    lv_layer_t *l = lv_event_get_layer(e);
    uint32_t c = APP[i].roof;
    lv_area_t o;
    lv_obj_get_coords(lv_event_get_target_obj(e), &o);
    int x = o.x1 + EAVES, y = o.y1 + ROOF, right = x + WALL;
    if (APP[i].shape == GABLE) triangle(l, x - EAVES, y, x + WALL / 2, y - ROOF, right + EAVES, y, c);
    if (APP[i].shape == SHED) {
        rect(l, x - EAVES, y - 24, WALL + 2 * EAVES, 24, c);
        triangle(l, x - EAVES, y - 24, right + EAVES, y - ROOF, right + EAVES, y - 24, c);
    }
    if (APP[i].shape == STEPS) for (int k = 0; k < 3; k++) rect(l, x + (int[]){ 0, 44, 82 }[k], y - 22 * (k + 1), WALL - 2 * (int[]){ 0, 44, 82 }[k], 22, c);
    if (APP[i].shape == ARCH) {               /* cung tròn dây 222, cao 66: bán kính 126 */
        lv_draw_rect_dsc_t d;
        lv_draw_rect_dsc_init(&d);
        d.bg_color = lv_color_hex(c);
        d.radius = LV_RADIUS_CIRCLE;
        lv_area_t a = { x + WALL / 2 - 126, y - ROOF, x + WALL / 2 + 125, y - ROOF + 251 }, old = l->_clip_area;
        l->_clip_area.y2 = LV_MIN(old.y2, y - 1);
        if (l->_clip_area.y1 <= l->_clip_area.y2) lv_draw_rect(l, &d, &a);
        l->_clip_area = old;
    }
    rect(l, x, y, WALL, o.y2 - y + 1, APP[i].wall);
}

static void click(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    if (APP[i].open) APP[i].open();
}

/* x, y: góc tường trái trên; bottom: chân tường */
static void house(int i, int x, int y, int bottom, bool has_text)
{
    lv_obj_t *o = lv_obj_create(street);
    int foot = bottom - y + ROOF;             /* tọa độ trong object, tính từ đỉnh mái */
    lv_color_t ink = lv_color_hex(APP[i].ink);
    lv_obj_remove_style_all(o);
    lv_obj_set_pos(o, x - EAVES, y - ROOF);
    lv_obj_set_size(o, WALL + 2 * EAVES, foot);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, draw_house, LV_EVENT_DRAW_MAIN, (void *)(intptr_t)i);
    lv_obj_add_event_cb(o, click, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    lbl(o, icon_font(92), ink, EAVES + 20, ROOF + 14, icon_utf8(APP[i].icon));
    text_at(o, fonts_make(32), ink, EAVES + 22, foot - (has_text ? 58 : 30), APP[i].name);
    live[i] = text_at(o, fonts_make(22), ink, EAVES + 22, foot - 25, "");
    lv_obj_set_style_text_opa(live[i], 204, 0);
    lv_label_set_long_mode(live[i], LV_LABEL_LONG_DOT);
    lv_obj_set_size(live[i], WALL - 40, fonts_make(22)->line_height);
}

/* Dãy trước tối đa ba nhà, còn lại đứng dãy sau; mỗi dãy canh giữa */
static void build(int mask)
{
    static const int STEP[3] = { 0, 14, -8 };
    char text[64];
    int n = 0, k = 0;
    for (int i = 0; i < COUNT; i++) n += mask >> i & 1;
    int back = LV_MAX(n - 3, 0);
    built = mask;
    lv_obj_clean(street);
    memset(live, 0, sizeof(live));
    for (int i = 0; i < COUNT; i++) {
        if (!(mask >> i & 1)) continue;
        bool rear = k < back;
        int col = rear ? k : k - back, cols = rear ? back : n - back;
        int x = (720 - cols * 233 + 11) / 2 + col * 233;
        status(i, text, sizeof(text));
        if (rear) house(i, x, 92 - STEP[col], 344, text[0]);
        else house(i, x, 424 + STEP[col], 668, text[0] || i == 3);
        k++;
    }
    if (!back) return;
    lv_obj_t *ledge = box(street, 720, 10, lv_color_hex(0x2a1f4d));
    lv_obj_set_style_radius(ledge, 0, 0);
    lv_obj_set_y(ledge, 343);
    lv_obj_remove_flag(ledge, LV_OBJ_FLAG_CLICKABLE);
}

void apps_update(void)
{
    char text[64];
    int mask = 0;
    for (int i = 0; i < COUNT; i++) mask |= status(i, text, sizeof(text)) << i;
    if (mask != built) build(mask);
    for (int i = 0; i < COUNT; i++) {
        if (!live[i]) continue;
        status(i, text, sizeof(text));
        if (i == 3 && !text[0]) lv_strcpy(text, "Chưa đặt");
        if (strcmp(text, lv_label_get_text(live[i]))) lv_label_set_text(live[i], text);
    }
}

void apps_create(lv_obj_t *page)
{
    street = lv_obj_create(page);
    lv_obj_remove_style_all(street);
    lv_obj_set_size(street, 720, 720);
    lv_obj_remove_flag(street, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    built = 0;
    apps_update();
}
