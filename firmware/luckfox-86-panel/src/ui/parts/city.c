#include "city.h"
#include "glass.h"
#include <string.h>

#define PNG(name) extern const unsigned char name##_data[]; extern const size_t name##_size
PNG(city_day_apps); PNG(city_wet_apps); PNG(city_dusk_apps); PNG(city_night_apps); PNG(car);

#define SIDE 720
#define TINT 0x121826

static lv_draw_buf_t *pic, *deep;             /* nền màn đang mở; bản mờ của nó cho city_water() */
static lv_obj_t *back;                        /* object đang mang pic */
static city_t shown;
static scene_t shown_for;

bool city_on(void) { return theme_get() == THEME_CITY; }

/* ---- dựng ảnh ---- */

static lv_draw_buf_t *photo(scene_t s, bool side)
{
    static const picture_t APPS[SCENES] = {
        [SCENE_DAY] = { city_day_apps_data, &city_day_apps_size }, [SCENE_WET] = { city_wet_apps_data, &city_wet_apps_size },
        [SCENE_DUSK] = { city_dusk_apps_data, &city_dusk_apps_size }, [SCENE_NIGHT] = { city_night_apps_data, &city_night_apps_size } };
    picture_t p = side ? APPS[s] : theme_picture(THEME_CITY, s);
    return scene_decode(p.file, *p.size, false);
}

static void cover(lv_draw_buf_t *to, int y1, int y2, uint32_t color, int opa)
{
    const uint32_t c[3] = { color & 255, color >> 8 & 255, color >> 16 }, k = (uint32_t)opa * 256 / 100;
    for (int y = y1; k && y < y2; y++) {
        uint8_t *px = lv_draw_buf_goto_xy(to, 0, (uint32_t)y);
        for (int x = 0; x < SIDE; x++, px += 4) for (int i = 0; i < 3; i++) px[i] = (uint8_t)((px[i] * (256 - k) + c[i] * k) >> 8);
    }
}

static void lines(lv_draw_buf_t *to, int y, const lv_draw_buf_t *from, int y0, int n)          /* y <= y0 nếu là cùng một ảnh */
{
    for (int i = 0; i < n; i++) memmove(lv_draw_buf_goto_xy(to, 0, (uint32_t)(y + i)), lv_draw_buf_goto_xy(from, 0, (uint32_t)(y0 + i)), SIDE * 4);
}

lv_draw_buf_t *city_paint(scene_t s, const city_t *k)
{
    lv_draw_buf_t *b = photo(k->night && s == SCENE_NIGHT ? SCENE_DUSK : s, k->side);
    if (!b) return NULL;
    int end = k->night ? k->night : SIDE;
    if (k->clear < end) {                     /* làm mờ trước, vì phần nét có thể lấy từ dòng nằm trong vùng mờ */
        lv_draw_buf_t *top = k->from ? photo(s, k->side) : NULL;
        glass_blur(b, k->clear, end, b, 62, 0);
        if (top) { lines(b, 0, top, k->from, k->clear); lv_draw_buf_destroy(top); }
        cover(b, k->clear, end, k->tint, k->opa);
    } else if (k->from) lines(b, 0, b, k->from, k->clear);
    cover(b, 0, k->clear, 0x0b1020, k->dim);
    lv_draw_buf_t *night = k->night ? photo(SCENE_NIGHT, false) : NULL;
    if (night) {
        lines(b, k->night, night, 300, SIDE - k->night);
        cover(b, k->night, SIDE, 0x0b1020, 50);
        lv_draw_buf_destroy(night);
    }
    if (k->clear && k->clear < SIDE) cover(b, k->clear, k->clear + 2, 0xffffff, 33);
    return b;
}

void city_free(void)
{
    if (pic) lv_draw_buf_destroy(pic);
    if (deep) lv_draw_buf_destroy(deep);
    pic = deep = NULL;
}

static void back_gone(lv_event_t *e) { if (lv_event_get_target_obj(e) == back) back = NULL; }

bool city_back(lv_obj_t *root, city_t look)
{
    scene_t s = look.at ? look.at : scene_screen();
    bool fresh = !pic || shown_for != s || memcmp(&look, &shown, sizeof(look));
    if (fresh) {
        city_free();
        shown = look;
        shown_for = s;
        pic = city_paint(shown_for, &look);
    }
    if (!back || lv_obj_get_parent(back) != root) {
        back = lv_image_create(root);
        lv_obj_add_event_cb(back, back_gone, LV_EVENT_DELETE, NULL);
        lv_obj_move_to_index(back, 0);
    }
    lv_image_set_src(back, pic);              /* đổi look giữa chừng: thay ảnh ngay trên object cũ */
    lv_obj_invalidate(back);
    return fresh;
}

lv_draw_buf_t *city_picture(void) { return pic; }

