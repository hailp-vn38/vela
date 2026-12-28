/* Tin tức lấy từ vela-server: GET /voice/news và /voice/news/photos/<id>. Một luồng nền hỏi lại mỗi 10 phút, hỏng thì thử lại sau 30 giây,
 * và tải ảnh của những tin giao diện sắp hiện. Các hàm news_* gọi được từ mọi luồng. */
#ifndef NEWS_H
#define NEWS_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>

#define NEWS_TOPICS 8
#define NEWS_ITEMS 8                          /* mỗi chủ đề */
#define NEWS_PHOTO_W 720
#define NEWS_PHOTO_H 316
#define NEWS_PHOTO_SIZE (NEWS_PHOTO_W * NEWS_PHOTO_H * 3)      /* mỗi điểm ba byte lam, lục, đỏ: đúng RGB888 của LVGL */
#define NEWS_WANTED 3

typedef struct {
    int64_t id;
    time_t at, found;                         /* giờ đăng; giờ server lấy về */
    bool photo;
    char title[512], source[96], summary[1200];               /* summary rỗng: chưa có bản tiếng Việt */
} news_item_t;
typedef struct { int color; char name[96]; int count; news_item_t item[NEWS_ITEMS]; } news_topic_t;       /* color: thứ tự chủ đề trên server */
typedef struct { time_t fetched; int count; news_topic_t topic[NEWS_TOPICS]; } news_t;       /* chủ đề có tin mới nhất đứng đầu */

/* ---- tính toán thuần ---- */
int news_parse(const char *json, news_t *out);                        /* 0, hoặc -1 nếu hỏng */
void news_ago(time_t at, time_t now, char *out, size_t cap);          /* "25 phút trước" */
void news_fetched(time_t at, time_t now, char *out, size_t cap);      /* "Lấy lúc 19:00", quá một lượt lấy thì "Tin từ 19:00 hôm qua" */
bool news_old(time_t at, time_t now);
void news_speech(const news_item_t *n, char *out, size_t cap);        /* lời để server đọc */
int news_fresh(const news_t *n, time_t seen);                         /* số tin server lấy về sau lúc seen */

/* ---- lấy dữ liệu ---- */
typedef enum { NEWS_OFF, NEWS_LOADING, NEWS_READY, NEWS_FAILED } news_state_t;      /* OFF: chưa đặt server */
void news_start(void);
void news_retry(void);                        /* lấy lại ngay */
uint32_t news_version(void);                  /* tăng khi danh sách tin hoặc trạng thái đổi */
news_state_t news_get(news_t *out, char *why, size_t cap);            /* hỏng thì out vẫn là tin lấy lần trước (count = 0 nếu chưa có); why: lý do hỏng */
void news_want(const int64_t *ids, int n);    /* ảnh cần có, quan trọng trước; tối đa NEWS_WANTED */
typedef enum { PHOTO_WAIT, PHOTO_READY, PHOTO_NONE } photo_state_t;
photo_state_t news_photo(int64_t id, uint8_t *out);                   /* READY thì đã chép NEWS_PHOTO_SIZE byte ra out */
void news_demo(const news_t *n, const uint8_t *photo);                /* tin mẫu, mọi tin dùng chung một ảnh; gọi trước news_start() thì không hỏi server */
#endif
