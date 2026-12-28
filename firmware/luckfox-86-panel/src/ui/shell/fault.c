#include "fault.h"
#include "alert.h"
#include "city.h"
#include "device.h"
#include "home.h"
#include "land.h"
#include "lang.h"
#include "screens.h"
#include "stage.h"
#include "sysinfo.h"
#include "voice.h"
#include "widgets.h"
#include "wifi.h"

#define HIGH FAULT_HIGH                            /* đỉnh quầng Orb khi sóng cao, sóng thấp */
#define LOW 442
#define HIGH_MS 60000
#define LOW_MS 8000
#define RISE_MS 600

extern const unsigned char wave_back_data[], wave_front_data[];
extern const size_t wave_back_size, wave_front_size;

typedef struct { const char *icon, *title, *text, *button; void (*act)(void); } look_t;

static void open_wifi(void) { screen_open(&screen_wifi); }
static void open_server(void) { screen_open(&screen_server); }

/* text = NULL: ghép lúc hiện, xem detail(). Không có nút là sóng thấp */
static const look_t LOOK[] = {
    [FAULT_NO_WIFI]   = { "wifi-off", "Mất Wi-Fi", "Panel đang không có mạng.", "Chọn Wi-Fi", open_wifi },
    [FAULT_NO_SERVER] = { "server-off", "Không gọi được server", NULL, "Thử lại", talk_call },
    [FAULT_DENIED]    = { "lock", "Server chưa nhận panel này", NULL, "Thử lại", talk_call },
    [FAULT_ADDRESS]   = { "server-off", "Chưa có địa chỉ server", "Panel chưa biết gọi tới đâu.", "Đặt địa chỉ", open_server },
    [FAULT_REFUSED]   = { "server-off", "Không mở được phiên thoại", NULL, "Thử lại", talk_call },
    [FAULT_LOST]      = { "connection", "Vừa bị ngắt giữa chừng", "Bạn gọi lại nhé.", NULL, NULL },
    [FAULT_MIC]       = { "microphone-off", "Micro không thu được tiếng", "Rút điện panel rồi cắm lại nhé.", NULL, NULL },
};

static lv_obj_t *cover, *wave;
static const look_t *look;                    /* NULL: không báo gì, hoặc sóng đang rút */
static uint32_t shown_at;

static void set_y(void *o, int32_t y) { lv_obj_set_y(o, y); }

static void gone(lv_anim_t *a)
{
    (void)a;
    lv_obj_clean(cover);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
}

static lv_anim_t *ease(lv_obj_t *o, lv_anim_exec_xcb_t cb, int32_t from, int32_t to)
{
    lv_anim_t *a = animate(o, cb, from, to, RISE_MS);
    lv_anim_set_path_cb(a, lv_anim_path_ease_out);
    return a;
}

static void detail(voice_fault_t f, char *out, size_t cap)
{
    char addr[SERVER_MAX];
    server_address(addr, sizeof(addr));
    if (f == FAULT_NO_SERVER) lv_snprintf(out, cap, tr("%s không trả lời."), addr);
    else if (f == FAULT_DENIED) lv_snprintf(out, cap, tr("Thêm Device ID này trong trang quản trị:\n%s"), device_id());
    else voice_get(out, cap);
}

static void close_wave(void)
{
    if (!look) return;
    look = NULL;
    ease(cover, set_opa, lv_obj_get_style_bg_opa(cover, 0), 0);
    lv_anim_set_completed_cb(ease(wave, set_y, lv_obj_get_y(wave), 720), gone);
}

static void tap(lv_event_t *e) { (void)e; close_wave(); }

static void press(lv_event_t *e)
{
    (void)e;
    if (!look) return;
    void (*act)(void) = look->act;
    close_wave();
    act();
}

