/* Màn Wi-Fi, dùng cả lúc thiết lập ban đầu và trong Cài đặt (ý tưởng luồng: ui/src/app/wifi_app.c của luckfox-86-panel-ui, MIT).
 *   - Chạm mạng mở hoặc mạng đã lưu: kết nối ngay. Mạng có khóa chưa lưu: nhập mật khẩu.
 *   - Chạm mạng đang dùng: lúc thiết lập thì đi tiếp, trong Cài đặt thì hỏi quên mạng. Nhấn giữ mạng đã lưu cũng hỏi quên.
 * Mỗi trang (danh sách, mật khẩu, đang nối, quên mạng) dựng lại cả màn. Lệnh wpa_cli chạy ở luồng nền (platform/wifi.c);
 * timer 200 ms đọc kết quả khi wifi_version() đổi. */
#include "keyboard.h"
#include "screens.h"
#include "setup.h"
#include "wifi.h"
#include "widgets.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern const unsigned char setup_wifi_data[], setup_pass_data[], setup_sail_data[];
extern const size_t setup_wifi_size, setup_pass_size, setup_sail_size;

#define ROW  lv_color_hex(0x332e63)
#define KEY  lv_color_hex(0x17143a)
#define SKY  lv_color_hex(0x8fd3ff)
#define DARK lv_color_hex(0x1a1530)
#define PASS_MIN 8                            /* WPA-PSK: 8-63 ký tự */

typedef enum { PAGE_LIST, PAGE_PASS, PAGE_SAIL, PAGE_FORGET } page_t;

static lv_obj_t *root_obj, *list, *refresh_btn, *ta, *go_btn, *eye_lbl;
static lv_timer_t *timer;
static page_t page;
static uint32_t seen;
static wifi_net_t nets[WIFI_MAX_NETS];
static int n_nets;
static char sel_ssid[WIFI_SSID_MAX], note[96];            /* mạng đang thao tác; dòng báo lỗi ở trang danh sách */
static bool wrong_pass;

static void build(void *unused);

/* Dựng trang sau khi sự kiện hiện tại xong: nút đang bấm nằm trên trang sắp bị xóa */
static void open_page(page_t p) { page = p; lv_async_call(build, NULL); }

static void connect(const char *psk)
{
    note[0] = 0;
    wifi_connect(sel_ssid, psk);
    open_page(PAGE_SAIL);
}

static void to_list(lv_event_t *e) { (void)e; open_page(PAGE_LIST); }

static void page_title(const char *text)
{
    header_btn(root_obj, 8, 8, "chevron-left", to_list);
    lv_obj_t *t = setup_text(root_obj, 92, 55, text);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, 604, FONT_TITLE->line_height);
}

/* ---------- mật khẩu ---------- */

static void pass_go(lv_event_t *e)
{
    (void)e;
    char psk[72];
    snprintf(psk, sizeof(psk), "%s", lv_textarea_get_text(ta));
    if (strlen(psk) < PASS_MIN) return;
    connect(psk);
    memset(psk, 0, sizeof(psk));
}

static void pass_changed(lv_event_t *e)
{
    (void)e;
    bool ok = strlen(lv_textarea_get_text(ta)) >= PASS_MIN;
    lv_obj_set_style_bg_color(go_btn, ok ? lv_color_hex(0xffc15a) : ROW, 0);
    lv_obj_set_style_text_color(go_btn, ok ? DARK : lv_color_hex(0x8f88bd), 0);
}

static void pass_eye(lv_event_t *e)
{
    (void)e;
    bool hidden = lv_textarea_get_password_mode(ta);
    lv_textarea_set_password_mode(ta, !hidden);
    lv_label_set_text(eye_lbl, icon_utf8(hidden ? "eye" : "eye-off"));
}

