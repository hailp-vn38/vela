/* Màn địa chỉ server, dùng cả lúc thiết lập ban đầu và trong Cài đặt: nhập số, rồi hỏi thử server ngay.
 * Không nối được thì trả lại địa chỉ cũ. Server đòi mã đăng ký thì lớp thoại (talk.c) tự mở màn mã. */
#include "device.h"
#include "form.h"
#include "lang.h"
#include "screens.h"
#include "setup.h"
#include "stage.h"
#include "storage.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

extern const unsigned char setup_server_data[], setup_sail2_data[];
extern const size_t setup_server_size, setup_sail2_size;

#define ROW lv_color_hex(0x443a78)
#define KEY lv_color_hex(0x1f1a45)
#define DARK lv_color_hex(0x1a1530)

static lv_obj_t *root_obj, *ta, *ghost;
static lv_timer_t *timer;
static bool letters, sailing;                 /* bàn phím chữ; đang chờ server */
static char addr[SERVER_MAX], old[SERVER_MAX], error[256];

static void build(void *unused);

static void leave(lv_event_t *e) { (void)e; if (setup_running()) screen_open(&screen_wifi); else screen_back(); }

static void submit(lv_event_t *e)
{
    (void)e;
    snprintf(addr, sizeof(addr), "%s", lv_textarea_get_text(ta));
    int r = server_set_address(addr);
    sailing = r == 0;
    if (sailing) voice_check(true);
    else snprintf(error, sizeof(error), r == -1 ? tr("Địa chỉ chưa đúng, ví dụ 192.168.1.10") : tr("Panel không lưu được địa chỉ này"));
    lv_async_call(build, NULL);
}

static void to_letters(lv_event_t *e)
{
    (void)e;
    snprintf(addr, sizeof(addr), "%s", lv_textarea_get_text(ta));
    letters = true;
    lv_async_call(build, NULL);
}

static void digit(lv_event_t *e) { lv_textarea_add_char(ta, (uint32_t)(uintptr_t)lv_event_get_user_data(e)); }
static void erase(lv_event_t *e) { (void)e; lv_textarea_delete_char(ta); }

