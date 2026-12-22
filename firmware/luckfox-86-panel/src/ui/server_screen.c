#include "device.h"
#include "keyboard.h"
#include "screens.h"
#include "widgets.h"

static lv_obj_t *ta, *hint;

static void save(lv_event_t *e)
{
    (void)e;
    if (server_set_address(lv_textarea_get_text(ta)) == 0) { screen_open(&screen_settings); return; }
    lv_label_set_text(hint, "Địa chỉ không hợp lệ. Ví dụ đúng: 192.168.1.10:8000");
    lv_obj_set_style_text_color(hint, C_BAD, 0);
}

static void create(lv_obj_t *root)
{
    char addr[SERVER_MAX];
    server_address(addr, sizeof(addr));
    lbl(root, FONT_BODY, C_TEXT, 24, STATUS_H + 18, "Địa chỉ server (host:cổng)");
    ta = lv_textarea_create(root);
    lv_obj_set_pos(ta, 24, STATUS_H + 60);
    lv_obj_set_size(ta, 672, 72);
    lv_textarea_set_one_line(ta, true);
    lv_textarea_set_max_length(ta, SERVER_MAX - 1);
    lv_textarea_set_placeholder_text(ta, "192.168.1.10:8000");
    lv_textarea_set_text(ta, addr);
    textarea_style(ta);
    hint = lbl(root, FONT_SMALL, C_DIM, 24, STATUS_H + 142, "Không ghi cổng thì dùng 8000. Dấu \".\" và \":\" ở phím 1#.");
    lv_obj_align(text_btn(root, "Lưu", 300, save), LV_ALIGN_TOP_MID, 0, STATUS_H + 186);
    keyboard_create(root, ta);
}

const screen_t screen_server = { .title = "Server", .create = create };
