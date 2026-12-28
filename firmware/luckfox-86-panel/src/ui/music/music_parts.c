#include "music_parts.h"
#include "city.h"
#include "disc.h"
#include "land.h"
#include "music_catalog.h"
#include "music_data.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <math.h>
#include <stdio.h>

#define COVER(n) extern const unsigned char cover_##n##_data[], cover_small_##n##_data[]; extern const size_t cover_##n##_size, cover_small_##n##_size;
COVER(1) COVER(2) COVER(3) COVER(4) COVER(5) COVER(6) COVER(7)

static lv_obj_t *bar, *edge, *line, *disc, *title, *artist, *play;
static uint32_t color;

lv_color_t music_ink(void) { return lv_color_hex(city_on() ? 0xffffff : land_on() ? land()->ink : 0xfff3e2); }
lv_color_t music_key(void) { return lv_color_hex(city_on() ? 0xffd9a0 : land_on() ? land()->ripe : 0xfff3e2); }

void music_pill(lv_obj_t *o, bool on, uint32_t off, int tier)
{
    if (city_on()) city_glass(o, on ? 0xffd9a0 : 0xffffff, on);
    else lv_obj_set_style_bg_color(o, on ? MUSIC_KEY : lv_color_hex(land_on() ? land()->tier[tier] : off), 0);
    lv_obj_set_style_text_color(o, on ? MUSIC_DARK : MUSIC_INK, 0);
}

static void free_disc(lv_event_t *e)
{
    lv_image_dsc_t *dsc = lv_event_get_user_data(e);
    lv_image_cache_drop(dsc);
    lv_free((void *)dsc->data);
    lv_free(dsc);
}

lv_obj_t *disc_picture(lv_obj_t *p, int x, int y, int d, int from, int w, uint32_t song, uint32_t accent)
{
    lv_obj_t *img = lv_image_create(p);
    lv_obj_set_pos(img, x, y);
    uint32_t *px = lv_malloc((size_t)w * d * 4);
    lv_image_dsc_t *dsc = lv_malloc(sizeof(*dsc));
    if (!px || !dsc) { lv_free(px); lv_free(dsc); return img; }
    float r = (float)d / 2;
    disc_render(px, w, d, r - (float)from, r, r, song, accent, 0, false);
    for (int j = 0; j < d; j++)
        for (int i = 0; i < w; i++) {
            float dx = (float)(i + from) + 0.5f - r, dy = (float)j + 0.5f - r, a = LV_CLAMP(0.0f, r - sqrtf(dx * dx + dy * dy) + 0.5f, 1.0f);
            if (a < 1) px[j * w + i] = 0x1a1530 | (uint32_t)(a * 255) << 24;
        }
    *dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_ARGB8888, .w = w, .h = d, .stride = w * 4 },
                             .data_size = (uint32_t)(w * d * 4), .data = (uint8_t *)px };
    lv_image_set_src(img, dsc);
    lv_obj_add_event_cb(img, free_disc, LV_EVENT_DELETE, dsc);
    return img;
}

/* Ảnh bìa đã tải về, co lại còn side×side; NULL nếu không đọc được */
static uint32_t *read_art(const char *path, int side)
{
    enum { S = CATALOG_ART };
    FILE *f = path && path[0] ? fopen(path, "rb") : NULL;
    if (!f) return NULL;
    uint32_t *all = lv_malloc(S * S * 4), *px = side == S ? all : lv_malloc((size_t)side * side * 4);
    bool ok = all && px && fread(all, S * S * 4, 1, f) == 1;
    fclose(f);
    if (ok && px != all) disc_scale(px, side, all, S);
    if (px != all) lv_free(all);
    if (!ok) { lv_free(px); return NULL; }
    return px;
}

lv_obj_t *artist_picture(lv_obj_t *p, int x, int y, int d, const album_t *a)
{
    lv_obj_t *img = disc_picture(p, x, y, d, 0, d, a->color, a->accent);
    const lv_image_dsc_t *dsc = lv_image_get_src(img);
    uint32_t *art = dsc ? read_art(a->art, CATALOG_ART) : NULL;
    if (art) disc_label((uint32_t *)dsc->data, d, d, (float)d / 2, (float)d / 2, (float)d * 0.36f, art, CATALOG_ART, 0, 100);
    lv_free(art);
    return img;
}

