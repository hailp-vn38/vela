#include "setup.h"
#include "device.h"
#include "form.h"
#include "lang.h"
#include "lang_switch.h"
#include "screens.h"
#include "stage.h"
#include "voice.h"
#include "widgets.h"
#include <string.h>

extern const unsigned char setup_hello_data[], setup_code_data[], scene_day_data[];
extern const size_t setup_hello_size, setup_code_size, scene_day_size;

static bool running;
static lv_timer_t *timer;
static lv_obj_t *code_lbl[2];

bool setup_running(void) { return running; }

bool setup_needed(void)
{
    char addr[SERVER_MAX];
    server_address(addr, sizeof(addr));
    return !addr[0];
}

static void stop_timer(void) { lv_timer_delete(timer); }

static void wide_button(lv_obj_t *root, const char *text, lv_event_cb_t cb)
{
    lv_obj_t *b = stage_button(root, 24, 592, 672, 104, lv_color_hex(0xffc15a), cb);
    lv_obj_set_style_radius(b, 36, 0);
    lv_obj_center(lbl(b, fonts_make(36), lv_color_hex(0x1a1530), 0, 0, text));
    form_skin(b, PART_MAIN);
}

/* ---- Xin chào ---- */

static void start(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }

static void create_hello(lv_obj_t *root)
{
    running = true;
    if (form_bay()) stage_backdrop(root, setup_hello_data, setup_hello_size);
    form_back(root, FORM_HELLO, (city_t){ .clear = 720, .dim = 30 });
    stage_title(root, 144, 36, 210, tr("Xin chào"));
    stage_text(root, 42, 291, tr("Mình cần Wi-Fi và địa chỉ server\nđể bắt đầu."));
    lang_switch(root, 544, 24);
    wide_button(root, tr("Bắt đầu"), start);
}

const screen_t screen_hello = { .create = create_hello };

/* ---- Mã đăng ký: tự sang màn Xong khi server nhận thiết bị ---- */

static void leave_code(lv_event_t *e) { (void)e; screen_open(running ? &screen_server : &screen_home); }

static void show_code(void)
{
    char code[32], part[32];
    voice_link_t l = voice_link(code, sizeof(code));
    if (l == LINK_OK) { screen_open(&screen_done); return; }
    if (l != LINK_CODE) return;
    int half = ((int)strlen(code) + 1) / 2;
    lv_snprintf(part, sizeof(part), "%.*s", half, code);
    lv_label_set_text(code_lbl[0], part);
    lv_label_set_text(code_lbl[1], code + half);
}

static void code_tick(lv_timer_t *t)
{
    (void)t;
    static uint32_t seen;
    lv_display_trigger_activity(NULL);        /* còn phải nhìn mã: không bật màn chờ */
    if (voice_version() == seen) return;
    seen = voice_version();
    show_code();
}

static void create_code(lv_obj_t *root)
{
    if (form_bay()) stage_backdrop(root, setup_code_data, setup_code_size);
    form_back(root, FORM_CODE, (city_t){ .clear = 720, .dim = 46 });
    for (int i = 0; i < 2; i++) {
        code_lbl[i] = text_at(root, fonts_make(318), STAGE_INK, 30, 254 + 240 * i, "");
        lv_obj_set_style_text_letter_space(code_lbl[i], -10, 0);
    }
    stage_text(root, 40, 625, tr("Mở trang quản trị, chọn Agent rồi nhập\nmã này. Mình sẽ tự vào tiếp."));
    lv_obj_t *touch = lv_obj_create(root);
    lv_obj_remove_style_all(touch);
    lv_obj_set_size(touch, 720, 720);
    lv_obj_add_event_cb(touch, leave_code, LV_EVENT_CLICKED, NULL);
    show_code();
    timer = lv_timer_create(code_tick, 200, NULL);
}

static void destroy_code(void)
{
    stop_timer();
    voice_check(false);
}

const screen_t screen_code = { .create = create_code, .destroy = destroy_code };

/* ---- Xong rồi: bấm nút, hoặc cứ gọi luôn ---- */

static void go_home(lv_event_t *e) { (void)e; screen_open(&screen_home); }

static void done_tick(lv_timer_t *t)
{
    (void)t;
    if (voice_get(NULL, 0) != VOICE_IDLE) screen_open(&screen_home);
}

static void create_done(lv_obj_t *root)
{
    running = false;
    if (form_bay()) stage_backdrop(root, scene_day_data, scene_day_size);
    form_back(root, FORM_DONE, (city_t){ .clear = 720, .dim = 22 });
    stage_title(root, 144, 36, 210, tr("Xong rồi"));
    stage_text(root, 42, 291, voice_wake_enabled() ? tr("Gọi thử nhé:\n\"Alexa, mấy giờ rồi?\"") : tr("Muốn gọi mình, bạn bấm\nmicro ở góc trên nhé."));
    wide_button(root, tr("Về màn chính"), go_home);
    timer = lv_timer_create(done_tick, 200, NULL);
}

const screen_t screen_done = { .create = create_done, .destroy = stop_timer };
