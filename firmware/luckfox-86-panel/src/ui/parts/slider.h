/* Ô có phần tô chạy từ trái sang (meter), và thanh kéo ngang dùng nó. Kéo dọc trên thanh thì không đổi mức: nhường cho cú vuốt đóng tấm cài đặt nhanh */
#ifndef SLIDER_H
#define SLIDER_H
#include "lvgl.h"
#include <stdbool.h>

typedef struct {
    lv_obj_t *obj, *fill, *text[2];           /* text: dòng chữ đổi được, bản sáng và bản tối */
    uint32_t color;
} meter_t;

/* Chữ và hình nằm trong phần tô thì đổi sang màu tối: content dựng cùng một nội dung hai lần, lên ô obj và lên phần tô; trả về dòng chữ đổi được */
void meter_create(meter_t *m, lv_obj_t *obj, uint32_t color, lv_obj_t *(*content)(lv_obj_t *p, const void *arg, int h), const void *arg);
void meter_set(meter_t *m, int pct, const char *text);

typedef struct {
    const char *name, *icon;
    int min;
    int (*get)(void);
    void (*set)(int v, bool save);            /* save = false: đang kéo; thả tay mới ghi file */
} level_t;
extern const level_t level_volume, level_bright;

typedef struct {
    const level_t *level;
    meter_t meter;
    lv_point_t from;
    bool dragging;
} slider_t;

/* Thanh rộng 672, nền bg, phần tô color */
void slider_create(lv_obj_t *p, slider_t *s, const level_t *level, int x, int y, int h, uint32_t bg, uint32_t color);
void slider_update(slider_t *s);              /* mức có thể đổi bằng giọng nói hay từ web */
#endif
