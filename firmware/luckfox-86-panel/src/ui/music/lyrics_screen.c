/* Lời bài hát: câu đang hát đứng yên một chỗ, màu nhấn phủ dần theo lời; con thuyền trên mặt nước là vị trí trong bài.
 * Bài không có mốc thời gian thì lời tự cuộn chậm. Thiết kế: docs/giao-dien.md */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "lyrics.h"
#include "music_data.h"
#include "music_parts.h"
#include "screens.h"
#include "widgets.h"
#include <string.h>

#define TOP 104                               /* vùng lời: TOP..END */
#define END 522
#define SEA 584
#define LIVE_Y 188                            /* chỗ câu đang hát */
#define X0 40
#define WIDE 640
#define PX 42
#define ROW_H 52
#define GAP 24
#define LINES 200
#define ROWS 400
#define BROWSE_MS 4000                        /* thôi kéo bao lâu thì về câu đang hát */
#define BOAT_X0 48
#define BOAT_W 624

static struct { int at, end, first, rows, y, h; } line[LINES];      /* y: tính từ đầu lời */
static struct { const char *text; int w; } row[ROWS];
static char *words;                           /* bản sao của lời, cắt sẵn thành từng dòng */
static int lines, total;
static const lyrics_t *shown;

static lv_obj_t *page, *title, *artist, *clock_lbl, *length_lbl, *play, *disc, *mic_btn, *live_btn, *live_icon, *none;
static lv_timer_t *timer;
static uint32_t color;
static int scroll, live, fill, boat;          /* live: câu đang hát; fill: phần đã hát, px; boat: x của thuyền */
static bool browsing;
static uint32_t touched_at;
static struct { int y, scroll, seek; bool down, moved; } finger;      /* seek: giây đang kéo thuyền tới; -1: không kéo */

/* ---- xếp lời thành dòng ---- */

static int width(const char *t) { return lv_text_get_width(t, lv_strlen(t), fonts_make(PX), -1); }

/* Cắt câu tại dấu cách cho vừa bề ngang; sửa ngay trong t */
static int wrap(char *t, int r)
{
    int first = r;
    while (r < ROWS) {
        char *cut = NULL;
        for (char *p = strchr(t, ' '); ; p = strchr(p + 1, ' ')) {
            if (p) *p = 0;
            bool fits = width(t) <= WIDE;
            if (p) *p = ' ';
            if (!fits) break;
            cut = p;
            if (!p) break;
        }
        if (!cut && width(t) > WIDE) cut = strchr(t, ' ');      /* một từ dài hơn cả dòng */
        if (cut) *cut = 0;
        row[r].text = t;
        row[r++].w = width(t);
        if (!cut) break;
        t = cut + 1;
    }
    return r - first;
}

static void load(void)
{
    size_t size = 0;
    int r = 0, y = 0;
    shown = lyrics_now();
    lv_free(words);
    words = NULL;
    lines = total = scroll = 0;
    live = -1;
    browsing = false;
    if (!shown) return;
    for (int i = 0; i < shown->count; i++) size += strlen(shown->line[i].text) + 1;
    char *p = words = lv_malloc(size);
    if (!p) return;
    for (int i = 0; i < shown->count && lines < LINES && r < ROWS; i++) {
        const char *t = shown->line[i].text;
        if (!t[0] && !shown->timed) continue;
        strcpy(p, t);
        int n = t[0] ? wrap(p, r) : 0;
        line[lines].at = shown->line[i].at;
        line[lines].first = r;
        line[lines].rows = n;
        line[lines].y = y;
        line[lines].h = LV_MAX(n, 1) * ROW_H;
        if (lines) line[lines - 1].end = line[lines].at;
        r += n;
        y += line[lines++].h + GAP;
        p += strlen(t) + 1;
    }
    if (lines) line[lines - 1].end = LV_MAX(music_now()->length * 1000, line[lines - 1].at + 1);
    total = y;
}

/* ---- vẽ ---- */

static void rect(lv_layer_t *l, int x, int y, int w, int h, int radius, lv_color_t c)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = c;
    d.radius = radius;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    lv_draw_rect(l, &d, &a);
}

static void words_at(lv_layer_t *l, const char *t, int y, lv_color_t c)
{
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = fonts_make(PX);
    d.color = c;
    d.text = t;
    d.letter_space = -1;
    int top = y + (ROW_H - d.font->line_height) / 2;
    lv_area_t a = { X0, top, X0 + WIDE + 40, top + d.font->line_height - 1 };
    lv_draw_label(l, &d, &a);
}

static void draw_sky(lv_layer_t *l)
{
    if (city_on()) { city_draw(l); return; }
    land_rect(l, 0, 0, 720, SEA + LAND_EDGE, 0, land()->sky[0]);
    land_sun(l, land(), 560, SEA - 16, 105);
}

