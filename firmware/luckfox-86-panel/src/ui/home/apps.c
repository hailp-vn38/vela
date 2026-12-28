#include "apps.h"
#include "album.h"
#include "countdown.h"
#include "forecast.h"
#include "glass.h"
#include "home_data.h"
#include "lang.h"
#include "lunar.h"
#include "music_data.h"
#include "reminder.h"
#include "screens.h"
#include "todo.h"
#include "widgets.h"
#include <math.h>
#include <string.h>
#include <time.h>

#define COUNT 9
#define ALBUM 7
#define TODO 8
#define WALL 222
#define NARROW 164                            /* dãy có bốn nhà */
#define SLIM 129                              /* dãy có năm nhà */
#define GAP 11
#define EAVES 8                               /* mái chìa ra hai bên */
#define ROOF 66
#define DARK 0x1a1530

typedef enum { GABLE, STEPS, ARCH, SHED } roof_t;

static void open_music(void) { screen_open(&screen_explore); }
static void open_reminder(void) { screen_open(&screen_reminder); }
static void open_calendar(void) { screen_open(&screen_calendar); }
static void open_timer(void) { screen_open(&screen_timer); }
static void open_news(void) { screen_open(&screen_news); }
static void open_album(void) { screen_open(&screen_album); }

static void open_todo(void) { screen_open(&screen_todo); }

static const struct { const char *name, *icon; uint32_t wall, ink, roof; roof_t shape; void (*open)(void); uint32_t glow; } APP[COUNT] = {
    { "Nhạc", "music", 0xc23a3f, 0xfff3e2, 0x8f2730, GABLE, open_music, 0xff5a60 },
    { "Thời tiết", "weather-pouring", 0x8fd3ff, DARK, 0x5b9cc7, STEPS, weather_open },
    { "Lịch", "calendar-month", 0xff8d5c, DARK, 0xc9623a, GABLE, open_calendar },
    { "Lời nhắc", "bell", 0xffc15a, DARK, 0xd9943a, ARCH, open_reminder },
    { "Hẹn giờ", "timer-sand", 0x7fe0b8, DARK, 0x4b9c80, SHED, open_timer },
    { "Tin tức", "newspaper-variant", 0xfff3e2, DARK, 0xd8c3a5, GABLE, open_news },
    { "Cài đặt", "cog", 0xa78bff, DARK, 0x7259c9, STEPS, system_open },
    [ALBUM] = { "Album", "image", 0x2b70ab, 0xfff3e2, 0x1f5a8f, ARCH, open_album, 0x6db4f0 },
    [TODO] = { "Cần làm", "check-circle", 0xffa3bd, DARK, 0xee6a93, SHED, open_todo },
};

/* Thứ tự nhà trên phố. Số của từng ứng dụng thì không đổi được: cử chỉ 2 ngón đã lưu theo số đó */
static const int ORDER[COUNT] = { 0, 1, 2, 3, 4, 5, ALBUM, TODO, 6 };

static lv_obj_t *street, *live[COUNT];
static int built;                             /* bit i: đang có nhà i */

/* Trả false nếu ứng dụng chưa có gì để mở; text: dòng nhỏ trên tường, có thể rỗng */
static bool status(int i, char *text, size_t cap)
{
    text[0] = 0;
    switch (i) {
    case 0: lv_strlcpy(text, music_now()->title, cap); return true;
    case 1:
        if (home_data.weather.on) lv_snprintf(text, cap, "%d° %s", home_data.weather.temp, home_data.weather.text);
        else lv_strlcpy(text, forecast_place(text, cap) ? tr("Chưa có số") : tr("Chọn nơi"), cap);
        return true;
    case 2: {
        time_t now = time(NULL);
        struct tm tm;
        localtime_r(&now, &tm);
        date_t l = day_lunar(day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday));
        lv_snprintf(text, cap, tr("%d/%d âm"), l.d, l.m);
        return tm.tm_year + 1900 >= 2024;     /* chưa có giờ NTP/RTC thì chưa có lịch */
    }
    case 3: {
        const reminder_t *r = reminder_next();
        if (r) reminder_when(r->at, time(NULL), text, cap);
        return true;
    }
    case 4: countdown_text(countdown_next(), text, cap); return true;
    case 5: lv_strlcpy(text, home_data.news.text, cap); return home_data.news.on;
    case ALBUM:
        if (album_count()) lv_snprintf(text, cap, tr_n("%d ảnh", album_count()), album_count());
        else lv_strlcpy(text, tr("Chưa có"), cap);
        return true;
    case TODO:
        if (todo_left()) lv_snprintf(text, cap, tr_n("còn %d việc", todo_left()), todo_left());
        else lv_strlcpy(text, tr("Trống"), cap);
        return true;
    default: return true;
    }
}

