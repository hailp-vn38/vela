/* Khám phá nhạc: kệ đĩa kéo ngang, đĩa than trượt ra khỏi bìa đang chọn, nền theo màu bìa. Thiết kế: docs/giao-dien.md */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "music_data.h"
#include "music_parts.h"
#include "paint.h"
#include "screens.h"
#include "widgets.h"

#define X0 40                                 /* bìa đang chọn */
#define STEP 344                              /* bìa này tới bìa kế */
#define OUT 100                               /* đĩa ló ra; bìa sau nó lùi thêm chừng ấy */
#define SIZE 320
#define ONE 256                               /* vị trí kệ tính theo 1/256 bìa */
#define STRIP 110                             /* chỉ vẽ phần đĩa có thể ló ra */
#define MAX_ALBUMS 10

static lv_obj_t *page, *empty[2], *tabs, *pill[SHELVES], *item[MAX_ALBUMS], *strip[MAX_ALBUMS], *title, *sub, *play, *play_icon, *mic_btn, *renew_icon;
static lv_timer_t *timer;
static int shelf, picked, pos;                /* giữ lại khi rời màn; pos: vị trí kệ */
static unsigned version;                      /* của library_version() đang hiện */
static library_state_t state;
static bool low;                              /* không có nhạc: mọi thứ hạ xuống lấp chỗ thanh đang phát */
static struct { int x, pos, last, speed; bool moved; } finger;

static bool asked;                            /* vừa bấm làm mới, chưa có kết quả */
static const album_t *waiting;                /* đã bấm phát, đang tải các bài */

/* ---- kệ đĩa ---- */

static void fill(int i)
{
    const album_t *a = &library_shelf[shelf].albums[i];
    item[i] = box(page, SIZE + OUT, SIZE, MUSIC_DARK);
    lv_obj_set_style_bg_opa(item[i], 0, 0);
    lv_obj_remove_flag(item[i], LV_OBJ_FLAG_CLICKABLE);
    lv_obj_move_to_index(item[i], 0);
    strip[i] = NULL;
    if (a->kind == ALBUM_ARTIST) { artist_picture(item[i], 0, 0, SIZE, a); return; }
    strip[i] = disc_picture(item[i], 0, 10, 300, 300 - STRIP, STRIP, a->color, a->accent);
    if (a->kind == ALBUM_LIST) { cover_picture(item[i], 0, 0, a, false); return; }
    char rank[8];
    lv_obj_t *o = box(item[i], SIZE, SIZE, lv_color_hex(a->accent));
    lv_obj_set_style_radius(o, 20, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_snprintf(rank, sizeof(rank), "%d", a->cover);
    lv_obj_t *l = text_at(o, fonts_make(206), MUSIC_DARK, 0, 232, rank);
    lv_obj_set_style_text_letter_space(l, -12, 0);
    lv_obj_set_width(l, SIZE + 12);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
}

static void place(void *var, int32_t v)
{
    (void)var;
    const shelf_t *s = &library_shelf[shelf];
    pos = v;
    for (int i = 0; i < s->count; i++) {
        int d = i * ONE - pos, x = X0 + (d * STEP + LV_CLAMP(0, d, ONE) * OUT) / ONE;
        bool seen = x < 720 && x > -SIZE - OUT;
        if (LV_ABS(d) <= 2 * ONE && !item[i]) fill(i);      /* nạp trước một bìa để lúc kéo không khựng */
        if (!item[i]) continue;
        show(item[i], seen);
        lv_obj_set_pos(item[i], x, low ? 210 : 176);
        if (strip[i]) lv_obj_set_x(strip[i], SIZE - STRIP + OUT * LV_MAX(0, ONE - LV_ABS(d)) / ONE);
    }
    int now = LV_CLAMP(0, (pos + ONE / 2) / ONE, s->count - 1);
    const album_t *a = &s->albums[now];
    if (now == picked) return;
    picked = now;
    lv_obj_set_style_bg_color(page, lv_color_hex(a->color), 0);
    if (theme_get() == THEME_BAY) lv_obj_set_style_text_color(play_icon, lv_color_hex(a->color), 0);
    lv_label_set_text(title, a->name);
    lv_label_set_text(sub, a->sub);
    waiting = NULL;
}

static void go(int to)
{
    lv_anim_t *a = animate(page, place, pos, to * ONE, 220);
    if (a) lv_anim_set_path_cb(a, lv_anim_path_ease_out);
}

static void choose(int i)
{
    const album_t *a = &library_shelf[shelf].albums[i];
    if (a->kind == ALBUM_SONG) library_play(&library_chart, i);
    else list_open(a);
}

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_event_code_t code = lv_event_get_code(e);
    const shelf_t *s = &library_shelf[shelf];
    if (!s->count || code < LV_EVENT_PRESSED || code > LV_EVENT_RELEASED) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) {
        lv_anim_delete(page, place);
        finger.x = finger.last = p.x;
        finger.pos = pos;
        finger.moved = false;
        finger.speed = 0;
    } else if (code == LV_EVENT_PRESSING) {
        if (LV_ABS(p.x - finger.x) > 10) finger.moved = true;
        if (!finger.moved || p.x == finger.last) return;
        finger.speed = p.x - finger.last;
        finger.last = p.x;
        place(NULL, LV_CLAMP(-ONE / 5, finger.pos - (p.x - finger.x) * ONE / STEP, (s->count - 1) * ONE + ONE / 5));
    } else if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) {
        int to = (pos + ONE / 2) / ONE;
        if (finger.moved && LV_ABS(finger.speed) > 4) to = finger.speed < 0 ? (pos + ONE - 1) / ONE : pos / ONE;      /* hất nhanh thì sang hẳn bìa kế */
        to = LV_CLAMP(0, to, s->count - 1);
        int y = low ? 210 : 176;
        if (code == LV_EVENT_RELEASED && !finger.moved && p.y >= y && p.y < y + SIZE) {
            if (p.x < X0 && to) to--;
            else if (p.x >= X0 + STEP + OUT && to < s->count - 1) to++;
            else if (p.x >= X0 && p.x < X0 + SIZE + OUT) choose(to);
        }
        if (pos != to * ONE) go(to);
    }
}