/* Dải đáy của hai cảnh kia: con cò hay xe bay thay con thuyền */
static void draw_ground(lv_layer_t *l)
{
    if (city_on()) {
        city_shade(l, 0, SEA, 720, 720 - SEA, 0x0f1626, 55);
        city_shade(l, 0, SEA, 720, 3, 0xffffff, 33);
        land_rect(l, 0, SEA, boat, 3, 0, 0xffd9a0);
        city_car(l, boat, SEA - 22, 72, 0xffd9a0);
        return;
    }
    land_tier(l, land(), SEA, 1, land()->tier[4]);
    land_stork(l, boat, SEA + 5, 50);
    land_tier(l, land(), 620, 0, land()->tier[7]);
}

static void draw_line(lv_layer_t *l, int i, int y)
{
    bool bay = theme_get() == THEME_BAY;
    lv_color_t accent = bay ? lv_color_hex(music_now()->accent) : MUSIC_KEY, dim = lv_color_mix(MUSIC_INK, lv_color_hex(land_on() ? land()->sky[1] : color), city_on() ? 150 : land_on() ? 135 : 115);
    bool now = shown->timed && i == live;
    if (!line[i].rows) {
        for (int k = 0; k < 3; k++) rect(l, X0 + k * 44, y + 14, 24, 24, LV_RADIUS_CIRCLE, now && fill > k ? accent : dim);
        return;
    }
    int sung = now ? fill : 0;
    for (int k = 0; k < line[i].rows; k++, y += ROW_H) {
        int r = line[i].first + k;
        lv_area_t old = l->_clip_area;
        words_at(l, row[r].text, y, now || browsing || !shown->timed ? MUSIC_INK : dim);
        l->_clip_area.x2 = LV_MIN(old.x2, X0 + LV_MIN(sung, row[r].w) - 1);
        if (sung > 0 && l->_clip_area.x1 <= l->_clip_area.x2) {
            /* chữ dưới phải mất hẳn, nếu không viền chữ còn lẫn màu cũ */
            if (bay) rect(l, X0, y, LV_MIN(sung, row[r].w), ROW_H, 0, lv_color_hex(color));
            else {
                lv_area_t part = l->_clip_area;
                l->_clip_area.y1 = LV_MAX(part.y1, y);
                l->_clip_area.y2 = LV_MIN(part.y2, y + ROW_H - 1);
                if (l->_clip_area.y1 <= l->_clip_area.y2) draw_sky(l);
                l->_clip_area = part;
            }
            words_at(l, row[r].text, y, accent);
        }
        l->_clip_area = old;
        sung -= row[r].w;
    }
}

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    lv_area_t old = l->_clip_area;
    if (land_on()) draw_sky(l);
    bool whole = shown && shown->timed && !browsing;      /* đang chạy theo bài: chỉ hiện câu nằm trọn trong vùng lời */
    l->_clip_area.y1 = LV_MAX(old.y1, TOP);
    l->_clip_area.y2 = LV_MIN(old.y2, END - 1);
    for (int i = 0; i < lines; i++) {
        int y = TOP + line[i].y - scroll, bottom = y + line[i].h;
        if (bottom <= l->_clip_area.y1 || y > l->_clip_area.y2 || (whole && (y < TOP || bottom > END))) continue;
        draw_line(l, i, y);
    }
    l->_clip_area = old;
    if (old.y2 < SEA - 64) return;
    if (theme_get() != THEME_BAY) { draw_ground(l); return; }
    draw_boat(l, boat, SEA, lv_color_hex(music_now()->accent));
    draw_sea(l, SEA);
}

static void redraw(int x, int y, int w, int h)
{
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    lv_obj_invalidate_area(page, &a);
}

static void redraw_text(void) { redraw(0, TOP, 720, END - TOP); }

/* ---- chạy theo bài ---- */

static void set_scroll(void *var, int32_t v)
{
    (void)var;
    if (scroll == v) return;
    scroll = v;
    redraw_text();
}

static void browse(bool on)
{
    lv_anim_delete(page, set_scroll);
    if (on == browsing) return;
    browsing = on;
    if (!on) live = -1;                       /* tick() cuộn về câu đang hát */
    lv_obj_set_width(title, on && shown->timed ? 316 : 430);
    lv_obj_set_width(artist, on && shown->timed ? 316 : 430);
    show(live_btn, on && shown->timed);
    redraw_text();
}

