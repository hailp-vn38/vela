/* Theme Ruộng bậc thang ở các màn ngoài ba màn chính: bảng màu theo cảnh và những hình dùng chung, vẽ trong sự kiện vẽ.
 * Mẫu: docs/giao-dien/man-theo-canh.html */
#ifndef LAND_H
#define LAND_H
#include "scene.h"

/* sky: nền trời rồi ba vòng quanh mặt trời, từ ngoài vào. tier: tám bậc từ cao xuống thấp, từ bậc light trở xuống dùng chữ sáng */
typedef struct { uint32_t ink, sky[4], sun, tier[8], bank, water, glint, ripe; int light; } land_t;

#define LAND_DARK 0x17301d                    /* chữ trên bậc sáng và trên lúa chín */
#define LAND_EDGE 16                          /* mép bậc cao chừng này, nửa trên nửa dưới y */

bool land_on(void);
const land_t *land(void);                     /* của scene_screen() */
const land_t *land_of(scene_t s);
uint32_t land_ink(const land_t *c, int tier);
uint32_t land_wet(const land_t *c);           /* chữ nằm trên nước */

void land_rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color);
void land_disc(lv_layer_t *l, int x, int y, int r, uint32_t color);
void land_sun(lv_layer_t *l, const land_t *c, int x, int y, int pct);               /* ba vòng và mặt trời; nền trời người gọi tự tô */
const lv_image_dsc_t *land_strip(int i, bool line);                                /* mép bậc 720 x LAND_EDGE để tô màu: phần đất, hoặc chỉ đường bờ */
void land_edge(lv_layer_t *l, int x, int y, int i, uint32_t fill, uint32_t bank);  /* chỉ mép; i chẵn lẻ lệch pha nhau */
void land_tier(lv_layer_t *l, const land_t *c, int y, int i, uint32_t fill);        /* mép và đất tới đáy màn */
void land_glint(lv_layer_t *l, const land_t *c, int x, int y, int w);
void land_house(lv_layer_t *l, int x, int y, int pct);                             /* x, y: góc trái trên */
void land_stork(lv_layer_t *l, int x, int y, int pct);                             /* x, y: chỗ đứng */
void land_reeds(lv_layer_t *l, int x, int y, int n, int step, uint32_t color);       /* n bụi lúa, gốc ở y */
void land_rain(lv_layer_t *l, const land_t *c);              /* chỉ vẽ khi c là cảnh mưa */
#endif
