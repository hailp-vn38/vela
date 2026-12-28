#include "news_parts.h"
#include "city.h"
#include "home_data.h"
#include "lang.h"
#include "land.h"
#include "screens.h"
#include "skin.h"
#include "storage.h"
#include <time.h>

news_t news;
static uint32_t shown, seen;
static news_state_t state;

/* Nền, chữ, nền ban đêm và lúc đang đọc; theo thứ tự chủ đề trên server */
#define DARK 0x1a1530
#define LIGHT 0xfff3e2
static const struct { uint32_t bg, ink, dark; } LOOK[] = {
    { 0x8fd3ff, DARK, 0x143d69 }, { 0x7fe0b8, DARK, 0x17493d }, { 0xb73d63, LIGHT, 0x571d33 },
    { 0xffc15a, DARK, 0x5c3a12 }, { 0xa78bff, DARK, 0x38296b }, { 0xff8d5c, DARK, 0x5e2a20 } };
#define LOOKS (int)(sizeof(LOOK) / sizeof(*LOOK))

bool news_night(void)
{
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    return tm.tm_hour >= 22 || tm.tm_hour < 6;
}

/* Ruộng bậc thang: mỗi chủ đề một thửa ruộng */
static uint32_t field(int color)
{
    static const uint32_t NIGHT[LOOKS] = { 0, 0, 0x5a2a26, 0x5a4a22, 0x3a4a3c, 0x6b3a22 };
    const land_t *c = land();
    int i = color % LOOKS;
    if (i < 2) return i ? c->tier[1] : c->water;
    return !c->light ? NIGHT[i] : i == 2 ? 0x9a4035 : i == 3 ? c->ripe : i == 4 ? c->tier[3] : 0xd98a4a;
}

static uint32_t field_ink(int color)
{
    int i = color % LOOKS;
    return !land()->light ? land()->ink : i == 0 ? land_wet(land()) : i == 2 ? LIGHT : LAND_DARK;
}

uint32_t news_glow(int color) { return LOOK[color % LOOKS].bg; }

static void draw_edge(lv_event_t *e)
{
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    land_edge(lv_event_get_layer(e), a.x1, a.y1 + LAND_EDGE / 2, a.y1 / 16, (uint32_t)(uintptr_t)lv_event_get_user_data(e), land()->bank);
}

void news_edge(lv_obj_t *p, int y, uint32_t fill)
{
    lv_obj_t *o = box(p, 720, LAND_EDGE, lv_color_black());
    lv_obj_set_y(o, y - LAND_EDGE / 2);
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(o, draw_edge, LV_EVENT_DRAW_MAIN, (void *)(uintptr_t)fill);
}

uint32_t news_dark(int color) { return land_on() ? scene_mix(field(color), 0, land()->light ? 64 : 30) : LOOK[color % LOOKS].dark; }
uint32_t news_paper(int color) { return land_on() ? field(color) : news_night() ? news_dark(color) : LOOK[color % LOOKS].bg; }
lv_color_t news_ink(int color) { return lv_color_hex(skin_pick(news_night() ? LIGHT : LOOK[color % LOOKS].ink, field_ink(color), 0xffffff)); }

uint32_t news_shown(void) { return shown; }

static void count(void)
{
    time_t now = time(NULL);
    int fresh = news_fresh(&news, store_get_int("news_seen", 0));
    char *t = home_data.news.text;
    size_t cap = sizeof(home_data.news.text);
    home_data.news.on = state != NEWS_OFF;
    if (fresh) lv_snprintf(t, cap, tr("%d tin mới"), fresh);
    else if (!news.count) t[0] = 0;
    else if (news_old(news.fetched, now)) lv_strlcpy(t, tr("Tin cũ"), cap);
    else news_fetched(news.fetched, now, t, cap);
}

void news_mark_seen(void)
{
    time_t last = 0;
    for (int t = 0; t < news.count; t++) for (int i = 0; i < news.topic[t].count; i++) last = LV_MAX(last, news.topic[t].item[i].found);
    if (last > store_get_int("news_seen", 0)) store_set_int("news_seen", (int)last);
    count();
}

