/* Màn chờ: giờ và phút xếp hai tầng, mặt nước cắt ngang làm chữ đổi màu. Đang hẹn giờ thì cả màn là đồng hồ đếm ngược,
 * nước rút dần; đang có nhạc thì là đĩa than; ban ngày mà album có ảnh thì là khung ảnh;
 * có lời nhắc hay hẹn giờ chưa ai xem thì hiện nó. Chạm để thoát; lần chạm đó không lọt xuống màn bên dưới. */
#include "alert.h"
#include "backlight.h"
#include "bloom.h"
#include "city.h"
#include "countdown.h"
#include "disc.h"
#include "home.h"
#include "land.h"
#include "music_data.h"
#include "photo_frame.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "setup.h"
#include "slogan.h"
#include "storage.h"
#include "widgets.h"
#include <string.h>

#define SEA 560                               /* mực nước khi không hẹn giờ */
#define DISC 550
#define REST_MS 1100                          /* vào màn chờ: màn đang mở thu về mặt trời của màn chờ */
#define WAKE_MS 650                           /* chạm để thoát: màn chính nở từ chỗ chạm */

typedef struct { uint32_t sky, ring[2], sun; int x, y, r; uint32_t sea, ink, deep; bool night; } look_t;
static const look_t DUSK  = { 0x2a1f52, { 0x43286a, 0x6b3275 }, 0xd9654f, 500, 470, 140, 0x1a1438, 0xffe3c4, 0x7d5a8e };
static const look_t DAY   = { 0x0f5288, { 0x1a659c, 0x2f7fb2 }, 0xf2c24e, 530, 210, 140, 0x0c3f5e, 0xffffff, 0x6fb2cf };
static const look_t NIGHT = { 0x000000, { 0 }, 0x2b2a3d, 560, 180, 96, 0x05060f, 0x8a4a2c, 0x4a2a22, true };
static const look_t COUNT = { 0x123a30, { 0 }, 0, 0, 0, 0, 0x57b893, 0x7fe0b8, 0x0e3329 };

static int idle_s;                            /* 0: không tự nghỉ */
static int light_pct[2];                      /* đèn nền lúc nghỉ: thường, ban đêm */
static int lit, level_pct;                    /* độ sáng của màn chờ, và độ sáng đang đặt lúc chuyển dần, % */
static const look_t *look;
static lv_obj_t *cover, *digits, *photo, *shore, *half[2], *num[2][2], *bell, *bell_at, *sand, *clock_small;
static lv_obj_t *music, *disc, *music_clock, *music_title;
static lv_obj_t *due, *due_clock, *moon;
static lv_obj_t *motto[2];                    /* slogan: bóng đen để đọc được trên ảnh sáng, rồi chữ */
static const char *due_text;                  /* cái đang hiện trên due; NULL: chưa dựng */
static lv_draw_buf_t *photo_buf;              /* ảnh thành phố, chỉ giữ lúc màn chờ đang hiện */
static uint32_t *disc_px, disc_color;
static lv_image_dsc_t dsc;

static void light(void *o, int32_t pct) { (void)o; level_pct = pct; backlight_apply(pct); }

static void circle(lv_layer_t *layer, int r, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = LV_RADIUS_CIRCLE;
    d.bg_color = lv_color_hex(color);
    lv_area_t a = { look->x - r, look->y - r, look->x + r - 1, look->y + r - 1 };
    lv_draw_rect(layer, &d, &a);
}

static void draw_sky(lv_event_t *e)
{
    lv_layer_t *layer = lv_event_get_layer(e);
    if (!look || (city_on() && !look->night)) return;
    if (land_on() && !look->night) { land_sun(layer, land_of(scene_now()), look->x, look->y, 110); return; }
    if (look->ring[0]) { circle(layer, 330, look->ring[0]); circle(layer, 230, look->ring[1]); }
    if (look->r) circle(layer, look->r, look->sun);
}

/* ---- hai cảnh kia ---- */

enum { BLACK = SCENES, TIMING, LOOKS = TIMING + SCENES };      /* sau các cảnh: ban đêm nền đen, rồi hẹn giờ theo cảnh */