static void build_pass(void)
{
    char t[120];
    snprintf(t, sizeof(t), "Mật khẩu của %s", sel_ssid);
    setup_backdrop(root_obj, setup_pass_data, setup_pass_size);
    page_title(wrong_pass ? "Sai mật khẩu, nhập lại nhé" : t);
    ta = setup_input(root_obj, 112, 548, 104, 40, wrong_pass);
    lv_obj_set_style_pad_right(ta, 92, 0);
    lv_textarea_set_password_mode(ta, true);
    lv_textarea_set_password_show_time(ta, 800);
    lv_textarea_set_max_length(ta, 63);
    lv_textarea_set_placeholder_text(ta, "Từ 8 ký tự");
    lv_obj_t *eye = header_btn(root_obj, 486, 122, "eye-off", pass_eye);
    lv_obj_set_style_text_color(eye, wrong_pass ? SETUP_INK : DARK, 0);
    eye_lbl = lv_obj_get_child(eye, 0);
    go_btn = setup_button(root_obj, 588, 112, 108, 104, ROW, pass_go);
    lv_obj_center(ink(lbl(go_btn, icon_font(50), DARK, 0, 0, icon_utf8("arrow-right"))));
    pass_changed(NULL);
    lv_obj_add_event_cb(ta, pass_changed, LV_EVENT_VALUE_CHANGED, NULL);
    keyboard_create(root_obj, ta, ROW, lv_color_hex(0x28245a), KEY);
}

/* ---------- quên mạng ---------- */

static void forget(lv_event_t *e)
{
    (void)e;
    wifi_forget(sel_ssid);
    open_page(PAGE_LIST);
}

static void build_forget(void)
{
    setup_backdrop(root_obj, setup_pass_data, setup_pass_size);
    page_title("Quên mạng này?");
    setup_title(root_obj, 54, 38, 180, sel_ssid);
    setup_text(root_obj, 40, 350, "Mật khẩu đã lưu sẽ bị xóa.");
    lv_obj_t *no = setup_button(root_obj, 24, 592, 329, 104, ROW, to_list);
    lv_obj_center(lbl(no, fonts_make(36), SETUP_INK, 0, 0, "Giữ lại"));
    lv_obj_t *yes = setup_button(root_obj, 367, 592, 329, 104, SETUP_RED, forget);
    lv_obj_center(lbl(yes, fonts_make(36), SETUP_INK, 0, 0, "Quên mạng"));
}

/* ---------- danh sách ---------- */

static void row_click(lv_event_t *e)
{
    const wifi_net_t *n = &nets[(int)(intptr_t)lv_event_get_user_data(e)];
    snprintf(sel_ssid, sizeof(sel_ssid), "%s", n->ssid);
    wrong_pass = false;
    if (n->current && setup_running()) screen_open(&screen_server);
    else if (n->current) open_page(PAGE_FORGET);
    else if (!n->secured || n->saved) connect(NULL);
    else open_page(PAGE_PASS);
}

static void row_long(lv_event_t *e)
{
    const wifi_net_t *n = &nets[(int)(intptr_t)lv_event_get_user_data(e)];
    if (!n->saved) return;
    snprintf(sel_ssid, sizeof(sel_ssid), "%s", n->ssid);
    open_page(PAGE_FORGET);
    lv_indev_wait_release(lv_indev_active());   /* nhả tay không thành cú chạm vào trang mới */
}

