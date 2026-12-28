#include "form.h"
#include "keyboard.h"
#include "land.h"
#include "paint.h"
#include "skin.h"
#include "stage.h"
#include "widgets.h"

#define TOP 112                               /* bậc đầu tiên, ngay dưới tiêu đề */
#define ROW_H 122
#define TILES_H 188

bool form_bay(void) { return theme_get() == THEME_BAY; }

/* ---- nền ---- */

/* Đồng ruộng có nhà sàn và cò; lúc xong thì thêm cò và lúa */
static void draw_field(lv_layer_t *l, const land_t *c, bool done)
{
    paint_rect(l, 0, 0, 720, 460, 0, c->sky[0]);
    land_sun(l, c, done ? 590 : 560, done ? 392 : 420, 95);
    land_rain(l, c);
    land_house(l, 58, 347, 100);
    land_tier(l, c, 446, 0, c->tier[2]);
    land_tier(l, c, 476, 1, c->water);
    land_glint(l, c, 400, 500, 170);
    land_glint(l, c, 470, 518, 110);
    land_glint(l, c, 120, 512, 90);
    if (done) {
        land_reeds(l, 20, 546, 15, 50, c->bank);
        land_stork(l, 250, 488, 86);
        land_stork(l, 350, 492, 67);
    } else land_stork(l, 300, 488, 86);
    land_tier(l, c, 546, 0, c->tier[7]);
}

static void draw_land(lv_layer_t *l, form_t kind)
{
    static const struct { int upper, lower; bool sun; } KEYS[] = {
        [FORM_TYPING] = { 168, 308, true }, [FORM_SLOGAN] = { 168, 308, false }, [FORM_PASS] = { 176, 300, true }, [FORM_PAD] = { 160, 250, true }, [FORM_PAD_BAD] = { 160, 226, false } };
    static const int TILE_TIER[3] = { 3, 5, 7 };
    const land_t *c = land();
    if (kind <= FORM_PAD_BAD) {
        static const int R[3] = { 215, 150, 92 };
        paint_rect(l, 0, 0, 720, 200, 0, c->sky[0]);
        for (int i = 0; i < 3; i++) paint_disc(l, 656, 54, R[i], c->sky[i + 1]);
        if (KEYS[kind].sun) paint_disc(l, 656, 54, 33, c->sun);
        land_rain(l, c);
        land_tier(l, c, KEYS[kind].upper, 0, c->tier[4]);
        land_tier(l, c, KEYS[kind].lower, 1, c->tier[7]);
    } else if (kind <= FORM_WEB) {
        paint_rect(l, 0, 0, 720, 200, 0, c->sky[0]);
        land_sun(l, c, 560, 112, 62);
        land_rain(l, c);
        land_house(l, 494, 28, 77);
        if (kind == FORM_ROWS) for (int i = 0; i < 5; i++) land_tier(l, c, TOP + i * ROW_H, i, c->tier[i + 1]);
        else if (kind == FORM_TILES) for (int i = 0; i < 3; i++) land_tier(l, c, TOP + i * TILES_H, i, c->tier[TILE_TIER[i]]);
        else {
            land_tier(l, c, 104, 0, c->tier[4]);
            land_tier(l, c, 446, 1, c->tier[6]);
            land_tier(l, c, 562, 0, c->tier[7]);
        }
    } else if (kind == FORM_CODE) {
        paint_rect(l, 0, 0, 720, 530, 0, c->sky[0]);
        land_sun(l, c, 690, 470, 90);
        land_rain(l, c);
        land_tier(l, c, 516, 0, c->tier[3]);
        land_tier(l, c, 540, 1, c->water);
        land_tier(l, c, 566, 0, c->tier[7]);
    } else draw_field(l, c, kind == FORM_DONE);
}

static void draw_city(lv_layer_t *l, form_t kind)
{
    static const uint32_t SKY = 0x8ff0ff, WARM = 0xffd9a0;
    if (kind == FORM_WEB) city_pane(l, 24, 446, 672, 124, 28, 0x8fd3ff, false);
    if (kind == FORM_FIELD) city_car(l, 560, 462, 78, SKY);
    if (kind == FORM_HELLO) city_car(l, 600, 470, 78, SKY);
    if (kind == FORM_DONE) { city_car(l, 600, 430, 78, SKY); city_car(l, 470, 480, 48, WARM); }
    if (kind == FORM_CODE) {
        city_shade(l, 0, 560, 720, 160, 0x0f1626, 62);
        city_shade(l, 0, 559, 720, 2, 0xffffff, 53);
    }
}

static void draw(lv_event_t *e)
{
    form_t kind = (form_t)(intptr_t)lv_event_get_user_data(e);
    if (land_on()) draw_land(lv_event_get_layer(e), kind);
    else draw_city(lv_event_get_layer(e), kind);
}

bool form_back(lv_obj_t *page, form_t kind, city_t look)
{
    if (form_bay()) return false;
    bool fresh = city_on() && city_back(page, look);
    lv_obj_t *o = box(page, 720, 720, lv_color_black());
    lv_obj_set_style_radius(o, 0, 0);
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(o, draw, LV_EVENT_DRAW_MAIN_END, (void *)(intptr_t)kind);
    return fresh;
}