static const look_t *themed(int i)
{
    static look_t out[2][LOOKS];              /* mỗi theme một ô nhớ, vì set_look() so con trỏ */
    const land_t *c = land_of(i == BLACK ? SCENE_NIGHT : i >= TIMING ? i - TIMING : i);
    look_t *l = &out[city_on()][i];
    if (city_on()) {
        *l = (look_t){ 0x0f1626, { 0x2468a6, 0x8fd3ff }, 0xffc15a, 500, 470, 140, 0x0f1626, 0xffffff, 0x8fb6e8 };
        if (i == BLACK) *l = (look_t){ 0, { 0 }, 0x2f3652, 560, 180, 0, 0, 0x4f5a86, 0x2f3652, true };
        if (i >= TIMING) { l->sea = 0x3fa587; l->deep = 0xffffff; }
    } else {
        *l = (look_t){ c->sky[0], { c->sky[1], c->sky[2] }, c->sun, 500, 330, 73, c->tier[4], c->ink, c->tier[1] };
        if (i == BLACK) *l = (look_t){ 0, { 0 }, 0x1c2a24, 560, 180, 96, 0x030806, 0x5b7a3a, 0x2c3d20, true };
        if (i >= TIMING) { l->sea = c->water; l->deep = land_wet(c); }
    }
    return l;
}

static bool timing(void) { return look && look->sea != 0x0f1626 && !look->night; }          /* ở Thành phố */

/* Mặt nước hay bờ ruộng, đè lên chỗ hai nửa gặp nhau */
static void draw_shore(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    int y = a.y1 + LAND_EDGE / 2;
    if (!look) return;
    if (land_on()) land_edge(l, 0, y, 0, look->sea, look->night ? 0x0c211a : land_of(scene_now())->bank);
    else if (look->night || timing()) land_rect(l, 0, y - 1, 720, 2, 0, look->night ? 0x39406a : 0xc9ffe9);
}

static void drop_photo(void)
{
    lv_image_set_src(photo, NULL);
    if (photo_buf) lv_draw_buf_destroy(photo_buf);
    photo_buf = NULL;
}

/* Đồng hồ: dưới mặt nước là ảnh đã làm mờ. Hẹn giờ: mực nước chạy nên cả ảnh để nét, nước là một lớp màu trong */
static void take_photo(void)
{
    city_t c = { .clear = timing() ? 720 : SEA, .dim = timing() ? 42 : 25, .tint = 0x0f1626, .opa = 50 };
    drop_photo();
    if (!city_on() || look->night) return;
    photo_buf = city_paint(scene_now(), &c);
    if (photo_buf) lv_image_set_src(photo, photo_buf);
}

/* ---- đồng hồ và hẹn giờ ---- */

static void set_look(const look_t *l)
{
    if (l == look) return;
    look = l;
    lv_obj_set_style_bg_color(digits, lv_color_hex(l->sky), 0);
    lv_obj_set_style_bg_color(half[1], lv_color_hex(l->sea), 0);
    for (int i = 0; i < 2; i++)
        for (int k = 0; k < 2; k++) lv_obj_set_style_text_color(num[i][k], lv_color_hex(i ? l->deep : l->ink), 0);
    bool bay = theme_get() == THEME_BAY;
    take_photo();
    lv_obj_set_style_bg_opa(half[1], !photo_buf ? LV_OPA_COVER : timing() ? 140 : 0, 0);
    lv_obj_set_style_text_color(sand, lv_color_hex(l->ink), 0);
    lv_obj_set_style_text_color(clock_small, lv_color_hex(l->deep), 0);
    lv_color_t amber = lv_color_hex(bay ? 0xffc15a : land_on() ? land_of(scene_now())->ripe : l->night ? 0x8a7440 : 0xffd48a);
    lv_obj_set_style_text_color(bell, amber, 0);
    lv_obj_set_style_text_color(bell_at, amber, 0);
    show(shore, !bay);
    lv_obj_invalidate(digits);
    int want = light_pct[l->night];
    lit = LV_MIN(backlight_get(), want);
    if (!screensaver_active()) return;        /* đang vào: screensaver_show() giảm dần tới lit */
    lv_anim_delete(cover, light);
    light(cover, lit);
}

