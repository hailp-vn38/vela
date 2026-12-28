/* Mỗi màn là một screen_t, tự vẽ cả phần đầu trên root 720x720 */
#ifndef SCREENS_H
#define SCREENS_H
#include "lvgl.h"

typedef struct {
    void (*create)(lv_obj_t *root);
    void (*destroy)(void);                    /* xóa timer; object do khung tự xóa */
    uint32_t ring[2];                         /* hai vòng màu lúc chuyển màn (bloom.h), ngoài rồi trong; bỏ trống = tím */
    bool (*busy)(void);                       /* có thứ đang làm dở (chữ đang gõ, đang nối): trời đổi thì chưa dựng lại màn. Bỏ trống = không có */
} screen_t;

extern const screen_t screen_home, screen_music, screen_wifi, screen_server;
extern const screen_t screen_weather, screen_place, screen_slogan, screen_timer, screen_calendar, screen_reminder, screen_todo;
extern const screen_t screen_system;           /* màn Cài đặt; mở bằng system_open(). Cài đặt nhanh ở quick.h */
void system_open(void);
extern const screen_t screen_web;              /* địa chỉ và mã PIN của trang web trên panel */
extern const screen_t screen_music_search;     /* gõ tên bài, chọn trong các bài tìm được */
extern const screen_t screen_explore, screen_music_list;      /* khám phá, danh sách bài (mở bằng list_open) */
extern const screen_t screen_lyrics;           /* lời bài hát */
extern const screen_t screen_speaker;          /* tìm và nối loa Bluetooth, xem speakers.h */
void speaker_find_open(void);                 /* như trên, nhưng vào thẳng phần tìm loa dù đang dùng loa khác */
void speaker_sheet_open(lv_obj_t *page);      /* bảng chọn nơi phát, nổi trên màn nhạc */
void speaker_sheet_update(void);              /* gọi định kỳ khi bảng có thể đang mở */
void speaker_wave_init(void);                 /* sóng báo nối hỏng, mất loa; nổi trên mọi màn */
void music_open(void);                        /* màn nhạc; chưa có bài thì mở màn Khám phá */
void music_search_show(void);                 /* hiện kết quả của player_search() vừa gọi */
void place_open(const screen_t *from);        /* màn chọn nơi; from: màn quay về, NULL = màn chính */
void weather_open(void);                      /* màn thời tiết; chưa chọn nơi thì mở màn chọn nơi */
extern const screen_t screen_briefing;
extern const screen_t screen_news, screen_news_page;           /* chồng báo; một tin, mở bằng news_open() ở news_parts.h */
extern const screen_t screen_album;            /* ảnh tải lên từ trang web */
void briefing_open(void);                     /* bản tin buổi sáng: mở màn và nhờ server đọc */
extern const screen_t screen_pick;             /* chọn ghim, xem pins.h */
extern const screen_t screen_hello, screen_code, screen_done;      /* thiết lập ban đầu, xem setup.h */

#define SCREEN_EDGE 32                        /* dải sát mép trên và mép dưới, chỉ nhận cú vuốt */

void screens_init(void);
void screen_open(const screen_t *s);
void screen_back(void);                       /* về màn đã mở ra màn này */
void screen_reload(void);                     /* dựng lại màn đang mở, ví dụ vừa đổi ngôn ngữ */
bool screen_is(const screen_t *s);

void talk_init(void);                         /* lớp thoại nổi trên mọi màn */
void talk_call(void);                         /* bấm micro, hoặc chạm lúc đang thoại */

void screensaver_init(void);
void screensaver_show(void);                  /* nghỉ màn ngay */
void screensaver_hide(void);
bool screensaver_active(void);
int screensaver_idle(void);                   /* số giây chờ trước khi nghỉ màn; 0 = không nghỉ */
void screensaver_set_idle(int s);             /* 0, hoặc 15..600 */
int screensaver_light(bool night);            /* % đèn nền lúc nghỉ; không bao giờ sáng hơn mức đang dùng */
void screensaver_set_light(bool night, int pct, bool save);
void screensaver_relight(void);               /* đang nghỉ màn mà các mức sáng vừa đổi: đặt lại đèn nền */
#endif
