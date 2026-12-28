/* Album: ảnh phủ kín màn, vuốt ngang để đổi, chạm để ẩn hoặc hiện nút. Nút trên: bật tắt ảnh ở màn chờ; nút dưới: chọn ảnh này cho màn chờ. Ảnh do trang web tải lên (album.h) */
#include "album.h"
#include "city.h"
#include "form.h"
#include "land.h"
#include "lang.h"
#include "paint.h"
#include "photo_frame.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <stdio.h>

#define CREAM 0xfff3e2
#define SLIDE_MS 220
#define TURN 90                               /* kéo quá chừng này thì sang ảnh khác */

typedef struct { lv_obj_t *o; int id; bool waiting; uint32_t *px; lv_image_dsc_t dsc; } sheet_t;

static lv_obj_t *root_obj, *stage, *bar, *number, *saver_btn, *pick_btn;
static lv_timer_t *timer;
static sheet_t sheets[2], *cur, *side;        /* side: ảnh đang trượt vào */
static int side_dir;                          /* 1: từ bên phải; -1: từ bên trái */
static bool moved, sliding;
static int from_x;
static bool saver_on;                         /* đang vẽ trên saver_btn */
static bool away;                             /* màn chờ vừa che, nó dùng chung album_want() */
static int ids[ALBUM_MAX], count, at;         /* at: vị trí của cur trong ids */
static uint32_t version;

/* ---- một ảnh ---- */

static void drop(sheet_t *s)
{
    if (!s->o) return;
    lv_obj_delete(s->o);
    lv_image_cache_drop(&s->dsc);
    s->o = NULL;
}

static void fill(sheet_t *s, int i, int x)
{
    drop(s);
    s->id = ids[i];
    s->o = box(stage, 720, 720, lv_color_hex(0x1a1530));
    lv_obj_set_style_radius(s->o, 0, 0);
    lv_obj_remove_flag(s->o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_x(s->o, x);
    album_state_t state = s->px ? album_photo(s->id, s->px) : ALBUM_GONE;
    s->waiting = state == ALBUM_WAIT;
    if (state == ALBUM_READY) {
        s->dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_XRGB8888, .w = ALBUM_SIDE, .h = ALBUM_SIDE, .stride = ALBUM_SIDE * 4 },
                                   .data_size = ALBUM_SIDE * ALBUM_SIDE * 4, .data = (uint8_t *)s->px };
        lv_image_set_src(lv_image_create(s->o), &s->dsc);
    } else if (state == ALBUM_GONE) lv_obj_center(text_at(s->o, FONT_TITLE, lv_color_hex(CREAM), 0, 0, tr("Không đọc được ảnh này")));
}

/* Màu nút theo cảnh nền; ở Vịnh biển thì mỗi nút một màu tắt */
static void paint_btn(lv_obj_t *b, bool on, uint32_t bay_on, uint32_t bay_off, const char *text)
{
    const land_t *c = land();
    uint32_t bg = on ? bay_on : bay_off, ink = on ? 0x1a1530 : CREAM;
    if (land_on()) { bg = on ? c->ripe : c->tier[5]; ink = on ? 0x1a1530 : c->ink; }
    if (city_on()) {
        bg = on ? 0xffd9a0 : 0x0f1626;
        lv_obj_set_style_bg_opa(b, on ? LV_OPA_COVER : 180, 0);
        lv_obj_set_style_outline_width(b, 2, 0);
        lv_obj_set_style_outline_pad(b, -2, 0);
        lv_obj_set_style_outline_color(b, lv_color_white(), 0);
        lv_obj_set_style_outline_opa(b, on ? 0 : 85, 0);
    }
    lv_obj_clean(b);
    lv_obj_set_style_bg_color(b, lv_color_hex(bg), 0);
    lv_obj_center(text_at(b, fonts_make(26), lv_color_hex(ink), 0, 0, text));
}

/* ---- đổi ảnh ---- */

static void draw_pick(void)
{
    bool on = album_chosen(ids[at]);
    paint_btn(pick_btn, on, 0xffc15a, 0x1a1530, on ? tr("Đã chọn cho màn chờ") : tr("Chọn cho màn chờ"));
}

static void settle(void)                      /* cur vừa đổi: ghi số thứ tự, nạp sẵn hai ảnh bên cạnh */
{
    char t[24];
    int want[ALBUM_WANTED], n = 0;
    snprintf(t, sizeof(t), "%d / %d", at + 1, count);
    set_text(number, t);
    want[n++] = ids[at];
    if (at + 1 < count) want[n++] = ids[at + 1];
    if (at) want[n++] = ids[at - 1];
    album_want(want, n);
    draw_pick();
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
    if (a->end_value) {
        sheet_t *old = cur;
        cur = side;
        side = old;
        at += side_dir;
        settle();
    }
    drop(side);
}

