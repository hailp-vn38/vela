/* Tìm bài: gõ tên, rồi chọn trong các bài tìm được. Tool self.music.search mở thẳng phần kết quả */
#include "form.h"
#include "lang.h"
#include "music_data.h"
#include "player.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <string.h>

#define DARK lv_color_hex(0x1a1530)
#define TILE lv_color_hex(0x30294f)

static lv_obj_t *page, *ta;
static lv_timer_t *timer;
static enum { TYPING, WAITING, RESULTS } step;
static track_t found[PLAYER_FOUND];
static int founds;
static char typed[64];
static const char *title;
static bool asked;                            /* trợ lý đã gọi player_search(), chỉ chờ kết quả */

static void build(void *unused);

static void go(int next) { step = next; lv_async_call(build, NULL); }

static void back(lv_event_t *e)
{
    (void)e;
    if (step == TYPING) screen_open(music_now()->on ? &screen_music : &screen_home);
    else go(TYPING);
}

static void choose(lv_event_t *e)
{
    player_play(lv_event_get_user_data(e));
    music_sync();                             /* màn nhạc tự đóng nếu thấy chưa có bài */
    screen_open(&screen_music);
}

static void space(lv_event_t *e) { (void)e; lv_textarea_add_char(ta, ' '); }

static void search(lv_event_t *e)
{
    (void)e;
    lv_strlcpy(typed, lv_textarea_get_text(ta), sizeof(typed));
    if (strspn(typed, " ") == strlen(typed)) return;
    player_search(FIND_PANEL, typed);
    go(WAITING);
}

static void build_typing(void)
{
    ta = stage_input(page, 104, 552, 112, 54, false);
    lv_textarea_set_max_length(ta, 40);
    lv_textarea_set_placeholder_text(ta, tr("Tên bài, ca sĩ"));
    lv_textarea_set_text(ta, typed);
    lv_obj_t *go = stage_button(page, 588, 104, 108, 112, lv_color_hex(0xffc15a), search);
    lv_obj_center(lbl(go, icon_font(50), DARK, 0, 0, icon_utf8("magnify")));
    lv_obj_t *b = stage_button(page, 24, 230, 672, 70, TILE, space);           /* bàn phím chung không có phím cách */
    lv_obj_set_style_radius(b, 20, 0);
    lv_obj_center(lbl(b, FONT_BODY, STAGE_INK, 0, 0, tr("dấu cách")));
    form_skin(ta, PART_INPUT);
    form_skin(go, PART_MAIN);
    form_skin(b, PART_SPACE);
    form_keyboard(page, ta, 0x443a78, 0x372f68, 0x30294f);
}

static void build_results(void)
{
    for (int i = 0; i < founds; i++) {
        lv_obj_t *o = box(page, 672, 102, TILE);
        lv_obj_set_pos(o, 24, 124 + i * 114);
        lv_obj_set_style_radius(o, 28, 0);
        lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
        lv_obj_add_event_cb(o, choose, LV_EVENT_CLICKED, &found[i]);
        lv_obj_t *t = text_at(o, fonts_make(32), STAGE_INK, 28, 45, found[i].title);
        lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
        lv_obj_set_size(t, 616, fonts_make(32)->line_height);
        squeeze(t, 616);
        char line[96];
        lv_snprintf(line, sizeof(line), "%d:%02d", found[i].seconds / 60, found[i].seconds % 60);
        t = text_at(o, fonts_make(22), STAGE_INK, 28, 79, found[i].artist);
        lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
        lv_obj_set_size(t, 520, fonts_make(22)->line_height);
        squeeze(t, 520);
        lv_obj_set_style_text_opa(t, 179, 0);
        t = text_at(o, fonts_make(22), STAGE_INK, 564, 79, found[i].seconds ? line : "");
        lv_obj_set_width(t, 80);
        lv_obj_set_style_text_align(t, LV_TEXT_ALIGN_RIGHT, 0);
        lv_obj_set_style_text_opa(t, 179, 0);
        form_row(o, i, 0xffb0a0);
    }
}

static void build(void *unused)
{
    (void)unused;
    if (!page) return;                        /* đã rời màn này */
    lv_obj_clean(page);
    form_back(page, step == TYPING ? FORM_TYPING : FORM_ROWS, (city_t){ .tint = 0xc23a3f, .opa = 30 });
    header_btn(page, 8, 8, "chevron-left", back);
    stage_title(page, step == TYPING ? 30 : 60, 92, step == TYPING ? 62 : 77, step == TYPING ? title : step == WAITING ? tr("Đang tìm") : tr("Chọn bài"));
    if (step == TYPING) build_typing();
    if (step == RESULTS) build_results();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (step != WAITING) return;
    founds = player_found(FIND_PANEL, found);
    if (founds == -1) return;
    if (founds <= 0) title = founds ? tr("Chưa tìm được, kiểm tra Wi-Fi") : tr("Không thấy bài này, thử tên khác");
    step = founds > 0 ? RESULTS : TYPING;
    build(NULL);
}

static void create(lv_obj_t *root)
{
    page = box(root, 720, 720, DARK);
    lv_obj_set_style_text_color(page, STAGE_INK, 0);
    lv_obj_set_style_radius(page, 0, 0);
    step = asked ? WAITING : TYPING;
    asked = false;
    typed[0] = 0;
    title = tr("Bạn muốn nghe gì?");
    build(NULL);
    timer = lv_timer_create(tick, 100, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    page = NULL;
}

static bool busy(void) { return step != TYPING || lv_textarea_get_text(ta)[0]; }

const screen_t screen_music_search = { .create = create, .destroy = destroy, .ring = { 0x8f2730, 0xc23a3f }, .busy = busy };

void music_search_show(void)
{
    if (screen_is(&screen_music_search)) { go(WAITING); return; }
    asked = true;
    screen_open(&screen_music_search);
}
