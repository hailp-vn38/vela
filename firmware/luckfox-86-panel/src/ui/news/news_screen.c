/* Chồng báo: mỗi chủ đề một tờ, ghi tin mới nhất; chủ đề có tin mới nhất nằm trên, kèm ảnh. Chạm một tờ để đọc.
 * Thiết kế: docs/giao-dien.md, docs/giao-dien/tin-tuc.html */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "news_parts.h"
#include "screens.h"

#define HEAD 100
#define ROW 112

static lv_obj_t *root_obj, *list, *mic_btn;
static lv_timer_t *timer;
static uint8_t *px;
static lv_image_dsc_t dsc;
static uint32_t built;
static bool night, waiting;                   /* waiting: tờ trên cùng còn chờ ảnh */

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void hear(lv_event_t *e) { (void)e; news_listen(); }
static void retry(lv_event_t *e) { (void)e; news_retry(); }
static void open_topic(lv_event_t *e) { news_open((int)(intptr_t)lv_event_get_user_data(e), 0); }

/* Tờ trên cùng cao hơn để có chỗ cho ảnh; ít chủ đề thì các tờ giãn ra cho kín màn */
static int height(int i)
{
    int n = news.count;
    if (n == 1) return 620;
    if (n == 2) return i ? 248 : 372;
    if (i) return ROW;
    return HEAD + ROW * (n - 1) <= 430 ? 620 - ROW * (n - 1) : 284;
}

static lv_obj_t *dim(lv_obj_t *l) { lv_obj_set_style_text_opa(l, 191, 0); return l; }