static void set_level(int y)
{
    static int level = -1;
    if (y == level) return;
    level = y;
    lv_obj_set_y(shore, y - LAND_EDGE / 2);
    const int base[2] = { 336, 690 };
    lv_font_t *f = fonts_make(440);
    lv_obj_set_height(half[0], y);
    lv_obj_set_pos(half[1], 0, y);
    lv_obj_set_height(half[1], 720 - y);
    for (int k = 0; k < 2; k++) lv_obj_set_y(num[1][k], base[k] - (f->line_height - f->base_line) - y);
}

static void set_digits(const char *a, const char *b)
{
    for (int i = 0; i < 2; i++) { set_text(num[i][0], a); set_text(num[i][1], b); }
}

static void draw_countdown(int left, int total, const char *now)
{
    char a[8], b[8];
    bool hours = left >= 6000;                /* từ 100 phút: giờ và phút */
    lv_snprintf(a, sizeof(a), "%02d", hours ? left / 3600 : left / 60);
    lv_snprintf(b, sizeof(b), "%02d", hours ? left / 60 % 60 : left % 60);
    set_look(theme_get() == THEME_BAY ? &COUNT : themed(TIMING + scene_now()));
    set_level(720 - 720 * LV_MIN(left, total) / total);
    set_digits(a, b);
    set_text(clock_small, now);
}

static bool night(const struct tm *tm) { return tm->tm_hour >= 22 || tm->tm_hour < 6; }

static void draw_clock(const struct tm *tm, bool known)
{
    char a[8] = "--", b[8] = "--";
    if (known) {
        lv_snprintf(a, sizeof(a), "%02d", tm->tm_hour);
        lv_snprintf(b, sizeof(b), "%02d", tm->tm_min);
    }
    if (theme_get() != THEME_BAY) set_look(themed(known && night(tm) ? BLACK : (int)scene_now()));
    else set_look(!known ? &DAY : night(tm) ? &NIGHT : tm->tm_hour >= 17 ? &DUSK : &DAY);
    set_level(SEA);
    set_digits(a, b);
}

/* ---- đĩa than ---- */

static uint32_t dim(uint32_t c, int pct)
{
    return (c >> 16 & 255) * pct / 100 << 16 | (c >> 8 & 255) * pct / 100 << 8 | (c & 255) * pct / 100;
}

static void draw_music(const char *now)
{
    set_text(music_clock, now);
    set_text(music_title, music_now()->title);
    if (disc_px && disc_color == music_now()->color) return;
    if (!disc_px) disc_px = lv_malloc(DISC * DISC * 4);
    if (!disc_px) return;
    dsc.data = (uint8_t *)disc_px;
    disc_color = music_now()->color;
    disc_render(disc_px, DISC, DISC, DISC - 80, DISC - 80, 470, dim(disc_color, 65), dim(music_now()->accent, 78), 0, false);
    lv_image_set_src(disc, &dsc);
    music_label_draw(disc);
    lv_obj_set_style_bg_color(music, lv_color_hex(dim(disc_color, 65)), 0);
    lv_obj_invalidate(music);
}

/* ---- lời nhắc, hẹn giờ chưa ai xem ---- */

static void draw_due(const char *now)
{
    const char *at, *text;
    bool count;
    alert_get(&at, &text, &count);
    if (text != due_text) {
        lv_color_t ink = lv_color_hex(count ? 0x7fe0b8 : 0xffc15a), soft = lv_color_hex(count ? 0x57b893 : 0xc98f3d);
        due_text = text;
        lv_obj_clean(due);
        lv_obj_set_style_bg_color(due, lv_color_hex(count ? 0x0e2620 : 0x2a1a10), 0);
        for (int i = 0; i < 2; i++) {
            static const uint32_t RING[2][2] = { { 0x38220f, 0x4a2c10 }, { 0x14352b, 0x1b4739 } };
            int r = i ? 220 : 330;
            lv_obj_t *o = box(due, 2 * r, 2 * r, lv_color_hex(RING[count][i]));
            lv_obj_set_style_radius(o, LV_RADIUS_CIRCLE, 0);
            lv_obj_set_pos(o, 560 - r, 560 - r);
            lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
        }
        due_clock = text_at(due, fonts_make(206), soft, 30, 198, "");
        lv_obj_set_style_text_letter_space(due_clock, -9, 0);
        fit_text(due, 96, ink, 38, 440, 420, 210, text);
        text_at(due, FONT_TITLE, soft, 40, 689, at);
        lv_obj_t *icon = lbl(due, icon_font(170), ink, 0, 0, icon_utf8(count ? "timer-sand" : "bell"));
        lv_obj_update_layout(icon);
        lv_obj_set_pos(icon, 560 - lv_obj_get_width(icon) / 2, 560 - lv_obj_get_height(icon) / 2);
    }
    set_text(due_clock, now);
}

