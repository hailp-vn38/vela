/* Tìm và nối loa Bluetooth. Đĩa ở đáy là panel, loa sóng mạnh nằm vòng trong; nối xong thì mặt nước là âm lượng của loa.
 * Có gì đổi thì dựng lại cả trang, trừ lúc ngón tay còn trên màn. Mẫu: docs/giao-dien/loa.html */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "music_data.h"
#include "music_parts.h"
#include "paint.h"
#include "screens.h"
#include "skin.h"
#include "speakers.h"
#include "stage.h"
#include "widgets.h"

#define TILE 0x30294f
#define KNOWN lv_color_hex(skin_pick(0xffc15a, land()->ripe, 0xffc15a))
#define FRESH lv_color_hex(!land_on() ? 0x8fd3ff : scene_screen() == SCENE_NIGHT ? 0xbfe3d2 : land()->water)
#define CY 740                                /* tâm các vòng, dưới đáy màn */
#define ON_MAP 5
#define DOTS 5
#define STEP_MS 450
#define SEA_0 456                             /* mặt nước khi âm lượng 0 và 100 */
#define SEA_100 186
#define BOAT_X 315

typedef enum { MAP, LIST, LINK, DONE } view_t;

static lv_obj_t *root_obj, *page, *ring[3], *dot[DOTS], *percent, *caption, *playing, *mic_btn;
static lv_timer_t *timer;
static view_t view;
static uint32_t seen, song;                   /* bản dữ liệu và màu bài đã dựng */
static int on, step;
static bool want_map;
static struct { int y, volume; bool moved; } finger;

static uint32_t song_color(void) { return music_now()->on ? music_now()->color : 0xc23a3f; }
static uint32_t song_accent(void) { return music_now()->on ? music_now()->accent : 0xffc15a; }

/* ---- thao tác: đổi trạng thái rồi để tick() dựng lại, vì nút đang bấm nằm trên trang sắp bị xóa ---- */

static void go(view_t v)
{
    view = v;
    seen = 0;
    lv_timer_ready(timer);
}

static void back(lv_event_t *e)
{
    (void)e;
    if (view == LIST) go(MAP);
    else if (view == LINK) { speakers_cancel(); go(MAP); }
    else if (view == MAP && speakers()->on >= 0) { speakers_cancel(); go(DONE); }
    else screen_back();
}

static void find(lv_event_t *e) { (void)e; speakers_find(); go(MAP); }
static void open_list(lv_event_t *e) { (void)e; speakers_cancel(); go(LIST); }
static void to_panel(lv_event_t *e) { (void)e; speakers_leave(false); screen_back(); }
static void forget(lv_event_t *e) { speakers_leave(true); find(e); }

static void pick(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    speakers_cancel();
    if (i == speakers()->on) { go(DONE); return; }
    speakers_link(i);
    go(LINK);
}

/* ---- mảnh dựng ---- */