static void tick(lv_timer_t *t)
{
    static int minute;
    uint32_t v = news_version();
    if (v != seen && !screen_is(&screen_news_page)) {
        seen = v;
        state = news_get(&news, NULL, 0);
        shown++;
        minute = 0;
    }
    if (minute++ % 60 == 0 || !t) count();
}

void news_reload(void) { tick(NULL); }

void news_parts_init(void)
{
    tick(NULL);
    lv_timer_create(tick, 1000, NULL);
}

int news_lines(const char *text, int px, int step, int w)
{
    const lv_font_t *f = fonts_make(px);
    lv_point_t need;
    lv_text_get_size(&need, text, f, 0, step - f->line_height, w, LV_TEXT_FLAG_NONE);
    return (need.y + step - f->line_height + step / 2) / step;
}

lv_obj_t *news_text(lv_obj_t *p, int px, int step, lv_color_t c, int x, int y, int w, int lines, const char *text)
{
    const lv_font_t *f = fonts_make(px);
    int gap = step - f->line_height;
    lv_obj_t *l = text_at(p, f, c, x, y + step / 2 + px * 35 / 100, text);
    lv_obj_set_style_text_line_space(l, gap, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, LV_MIN(lines, news_lines(text, px, step, w)) * step - gap);
    return l;
}

void news_picture(lv_obj_t *p, lv_image_dsc_t *dsc, const uint8_t *px, int x, int w, int h)
{
    lv_obj_t *frame = box(p, w, h, lv_color_black());
    lv_obj_set_style_radius(frame, 0, 0);
    lv_obj_set_x(frame, x);
    lv_obj_remove_flag(frame, LV_OBJ_FLAG_CLICKABLE);
    lv_image_cache_drop(dsc);
    *dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_RGB888, .w = NEWS_PHOTO_W, .h = NEWS_PHOTO_H, .stride = NEWS_PHOTO_W * 3 },
                             .data_size = NEWS_PHOTO_SIZE, .data = px };
    lv_obj_t *img = lv_image_create(frame);
    lv_image_set_src(img, dsc);
    int scale = LV_MAX(256, (h * 256 + NEWS_PHOTO_H - 1) / NEWS_PHOTO_H);
    if (scale > 256) { lv_image_set_pivot(img, 0, 0); lv_image_set_scale(img, (uint32_t)scale); }
    lv_obj_set_pos(img, (w - NEWS_PHOTO_W * scale / 256) / 2, -LV_MAX(0, NEWS_PHOTO_H - h) / 5);     /* cắt ở dưới nhiều hơn để không mất đầu người */
    if (!news_night()) return;
    lv_obj_set_style_image_recolor(img, lv_color_black(), 0);
    lv_obj_set_style_image_recolor_opa(img, LV_OPA_50, 0);
}

lv_obj_t *news_pill(lv_obj_t *p, int x, int y, int w, int h, lv_color_t bg, lv_color_t c, const char *icon, bool icon_last, const char *text, lv_event_cb_t cb)
{
    lv_obj_t *b = box(p, w, h, bg);
    lv_obj_set_pos(b, x, y);
    lv_obj_set_style_radius(b, h / 2, 0);
    lv_obj_set_style_opa(b, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_set_flex_flow(b, icon_last ? LV_FLEX_FLOW_ROW_REVERSE : LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(b, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(b, 12, 0);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    if (icon) lbl(b, icon_font(36), c, 0, 0, icon_utf8(icon));
    else {
        lv_obj_t *stop = box(b, 20, 20, c);
        lv_obj_set_style_radius(stop, 2, 0);
        lv_obj_remove_flag(stop, LV_OBJ_FLAG_CLICKABLE);
    }
    squeeze(lbl(b, fonts_make(28), c, 0, 0, text), w - (icon ? 84 : 68));
    return b;
}
