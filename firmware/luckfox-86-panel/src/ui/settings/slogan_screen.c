/* Nhập slogan của màn chờ. Bàn phím của panel không gõ được dấu tiếng Việt, trang web thì được */
#include "form.h"
#include "lang.h"
#include "screens.h"
#include "slogan.h"
#include "stage.h"
#include "widgets.h"
#include <string.h>

#define DARK lv_color_hex(0x1a1530)
#define TILE lv_color_hex(0x30294f)

static lv_obj_t *ta, *hint;

static void leave(lv_event_t *e) { (void)e; screen_back(); }
static void space(lv_event_t *e) { (void)e; lv_textarea_add_char(ta, ' '); }
static void clear(lv_event_t *e) { (void)e; lv_textarea_set_text(ta, ""); }

static void save(lv_event_t *e)
{
    (void)e;
    if (!slogan_set(lv_textarea_get_text(ta))) screen_back();
    else lv_label_set_text(hint, tr("Chưa lưu được, thử lại"));
}

static void create(lv_obj_t *root)
{
    lv_obj_t *page = box(root, 720, 720, DARK);
    lv_obj_set_style_text_color(page, STAGE_INK, 0);
    lv_obj_set_style_radius(page, 0, 0);
    form_back(page, FORM_SLOGAN, (city_t){ 0 });
    header_btn(page, 8, 8, "chevron-left", leave);
    header_btn(page, 628, 8, "delete-outline", clear);
    stage_title(page, 30, 92, 44, "Slogan");
    hint = squeeze(text_at(page, FONT_SMALL, STAGE_INK, 92, 78, tr("Để trống thì không hiện. Gõ có dấu trên trang web")), 530);
    ta = stage_input(page, 104, 552, 112, 36, false);
    lv_textarea_set_max_length(ta, SLOGAN_CHARS);
    lv_textarea_set_text(ta, slogan_get());
    lv_obj_t *go = stage_button(page, 588, 104, 108, 112, lv_color_hex(0xffc15a), save);
    lv_obj_center(lbl(go, icon_font(50), DARK, 0, 0, icon_utf8("check-circle")));
    lv_obj_t *b = stage_button(page, 24, 230, 672, 70, TILE, space);           /* bàn phím chung không có phím cách */
    lv_obj_set_style_radius(b, 20, 0);
    lv_obj_center(lbl(b, FONT_BODY, STAGE_INK, 0, 0, tr("dấu cách")));
    form_skin(ta, PART_INPUT);
    form_skin(go, PART_MAIN);
    form_skin(b, PART_SPACE);
    form_keyboard(page, ta, 0x443a78, 0x372f68, 0x30294f);
}

static bool busy(void) { return strcmp(lv_textarea_get_text(ta), slogan_get()); }

const screen_t screen_slogan = { .create = create, .ring = { 0x2b70ab, 0x8fd3ff }, .busy = busy };
