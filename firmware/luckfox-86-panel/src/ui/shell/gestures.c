#include "gestures.h"
#include "alert.h"
#include "apps.h"
#include "hal.h"
#include "quick.h"
#include "screens.h"
#include "setup.h"
#include "storage.h"

static const char *const KEY[SWIPES] = { "gesture_up", "gesture_down", "gesture_left", "gesture_right" };
static int app[SWIPES];
static fingers_t fingers = { .swipe = SWIPE_NONE };
static lv_indev_read_cb_t read_one;           /* phần đọc 1 ngón của LVGL */

int gesture_app(int swipe) { return app[swipe]; }

void gesture_set(int swipe, int i)
{
    app[swipe] = i;
    store_set_int(KEY[swipe], i);
}

static void run(int swipe)
{
    if (app[swipe] < 0 || setup_running()) return;
    if (screensaver_active() && !alert_active()) screensaver_hide();
    if (!quick_covered()) app_open(app[swipe]);
}

/* Có ngón thứ hai, hoặc ngón tay đang kéo tấm cài đặt nhanh, thì thao tác 1 ngón đang dở nhận PRESS_LOST, rồi LVGL không thấy gì tới khi nhấc hết tay */
static void read(lv_indev_t *indev, lv_indev_data_t *data)
{
    static bool held;
    lv_point_t last = data->point;
    hal_fingers(&fingers);
    read_one(indev, data);
    int swipe = fingers_swipe(&fingers);
    if (swipe != SWIPE_NONE) run(swipe);
    held = fingers_taken(&fingers) || (held && data->state == LV_INDEV_STATE_PRESSED);      /* hai phần đọc có thể thấy nhấc tay lệch nhau một nhịp */
    bool pulled = quick_touch(!held && data->state == LV_INDEV_STATE_PRESSED, data->point);
    if (!held && !pulled) return;
    if (lv_indev_get_state(indev) == LV_INDEV_STATE_PRESSED) lv_indev_wait_release(indev);
    data->state = LV_INDEV_STATE_RELEASED;
    data->point = last;                       /* read_one gộp mọi ngón vào một điểm nên điểm vừa đọc có thể nhảy sang ngón kia */
    lv_display_trigger_activity(NULL);
}

void gestures_init(void)
{
    for (int i = 0; i < SWIPES; i++) app[i] = store_get_int(KEY[i], -1);
    lv_indev_t *indev = lv_indev_get_next(NULL);
    while (indev && lv_indev_get_type(indev) != LV_INDEV_TYPE_POINTER) indev = lv_indev_get_next(indev);
    if (!indev) return;
    read_one = lv_indev_get_read_cb(indev);
    lv_indev_set_read_cb(indev, read);
}