/* ---- phần còn lại ---- */

static void pick_shelf(int n)
{
    lv_anim_delete(page, place);
    for (int i = 0; i < MAX_ALBUMS; i++) if (item[i]) { lv_obj_delete(item[i]); item[i] = NULL; }
    if (n != shelf) pos = 0;
    shelf = n;
    picked = -1;
    for (int i = 0; i < SHELVES; i++) {
        show(pill[i], library_shelf[i].count);
        lv_obj_set_style_bg_opa(pill[i], i == n ? LV_OPA_COVER : 0, 0);
        lv_obj_set_style_text_color(pill[i], i == n ? MUSIC_DARK : MUSIC_INK, 0);
        lv_obj_set_style_text_opa(pill[i], i == n ? LV_OPA_COVER : 204, 0);
    }
    if (library_shelf[n].count) place(NULL, pos);
}

static void press_tab(lv_event_t *e) { pick_shelf((int)(intptr_t)lv_event_get_user_data(e)); }

static void press_play(lv_event_t *e)
{
    (void)e;
    if (state == LIBRARY_FAILED) library_load();
    if (!library_shelf[shelf].count) return;
    const album_t *a = &library_shelf[shelf].albums[picked];
    if (a->kind == ALBUM_SONG) { library_play(&library_chart, picked); return; }
    library_play(a, 0);
    waiting = a;
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void find(lv_event_t *e) { (void)e; screen_open(&screen_music_search); }

static void renew(lv_event_t *e)
{
    (void)e;
    if (library_load_state() == LIBRARY_LOADING) return;
    asked = true;
    library_load();
}

static void turn(void *icon, int32_t v) { lv_obj_set_style_transform_rotation(icon, v, 0); }

/* Biểu tượng làm mới quay trong lúc tải; bấm mà hỏng thì báo ở dòng phụ, các kệ cũ vẫn còn */
static void show_renew(void)
{
    library_state_t now = library_load_state();
    bool turning = lv_anim_get(renew_icon, turn);
    if (now == LIBRARY_LOADING && !turning) {
        lv_anim_t *a = animate(renew_icon, turn, 0, 3600, 1000);
        if (a) lv_anim_set_repeat_count(a, LV_ANIM_REPEAT_INFINITE);
    } else if (now != LIBRARY_LOADING && turning) {
        lv_anim_delete(renew_icon, turn);
        turn(renew_icon, 0);
    }
    if (!asked || now != LIBRARY_FAILED) return;
    asked = false;
    if (state == LIBRARY_READY) lv_label_set_text(sub, tr("Chưa làm mới được, kiểm tra Wi-Fi"));
}

static void draw_land(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    const land_t *c = land();
    int down = low ? 45 : 0;
    paint_rect(l, 0, 0, 720, 600, 0, c->sky[0]);
    land_sun(l, c, 560, 250, 100);
    land_rain(l, c);
    land_tier(l, c, 470 + down, 0, c->tier[3]);
    land_tier(l, c, 508 + down, 1, c->tier[5]);
}

static void layout(void)
{
    low = !music_now()->on;
    if (land_on()) lv_obj_invalidate(page);
    lv_obj_set_y(tabs, low ? 111 : 100);
    lv_obj_set_y(title, low ? 557 : 512);
    lv_obj_set_y(sub, low ? 621 : 576);
    lv_obj_set_y(play, low ? 558 : 514);
    if (library_shelf[shelf].count) place(NULL, pos);
    for (int i = 0; i < 2; i++) if (empty[i]) lv_obj_set_y(empty[i], low ? 210 : 176);
}

static lv_obj_t *line(int px, int x, int w)
{
    const lv_font_t *f = px == 24 ? FONT_BODY : fonts_make(px);
    lv_obj_t *l = ink(lbl(page, f, MUSIC_INK, x, 0, ""));
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, f->line_height);
    return l;
}