static void follow(int ms, bool jump)
{
    int n = 0, part = 0;
    if (!shown->timed) {
        int room = LV_MAX(total - GAP - (END - TOP), 0), span = LV_MAX(music_now()->length * 1000 - 30000, 1);
        if (!browsing) set_scroll(NULL, (int)((int64_t)room * LV_CLAMP(0, ms - 10000, span) / span));
        return;
    }
    while (n < lines - 1 && line[n + 1].at <= ms) n++;
    if (n != live) {
        live = n;
        fill = 0;
        redraw_text();
        if (jump) set_scroll(NULL, line[n].y - (LIVE_Y - TOP));
        else if (!browsing) lv_anim_set_path_cb(animate(page, set_scroll, scroll, line[n].y - (LIVE_Y - TOP), 350), lv_anim_path_ease_out);
    }
    int64_t gone = LV_MAX(ms - line[n].at, 0), all = LV_MAX(line[n].end - line[n].at, 1);
    if (!line[n].rows) part = (int)LV_MIN(gone * 3 / all + 1, 3);      /* số chấm đã sáng */
    else {
        for (int k = 0; k < line[n].rows; k++) part += row[line[n].first + k].w;
        part = (int)LV_MIN(gone * part * 10 / (all * 9), part);
    }
    if (part == fill) return;
    fill = part;
    redraw(X0, TOP + line[n].y - scroll, WIDE + 40, line[n].h);
}

static void sail(int ms)
{
    char t[16];
    int length = LV_MAX(music_now()->length, 1), s = LV_MIN(ms / 1000, length), x = BOAT_X0 + (int)((int64_t)BOAT_W * LV_MIN(ms, length * 1000) / (length * 1000));
    lv_snprintf(t, sizeof(t), "%d:%02d", s / 60, s % 60);
    set_text(clock_lbl, t);
    lv_snprintf(t, sizeof(t), "%d:%02d", length / 60, length % 60);
    set_text(length_lbl, t);
    if (x == boat) return;
    if (theme_get() != THEME_BAY) { boat = x; redraw(0, SEA - 64, 720, 76); return; }
    redraw(boat - 28, SEA - 52, 56, 62);
    boat = x;
    redraw(boat - 28, SEA - 52, 56, 62);
}

static void refresh(bool first)
{
    if (first || color != music_now()->color) {
        color = music_now()->color;
        lv_obj_set_style_bg_color(page, lv_color_hex(color), 0);
        if (city_on()) city_back(lv_obj_get_parent(page), (city_t){ .tint = color, .opa = 42 });
        if (disc) lv_obj_delete(disc);
        disc = disc_picture(page, 628, 12, 76, 0, 76, color, music_now()->accent);
        music_label(disc, 38, 38, 19, 100);
    }
    bool fresh = first || lyrics_now() != shown;
    if (fresh) {
        lv_anim_delete(page, set_scroll);
        load();
        show(live_btn, false);
        show(none, !lines);
        lv_obj_set_width(title, 430);
        lv_obj_set_width(artist, 430);
        lv_obj_invalidate(page);
    }
    set_text(title, music_now()->title);
    set_text(artist, music_now()->artist);
    set_text(play, icon_utf8(music_now()->paused ? "play" : "pause"));
    set_text(none, lyrics_loading() ? tr("Đang tìm lời") : tr("Bài này không có lời"));
    int ms = music_played_ms();
    if (lines) follow(ms, fresh);
    sail(finger.seek >= 0 ? finger.seek * 1000 : ms);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (!music_now()->on) { screen_open(&screen_home); return; }
    if (wake_mic_update(mic_btn) && browsing && shown->timed) show(mic_btn, false);      /* nhường chỗ cho nút Đang hát */
    if (browsing && !finger.down && lv_tick_elaps(touched_at) > BROWSE_MS) browse(false);
    refresh(false);
    if (browsing && shown->timed) set_text(live_icon, icon_utf8(line[live].y > scroll ? "chevron-down" : "chevron-up"));
    if (lines && !music_now()->paused && !screensaver_active()) lv_display_trigger_activity(NULL);      /* đang đọc lời thì đừng nghỉ màn */
}

/* ---- thao tác ---- */

static void to_player(lv_event_t *e) { (void)e; screen_open(&screen_music); }
static void to_live(lv_event_t *e) { (void)e; browse(false); refresh(false); }

static void press(lv_event_t *e)
{
    music_command((music_cmd_t)(intptr_t)lv_event_get_user_data(e), 0);
    refresh(false);
}

