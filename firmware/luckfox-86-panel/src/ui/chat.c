/* Màn chính: hội thoại ở trên, nút micro lớn ở dưới */
#include "screens.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"

#define BTN 148

static lv_obj_t *list, *hello, *state_lbl, *btn, *mic_icon, *stop_icon, *spin;
static lv_obj_t *last_text;
static uint32_t last_id, seen;
static lv_timer_t *timer;

static const struct { const char *text; uint32_t color; } LOOK[] = {
    [VOICE_IDLE]       = { "Chạm để nói",                    0x38bdf8 },
    [VOICE_CONNECTING] = { "Đang kết nối…",                  0x8a93b8 },
    [VOICE_LISTENING]  = { "Đang nghe · chạm để kết thúc",   0x4ade80 },
    [VOICE_THINKING]   = { "Đang nghĩ…",                     0xfbbf24 },
    [VOICE_SPEAKING]   = { "Đang trả lời · chạm để ngắt",    0xa78bfa },
};

static void show(lv_obj_t *o, bool on)
{
    if (on) lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

static void add_bubble(const voice_line_t *l)
{
    lv_obj_t *row = lv_obj_create(list);
    lv_obj_remove_style_all(row);
    lv_obj_set_size(row, 680, LV_SIZE_CONTENT);
    lv_obj_remove_flag(row, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_t *b = box(row, LV_SIZE_CONTENT, LV_SIZE_CONTENT, l->from_user ? lv_color_hex(0x1d4ed8) : C_PANEL2);
    lv_obj_set_style_pad_all(b, 18, 0);
    lv_obj_align(b, l->from_user ? LV_ALIGN_TOP_RIGHT : LV_ALIGN_TOP_LEFT, 0, 0);
    last_text = lbl(b, FONT_BODY, C_TEXT, 0, 0, l->text);
    lv_label_set_long_mode(last_text, LV_LABEL_LONG_WRAP);
    lv_obj_set_style_max_width(last_text, 540, 0);
    lv_obj_set_style_text_line_space(last_text, 6, 0);
    last_id = l->id;
}

static void sync_lines(void)
{
    static voice_line_t lines[VOICE_LOG];
    int n = voice_lines(lines);
    for (int i = 0; i < n; i++) {
        if (lines[i].id > last_id) add_bubble(&lines[i]);
        else if (lines[i].id == last_id) lv_label_set_text(last_text, lines[i].text);
    }
    while (lv_obj_get_child_count(list) > VOICE_LOG) lv_obj_delete(lv_obj_get_child(list, 0));
    show(hello, n == 0);
    lv_obj_update_layout(list);
    lv_obj_scroll_to_y(list, LV_COORD_MAX, LV_ANIM_OFF);
}

static void sync_state(void)
{
    char notice[256];
    voice_state_t s = voice_get(notice, sizeof(notice));
    bool err = s == VOICE_IDLE && notice[0];
    lv_label_set_text(state_lbl, err ? notice : s == VOICE_IDLE && voice_wake_enabled() ? "Nói \"" WAKE_WORD "\" hoặc chạm" : LOOK[s].text);
    lv_obj_set_style_text_color(state_lbl, err ? C_WARN : C_TEXT, 0);
    lv_obj_set_style_bg_color(btn, lv_color_hex(LOOK[s].color), 0);
    show(spin, s == VOICE_CONNECTING || s == VOICE_THINKING);
    show(stop_icon, s == VOICE_SPEAKING);
    show(mic_icon, s != VOICE_SPEAKING);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (voice_get(NULL, 0) != VOICE_IDLE) lv_display_trigger_activity(NULL);   /* đang trò chuyện: không hiện màn chờ */
    uint32_t v = voice_version();
    if (v == seen) return;
    seen = v;
    sync_lines();
    sync_state();
}

static void tap(lv_event_t *e) { (void)e; voice_tap(); }

static lv_obj_t *part(lv_obj_t *p, int w, int h, int y, int radius)
{
    lv_obj_t *o = box(p, w, h, lv_color_hex(0x0b1020));
    lv_obj_set_style_radius(o, radius, 0);
    lv_obj_align(o, LV_ALIGN_TOP_MID, 0, y);
    return o;
}

/* Bộ icon cắt gọn không có micro: vẽ bằng hình cơ bản */
static lv_obj_t *draw_mic(lv_obj_t *p)
{
    lv_obj_t *m = lv_obj_create(p);
    lv_obj_remove_style_all(m);
    lv_obj_set_size(m, 60, 80);
    lv_obj_remove_flag(m, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    part(m, 26, 46, 0, 13);
    lv_obj_t *arc = lv_arc_create(m);
    lv_obj_remove_style_all(arc);
    lv_obj_set_size(arc, 50, 50);
    lv_obj_align(arc, LV_ALIGN_TOP_MID, 0, 11);
    lv_arc_set_bg_angles(arc, 0, 180);
    lv_obj_set_style_arc_width(arc, 6, 0);
    lv_obj_set_style_arc_color(arc, lv_color_hex(0x0b1020), 0);
    lv_obj_remove_flag(arc, LV_OBJ_FLAG_CLICKABLE);
    part(m, 6, 14, 60, 0);
    part(m, 32, 6, 73, 3);
    for (uint32_t i = 0; i < lv_obj_get_child_count(m); i++) lv_obj_remove_flag(lv_obj_get_child(m, (int32_t)i), LV_OBJ_FLAG_CLICKABLE);
    lv_obj_center(m);
    return m;
}

static void create(lv_obj_t *root)
{
    list = lv_obj_create(root);
    lv_obj_remove_style_all(list);
    lv_obj_set_pos(list, 0, STATUS_H);
    lv_obj_set_size(list, 720, 430);
    lv_obj_set_style_pad_all(list, 20, 0);
    lv_obj_set_style_pad_row(list, 14, 0);
    lv_obj_set_flex_flow(list, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);

    hello = lbl(root, FONT_BIG, C_DIM, 0, 0, "Xin chào!\nTôi giúp gì được cho bạn?");
    lv_obj_set_style_text_align(hello, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_align(hello, LV_ALIGN_TOP_MID, 0, 210);

    state_lbl = lbl(root, FONT_SMALL, C_TEXT, 0, 0, "");
    lv_obj_set_width(state_lbl, 660);
    lv_obj_set_style_text_align(state_lbl, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_align(state_lbl, LV_ALIGN_BOTTOM_MID, 0, -188);

    btn = box(root, BTN, BTN, C_ACCENT);
    lv_obj_set_style_radius(btn, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_opa(btn, LV_OPA_80, LV_STATE_PRESSED);
    lv_obj_align(btn, LV_ALIGN_BOTTOM_MID, 0, -22);
    lv_obj_add_flag(btn, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(btn, tap, LV_EVENT_CLICKED, NULL);
    mic_icon = draw_mic(btn);
    stop_icon = lbl(btn, &lv_font_montserrat_48, lv_color_hex(0x0b1020), 0, 0, LV_SYMBOL_STOP);
    lv_obj_center(stop_icon);
    spin = lv_spinner_create(root);
    lv_obj_set_size(spin, BTN + 24, BTN + 24);
    lv_obj_align_to(spin, btn, LV_ALIGN_CENTER, 0, 0);
    lv_obj_set_style_arc_width(spin, 6, 0);
    lv_obj_set_style_arc_width(spin, 6, LV_PART_INDICATOR);
    lv_obj_set_style_arc_color(spin, C_LINE, 0);
    lv_obj_set_style_arc_color(spin, C_TEXT, LV_PART_INDICATOR);
    lv_obj_remove_flag(spin, LV_OBJ_FLAG_CLICKABLE);

    last_id = 0;
    seen = (uint32_t)-1;
    timer = lv_timer_create(tick, 50, NULL);
    tick(NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_chat = { .create = create, .destroy = destroy };
