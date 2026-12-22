/* Lớp thoại nổi trên mọi màn: lớp phủ tối, Orb và phụ đề. Chỉ hiện trong lúc thoại; chạm để ngắt lời hoặc kết thúc. */
#include "answer.h"
#include "demo.h"
#include "orb.h"
#include "screens.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define CLIP_W 600
#define WORD_MS 270                           /* server không gửi mốc từng chữ: ước lượng nhịp đọc */
#define CATCH_UP_MS 90                        /* câu mới đã tới mà chữ câu cũ còn chưa hiện hết */
#define TAIL 120                              /* số byte cuối đủ lấp đầy khung phụ đề */
#define NOTICE_MS 60000                       /* chạm để tắt sớm */

static const struct { uint32_t a, b; } LOOK[] = {
    [VOICE_IDLE]       = { 0x8fd3ff, 0xff8d5c },
    [VOICE_CONNECTING] = { 0x8fd3ff, 0xff8d5c },
    [VOICE_LISTENING]  = { 0x8fd3ff, 0xff8d5c },
    [VOICE_THINKING]   = { 0xa78bff, 0x8fd3ff },
    [VOICE_SPEAKING]   = { 0xff8d5c, 0xffc15a },
};

static lv_obj_t *cover, *orb, *you, *clip, *run, *notice, *notice_lbl;
static uint32_t px[ORB_SIZE * ORB_SIZE];
static lv_image_dsc_t dsc;
static float up, amp, phase;
static voice_state_t state;
static uint32_t seen, first_id, reply_id, last_frame, word_at, notice_at;
static char reply[TEXT_MAX], asked[TEXT_MAX];
static size_t from, shown, sentence;          /* phần reply đang nằm trong khung; chỗ bắt đầu câu mới nhất */

