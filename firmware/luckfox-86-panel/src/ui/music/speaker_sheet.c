/* Bảng "Phát nhạc ở": dâng từ đáy màn nhạc, chọn giữa loa panel và các loa đã từng nối. Tìm loa mới thì sang screen_speaker */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "music_parts.h"
#include "screens.h"
#include "speakers.h"
#include "stage.h"
#include "widgets.h"

#define ROW 104                               /* cả khe 12 */
#define HEAD 92
#define ROWS 5                                /* nhiều hơn thì cuộn */

enum { PANEL = -1, ADD = -2 };                /* hai dòng không phải loa */

static lv_obj_t *cover;
static uint32_t seen;

static void set_y(void *o, int32_t y) { lv_obj_set_y(o, y); }
static void gone(lv_event_t *e) { (void)e; cover = NULL; }
static void close_sheet(void) { if (cover) lv_obj_delete_async(cover); }      /* dòng đang bấm nằm trong bảng */
static void tap_out(lv_event_t *e) { (void)e; close_sheet(); }

static void pick(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    if (i == ADD) speaker_find_open();
    else if (i == PANEL) { speakers_cancel(); speakers_leave(false); }
    else if (i == speakers()->on) screen_open(&screen_speaker);      /* loa đang dùng: chỉnh âm lượng, quên loa */
    else speakers_link(i);
    close_sheet();
}

static void add_row(lv_obj_t *list, int i)
{
    const speakers_t *s = speakers();
    bool used = i == s->on;                   /* PANEL cũng là -1: không dùng loa nào */
    lv_color_t c = used ? MUSIC_DARK : MUSIC_INK;
    char t[32] = "";
    lv_obj_t *r = stage_button(list, 0, 0, 672, ROW - 12, lv_color_hex(used ? 0x8fd3ff : 0x30294f), NULL);
    lv_obj_set_style_radius(r, 28, 0);
    if (city_on()) city_glass(r, used ? 0x8fd3ff : 0xffffff, used);
    else if (land_on()) music_pill(r, used, 0, 5);
    lv_obj_add_event_cb(r, pick, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    lv_obj_align(lbl(r, icon_font(48), used || i < 0 ? c : lv_color_hex(0xffc15a), 0, 0, icon_utf8(i == PANEL ? "tablet" : i == ADD ? "plus" : "speaker")), LV_ALIGN_LEFT_MID, 24, 0);
    lv_font_t *f = fonts_make(32);
    lv_obj_t *l = lbl(r, f, c, 0, 0, i == PANEL ? tr("Loa panel") : i == ADD ? tr("Thêm loa Bluetooth") : speaker_at(i)->name);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 370, f->line_height);
    lv_obj_align(l, LV_ALIGN_LEFT_MID, 96, 0);
    if (used && i >= 0) lv_snprintf(t, sizeof(t), tr("Âm lượng %d%%"), s->volume);
    else if (used) lv_snprintf(t, sizeof(t), tr("Đang dùng"));
    bool more = i == ADD || (used && i >= 0);      /* mở màn khác */
    if (more) lv_obj_align(lbl(r, icon_font(40), c, 0, 0, icon_utf8("chevron-right")), LV_ALIGN_RIGHT_MID, -16, 0);
    lv_obj_align(lbl(r, FONT_BODY, c, 0, 0, t), LV_ALIGN_RIGHT_MID, more ? -60 : -28, 0);
}

static void draw(lv_event_t *e)
{
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    draw_sea(lv_event_get_layer(e), a.y1 + WAVE_H / 2);
}

void speaker_sheet_open(lv_obj_t *page)
{
    int rows = 2;
    for (int i = 0; i < SPEAKERS_MAX; i++) rows += speaker_at(i)->known;
    int h = HEAD + LV_MIN(rows, ROWS) * ROW + 12;
    if (cover) return;
    seen = speakers_version();
    cover = box(page, 720, 720, lv_color_hex(0x0b0920));
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_set_style_bg_opa(cover, 140, 0);
    lv_obj_add_event_cb(cover, tap_out, LV_EVENT_CLICKED, NULL);
    lv_obj_add_event_cb(cover, gone, LV_EVENT_DELETE, NULL);
    lv_obj_t *sheet = box(cover, 720, h, MUSIC_DARK);      /* nhận chạm để chạm vào khe không đóng bảng */
    lv_obj_set_style_bg_opa(sheet, 0, 0);
    lv_obj_add_event_cb(sheet, draw, LV_EVENT_DRAW_MAIN, NULL);
    text_at(sheet, fonts_make(34), MUSIC_INK, 32, 60, tr("Phát nhạc ở"));
    lv_obj_t *list = lv_obj_create(sheet);
    lv_obj_remove_style_all(list);
    lv_obj_set_pos(list, 24, HEAD);
    lv_obj_set_size(list, 672, h - HEAD);
    lv_obj_set_style_pad_bottom(list, 24, 0);
    lv_obj_set_style_pad_row(list, 12, 0);
    lv_obj_set_flex_flow(list, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);
    lv_obj_set_scrollbar_mode(list, LV_SCROLLBAR_MODE_OFF);
    add_row(list, PANEL);
    for (int i = 0; i < SPEAKERS_MAX; i++) if (speaker_at(i)->known) add_row(list, i);
    add_row(list, ADD);
    lv_obj_set_y(sheet, 720);
    lv_anim_set_path_cb(animate(sheet, set_y, 720, 720 - h, 350), lv_anim_path_ease_out);
}

void speaker_sheet_update(void) { if (cover && seen != speakers_version()) close_sheet(); }
