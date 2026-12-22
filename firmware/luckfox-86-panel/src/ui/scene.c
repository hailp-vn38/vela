#include "scene.h"
#include "alert.h"
#include "answer.h"
#include "screens.h"
#include "src/core/lv_obj_private.h"
#include "src/libs/lodepng/lodepng.h"

#define DROPS 54
#define RAIN_MS 40                            /* 25 hình/giây: mỗi vạch chỉ làm mới vùng nhỏ quanh nó */

extern const unsigned char scene_dusk_data[], scene_day_data[], scene_night_data[], scene_wet_data[];
extern const size_t scene_dusk_size, scene_day_size, scene_night_size, scene_wet_size;

static lv_obj_t *img, *rain;
static lv_timer_t *timer;
static lv_draw_buf_t *pic;
static scene_t shown;
static bool covered;
static uint32_t t0;
static lv_point_t drop[DROPS];

scene_t scene_for(int hour, sky_t sky)
{
    if (hour >= 17 && hour < 19) return SCENE_DUSK;
    if (hour < 6 || hour >= 19) return SCENE_NIGHT;
    return sky == SKY_CLEAR ? SCENE_DAY : SCENE_WET;
}

lv_color_t scene_ink(scene_t s)
{
    return lv_color_hex(s == SCENE_DUSK ? 0xfff3e2 : s == SCENE_NIGHT ? 0xdbe2ff : 0xffffff);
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
    d.color = lv_color_hex(0xffd9cf);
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
    if (pic) lv_draw_buf_destroy(pic);
    pic = NULL;
}

lv_draw_buf_t *scene_decode(const unsigned char *png, size_t size, bool alpha)
{
    unsigned char *out = NULL;
    unsigned w = 0, h = 0;
    unsigned err = lodepng_decode32(&out, &w, &h, png, size);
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
    const unsigned char *png = s == SCENE_DAY ? scene_day_data : s == SCENE_WET ? scene_wet_data : s == SCENE_DUSK ? scene_dusk_data : scene_night_data;
    size_t size = s == SCENE_DAY ? scene_day_size : s == SCENE_WET ? scene_wet_size : s == SCENE_DUSK ? scene_dusk_size : scene_night_size;
    lv_draw_buf_t *next = scene_decode(png, size, false);
    if (!next) return;
    lv_image_set_src(img, next);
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