/* Dải đỉnh sóng, và phần thân bên dưới nó */
static void water(lv_obj_t *wave, const unsigned char *png, size_t size, int y, int h, uint32_t color)
{
    lv_obj_t *top = stage_picture(wave, png, size, true);
    lv_obj_set_y(top, y);
    lv_obj_set_style_image_recolor(top, lv_color_hex(color), 0);
    lv_obj_set_style_image_recolor_opa(top, LV_OPA_COVER, 0);
    lv_obj_t *body = box(wave, 720, 720, lv_color_hex(color));
    lv_obj_set_style_radius(body, 0, 0);
    lv_obj_set_y(body, y + h);
    lv_obj_remove_flag(body, LV_OBJ_FLAG_CLICKABLE);
}

/* Ruộng bậc thang: một bờ ruộng đỏ, mép quanh y */
static void bank(lv_obj_t *wave, int y, int i, uint32_t color, uint32_t line)
{
    lv_obj_t *body = box(wave, 720, 720, lv_color_hex(color));
    lv_obj_set_style_radius(body, 0, 0);
    lv_obj_set_y(body, y + LAND_EDGE / 2);
    lv_obj_remove_flag(body, LV_OBJ_FLAG_CLICKABLE);
    for (int k = 0; k < 2; k++) {
        lv_obj_t *edge = lv_image_create(wave);
        lv_image_set_src(edge, land_strip(i, k));
        lv_obj_set_y(edge, y - LAND_EDGE / 2);
        lv_obj_set_style_image_recolor(edge, lv_color_hex(k ? line : color), 0);
        lv_obj_set_style_image_recolor_opa(edge, LV_OPA_COVER, 0);
    }
}

/* Thành phố: tấm kính đỏ, mép trên là vệt sáng. Tô đặc để lúc trượt lên không phải trộn với nền */
static void pane(lv_obj_t *wave)
{
    lv_obj_t *body = box(wave, 720, 720 - 62, lv_color_hex(0xa82f38));
    lv_obj_set_style_radius(body, 0, 0);
    lv_obj_set_style_bg_grad_color(body, lv_color_hex(0x7c222e), 0);
    lv_obj_set_style_bg_grad_dir(body, LV_GRAD_DIR_VER, 0);
    lv_obj_set_style_border_width(body, 3, 0);
    lv_obj_set_style_border_side(body, LV_BORDER_SIDE_TOP, 0);
    lv_obj_set_style_border_color(body, lv_color_hex(0xffb3a8), 0);
    lv_obj_set_y(body, 61);
    lv_obj_remove_flag(body, LV_OBJ_FLAG_CLICKABLE);
}

void fault_button(lv_obj_t *b, bool main)
{
    bool city = city_on();
    lv_obj_set_style_bg_color(b, main ? city ? lv_color_white() : STAGE_INK : city ? lv_color_hex(0xa65a62) : lv_color_hex(0x7d2430), 0);
    if (main || !city) return;
    lv_obj_set_style_outline_width(b, 2, 0);
    lv_obj_set_style_outline_pad(b, -2, 0);
    lv_obj_set_style_outline_color(b, lv_color_hex(0xc99ba0), 0);
}

