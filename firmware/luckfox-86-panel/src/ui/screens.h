/* Mỗi màn là một screen_t. root phủ 720x720; thanh trạng thái chiếm STATUS_H px trên cùng (layer_top). */
#ifndef SCREENS_H
#define SCREENS_H
#include "lvgl.h"

typedef struct {
    const char *title;                        /* NULL = màn chính (không có nút quay lại) */
    void (*create)(lv_obj_t *root);
    void (*destroy)(void);                    /* xóa timer; object do khung tự xóa */
} screen_t;

extern const screen_t screen_chat, screen_settings, screen_wifi, screen_server;

void screens_init(void);
void screen_open(const screen_t *s);

void screensaver_init(void);
void screensaver_hide(void);
int  screensaver_idle(void);                  /* giây */
void screensaver_set_idle(int seconds);
#endif
