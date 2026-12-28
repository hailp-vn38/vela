/* Cột mức dọc: kéo dọc hoặc chạm để đổi, màu dâng theo mức. Kéo ngang thì nhường cho khung vuốt bên ngoài */
#ifndef GAUGE_H
#define GAUGE_H
#include "lvgl.h"
#include <stdbool.h>

typedef struct {
    int (*get)(void);
    void (*set)(int v, bool save);            /* save = false: đang kéo; thả tay mới ghi file */
    int min;
    uint32_t color, back;                     /* phần tô, phần trống */
    const char *icon;
    lv_obj_t *obj, *value, *sign;             /* từ đây trở xuống do gauge.c giữ */
    int shown;
    lv_point_t from;
    bool dragging;
} gauge_t;

extern gauge_t gauge_volume, gauge_bright;
/* px: cỡ chữ phần trăm, đặt trên đường chân chữ baseline */
void gauge_create(lv_obj_t *p, gauge_t *g, int x, int y, int w, int h, int radius, int px, int baseline);
void gauge_update(gauge_t *g);
#endif