static lv_obj_t *disc(lv_obj_t *wave, int size, int y, lv_color_t color, lv_opa_t opa)
{
    lv_obj_t *o = box(wave, size, size, color);
    lv_obj_set_style_radius(o, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_opa(o, opa, 0);
    lv_obj_set_pos(o, 360 - size / 2, y);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

static lv_obj_t *centered(lv_obj_t *l, int w)
{
    lv_obj_set_width(l, w);
    lv_obj_set_x(l, (720 - w) / 2);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    return l;
}

lv_obj_t *fault_wave(lv_obj_t *cover, int top, const char *sign, const char *name, const char *text)
{
    lv_obj_t *wave = lv_obj_create(cover);
    lv_obj_remove_style_all(wave);
    lv_obj_set_size(wave, 720, 720 - top);
    lv_obj_remove_flag(wave, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    bool city = city_on();
    if (city) pane(wave);
    else if (land_on()) bank(wave, 48, 0, 0x7d2430, 0x4a141d);
    else water(wave, wave_back_data, wave_back_size, 35, 30, 0x7d2430);
    disc(wave, 124, 0, city ? lv_color_hex(0xff5a55) : STAGE_INK, city ? 64 : 56);        /* quầng 22 % */
    lv_obj_t *lamp = disc(wave, 96, 14, city ? lv_color_white() : STAGE_INK, LV_OPA_COVER);
    if (city) {
        lv_obj_set_style_border_width(lamp, 3, 0);
        lv_obj_set_style_border_color(lamp, lv_color_hex(0xff8a80), 0);
    } else if (land_on()) bank(wave, 100, 1, 0xb23a35, 0x7d2430);
    else water(wave, wave_front_data, wave_front_size, 85, 26, 0xc23a3f);
    lv_obj_t *icon = lbl(wave, icon_font(46), lv_color_hex(city ? 0x8c2530 : 0x1a1530), 0, 0, icon_utf8(sign));
    lv_obj_align(icon, LV_ALIGN_TOP_MID, 0, (city ? 62 : 52) - icon_font(46)->line_height / 2);
    lv_obj_t *title = centered(text_at(wave, fonts_make(48), STAGE_INK, 0, 167, name), 720);
    lv_obj_set_style_text_letter_space(title, -1, 0);
    squeeze(title, 680);
    lv_obj_t *t = centered(squeeze(text_at(wave, fonts_make(28), STAGE_INK, 0, 210, text), 640), 640);
    const lv_font_t *font = lv_obj_get_style_text_font(t, 0);
    lv_obj_set_style_text_line_space(t, 36 - font->line_height, 0);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_height(t, 36 + font->line_height);
    return wave;
}

static void open_wave(voice_fault_t f)
{
    char text[256];
    look = &LOOK[f];
    lv_anim_delete(wave, set_y);
    lv_obj_clean(cover);
    int top = look->button ? HIGH : LOW;
    if (look->text) lv_snprintf(text, sizeof(text), "%s", tr(look->text));
    else detail(f, text, sizeof(text));
    wave = fault_wave(cover, top, look->icon, tr(look->title), text);
    if (look->button) {
        lv_obj_t *b = stage_button(wave, 24, 592 - top, 672, 104, STAGE_INK, press);
        fault_button(b, true);
        lv_obj_set_style_radius(b, 36, 0);
        lv_obj_center(lbl(b, fonts_make(36), lv_color_hex(0x1a1530), 0, 0, tr(look->button)));
    }
    lv_obj_remove_flag(cover, LV_OBJ_FLAG_HIDDEN);
    ease(cover, set_opa, 0, home_main() && !alert_active() ? 89 : 214);
    ease(wave, set_y, 720, top);
    shown_at = lv_tick_get();
    screensaver_hide();
}

static void tick(lv_timer_t *t)
{
    static uint32_t seen;
    (void)t;
    uint32_t id;
    voice_fault_t f = voice_fault(&id);
    if (f == FAULT_NONE || voice_get(NULL, 0) != VOICE_IDLE) { close_wave(); return; }
    if (id != seen) {
        char ip[20];
        seen = id;
        if (f == FAULT_NO_SERVER && !wifi_link(NULL, 0, NULL) && !sysinfo_ip("eth0", ip, sizeof(ip))) f = FAULT_NO_WIFI;
        open_wave(f);
    }
    if (!look) return;
    lv_display_trigger_activity(NULL);
    if (lv_tick_elaps(shown_at) > (look->button ? HIGH_MS : LOW_MS)) close_wave();
}

bool fault_active(void) { return look != NULL; }

void fault_init(void)
{
    cover = box(lv_layer_top(), 720, 720, lv_color_hex(0x0b0920));
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_set_style_bg_opa(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, tap, LV_EVENT_CLICKED, NULL);
    lv_timer_create(tick, 50, NULL);
}
