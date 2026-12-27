/* Lưới 4x4 của màn ghim: có những mục nào, mục nào nằm ở ô nào. Không đụng tới LVGL.
 * Ô đánh số hàng * 4 + cột. Lưu ở khóa "pin_cells", dạng "mục:ô mục:ô". Khóa cũ "pins" (bit i = mục i) chỉ còn đọc để chuyển sang */
#ifndef PIN_GRID_H
#define PIN_GRID_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Số thứ tự được lưu lại: thêm mục thì thêm vào cuối */
typedef enum { PIN_VOLUME, PIN_BRIGHT, PIN_TIMER, PIN_WAKE, PIN_REST, PIN_MUSIC, PIN_WEATHER, PIN_REMINDER, PIN_QUIET,
               PIN_CALENDAR, PIN_EXPLORE, PIN_SYSTEM, PINS } pin_t;
typedef struct { const char *name, *icon; uint32_t color; int w, h; } pin_info_t;
extern const pin_info_t PIN[PINS];
extern int pin_at[PINS];                      /* ô ở góc trái trên của mục; -1 = không ghim */

void pin_load(void);
bool pin_free(int cell);
int pin_place(pin_t p, int cell);             /* chỗ đặt vừa mục p mà có chứa ô cell; -1 = không vừa */
void pin_set(pin_t p, int cell);              /* đặt và lưu; -1 = bỏ ghim */
#endif
