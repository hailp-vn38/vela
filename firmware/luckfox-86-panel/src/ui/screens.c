#include "screens.h"
#include "alert.h"
#include "answer.h"
#include "bloom.h"
#include "fault.h"
#include "theme.h"

#define OPEN_MS 650
#define BACK_MS 500

static lv_obj_t *root;
static const screen_t *current;

/* Đường đã đi từ màn chính tới màn đang mở, mỗi màn kèm chỗ đã chạm để mở nó */
static struct { const screen_t *screen; lv_point_t at; } path[16];
static int depth;
static lv_point_t touch;
static bool touched;                          /* lần đổi màn đang chờ là do chạm */

static void open_async(void *next)
{
    static const uint32_t PURPLE[2] = { 0x7259c9, 0xa78bff };
    const screen_t *top = next;               /* màn nằm trong đĩa */
    lv_point_t at = touch;
    int i = 0;
    while (i <= depth && path[i].screen != next) i++;
    bool back = i <= depth;
    if (back && i < depth) { top = current; at = path[i + 1].at; }
    bool animate = touched && next != current;
    touched = false;
    depth = i;
    if (!back) { path[i].screen = next; path[i].at = at; }

    bloom_stop();
    lv_draw_buf_t *before = animate ? bloom_shot(false) : NULL;
    if (current && current->destroy) current->destroy();
    lv_obj_clean(root);
    current = next;
    current->create(root);
    if (!before) return;
    const uint32_t *ring = top->ring[0] ? top->ring : PURPLE;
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

bool screen_is(const screen_t *s) { return current == s; }

void screens_init(void)
{
    lv_obj_t *scr = lv_screen_active();
    lv_obj_set_style_bg_color(scr, C_BG, 0);
    lv_obj_remove_flag(scr, LV_OBJ_FLAG_SCROLLABLE);
    root = lv_obj_create(scr);
    lv_obj_remove_style_all(root);
    lv_obj_set_size(root, 720, 720);
    lv_obj_remove_flag(root, LV_OBJ_FLAG_SCROLLABLE);
    path[0].screen = &screen_home;
    open_async((void *)&screen_home);
    speaker_wave_init();
    answer_init();
    alert_init();
    fault_init();
    talk_init();
}