/* Bìa thật: bo góc như các bìa vẽ sẵn */
static lv_obj_t *art_picture(lv_obj_t *p, const album_t *a, int side)
{
    int r = side / 16;
    uint32_t *px = read_art(a->art, side);
    lv_image_dsc_t *dsc = px ? lv_malloc(sizeof(*dsc)) : NULL;
    if (!dsc) {
        lv_free(px);
        lv_obj_t *o = box(p, side, side, lv_color_hex(a->accent));
        lv_obj_set_style_radius(o, r, 0);
        lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_center(lbl(o, icon_font(170), MUSIC_DARK, 0, 0, icon_utf8("music")));
        return o;
    }
    for (int j = 0; j < r; j++)
        for (int i = 0; i < r; i++) {
            float dx = (float)(r - i) - 0.5f, dy = (float)(r - j) - 0.5f, k = LV_CLAMP(0.0f, (float)r - sqrtf(dx * dx + dy * dy) + 0.5f, 1.0f);
            uint32_t keep = (uint32_t)(k * 255) << 24 | 0xffffff;
            px[j * side + i] &= keep;
            px[j * side + side - 1 - i] &= keep;
            px[(side - 1 - j) * side + i] &= keep;
            px[(side - 1 - j) * side + side - 1 - i] &= keep;
        }
    *dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_ARGB8888, .w = side, .h = side, .stride = side * 4 },
                             .data_size = (uint32_t)(side * side * 4), .data = (uint8_t *)px };
    lv_obj_t *img = lv_image_create(p);
    lv_image_set_src(img, dsc);
    lv_obj_add_event_cb(img, free_disc, LV_EVENT_DELETE, dsc);
    return img;
}

lv_obj_t *cover_picture(lv_obj_t *p, int x, int y, const album_t *a, bool small)
{
    int cover = a->cover;
    if (!cover) {
        lv_obj_t *o = art_picture(p, a, small ? 216 : 320);
        lv_obj_set_pos(o, x, y);
        return o;
    }
#define ROW(n) { { cover_##n##_data, &cover_##n##_size }, { cover_small_##n##_data, &cover_small_##n##_size } }
    static const struct { const unsigned char *data; const size_t *size; } PNG[7][2] = { ROW(1), ROW(2), ROW(3), ROW(4), ROW(5), ROW(6), ROW(7) };
    lv_obj_t *img = stage_picture(p, PNG[cover - 1][small].data, *PNG[cover - 1][small].size, true);
    lv_obj_set_pos(img, x, y);
    return img;
}

static void triangle(lv_layer_t *l, int x, int y, const int p[6], lv_color_t c)
{
    lv_draw_triangle_dsc_t d;
    lv_draw_triangle_dsc_init(&d);
    d.bg_color = c;
    d.bg_opa = LV_OPA_COVER;
    for (int i = 0; i < 3; i++) { d.p[i].x = x + p[2 * i]; d.p[i].y = y + p[2 * i + 1]; }
    lv_draw_triangle(l, &d);
}

void draw_boat(lv_layer_t *l, int x, int sea, lv_color_t sail)
{
    triangle(l, x, sea, (int[]){ -2, -49, -2, -11, -21, -11 }, MUSIC_INK);
    triangle(l, x, sea, (int[]){ 3, -41, 19, -11, 3, -11 }, sail);
    triangle(l, x, sea, (int[]){ -26, -7, 26, -7, 19, 6 }, lv_color_hex(0x7259c9));
    triangle(l, x, sea, (int[]){ -26, -7, 19, 6, -19, 6 }, lv_color_hex(0x7259c9));
}

