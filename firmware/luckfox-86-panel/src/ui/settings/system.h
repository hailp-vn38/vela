/* Dùng chung giữa hai phần của màn Cài đặt: system_screen.c (khung, màn tổng, số liệu) và system_groups.c (bên trong từng nhóm) */
#ifndef SYSTEM_H
#define SYSTEM_H
#include "device.h"
#include "gestures.h"
#include "photo_frame.h"
#include "power.h"
#include "scenery.h"
#include "slogan.h"
#include "update.h"
#include "voice.h"
#include "wifi.h"
#include "lvgl.h"
#include <stdbool.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2

enum { NET, SOUND, VOICE, QUIET, SCREEN, SAVER, PLACE, DEVICE, GROUPS, NONE = -1 };
typedef struct { const char *name, *icon; uint32_t water, tile, ink; } group_t;
extern const group_t GROUP[GROUPS];
/* Màu trong một nhóm, theo theme: màu của nhóm ở Vịnh biển, màu ruộng ở Ruộng bậc thang; ở Thành phố thì tile là màu nhuốm của ô kính */
uint32_t group_tile(void);
uint32_t group_ink(void);

enum { INNER_NONE, INNER_PHOTOS, INNER_SWIPES, INNER_THEME };
/* Đang ở đâu trong màn Cài đặt */
typedef struct {
    int group;                                /* NONE: màn tổng */
    int inner;                                /* bảng bên trong nhóm */
    int picking;                              /* đang chọn ứng dụng cho hướng này, SWIPE_NONE: không */
} nav_t;
extern nav_t nav;

/* Mọi thứ đang hiện, trừ các thanh kéo. Khác lần dựng trước thì dựng lại; chỉ điền phần của nhóm đang mở */
typedef struct {
    nav_t nav;
    int idle, volume, bright, dbm, mem, from, to;            /* from, to: giờ im lặng, phút trong ngày */
    int album, every;                         /* số ảnh trong album; mỗi ảnh đứng mấy giây */
    photos_t photos;
    scenery_t scenery;
    char slogan[SLOGAN_MAX];
    int gesture[SWIPES];
    bool wifi, wake, chime, nightly, quiet, no_clock;
    int speaker;                              /* loa Bluetooth đang dùng, -1: không có */
    voice_link_t link;
    power_state_t power;
    update_state_t update;
    int update_pct;
    bool update_wait;                         /* có bản mới nhưng đang có việc dở */
    char ssid[WIFI_SSID_MAX], web[40], server[SERVER_MAX], place[64], clock[40], zone[16], uptime[32], until[8];
} view_t;
extern view_t shown;
extern bool system_no_clock;                  /* vừa bật không làm phiền mà panel chưa có giờ */
extern bool system_erasing;                   /* lần khởi động lại gần nhất có kèm xóa cài đặt */

void system_refresh(void);                    /* dựng lại sau khi sự kiện này xong */
void idle_name(int s, char *out, size_t cap);
const char *swipe_name(int i);
void hours_name(int from, int to, char *out, size_t cap);

void group_build(lv_obj_t *page);             /* nội dung của nav.group, dưới mặt nước */
void group_update(void);                      /* các thanh kéo: mức có thể đổi bằng giọng nói hoặc từ trang web */
void group_clear(void);                       /* gọi trước khi xóa màn */
#endif
