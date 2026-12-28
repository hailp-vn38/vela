#include "scene.h"
#include "alert.h"
#include "answer.h"
#include "glass.h"
#include "home_data.h"
#include "screens.h"
#include "storage.h"
#include "src/core/lv_obj_private.h"
#include "src/libs/lodepng/lodepng.h"
#include "src/libs/tjpgd/tjpgd.h"
#include <string.h>
#include <time.h>

#define DROPS 54
#define RAIN_MS 40                            /* 25 hình/giây: mỗi vạch chỉ làm mới vùng nhỏ quanh nó */

#define PNG(name) extern const unsigned char name##_data[]; extern const size_t name##_size
PNG(scene_day); PNG(scene_wet); PNG(scene_dusk); PNG(scene_night);
PNG(terrace_day); PNG(terrace_wet); PNG(terrace_dusk); PNG(terrace_night);
PNG(city_day); PNG(city_wet); PNG(city_dusk); PNG(city_night);

static const struct { picture_t picture[SCENES]; uint32_t ink[SCENES], rain; } THEME[THEMES] = {
    [THEME_BAY] = {
        { [SCENE_DAY] = { scene_day_data, &scene_day_size }, [SCENE_WET] = { scene_wet_data, &scene_wet_size },
          [SCENE_DUSK] = { scene_dusk_data, &scene_dusk_size }, [SCENE_NIGHT] = { scene_night_data, &scene_night_size } },
        { [SCENE_DAY] = 0xffffff, [SCENE_WET] = 0xffffff, [SCENE_DUSK] = 0xfff3e2, [SCENE_NIGHT] = 0xdbe2ff }, 0xffd9cf },
    [THEME_TERRACE] = {
        { [SCENE_DAY] = { terrace_day_data, &terrace_day_size }, [SCENE_WET] = { terrace_wet_data, &terrace_wet_size },
          [SCENE_DUSK] = { terrace_dusk_data, &terrace_dusk_size }, [SCENE_NIGHT] = { terrace_night_data, &terrace_night_size } },
        { [SCENE_DAY] = 0xffffff, [SCENE_WET] = 0xffffff, [SCENE_DUSK] = 0xfff3e2, [SCENE_NIGHT] = 0xdcefe6 }, 0xe3eeee },
    [THEME_CITY] = {
        { [SCENE_DAY] = { city_day_data, &city_day_size }, [SCENE_WET] = { city_wet_data, &city_wet_size },
          [SCENE_DUSK] = { city_dusk_data, &city_dusk_size }, [SCENE_NIGHT] = { city_night_data, &city_night_size } },
        { [SCENE_DAY] = 0xffffff, [SCENE_WET] = 0xffffff, [SCENE_DUSK] = 0xfff3e2, [SCENE_NIGHT] = 0xe6e4ff }, 0xe3eeee },
};

static lv_obj_t *img, *rain;
static lv_timer_t *timer;
static lv_draw_buf_t *pic;
static scene_t shown;
static bool covered;
static uint32_t t0;
static lv_point_t drop[DROPS];

static int theme = -1;                        /* -1: chưa đọc từ file */

theme_t theme_get(void)
{
    if (theme < 0) theme = store_get_int("theme", THEME_BAY);
    if (theme < 0 || theme >= THEMES) theme = THEME_BAY;
    return (theme_t)theme;
}

void theme_set(theme_t t)
{
    theme = t;
    store_set_int("theme", t);
}

picture_t theme_picture(theme_t t, scene_t s) { return THEME[t].picture[s]; }

scene_t scene_for(int hour, sky_t sky)
{
    if (hour >= 17 && hour < 19) return SCENE_DUSK;
    if (hour < 6 || hour >= 19) return SCENE_NIGHT;
    return sky == SKY_CLEAR ? SCENE_DAY : SCENE_WET;
}

static sky_t sky_now(void) { return home_data.weather.on ? home_data.weather.sky : SKY_CLEAR; }

scene_t scene_morning(void) { return scene_for(12, sky_now()); }

scene_t scene_now(void)
{
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    return scene_for(tm.tm_year + 1900 >= 2024 ? tm.tm_hour : 12, sky_now());
}

static scene_t held = SCENE_DAY;

void scene_enter(void) { held = scene_now(); }
scene_t scene_screen(void) { return held; }

uint32_t scene_mix(uint32_t a, uint32_t b, int pct)
{
    uint32_t out = 0;
    for (int s = 0; s <= 16; s += 8) out |= ((a >> s & 255) * (uint32_t)(100 - pct) + (b >> s & 255) * (uint32_t)pct + 50) / 100 << s;
    return out;
}

lv_color_t scene_ink(scene_t s)
{
    return lv_color_hex(THEME[theme_get()].ink[s]);
}

static void place_drops(void)
{
    int fall = (int)(lv_tick_elaps(t0) * 120 / 1000);
    for (int i = 0; i < DROPS; i++) {
        int y = (i % 7) * 120 + (i * 37) % 90 + fall;
        int x = (i * 131) % 760 - (y / 840) * 47 - (y % 840) * 26 / 120;      /* gió đẩy sang trái */
        drop[i].x = ((x % 760) + 760) % 760;
        drop[i].y = y % 840 - 120;
    }
}

static lv_area_t drop_area(int i)
{
    return (lv_area_t){ drop[i].x - 7, drop[i].y - 2, drop[i].x + 2, drop[i].y + 25 };
}

static bool drop_hidden(const lv_area_t *a)
{
    return a->y2 < 0 || a->y1 > 719 || a->x1 > 719 || (covered && a->y2 >= 424 && a->y1 <= 696 && a->x2 >= 24 && a->x1 <= 696);
}