void draw_sea(lv_layer_t *l, int sea)
{
    if (land_on()) { land_tier(l, land(), sea + 5, 0, land()->tier[7]); return; }
    if (city_on()) { land_rect(l, 0, sea, 720, 720 - sea, 0, 0x141b2c); return; }
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = wave_strip();
    d.recolor = MUSIC_DARK;
    d.recolor_opa = LV_OPA_COVER;
    lv_area_t a = { 0, sea - WAVE_H / 2, WAVE_W - 1, sea + WAVE_H / 2 - 1 };
    lv_draw_image(l, &d, &a);
    lv_draw_rect_dsc_t r;
    lv_draw_rect_dsc_init(&r);
    r.bg_color = MUSIC_DARK;
    a = (lv_area_t){ 0, sea + WAVE_H / 2, 719, 719 };
    lv_draw_rect(l, &r, &a);
}

/* ---- thanh đang phát ---- */

static void open_player(lv_event_t *e) { (void)e; screen_open(&screen_music); }

static void press(lv_event_t *e)
{
    music_command((music_cmd_t)(intptr_t)lv_event_get_user_data(e), 0);
    minibar_update();
}

static lv_obj_t *button(int x, const char *icon, music_cmd_t cmd)
{
    lv_obj_t *b = box(bar, 88, MINI_H, MUSIC_DARK);
    lv_obj_set_pos(b, x, 0);
    lv_obj_set_style_bg_opa(b, 0, 0);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, press, LV_EVENT_CLICKED, (void *)(intptr_t)cmd);
    lv_obj_t *l = lbl(b, icon_font(50), MUSIC_INK, 0, 0, icon_utf8(icon));
    lv_obj_center(l);
    return l;
}

static lv_obj_t *label(const lv_font_t *f, int baseline)
{
    lv_obj_t *l = text_at(bar, f, MUSIC_INK, 104, baseline, "");
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 420, f->line_height);
    return l;
}

static void draw_edge(lv_event_t *e) { land_edge(lv_event_get_layer(e), 0, 720 - MINI_H, 0, land()->tier[7], land()->bank); }

void minibar_create(lv_obj_t *p)
{
    edge = box(p, 720, LAND_EDGE, lv_color_black());
    lv_obj_set_y(edge, 720 - MINI_H - LAND_EDGE / 2);
    lv_obj_set_style_bg_opa(edge, 0, 0);
    lv_obj_remove_flag(edge, LV_OBJ_FLAG_CLICKABLE);
    if (land_on()) lv_obj_add_event_cb(edge, draw_edge, LV_EVENT_DRAW_MAIN, NULL);
    bar = box(p, 720, MINI_H, lv_color_hex(city_on() ? 0x0f1626 : land_on() ? land()->tier[7] : 0x30294f));
    if (city_on()) lv_obj_set_style_bg_opa(bar, LV_OPA_60, 0);
    lv_obj_set_pos(bar, 0, 720 - MINI_H);
    lv_obj_set_style_radius(bar, 0, 0);
    lv_obj_add_event_cb(bar, open_player, LV_EVENT_CLICKED, NULL);
    line = box(bar, 0, 4, MUSIC_KEY);
    lv_obj_set_style_radius(line, 0, 0);
    if (land_on()) lv_obj_set_y(line, LAND_EDGE / 2);          /* dưới mép ruộng */
    if (land_on()) lv_obj_move_foreground(edge);
    title = label(fonts_make(28), 40);
    artist = label(fonts_make(22), 69);
    lv_obj_set_style_text_opa(artist, 179, 0);
    play = button(536, "pause", MUSIC_PAUSE);
    button(628, "skip-next", MUSIC_NEXT);
    disc = NULL;
    minibar_update();
}

bool minibar_update(void)
{
    show(bar, music_now()->on);
    show(edge, music_now()->on);
    if (!music_now()->on) return false;
    if (!disc || color != (music_now()->color ^ music_now()->accent << 1)) {
        color = music_now()->color ^ music_now()->accent << 1;
        if (disc) lv_obj_delete(disc);
        disc = disc_picture(bar, 24, 14, 60, 0, 60, music_now()->color, music_now()->accent);
        music_label(disc, 30, 30, 15, 100);
    }
    int length = LV_MAX(music_now()->length, 1);
    lv_obj_set_width(line, 720 * LV_CLAMP(0, music_now()->at, length) / length);
    set_text(title, music_now()->title);
    set_text(artist, music_now()->artist);
    set_text(play, icon_utf8(music_now()->paused ? "play" : "pause"));
    return true;
}
