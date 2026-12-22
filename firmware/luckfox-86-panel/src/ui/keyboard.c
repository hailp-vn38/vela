/* Tách từ ui/src/app/wifi_app.c của luckfox-86-panel-ui (MIT) để màn Wi-Fi và màn Server dùng chung. */
#include "keyboard.h"
#include "fonts.h"
#include "theme.h"

/* 4 hàng, hàng số luôn hiện, bỏ phím cách, mũi tên, xuống dòng, ẩn bàn phím (màn hình có nút OK riêng). Nhãn "ABC" / "abc" / "1#" là nhãn đặc biệt của lv_keyboard
 * (đổi chế độ). Độ rộng phím: số thấp của ctrl, tương đối trong từng hàng. */
#define K_FN (LV_KEYBOARD_CTRL_BUTTON_FLAGS | 3)
static const char *const kb_lower[] = {
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "\n",
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "\n",
    "1#", "a", "s", "d", "f", "g", "h", "j", "k", "l", "\n",
    "ABC", "z", "x", "c", "v", "b", "n", "m", LV_SYMBOL_BACKSPACE, "" };
static const char *const kb_upper[] = {
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "\n",
    "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "\n",
    "1#", "A", "S", "D", "F", "G", "H", "J", "K", "L", "\n",
    "abc", "Z", "X", "C", "V", "B", "N", "M", LV_SYMBOL_BACKSPACE, "" };
static const char *const kb_special[] = {
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "\n",
    "!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "\n",
    "abc", "-", "_", "=", "+", ".", ",", "?", "/", ":", "\n",
    "ABC", "~", "'", "\"", ";", "[", "]", "|", LV_SYMBOL_BACKSPACE, "" };
static const lv_buttonmatrix_ctrl_t kb_ctrl[] = {
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    K_FN, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    K_FN, 2, 2, 2, 2, 2, 2, 2, K_FN };

/* Chữ phím đậm hơn: font chỉ có Montserrat Medium, nên vẽ thêm một lần lệch 1 px sang phải (faux bold). */
static void kb_bold(lv_event_t *e)
{
    static bool busy;                                   /* lv_draw_label bên dưới lại sinh DRAW_TASK_ADDED */
    if (busy) return;
    lv_draw_task_t *t = lv_event_get_draw_task(e);
    lv_draw_dsc_base_t *base = lv_draw_task_get_draw_dsc(t);
    if (!base || base->part != LV_PART_ITEMS) return;
    lv_draw_label_dsc_t *ld = lv_draw_task_get_label_dsc(t);
    if (!ld) return;
    lv_draw_label_dsc_t c = *ld;
    lv_area_t a;
    lv_draw_task_get_area(t, &a);
    lv_area_move(&a, 1, 0);
    busy = true;
    lv_draw_label(base->layer, &c, &a);
    busy = false;
}

lv_obj_t *keyboard_create(lv_obj_t *parent, lv_obj_t *ta)
{
    lv_obj_t *kb = lv_keyboard_create(parent);
    lv_obj_set_size(kb, 720, 380);
    lv_obj_align(kb, LV_ALIGN_BOTTOM_MID, 0, 0);
    lv_keyboard_set_map(kb, LV_KEYBOARD_MODE_TEXT_LOWER, kb_lower, kb_ctrl);
    lv_keyboard_set_map(kb, LV_KEYBOARD_MODE_TEXT_UPPER, kb_upper, kb_ctrl);
    lv_keyboard_set_map(kb, LV_KEYBOARD_MODE_SPECIAL, kb_special, kb_ctrl);
    lv_keyboard_set_mode(kb, LV_KEYBOARD_MODE_TEXT_LOWER);
    lv_keyboard_set_textarea(kb, ta);
    lv_obj_set_style_bg_color(kb, lv_color_hex(0x111528), 0);
    lv_obj_set_style_bg_opa(kb, LV_OPA_COVER, 0);
    lv_obj_set_style_pad_all(kb, 8, 0);
    lv_obj_set_style_pad_gap(kb, 8, 0);
    lv_obj_set_style_text_font(kb, FONT_TITLE, LV_PART_ITEMS);          /* 30 px, dễ nhìn */
    lv_obj_add_flag(kb, LV_OBJ_FLAG_SEND_DRAW_TASK_EVENTS);
    lv_obj_add_event_cb(kb, kb_bold, LV_EVENT_DRAW_TASK_ADDED, NULL);
    lv_obj_set_style_text_color(kb, C_TEXT, LV_PART_ITEMS);
    lv_obj_set_style_text_color(kb, C_ACCENT, LV_PART_ITEMS | LV_STATE_CHECKED);   /* phím chức năng */
    lv_obj_set_style_bg_color(kb, lv_color_hex(0x262c48), LV_PART_ITEMS);
    lv_obj_set_style_bg_color(kb, lv_color_hex(0x3b4470), LV_PART_ITEMS | LV_STATE_PRESSED);
    lv_obj_set_style_bg_color(kb, lv_color_hex(0x1b2038), LV_PART_ITEMS | LV_STATE_CHECKED);
    lv_obj_set_style_radius(kb, 10, LV_PART_ITEMS);
    lv_obj_set_style_border_width(kb, 0, LV_PART_ITEMS);
    lv_obj_set_style_shadow_width(kb, 0, LV_PART_ITEMS);
    return kb;
}

void textarea_style(lv_obj_t *ta)
{
    lv_obj_set_style_text_font(ta, FONT_BODY, 0);
    lv_obj_set_style_text_color(ta, C_TEXT, 0);
    lv_obj_set_style_text_color(ta, C_DIM, LV_PART_TEXTAREA_PLACEHOLDER);
    lv_obj_set_style_bg_color(ta, C_PANEL, 0);
    lv_obj_set_style_bg_opa(ta, LV_OPA_COVER, 0);
    lv_obj_set_style_border_color(ta, C_LINE, 0);
    lv_obj_set_style_border_width(ta, 2, 0);
    lv_obj_set_style_radius(ta, 14, 0);
    lv_obj_set_style_pad_all(ta, 18, 0);
    /* con trỏ: vạch dọc 3 px màu nhấn, nhấp nháy 0,5 s. Phải đặt cho LV_PART_CURSOR | LV_STATE_FOCUSED:
     * theme mặc định có style con trỏ riêng cho trạng thái FOCUSED (màu chữ tối), style theo trạng thái
     * đè style cục bộ ở trạng thái mặc định -> con trỏ vẫn vẽ nhưng tối, không thấy trên nền tối. */
    const lv_style_selector_t CUR = LV_PART_CURSOR | LV_STATE_FOCUSED;
    lv_obj_set_style_bg_opa(ta, LV_OPA_TRANSP, CUR);
    lv_obj_set_style_border_side(ta, LV_BORDER_SIDE_LEFT, CUR);
    lv_obj_set_style_border_width(ta, 3, CUR);
    lv_obj_set_style_border_color(ta, C_ACCENT, CUR);
    lv_obj_set_style_border_opa(ta, LV_OPA_COVER, CUR);
    lv_obj_set_style_anim_duration(ta, 500, CUR);
    lv_obj_add_state(ta, LV_STATE_FOCUSED);
    lv_obj_send_event(ta, LV_EVENT_FOCUSED, NULL);                   /* bật nhấp nháy (add_state không gửi sự kiện) */
}
