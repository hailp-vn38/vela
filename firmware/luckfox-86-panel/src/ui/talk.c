/* Lớp thoại nổi trên mọi màn: lớp phủ tối, Orb và phụ đề. Chỉ hiện trong lúc thoại; chạm để ngắt lời hoặc kết thúc. */
#include "alert.h"
#include "answer.h"
#include "caption.h"
#include "demo.h"
#include "home.h"
#include "orb.h"
#include "screens.h"
#include "voice.h"
#include "widgets.h"
#include <string.h>

static const struct { uint32_t a, b; } LOOK[] = {
    [VOICE_IDLE]       = { 0x8fd3ff, 0xff8d5c },
    [VOICE_CONNECTING] = { 0x8fd3ff, 0xff8d5c },
    [VOICE_LISTENING]  = { 0x8fd3ff, 0xff8d5c },
    [VOICE_THINKING]   = { 0xa78bff, 0x8fd3ff },
    [VOICE_SPEAKING]   = { 0xff8d5c, 0xffc15a },
};

static lv_obj_t *cover, *orb, *you, *caption;
static uint32_t px[ORB_SIZE * ORB_SIZE];
static lv_image_dsc_t dsc;
static float up, amp, phase;
static voice_state_t state;
static uint32_t seen, first_id, ask_id, reply_id, last_frame;
static bool cut;                              /* vừa chạm để ngắt lời: bỏ luôn phụ đề */
static char asked[TEXT_MAX];

/* ---- đồng bộ với phiên thoại ---- */

/* keep: máy đọc xong nhưng phụ đề chậm hơn, để chữ chạy nốt tới khi có câu mới */
static void sync_lines(bool new_turn, bool keep)
{
    static voice_line_t lines[VOICE_LOG];
    int n = voice_lines(lines);
    if (new_turn) { first_id = n ? lines[n - 1].id : 0; asked[0] = 0; if (!keep) caption_clear(); }
    for (int i = 0; i < n; i++) {
        voice_line_t *l = &lines[i];
        if (l->id <= first_id) continue;
        for (char *c = l->text; (c = strpbrk(c, "\r\n\t")); ) *c = ' ';     /* khung chỉ có một dòng */
        if (l->from_user) {
            if (l->id != ask_id) { ask_id = l->id; caption_clear(); }
            lv_strcpy(asked, l->text);
            continue;
        }
        if (l->id != reply_id) { reply_id = l->id; caption_clear(); }
        caption_set(l->text);
    }
}

/* Màn tin tức có nút và chữ riêng lúc đọc: chỉ cho mượn Orb, không che, không chắn chạm */
static bool reading(void) { return voice_reading() >= 0 && !alert_active(); }

static void sync_state(voice_state_t s)
{
    bool was = state != VOICE_IDLE, on = s != VOICE_IDLE;
    bool new_turn = s != state && s <= VOICE_LISTENING;
    if (new_turn) answer_clear();
    sync_lines(new_turn, s == VOICE_LISTENING && !cut);
    if (new_turn) cut = false;
    state = s;
    show(you, on && !reading());
    show(caption, on && !reading());
    lv_label_set_text(you, s == VOICE_CONNECTING ? "Đang kết nối" : s == VOICE_LISTENING ? "" : asked);
    if (was == on) return;
    screensaver_hide();
    if (on) show(cover, true);
}

/* Lớp phủ: 35 % trên màn chính, 84 % trên màn khác, 0 khi màn hình đang trả lời bằng hình hoặc đọc bản tin */
static void sync_cover(void)
{
    static int shown_opa;
    if (reading()) lv_obj_remove_flag(cover, LV_OBJ_FLAG_CLICKABLE);
    else lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE);
    int opa = state == VOICE_IDLE || answer_active() || reading() || (screen_is(&screen_briefing) && !alert_active()) ? 0 : home_main() && !alert_active() ? 89 : 214;
    if (opa == shown_opa) return;
    shown_opa = opa;
    animate(cover, set_opa, lv_obj_get_style_bg_opa(cover, 0), opa, 250);
}

static void draw_orb(void)
{
    float dt = (float)LV_MIN(lv_tick_elaps(last_frame), 50) / 1000;
    last_frame = lv_tick_get();
    bool on = state != VOICE_IDLE;
    float want = !on ? 0 : state == VOICE_LISTENING || state == VOICE_SPEAKING ? 0.2f + 0.008f * (float)(demo_level() >= 0 ? demo_level() : voice_level()) : 0.14f;
    up += ((on ? 1.0f : 0) - up) * LV_MIN(1, dt * 7);
    amp += (want - amp) * LV_MIN(1, dt * 9);
    phase += dt * (state == VOICE_THINKING ? 4 : on ? 1.8f : 0.6f);
    if (!on && up < 0.01f) { up = 0; show(cover, false); return; }
    orb_render(px, up, amp, phase, state == VOICE_THINKING ? phase * 0.6f : -0.25f, LOOK[state].a, LOOK[state].b);
    lv_obj_set_y(orb, (int32_t)(780 - 240 * up) - ORB_SIZE / 2);
    lv_obj_invalidate(orb);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    uint32_t v = voice_version();
    if (v != seen) {
        seen = v;
        sync_state(voice_get(NULL, 0));
        if (voice_link(NULL, 0) == LINK_CODE && !screen_is(&screen_code)) screen_open(&screen_code);
    }
    sync_cover();
    if (state != VOICE_IDLE) lv_display_trigger_activity(NULL);      /* đang thoại: không hiện màn chờ */
    if (!lv_obj_has_flag(cover, LV_OBJ_FLAG_HIDDEN)) draw_orb();
}

/* Phụ đề chạy theo từng khung hình của màn, không theo nhịp 20 ms của tick() */
static void frame(lv_timer_t *t) { (void)t; if (state != VOICE_IDLE) caption_step(state == VOICE_LISTENING); }

void talk_call(void)
{
    cut = state == VOICE_SPEAKING;
    if (!demo_call()) voice_tap();
}
static void tap(lv_event_t *e) { (void)e; if (state != VOICE_IDLE) talk_call(); }

void talk_init(void)
{
    lv_color_t ink = lv_color_hex(0xfff3e2);
    cover = box(lv_layer_top(), 720, 720, lv_color_hex(0x0b0920));
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_set_style_bg_opa(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, tap, LV_EVENT_CLICKED, NULL);

    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_ARGB8888, .w = ORB_SIZE, .h = ORB_SIZE, .stride = ORB_SIZE * 4 },
                            .data_size = sizeof(px), .data = (uint8_t *)px };
    orb = lv_image_create(cover);
    lv_image_set_src(orb, &dsc);
    lv_obj_set_pos(orb, 360 - ORB_SIZE / 2, 720);

    you = text_at(cover, FONT_BODY, ink, 60, 643, "");
    lv_obj_set_style_text_opa(you, 199, 0);   /* 78 % */
    lv_obj_set_style_text_align(you, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(you, LV_LABEL_LONG_DOT);
    lv_obj_set_size(you, CAPTION_W, FONT_BODY->line_height);

    caption = caption_create(cover, 60, 654, ink);
    lv_timer_create(tick, 20, NULL);
    lv_timer_create(frame, 5, NULL);
}
