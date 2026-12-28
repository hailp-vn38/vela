/* Cảnh của màn chính kéo dài sang hai màn bên, đổi theo giờ và thời tiết cùng màn chính.
 * Vịnh: một dải đồi tô màu và vài mảng vẽ. Ruộng bậc thang, Thành phố: mỗi màn một ảnh, giữ trong RAM (4 MB) để quay về màn chính khỏi giải nén lại */
#ifndef PANO_H
#define PANO_H
#include "scene.h"
void pano_create(lv_obj_t *left, lv_obj_t *right);
void pano_set(scene_t s);
uint32_t pano_ledge(void);                    /* màu thềm giữa hai dãy nhà */
uint32_t pano_column(void);                   /* màu phần trống của cột mức */
#endif
