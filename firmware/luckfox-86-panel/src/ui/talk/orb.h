/* Orb: quả cầu có sóng màu và ba quầng, vẽ bằng phần mềm ra ảnh ARGB8888 vuông */
#ifndef ORB_H
#define ORB_H
#include <stdint.h>
#define ORB_SIZE 200                          /* đủ chứa quầng ở biên độ lớn nhất, tâm ở giữa */
/* up 0..1: mức nổi lên; amp 0..1: biên độ theo tiếng; phase, tilt: rad; a, b: màu chính và phụ */
void orb_render(uint32_t *px, float up, float amp, float phase, float tilt, uint32_t a, uint32_t b);
#endif