static void show(lv_obj_t *o, bool on)
{
    if (on) lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

static void set_opa(void *o, int32_t v) { lv_obj_set_style_bg_opa(o, (lv_opa_t)v, 0); }
static void slide(void *o, int32_t x) { lv_obj_set_x(o, x); }

static void animate(lv_obj_t *o, lv_anim_exec_xcb_t cb, int32_t a, int32_t b, uint32_t ms)
{
    lv_anim_t an;
    lv_anim_init(&an);
    lv_anim_set_var(&an, o);
    lv_anim_set_exec_cb(&an, cb);
    lv_anim_set_values(&an, a, b);
    lv_anim_set_duration(&an, ms);
    lv_anim_start(&an);
}

/* ---- phụ đề: chữ hiện dần từ trái sang phải, tràn khung thì cả dòng trượt sang trái ---- */

/* Đặt chữ reply[from..shown) và trả về vị trí x để chữ cuối nằm trong khung */
static int32_t set_run(void)
{
    static char text[TEXT_MAX];
    snprintf(text, sizeof(text), "%.*s", (int)(shown - from), reply + from);
    lv_label_set_text(run, text);
    lv_obj_update_layout(run);
    return LV_MIN(0, CLIP_W - lv_obj_get_width(run));
}

static void clear_run(void)
{
    reply[0] = 0;
    from = shown = sentence = 0;
    lv_anim_delete(run, slide);
    lv_obj_set_x(run, 0);
    set_run();
}

static void next_word(void)
{
    if (shown - from > 2 * TAIL) {            /* bỏ phần đã trôi khỏi khung */
        from = shown - TAIL;
        while (from < shown && reply[from] != ' ') from++;
        from++;
    }
    int32_t start = set_run();
    while (reply[shown] == ' ') shown++;
    while (reply[shown] && reply[shown] != ' ') shown++;
    int32_t end = set_run();
    lv_anim_delete(run, slide);
    if (start == end) lv_obj_set_x(run, end);
    else animate(run, slide, start, end, WORD_MS);
}

static void run_caption(void)
{
    if (!reply[shown] || lv_tick_elaps(word_at) < (shown < sentence ? CATCH_UP_MS : WORD_MS)) return;
    word_at = lv_tick_get();
    next_word();
}

/* ---- đồng bộ với phiên thoại ---- */

static void sync_lines(bool new_turn)
{
    static voice_line_t lines[VOICE_LOG];
    int n = voice_lines(lines);
    if (new_turn) { first_id = n ? lines[n - 1].id : 0; asked[0] = 0; clear_run(); }
    for (int i = 0; i < n; i++) {
        const voice_line_t *l = &lines[i];
        if (l->id <= first_id) continue;
        if (l->from_user) { lv_strcpy(asked, l->text); continue; }
        if (l->id != reply_id) { reply_id = l->id; clear_run(); }
        if (!strcmp(reply, l->text)) continue;
        sentence = strlen(reply);
        lv_strcpy(reply, l->text);
    }
}

static void sync_state(voice_state_t s)
{
    bool was = state != VOICE_IDLE, on = s != VOICE_IDLE;
    bool new_turn = s != state && s <= VOICE_LISTENING;
    if (new_turn) answer_clear();
    sync_lines(new_turn);
    state = s;
    lv_label_set_text(you, s == VOICE_CONNECTING ? "Đang kết nối" : s == VOICE_LISTENING ? "Đang nghe" : asked);
    if (was == on) return;
    screensaver_hide();
    show(you, on);
    show(clip, on);
    if (on) show(cover, true);
}

static void sync_notice(void)
{
    char text[256];
    bool on = voice_get(text, sizeof(text)) == VOICE_IDLE && text[0];
    show(notice, on);
    if (!on) return;
    lv_label_set_text(notice_lbl, text);
    notice_at = lv_tick_get();
    screensaver_hide();
    lv_display_trigger_activity(NULL);
}

/* Lớp phủ: 35 % trên màn chính, 84 % trên màn khác, 0 khi màn hình đang trả lời bằng hình */
static void sync_cover(void)
{
    static int shown_opa;
    int opa = state == VOICE_IDLE || answer_active() ? 0 : screen_is(&screen_home) ? 89 : 214;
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
        sync_notice();
        if (voice_link(NULL, 0) == LINK_CODE && !screen_is(&screen_code)) screen_open(&screen_code);
    }
    sync_cover();
    if (state != VOICE_IDLE) lv_display_trigger_activity(NULL);      /* đang thoại: không hiện màn chờ */
    if (state == VOICE_SPEAKING) run_caption();
    if (!lv_obj_has_flag(cover, LV_OBJ_FLAG_HIDDEN)) draw_orb();
    if (!lv_obj_has_flag(notice, LV_OBJ_FLAG_HIDDEN) && lv_tick_elaps(notice_at) > NOTICE_MS) show(notice, false);
}

void talk_call(void) { if (!demo_call()) voice_tap(); }
static void tap(lv_event_t *e) { (void)e; if (state != VOICE_IDLE) talk_call(); }
static void close_notice(lv_event_t *e) { (void)e; show(notice, false); }

static void create_notice(void)
{
    notice = box(lv_layer_top(), 672, LV_SIZE_CONTENT, lv_color_hex(0x0b0920));
    lv_obj_set_style_radius(notice, 28, 0);
    lv_obj_set_style_pad_all(notice, 28, 0);
    lv_obj_align(notice, LV_ALIGN_BOTTOM_MID, 0, -24);
    lv_obj_add_flag(notice, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(notice, close_notice, LV_EVENT_CLICKED, NULL);
    notice_lbl = lbl(notice, FONT_TITLE, lv_color_hex(0xffc15a), 0, 0, "");
    lv_obj_set_width(notice_lbl, 616);
    lv_obj_set_style_text_align(notice_lbl, LV_TEXT_ALIGN_CENTER, 0);
}

void talk_init(void)
{
    lv_color_t ink = lv_color_hex(0xfff3e2);
    create_notice();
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
    lv_obj_set_size(you, CLIP_W, FONT_BODY->line_height);

    clip = lv_obj_create(cover);
    lv_obj_remove_style_all(clip);
    lv_obj_set_pos(clip, 60, 654);
    lv_obj_set_size(clip, CLIP_W, 42);
    lv_obj_remove_flag(clip, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    run = text_at(clip, FONT_TITLE, ink, 0, 32, "");
    lv_timer_create(tick, 20, NULL);
}
