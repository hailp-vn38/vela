/* Một tin: ảnh, tiêu đề, tóm tắt. Vuốt ngang hoặc chạm góc giấy gấp để sang tin khác.
 * Lúc đọc thành tiếng thì nền tối, màn tự lật theo tin đang đọc; Orb do lớp thoại vẽ. Thiết kế: docs/giao-dien.md */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "news_parts.h"
#include "screens.h"
#include "voice.h"

#define SLIDE_MS 220
#define TURN 90                               /* kéo quá chừng này thì sang tin khác */
#define FOLD 96
#define PEN 0x1a1530
#define PAPER 0xfff3e2

typedef struct { lv_obj_t *o; int topic, item; bool waiting; uint8_t *px; lv_image_dsc_t dsc; } sheet_t;

static lv_obj_t *stage, *mic_btn;
static lv_timer_t *timer;
static sheet_t sheets[2], *cur = &sheets[0], *side = &sheets[1];      /* side: tờ đang trượt vào */
static int side_dir;                          /* 1: từ bên phải; -1: từ bên trái; 0: không có */
static bool moved, sliding;
static int from_x, start_topic, start_item;
static struct { int topic, item; } queue[READ_MAX];
static int queued, reading;                   /* reading: tin thứ mấy trong queue đang đọc, -1 = không đọc */

/* ---- đọc thành tiếng ---- */

static bool start_reading(void)
{
    static char text[READ_MAX][SPEAK_MAX];
    for (int i = 0; i < queued; i++) news_speech(&news.topic[queue[i].topic].item[queue[i].item], text[i], SPEAK_MAX);
    return voice_read(text, queued);
}

static void hear(lv_event_t *e)
{
    (void)e;
    if (moved || sliding) return;
    queued = 0;
    for (int i = cur->item; i < news.topic[cur->topic].count; i++) { queue[queued].topic = cur->topic; queue[queued++].item = i; }
    start_reading();
}

static void stop(lv_event_t *e) { (void)e; voice_read_stop(); }
static void skip(lv_event_t *e) { (void)e; voice_read_skip(); }

/* ---- dựng một tờ ---- */

static void turn(int topic, int item, int dir);

static void back(lv_event_t *e) { (void)e; if (!moved) screen_open(&screen_news); }

static void after(const sheet_t *s, int *topic, int *item)            /* tin sau; hết chủ đề thì sang chủ đề kế */
{
    bool more = s->item + 1 < news.topic[s->topic].count;
    *topic = more ? s->topic : (s->topic + 1) % news.count;
    *item = more ? s->item + 1 : 0;
}

static void fold_tap(lv_event_t *e)
{
    (void)e;
    int topic, item;
    if (moved || sliding) return;
    after(cur, &topic, &item);
    turn(topic, item, 1);
}

static void draw_fold(lv_event_t *e)          /* góc giấy lật lên, lộ màu của tờ sau */
{
    uint32_t next = (uint32_t)(uintptr_t)lv_event_get_user_data(e);
    lv_layer_t *l = lv_event_get_layer(e);
    lv_area_t o;
    lv_obj_get_coords(lv_event_get_target_obj(e), &o);
    int x = o.x2 + 1 - FOLD, y = o.y2 + 1 - FOLD;
    lv_draw_rect_dsc_t r;
    lv_draw_rect_dsc_init(&r);
    r.bg_color = lv_color_hex(news_night() ? 0xa99f93 : PAPER);
    r.radius = 22;
    lv_area_t a = { x, y, x + FOLD + 30, y + FOLD + 30 };            /* phần thừa bị cắt ở mép ô, nên chỉ góc trái trên bo tròn */
    lv_draw_rect(l, &r, &a);
    lv_draw_triangle_dsc_t d;
    lv_draw_triangle_dsc_init(&d);
    d.bg_color = lv_color_hex(next);
    d.p[0] = (lv_point_precise_t){ x + FOLD, y };
    d.p[1] = (lv_point_precise_t){ x + FOLD, y + FOLD };
    d.p[2] = (lv_point_precise_t){ x, y + FOLD };
    lv_draw_triangle(l, &d);
}

