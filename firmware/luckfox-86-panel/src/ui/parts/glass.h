/* Ô kính mờ của theme Thành phố. Mỗi màn giữ sẵn một ảnh đã vẽ các tấm kính lên cảnh, ô chỉ chép phần ảnh nằm sau nó:
 * vuốt màn không phải làm mờ hay trộn màu lại. Tốn khoảng 5,5 MB RAM cho ba màn, chỉ khi dùng theme này */
#ifndef GLASS_H
#define GLASS_H
#include "lvgl.h"
#include <stdbool.h>

typedef enum { GLASS_PINS, GLASS_HOME, GLASS_APPS, GLASS_PAGES } glass_page_t;

bool glass_on(void);                          /* theme đang dùng có ô kính */
/* Cảnh mới của một màn: img là ảnh nền, sharp là điểm ảnh của nó, phải còn cho tới lần gọi sau. sharp = NULL: trả bộ nhớ */
void glass_scene(glass_page_t p, lv_obj_t *img, const lv_draw_buf_t *sharp);
void glass_reset(glass_page_t p);             /* xóa mọi tấm kính đã vẽ, gọi khi dựng lại các ô chồng mép nhau */

/* Biến o thành tấm kính bo góc theo radius của nó. full: ô đang bật, đặc màu */
void glass_tile(lv_obj_t *o, glass_page_t p, uint32_t accent, bool full);
void glass_change(lv_obj_t *o, uint32_t accent, bool full);          /* o đã qua glass_tile() */
/* Tấm kính có hình riêng. edge: mép trái và phải ở độ cao y tính từ đỉnh, l >= r là không có gì; từ đỉnh tới roof đậm màu hơn */
typedef void (*glass_edge_t)(int arg, float w, float y, float *l, float *r);
void glass_shape(lv_obj_t *o, glass_page_t p, uint32_t accent, int roof, glass_edge_t edge, int arg);

/* Làm mờ from (720x720) rồi ghi các dòng y1..y2-1 vào to; hai ảnh có thể là một. light: độ sáng còn lại, tint: phần phủ màu tối, % */
bool glass_blur(lv_draw_buf_t *to, int y1, int y2, const lv_draw_buf_t *from, int light, int tint);

lv_color_t glass_ink(uint32_t plain);         /* chữ: trắng trên kính, không thì plain */
lv_color_t glass_glow(uint32_t accent, uint32_t plain);              /* chữ và hình nổi bật: màu riêng của ô, sáng lên một chút */
#endif
