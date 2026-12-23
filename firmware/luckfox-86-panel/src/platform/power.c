#include "power.h"
#include "log.h"
#include "storage.h"
#include "wifi.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <unistd.h>

/* Giữ lại voice_client_id: đó là định danh của thiết bị, không phải cài đặt */
static const char *const KEYS[] = { "voice_server", "place", "pins", "pin_cells", "reminders", "volume", "brightness", "wake_word",
                                    "chime", "idle_seconds", "saver_day", "saver_night",
                                    "quiet_until", "quiet_nightly",
                                    "gesture_up", "gesture_down", "gesture_left", "gesture_right" };
static atomic_int state;

static bool erase_all(void)
{
    if (!wifi_forget_all()) return false;
    bool ok = true;
    for (size_t i = 0; i < sizeof(KEYS) / sizeof(*KEYS); i++) ok &= store_remove(KEYS[i]);
    return ok;
}

static void *work(void *erase)
{
    sleep(1);                                 /* để kịp thấy câu báo trên màn hình */
    if (erase && !erase_all()) {
        log_line("xóa cài đặt hỏng");
        state = POWER_FAILED;
        return NULL;
    }
    sync();
#ifdef APP_BOARD
    if (system("reboot")) {
        log_line("reboot hỏng");
        state = POWER_FAILED;
    }
#else
    log_line("sim: thoát thay cho khởi động lại");
    _exit(0);
#endif
    return NULL;
}

void power_restart(bool erase)
{
    pthread_t t;
    if (state == POWER_LEAVING) return;
    state = POWER_LEAVING;
    if (pthread_create(&t, NULL, work, erase ? &state : NULL)) state = POWER_FAILED;
    else pthread_detach(t);
}

power_state_t power_state(void) { return (power_state_t)state; }
