/* Màn Wi-Fi (Cài đặt → Wi-Fi), theo ui/src/app/wifi_app.c của luckfox-86-panel-ui (MIT).
 * Giống điện thoại: thẻ mạng đang dùng ở trên, danh sách mạng xung quanh (mạnh -> yếu) bên dưới.
 *   - Chạm mạng mở hoặc mạng đã lưu: kết nối ngay.
 *   - Chạm mạng có khóa chưa lưu: hộp nhập mật khẩu + bàn phím (nút mắt để hiện mật khẩu).
 *   - Nhấn giữ mạng đã lưu (hoặc chạm mạng đang dùng): hỏi "Quên mạng".
 * Mọi lệnh wpa_cli chạy ở luồng nền (platform/wifi.c); timer 200 ms đọc kết quả khi wifi_version() đổi. */
#include "keyboard.h"
#include "screens.h"
#include "widgets.h"
#include "wifi.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static lv_obj_t *root_obj, *cur_card, *list, *spin, *refresh_btn;
static lv_obj_t *overlay;                 /* hộp thoại đang mở (mật khẩu / đang kết nối / quên mạng) */
static lv_obj_t *ov_msg, *ov_spin, *ta, *eye_lbl;
static lv_timer_t *timer;
static uint32_t seen = (uint32_t)-1;
static wifi_net_t nets[WIFI_MAX_NETS];
static int n_nets;
static char sel_ssid[WIFI_SSID_MAX];     /* mạng đang thao tác */
static bool waiting;                      /* đã gửi lệnh kết nối, chờ kết quả */
static uint32_t result_at;                /* thời điểm hiện kết quả (để tự đóng) */
static bool result_ok;

#define C_ROW  lv_color_hex(0x1c2138)

static const char *sig_icon(int dbm, bool lock)
{
    static char buf[40];
    int lv = dbm >= -55 ? 4 : dbm >= -65 ? 3 : dbm >= -75 ? 2 : 1;
    snprintf(buf, sizeof(buf), "wifi-strength-%d%s", lv, lock ? "-lock" : "");
    return buf;
}

/* ---------- hộp thoại ---------- */
static void ov_close(void)
{
    if (overlay) { lv_obj_delete(overlay); overlay = NULL; }
    ov_msg = ov_spin = ta = eye_lbl = NULL;
}

static lv_obj_t *ov_open(void)
{
    ov_close();
    overlay = lv_obj_create(root_obj);
    lv_obj_remove_style_all(overlay);
    lv_obj_set_pos(overlay, 0, STATUS_H);
    lv_obj_set_size(overlay, 720, 720 - STATUS_H);
    lv_obj_set_style_bg_opa(overlay, LV_OPA_COVER, 0);
    lv_obj_set_style_bg_color(overlay, lv_color_hex(0x0a0d18), 0);
    lv_obj_add_flag(overlay, LV_OBJ_FLAG_CLICKABLE);       /* chặn chạm xuống danh sách bên dưới */
    lv_obj_remove_flag(overlay, LV_OBJ_FLAG_SCROLLABLE);
    return overlay;
}

