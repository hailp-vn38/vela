/* Phần dùng chung của hai màn Tin tức: news_screen.c (chồng báo) và news_page.c (một tin). Chỉ gọi trên luồng LVGL */
#ifndef NEWS_PARTS_H
#define NEWS_PARTS_H
#include "news.h"
#include "widgets.h"

extern news_t news;                           /* bản chép của net/news.c; đứng yên khi đang mở một tin */
void news_parts_init(void);
void news_reload(void);                       /* chép ngay, không đợi nhịp */
uint32_t news_shown(void);                    /* tăng khi news hoặc trạng thái đổi */
void news_mark_seen(void);                    /* đã xem hết tin hiện có: nhà Tin tức thôi đếm */

bool news_night(void);                        /* 22h đến 6h: màu tối */
uint32_t news_paper(int color);               /* nền của chủ đề, theo ngày đêm */
uint32_t news_dark(int color);
lv_color_t news_ink(int color);
uint32_t news_glow(int color);                /* màu nhuốm ô kính ở Thành phố */
/* Bờ ruộng cao LAND_EDGE giữa hai tờ, tâm ở y; tờ dưới màu fill */
void news_edge(lv_obj_t *p, int y, uint32_t fill);

int news_lines(const char *text, int px, int step, int w);              /* số dòng khi chữ cỡ px, dòng cách step, rộng w */
/* Đoạn chữ tối đa `lines` dòng, mép trên dòng đầu ở y; dài quá thì cắt bằng dấu ba chấm */
lv_obj_t *news_text(lv_obj_t *p, int px, int step, lv_color_t c, int x, int y, int w, int lines, const char *text);
/* Ảnh của bài phủ khung w x h, đặt trong px (NEWS_PHOTO_SIZE byte đã có ảnh) */
void news_picture(lv_obj_t *p, lv_image_dsc_t *dsc, const uint8_t *px, int x, int w, int h);
/* Nút hình viên thuốc: chữ, icon đứng trước hoặc sau; icon NULL thì vẽ ô vuông (dừng) */
lv_obj_t *news_pill(lv_obj_t *p, int x, int y, int w, int h, lv_color_t bg, lv_color_t c, const char *icon, bool icon_last, const char *text, lv_event_cb_t cb);

/* ---- news_page.c ---- */
void news_open(int topic, int item);
void news_listen(void);                       /* đọc hai tin mới nhất của mỗi chủ đề */
#endif