static void redraw_drops(void)
{
    for (int i = 0; i < DROPS; i++) {
        lv_area_t a = drop_area(i);
        if (drop_hidden(&a)) continue;
        lv_area_move(&a, rain->coords.x1, 0);
        lv_obj_invalidate_area(rain, &a);
    }
}

static void rain_tick(lv_timer_t *t)
{
    (void)t;
    if (lv_obj_has_flag(rain, LV_OBJ_FLAG_HIDDEN) || screensaver_active() || answer_covers() || alert_active() || LV_ABS(rain->coords.x1) >= 720) return;
    redraw_drops();
    place_drops();
    redraw_drops();
}

static void rain_draw(lv_event_t *e)
{
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_hex(THEME[theme_get()].rain);
    d.opa = LV_OPA_50;
    d.width = 3;
    d.round_start = d.round_end = 1;
    for (int i = 0; i < DROPS; i++) {
        lv_area_t a = drop_area(i);
        if (drop_hidden(&a)) continue;
        d.p1 = (lv_point_precise_t){ rain->coords.x1 + drop[i].x, drop[i].y };
        d.p2 = (lv_point_precise_t){ rain->coords.x1 + drop[i].x - 5, drop[i].y + 23 };
        lv_draw_line(layer, &d);
    }
}

void scene_create(lv_obj_t *root)
{
    shown = SCENE_NONE;
    img = lv_image_create(root);
    rain = lv_obj_create(root);
    lv_obj_remove_style_all(rain);
    lv_obj_set_size(rain, 720, 720);
    lv_obj_remove_flag(rain, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_flag(rain, LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(rain, rain_draw, LV_EVENT_DRAW_MAIN, NULL);
    t0 = lv_tick_get();
    place_drops();
    timer = lv_timer_create(rain_tick, RAIN_MS, NULL);
}

void scene_destroy(void)
{
    lv_timer_delete(timer);
    glass_scene(GLASS_HOME, NULL, NULL);
    if (pic) lv_draw_buf_destroy(pic);
    pic = NULL;
}

typedef struct { const unsigned char *at; size_t left; lv_draw_buf_t *out; } jpeg_t;

static size_t jpeg_in(JDEC *jd, uint8_t *to, size_t n)                 /* to = NULL: bỏ qua n byte */
{
    jpeg_t *j = jd->device;
    n = LV_MIN(n, j->left);
    if (to) memcpy(to, j->at, n);
    j->at += n;
    j->left -= n;
    return n;
}

static int jpeg_out(JDEC *jd, void *block, JRECT *r)
{
    const uint8_t *s = block;                 /* bản tjpgd của LVGL trả về B, G, R */
    for (uint32_t y = r->top; y <= r->bottom; y++) {
        uint8_t *px = lv_draw_buf_goto_xy(((jpeg_t *)jd->device)->out, r->left, y);
        for (uint32_t x = r->left; x <= r->right; x++, s += 3, px += 4) { px[0] = s[0]; px[1] = s[1]; px[2] = s[2]; px[3] = 255; }
    }
    return 1;
}

static lv_draw_buf_t *decode_jpeg(const unsigned char *file, size_t size)
{
    static uint8_t work[4096];
    jpeg_t j = { file, size, NULL };
    JDEC jd;
    if (jd_prepare(&jd, jpeg_in, work, sizeof(work), &j) != JDR_OK) return NULL;
    j.out = lv_draw_buf_create(jd.width, jd.height, LV_COLOR_FORMAT_XRGB8888, 0);
    if (j.out && jd_decomp(&jd, jpeg_out, 0) == JDR_OK) return j.out;
    if (j.out) lv_draw_buf_destroy(j.out);
    return NULL;
}

lv_draw_buf_t *scene_decode(const unsigned char *file, size_t size, bool alpha)
{
    if (file[0] == 0xff) return decode_jpeg(file, size);
    unsigned char *out = NULL;
    unsigned w = 0, h = 0;
    unsigned err = lodepng_decode32(&out, &w, &h, file, size);
    lv_draw_buf_t *buf = (lv_draw_buf_t *)out;                        /* bản lodepng của LVGL trả về lv_draw_buf_t */
    if (err) { if (buf) lv_draw_buf_destroy(buf); return NULL; }
    for (uint32_t y = 0; y < h; y++) {
        uint8_t *px = lv_draw_buf_goto_xy(buf, 0, y);
        for (uint32_t x = 0; x < w * 4; x += 4) { uint8_t r = px[x]; px[x] = px[x + 2]; px[x + 2] = r; }
    }
    if (!alpha) buf->header.cf = LV_COLOR_FORMAT_XRGB8888;            /* ảnh đục: LVGL chép thẳng, khỏi trộn */
    return buf;
}

static void load(scene_t s)
{
    picture_t p = theme_picture(theme_get(), s);
    lv_draw_buf_t *next = scene_decode(p.file, *p.size, false);
    if (!next) return;
    lv_image_set_src(img, next);
    glass_scene(GLASS_HOME, img, glass_on() ? next : NULL);
    if (pic) lv_draw_buf_destroy(pic);
    pic = next;
}

void scene_set(scene_t s, bool rainy)
{
    if (s != shown) { shown = s; load(s); }
    if (rainy) lv_obj_remove_flag(rain, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(rain, LV_OBJ_FLAG_HIDDEN);
}

void scene_cover(bool on)
{
    if (on == covered) return;
    covered = on;
    lv_obj_invalidate(rain);
}
