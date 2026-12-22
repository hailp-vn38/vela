#include "screens.h"
#include "alert.h"
#include "answer.h"
#include "fault.h"
#include "theme.h"

static lv_obj_t *root;
static const screen_t *current;

static void open_async(void *next)
{
    if (current && current->destroy) current->destroy();
    lv_obj_clean(root);
    current = next;
    current->create(root);
}

/* Đổi màn sau khi sự kiện hiện tại xong: nút đang bấm có thể nằm trên màn sắp bị xóa */
void screen_open(const screen_t *s) { lv_async_call(open_async, (void *)s); }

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
    open_async((void *)&screen_home);
    answer_init();
    alert_init();
    fault_init();
    talk_init();
}
