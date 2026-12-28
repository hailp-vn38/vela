/* Dự báo trên luồng LVGL: chép từ net/weather.c, chọn giờ hiện tại và điền home_data.weather. Bản demo có dự báo giả */
#ifndef FORECAST_H
#define FORECAST_H
#include "home_data.h"
#include "weather.h"
void forecast_init(void);
void forecast_update(void);                   /* điền lại home_data.weather ngay, khỏi chờ nhịp mỗi giây */
const wx_t *forecast_get(int *now);           /* now: chỉ số giờ hiện tại; NULL nếu chưa có hoặc đã quá cũ */
uint32_t forecast_version(void);              /* đổi khi có số mới, sang giờ khác, hoặc đổi trạng thái */
int forecast_age(void);                       /* số giây từ lần lấy gần nhất */
bool forecast_place(char *name, size_t cap);
void forecast_demo(int temp, sky_t sky);
sky_t forecast_sky(wx_kind_t k);              /* trời của cảnh vịnh ứng với kiểu thời tiết */
const char *forecast_icon(wx_kind_t k, bool night);
bool forecast_night(const wx_t *w, int hour);
#endif