/* Chưa có kho nhạc: hai bìa trống, đang tải hoặc nhắc kiểm tra mạng */
static void show_state(void)
{
    bool ready = state == LIBRARY_READY, failed = state == LIBRARY_FAILED;
    for (int i = 0; i < 2; i++) {
        if (ready && empty[i]) { lv_obj_delete(empty[i]); empty[i] = NULL; }
        if (ready || empty[i]) continue;
        empty[i] = box(page, SIZE, SIZE, lv_color_hex(0x30294f));
        music_pill(empty[i], false, 0x30294f, 6);
        lv_obj_set_pos(empty[i], X0 + i * STEP, low ? 210 : 176);
        lv_obj_set_style_radius(empty[i], 20, 0);
        lv_obj_remove_flag(empty[i], LV_OBJ_FLAG_CLICKABLE);
        lv_obj_move_to_index(empty[i], 0);
    }
    show(play, !(state == LIBRARY_LOADING));
    lv_label_set_text(play_icon, icon_utf8(failed ? "refresh" : "play"));
    if (ready) return;
    lv_label_set_text(title, failed ? tr("Chưa tải được nhạc") : tr("Đang tải nhạc"));
    lv_label_set_text(sub, failed ? tr("Kiểm tra Wi-Fi rồi thử lại") : "");
}

/* Kho nhạc vừa có hoặc vừa đổi; đang chạm thì để lát nữa */
static void follow(void)
{
    if (lv_indev_get_active_obj()) return;
    if (state != library_state()) { state = library_state(); show_state(); }
    if (version == library_version()) return;
    version = library_version();
    int n = library_shelf[shelf].count ? shelf : 0;
    if (asked || picked >= library_shelf[n].count) pos = 0;
    asked = false;
    pick_shelf(n);
}

