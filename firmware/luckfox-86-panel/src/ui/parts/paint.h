/* Hình và chữ vẽ thẳng lên lớp trong sự kiện vẽ, cho các màn tự vẽ. Tọa độ theo màn; vẽ đè lên nền sẵn có, không cần object */
#ifndef PAINT_H
#define PAINT_H
#include "lvgl.h"

void paint_rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color);      /* w hay h không dương thì thôi */
void paint_disc(lv_layer_t *l, int x, int y, int r, uint32_t color);
void paint_ring(lv_layer_t *l, int x, int y, int r, int thick, uint32_t color, int opa);     /* opa % */
/* Khối chữ rộng w, mép trên ở y, tự xuống dòng */
void paint_block(lv_layer_t *l, const char *t, int x, int y, int w, int px, int space, uint32_t color);
void paint_word(lv_layer_t *l, const char *t, int x, int baseline, int px, uint32_t color);  /* một dòng, giãn chữ theo text_space() */
void paint_word_spaced(lv_layer_t *l, const char *t, int x, int baseline, int px, int space, uint32_t color);

int text_space(int px);                       /* khoảng cách chữ: chữ trên 60 px thì sít lại */
int text_width(const char *t, int px);        /* không tính text_space() */
/* t đang giữ n byte đầu của câu gốc: bỏ thêm một chữ ở cuối rồi nối dấu ba chấm, t phải dư 4 byte. Trả về n mới */
size_t text_cut(char *t, size_t n);
#endif
