#include "tiles.h"
#include "countdown.h"
#include "disc.h"
#include "glass.h"
#include "lang.h"
#include "music_data.h"
#include "reminder.h"
#include "screens.h"
#include "todo.h"
#include "widgets.h"
#include <string.h>

#define W 672
#define H 272
#define GAP 14
#define SIDE 264
#define LISTED 3                              /* số việc cần làm kể tên trong ô lớn */
#define DARK glass_ink(0x1a1530)

static lv_obj_t *area, *count_tile, *count_lbl, *play_icon;
static music_t shown;
static bool fresh;
static char count_name[80];                   /* rỗng: không hẹn giờ */
static char rem_at[8], rem_text[REMINDER_TEXT + 24];          /* rỗng: không có lời nhắc */
static int todo_seen, todo_n;                 /* todo_n = 0: không có ô việc cần làm */
static uint32_t *disc_px;
static lv_image_dsc_t disc_dsc;

static lv_obj_t *tile(int x, int y, int w, int h, uint32_t bg)
{
    lv_obj_t *o = box(area, w, h, lv_color_hex(bg));
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_pos(o, x, y);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    if (glass_on()) glass_tile(o, GLASS_HOME, bg, false);
    return o;
}

static void open_music(lv_event_t *e) { (void)e; screen_open(&screen_music); }
static void pause_music(lv_event_t *e) { (void)e; music_command(MUSIC_PAUSE, 0); }
static void open_timer(lv_event_t *e) { (void)e; screen_open(&screen_timer); }
static void open_reminder(lv_event_t *e) { (void)e; screen_open(&screen_reminder); }

static void open_todo(lv_event_t *e) { (void)e; screen_open(&screen_todo); }

static void music_tile(int w)
{
    uint32_t color = music_now()->color;
    lv_obj_t *o = tile(0, 0, w, H, color);
    lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(o, open_music, LV_EVENT_CLICKED, NULL);
    const int dw = 184;
    disc_px = lv_malloc(dw * H * 4);
    disc_render(disc_px, dw, H, dw - 44, 136, 138, color, music_now()->accent, 28, glass_on());
    disc_dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_ARGB8888, .w = dw, .h = H, .stride = dw * 4 },
                                 .data_size = dw * H * 4, .data = (uint8_t *)disc_px };
    lv_obj_t *d = lv_image_create(o);
    lv_image_set_src(d, &disc_dsc);
    lv_obj_set_pos(d, w - dw, 0);
    music_label(d, dw - 44, 136, 69, 100);

    lv_font_t *f = fonts_exact(42);           /* đã to, và chỉ vừa phần không có đĩa */
    lv_point_t size;
    lv_text_get_size(&size, music_now()->title, f, 0, 0, 230, LV_TEXT_FLAG_NONE);
    lv_obj_t *t = text_at(o, f, lv_color_hex(0xfff3e2), 26, 64, music_now()->title);
    lv_obj_set_style_text_line_space(t, 50 - f->line_height, 0);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, 230, 50 + f->line_height);
    t = text_at(o, FONT_BODY, lv_color_hex(0xfff3e2), 26, size.y > f->line_height ? 148 : 100, music_now()->artist);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, w - dw - 40, FONT_BODY->line_height);
    squeeze(t, w - dw - 40);

    lv_obj_t *b = box(o, 84, 84, lv_color_hex(0xfff3e2));
    lv_obj_set_pos(b, 24, 166);
    lv_obj_set_style_radius(b, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_set_ext_click_area(b, 12);         /* chạm hơi trượt thì vẫn là nút, không mở màn nhạc */
    lv_obj_add_event_cb(b, pause_music, LV_EVENT_CLICKED, NULL);
    play_icon = lbl(b, icon_font(56), lv_color_hex(color), 0, 0, icon_utf8(music_now()->paused ? "play" : "pause"));
    lv_obj_center(play_icon);
}

