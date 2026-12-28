#include "pano.h"
#include "glass.h"
#include "stage.h"

extern const unsigned char hill_left_data[], hill_right_data[];
extern const size_t hill_left_size, hill_right_size;
#define PNG(name) extern const unsigned char name##_data[]; extern const size_t name##_size
PNG(terrace_day_pins); PNG(terrace_wet_pins); PNG(terrace_dusk_pins); PNG(terrace_night_pins);
PNG(terrace_day_apps); PNG(terrace_wet_apps); PNG(terrace_dusk_apps); PNG(terrace_night_apps);
PNG(city_day_pins); PNG(city_wet_pins); PNG(city_dusk_pins); PNG(city_night_pins);
PNG(city_day_apps); PNG(city_wet_apps); PNG(city_dusk_apps); PNG(city_night_apps);

/* sky: nền trời rồi ba vòng quanh mặt trời, từ ngoài vào; cùng số với bảng cảnh trong mau.html */
static const struct { uint32_t sky[4], hill, ground, sea; int x, y; bool stars; } LOOK[] = {
    [SCENE_DAY]   = { { 0x125f9e, 0x1f74b1, 0x3a8fc4, 0x69b1d6 }, 0x2c7f78, 0x155650, 0x1a6f93, 560, 330, false },
    [SCENE_WET]   = { { 0x24506a, 0x356a80, 0x56889a, 0x8db0b3 }, 0x2b5c67, 0x153f49, 0x1f4a5f, 540, 335, false },
    [SCENE_DUSK]  = { { 0x38296b, 0x5b3279, 0x8b3c7d, 0xc04c70 }, 0x4a2a68, 0x2a1f4d, 0x33265f, 530, 345, true },
    [SCENE_NIGHT] = { { 0x070a1c, 0x0b112b, 0x111a3e, 0x1a2755 }, 0x10183a, 0x090e24, 0x0d1431, 560, 335, true },
};

/* Theme có ảnh riêng cho hai màn bên; cùng số với bảng cảnh trong ruong-bac-thang.html và thanh-pho.html */
static const struct { picture_t side[2]; uint32_t ledge, column; } PHOTO[THEMES][SCENES] = {
    [THEME_TERRACE] = {
        [SCENE_DAY] = { { { terrace_day_pins_data, &terrace_day_pins_size }, { terrace_day_apps_data, &terrace_day_apps_size } }, 0x164a30, 0x0a3a45 },
        [SCENE_WET] = { { { terrace_wet_pins_data, &terrace_wet_pins_size }, { terrace_wet_apps_data, &terrace_wet_apps_size } }, 0x1b352e, 0x1a2a33 },
        [SCENE_DUSK] = { { { terrace_dusk_pins_data, &terrace_dusk_pins_size }, { terrace_dusk_apps_data, &terrace_dusk_apps_size } }, 0x3a1826, 0x46182a },
        [SCENE_NIGHT] = { { { terrace_night_pins_data, &terrace_night_pins_size }, { terrace_night_apps_data, &terrace_night_apps_size } }, 0x07140f, 0x24473d },
    },
    [THEME_CITY] = {
        [SCENE_DAY] = { { { city_day_pins_data, &city_day_pins_size }, { city_day_apps_data, &city_day_apps_size } }, 0x16294a, 0x1b3563 },
        [SCENE_WET] = { { { city_wet_pins_data, &city_wet_pins_size }, { city_wet_apps_data, &city_wet_apps_size } }, 0x161d24, 0x212b35 },
        [SCENE_DUSK] = { { { city_dusk_pins_data, &city_dusk_pins_size }, { city_dusk_apps_data, &city_dusk_apps_size } }, 0x1c1428, 0x1e1a3c },
        [SCENE_NIGHT] = { { { city_night_pins_data, &city_night_pins_size }, { city_night_apps_data, &city_night_apps_size } }, 0x07070f, 0x26264a },
    },
};

static lv_obj_t *side[2], *hill[2];
static scene_t shown;
static theme_t theme;                         /* lúc dựng hai màn */
static lv_draw_buf_t *kept[2];                /* ảnh của cảnh kept_for */
static scene_t kept_for;
static theme_t kept_theme;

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
    rect(e, 0, 658, 720, 62, 0, LOOK[shown].ground);
}

static void forget(void)
{
    for (int i = 0; i < 2; i++) {
        if (kept[i]) lv_draw_buf_destroy(kept[i]);
        kept[i] = NULL;
    }
    kept_for = SCENE_NONE;
}

static void set_photos(scene_t s)
{
    bool fresh = kept_for == s && kept_theme == theme;
    for (int i = 0; i < 2; i++) {
        lv_draw_buf_t *old = NULL;
        if (!fresh) {
            lv_draw_buf_t *next = scene_decode(PHOTO[theme][s].side[i].file, *PHOTO[theme][s].side[i].size, false);
            if (!next) continue;
            old = kept[i];
            kept[i] = next;
        }
        if (kept[i]) lv_image_set_src(hill[i], kept[i]);
        glass_scene(i ? GLASS_APPS : GLASS_PINS, hill[i], glass_on() ? kept[i] : NULL);
        if (old) lv_draw_buf_destroy(old);
    }
    kept_for = s;
    kept_theme = theme;
}

uint32_t pano_ledge(void) { return theme != THEME_BAY ? PHOTO[theme][shown].ledge : 0x2a1f4d; }
uint32_t pano_column(void) { return theme != THEME_BAY ? PHOTO[theme][shown].column : 0x30294f; }

void pano_create(lv_obj_t *left, lv_obj_t *right)
{
    shown = SCENE_NONE;
    side[0] = left;
    side[1] = right;
    theme = theme_get();
    if (theme != THEME_BAY) {
        for (int i = 0; i < 2; i++) hill[i] = lv_image_create(side[i]);
        return;
    }
    forget();
    glass_scene(GLASS_PINS, NULL, NULL);
    glass_scene(GLASS_APPS, NULL, NULL);
    hill[0] = stage_picture(left, hill_left_data, hill_left_size, true);
    hill[1] = stage_picture(right, hill_right_data, hill_right_size, true);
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
    if (theme != THEME_BAY) { set_photos(s); return; }
    for (int i = 0; i < 2; i++) {
        lv_obj_set_style_bg_color(side[i], lv_color_hex(LOOK[s].sky[0]), 0);
        lv_obj_set_style_image_recolor(hill[i], lv_color_hex(LOOK[s].hill), 0);
        lv_obj_invalidate(side[i]);
    }
}