static uint32_t glow(int i) { return APP[i].glow ? APP[i].glow : APP[i].wall; }       /* màu trên kính: tường sẫm quá thì có màu sáng thay */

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

/* Biểu tượng của Album: font icon không có hình này ở cỡ lớn */
static void draw_picture(lv_layer_t *l, int x, int y)
{
    lv_draw_rect_dsc_t d;
    uint32_t hole = glass_on() ? 0x2a4058 : APP[ALBUM].wall;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = glass_glow(glow(ALBUM), APP[ALBUM].ink);
    d.radius = 12;
    lv_draw_rect(l, &d, &(lv_area_t){ x, y, x + 83, y + 71 });
    d.bg_color = lv_color_hex(hole);
    d.radius = LV_RADIUS_CIRCLE;
    lv_draw_rect(l, &d, &(lv_area_t){ x + 14, y + 13, x + 29, y + 28 });
    triangle(l, x + 10, y + 60, x + 30, y + 36, x + 50, y + 60, hole);
    triangle(l, x + 28, y + 60, x + 52, y + 26, x + 74, y + 60, hole);
}

static void draw_house(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    lv_layer_t *l = lv_event_get_layer(e);
    uint32_t c = APP[i].roof;
    lv_area_t o;
    lv_obj_get_coords(lv_event_get_target_obj(e), &o);
    int x = o.x1 + EAVES, y = o.y1 + ROOF, right = o.x2 + 1 - EAVES, wall = right - x;
    if (APP[i].shape == GABLE) triangle(l, x - EAVES, y, x + wall / 2, y - ROOF, right + EAVES, y, c);
    if (APP[i].shape == SHED) {
        rect(l, x - EAVES, y - 24, wall + 2 * EAVES, 24, c);
        triangle(l, x - EAVES, y - 24, right + EAVES, y - ROOF, right + EAVES, y - 24, c);
    }
    if (APP[i].shape == STEPS) for (int k = 0; k < 3; k++) rect(l, x + (int[]){ 0, 44, 82 }[k] * wall / WALL, y - 22 * (k + 1), wall - 2 * ((int[]){ 0, 44, 82 }[k] * wall / WALL), 22, c);
    if (APP[i].shape == ARCH) {               /* cung tròn dây rộng bằng tường, cao ROOF */
        int r = (wall * wall / 4 + ROOF * ROOF) / (2 * ROOF);
        lv_draw_rect_dsc_t d;
        lv_draw_rect_dsc_init(&d);
        d.bg_color = lv_color_hex(c);
        d.radius = LV_RADIUS_CIRCLE;
        lv_area_t a = { x + wall / 2 - r, y - ROOF, x + wall / 2 + r - 1, y - ROOF + 2 * r - 1 }, old = l->_clip_area;
        l->_clip_area.y2 = LV_MIN(old.y2, y - 1);
        if (l->_clip_area.y1 <= l->_clip_area.y2) lv_draw_rect(l, &d, &a);
        l->_clip_area = old;
    }
    rect(l, x, y, wall, o.y2 - y + 1, APP[i].wall);
    if (i == ALBUM) draw_picture(l, x + 16, y + 24);
}

static void draw_album(lv_event_t *e)
{
    lv_area_t o;
    lv_obj_get_coords(lv_event_get_target_obj(e), &o);
    draw_picture(lv_event_get_layer(e), o.x1 + EAVES + 16, o.y1 + ROOF + 24);
}

/* Hình nhà cho tấm kính, cùng số đo với draw_house() */
static void house_edge(int i, float w, float y, float *l, float *r)
{
    float wall = w - 2 * EAVES, mid = w / 2, up = ROOF - y;            /* up: cách chân mái bao nhiêu */
    *l = EAVES;
    *r = w - EAVES;
    if (up <= 0) return;
    if (APP[i].shape == GABLE) { *l = mid * up / ROOF; *r = w - *l; }
    if (APP[i].shape == SHED) { *l = up > 24 ? w * (up - 24) / (ROOF - 24) : 0; *r = w; }
    if (APP[i].shape == STEPS) { *l = EAVES + (up > 44 ? 82 : up > 22 ? 44 : 0) * wall / WALL; *r = w - *l; }
    if (APP[i].shape == ARCH) {
        float round = (wall * wall / 4 + ROOF * ROOF) / (2 * ROOF), below = round - y, half = sqrtf(round * round - below * below);
        *l = mid - half;
        *r = mid + half;
    }
}

static void click(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    if (APP[i].open) APP[i].open();
}

