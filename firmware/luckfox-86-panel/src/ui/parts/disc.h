/* Đĩa nhạc vẽ bằng phần mềm ra ảnh ARGB8888 */
#ifndef DISC_H
#define DISC_H
#include <stdbool.h>
#include <stdint.h>
/* Tâm (cx,cy), bán kính r. Hai góc phải bo tròn `corner` px để khớp mép ô. clear: ngoài đĩa trong suốt, không thì tô màu song */
void disc_render(uint32_t *px, int w, int h, float cx, float cy, float r, uint32_t song, uint32_t accent, int corner, bool clear);
/* Vẽ lại nhãn giữa của đĩa trên: tâm (cx,cy), bán kính nhãn r, bằng ảnh vuông side×side xoay angle radian; pct: độ sáng của ảnh */
void disc_label(uint32_t *px, int w, int h, float cx, float cy, float r, const uint32_t *pic, int side, float angle, int pct);
/* Thu nhỏ ảnh vuông from×from còn to×to */
void disc_scale(uint32_t *out, int to, const uint32_t *pic, int from);
#endif
