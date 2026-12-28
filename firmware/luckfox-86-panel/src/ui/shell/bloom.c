#include "bloom.h"
#include <math.h>
#include <string.h>

#define SIZE 720
#define RING 90                               /* bề dày mỗi vòng màu */
#define STEPS 1024

/* Hai màn đã chụp sẵn nên mỗi khung chỉ chép điểm ảnh vào `frame`, LVGL không phải vẽ lại màn nào */
static lv_draw_buf_t *under, *over, *frame;   /* over: màn nằm trong đĩa */
static lv_obj_t *img;
static lv_point_t center;
static uint32_t color[2];
static float reach;                           /* bán kính lúc đĩa đã phủ hết màn */

static uint32_t mix(uint32_t a, uint32_t b, uint32_t t)               /* t: 0 = a, 256 = b */
{
    uint32_t rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff;
    uint32_t g = ((a & 0x00ff00) * (256 - t) + (b & 0x00ff00) * t) >> 8 & 0x00ff00;
    return 0xff000000 | rb | g;
}

/* Phần hàng y nằm trọn trong đĩa bán kính r là [*from, *to); rỗng thì *from == *to */
static void span(int y, float r, int *from, int *to)
{
    float dy = (float)(y - center.y);
    *from = *to = LV_CLAMP(0, center.x, SIZE);
    if (r <= fabsf(dy)) return;
    float half = sqrtf(r * r - dy * dy);
    *from = LV_MAX((int)ceilf((float)center.x - half), 0);
    *to = LV_MIN((int)floorf((float)center.x + half) + 1, SIZE);
}

/* Tô đĩa lên một hàng, mép khử răng cưa. src = NULL thì tô màu c */
static void disc(uint32_t *row, int y, float r, const uint32_t *src, uint32_t c)
{
    int from, to, a, b;
    span(y, r + 0.5f, &from, &to);
    span(y, r - 0.5f, &a, &b);
    if (a == b) a = b = to;
    float dy = (float)(y - center.y);
    for (int x = from; x < to; x++) {
        if (x == a) {
            if (src) memcpy(row + a, src + a, (size_t)(b - a) * 4);
            else for (int i = a; i < b; i++) row[i] = c;
            x = b;
            if (x >= to) break;
        }
        float dx = (float)(x - center.x), in = r + 0.5f - sqrtf(dx * dx + dy * dy);
        row[x] = mix(row[x], src ? src[x] : c, (uint32_t)(LV_CLAMP(0.0f, in, 1.0f) * 256));
    }
}

static void step(void *var, int32_t v)
{
    float r = reach * (float)v / STEPS, ring = LV_MIN((float)RING, r * 0.3f);
    for (int y = 0; y < SIZE; y++) {
        uint32_t *row = lv_draw_buf_goto_xy(frame, 0, (uint32_t)y);
        const uint32_t *old = lv_draw_buf_goto_xy(under, 0, (uint32_t)y);
        int a, b;
        span(y, r - 0.5f, &a, &b);            /* chỗ đĩa che kín thì khỏi chép màn dưới */
        memcpy(row, old, (size_t)a * 4);
        memcpy(row + b, old + b, (size_t)(SIZE - b) * 4);
        disc(row, y, r, NULL, color[0]);
        disc(row, y, r - ring, NULL, color[1]);
        disc(row, y, r - 2 * ring, lv_draw_buf_goto_xy(over, 0, (uint32_t)y), 0);
    }
    lv_obj_invalidate(var);
}

static void drop(lv_draw_buf_t **b)
{
    if (*b) lv_draw_buf_destroy(*b);
    *b = NULL;
}

void bloom_stop(void)
{
    if (img) lv_obj_delete(img);              /* xóa luôn hoạt ảnh gắn với nó */
    img = NULL;
    drop(&under);
    drop(&over);
    drop(&frame);
}

bool bloom_running(void) { return img != NULL; }

static void done(lv_anim_t *a) { (void)a; bloom_stop(); }

lv_draw_buf_t *bloom_shot(bool top)
{
    lv_obj_t *layer = lv_layer_top(), *seen = NULL;                   /* lớp nổi trên cùng đang hiện */
    for (uint32_t i = 0; top && i < lv_obj_get_child_count(layer); i++) {
        lv_obj_t *o = lv_obj_get_child(layer, (int32_t)i);
        if (!lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) seen = o;
    }
    if (seen && lv_obj_get_style_bg_opa(seen, 0) == LV_OPA_COVER) return lv_snapshot_take(seen, LV_COLOR_FORMAT_XRGB8888);
    lv_draw_buf_t *shot = lv_snapshot_take(lv_screen_active(), LV_COLOR_FORMAT_XRGB8888);
    lv_draw_buf_t *over_it = shot && seen ? lv_snapshot_take(layer, LV_COLOR_FORMAT_ARGB8888) : NULL;
    if (!over_it) return shot;
    for (uint32_t y = 0; y < SIZE; y++) {
        uint32_t *d = lv_draw_buf_goto_xy(shot, 0, y), *s = lv_draw_buf_goto_xy(over_it, 0, y);
        for (int x = 0; x < SIZE; x++) if (s[x] >> 24) d[x] = mix(d[x], s[x], (s[x] >> 24) + (s[x] >> 31));
    }
    lv_draw_buf_destroy(over_it);
    return shot;
}

void bloom_start(lv_draw_buf_t *before, const bloom_t *b)
{
    bloom_stop();
    lv_draw_buf_t *after = bloom_shot(b->top);
    lv_point_t at = b->at;
    under = b->open ? before : after;
    over = b->open ? after : before;
    frame = lv_draw_buf_create(SIZE, SIZE, LV_COLOR_FORMAT_XRGB8888, 0);
    if (!under || !over || !frame) { bloom_stop(); return; }

    center = at;
    for (int i = 0; i < 2; i++) color[i] = 0xff000000 | b->ring[i];
    reach = hypotf((float)LV_MAX(at.x, SIZE - at.x), (float)LV_MAX(at.y, SIZE - at.y)) + 2 * RING + 1;

    img = lv_image_create(b->top ? lv_layer_top() : lv_screen_active());
    lv_image_set_src(img, frame);
    if (b->open || !b->top) lv_obj_add_flag(img, LV_OBJ_FLAG_CLICKABLE);       /* chặn chạm lúc màn mới chưa hiện hết; đang vào màn chờ thì vẫn chạm để thoát được */
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, img);
    lv_anim_set_exec_cb(&a, step);
    lv_anim_set_values(&a, b->open ? 0 : STEPS, b->open ? STEPS : 0);
    lv_anim_set_duration(&a, b->ms);
    lv_anim_set_path_cb(&a, lv_anim_path_custom_bezier3);
    lv_anim_set_bezier3_param(&a, LV_BEZIER_VAL_FLOAT(0.4), 0, LV_BEZIER_VAL_FLOAT(b->open ? 0.2 : 0.6), LV_BEZIER_VAL_FLOAT(1));
    lv_anim_set_completed_cb(&a, done);
    lv_anim_start(&a);
}