static lv_obj_t *disc(lv_obj_t *p, int x, const char *icon, int size, lv_event_cb_t cb)
{
    lv_obj_t *hit = box(p, 84, 84, lv_color_hex(PEN));
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_pos(hit, x, 12);
    lv_obj_set_style_opa(hit, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_flag(hit, LV_OBJ_FLAG_EVENT_BUBBLE);
    lv_obj_add_event_cb(hit, cb, LV_EVENT_CLICKED, NULL);
    lv_obj_t *d = box(hit, 68, 68, lv_color_hex(city_on() ? 0x0f1626 : land_on() ? land()->tier[7] : PEN));
    lv_obj_set_style_radius(d, LV_RADIUS_CIRCLE, 0);
    lv_obj_remove_flag(d, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_center(d);
    lv_obj_center(lbl(d, icon_font(size), lv_color_hex(city_on() ? 0xffffff : land_on() ? land()->ink : PAPER), 0, 0, icon_utf8(icon)));
    return hit;
}

static void add_controls(sheet_t *s, lv_color_t c)
{
    if (land_on()) {                          /* dấu chấm nằm trên một bậc ruộng tối */
        lv_obj_t *ground = box(s->o, 720, 56, lv_color_hex(land()->tier[4]));
        lv_obj_set_pos(ground, 0, 664);
        lv_obj_set_style_radius(ground, 0, 0);
        lv_obj_remove_flag(ground, LV_OBJ_FLAG_CLICKABLE);
        news_edge(s->o, 664, land()->tier[4]);
        c = lv_color_hex(land()->ink);
    }
    int topic, item, n = news.topic[s->topic].count;
    after(s, &topic, &item);
    for (int i = 0, x = 40; i < n; x += (i++ == s->item ? 44 : 16) + 8) {
        lv_obj_t *b = box(s->o, i == s->item ? 44 : 16, 8, c);
        lv_obj_set_style_radius(b, 4, 0);
        lv_obj_set_style_bg_opa(b, i == s->item ? 255 : 89, 0);
        lv_obj_set_pos(b, x, 684);
        lv_obj_remove_flag(b, LV_OBJ_FLAG_CLICKABLE);
    }
    uint32_t next = topic == s->topic ? (news_night() ? 0x0d0b1f : PEN) : city_on() ? news_glow(news.topic[topic].color) : news_paper(news.topic[topic].color);
    lv_obj_t *fold = box(s->o, 120, 120, c);
    lv_obj_set_style_bg_opa(fold, 0, 0);
    lv_obj_set_pos(fold, 600, 600);
    lv_obj_add_flag(fold, LV_OBJ_FLAG_EVENT_BUBBLE);
    lv_obj_add_event_cb(fold, draw_fold, LV_EVENT_DRAW_MAIN, (void *)(uintptr_t)next);
    lv_obj_add_event_cb(fold, fold_tap, LV_EVENT_CLICKED, NULL);
    disc(s->o, 618, "volume-high", 36, hear);
}

static void add_reading(sheet_t *s)
{
    char text[48];
    lv_color_t pen = lv_color_hex(PEN), paper = lv_color_hex(PAPER);
    news_pill(s->o, 40, 620, 176, 80, paper, pen, NULL, false, tr("Dừng"), stop);
    if (reading + 1 < queued) news_pill(s->o, 504, 620, 176, 80, paper, pen, "chevron-right", true, tr("Tin sau"), skip);
    lv_snprintf(text, sizeof(text), tr("Tin %d trên %d"), reading + 1, queued);
    lv_obj_t *l = text_at(s->o, FONT_BODY, paper, 236, 668, text);
    squeeze(l, 248);
    lv_obj_set_width(l, 248);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_opa(l, 204, 0);
}

static void fill(sheet_t *s, int topic, int item, int x)
{
    const news_topic_t *t = &news.topic[topic];
    const news_item_t *a = &t->item[item];
    bool say = reading >= 0;
    char ago[48], line[200];
    photo_state_t photo = a->photo ? news_photo(a->id, s->px) : PHOTO_NONE;
    bool has = photo != PHOTO_NONE;
    lv_color_t c = say ? lv_color_hex(PAPER) : news_ink(t->color);
    if (s->o) lv_obj_delete(s->o);
    s->topic = topic;
    s->item = item;
    s->waiting = photo == PHOTO_WAIT;
    s->o = box(stage, 720, 720, lv_color_hex(say ? news_dark(t->color) : news_paper(t->color)));
    lv_obj_set_style_radius(s->o, 0, 0);
    if (city_on()) {
        lv_obj_set_style_bg_color(s->o, lv_color_hex(0x121826), 0);
        lv_obj_set_style_bg_opa(s->o, LV_OPA_60, 0);
    }
    lv_obj_set_x(s->o, x);
    lv_obj_add_flag(s->o, LV_OBJ_FLAG_EVENT_BUBBLE);

    int high = !has ? 0 : say ? 200 : NEWS_PHOTO_H;
    if (photo == PHOTO_READY) news_picture(s->o, &s->dsc, s->px, 0, 720, high);
    else if (has) {
        lv_obj_t *blank = box(s->o, 720, high, lv_color_hex(say ? news_paper(t->color) : news_dark(t->color)));
        lv_obj_set_style_radius(blank, 0, 0);
        lv_obj_remove_flag(blank, LV_OBJ_FLAG_CLICKABLE);
    } else news_text(s->o, 28, 34, c, 108, 37, say ? 580 : 410, 1, t->name);
    if (high && city_on()) {
        lv_obj_t *line = box(s->o, 720, 3, lv_color_hex(news_glow(t->color)));
        lv_obj_set_y(line, high);
        lv_obj_remove_flag(line, LV_OBJ_FLAG_CLICKABLE);
    }
    if (high && land_on()) news_edge(s->o, high, say ? news_dark(t->color) : news_paper(t->color));

    int size = has ? 40 : 56, step = has ? 48 : 66;
    if (say) { size = 48; step = 56; if (news_lines(a->title, 48, 56, 640) > 3) { size = 40; step = 48; } }
    else if (!has && news_lines(a->title, 56, 66, 640) > 4) { size = 42; step = 52; }
    int y = has ? high + 16 : 108, lines = LV_MIN(say || has ? 4 : 6, news_lines(a->title, size, step, 640));
    news_ago(a->at, time(NULL), ago, sizeof(ago));
    lv_snprintf(line, sizeof(line), "%s, %s", a->source, ago);
    lv_obj_set_style_text_opa(news_text(s->o, 24, 30, c, 40, y, 640, 1, line), 191, 0);
    news_text(s->o, size, step, c, 40, y + 36, 640, lines, a->title);
    y += 36 + lines * step + 12;
    int room = (660 - y) / 32;
    if (!say && room > 0 && a->summary[0]) {
        int w = 640;
        if (y + LV_MIN(room, news_lines(a->summary, 26, 32, w)) * 32 > 620) w = 580;       /* chừa góc giấy gấp */
        lv_obj_set_style_text_opa(news_text(s->o, 26, 32, c, 40, y, w, room, a->summary), 217, 0);
    }
    if (say) add_reading(s);
    else add_controls(s, c);
    disc(s->o, 12, "chevron-left", 36, back);
}

/* ---- đổi tin ---- */

static void want_photos(void)                 /* tin đang xem, rồi tin sau, tin trước */
{
    int64_t id[3];
    int n = 0, topic, item;
    const news_topic_t *t = &news.topic[cur->topic];
    if (reading >= 0 && reading + 1 < queued) { topic = queue[reading + 1].topic; item = queue[reading + 1].item; }
    else after(cur, &topic, &item);
    if (t->item[cur->item].photo) id[n++] = t->item[cur->item].id;
    if (news.topic[topic].item[item].photo) id[n++] = news.topic[topic].item[item].id;
    if (cur->item && t->item[cur->item - 1].photo) id[n++] = t->item[cur->item - 1].id;
    news_want(id, n);
}

static void go(int topic, int item)
{
    lv_anim_delete(stage, NULL);
    sliding = false;
    if (side->o) { lv_obj_delete(side->o); side->o = NULL; }
    side_dir = 0;
    fill(cur, topic, item, 0);
    want_photos();
}

static void set_slide(void *unused, int32_t x)
{
    (void)unused;
    lv_obj_set_x(cur->o, x);
    if (side->o) lv_obj_set_x(side->o, x + side_dir * 720);
}

static void slid(lv_anim_t *a)
{
    sliding = false;
    if (a->end_value) { sheet_t *old = cur; cur = side; side = old; want_photos(); }
    if (side->o) { lv_obj_delete(side->o); side->o = NULL; }
    side_dir = 0;
}

static void slide(int from, int to)
{
    sliding = true;
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, stage);
    lv_anim_set_exec_cb(&a, set_slide);
    lv_anim_set_values(&a, from, to);
    lv_anim_set_duration(&a, SLIDE_MS);
    lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
    lv_anim_set_completed_cb(&a, slid);
    lv_anim_start(&a);
}

static void turn(int topic, int item, int dir)
{
    side_dir = dir;
    fill(side, topic, item, dir * 720);
    slide(0, -dir * 720);
}

static void drag(lv_event_t *e)
{
    lv_event_code_t code = lv_event_get_code(e);
    lv_point_t p;
    if (!lv_indev_active() || reading >= 0 || sliding) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { from_x = p.x; moved = false; return; }
    int dx = p.x - from_x, dir = dx < 0 ? 1 : -1, item = cur->item + dir;
    bool there = item >= 0 && item < news.topic[cur->topic].count;
    if (code == LV_EVENT_PRESSING) {
        if (LV_ABS(dx) > 10) moved = true;
        if (!moved) return;
        if (side->o && (side_dir != dir || !there)) { lv_obj_delete(side->o); side->o = NULL; }
        if (there && !side->o) { side_dir = dir; fill(side, cur->topic, item, dir * 720); }
        set_slide(NULL, there ? dx : dx / 4);
    } else if (moved) slide(there ? dx : dx / 4, there && LV_ABS(dx) > TURN ? -dir * 720 : 0);
}

/* ---- màn ---- */

static void tick(lv_timer_t *t)
{
    (void)t;
    int r = voice_reading();
    if (r != reading) {
        reading = r;
        if (r >= 0 && r < queued) go(queue[r].topic, queue[r].item);
        else go(cur->topic, cur->item);
    }
    show(mic_btn, reading < 0);
    if (reading < 0) wake_mic_update(mic_btn);
    if (cur->waiting && !sliding && !finger_down() && news_photo(news.topic[cur->topic].item[cur->item].id, cur->px) != PHOTO_WAIT) go(cur->topic, cur->item);
}

static void call(lv_event_t *e) { (void)e; if (!moved) talk_call(); }

static void create(lv_obj_t *root)
{
    stage = box(root, 720, 720, lv_color_hex(PEN));
    lv_obj_set_style_radius(stage, 0, 0);
    if (city_on()) {
        city_back(root, (city_t){ .side = true });
        lv_obj_set_style_bg_opa(stage, 0, 0);
    }
    static const lv_event_code_t CODE[] = { LV_EVENT_PRESSED, LV_EVENT_PRESSING, LV_EVENT_RELEASED, LV_EVENT_PRESS_LOST };
    for (int i = 0; i < 4; i++) lv_obj_add_event_cb(stage, drag, CODE[i], NULL);
    for (int i = 0; i < 2; i++) { sheets[i].o = NULL; sheets[i].px = lv_malloc(NEWS_PHOTO_SIZE); }
    moved = sliding = false;
    side_dir = 0;
    reading = voice_reading();
    go(start_topic, start_item);
    mic_btn = disc(root, 526, "microphone", 36, call);
    show(mic_btn, reading < 0);
    if (reading < 0) wake_mic_update(mic_btn);
    timer = lv_timer_create(tick, 100, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_anim_delete(stage, NULL);
    voice_read_stop();
    lv_obj_delete(stage);                     /* ảnh đang trỏ vào px */
    for (int i = 0; i < 2; i++) { lv_image_cache_drop(&sheets[i].dsc); lv_free(sheets[i].px); }
}

const screen_t screen_news_page = { .create = create, .destroy = destroy, .ring = { 0xd8c3a5, 0xfff3e2 } };

void news_open(int topic, int item)
{
    if (topic >= news.count || item >= news.topic[topic].count) return;
    start_topic = topic;
    start_item = item;
    screen_open(&screen_news_page);
}

void news_listen(void)
{
    queued = 0;
    for (int i = 0; i < 2; i++)
        for (int t = 0; t < news.count; t++)
            if (i < news.topic[t].count) { queue[queued].topic = t; queue[queued++].item = i; }
    if (queued && start_reading()) news_open(queue[0].topic, queue[0].item);
}
