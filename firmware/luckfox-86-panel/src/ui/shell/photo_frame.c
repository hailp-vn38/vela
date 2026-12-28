#include "photo_frame.h"
#include "album.h"
#include "storage.h"
#include "widgets.h"

#define EVERY_MS 30000
#define SLIDE_MS 700                          /* trượt chứ không mờ chồng: trộn hai ảnh cả màn quá nặng cho bo */

typedef struct { lv_obj_t *o; uint32_t *px; lv_image_dsc_t dsc; } sheet_t;

static lv_obj_t *frame, *stage, *clock_at, *bell, *bell_at;
static sheet_t sheets[2];
static int cur, id, skipped;                  /* id: ảnh hiện gần nhất, giữ qua các lần nghỉ; skipped: ảnh đọc hỏng vừa bỏ qua */
static uint32_t since, version;
static bool on, running;

static void place(sheet_t *s, int x)
{
    s->dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_XRGB8888, .w = ALBUM_SIDE, .h = ALBUM_SIDE, .stride = ALBUM_SIDE * 4 },
                               .data_size = ALBUM_SIDE * ALBUM_SIDE * 4, .data = (uint8_t *)s->px };
    s->o = lv_image_create(stage);
    lv_image_set_src(s->o, &s->dsc);
    lv_obj_set_x(s->o, x);
}

static void drop(sheet_t *s)
{
    if (!s->o) return;
    lv_obj_delete(s->o);
    lv_image_cache_drop(&s->dsc);
    s->o = NULL;
}

static void set_slide(void *unused, int32_t x)
{
    (void)unused;
    lv_obj_set_x(sheets[!cur].o, x);
    lv_obj_set_x(sheets[cur].o, x + 720);
}

static void slid(lv_anim_t *a) { (void)a; drop(&sheets[!cur]); }

/* Ảnh đầu đọc ngay tại chỗ, để màn chờ hiện lên là có ảnh */
static bool start(void)
{
    for (int i = 0; i < 2; i++) if (!sheets[i].px) sheets[i].px = lv_malloc(ALBUM_SIDE * ALBUM_SIDE * 4);
    if (!sheets[0].px || !sheets[1].px) return false;
    id = album_next(id);
    if (!album_read(id, sheets[0].px)) return false;     /* lần gọi sau thử ảnh kế */
    cur = skipped = 0;
    place(&sheets[0], 0);
    since = lv_tick_get();
    version = album_version();
    return true;
}

static void advance(void)
{
    int next = album_next(skipped ? skipped : id);
    if (next == id) { since = lv_tick_get(); skipped = 0; return; }       /* chỉ có một ảnh */
    album_state_t state = album_photo(next, sheets[!cur].px);
    if (state == ALBUM_WAIT) { album_want(&next, 1); return; }            /* gọi lại mỗi nhịp cũng được: màn Album bên dưới có thể vừa hỏi ảnh khác */
    album_want(NULL, 0);
    if (state == ALBUM_GONE) { skipped = next; return; }
    id = next;
    skipped = 0;
    cur = !cur;
    since = lv_tick_get();
    place(&sheets[cur], 720);
    lv_anim_t *a = animate(stage, set_slide, 0, -720, SLIDE_MS);
    lv_anim_set_path_cb(a, lv_anim_path_ease_in_out);
    lv_anim_set_completed_cb(a, slid);
}

bool photo_frame_run(const char *now, const char *next_reminder)
{
    if (!on || !album_count() || (!running && !start())) { photo_frame_stop(); return false; }
    running = true;
    show(frame, true);
    set_text(clock_at, now);
    set_text(bell_at, next_reminder);
    show(bell, next_reminder[0]);
    if (version != album_version()) {         /* ảnh đang hiện vừa bị xóa hoặc không còn được chọn: đổi luôn */
        version = album_version();
        if (!album_shown(id)) since = lv_tick_get() - EVERY_MS;
    }
    if (lv_tick_elaps(since) >= EVERY_MS && !lv_anim_get(stage, set_slide)) advance();
    return true;
}

void photo_frame_stop(void)
{
    show(frame, false);
    lv_anim_delete(stage, NULL);
    if (running) album_want(NULL, 0);
    running = false;
    for (int i = 0; i < 2; i++) {
        drop(&sheets[i]);
        lv_free(sheets[i].px);
        sheets[i].px = NULL;
    }
}

bool photo_frame_enabled(void) { return on; }
void photo_frame_set(bool want) { on = want; store_set_int("saver_photos", want); }

static lv_obj_t *layer(lv_obj_t *p, int y, int h)
{
    lv_obj_t *o = box(p, 720, h, lv_color_black());
    lv_obj_set_style_radius(o, 0, 0);
    lv_obj_set_y(o, y);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

void photo_frame_create(lv_obj_t *cover)
{
    on = store_get_int("saver_photos", 1);
    frame = layer(cover, 0, 720);
    stage = layer(frame, 0, 720);
    lv_obj_t *shade = layer(frame, 400, 320);            /* để giờ đọc được trên ảnh sáng */
    lv_obj_set_style_bg_grad_color(shade, lv_color_black(), 0);
    lv_obj_set_style_bg_grad_dir(shade, LV_GRAD_DIR_VER, 0);
    lv_obj_set_style_bg_main_opa(shade, 0, 0);
    lv_obj_set_style_bg_grad_opa(shade, 230, 0);
    clock_at = text_at(frame, fonts_make(150), lv_color_white(), 32, 684, "");
    lv_obj_set_style_text_letter_space(clock_at, -6, 0);
    lv_color_t amber = lv_color_hex(0xffc15a);
    bell = lbl(frame, icon_font(40), amber, 0, 0, icon_utf8("bell"));
    lv_obj_align(bell, LV_ALIGN_TOP_RIGHT, -32, 604);
    bell_at = text_at(frame, FONT_TITLE, amber, 0, 684, "");
    lv_obj_align(bell_at, LV_ALIGN_TOP_RIGHT, -32, lv_obj_get_style_y(bell_at, 0));
    show(frame, false);
}