/* ---- slogan ---- */

/* Đồng hồ: một dòng ở khe giữa giờ và phút. Khung ảnh: tối đa hai dòng ngay trên giờ. Chọn cỡ lớn nhất còn vừa */
static void draw_motto(bool photo)
{
    static char text[SLOGAN_MAX];
    static uint32_t color;
    static bool on_photo;
    static theme_t on_theme;
    uint32_t want = photo ? 0xffffff : look->ink;
    if (!strcmp(text, slogan_get()) && color == want && on_photo == photo && on_theme == theme_get()) return;
    lv_strlcpy(text, slogan_get(), sizeof(text));
    color = want;
    on_photo = photo;
    on_theme = theme_get();
    int x = photo && city_on() ? 44 : 36, bottom = city_on() ? 540 : land_on() ? 544 : 554;       /* đáy chữ ở khung ảnh, trên ô kính hay bờ ruộng */
    int px = photo ? 40 : 26, w = 652;
    lv_font_t *f;
    lv_point_t need;
    for (;; px--) {
        f = fonts_exact(px);
        lv_text_get_size(&need, text, f, 0, 0, photo ? w : LV_COORD_MAX, LV_TEXT_FLAG_NONE);
        if (px <= 20 || (need.x <= w && need.y <= f->line_height * (photo ? 2 : 1))) break;
    }
    int h = photo ? LV_MIN(need.y, 2 * f->line_height) : f->line_height;
    for (int i = 0; i < 2; i++) {
        int off = i ? 0 : 2;
        lv_obj_set_style_text_font(motto[i], f, 0);
        lv_obj_set_size(motto[i], w, h);
        lv_obj_set_pos(motto[i], x + off, (photo ? bottom - h : 359 - h / 2) + off);
        lv_label_set_text(motto[i], text);
    }
    lv_obj_set_style_text_color(motto[1], lv_color_hex(want), 0);
}

/* ---- bật, tắt ---- */

static void refresh(void)
{
    time_t t = time(NULL);
    struct tm tm;
    char now[8] = "--:--";
    localtime_r(&t, &tm);
    bool known = tm.tm_year + 1900 >= 2024;    /* chưa có giờ NTP/RTC */
    if (known) lv_snprintf(now, sizeof(now), "%02d:%02d", tm.tm_hour, tm.tm_min);
    int next = countdown_next(), left = next >= 0 && !countdown[next].held ? countdown_left(next) : 0;
    bool due_on = alert_active(), disc_on = !left && music_now()->on && !due_on;
    const reminder_t *r = reminder_next();
    char when[24] = "";
    if (r) reminder_when(r->at, t, when, sizeof(when));
    set_text(bell_at, when);
    bool photo_on = false;                    /* ban đêm vẫn là đồng hồ nền đen, để phòng tối */
    if (left || disc_on || due_on || (known && night(&tm))) photo_frame_stop();
    else photo_on = photo_frame_run(now, when);
    show(due, due_on);
    show(digits, !disc_on && !due_on && !photo_on);
    if (photo_buf && lv_obj_has_flag(digits, LV_OBJ_FLAG_HIDDEN)) { drop_photo(); look = NULL; }       /* trả 2 MB; hiện lại thì set_look() dựng ảnh mới */
    show(music, disc_on);
    show(sand, left);
    show(clock_small, left);
    show(moon, quiet_on());
    lv_obj_set_y(moon, left && !due_on ? 130 : 40);      /* dưới đồng hồ cát */
    show(bell, !left && r);
    show(bell_at, !left && r);
    if (due_on) draw_due(now);
    else if (left) draw_countdown(left, LV_MAX(countdown[next].total, 1), now);
    else if (disc_on) draw_music(now);
    else if (photo_on) {
        if (look && look->night) { look = NULL; screensaver_relight(); }      /* vừa hết đêm */
    }
    else draw_clock(&tm, known);
    bool said = slogan_get()[0] && !due_on && !left && !disc_on;
    if (said) draw_motto(photo_on);
    show(motto[0], said && photo_on);
    show(motto[1], said);
}