/* Bấm phát một danh sách chưa mở lần nào thì phải tải các bài trước */
static void show_waiting(void)
{
    if (!waiting) return;
    int n = library_count(waiting);
    set_text(sub, n == -1 ? tr("Đang mở danh sách") : n == -2 ? tr("Chưa mở được, kiểm tra Wi-Fi") : waiting->sub);
    if (n > 0) waiting = NULL;
}

static void tick(lv_timer_t *t)
{
    (void)t;
    wake_mic_update(mic_btn);
    follow();
    show_renew();
    show_waiting();
    if (minibar_update() == low && !lv_indev_get_active_obj()) layout();
}

static void create(lv_obj_t *root)
{
    page = box(root, 720, 720, lv_color_hex(0x241c46));
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, MUSIC_INK, 0);
    lv_obj_add_event_cb(page, touch, LV_EVENT_ALL, NULL);
    if (theme_get() != THEME_BAY) lv_obj_set_style_bg_opa(page, 0, 0);
    if (land_on()) lv_obj_add_event_cb(page, draw_land, LV_EVENT_DRAW_MAIN, NULL);
    if (city_on()) city_back(root, (city_t){ .tint = 0x2468a6, .opa = 34 });       /* màu cố định: nhuốm lại theo từng bìa thì kệ bị khựng */
    header_btn(page, 8, 8, "chevron-left", back);
    ink(text_at(page, fonts_make(34), MUSIC_INK, 92, 63, tr("Khám phá")));
    header_btn(page, 624, 8, "magnify", find);
    renew_icon = lv_obj_get_child(header_btn(page, 532, 8, "refresh", renew), 0);
    lv_obj_set_style_transform_pivot_x(renew_icon, lv_pct(50), 0);
    lv_obj_set_style_transform_pivot_y(renew_icon, lv_pct(50), 0);
    mic_btn = wake_mic(page, 440);
    lv_obj_set_y(mic_btn, 8);                 /* thẳng hàng với nút bên cạnh */

    tabs = box(page, 720, 56, MUSIC_DARK);
    lv_obj_set_style_bg_opa(tabs, 0, 0);
    int x = 24;
    for (int i = 0; i < SHELVES; i++) {
        const char *name = tr(library_shelf[i].name);
        int w = lv_text_get_width(name, lv_strlen(name), fonts_make(26), 0) + 48;
        pill[i] = box(tabs, w, 56, MUSIC_KEY);
        lv_obj_set_x(pill[i], x);
        lv_obj_set_style_radius(pill[i], 28, 0);
        lv_obj_add_event_cb(pill[i], press_tab, LV_EVENT_PRESSED, (void *)(intptr_t)i);
        lv_obj_center(ink(lbl(pill[i], fonts_make(26), MUSIC_INK, 0, 0, name)));
        x += w + 8;
    }
    title = line(48, X0, 520);
    lv_obj_set_style_text_letter_space(title, -1, 0);
    sub = line(24, X0 + 2, 510);
    lv_obj_set_style_text_opa(sub, 204, 0);
    play = box(page, 96, 96, MUSIC_KEY);
    lv_obj_set_x(play, 584);
    lv_obj_set_style_radius(play, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_opa(play, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(play, press_play, LV_EVENT_CLICKED, NULL);
    play_icon = lbl(play, icon_font(56), MUSIC_DARK, 0, 0, icon_utf8("play"));
    lv_obj_center(play_icon);
    minibar_create(page);

    lv_memzero(item, sizeof(item));
    library_tick();                           /* mở ngay lúc khởi động: kệ chưa kịp chuẩn bị */
    empty[0] = empty[1] = NULL;
    waiting = NULL;
    asked = false;
    low = !music_now()->on;
    pos = picked < 0 ? 0 : picked * ONE;
    version = library_version();
    if (picked >= library_shelf[shelf].count) pos = 0;
    pick_shelf(library_shelf[shelf].count ? shelf : 0);
    state = library_state();
    show_state();
    layout();
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_explore = { .create = create, .destroy = destroy, .ring = { 0x8f2730, 0xc23a3f } };
