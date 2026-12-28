/* Trang web của panel: địa chỉ, mã QR, mã PIN, bật tắt. Mở từ tầng "Mạng" của màn hệ thống */
#include "form.h"
#include "land.h"
#include "lang.h"
#include "screens.h"
#include "skin.h"
#include "stage.h"
#include "web.h"
#include "web_panel.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define CREAM 0xfff3e2
#define DARK 0x1a1530
#define TILE 0x1f5a8f

typedef struct { web_state_t state; bool on; char pin[WEB_PIN], address[40]; } view_t;

static lv_obj_t *root_obj;
static lv_timer_t *timer;
static view_t shown;

static void read_view(view_t *v)
{
    memset(v, 0, sizeof(*v));                 /* so bằng memcmp */
    v->state = web_state();
    v->on = web_enabled();
    web_pin(v->pin);
    web_address(v->address, sizeof(v->address));
}

static void refresh(void) { lv_timer_ready(timer); }                 /* dựng lại sau khi sự kiện này xong */
static void back(lv_event_t *e) { (void)e; screen_back(); }
static void toggle(lv_event_t *e) { (void)e; web_set_enabled(!web_enabled()); refresh(); }
static void change_pin(lv_event_t *e) { (void)e; web_new_pin(); refresh(); }

static lv_obj_t *text(lv_obj_t *p, int px, uint32_t color, int x, int baseline, const char *t) { return text_at(p, px == 30 ? FONT_TITLE : fonts_make(px), lv_color_hex(color), x, baseline, t); }

static void build_ready(void)
{
    char pin[16];
    lv_obj_t *card = box(root_obj, 320, 320, lv_color_hex(CREAM));
    lv_obj_set_pos(card, 24, 112);
    lv_obj_set_style_radius(card, 28, 0);
    lv_obj_t *qr = lv_qrcode_create(card);
    lv_qrcode_set_size(qr, 264);
    lv_qrcode_set_dark_color(qr, lv_color_hex(DARK));
    lv_qrcode_set_light_color(qr, lv_color_hex(CREAM));
    lv_qrcode_update(qr, shown.address, (uint32_t)strlen(shown.address));
    lv_obj_center(qr);

    snprintf(pin, sizeof(pin), "%.3s %.3s", shown.pin, shown.pin + 3);
    text(root_obj, 26, CREAM, 380, 164, tr("Mã PIN"));
    text(root_obj, 72, skin_pick(0xffc15a, land()->ripe, 0xffd48a), 376, 244, pin);
    lv_obj_t *b = stage_button(root_obj, 376, 304, 320, 128, lv_color_hex(TILE), change_pin);
    text(b, 30, CREAM, 24, 58, tr("Đổi mã"));
    squeeze(text(b, 22, CREAM, 24, 96, tr("Mọi máy phải nhập lại")), 280);

    form_skin(b, PART_BTN);

    int x = city_on() ? 44 : 28;              /* nằm trong ô kính */
    squeeze(text(root_obj, 26, CREAM, x, 490, tr("Quét mã, hoặc gõ vào trình duyệt cùng mạng")), 692 - x);
    squeeze(text(root_obj, 42, CREAM, x, 546, shown.address), 692 - x);
}

static void build(void)
{
    lv_obj_clean(root_obj);
    bool ready = shown.address[0], bay = form_bay();
    if (ready) form_back(root_obj, FORM_WEB, (city_t){ .tint = 0x2468a6, .opa = 22 });
    else if (form_back(root_obj, FORM_FIELD, (city_t){ .clear = 720, .dim = 40 })) city_frost(24, 584, 672, 112, 30);
    header_btn(root_obj, 8, 8, "chevron-left", back);
    text(root_obj, 34, CREAM, 92, 63, tr("Trang web của panel"));
    if (ready) build_ready();
    else {
        const char *why = !shown.on ? tr("Đang tắt") : shown.state == WEB_FAILED ? tr("Không mở được") : shown.state == WEB_ON ? tr("Panel chưa có mạng") : tr("Đang mở");
        const char *more = !shown.on ? tr("Bật lên để xem panel từ điện thoại hoặc máy tính.") : shown.state == WEB_FAILED ? tr("Panel sẽ tự thử lại sau ít phút.")
                         : shown.state == WEB_ON ? tr("Nối Wi-Fi hoặc cắm dây mạng để có địa chỉ.") : tr("Chờ một chút.");
        text(root_obj, 56, CREAM, 28, bay ? 270 : 218, why);
        lv_obj_t *l = text(root_obj, 30, CREAM, 28, bay ? 330 : 270, more);
        lv_label_set_long_mode(l, LV_LABEL_LONG_WRAP);
        lv_obj_set_width(l, 664);
    }
    lv_obj_t *b = stage_button(root_obj, 24, 584, 672, 112, lv_color_hex(shown.on ? CREAM : TILE), toggle);
    uint32_t color = shown.on ? DARK : CREAM;
    text(b, 30, color, 28, 66, tr("Cho mở trang web"));
    lv_obj_align(text(b, 30, color, 0, 66, shown.on ? tr("Bật") : tr("Tắt")), LV_ALIGN_RIGHT_MID, -28, 0);
    form_skin(b, shown.on ? PART_MAIN : PART_BTN);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    view_t v;
    read_view(&v);
    if (!memcmp(&v, &shown, sizeof(v)) || finger_down()) return;
    shown = v;
    build();
}

static void create(lv_obj_t *root)
{
    root_obj = box(root, 720, 720, lv_color_hex(0x102f55));          /* root dùng chung cho mọi màn, đừng tô lên nó */
    lv_obj_set_style_radius(root_obj, 0, 0);
    lv_obj_set_style_text_color(root_obj, lv_color_hex(CREAM), 0);        /* nút quay lại lấy màu này */
    read_view(&shown);
    build();
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_web = { .create = create, .destroy = destroy, .ring = { 0x2b70ab, 0x8fd3ff } };
