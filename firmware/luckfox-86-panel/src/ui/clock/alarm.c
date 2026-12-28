#include "alarm.h"
#include "backlight.h"
#include "city.h"
#include "land.h"
#include "lang.h"
#include "music_data.h"
#include "paint.h"
#include "player.h"
#include "speaker.h"
#include "stage.h"
#include "widgets.h"
#include <time.h>

#define RISE_MS 60000                         /* nhạc to dần, trời sáng dần trong bấy lâu */
#define MUSIC_WAIT_MS 20000                   /* nhạc không nhúc nhích bấy lâu thì kêu chuông */
#define MUSIC "nhạc buổi sáng nhẹ nhàng"
#define SUN_X 520

static enum { OFF, WAITING, MUSIC_ON, BELLS } state;       /* WAITING: chưa gọi nhạc */
static bool dim;
static uint32_t began, moved_at, called_at;   /* moved_at: lần cuối nhạc nhích thêm */
static int lit, at;

void alarm_start(bool dark)
{
    state = WAITING;
    began = lv_tick_get();
    dim = dark;
    lit = -1;
}

bool alarm_sound(void)
{
    player_t p;
    bool resumed = lv_tick_elaps(called_at) > 1000;         /* vừa thoại xong: nhạc đã phải im, tính giờ lại */
    called_at = lv_tick_get();
    if (state == WAITING) {
        state = MUSIC_ON;
        moved_at = called_at;
        at = 0;
        if (!music_play_query(MUSIC)) { state = BELLS; return false; }
        speaker_rise(RISE_MS);
        return true;
    }
    if (state != MUSIC_ON) return false;
    player_get(&p);
    if (p.at != at || resumed) { at = p.at; moved_at = called_at; }      /* player_ms() chạy cả lúc chưa có tiếng nên không dùng được */
    if (p.on && !p.error[0] && lv_tick_elaps(moved_at) < MUSIC_WAIT_MS) return true;
    player_stop();
    state = BELLS;
    return false;
}

void alarm_light(void)
{
    int top = backlight_get(), pct = BACKLIGHT_MIN + (top - BACKLIGHT_MIN) * (int)LV_MIN(lv_tick_elaps(began), RISE_MS) / RISE_MS;
    if (state == OFF || !dim || pct == lit) return;
    lit = pct;
    backlight_apply(pct);
}

void alarm_stop(void)
{
    if (state == OFF) return;
    if (state == MUSIC_ON) player_stop();
    speaker_rise(0);
    if (dim) backlight_apply(backlight_get());
    state = OFF;
}

/* ---- cảnh bình minh ---- */

int alarm_step(void) { return state == OFF ? ALARM_STEPS : (int)(LV_MIN(lv_tick_elaps(began), RISE_MS) * ALARM_STEPS / RISE_MS); }

static lv_color_t sky(int step)
{
    static const uint32_t KEY[] = { 0x1a1438, 0x7a3a6e, 0xff8d5c, 0xffd98a };      /* đêm, hửng, bình minh, sáng */
    int at = step * 3 * 255 / ALARM_STEPS, i = LV_MIN(at / 255, 2);
    return lv_color_mix(lv_color_hex(KEY[i + 1]), lv_color_hex(KEY[i]), (uint8_t)(at - i * 255));
}

/* Ruộng bậc thang: mọi màu đi từ đêm qua chiều (trời hửng) tới sáng */
static land_t dawn_land(int step)
{
    bool late = step * 2 >= ALARM_STEPS;
    const land_t *a = land_of(late ? SCENE_DUSK : SCENE_NIGHT), *b = land_of(late ? scene_morning() : SCENE_DUSK);
    int pct = (step * 2 - (late ? ALARM_STEPS : 0)) * 100 / ALARM_STEPS;
    land_t c = { .ink = late ? b->ink : 0xfff3e2, .light = b->light };
#define MIX(f) c.f = scene_mix(a->f, b->f, pct)
    for (int i = 0; i < 4; i++) MIX(sky[i]);
    for (int i = 0; i < 8; i++) MIX(tier[i]);
    MIX(sun); MIX(bank); MIX(water); MIX(glint); MIX(ripe);
#undef MIX
    return c;
}

static void draw_land(lv_layer_t *l, int step)
{
    static const int R[3] = { 400, 290, 180 };
    land_t c = dawn_land(step);
    int y = 590 - 130 * step / ALARM_STEPS;
    for (int i = 0; i < 3; i++) paint_disc(l, SUN_X, y, R[i], c.sky[i + 1]);
    paint_disc(l, SUN_X, y, 84, c.sun);
    if (step == ALARM_STEPS) land_rain(l, land_of(scene_morning()));
    land_house(l, 58, 411, 96);
    land_tier(l, &c, 506, 0, c.tier[2]);
    land_tier(l, &c, 530, 1, c.water);
    land_glint(l, &c, 430, 548, 170);
    land_glint(l, &c, 466, 562, 100);
    land_stork(l, 300, 536, 62);
    land_tier(l, &c, 578, 0, c.tier[6]);
}