bool screensaver_active(void) { return !lv_obj_has_flag(cover, LV_OBJ_FLAG_HIDDEN); }

/* Mặt trời của màn chờ đang hiện: tâm và màu của đĩa lúc vào, ra */
static bloom_t sun(void)
{
    bloom_t b = { .at = { 360, 360 }, .ring = { 0x57b893, 0x7fe0b8 }, .top = true };
    if (alert_active()) {
        const char *at, *text;
        bool count;
        alert_get(&at, &text, &count);
        b = (bloom_t){ .at = { 560, 560 }, .ring = { count ? 0x57b893 : 0xc98f3d, count ? 0x7fe0b8 : 0xffc15a }, .top = true };
    } else if (!lv_obj_has_flag(music, LV_OBJ_FLAG_HIDDEN)) {
        b = (bloom_t){ .at = { 640, 640 }, .ring = { dim(music_now()->color, 65), dim(music_now()->accent, 78) }, .top = true };
    } else if (lv_obj_has_flag(digits, LV_OBJ_FLAG_HIDDEN)) {            /* khung ảnh */
        b.ring[0] = 0x1f5a8f;
        b.ring[1] = 0x6fbdf0;
    } else if (look && look->r) {             /* hẹn giờ không có mặt trời thì dùng giữa màn */
        b = (bloom_t){ .at = { look->x, look->y }, .ring = { look->ring[1] ? look->ring[1] : 0x14141f, look->sun }, .top = true };
    }
    return b;
}

static void put_away(void)
{
    show(cover, false);
    lv_anim_delete(cover, light);
    lv_free(disc_px);
    disc_px = NULL;
    dsc.data = NULL;
    look = NULL;
    drop_photo();
    due_text = NULL;
    photo_frame_stop();
}

/* Tắt ngay: gọi trợ lý, đến giờ nhắc hay báo lỗi thì không chờ hiệu ứng */
void screensaver_hide(void)
{
    bloom_stop();
    if (!screensaver_active()) return;
    put_away();
    backlight_apply(backlight_get());
}

static void hide(lv_event_t *e)
{
    (void)e;
    bloom_t b = sun();
    lv_draw_buf_t *before = bloom_shot(true);
    lv_indev_get_point(lv_indev_active(), &b.at);
    b.open = true;
    b.ms = WAKE_MS;
    if (alert_active()) alert_close();
    put_away();
    if (before) bloom_start(before, &b);
    animate(cover, light, level_pct, backlight_get(), WAKE_MS);
}

void screensaver_show(void)
{
    if (screensaver_active()) return;
    lv_draw_buf_t *before = bloom_shot(true);
    lit = LV_MIN(backlight_get(), light_pct[0]);
    lv_obj_t *const small[] = { bell_at, clock_small, music_title };
    for (int i = 0; i < 3; i++) use_font(small[i], FONT_TITLE);        /* cỡ chữ có thể đã đổi từ lần nghỉ trước */
    refresh();
    show(cover, true);
    bloom_t b = sun();
    b.ms = REST_MS;
    if (before) bloom_start(before, &b);
    animate(cover, light, backlight_get(), lit, REST_MS);
    if (screen_is(&screen_home)) home_show(PAGE_HOME);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (screensaver_active()) refresh();
    else if (idle_s && !setup_running() && lv_display_get_inactive_time(NULL) >= (uint32_t)idle_s * 1000) screensaver_show();
}