static void sheet(int i, int y)
{
    const news_topic_t *t = &news.topic[i];
    const news_item_t *a = &t->item[0];
    int h = height(i);
    bool big = h > ROW, city = city_on();
    char ago[48], line[200];
    lv_color_t c = news_ink(t->color);
    lv_obj_t *o = box(list, 720, h, lv_color_hex(news_paper(t->color)));
    lv_obj_set_style_radius(o, 0, 0);
    lv_obj_set_y(o, y);
    if (city_on()) {                          /* mỗi tờ một ô kính, cách nhau 12 */
        h -= 12;
        lv_obj_set_size(o, 672, h);
        lv_obj_set_pos(o, 24, y + 4);
        lv_obj_set_style_radius(o, 28, 0);
        city_glass(o, news_glow(t->color), false);
    }
    lv_obj_set_style_opa(o, LV_OPA_80, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, open_topic, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    news_ago(a->at, time(NULL), ago, sizeof(ago));
    if (!big) {
        lv_snprintf(line, sizeof(line), "%s, %s", t->name, ago);
        dim(news_text(o, 22, 28, c, city ? 24 : 32, city ? 3 : 7, city ? 624 : 656, 1, line));
        news_text(o, 28, city ? 32 : 34, c, city ? 24 : 32, city ? 31 : 35, city ? 624 : 656, 2, a->title);
        return;
    }
    int w = city_on() ? 624 : 656, size = h > 400 ? 56 : 38, step = h > 400 ? 66 : 45;
    photo_state_t photo = i || !a->photo ? PHOTO_NONE : news_photo(a->id, px);
    if (!i) waiting = photo == PHOTO_WAIT;
    if (photo != PHOTO_NONE) w -= city ? 292 : 280;
    if (photo == PHOTO_READY) news_picture(o, &dsc, px, city ? 380 : 440, 280, city ? h - 24 : h);
    if (photo == PHOTO_READY && city) {
        lv_obj_t *frame = lv_obj_get_child(o, -1);
        lv_obj_set_y(frame, 12);
        lv_obj_set_style_radius(frame, 18, 0);
        lv_obj_set_style_clip_corner(frame, true, 0);
    }
    int room = LV_MIN(5, (h - 66 - 28) / step), lines = LV_MIN(room, news_lines(a->title, size, step, w));
    dim(news_text(o, 22, 28, c, 32, 18, w, 1, t->name));
    news_text(o, size, step, c, 32, 52, w, lines, a->title);
    lv_snprintf(line, sizeof(line), "%s, %s", a->source, ago);
    dim(news_text(o, 22, 28, c, 32, h - 46, w, 1, line));
}

static void build_empty(news_state_t s, const char *why, lv_color_t pen, lv_color_t key, lv_color_t on_key)
{
    lv_obj_t *o = box(root_obj, 720, 720 - HEAD, lv_color_hex(land_on() ? land()->tier[5] : night ? 0x241c46 : 0xf0dfc6));
    lv_obj_set_style_radius(o, 0, 0);
    if (city_on()) lv_obj_set_style_bg_opa(o, 0, 0);
    if (land_on()) news_edge(root_obj, HEAD, land()->tier[5]);
    lv_obj_set_y(o, HEAD);
    if (s == NEWS_LOADING) {
        news_text(o, 48, 58, pen, 40, 44, 640, 1, tr("Đang lấy tin"));
        for (int i = 0; i < 3; i++) {
            lv_obj_t *bar = box(o, (int[]){ 600, 520, 340 }[i], 36, lv_color_hex(land_on() ? land()->tier[6] : night ? 0x30294f : 0xd8c3a5));
            if (city_on()) city_glass(bar, 0xffffff, false);
            lv_obj_set_pos(bar, 40, 150 + 64 * i);
        }
        return;
    }
    news_text(o, 48, 58, pen, 40, 44, 640, 1, s == NEWS_READY ? tr("Chưa có tin") : tr("Chưa lấy được tin"));
    lv_obj_set_style_text_opa(news_text(o, 28, 36, pen, 41, 116, 600, 2, s == NEWS_READY ? tr("Server chưa lấy được tin nào") : s == NEWS_OFF ? tr("Chưa đặt địa chỉ server") : tr(why)), 204, 0);
    news_pill(o, 40, 196, 212, 84, key, on_key, "refresh", false, tr("Thử lại"), retry);
}

static void build(void)
{
    char text[96];
    news_state_t s = news_get(NULL, text, sizeof(text));
    int scroll = list ? lv_obj_get_scroll_y(list) : 0, y = 0;
    built = news_shown();
    night = news_night();
    waiting = false;
    list = NULL;
    lv_color_t pen = lv_color_hex(night ? 0xfff3e2 : 0x1a1530), paper = lv_color_hex(night ? 0x1a1530 : 0xfff3e2), key = pen, on_key = paper;
    if (theme_get() != THEME_BAY) {
        pen = lv_color_hex(city_on() ? 0xffffff : land()->ink);
        paper = lv_color_hex(land()->tier[7]);
        key = lv_color_hex(city_on() ? 0xffffff : land()->ripe);
        on_key = lv_color_hex(0x1a1530);
    }
    lv_obj_clean(root_obj);
    if (city_on()) city_back(root_obj, (city_t){ .side = true });
    lv_obj_t *page = box(root_obj, 720, 720, paper);
    lv_obj_set_style_radius(page, 0, 0);
    if (city_on()) lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_set_style_text_color(page, pen, 0);
    header_btn(page, 8, 8, "chevron-left", back);
    news_text(page, 34, 40, pen, 92, news.count ? 16 : 30, 330, 1, tr("Tin tức"));
    mic_btn = wake_mic(page, 432);
    lv_obj_set_y(mic_btn, 8);
    if (!news.count) { build_empty(s, text, pen, key, on_key); return; }

    time_t now = time(NULL);
    news_fetched(news.fetched, now, text, sizeof(text));
    lv_obj_t *l = news_text(page, 22, 28, pen, 93, 58, 335, 1, text);
    if (news_old(news.fetched, now)) lv_obj_set_style_text_color(l, lv_color_hex(theme_get() != THEME_BAY ? 0xffa27a : night ? 0xff8d5c : 0xa8452f), 0);
    else lv_obj_set_style_text_opa(l, 179, 0);
    news_pill(page, 528, 14, 168, 72, key, on_key, "play", false, tr("Nghe"), hear);
    list = lv_obj_create(page);
    lv_obj_remove_style_all(list);
    lv_obj_set_size(list, 720, 720 - HEAD);
    lv_obj_set_y(list, HEAD);
    lv_obj_set_scroll_dir(list, LV_DIR_VER);
    if (news.topic[0].item[0].photo) news_want(&news.topic[0].item[0].id, 1);
    for (int i = 0; i < news.count; y += height(i++)) sheet(i, y);
    if (land_on()) {
        lv_obj_t *head = box(list, 720, LAND_EDGE / 2, paper);           /* mép tờ đầu nằm trọn trong list */
        lv_obj_set_style_radius(head, 0, 0);
        lv_obj_remove_flag(head, LV_OBJ_FLAG_CLICKABLE);
        for (int i = y = 0; i < news.count; y += height(i++)) news_edge(list, i ? y : LAND_EDGE / 2, news_paper(news.topic[i].color));
    }
    lv_obj_update_layout(list);
    lv_obj_scroll_to_y(list, scroll, LV_ANIM_OFF);
    news_mark_seen();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    wake_mic_update(mic_btn);
    if (finger_down()) return;
    if (built != news_shown() || night != news_night() || (waiting && news_photo(news.topic[0].item[0].id, px) != PHOTO_WAIT)) build();
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    list = NULL;
    px = lv_malloc(NEWS_PHOTO_SIZE);
    build();
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_obj_clean(root_obj);                   /* ảnh đang trỏ vào px */
    lv_image_cache_drop(&dsc);
    lv_free(px);
}

const screen_t screen_news = { .create = create, .destroy = destroy, .ring = { 0xd8c3a5, 0xfff3e2 } };