/* Thành phố: ảnh đêm, chiều, sáng; mỗi lúc giữ hai ảnh, ảnh sau hiện dần trên ảnh trước */
static lv_draw_buf_t *photo[2];
static scene_t photo_of[2];                   /* SCENE_NONE: chưa có */

static void drop_photo(int i)
{
    if (photo[i]) lv_draw_buf_destroy(photo[i]);
    photo[i] = NULL;
    photo_of[i] = SCENE_NONE;
}

void alarm_clear(void) { for (int i = 0; i < 2; i++) drop_photo(i); }

static void take_photos(int step)
{
    bool late = step * 2 >= ALARM_STEPS, whole = step == ALARM_STEPS;
    scene_t want[2] = { whole ? SCENE_NONE : late ? SCENE_DUSK : SCENE_NIGHT, late ? scene_morning() : SCENE_DUSK };
    if (photo[1] && photo_of[1] == want[0]) {
        drop_photo(0);
        photo[0] = photo[1];
        photo_of[0] = photo_of[1];
        photo[1] = NULL;
    }
    for (int i = 0; i < 2; i++) {
        if (photo_of[i] == want[i] && (photo[i] || !want[i])) continue;
        drop_photo(i);
        if (want[i]) photo[i] = city_paint(want[i], &(city_t){ .clear = 720, .dim = 26 });
        photo_of[i] = want[i];
    }
}

static void draw_city(lv_layer_t *l, int step)
{
    static const lv_area_t ALL = { 0, 0, 719, 719 };
    int half = step * 2 >= ALARM_STEPS ? step * 2 - ALARM_STEPS : step * 2;
    for (int i = 0; i < 2; i++) {
        lv_draw_image_dsc_t d;
        lv_draw_image_dsc_init(&d);
        d.src = photo[i];
        if (i && photo[0]) d.opa = (lv_opa_t)(half * 255 / ALARM_STEPS);
        if (photo[i]) lv_draw_image(l, &d, &ALL);
    }
    city_shade(l, 0, 560, 720, 160, 0x0f1626, 72);
    city_shade(l, 0, 558, 720, 3, 0xffffff, 33);
    city_shade(l, 0, 558, 60 + 660 * step / ALARM_STEPS, 3, 0xffd48a, 100);       /* trời sáng tới đâu */
}

void alarm_draw(lv_layer_t *layer, int step)
{
    if (land_on()) { draw_land(layer, step); return; }
    if (city_on()) { draw_city(layer, step); return; }
    static const struct { int r, mix; } RING[] = { { 400, 40 }, { 290, 90 }, { 180, 255 } };
    int y = 800 - 330 * step / ALARM_STEPS;
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = LV_RADIUS_CIRCLE;
    for (int i = 0; i < 3; i++) {
        lv_area_t a = { SUN_X - RING[i].r, y - RING[i].r, SUN_X + RING[i].r - 1, y + RING[i].r - 1 };
        d.bg_color = lv_color_mix(lv_color_hex(0xfff3e2), sky(step), (uint8_t)RING[i].mix);
        lv_draw_rect(layer, &d, &a);
    }
}

void alarm_build(lv_obj_t *cover, int step, const char *text, lv_event_cb_t snooze)
{
    lv_color_t dark = lv_color_hex(0x1a1530), ink = step * 2 < ALARM_STEPS ? STAGE_INK : dark, bg = sky(step), tap = dark;
    char clock[8];
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    lv_snprintf(clock, sizeof(clock), "%02d:%02d", tm.tm_hour, tm.tm_min);
    land_t c = dawn_land(step);
    if (land_on()) { bg = lv_color_hex(c.sky[0]); ink = tap = lv_color_hex(c.ink); }
    if (city_on()) { take_photos(step); bg = lv_color_hex(0x0f1626); ink = tap = lv_color_white(); }
    lv_obj_set_style_bg_color(cover, bg, 0);
    lv_obj_set_style_text_color(cover, ink, 0);
    lv_obj_t *l = text_at(cover, fonts_make(206), ink, 28, 200, clock);
    lv_obj_set_style_text_letter_space(l, -9, 0);
    fit_text(cover, 56, ink, 40, 232, 620, 130, text);
    lv_obj_t *b = stage_button(cover, 32, 592, 344, 96, dark, snooze);
    if (land_on()) lv_obj_set_style_bg_color(b, lv_color_hex(c.ripe), 0);
    if (city_on()) city_glass(b, 0xffc15a, true);
    lv_obj_center(squeeze(lbl(b, FONT_TITLE, theme_get() == THEME_BAY ? STAGE_INK : dark, 0, 0, tr("Ngủ thêm 10 phút")), 304));
    squeeze(text_at(cover, FONT_TITLE, tap, 432, 651, tr("Chạm để dậy")), 210);      /* nằm trên mặt trời */
}