static void show_progress(const char *text)
{
    lv_obj_t *o = ov_open();
    ov_spin = lv_spinner_create(o);
    lv_obj_set_size(ov_spin, 110, 110);
    lv_obj_align(ov_spin, LV_ALIGN_CENTER, 0, -80);
    lv_obj_set_style_arc_color(ov_spin, C_ACCENT, LV_PART_INDICATOR);
    lv_obj_set_style_arc_color(ov_spin, C_LINE, 0);
    lv_obj_set_style_arc_width(ov_spin, 10, 0);
    lv_obj_set_style_arc_width(ov_spin, 10, LV_PART_INDICATOR);
    ov_msg = lbl(o, FONT_BODY, C_TEXT, 0, 0, text);
    lv_obj_set_width(ov_msg, 640);
    lv_obj_set_style_text_align(ov_msg, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(ov_msg, LV_LABEL_LONG_WRAP);
    lv_obj_align(ov_msg, LV_ALIGN_CENTER, 0, 50);
}

static void do_connect(const char *psk)
{
    char t[120];
    snprintf(t, sizeof(t), "Đang kết nối %s…", sel_ssid);
    show_progress(t);
    waiting = true;
    wifi_connect(sel_ssid, psk);
}

/* màu viền + quầng của ô mật khẩu (xanh = đang nhập, đỏ = lỗi); đặt cả cho FOCUSED để theme không đè */
static void ta_mark(lv_color_t c)
{
    if (!ta) return;
    lv_obj_set_style_border_color(ta, c, 0);
    lv_obj_set_style_border_color(ta, c, LV_STATE_FOCUSED);
    lv_obj_set_style_shadow_color(ta, c, 0);
    lv_obj_set_style_shadow_color(ta, c, LV_STATE_FOCUSED);
}

static void pw_ok(lv_event_t *e)
{
    (void)e;
    if (!ta) return;
    const char *p = lv_textarea_get_text(ta);
    size_t n = strlen(p);
    if (n < 8 || n > 63) {                       /* WPA-PSK: 8-63 ký tự */
        ta_mark(C_BAD);
        return;
    }
    char psk[72];
    snprintf(psk, sizeof(psk), "%s", p);
    do_connect(psk);
    memset(psk, 0, sizeof(psk));
}

static void pw_cancel(lv_event_t *e) { (void)e; ov_close(); }

static void pw_eye(lv_event_t *e)
{
    (void)e;
    if (!ta) return;
    bool hidden = lv_textarea_get_password_mode(ta);
    lv_textarea_set_password_mode(ta, !hidden);
    lv_label_set_text(eye_lbl, icon_utf8(hidden ? "eye-off" : "eye"));
}

static void kb_event(lv_event_t *e)
{
    lv_event_code_t c = lv_event_get_code(e);
    if (c == LV_EVENT_READY) pw_ok(e);
    else if (c == LV_EVENT_CANCEL) pw_cancel(e);
}

static void ta_changed(lv_event_t *e)
{
    (void)e;
    if (!ta) return;
    ta_mark(C_ACCENT);                                /* hết báo lỗi: về viền focus */
}

static void show_password(void)
{
    lv_obj_t *o = ov_open();
    lv_obj_t *t = lbl(o, FONT_SMALL, C_DIM, 24, 16, "Nhập mật khẩu Wi-Fi");
    (void)t;
    lv_obj_t *s = lbl(o, FONT_TITLE, C_TEXT, 24, 44, sel_ssid);
    lv_label_set_long_mode(s, LV_LABEL_LONG_DOT);
    lv_obj_set_width(s, 520);
    icon_btn(o, "close", C_PANEL, C_TEXT, 64, pw_cancel);
    lv_obj_align(lv_obj_get_child(o, -1), LV_ALIGN_TOP_RIGHT, -20, 16);

    ta = lv_textarea_create(o);
    lv_obj_set_pos(ta, 24, 100);
    lv_obj_set_size(ta, 588, 72);
    lv_textarea_set_one_line(ta, true);
    lv_textarea_set_password_mode(ta, true);
    lv_textarea_set_password_show_time(ta, 800);
    lv_textarea_set_max_length(ta, 63);
    lv_textarea_set_placeholder_text(ta, "Mật khẩu (8-63 ký tự)");
    textarea_style(ta);
    lv_obj_set_style_shadow_width(ta, 16, 0);                        /* quầng sáng nhẹ quanh ô */
    lv_obj_set_style_shadow_opa(ta, LV_OPA_50, 0);
    ta_mark(C_ACCENT);                                               /* viền xanh = đang nhập */
    lv_obj_add_event_cb(ta, ta_changed, LV_EVENT_VALUE_CHANGED, NULL);

    lv_obj_t *eye = icon_btn(o, "eye", C_PANEL, C_TEXT, 72, pw_eye);
    lv_obj_set_pos(eye, 624, 100);
    eye_lbl = lv_obj_get_child(eye, 0);

    lv_obj_align(text_btn(o, "Kết nối", 300, pw_ok), LV_ALIGN_TOP_MID, 0, 192);

    lv_obj_t *kb = keyboard_create(o, ta);
    lv_obj_add_event_cb(kb, kb_event, LV_EVENT_READY, NULL);
    lv_obj_add_event_cb(kb, kb_event, LV_EVENT_CANCEL, NULL);
}

static void forget_yes(lv_event_t *e)
{
    (void)e;
    wifi_forget(sel_ssid);
    ov_close();
    lv_obj_remove_flag(spin, LV_OBJ_FLAG_HIDDEN);
}

static void show_forget(void)
{
    lv_obj_t *o = ov_open();
    lv_obj_t *ic = lbl(o, icon_font(96), C_ACCENT, 0, 0, icon_utf8("wifi"));
    lv_obj_align(ic, LV_ALIGN_CENTER, 0, -150);
    lv_obj_t *t = lbl(o, FONT_TITLE, C_TEXT, 0, 0, "");
    lv_label_set_text_fmt(t, "Quên mạng \"%s\"?", sel_ssid);
    lv_obj_set_width(t, 640);
    lv_label_set_long_mode(t, LV_LABEL_LONG_WRAP);
    lv_obj_set_style_text_align(t, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_align(t, LV_ALIGN_CENTER, 0, -40);
    lv_obj_t *d = lbl(o, FONT_SMALL, C_DIM, 0, 0, "Bảng sẽ xóa mật khẩu đã lưu của mạng này.");
    lv_obj_align(d, LV_ALIGN_CENTER, 0, 10);
    lv_obj_t *no = icon_btn(o, "close", C_PANEL, C_TEXT, 96, pw_cancel);
    lv_obj_align(no, LV_ALIGN_CENTER, -90, 130);
    lv_obj_t *yes = icon_btn(o, "check-circle", C_BAD, lv_color_hex(0x1a0b0b), 96, forget_yes);
    lv_obj_align(yes, LV_ALIGN_CENTER, 90, 130);
}

/* ---------- danh sách ---------- */
static void row_click(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    if (i < 0 || i >= n_nets) return;
    const wifi_net_t *n = &nets[i];
    snprintf(sel_ssid, sizeof(sel_ssid), "%s", n->ssid);
    if (n->current) show_forget();
    else if (!n->secured || n->saved) do_connect(NULL);
    else show_password();
}

static void row_long(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    if (i < 0 || i >= n_nets || !nets[i].saved) return;
    snprintf(sel_ssid, sizeof(sel_ssid), "%s", nets[i].ssid);
    show_forget();
    lv_indev_wait_release(lv_indev_active());   /* nhả tay không thành cú chạm vào hộp thoại */
}

static void build_current(const wifi_status_t *st)
{
    lv_obj_clean(cur_card);
    if (st->connected) {
        lbl(cur_card, icon_font(56), C_ACCENT, 20, 20, icon_utf8(sig_icon(st->signal ? st->signal : -60, false)));
        lv_obj_t *s = lbl(cur_card, FONT_TITLE, C_TEXT, 96, 18, st->ssid);
        lv_label_set_long_mode(s, LV_LABEL_LONG_DOT);
        lv_obj_set_width(s, 560);
        lv_obj_t *d = lbl(cur_card, FONT_SMALL, C_GOOD, 96, 60, "");
        if (st->ip[0]) lv_label_set_text_fmt(d, "Đã kết nối · IP %s · %d dBm", st->ip, st->signal);
        else lv_label_set_text(d, "Đã kết nối · đang xin IP…");
    } else {
        lbl(cur_card, icon_font(56), C_DIM, 20, 20, icon_utf8("wifi-strength-outline"));
        lbl(cur_card, FONT_TITLE, C_TEXT, 96, 18, "Chưa kết nối");
        lbl(cur_card, FONT_SMALL, C_DIM, 96, 60, "Chạm một mạng bên dưới để kết nối");
    }
}

static void build_list(void)
{
    int32_t y = lv_obj_get_scroll_y(list);
    lv_obj_clean(list);
    int shown = 0;
    for (int i = 0; i < n_nets; i++) {
        const wifi_net_t *n = &nets[i];
        lv_obj_t *r = box(list, 680, 84, C_ROW);
        lv_obj_add_flag(r, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_set_style_bg_color(r, lv_color_hex(0x2a3152), LV_STATE_PRESSED);
        if (n->current) { lv_obj_set_style_border_width(r, 2, 0); lv_obj_set_style_border_color(r, C_ACCENT, 0); }
        lv_obj_add_event_cb(r, row_click, LV_EVENT_SHORT_CLICKED, (void *)(intptr_t)i);
        lv_obj_add_event_cb(r, row_long, LV_EVENT_LONG_PRESSED, (void *)(intptr_t)i);
        lv_obj_t *ic = lbl(r, icon_font(44), n->current ? C_ACCENT : C_TEXT, 20, 18, icon_utf8(sig_icon(n->signal, n->secured)));
        (void)ic;
        lv_obj_t *s = lbl(r, FONT_BODY, C_TEXT, 84, 12, n->ssid);
        lv_label_set_long_mode(s, LV_LABEL_LONG_DOT);
        lv_obj_set_width(s, 520);
        lv_obj_t *d = lbl(r, FONT_SMALL, n->current ? C_GOOD : C_DIM, 84, 46, "");
        lv_label_set_text_fmt(d, "%s%s · %d dBm", n->current ? "Đang dùng" : n->saved ? "Đã lưu" : n->secured ? "Có mật khẩu" : "Mạng mở",
                              n->freq > 4000 ? " · 5 GHz" : "", n->signal);
        lv_obj_t *ch = lbl(r, icon_font(36), C_DIM, 628, 24, icon_utf8("chevron-right"));
        (void)ch;
        shown++;
    }
    if (!shown) {
        wifi_op_t op; wifi_get(NULL, 0, NULL, &op, NULL, 0);
        lbl(list, FONT_BODY, C_DIM, 0, 0, op == WIFI_SCANNING ? "Đang quét mạng xung quanh…" : "Không thấy mạng nào. Chạm nút làm mới.");
    }
    lv_obj_update_layout(list);
    lv_obj_scroll_to_y(list, y, LV_ANIM_OFF);
}

static void refresh_click(lv_event_t *e)
{
    (void)e;
    wifi_scan();
    lv_obj_remove_flag(spin, LV_OBJ_FLAG_HIDDEN);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (result_at && lv_tick_elaps(result_at) > (result_ok ? 1800u : 2600u)) {   /* tự đóng thông báo kết quả */
        result_at = 0;
        ov_close();
    }
    uint32_t v = wifi_version();
    if (v == seen) return;
    seen = v;
    wifi_status_t st; wifi_op_t op; char msg[128];
    n_nets = wifi_get(nets, WIFI_MAX_NETS, &st, &op, msg, sizeof(msg));
    if (op == WIFI_SCANNING || op == WIFI_CONNECTING) lv_obj_remove_flag(spin, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(spin, LV_OBJ_FLAG_HIDDEN);
    build_current(&st);
    if (op != WIFI_CONNECTING) build_list();
    if (waiting && (op == WIFI_OK || op == WIFI_FAIL)) {        /* có kết quả kết nối */
        waiting = false;
        result_ok = op == WIFI_OK;
        bool wrong_pw = !result_ok && strstr(msg, "Sai mật khẩu");
        wifi_clear_result();
        if (wrong_pw) {                                         /* mở lại hộp mật khẩu, báo đỏ */
            show_password();
            lv_textarea_set_placeholder_text(ta, "Sai mật khẩu, nhập lại");
            ta_mark(C_BAD);
            lv_obj_set_style_text_color(ta, C_BAD, LV_PART_TEXTAREA_PLACEHOLDER);
            return;
        }
        if (ov_spin) lv_obj_add_flag(ov_spin, LV_OBJ_FLAG_HIDDEN);
        if (ov_msg) {
            lv_label_set_text(ov_msg, msg);
            lv_obj_set_style_text_color(ov_msg, result_ok ? C_GOOD : C_BAD, 0);
            lv_obj_t *ic = lbl(overlay, icon_font(110), result_ok ? C_GOOD : C_BAD, 0, 0,
                               icon_utf8(result_ok ? "check-circle" : "alert-circle"));
            lv_obj_align(ic, LV_ALIGN_CENTER, 0, -80);
        }
        result_at = lv_tick_get();
    }
}

static void wf_create(lv_obj_t *root)
{
    root_obj = root;
    lv_obj_t *title = lbl(root, FONT_TITLE, C_TEXT, 24, STATUS_H + 14, "Wi-Fi");
    (void)title;
    spin = lv_spinner_create(root);
    lv_obj_set_size(spin, 44, 44);
    lv_obj_set_pos(spin, 560, STATUS_H + 12);
    lv_obj_set_style_arc_color(spin, C_ACCENT, LV_PART_INDICATOR);
    lv_obj_set_style_arc_color(spin, C_LINE, 0);
    lv_obj_set_style_arc_width(spin, 6, 0);
    lv_obj_set_style_arc_width(spin, 6, LV_PART_INDICATOR);
    refresh_btn = icon_btn(root, "refresh", C_PANEL, C_TEXT, 64, refresh_click);
    lv_obj_set_pos(refresh_btn, 632, STATUS_H + 2);

    cur_card = box(root, 680, 104, C_PANEL);
    lv_obj_set_pos(cur_card, 20, STATUS_H + 76);
    lv_obj_remove_flag(cur_card, LV_OBJ_FLAG_CLICKABLE);

    lbl(root, FONT_SMALL, C_DIM, 24, STATUS_H + 194, "Mạng xung quanh · nhấn giữ mạng đã lưu để quên");

    list = lv_obj_create(root);
    lv_obj_remove_style_all(list);
    lv_obj_set_pos(list, 0, STATUS_H + 226);
    lv_obj_set_size(list, 720, 720 - STATUS_H - 226);
    lv_obj_set_style_pad_hor(list, 20, 0);
    lv_obj_set_style_pad_bottom(list, 16, 0);
    lv_obj_set_style_pad_row(list, 10, 0);
    lv_obj_set_flex_flow(list, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);
    lv_obj_set_scrollbar_mode(list, LV_SCROLLBAR_MODE_ACTIVE);

    seen = (uint32_t)-1;
    waiting = false; result_at = 0; overlay = NULL;
    wifi_set_active(true);                    /* quét ngay + cập nhật trạng thái mỗi 3 s */
    timer = lv_timer_create(tick, 200, NULL);
    tick(NULL);
    if (getenv("VELA_WIFI_PW")) { snprintf(sel_ssid, sizeof(sel_ssid), "MyWiFi"); show_password(); }   /* chụp màn hình thử */
}

static void wf_destroy(void)
{
    wifi_set_active(false);
    if (timer) { lv_timer_delete(timer); timer = NULL; }
    overlay = NULL; ov_msg = ov_spin = ta = eye_lbl = NULL;
    list = cur_card = spin = refresh_btn = root_obj = NULL;
}

const screen_t screen_wifi = { .title = "Wi-Fi", .create = wf_create, .destroy = wf_destroy };
