/* Báo thức đang reo: nhạc to dần, đèn nền sáng dần, trời hửng lên. alert.c giữ hàng đợi và gọi các hàm ở đây */
#ifndef ALARM_H
#define ALARM_H
#include "lvgl.h"
#include <stdbool.h>

#define ALARM_MS (10 * 60 * 1000)             /* không ai chạm thì reo bấy lâu rồi thôi */

void alarm_start(bool dark);                  /* dark: màn đang nghỉ, đèn nền sáng dần từ mức thấp nhất */
bool alarm_sound(void);                       /* gọi đều lúc đang reo và không thoại; false = không có nhạc, phải kêu chuông */
void alarm_light(void);                       /* gọi đều lúc đang reo */
void alarm_stop(void);

/* Cảnh bình minh: dựng lên cover, vẽ mặt trời trong sự kiện vẽ của cover, step 0..ALARM_STEPS */
#define ALARM_STEPS 24
int alarm_step(void);                         /* nấc theo thời gian đã reo; đã thôi reo thì là nấc cuối */
void alarm_build(lv_obj_t *cover, int step, const char *text, lv_event_cb_t snooze);
void alarm_draw(lv_layer_t *layer, int step);
void alarm_clear(void);                       /* trả lại ảnh của cảnh Thành phố; gọi khi cover không còn là báo thức */
#endif
