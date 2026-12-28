#include "screens.h"
#include "alert.h"
#include "answer.h"
#include "bloom.h"
#include "city.h"
#include "fault.h"
#include "forecast.h"
#include "home.h"
#include "quick.h"
#include "scene.h"
#include "setup.h"
#include "theme.h"
#include "widgets.h"

#define OPEN_MS 650
#define BACK_MS 500
#define PULL 80                               /* kéo lên chừng này thì về */

static lv_obj_t *root, *edge, *top;                /* edge, top: dải sát đáy và sát mép trên */
static const screen_t *current;

/* Đường đã đi từ màn chính tới màn đang mở, mỗi màn kèm chỗ đã chạm để mở nó */
static struct { const screen_t *screen; lv_point_t at; } path[16];
static int depth;
static lv_point_t touch;
static bool touched;                          /* lần đổi màn đang chờ là do chạm */

static void open_async(void *next)
{
    static const uint32_t PURPLE[2] = { 0x7259c9, 0xa78bff };
    const screen_t *disc = next;              /* màn nằm trong đĩa */
    lv_point_t at = touch;
    int i = 0;
    while (i <= depth && path[i].screen != next) i++;
    bool back = i <= depth;
    if (back && i < depth) { disc = current; at = path[i + 1].at; }
    bool animate = touched && next != current;
    touched = false;
    depth = i;
    if (!back) { path[i].screen = next; path[i].at = at; }

    bloom_stop();
    lv_draw_buf_t *before = animate ? bloom_shot(false) : NULL;
    quick_hide();
    if (current && current->destroy) current->destroy();
    lv_obj_clean(root);
    city_free();
    scene_enter();
    current = next;
    current->create(root);
    show(edge, current != &screen_home && !setup_running());
    show(top, !setup_running());
    if (current == &screen_home) lv_obj_remove_flag(top, LV_OBJ_FLAG_CLICKABLE);     /* ở đó kéo từ đâu cũng được, khỏi chặn */
    else lv_obj_add_flag(top, LV_OBJ_FLAG_CLICKABLE);
    if (!before) return;
    const uint32_t *ring = disc->ring[0] ? disc->ring : PURPLE;
    bloom_start(before, &(bloom_t){ .at = at, .ring = { ring[0], ring[1] }, .ms = back ? BACK_MS : OPEN_MS, .open = !back });
}

/* Đổi màn sau khi sự kiện hiện tại xong: nút đang bấm có thể nằm trên màn sắp bị xóa.
 * Mở bằng cách chạm thì có hiệu ứng; mở bằng giọng nói hay tự chuyển thì đổi thẳng, vì thường có lớp thoại che. */
void screen_open(const screen_t *s)
{
    lv_indev_t *finger = lv_indev_active();
    touched = finger != NULL;
    touch = (lv_point_t){ 360, 360 };
    if (finger) lv_indev_get_point(finger, &touch);
    lv_async_call(open_async, (void *)s);
}

void screen_back(void) { screen_open(path[LV_MAX(depth - 1, 0)].screen); }

void screen_reload(void)
{
    forecast_update();                        /* tên thời tiết theo ngôn ngữ mới */
    screen_open(current);
}

bool screen_is(const screen_t *s) { return current == s; }

/* Hai dải nằm trên mọi màn nên ngón tay đặt vào đó không kéo nhầm thứ bên dưới; chỉ chạm thì chuyển lại cho object ở chỗ ấy */
static void edge_touch(lv_event_t *e)
{
    static lv_point_t from;
    static bool moved;
    lv_point_t p;
    lv_indev_t *finger = lv_indev_active();
    lv_event_code_t code = lv_event_get_code(e);
    lv_indev_get_point(finger, &p);
    int up = from.y - p.y, side = LV_ABS(p.x - from.x);
    if (code == LV_EVENT_PRESSED) { from = p; moved = false; }
    else if (code == LV_EVENT_PRESSING) {
        if (LV_ABS(up) > 10 || side > 10) moved = true;
        if (lv_event_get_target_obj(e) == top || up < PULL || up < side) return;        /* kéo từ mép trên: quick.c lo */
        home_show(PAGE_HOME);
        lv_indev_wait_release(finger);
    } else if (code == LV_EVENT_SHORT_CLICKED && !moved) {
        static const lv_event_code_t TAP[] = { LV_EVENT_PRESSED, LV_EVENT_RELEASED, LV_EVENT_SHORT_CLICKED, LV_EVENT_CLICKED };
        lv_obj_t *o = lv_indev_search_obj(root, &p);
        for (int i = 0; o && i < 4; i++) if (lv_obj_send_event(o, TAP[i], finger) == LV_RESULT_INVALID) return;
    }
}

/* Đổi cảnh khi trời đổi thì phải dựng lại màn: đợi màn chờ che đã, và không cắt ngang việc đang làm dở. Màn chính tự đổi */
static void follow_scene(lv_timer_t *t)
{
    (void)t;
    if (theme_get() == THEME_BAY || current == &screen_home || !screensaver_active() || scene_now() == scene_screen()) return;
    if (!current->busy || !current->busy()) screen_reload();
}

static lv_obj_t *create_edge(lv_obj_t *scr, bool above)
{
    lv_obj_t *o = box(scr, 720, SCREEN_EDGE, C_BG);
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_set_y(o, above ? 0 : 720 - SCREEN_EDGE);
    lv_obj_add_event_cb(o, edge_touch, LV_EVENT_ALL, NULL);
    lv_obj_t *bar = box(o, 120, 5, lv_color_hex(0xfff3e2));
    lv_obj_set_style_radius(bar, 3, 0);
    lv_obj_set_style_bg_opa(bar, 115, 0);
    lv_obj_align(bar, above ? LV_ALIGN_TOP_MID : LV_ALIGN_BOTTOM_MID, 0, above ? 8 : -8);
    lv_obj_remove_flag(bar, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

void screens_init(void)
{
    lv_obj_t *scr = lv_screen_active();
    lv_obj_set_style_bg_color(scr, C_BG, 0);
    lv_obj_remove_flag(scr, LV_OBJ_FLAG_SCROLLABLE);
    root = lv_obj_create(scr);
    lv_obj_remove_style_all(root);
    lv_obj_set_size(root, 720, 720);
    lv_obj_remove_flag(root, LV_OBJ_FLAG_SCROLLABLE);
    edge = create_edge(scr, false);
    top = create_edge(scr, true);
    lv_timer_create(follow_scene, 5000, NULL);
    path[0].screen = &screen_home;
    open_async((void *)&screen_home);
    speaker_wave_init();
    answer_init();
    alert_init();
    fault_init();
    talk_init();
}
