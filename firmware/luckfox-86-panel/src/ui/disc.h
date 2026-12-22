/* Đĩa nhạc vẽ bằng phần mềm ra ảnh ARGB8888 */
#ifndef DISC_H
#define DISC_H
#include <stdint.h>
/* Tâm (cx,cy), bán kính r. Hai góc phải bo tròn `corner` px để khớp mép ô */
void disc_render(uint32_t *px, int w, int h, float cx, float cy, float r, uint32_t song, uint32_t accent, int corner);
#endif