/* Chưa ghi cổng: nhắc cổng mặc định bằng chữ mờ ngay sau địa chỉ */
static void changed(lv_event_t *e)
{
    (void)e;
    const char *t = lv_textarea_get_text(ta);
    int w = lv_text_get_width(t, lv_strlen(t), fonts_make(54), -1);
    if (t[0] && !strchr(t, ':') && w < (letters ? 330 : 450)) lv_obj_remove_flag(ghost, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(ghost, LV_OBJ_FLAG_HIDDEN);
    lv_obj_set_x(ghost, 24 + 32 + w + 3);
}

static lv_obj_t *key(int col, int row, int rows, lv_color_t bg, part_t part, lv_event_cb_t cb, uint32_t ch)
{
    lv_obj_t *b = stage_button(root_obj, 24 + col * 171, 268 + row * 109, 159, rows * 109 - 11, bg, cb);
    form_skin(b, part);
    lv_obj_set_style_radius(b, 20, 0);
    lv_obj_remove_event_cb(b, cb);
    lv_obj_add_event_cb(b, cb, ch || cb == erase ? LV_EVENT_PRESSED : LV_EVENT_CLICKED, (void *)(uintptr_t)ch);
    if (cb == erase) lv_obj_add_event_cb(b, cb, LV_EVENT_LONG_PRESSED_REPEAT, NULL);
    return b;
}

static void keypad(void)
{
    static const char KEYS[] = "123456789.0:";
    for (int i = 0; i < 12; i++) {
        char t[2] = { KEYS[i], 0 };
        lv_obj_center(lbl(key(i % 3, i / 3, 1, ROW, PART_KEY, digit, (uint32_t)KEYS[i]), fonts_make(48), STAGE_INK, 0, 0, t));
    }
    lv_obj_center(lbl(key(3, 0, 1, KEY, PART_FN, erase, 0), &lv_font_montserrat_40, STAGE_INK, 0, 0, LV_SYMBOL_BACKSPACE));
    lv_obj_center(lbl(key(3, 1, 1, KEY, PART_FN, to_letters, 0), fonts_make(32), STAGE_INK, 0, 0, "abc"));
    lv_obj_center(lbl(key(3, 2, 2, lv_color_hex(0xffc15a), PART_MAIN, submit, 0), icon_font(64), DARK, 0, 0, icon_utf8("arrow-right")));
}

static void build_edit(void)
{
    if (form_bay()) stage_backdrop(root_obj, setup_server_data, setup_server_size);
    form_back(root_obj, letters ? FORM_PASS : error[0] ? FORM_PAD_BAD : FORM_PAD, (city_t){ 0 });
    stage_header_btn(root_obj, 8, 8, "chevron-left", leave);
    bool bad = error[0], small = strlen(error) > 60;
    lv_obj_t *t = stage_text(root_obj, 92, 55, bad ? error : tr("Địa chỉ server"));
    lv_label_set_long_mode(t, LV_LABEL_LONG_WRAP);
    lv_obj_set_width(t, 604);
    if (small) {
        lv_obj_set_style_text_font(t, FONT_BODY, 0);
        lv_obj_set_style_text_line_space(t, 0, 0);
        lv_obj_set_y(t, 20);
    }
    ta = stage_input(root_obj, 104, letters ? 552 : 672, 112, 54, bad);
    form_skin(ta, bad ? PART_BAD : PART_INPUT);
    lv_obj_set_style_text_letter_space(ta, -1, 0);
    lv_textarea_set_max_length(ta, SERVER_MAX - 1);
    lv_textarea_set_text(ta, addr);
    ghost = text_at(root_obj, fonts_make(54), bad || !form_bay() ? STAGE_INK : DARK, 0, 179, ":8000");
    lv_obj_set_style_text_letter_space(ghost, -1, 0);
    lv_obj_set_style_text_opa(ghost, 115, 0);
    changed(NULL);
    lv_obj_add_event_cb(ta, changed, LV_EVENT_VALUE_CHANGED, NULL);
    if (letters) {
        lv_obj_t *go = stage_button(root_obj, 588, 104, 108, 112, lv_color_hex(0xffc15a), submit);
        lv_obj_center(lbl(go, icon_font(50), DARK, 0, 0, icon_utf8("arrow-right")));
        form_skin(go, PART_MAIN);
        form_keyboard(root_obj, ta, 0x443a78, 0x372f68, 0x1f1a45);
    } else keypad();
    if (bad || !setup_running()) {
        t = lbl(root_obj, FONT_SMALL, STAGE_INK, 28, letters ? 248 : 231, "");
        lv_label_set_text_fmt(t, tr("Device ID %s · bản %s"), device_id(), FIRMWARE_VERSION);
        squeeze(t, 664);
        lv_obj_set_style_text_opa(t, LV_OPA_70, 0);
    }
}

static void build(void *unused)
{
    (void)unused;
    if (!root_obj) return;                    /* đã rời màn này */
    lv_obj_clean(root_obj);
    if (!sailing) { build_edit(); return; }
    char t[SERVER_MAX + 32];
    snprintf(t, sizeof(t), tr("Đang kết nối %s"), addr);
    stage_sail(root_obj, setup_sail2_data, setup_sail2_size, 0x221a45, 0xff8d5c, "Server", t);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (!sailing) return;
    voice_link_t l = voice_link(error, sizeof(error));
    if (l == LINK_OK) { sailing = false; error[0] = 0; if (setup_running()) screen_open(&screen_done); else screen_back(); return; }
    if (l != LINK_FAIL && l != LINK_UNREACHABLE) return;
    sailing = false;
    if (l == LINK_UNREACHABLE) snprintf(error, sizeof(error), tr("Không tìm thấy server ở địa chỉ này"));
    store_set_str("voice_server", old);
    build(NULL);
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    server_address(addr, sizeof(addr));
    snprintf(old, sizeof(old), "%s", addr);
    letters = strspn(addr, "0123456789.:") != strlen(addr);
    sailing = false;
    error[0] = 0;
    build(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    if (sailing && voice_link(NULL, 0) != LINK_CODE) voice_check(false);
    root_obj = NULL;
}

static bool busy(void) { return sailing || strcmp(lv_textarea_get_text(ta), old); }

const screen_t screen_server = { .create = create, .destroy = destroy, .busy = busy };