static void add_row(int i, const char *ip)
{
    const wifi_net_t *n = &nets[i];
    int dbm = n->signal;
    char icon[24];
    snprintf(icon, sizeof(icon), "wifi-strength-%d", dbm >= -55 ? 4 : dbm >= -65 ? 3 : dbm >= -75 ? 2 : 1);
    lv_color_t text = n->current ? DARK : SETUP_INK;
    lv_obj_t *r = box(list, 672, 92, n->current ? SKY : ROW);
    lv_obj_set_style_radius(r, 28, 0);
    lv_obj_set_style_opa(r, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_flag(r, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(r, row_click, LV_EVENT_SHORT_CLICKED, (void *)(intptr_t)i);
    lv_obj_add_event_cb(r, row_long, LV_EVENT_LONG_PRESSED, (void *)(intptr_t)i);
    lv_obj_align(lbl(r, icon_font(44), n->current ? DARK : SKY, 0, 0, icon_utf8(icon)), LV_ALIGN_LEFT_MID, 28, 0);
    lv_font_t *f = fonts_make(32);
    lv_obj_t *s = lbl(r, f, text, 0, 0, n->ssid);
    lv_label_set_long_mode(s, LV_LABEL_LONG_DOT);
    lv_obj_set_size(s, n->current ? 350 : 490, f->line_height);
    lv_obj_align(s, LV_ALIGN_LEFT_MID, 96, 0);
    lv_obj_t *end = n->current ? lbl(r, FONT_BODY, text, 0, 0, ip[0] ? ip : "Đang dùng")
                  : n->saved ? lbl(r, FONT_BODY, text, 0, 0, "Đã lưu")
                  : n->secured ? lbl(r, icon_font(30), text, 0, 0, icon_utf8("lock")) : NULL;
    if (!end) return;
    lv_obj_set_style_text_opa(end, n->current ? LV_OPA_COVER : LV_OPA_60, 0);
    lv_obj_align(end, LV_ALIGN_RIGHT_MID, -28, 0);
}

static void fill_list(const wifi_status_t *st, bool scanning)
{
    int32_t y = lv_obj_get_scroll_y(list);
    lv_obj_clean(list);
    for (int i = 0; i < n_nets; i++) add_row(i, st->ip);
    if (!n_nets) setup_text(list, 0, 0, scanning ? "Đang tìm mạng quanh đây" : "Không thấy mạng nào");
    lv_obj_update_layout(list);
    lv_obj_scroll_to_y(list, y, LV_ANIM_OFF);
    lv_obj_set_style_opa(refresh_btn, scanning ? LV_OPA_40 : LV_OPA_COVER, 0);
}

static void rescan(lv_event_t *e) { (void)e; wifi_scan(); }
static void leave(lv_event_t *e) { (void)e; screen_open(&screen_settings); }

static void build_list(void)
{
    bool back = !setup_running();
    setup_backdrop(root_obj, setup_wifi_data, setup_wifi_size);
    if (back) header_btn(root_obj, 8, 40, "chevron-left", leave);
    lv_obj_set_width(setup_title(root_obj, 76, back ? 88 : 36, 117, "Chọn Wi-Fi"), 530);
    if (note[0]) setup_text(root_obj, back ? 92 : 42, 168, note);
    refresh_btn = header_btn(root_obj, 624, 0, "refresh", rescan);

    list = lv_obj_create(root_obj);
    lv_obj_remove_style_all(list);
    lv_obj_set_pos(list, 0, 264);
    lv_obj_set_size(list, 720, 456);
    lv_obj_set_style_pad_hor(list, 24, 0);
    lv_obj_set_style_pad_ver(list, 12, 0);
    lv_obj_set_style_pad_row(list, 12, 0);
    lv_obj_set_flex_flow(list, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);
    lv_obj_set_scrollbar_mode(list, LV_SCROLLBAR_MODE_OFF);
}

/* ---------- */

static void sync(void)
{
    wifi_status_t st;
    wifi_op_t op;
    char msg[128];
    seen = wifi_version();
    n_nets = wifi_get(nets, WIFI_MAX_NETS, &st, &op, msg, sizeof(msg));
    if (page == PAGE_LIST) fill_list(&st, op == WIFI_SCANNING);
    if (page != PAGE_SAIL || (op != WIFI_OK && op != WIFI_FAIL)) return;
    wifi_clear_result();
    if (op == WIFI_OK && setup_running()) { screen_open(&screen_server); return; }
    wrong_pass = op == WIFI_FAIL && strstr(msg, "Sai mật khẩu");
    if (op == WIFI_FAIL) snprintf(note, sizeof(note), "%s", msg);
    open_page(wrong_pass ? PAGE_PASS : PAGE_LIST);
}

static void build(void *unused)
{
    (void)unused;
    if (!root_obj) return;                    /* đã rời màn này */
    lv_obj_clean(root_obj);
    if (page == PAGE_PASS) build_pass();
    else if (page == PAGE_SAIL) setup_sail(root_obj, setup_sail_data, setup_sail_size, 0x15122f, 0xff8d5c, sel_ssid, "Đang kết nối Wi-Fi");
    else if (page == PAGE_FORGET) build_forget();
    else build_list();
    sync();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (wifi_version() != seen) sync();
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    note[0] = 0;
    page = PAGE_LIST;
    wifi_clear_result();
    wifi_set_active(true);                    /* quét ngay, cập nhật trạng thái mỗi 3 giây */
    if (getenv("VELA_WIFI_PW")) { snprintf(sel_ssid, sizeof(sel_ssid), "Nhà mình"); page = PAGE_PASS; }   /* chụp màn hình thử */
    build(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    wifi_set_active(false);
    lv_timer_delete(timer);
    root_obj = NULL;
}

const screen_t screen_wifi = { .create = create, .destroy = destroy };
