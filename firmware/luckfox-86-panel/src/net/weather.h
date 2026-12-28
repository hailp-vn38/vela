/* Thời tiết lấy từ Open-Meteo (HTTP thường, không cần khóa). Một luồng nền lấy lại mỗi 30 phút, hỏng thì thử lại sau 30 giây.
 * Nơi đã chọn lưu ở khóa "place". Các hàm weather_* gọi được từ mọi luồng. */
#ifndef WEATHER_H
#define WEATHER_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>

#define WX_DAYS 8
#define WX_HOURS (WX_DAYS * 24)
#define WX_FOUND 5

typedef enum { WX_CLEAR, WX_PARTLY, WX_CLOUDY, WX_FOG, WX_SNOW, WX_DRIZZLE, WX_HEAVY, WX_STORM } wx_kind_t;   /* từ WX_DRIZZLE là có mưa */
typedef struct { int temp, feels, humidity, wind, chance; wx_kind_t kind; } wx_hour_t;     /* chance: xác suất mưa, % */
typedef struct { int high, low; wx_kind_t kind; time_t sunrise, sunset; } wx_day_t;
typedef struct {
    time_t start;                             /* 0 giờ của ngày đầu, theo giờ nơi đó */
    int offset;                               /* giây lệch so với UTC */
    int hours, days;                          /* số giờ, số ngày có dữ liệu */
    wx_hour_t hour[WX_HOURS];
    wx_day_t day[WX_DAYS];
} wx_t;
typedef struct { char name[64], area[96]; double lat, lon; } place_t;

/* ---- tính toán thuần ---- */
int weather_parse(const char *json, wx_t *out);                       /* 0, hoặc -1 nếu hỏng */
int places_parse(const char *json, place_t out[WX_FOUND]);            /* số nơi tìm thấy, -1 nếu hỏng */
int weather_hour(const wx_t *w, time_t now);                          /* chỉ số giờ hiện tại; -1 nếu không đủ 24 giờ tới */
const char *weather_name(wx_kind_t k, bool night);
void weather_summary(const wx_t *w, int from, bool night, char *out, size_t cap);   /* "Nhiều mây. Mưa từ 15:00 đến 19:00" */

/* ---- lấy dữ liệu ---- */
typedef enum { WX_LOADING, WX_READY, WX_FAILED } wx_state_t;          /* kết quả lần lấy gần nhất */
void weather_start(void);
bool weather_place(char *name, size_t cap);                           /* false: chưa chọn nơi */
void weather_set_place(const place_t *p);
uint32_t weather_version(void);                                       /* tăng khi dữ liệu, trạng thái hoặc kết quả tìm đổi */
wx_state_t weather_get(wx_t *out, int *age_s);                        /* age_s: -1 nếu chưa có dữ liệu, khi đó out không đổi */
int weather_search(const char *name);                                 /* trả về số của lần tìm; panel và trang web cùng tìm thì lần sau thay lần trước */
int weather_found(int search, place_t out[WX_FOUND]);                 /* số nơi; -1 đang tìm, -2 lỗi mạng, -3 đã có lần tìm khác thay */
#endif