static lv_obj_t *circle(int x, int y, int r, lv_color_t c)
{
    lv_obj_t *o = box(page, 2 * r, 2 * r, c);
    lv_obj_set_pos(o, x - r, y - r);
    lv_obj_set_style_radius(o, LV_RADIUS_CIRCLE, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

static lv_obj_t *pill(int x, int y, int w, int h, int radius, bool main, const char *text, lv_event_cb_t cb)
{
    lv_obj_t *b = stage_button(page, x, y, w, h, MUSIC_INK, cb);
    lv_obj_set_style_radius(b, radius, 0);
    music_pill(b, main, TILE, 5);
    if (city_on() && main) city_glass(b, 0x8fd3ff, true);
    lv_obj_center(squeeze(ink(lbl(b, fonts_make(28), MUSIC_INK, 0, 0, text)), w - 32));
    return b;
}

/* Thêm hình vào trước chữ của nút */
static void pill_icon(lv_obj_t *b, const char *icon)
{
    squeeze(lv_obj_get_child(b, 0), lv_obj_get_style_width(b, 0) - 78);
    lv_obj_align(lv_obj_get_child(b, 0), LV_ALIGN_CENTER, 23, 0);
    lv_obj_update_layout(b);
    lv_obj_t *i = ink(lbl(b, icon_font(36), MUSIC_INK, 0, 0, icon_utf8(icon)));
    lv_obj_align_to(i, lv_obj_get_child(b, 0), LV_ALIGN_OUT_LEFT_MID, -10, 0);
}

static lv_obj_t *one_line(lv_obj_t *l, int w)
{
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, lv_obj_get_style_text_font(l, 0)->line_height);
    return squeeze(l, w);
}

static void header(const char *text, int w)
{
    header_btn(page, 8, 8, "chevron-left", back);
    one_line(text_at(page, fonts_make(34), MUSIC_INK, 92, 63, text), w);
}

static void record(int x, int y, int d)
{
    lv_obj_t *img = disc_picture(page, x, y, d, 0, d, song_color(), song_accent());
    music_label(img, d / 2, d / 2, d / 4, 100);
}

/* ---- vòng sóng: đang tìm, chọn loa, đang nối ---- */

static void add_device(int i)
{
    static const struct { int x, y; } AT[ON_MAP] = { { 178, 528 }, { 542, 528 }, { 360, 322 }, { 124, 236 }, { 596, 236 } };
    const speaker_t *s = speaker_at(i);
    lv_obj_t *o = stage_button(page, AT[i].x - 108, AT[i].y - 56, 216, 172, MUSIC_INK, NULL);
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_add_event_cb(o, pick, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    lv_obj_t *c = box(o, 104, 104, i == speakers()->on ? MUSIC_INK : s->known ? KNOWN : FRESH);
    lv_obj_set_pos(c, 56, 4);
    lv_obj_set_style_radius(c, LV_RADIUS_CIRCLE, 0);
    lv_obj_remove_flag(c, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_center(lbl(c, icon_font(60), MUSIC_DARK, 0, 0, icon_utf8("speaker")));
    lv_obj_t *l = lbl(o, FONT_BODY, MUSIC_INK, 0, 114, s->name);
    lv_obj_set_style_text_line_space(l, 29 - FONT_BODY->line_height, 0);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 216, 29 + FONT_BODY->line_height);
}

static lv_color_t ring_color(int i, bool lit)
{
    static const uint32_t CALM[] = { 0x4a3377, 0x33265c, 0x251d47 }, LIT[] = { 0x6f4ea8, 0x5c4192, 0x413070 };
    if (city_on()) return lv_color_hex(lit ? 0xd9ccff : 0xa78bff);
    if (land_on()) return lv_color_hex(scene_mix(land()->tier[4 + i], land()->ripe, lit ? 30 : 0));
    return lv_color_hex(lit ? LIT[i] : CALM[i]);
}

static void light_up(void)
{
    for (int i = 0; i < 3 && view == MAP; i++) {
        lv_color_t c = ring_color(i, speakers()->finding && step % 4 == i);
        if (!lv_color_eq(lv_obj_get_style_bg_color(ring[i], 0), c)) lv_obj_set_style_bg_color(ring[i], c, 0);
    }
    for (int i = 0; i < DOTS && view == LINK; i++)
        lv_obj_set_style_bg_color(dot[i], i == step % DOTS || i == (step + DOTS - 1) % DOTS ? KNOWN : lv_color_hex(land_on() ? scene_mix(land()->tier[5], land()->ripe, 35) : 0x8a6fb0), 0);
}

static void build_map(void)
{
    static const int R[] = { 270, 430, 590 };
    const speakers_t *s = speakers();
    char t[96];
    for (int i = 2; i >= 0; i--) {
        ring[i] = circle(360, CY, R[i], ring_color(i, false));
        if (theme_get() == THEME_BAY) continue;
        lv_obj_set_style_border_width(ring[i], land_on() ? 5 : 3, 0);
        lv_obj_set_style_border_color(ring[i], lv_color_hex(land_on() ? land()->bank : 0xc9baff), 0);
        if (!city_on()) continue;
        lv_obj_set_style_border_opa(ring[i], (lv_opa_t)(170 - 45 * i), 0);
        lv_obj_set_style_bg_opa(ring[i], 28, 0);
    }
    if (view == LINK) {
        for (int i = 0; i < DOTS; i++) dot[i] = circle(360, 584 - i * 38, 10, KNOWN);
        lv_obj_center(lbl(circle(360, 280, 90, MUSIC_INK), icon_font(104), MUSIC_DARK, 0, 0, icon_utf8("speaker")));
        record(240, CY - 120, 240);
        lv_snprintf(t, sizeof(t), tr("Đang nối %s"), speaker_at(s->linking)->name);
        header(t, 440);
        pill(560, 14, 136, 72, 36, false, tr("Hủy"), back);
        return;
    }
    record(240, CY - 120, 240);
    for (int i = 0; i < LV_MIN(s->count, ON_MAP); i++) add_device(i);
    header(s->finding ? tr("Đang tìm loa") : s->count ? tr("Chạm loa để nối") : tr("Chưa thấy loa nào"), 390);
    if (!s->finding) header_btn(page, 624, 8, "refresh", find);
    if (s->count > ON_MAP) {
        lv_snprintf(t, sizeof(t), tr("+%d loa"), s->count - ON_MAP);
        pill(486, 14, 132, 72, 36, false, t, open_list);
    }
    if (s->count) return;
    lv_obj_t *l = squeeze(lbl(page, fonts_make(32), MUSIC_INK, 0, 196, tr("Bật loa, giữ nút Bluetooth trên loa\nđến khi đèn nháy.")), 640);
    const lv_font_t *f = lv_obj_get_style_text_font(l, 0);
    lv_obj_set_width(l, 720);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_line_space(l, 44 - f->line_height, 0);
    if (!s->finding) pill_icon(pill(230, 316, 260, 88, 44, true, tr("Tìm lại"), find), "refresh");
}

/* ---- danh sách đủ ---- */

static void add_row(lv_obj_t *list, int i)
{
    const speaker_t *s = speaker_at(i);
    bool used = i == speakers()->on;
    lv_obj_t *r = stage_button(list, 0, 0, 672, 92, FRESH, NULL);
    lv_obj_set_style_radius(r, 28, 0);
    if (city_on()) city_glass(r, used ? 0x8fd3ff : 0xffffff, used);
    else if (!used) music_pill(r, false, TILE, 5);
    lv_obj_add_event_cb(r, pick, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    lv_color_t c = used ? MUSIC_DARK : MUSIC_INK;
    lv_obj_align(lbl(r, icon_font(48), used ? MUSIC_DARK : s->known ? KNOWN : FRESH, 0, 0, icon_utf8("speaker")), LV_ALIGN_LEFT_MID, 24, 0);
    lv_obj_align(one_line(lbl(r, fonts_make(32), c, 0, 0, s->name), s->known ? 380 : 540), LV_ALIGN_LEFT_MID, 96, 0);
    if (!s->known) return;
    lv_obj_t *l = lbl(r, FONT_BODY, c, 0, 0, used ? tr("Đang dùng") : tr("Đã từng nối"));
    lv_obj_set_style_text_opa(l, 191, 0);
    lv_obj_align(l, LV_ALIGN_RIGHT_MID, -24, 0);
}

static void build_list(void)
{
    char t[32];
    int n = speakers()->count;
    lv_obj_t *list = lv_obj_create(page);
    lv_obj_remove_style_all(list);
    lv_obj_set_pos(list, 24, 104);
    lv_obj_set_size(list, 672, 616);
    lv_obj_set_style_pad_ver(list, 8, 0);
    lv_obj_set_style_pad_row(list, 12, 0);
    lv_obj_set_flex_flow(list, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);
    lv_obj_set_scrollbar_mode(list, LV_SCROLLBAR_MODE_OFF);
    for (int known = 1; known >= 0; known--)
        for (int i = 0; i < n; i++) if (speaker_at(i)->known == known) add_row(list, i);
    lv_snprintf(t, sizeof(t), tr_n("%d loa quanh đây", n), n);
    header(t, 500);
    header_btn(page, 624, 8, "refresh", find);
}

/* ---- đã nối ---- */

static int sea(void) { return SEA_0 - (SEA_0 - SEA_100) * speakers()->volume / 100; }

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    int y = sea();
    if (city_on()) {
        city_water(l, 0, y, 720, 720, 0x2468a6);
        city_car(l, 330, y - 28, 90, 0x8fd3ff);
        return;
    }
    if (land_on()) {
        const land_t *c = land();
        paint_rect(l, 0, 0, 720, y + LAND_EDGE, 0, c->sky[0]);
        land_sun(l, c, 300, y - 6, 95);
        land_rain(l, c);
        land_tier(l, c, y, 1, c->water);
        land_glint(l, c, 230, y + 38, 150);
        land_glint(l, c, 60, y + 104, 110);
        land_glint(l, c, 290, y + 136, 90);
        land_stork(l, 330, y + 4, 80);
        land_tier(l, c, 480, 0, c->tier[5]);
        land_tier(l, c, 604, 1, c->tier[7]);
        return;
    }
    draw_boat(l, BOAT_X, sea(), lv_color_hex(song_accent()));
    draw_sea(l, sea());
}

static void show_volume(int old)
{
    char t[8];
    int y = sea();
    lv_snprintf(t, sizeof(t), "%d%%", speakers()->volume);
    set_text(percent, t);
    lv_obj_set_y(percent, y - 24 - (lv_obj_get_style_text_font(percent, 0)->line_height - lv_obj_get_style_text_font(percent, 0)->base_line));
    bool ashore = land_on() && y > 430;       /* nước còn quá nông để chứa chữ: đưa chữ xuống bậc ruộng bên dưới */
    lv_obj_set_y(caption, ashore ? 478 : y + 16);
    if (land_on()) lv_obj_set_style_text_color(caption, lv_color_hex(ashore ? land()->ink : land_wet(land())), 0);
    lv_area_t a = { 0, LV_MIN(old, y) - (city_on() ? 75 : 52), 719, LV_MAX(old, y) + 8 };
    if (!land_on()) lv_obj_invalidate_area(page, &a);
    else lv_obj_invalidate(page);             /* mặt trời đi theo mặt nước */
}

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    if (lv_event_get_code(e) == LV_EVENT_PRESSED) {
        finger.y = p.y;
        finger.volume = p.y > 104 && p.y < 500 ? speakers()->volume : -1;
        finger.moved = false;
        return;
    }
    if (finger.volume < 0 || (!finger.moved && LV_ABS(p.y - finger.y) <= 10)) return;
    finger.moved = true;
    int old = sea();
    speakers_set_volume(finger.volume - (p.y - finger.y) * 100 / (SEA_0 - SEA_100));
    if (sea() != old) show_volume(old);
}

static void part(int x, int y, int w, int h, int radius, lv_color_t c)
{
    lv_obj_t *o = box(page, w, h, c);
    lv_obj_set_pos(o, x, y);
    lv_obj_set_style_radius(o, radius, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
}

static void build_done(void)
{
    lv_obj_set_style_bg_color(page, lv_color_hex(song_color()), 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN_END, NULL);
    lv_obj_add_event_cb(page, touch, LV_EVENT_PRESSED, NULL);
    lv_obj_add_event_cb(page, touch, LV_EVENT_PRESSING, NULL);
    part(484, 460, 40, 26, 0, MUSIC_INK);
    part(600, 460, 40, 26, 0, MUSIC_INK);
    part(452, 132, 220, 340, 36, MUSIC_INK);
    circle(562, 200, 38, MUSIC_DARK);
    circle(562, 200, 14, lv_color_hex(0x3a3158));
    record(468, 258, 188);
    percent = text_at(page, fonts_make(80), MUSIC_INK, 40, 0, "");
    lv_obj_set_style_text_letter_space(percent, -1, 0);
    caption = lbl(page, FONT_BODY, MUSIC_INK, 42, 0, tr("Âm lượng"));
    show_volume(sea());
    one_line(text_at(page, fonts_make(48), MUSIC_INK, 40, 555, speaker_at(on)->name), 640);
    playing = one_line(text_at(page, fonts_make(26), MUSIC_INK, 42, 594, ""), 640);
    lv_obj_set_style_text_opa(playing, 204, 0);
    pill_icon(pill(24, 616, 284, 84, 28, true, tr("Phát ở panel"), to_panel), "tablet");
    pill(320, 616, 200, 84, 28, false, tr("Loa khác"), find);
    pill(532, 616, 164, 84, 28, false, tr("Quên loa"), forget);
    header(tr("Loa đang nối"), 500);
    mic_btn = wake_mic(page, 624);
    lv_obj_set_y(mic_btn, 8);
}

static void update_done(void)
{
    char t[96];
    lv_snprintf(t, sizeof(t), music_now()->on && !music_now()->paused ? tr("Đang phát %s") : tr("Nhạc sẽ phát ra loa này"), music_now()->title);
    set_text(playing, t);
    wake_mic_update(mic_btn);
}

/* ---- */

static void tick(lv_timer_t *t)
{
    (void)t;
    const speakers_t *s = speakers();
    if (s->finding || s->linking >= 0) {
        if (!screensaver_active()) lv_display_trigger_activity(NULL);
        int n = (int)(lv_tick_get() / STEP_MS);
        if (n != step) { step = n; if (seen == speakers_version()) light_up(); }
    }
    if ((seen != speakers_version() || song != song_color()) && !finger_down()) {
        if (s->linking >= 0) view = LINK;
        else if (s->on >= 0 && s->on != on) view = DONE;
        else if (view == LINK || (view == DONE && s->on < 0)) view = MAP;
        seen = speakers_version();
        song = song_color();
        on = s->on;
        lv_obj_clean(root_obj);
        page = box(root_obj, 720, 720, MUSIC_DARK);
        lv_obj_set_style_radius(page, 0, 0);
        lv_obj_set_style_text_color(page, MUSIC_INK, 0);
        if (land_on()) lv_obj_set_style_bg_color(page, lv_color_hex(land()->sky[0]), 0);
        if (city_on()) {
            city_back(root_obj, view == DONE ? (city_t){ .clear = 720, .dim = 42 } : (city_t){ .tint = 0x0b1020, .opa = 25 });
            lv_obj_set_style_bg_opa(page, 0, 0);
        }
        if (view == DONE) build_done();
        else if (view == LIST) build_list();
        else { build_map(); light_up(); }
    }
    if (view == DONE && on >= 0) update_done();
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    on = speakers()->on;
    view = on >= 0 && !want_map ? DONE : MAP;
    want_map = false;
    if (view == MAP && speakers()->linking < 0) speakers_find();
    seen = 0;
    timer = lv_timer_create(tick, 50, NULL);
    tick(NULL);
}

void speaker_find_open(void) { want_map = true; screen_open(&screen_speaker); }

static void destroy(void)
{
    lv_timer_delete(timer);
    speakers_cancel();
}

const screen_t screen_speaker = { .create = create, .destroy = destroy };
