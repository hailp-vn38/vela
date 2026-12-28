#include "answer.h"
#include "home.h"
#include "home_data.h"
#include "widgets.h"

static lv_obj_t *cover, *fill, *num, *text;

static void rise(void *o, int32_t h)
{
    lv_obj_set_height(o, h);
    lv_obj_align(o, LV_ALIGN_BOTTOM_LEFT, 0, 0);
}

void answer_level(const char *number, const char *label, uint32_t color, int from, int to)
{
    lv_label_set_text(num, number);
    lv_label_set_text(text, label);
    use_font(text, FONT_TITLE);               /* cỡ chữ có thể vừa đổi */
    squeeze(text, 640);
    lv_obj_set_style_bg_color(fill, lv_color_hex(color), 0);
    rise(fill, 720 * from / 100);
    lv_obj_remove_flag(cover, LV_OBJ_FLAG_HIDDEN);
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, fill);
    lv_anim_set_exec_cb(&a, rise);
    lv_anim_set_values(&a, 720 * from / 100, 720 * to / 100);
    lv_anim_set_duration(&a, 900);
    lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
    lv_anim_start(&a);
}

void answer_forecast(void)
{
    home_data.forecast.on = true;
    home_show(PAGE_HOME);
}

void answer_clear(void)
{
    home_data.forecast.on = false;
    lv_anim_delete(fill, rise);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
}

bool answer_covers(void) { return !lv_obj_has_flag(cover, LV_OBJ_FLAG_HIDDEN); }
bool answer_active(void) { return answer_covers() || home_data.forecast.on; }

void answer_init(void)
{
    lv_color_t ink = lv_color_hex(0xfff3e2);
    cover = box(lv_layer_top(), 720, 720, lv_color_hex(0x1a1530));
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
    fill = box(cover, 720, 0, ink);
    lv_obj_set_style_radius(fill, 0, 0);
    num = text_at(cover, fonts_make(206), ink, 32, 246, "");
    lv_obj_set_style_text_letter_space(num, -9, 0);
    text = text_at(cover, FONT_TITLE, ink, 40, 304, "");
}
