#include "power.h"
#include "log.h"
#include "storage.h"
#include "wifi.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <unistd.h>

static atomic_int state;

static void *work(void *erase)
{
    sleep(1);                                 /* để kịp thấy câu báo trên màn hình */
    if (erase && !(wifi_forget_all() && store_erase())) {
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
