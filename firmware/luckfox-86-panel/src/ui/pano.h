/* Cảnh vịnh kéo dài sang hai bên màn chính: đồi và bến ở bên trái, chân trời và bến ở bên phải. Đổi màu theo cảnh của màn chính */
#ifndef PANO_H
#define PANO_H
#include "scene.h"
void pano_create(lv_obj_t *left, lv_obj_t *right);
void pano_set(scene_t s);
#endif