static lv_obj_t *layer(lv_obj_t *p, int h)
{
    lv_obj_t *o = box(p, 720, h, lv_color_black());
    lv_obj_set_style_radius(o, 0, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

static void create_digits(void)
{
    digits = layer(cover, 720);
    lv_obj_add_event_cb(digits, draw_sky, LV_EVENT_DRAW_MAIN_END, NULL);
    photo = lv_image_create(digits);
    for (int i = 0; i < 2; i++) {
        half[i] = layer(digits, 720);
        for (int k = 0; k < 2; k++) {
            num[i][k] = text_at(half[i], fonts_make(440), lv_color_white(), 26, k ? 690 : 336, "");
            lv_obj_set_style_text_letter_space(num[i][k], -20, 0);
        }
    }
    lv_obj_set_style_bg_opa(half[0], 0, 0);
    shore = layer(digits, LAND_EDGE);
    lv_obj_set_style_bg_opa(shore, 0, 0);
    lv_obj_add_event_cb(shore, draw_shore, LV_EVENT_DRAW_MAIN, NULL);
    lv_color_t amber = lv_color_hex(0xffc15a), deep = lv_color_hex(COUNT.deep);
    bell = lbl(digits, icon_font(40), amber, 0, 0, icon_utf8("bell"));
    lv_obj_align(bell, LV_ALIGN_TOP_RIGHT, -51, 614);
    bell_at = text_at(digits, FONT_TITLE, amber, 0, 684, "");
    lv_obj_align(bell_at, LV_ALIGN_TOP_RIGHT, -32, lv_obj_get_style_y(bell_at, 0));
    sand = lbl(digits, icon_font(76), lv_color_hex(COUNT.ink), 612, 32, icon_utf8("timer-sand"));
    clock_small = text_at(digits, FONT_TITLE, deep, 0, 682, "");
    lv_obj_align(clock_small, LV_ALIGN_TOP_RIGHT, -32, lv_obj_get_style_y(clock_small, 0));
}

static void create_music(void)
{
    lv_color_t ink = lv_color_hex(0xffe3c4);
    music = layer(cover, 720);
    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_XRGB8888, .w = DISC, .h = DISC, .stride = DISC * 4 },
                            .data_size = DISC * DISC * 4 };
    disc = lv_image_create(music);
    lv_obj_set_pos(disc, 720 - DISC, 720 - DISC);
    music_label(disc, DISC - 80, DISC - 80, 235, 70);
    music_clock = text_at(music, fonts_make(206), ink, 30, 198, "");
    lv_obj_set_style_text_letter_space(music_clock, -9, 0);
    music_title = text_at(music, FONT_TITLE, ink, 38, 265, "");
    lv_label_set_long_mode(music_title, LV_LABEL_LONG_DOT);
    lv_obj_set_size(music_title, 300, FONT_TITLE->line_height);
}

int screensaver_idle(void) { return idle_s; }
void screensaver_set_idle(int s) { idle_s = s; store_set_int("idle_seconds", s); }
int screensaver_light(bool night) { return light_pct[night]; }

void screensaver_set_light(bool night, int pct, bool save)
{
    light_pct[night] = pct;
    if (save) store_set_int(night ? "saver_night" : "saver_day", pct);
}

void screensaver_relight(void)
{
    if (!screensaver_active()) return;
    lit = LV_MIN(backlight_get(), light_pct[look && look->night]);
    lv_anim_delete(cover, light);
    light(cover, lit);
}

void screensaver_init(void)
{
    idle_s = store_get_int("idle_seconds", 60);
    if (idle_s && (idle_s < 15 || idle_s > 600)) idle_s = 60;
    light_pct[0] = LV_CLAMP(BACKLIGHT_MIN, store_get_int("saver_day", 30), 100);
    light_pct[1] = LV_CLAMP(BACKLIGHT_MIN, store_get_int("saver_night", 10), 100);
    cover = box(lv_layer_top(), 720, 720, lv_color_black());
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, hide, LV_EVENT_CLICKED, NULL);
    create_digits();
    create_music();
    photo_frame_create(cover);
    for (int i = 0; i < 2; i++) {
        motto[i] = lbl(cover, FONT_TITLE, lv_color_black(), 0, 0, "");
        lv_label_set_long_mode(motto[i], LV_LABEL_LONG_DOT);
    }
    lv_obj_set_style_text_opa(motto[0], LV_OPA_70, 0);
    due = layer(cover, 720);
    moon = lbl(cover, icon_font(40), lv_color_hex(0xa78bff), 0, 0, icon_utf8("moon-waning-crescent"));
    lv_obj_align(moon, LV_ALIGN_TOP_RIGHT, -51, 40);
    lv_timer_create(tick, 250, NULL);
}