static void drag(lv_event_t *e)
{
    lv_event_code_t code = lv_event_get_code(e);
    lv_point_t p;
    if (!lv_indev_active() || !count) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { from_x = p.x; moved = false; return; }       /* cả khi đang trượt: không để sót chỗ đặt tay của lần trước */
    if (sliding) return;
    int dx = p.x - from_x, dir = dx < 0 ? 1 : -1;
    bool there = at + dir >= 0 && at + dir < count;
    if (code == LV_EVENT_PRESSING) {
        if (LV_ABS(dx) > 10) moved = true;
        if (!moved) return;
        if (side->o && (side_dir != dir || !there)) drop(side);
        if (there && !side->o) { side_dir = dir; fill(side, at + dir, dir * 720); }
        set_slide(NULL, there ? dx : dx / 4);
    } else if (moved) {
        sliding = true;
        bool turn = side->o && side_dir == dir && LV_ABS(dx) > TURN;
        lv_anim_t *a = animate(stage, set_slide, there ? dx : dx / 4, turn ? -dir * 720 : 0, SLIDE_MS);
        lv_anim_set_path_cb(a, lv_anim_path_ease_out);
        lv_anim_set_completed_cb(a, slid);
    } else if (code == LV_EVENT_RELEASED) {
        bool hidden = lv_obj_has_flag(bar, LV_OBJ_FLAG_HIDDEN);
        show(bar, hidden);
        show(pick_btn, hidden);
    }
}

/* ---- màn ---- */

static void back(lv_event_t *e) { (void)e; screen_back(); }
static void open_web(lv_event_t *e) { (void)e; screen_open(&screen_web); }

static void draw_saver(void)
{
    saver_on = photo_frame_source() == PHOTOS_ALBUM;
    paint_btn(saver_btn, saver_on, CREAM, 0x43286a, saver_on ? tr("Hiện ở màn chờ: Bật") : tr("Hiện ở màn chờ: Tắt"));
}

static void toggle_saver(lv_event_t *e) { (void)e; photo_frame_set(saver_on ? PHOTOS_OFF : PHOTOS_ALBUM); draw_saver(); }

static void pick(lv_event_t *e)                /* tick() thấy album đổi thì dựng lại màn */
{
    (void)e;
    bool on = !album_chosen(ids[at]);
    if (sliding || !album_choose(ids[at], on)) return;
    if (on && !saver_on) photo_frame_set(true);
}

/* Thành phố: chồng khung ảnh */
static void draw_frames(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    for (int i = 2; i >= 0; i--) city_pane(l, 410 + i * 16, 338 - i * 16, 220, 190, 22, 0xffffff, false);
    lv_draw_triangle_dsc_t d;
    lv_draw_triangle_dsc_init(&d);
    d.bg_color = lv_color_hex(0xffa3bd);
    static const lv_point_precise_t HILL[2][3] = { { { 436, 500 }, { 494, 422 }, { 552, 500 } }, { { 518, 500 }, { 562, 442 }, { 606, 500 } } };
    for (int i = 0; i < 2; i++) {
        for (int k = 0; k < 3; k++) d.p[k] = HILL[i][k];
        lv_draw_triangle(l, &d);
    }
    paint_disc(l, 466, 384, 17, 0xffa3bd);
}