void city_frost(int x, int y, int w, int h, int radius)
{
    lv_draw_buf_t *soft = pic ? lv_draw_buf_create(SIDE, SIDE, LV_COLOR_FORMAT_XRGB8888, 0) : NULL;
    if (!soft) return;
    bool done = glass_blur(soft, y, y + h, pic, 80, 0);
    for (int i = 0; done && i < h; i++) {
        int d = LV_MAX(radius - LV_MIN(i, h - 1 - i), 0), in = radius - (int)lv_sqrt32((uint32_t)(radius * radius - d * d));       /* góc bo ăn vào bao nhiêu */
        memcpy(lv_draw_buf_goto_xy(pic, (uint32_t)(x + in), (uint32_t)(y + i)), lv_draw_buf_goto_xy(soft, (uint32_t)(x + in), (uint32_t)(y + i)), (size_t)(w - 2 * in) * 4);
    }
    lv_draw_buf_destroy(soft);
}

/* ---- vẽ ---- */

static void image(lv_layer_t *l, const lv_draw_buf_t *b)
{
    static const lv_area_t ALL = { 0, 0, SIDE - 1, SIDE - 1 };
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = b;
    if (b) lv_draw_image(l, &d, &ALL);
}

void city_draw(lv_layer_t *l) { image(l, pic); }

void city_shade(lv_layer_t *l, int x, int y, int w, int h, uint32_t color, int opa)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.bg_opa = (lv_opa_t)(opa * 255 / 100);
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

void city_water(lv_layer_t *l, int x, int y1, int w, int y2, uint32_t color)
{
    if (!deep && pic) {
        deep = lv_draw_buf_create(SIDE, SIDE, LV_COLOR_FORMAT_XRGB8888, 0);
        if (deep && !glass_blur(deep, 0, SIDE, pic, 80, 60)) { lv_draw_buf_destroy(deep); deep = NULL; }
    }
    lv_area_t old = l->_clip_area, clip = { LV_MAX(old.x1, x), LV_MAX(old.y1, y1), LV_MIN(old.x2, x + w - 1), LV_MIN(old.y2, y2 - 1) };
    if (clip.x1 > clip.x2 || clip.y1 > clip.y2) return;
    l->_clip_area = clip;
    image(l, deep);
    l->_clip_area = old;
    city_shade(l, x, y1, w, y2 - y1, color, 50);
    city_shade(l, x, y1, w, 4, scene_mix(color, 0xffffff, 72), 100);
}

/* Màu và độ đậm của lớp kính: tối nền đi rồi nhuốm màu riêng của ô */
static uint32_t pane_color(uint32_t accent, bool full, lv_opa_t *opa)
{
    *opa = full ? 215 : 153;
    return full ? accent : scene_mix(scene_mix(0, TINT, 50), scene_mix(TINT, accent, 86), 26);
}

void city_pane(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t accent, bool full)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(pane_color(accent, full, &d.bg_opa));
    d.radius = radius;
    d.border_color = lv_color_white();
    d.border_opa = 60;
    d.border_width = 2;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

bool city_glass(lv_obj_t *o, uint32_t accent, bool full)
{
    lv_opa_t opa;
    lv_color_t c = lv_color_hex(pane_color(accent, full, &opa));
    if (lv_obj_get_style_outline_width(o, 0) == 2 && lv_color_eq(lv_obj_get_style_bg_color(o, 0), c) && lv_obj_get_style_bg_opa(o, 0) == opa) return false;
    lv_obj_set_style_bg_color(o, c, 0);
    lv_obj_set_style_bg_opa(o, opa, 0);
    lv_obj_set_style_outline_color(o, lv_color_white(), 0);    /* viền nằm trong ô; dùng border thì con của ô bị đẩy vào 2 px */
    lv_obj_set_style_outline_opa(o, 60, 0);
    lv_obj_set_style_outline_width(o, 2, 0);
    lv_obj_set_style_outline_pad(o, -2, 0);
    return true;
}

lv_color_t city_glow(uint32_t accent) { return lv_color_hex(scene_mix(accent, 0xffffff, 22)); }

void city_car(lv_layer_t *l, int x, int y, int pct, uint32_t glow)
{
    static lv_draw_buf_t *buf;
    lv_draw_rect_dsc_t r;
    lv_draw_rect_dsc_init(&r);
    r.radius = LV_RADIUS_CIRCLE;
    r.bg_color = lv_color_hex(glow);
    r.bg_opa = 115;
    lv_area_t a = { x - 60 * pct / 100, y + 9 * pct / 100, x + 60 * pct / 100, y + 29 * pct / 100 };
    lv_draw_rect(l, &r, &a);
    if (!buf) buf = scene_decode(car_data, car_size, true);
    if (buf) {
        lv_draw_image_dsc_t d;
        lv_draw_image_dsc_init(&d);
        d.src = buf;
        d.scale_x = d.scale_y = LV_SCALE_NONE * pct / 100;
        int left = x - 73 * pct / 100, top = y - 45 * pct / 100;
        a = (lv_area_t){ left, top, left + buf->header.w - 1, top + buf->header.h - 1 };
        lv_draw_image(l, &d, &a);
    }
    r.bg_opa = LV_OPA_COVER;
    a = (lv_area_t){ x - 57 * pct / 100, y + 4 * pct / 100, x + 57 * pct / 100, y + 9 * pct / 100 };
    lv_draw_rect(l, &r, &a);
}