static void tap(int y)
{
    if (!lines || !shown->timed || y < TOP || y >= END) return;
    for (int i = 0; i < lines; i++) {
        int top = TOP + line[i].y - scroll;
        if (y < top - GAP / 2 || y >= top + line[i].h + GAP / 2) continue;
        if (!browsing && (top < TOP || top + line[i].h > END)) return;      /* câu đang ẩn */
        browse(false);
        music_seek_ms(line[i].at);
        refresh(false);
        return;
    }
}

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_event_code_t code = lv_event_get_code(e);
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && code != LV_EVENT_RELEASED && code != LV_EVENT_PRESS_LOST) return;
    lv_indev_get_point(lv_indev_active(), &p);
    int at = music_now()->length * LV_CLAMP(0, p.x - BOAT_X0, BOAT_W) / BOAT_W;
    if (code == LV_EVENT_PRESSED) {
        finger.y = p.y;
        finger.down = true;
        finger.moved = false;
        finger.seek = p.y >= SEA - 60 && p.y < SEA + 34 ? at : -1;
    } else if (code == LV_EVENT_PRESSING) {
        if (finger.seek >= 0) { finger.seek = at; sail(at * 1000); return; }
        if (!finger.moved && lines && LV_ABS(p.y - finger.y) > 10) { finger.moved = true; browse(true); finger.scroll = scroll; }
        if (!finger.moved) return;
        touched_at = lv_tick_get();
        set_scroll(NULL, LV_CLAMP(0, finger.scroll - (p.y - finger.y), LV_MAX(total - GAP - (END - TOP), 0)));
    } else {
        finger.down = false;
        if (finger.seek >= 0) {
            browse(false);
            music_command(MUSIC_SEEK, finger.seek);
            finger.seek = -1;
            refresh(false);
        } else if (code == LV_EVENT_RELEASED && !finger.moved) tap(p.y);
    }
}

/* ---- dựng màn ---- */

static lv_obj_t *button(int x, const char *icon, music_cmd_t cmd)
{
    bool main = cmd == MUSIC_PAUSE;
    lv_obj_t *b = box(page, 84, 84, MUSIC_KEY);
    lv_obj_set_pos(b, x, 622);
    lv_obj_set_style_radius(b, LV_RADIUS_CIRCLE, 0);
    if (!main) lv_obj_set_style_bg_opa(b, 0, 0);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, press, LV_EVENT_CLICKED, (void *)(intptr_t)cmd);
    lv_obj_t *l = lbl(b, icon_font(56), main ? MUSIC_DARK : MUSIC_INK, 0, 0, icon_utf8(icon));
    lv_obj_center(l);
    return l;
}

static lv_obj_t *name(int px, int x, int baseline)
{
    const lv_font_t *f = px == 30 ? FONT_TITLE : fonts_make(px);
    lv_obj_t *l = text_at(page, f, MUSIC_INK, x, baseline, "");
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 430, f->line_height);
    return l;
}

static void create(lv_obj_t *root)
{
    page = box(root, 720, 720, MUSIC_DARK);
    lv_obj_set_style_radius(page, 0, 0);
    if (theme_get() != THEME_BAY) lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_set_style_text_color(page, MUSIC_INK, 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN_END, NULL);
    lv_obj_add_event_cb(page, touch, LV_EVENT_ALL, NULL);
    title = name(30, 92, 45);
    artist = name(22, 93, 76);
    lv_obj_set_style_text_opa(artist, 191, 0);
    none = text_at(page, fonts_make(PX), MUSIC_INK, X0, LIVE_Y + 40, tr("Bài này không có lời"));
    clock_lbl = text_at(page, FONT_BODY, MUSIC_INK, 40, 672, "");
    length_lbl = text_at(page, FONT_BODY, MUSIC_INK, 580, 672, "");
    lv_obj_set_width(length_lbl, 100);
    lv_obj_set_style_text_align(length_lbl, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_set_style_text_opa(length_lbl, 179, 0);
    button(232, "skip-previous", MUSIC_PREV);
    play = button(318, "pause", MUSIC_PAUSE);
    button(404, "skip-next", MUSIC_NEXT);

    header_btn(page, 8, 8, "chevron-left", to_player);
    lv_obj_t *corner = box(page, 100, 100, MUSIC_DARK);      /* chạm đĩa nhỏ */
    lv_obj_set_style_bg_opa(corner, 0, 0);
    lv_obj_set_x(corner, 620);
    lv_obj_add_event_cb(corner, to_player, LV_EVENT_CLICKED, NULL);
    mic_btn = wake_mic(page, 532);
    lv_obj_set_y(mic_btn, 8);
    live_btn = box(page, 194, 64, MUSIC_KEY);
    lv_obj_set_pos(live_btn, 420, 18);
    lv_obj_set_style_radius(live_btn, 32, 0);
    lv_obj_set_style_opa(live_btn, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(live_btn, to_live, LV_EVENT_CLICKED, NULL);
    live_icon = lbl(live_btn, icon_font(34), MUSIC_DARK, 16, 15, "");
    lbl(live_btn, fonts_make(26), MUSIC_DARK, 56, (64 - fonts_make(26)->line_height) / 2, tr("Đang hát"));

    disc = NULL;
    boat = BOAT_X0;
    finger.down = false;
    finger.seek = -1;
    refresh(true);
    timer = lv_timer_create(tick, 50, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_free(words);
    words = NULL;
    lines = 0;
}

const screen_t screen_lyrics = { .create = create, .destroy = destroy, .ring = { 0x8f2730, 0xc23a3f } };