/* Số ở trên, nhãn ở dưới; ô rộng (không có nhạc) dùng chữ lớn hơn, ô thấp (ba ô chồng nhau) chữ nhỏ hơn */
static lv_obj_t *number_tile(lv_obj_t *o, int w, int h, bool large, lv_color_t color, const char *num, const char *text)
{
    bool low = h < 100;
    int top = (h - (large ? 112 : low ? 66 : 88)) / 2;
    lv_obj_t *n = text_at(o, low ? fonts_exact(34) : fonts_make(large ? 64 : 50), color, 22, top + (large ? 61 : low ? 31 : 46), num);
    lv_font_t *f = large ? fonts_make(28) : low ? fonts_exact(20) : FONT_BODY;
    lv_obj_t *t = text_at(o, f, DARK, 22, top + (large ? 104 : low ? 58 : 80), text);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, w - 44, f->line_height);
    squeeze(t, w - 44);
    return n;
}

/* Ô cao hết khu: số việc còn lại và mấy việc đầu */
static void todo_list(lv_obj_t *o, int w)
{
    char left[32];
    bool wide = w > SIDE;
    int x = wide ? 24 : 18, dot = wide ? 30 : 26, k = 0;
    lv_snprintf(left, sizeof(left), tr_n("Còn %d việc", todo_n), todo_n);
    lv_obj_set_style_text_opa(text_at(o, FONT_BODY, DARK, x, 46, left), 191, 0);
    for (int i = 0; i < todo_open && k < LISTED; i++) {
        if (todo[i].ticked) continue;
        int mid = 94 + 60 * k++, at = x + dot + (wide ? 16 : 10);
        lv_font_t *f = wide ? fonts_make(34) : FONT_BODY;
        lv_obj_t *c = box(o, dot, dot, DARK);
        lv_obj_set_pos(c, x, mid - dot / 2);
        lv_obj_set_style_radius(c, LV_RADIUS_CIRCLE, 0);
        lv_obj_set_style_bg_opa(c, 0, 0);
        lv_obj_set_style_border_width(c, 4, 0);
        lv_obj_set_style_border_color(c, DARK, 0);
        lv_obj_remove_flag(c, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_t *t = text_at(o, f, DARK, at, mid + (wide ? 12 : 9), todo[i].text);
        lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
        lv_obj_set_size(t, w - at - 14, f->line_height);
    }
}

static void todo_tile(int x, int y, int w, int h)
{
    lv_obj_t *o = tile(x, y, w, h, 0xffa3bd);
    lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(o, open_todo, LV_EVENT_CLICKED, NULL);
    if (h == H) { todo_list(o, w); return; }
    char left[32];
    int i = 0;
    while (todo[i].ticked) i++;
    lv_snprintf(left, sizeof(left), tr_n("%d việc", todo_n), todo_n);
    number_tile(o, w, h, false, glass_glow(0xffa3bd, 0x1a1530), left, todo[i].text);
}

/* Phần thời gian còn lại */
static void draw_left(lv_event_t *e)
{
    int i = countdown_next();
    if (i < 0) return;
    int total = LV_MAX(countdown[i].total, 1);
    lv_area_t part;
    lv_obj_get_coords(lv_event_get_target_obj(e), &part);
    part.x2 = part.x1 + lv_area_get_width(&part) * LV_MIN(countdown_left(i), total) / total - 1;
    draw_part(e, lv_color_hex(0x7fe0b8), glass_on() ? 66 : LV_OPA_COVER, 28, &part);
}

static void clear(void)
{
    lv_obj_clean(area);
    count_tile = play_icon = NULL;
    lv_free(disc_px);
    disc_px = NULL;
}

static void build(void)
{
    bool music = music_now()->on, rem = rem_at[0], cnt = count_name[0];
    bool todos = todo_n, big = music || todos;           /* không có nhạc thì việc cần làm đứng vào chỗ của nhạc */
    int side = rem + cnt + (music && todos), first = side ? W - SIDE - GAP : W;
    clear();
    if (music) music_tile(first);
    else if (todos) todo_tile(0, 0, first, H);
    int w = big ? SIDE : side == 2 ? (W - GAP) / 2 : W, h = big && side ? (H - GAP * (side - 1)) / side : H;
    int x = big ? W - SIDE : 0, y = 0;
    if (rem) {
        lv_obj_t *o = tile(x, y, w, h, 0xffc15a);
        lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(o, open_reminder, LV_EVENT_CLICKED, NULL);
        number_tile(o, w, h, !big, glass_glow(0xffc15a, 0x1a1530), rem_at, rem_text);
        if (big) y += h + GAP;
        else x = W - w;
    }
    if (cnt) {
        count_tile = tile(x, y, w, h, 0x4b9c80);
        lv_obj_add_flag(count_tile, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(count_tile, open_timer, LV_EVENT_CLICKED, NULL);
        lv_obj_add_event_cb(count_tile, draw_left, LV_EVENT_DRAW_MAIN_END, NULL);
        count_lbl = number_tile(count_tile, w, h, !big, DARK, "", count_name);
    }
    if (music && todos) todo_tile(x, H - h, w, h);
}

/* "18:00" và "Uống thuốc"; không phải hôm nay thì "Mai: Mang ô đi làm" */
static void read_reminder(char at[8], char *text, size_t cap)
{
    const reminder_t *r = reminder_next();
    at[0] = text[0] = 0;
    if (!r) return;
    reminder_clock(r->at, at, 8);
    char day[16];
    reminder_day(r->at, time(NULL), day, sizeof(day));
    lv_snprintf(text, cap, "%s%s%s", day, day[0] ? ": " : "", r->text);
}

/* Ô nhạc vẽ ra có giống nhau không, chưa kể nút dừng */
static bool same_song(const music_t *a, const music_t *b)
{
    return a->on == b->on && a->color == b->color && a->accent == b->accent && !strcmp(a->id, b->id) && !strcmp(a->title, b->title) && !strcmp(a->artist, b->artist);
}

bool tiles_update(void)
{
    int next = countdown_next();
    char name[80], at[8], text[sizeof(rem_text)];
    read_reminder(at, text, sizeof(text));
    countdown_name(next, name, sizeof(name));
    if (shown.paused != music_now()->paused) {      /* chỉ đổi icon, khỏi vẽ lại đĩa */
        shown.paused = music_now()->paused;
        if (play_icon) set_text(play_icon, icon_utf8(music_now()->paused ? "play" : "pause"));
    }
    if (!fresh || !same_song(&shown, music_now()) || strcmp(name, count_name) || strcmp(at, rem_at) || strcmp(text, rem_text) || todo_seen != todo_rev) {
        lv_strcpy(rem_at, at);
        lv_strcpy(rem_text, text);
        lv_strcpy(count_name, name);
        shown = *music_now();
        todo_seen = todo_rev;
        todo_n = todo_left();
        fresh = true;
        build();
    }
    if (count_tile) {
        char now[16];
        countdown_text(next, now, sizeof(now));
        if (strcmp(now, lv_label_get_text(count_lbl))) {
            lv_label_set_text(count_lbl, now);
            lv_obj_invalidate(count_tile);
        }
    }
    return music_now()->on || rem_at[0] || next >= 0 || todo_n;
}

void tiles_show(bool on)
{
    if (on) lv_obj_remove_flag(area, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(area, LV_OBJ_FLAG_HIDDEN);
}

void tiles_create(lv_obj_t *root)
{
    area = lv_obj_create(root);
    lv_obj_remove_style_all(area);
    lv_obj_set_pos(area, 24, 424);
    lv_obj_set_size(area, W, H);
    lv_obj_remove_flag(area, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    fresh = false;
}

void tiles_destroy(void) { clear(); }
