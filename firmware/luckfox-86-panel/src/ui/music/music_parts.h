/* Mảnh dùng chung của màn Khám phá và màn Danh sách nhạc */
#ifndef MUSIC_PARTS_H
#define MUSIC_PARTS_H
#include "library.h"
#include "lvgl.h"

#define MUSIC_INK music_ink()                 /* chữ, theo theme */
#define MUSIC_KEY music_key()                 /* nút chính và phần đã phát; chữ trên đó là MUSIC_DARK */
#define MUSIC_DARK lv_color_hex(0x1a1530)
#define MINI_H 84                             /* thanh đang phát ở đáy */

lv_color_t music_ink(void);
lv_color_t music_key(void);
/* Nền và màu chữ của một nút. on: như nút chính; off: nền lúc tắt ở Vịnh biển, tier: bậc ruộng dùng lúc tắt; Thành phố là ô kính */
void music_pill(lv_obj_t *o, bool on, uint32_t off, int tier);

/* Phần rộng w tính từ cột `from` của đĩa đường kính d, ngoài đĩa trong suốt */
lv_obj_t *disc_picture(lv_obj_t *p, int x, int y, int d, int from, int w, uint32_t color, uint32_t accent);
lv_obj_t *cover_picture(lv_obj_t *p, int x, int y, const album_t *a, bool small);    /* 320 px, small: 216 px; không có ảnh thì ô màu */
lv_obj_t *artist_picture(lv_obj_t *p, int x, int y, int d, const album_t *a);         /* đĩa có ảnh nghệ sĩ ở giữa */

/* trong sự kiện vẽ: thuyền nổi tại (x, sea), và mặt nước tối phủ từ `sea` tới đáy màn */
void draw_boat(lv_layer_t *l, int x, int sea, lv_color_t sail);
void draw_sea(lv_layer_t *l, int sea);

void minibar_create(lv_obj_t *p);             /* tạo sau cùng để nằm trên */
bool minibar_update(void);                    /* gọi định kỳ; false: không có nhạc, thanh đang ẩn */

void list_open(const album_t *a);             /* đang phát chính nó thì cuộn tới bài đang phát */
#endif
