/* Dáng theo cảnh nền của những màn nhập chữ, chọn trong danh sách và báo một điều ngắn: thiết lập, Wi-Fi, server, slogan, tìm nhạc, chọn nơi, trang web.
 * Mỗi màn tự dựng object với màu Vịnh biển; các hàm này thêm nền, đổi màu và dời chỗ khi đang ở Ruộng bậc thang hay Thành phố.
 * Mẫu: docs/giao-dien/man-theo-canh.html */
#ifndef FORM_H
#define FORM_H
#include "city.h"

typedef enum {
    FORM_TYPING, FORM_SLOGAN, FORM_PASS, FORM_PAD, FORM_PAD_BAD,        /* có bàn phím; SLOGAN và PAD_BAD bỏ mặt trời vì góc phải có nút hay chữ */
    FORM_ROWS, FORM_TILES, FORM_WEB,
    FORM_FIELD, FORM_HELLO, FORM_DONE, FORM_CODE,            /* ít chữ: đồng ruộng, hay ảnh thành phố để nét */
    FORM_PLAIN                                /* Thành phố: chỉ có ảnh nền; Ruộng bậc thang: như FORM_FIELD */
} form_t;

/* Ở Vịnh biển: INPUT và BAD là màu của stage_input(), các phần còn lại giữ màu lúc dựng */
typedef enum { PART_INPUT, PART_BAD, PART_MAIN, PART_OFF, PART_BTN, PART_WIPE, PART_KEY, PART_FN, PART_SPACE } part_t;

bool form_bay(void);                          /* đang ở Vịnh biển: màn tự vẽ nền của nó */
bool form_back(lv_obj_t *page, form_t kind, city_t look);              /* gọi trước khi dựng các thứ khác lên page; true: ảnh thành phố vừa dựng mới, còn phải city_frost() */
void form_skin(lv_obj_t *o, part_t part);     /* gọi sau khi đã có chữ, hình bên trong */
void form_keyboard(lv_obj_t *page, lv_obj_t *ta, uint32_t key, uint32_t number, uint32_t fn);        /* màu ở Vịnh biển */
void form_row(lv_obj_t *row, int i, uint32_t accent);
void form_tile(lv_obj_t *tile, int i, bool on);
#endif
