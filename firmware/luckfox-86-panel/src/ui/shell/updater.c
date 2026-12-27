#include "updater.h"
#include "alert.h"
#include "countdown.h"
#include "lvgl.h"
#include "player.h"
#include "power.h"
#include "reminder.h"
#include "update.h"
#include "voice.h"
#include <time.h>
#include <unistd.h>

#define UNTOUCHED_MS 60000
#define REMINDER_GAP_S 300                    /* sắp tới giờ nhắc thì đợi nhắc xong */

/* Đổi bản làm app khởi động lại: mất phiên thoại, bài đang phát và các hẹn giờ đang đếm */
bool updater_free(void)
{
    player_t p;
    player_get(&p);
    const reminder_t *r = reminder_next();
    return voice_get(NULL, 0) == VOICE_IDLE && (!p.on || p.paused) && !player_busy() && !alert_active() && !countdown_count()
           && power_state() != POWER_LEAVING && !(r && r->at - time(NULL) < REMINDER_GAP_S);
}

static void install(void) { if (update_install()) _exit(0); }        /* S99lvgl chạy bản mới */

static void tick(lv_timer_t *t)
{
    (void)t;
    if (update_state(NULL) == UPDATE_READY && lv_display_get_inactive_time(NULL) > UNTOUCHED_MS && updater_free()) install();
}

void updater_init(void) { update_start(); lv_timer_create(tick, 1000, NULL); }

void updater_tap(void)
{
    if (update_state(NULL) != UPDATE_READY) update_check();
    else if (updater_free()) install();
}