/* x, y: góc tường trái trên; bottom: chân tường */
static void house(int i, int x, int y, int wall, int bottom, bool has_text)
{
    lv_obj_t *o = lv_obj_create(street);
    int in = EAVES + (wall < WALL ? 14 : 22); /* lề chữ */
    int foot = bottom - y + ROOF;             /* tọa độ trong object, tính từ đỉnh mái */
    lv_color_t ink = glass_ink(APP[i].ink);
    lv_obj_remove_style_all(o);
    lv_obj_set_pos(o, x - EAVES, y - ROOF);
    lv_obj_set_size(o, wall + 2 * EAVES, foot);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    if (glass_on()) {
        glass_shape(o, GLASS_APPS, glow(i), ROOF, house_edge, i);
        if (i == ALBUM) lv_obj_add_event_cb(o, draw_album, LV_EVENT_DRAW_MAIN, NULL);
    } else lv_obj_add_event_cb(o, draw_house, LV_EVENT_DRAW_MAIN, (void *)(intptr_t)i);
    lv_obj_add_event_cb(o, click, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    if (i != ALBUM) lbl(o, icon_font(92), glass_glow(glow(i), APP[i].ink), in - 2, ROOF + 14, icon_utf8(APP[i].icon));
    squeeze(text_at(o, wall < NARROW ? fonts_exact(24) : fonts_make(32), ink, in, foot - (has_text ? 58 : 30), tr(APP[i].name)), wall + 2 * EAVES - in - 8);
    live[i] = text_at(o, fonts_make(22), ink, in, foot - 25, "");
    lv_obj_set_style_text_opa(live[i], 204, 0);
    lv_label_set_long_mode(live[i], LV_LABEL_LONG_DOT);
    lv_obj_set_size(live[i], wall + 2 * EAVES - in - 8, fonts_make(22)->line_height);
}

static lv_obj_t *ledge[2];                    /* dưới dãy sau và dãy trước; NULL: không có */
static uint32_t ledge_color = 0x2a1f4d;

void apps_ledge(uint32_t color)
{
    if (color == ledge_color) return;
    ledge_color = color;
    for (int i = 0; i < 2; i++) if (ledge[i]) lv_obj_set_style_bg_color(ledge[i], lv_color_hex(color), 0);
}

static lv_obj_t *add_ledge(int y)
{
    lv_obj_t *o = box(street, 720, 10, lv_color_hex(ledge_color));
    lv_obj_set_style_radius(o, 0, 0);
    lv_obj_set_y(o, y);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

/* Dãy trước ba nhà, từ tám nhà thì bốn; còn lại đứng dãy sau; mỗi dãy canh giữa */
static void build(int mask)
{
    static const int STEP[5] = { 0, 14, -8, 6, -4 };
    char text[64];
    int n = 0, k = 0;
    for (int i = 0; i < COUNT; i++) n += mask >> i & 1;
    int back = LV_MAX(n - (n > 7 ? 4 : 3), 0);
    built = mask;
    lv_obj_clean(street);
    ledge[0] = ledge[1] = NULL;
    if (glass_on()) glass_reset(GLASS_APPS);
    memset(live, 0, sizeof(live));
    for (int o = 0; o < COUNT; o++) {
        int i = ORDER[o];
        if (!(mask >> i & 1)) continue;
        bool rear = k < back;
        int col = rear ? k : k - back, cols = rear ? back : n - back, wall = cols > 4 ? SLIM : cols > 3 ? NARROW : WALL;
        int x = (720 - cols * (wall + GAP) + GAP) / 2 + col * (wall + GAP);
        status(i, text, sizeof(text));
        bool has_text = text[0] || i == 0 || i == 3 || i == 4;             /* ba nhà này chưa có gì vẫn ghi một dòng, xem apps_update() */
        if (rear) house(i, x, 92 - STEP[col], wall, 344, has_text);
        else house(i, x, 424 + STEP[col], wall, 668, has_text);
        k++;
    }
    if (back) ledge[0] = add_ledge(343);
    if (glass_on()) ledge[1] = add_ledge(668);           /* cảnh thành phố không có đất dưới chân nhà */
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
        if (i == 0 && !text[0]) lv_strcpy(text, tr("Khám phá"));
        if (i == 4 && !text[0]) lv_strcpy(text, tr("Chưa đặt"));
        if (i == 3 && !text[0]) lv_strcpy(text, tr("Chưa có"));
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

bool app_get(int i, const char **name, const char **icon)
{
    if (i < 0 || i >= COUNT || !APP[i].open) return false;
    *name = tr(APP[i].name);
    *icon = APP[i].icon;
    return true;
}

void app_open(int i)
{
    char text[64];
    const char *name, *icon;
    if (app_get(i, &name, &icon) && status(i, text, sizeof(text))) APP[i].open();
}