static void build_empty(void)
{
    bool bay = form_bay();
    lv_color_t ink = lv_color_hex(CREAM);
    lv_obj_t *l;
    form_back(root_obj, FORM_PLAIN, (city_t){ 0 });
    if (city_on()) {
        l = box(root_obj, 720, 720, lv_color_black());
        lv_obj_set_style_bg_opa(l, 0, 0);
        lv_obj_remove_flag(l, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(l, draw_frames, LV_EVENT_DRAW_MAIN_END, NULL);
    }
    stage_header_btn(root_obj, 8, 8, "chevron-left", back);
    text_at(root_obj, fonts_make(34), ink, 92, 63, "Album");
    text_at(root_obj, fonts_make(56), ink, 28, bay ? 270 : 196, tr("Chưa có ảnh"));
    l = text_at(root_obj, FONT_TITLE, ink, 28, bay ? 330 : 248, tr("Tải ảnh lên từ điện thoại hoặc máy tính, trong trang web của panel."));
    lv_label_set_long_mode(l, LV_LABEL_LONG_WRAP);
    lv_obj_set_width(l, 664);
    lv_obj_t *b = stage_button(root_obj, 24, 584, 672, 112, lv_color_hex(0xffc15a), open_web);
    lv_obj_center(text_at(b, FONT_TITLE, lv_color_hex(0x1a1530), 0, 0, tr("Mở trang web của panel")));
    form_skin(b, PART_MAIN);
}

/* Thanh trên là một bậc ruộng úp ngược: phần đất của mép lật lại, rồi đường bờ (như quick.c) */
static void land_bar(void)
{
    lv_obj_set_style_bg_color(bar, lv_color_hex(land()->tier[7]), 0);
    lv_obj_set_style_bg_opa(bar, LV_OPA_COVER, 0);
    lv_obj_add_flag(bar, LV_OBJ_FLAG_OVERFLOW_VISIBLE);
    for (int k = 0; k < 2; k++) {
        lv_obj_t *o = lv_image_create(bar);
        lv_image_set_src(o, land_strip(0, k));
        lv_obj_set_y(o, 99);
        if (!k) lv_image_set_rotation(o, 1800);
        lv_obj_set_style_image_recolor(o, lv_color_hex(k ? land()->bank : land()->tier[7]), 0);
        lv_obj_set_style_image_recolor_opa(o, LV_OPA_COVER, 0);
    }
}

/* keep: số của ảnh đang xem; không còn thì hiện ảnh ở chỗ đó */
static void build(int keep)
{
    if (stage) lv_anim_delete(stage, NULL);              /* NULL là xóa mọi hiệu ứng của cả giao diện */
    drop(cur);
    drop(side);
    sliding = false;
    lv_obj_clean(root_obj);
    stage = bar = number = saver_btn = pick_btn = NULL;
    version = album_version();
    count = album_list(ids, ALBUM_MAX);
    if (!count) { album_want(NULL, 0); build_empty(); return; }
    city_free();                              /* lúc trống có ảnh nền; object mang nó vừa xóa ở trên */
    at = LV_CLAMP(0, at, count - 1);
    for (int i = 0; i < count; i++) if (ids[i] == keep) at = i;

    stage = box(root_obj, 720, 720, lv_color_hex(0x1a1530));
    lv_obj_set_style_radius(stage, 0, 0);
    static const lv_event_code_t CODE[] = { LV_EVENT_PRESSED, LV_EVENT_PRESSING, LV_EVENT_RELEASED, LV_EVENT_PRESS_LOST };
    for (int i = 0; i < 4; i++) lv_obj_add_event_cb(stage, drag, CODE[i], NULL);

    bar = box(root_obj, 720, 100, lv_color_black());
    lv_obj_set_style_radius(bar, 0, 0);
    lv_obj_set_style_bg_opa(bar, 115, 0);
    lv_obj_remove_flag(bar, LV_OBJ_FLAG_CLICKABLE);
    if (land_on()) land_bar();
    if (city_on()) {
        lv_obj_set_style_bg_color(bar, lv_color_hex(0x0f1626), 0);
        lv_obj_set_style_bg_opa(bar, 166, 0);
        lv_obj_t *edge = box(bar, 720, 2, lv_color_white());
        lv_obj_set_y(edge, 98);
        lv_obj_set_style_bg_opa(edge, 85, 0);
    }
    stage_header_btn(bar, 8, 8, "chevron-left", back);
    saver_btn = stage_button(bar, 200, 16, 320, 68, lv_color_hex(CREAM), toggle_saver);
    draw_saver();
    number = text_at(bar, FONT_TITLE, lv_color_hex(CREAM), 0, 61, "");
    lv_obj_align(number, LV_ALIGN_RIGHT_MID, -32, 0);
    pick_btn = stage_button(root_obj, 190, 600, 340, 72, lv_color_hex(CREAM), pick);
    settle();
    fill(cur, at, 0);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (screensaver_active()) { away = true; return; }
    if (sliding || finger_down()) return;
    if (away) { away = false; if (count) settle(); }
    if (count && saver_on != (photo_frame_source() == PHOTOS_ALBUM)) draw_saver();         /* đổi từ trang web */
    if (version != album_version()) build(count ? cur->id : 0);
    else if (count && cur->waiting && album_photo(cur->id, cur->px) != ALBUM_WAIT) fill(cur, at, 0);
}

static void create(lv_obj_t *root)
{
    root_obj = box(root, 720, 720, lv_color_hex(0x2a1f52));
    lv_obj_set_style_radius(root_obj, 0, 0);
    cur = &sheets[0];
    side = &sheets[1];
    for (int i = 0; i < 2; i++) { sheets[i].o = NULL; sheets[i].px = lv_malloc(ALBUM_SIDE * ALBUM_SIDE * 4); }
    at = 0;
    build(0);
    timer = lv_timer_create(tick, 50, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    if (stage) lv_anim_delete(stage, NULL);
    stage = NULL;
    for (int i = 0; i < 2; i++) { drop(&sheets[i]); lv_free(sheets[i].px); }          /* ảnh đang trỏ vào px */
    album_want(NULL, 0);
}

const screen_t screen_album = { .create = create, .destroy = destroy, .ring = { 0x1f5a8f, 0x6fbdf0 } };