/* ---- ô, nút, phím ---- */

static void text_color(lv_obj_t *o, uint32_t color, lv_opa_t opa)
{
    for (uint32_t i = 0; i < lv_obj_get_child_count(o); i++) {
        lv_obj_t *t = lv_obj_get_child(o, (int32_t)i);
        lv_obj_set_style_text_color(t, lv_color_hex(color), 0);
        if (opa) lv_obj_set_style_text_opa(t, opa, 0);
    }
}

static void plain(lv_obj_t *o, uint32_t color, lv_opa_t opa)
{
    lv_obj_set_style_bg_color(o, lv_color_hex(color), 0);
    lv_obj_set_style_bg_opa(o, opa, 0);
}

void form_skin(lv_obj_t *o, part_t part)
{
    if (form_bay()) return;
    const land_t *c = land();
    bool input = part <= PART_BAD, bad = part == PART_BAD || part == PART_WIPE;
    uint32_t ink = part == PART_MAIN ? 0x1a1530 : land_on() && bad ? 0xfff3e2 : skin_ink(0);
    if (land_on()) {
        const uint32_t BG[] = { [PART_INPUT] = c->tier[7], [PART_BAD] = 0xb23a35, [PART_MAIN] = c->ripe, [PART_OFF] = c->tier[6], [PART_BTN] = c->tier[5],
                                [PART_WIPE] = 0xb23a35, [PART_KEY] = c->tier[5], [PART_FN] = c->tier[4], [PART_SPACE] = c->tier[6] };
        plain(o, BG[part], LV_OPA_COVER);
    } else if (part >= PART_KEY) {
        plain(o, part == PART_FN ? 0x0f1626 : 0xffffff, part == PART_FN ? 140 : part == PART_KEY ? 51 : 36);
    } else {
        city_glass(o, part == PART_MAIN ? 0xffc15a : 0xffffff, part == PART_MAIN);
        if (bad) plain(o, 0xc23a3f, 200);
    }
    if (!input) { text_color(o, ink, part == PART_OFF ? 115 : LV_OPA_COVER); return; }
    lv_obj_set_style_text_color(o, lv_color_hex(ink), 0);
    lv_obj_set_style_text_color(o, lv_color_hex(ink), LV_PART_TEXTAREA_PLACEHOLDER);
    lv_obj_set_style_text_opa(o, 150, LV_PART_TEXTAREA_PLACEHOLDER);
    lv_obj_set_style_border_color(o, lv_color_hex(bad ? ink : skin_key(0)), LV_PART_CURSOR | LV_STATE_FOCUSED);
}

void form_keyboard(lv_obj_t *page, lv_obj_t *ta, uint32_t key, uint32_t number, uint32_t fn)
{
    if (land_on()) {
        key = land()->tier[5];
        number = land()->tier[6];
        fn = land()->tier[4];
    } else if (city_on()) {
        key = 0xb0aab8;                       /* mọi phím trong như nhau, nên phím chữ là xám sáng chứ không phải trắng */
        number = fn = 0x0f1626;
    }
    lv_obj_t *kb = keyboard_create(page, ta, lv_color_hex(key), lv_color_hex(number), lv_color_hex(fn));
    if (!city_on()) return;
    lv_obj_set_style_bg_opa(kb, 90, LV_PART_ITEMS);
    lv_obj_set_style_bg_opa(kb, 130, LV_PART_ITEMS | LV_STATE_CHECKED);
}

void form_row(lv_obj_t *row, int i, uint32_t accent)
{
    if (city_on()) city_glass(row, accent, false);
    if (!land_on()) return;
    lv_obj_set_pos(row, 6, TOP + 6 + i * ROW_H);
    lv_obj_set_size(row, 714, ROW_H - 10);
    lv_obj_set_style_bg_opa(row, 0, 0);
    text_color(row, land_ink(land(), i + 1), 0);
    if (lv_obj_get_child_count(row) > 2) lv_obj_set_x(lv_obj_get_child(row, 2), 600);       /* độ dài bài: ra sát lề phải */
}

void form_tile(lv_obj_t *tile, int i, bool on)
{
    if (city_on()) {
        city_glass(tile, on ? 0x8fd3ff : 0xffffff, on);
        if (!on) text_color(tile, 0xffffff, 0);
    }
    if (!land_on()) return;
    const land_t *c = land();
    lv_obj_t *name = lv_obj_get_child(tile, 1);
    lv_obj_set_y(tile, TOP + 20 + i / 3 * TILES_H);
    lv_obj_set_height(tile, 150);
    lv_obj_set_y(name, lv_obj_get_style_y(name, 0) - 18);
    plain(tile, on ? c->ripe : c->tier[i / 3 == 1 ? 7 : 5], LV_OPA_COVER);
    text_color(tile, on ? LAND_DARK : c->ink, 0);
}
