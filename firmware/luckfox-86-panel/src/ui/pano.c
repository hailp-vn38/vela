#include "pano.h"
#include "setup.h"

extern const unsigned char hill_left_data[], hill_right_data[];
extern const size_t hill_left_size, hill_right_size;

/* sky: nền trời rồi ba vòng quanh mặt trời, từ ngoài vào; cùng số với bảng cảnh trong mau.html */
static const struct { uint32_t sky[4], hill, ground, sea; int x, y; bool stars; } LOOK[] = {
    [SCENE_DAY]   = { { 0x125f9e, 0x1f74b1, 0x3a8fc4, 0x69b1d6 }, 0x2c7f78, 0x155650, 0x1a6f93, 560, 330, false },
    [SCENE_WET]   = { { 0x24506a, 0x356a80, 0x56889a, 0x8db0b3 }, 0x2b5c67, 0x153f49, 0x1f4a5f, 540, 335, false },
    [SCENE_DUSK]  = { { 0x38296b, 0x5b3279, 0x8b3c7d, 0xc04c70 }, 0x4a2a68, 0x2a1f4d, 0x33265f, 530, 345, true },
    [SCENE_NIGHT] = { { 0x070a1c, 0x0b112b, 0x111a3e, 0x1a2755 }, 0x10183a, 0x090e24, 0x0d1431, 560, 335, true },
};

static lv_obj_t *side[2], *hill[2];
static scene_t shown;

static void rect(lv_event_t *e, int x, int y, int w, int h, int radius, uint32_t color)
{
    lv_area_t o;
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_obj_get_coords(lv_event_get_target_obj(e), &o);
    lv_area_t a = { o.x1 + x, o.y1 + y, o.x1 + x + w - 1, o.y1 + y + h - 1 };
    lv_draw_rect(lv_event_get_layer(e), &d, &a);
}

static void draw(lv_event_t *e)
{
    static const int R[3] = { 430, 300, 185 };
    if (shown == SCENE_NONE) return;
    if (lv_event_get_target_obj(e) == side[1])
        for (int i = 0; i < 3; i++) rect(e, LOOK[shown].x - 720 - R[i], LOOK[shown].y - R[i], 2 * R[i], 2 * R[i], LV_RADIUS_CIRCLE, LOOK[shown].sky[i + 1]);
    else if (LOOK[shown].stars)
        for (int i = 0; i < 16; i++) rect(e, (i * 197 + 40) % 700, (i * 83 + 14) % 250, i % 4 ? 4 : 6, i % 4 ? 4 : 6, LV_RADIUS_CIRCLE, 0xaeb9ec);
    rect(e, 0, 418, 720, 302, 0, LOOK[shown].sea);
    if (lv_event_get_target_obj(e) == side[0]) rect(e, 0, 658, 720, 62, 0, LOOK[shown].ground);
}

void pano_create(lv_obj_t *left, lv_obj_t *right)
{
    shown = SCENE_NONE;
    side[0] = left;
    side[1] = right;
    hill[0] = setup_picture(left, hill_left_data, hill_left_size, true);
    hill[1] = setup_picture(right, hill_right_data, hill_right_size, true);
    lv_obj_set_y(hill[0], 264);
    lv_obj_set_y(hill[1], 342);
    for (int i = 0; i < 2; i++) {
        lv_obj_set_style_image_recolor_opa(hill[i], LV_OPA_COVER, 0);
        lv_obj_set_style_bg_opa(side[i], LV_OPA_COVER, 0);
        lv_obj_add_event_cb(side[i], draw, LV_EVENT_DRAW_MAIN_END, NULL);
    }
}

void pano_set(scene_t s)
{
    if (s == shown) return;
    shown = s;
    for (int i = 0; i < 2; i++) {
        lv_obj_set_style_bg_color(side[i], lv_color_hex(LOOK[s].sky[0]), 0);
        lv_obj_set_style_image_recolor(hill[i], lv_color_hex(LOOK[s].hill), 0);
        lv_obj_invalidate(side[i]);
    }
}
