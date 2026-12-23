/* Kho nhạc cho màn Khám phá và Danh sách: dữ liệu mẫu ở chế độ demo, còn lại lấy từ music_catalog.h. Chỉ gọi trên luồng LVGL */
#ifndef LIBRARY_H
#define LIBRARY_H
#include "player.h"
#include <stdbool.h>
#include <stdint.h>

typedef struct { const char *title, *artist; uint32_t color, accent; int length; } song_t;      /* length: giây */
typedef enum { ALBUM_LIST, ALBUM_SONG, ALBUM_ARTIST } album_kind_t;
typedef struct {
    album_kind_t kind;
    const char *name, *sub;
    uint32_t color, accent;                   /* nền màn; nhãn đĩa */
    int cover;                                /* LIST: bìa 1..7 (assets/nen/bia-*.png); SONG: thứ hạng */
    const uint8_t *songs;                     /* demo: chỉ số trong library_song; SONG thì để trống, bài nằm trong library_chart */
    int count;
    /* ---- chỉ kho thật dùng ---- */
    const char *type, *id;                    /* loại và id để mở bằng catalog_open() */
    const char *art;                          /* tệp ảnh bìa; NULL hoặc rỗng: không có */
    const track_t *tracks;                    /* các bài đã có sẵn, count bài; NULL: phải mở mới biết */
} album_t;
typedef struct { const char *name; const album_t *albums; int count; } shelf_t;

#define SHELVES 4
extern shelf_t library_shelf[SHELVES];        /* kệ trống thì ẩn */
extern album_t library_chart;                 /* các bài ở kệ Thịnh hành */
extern const song_t library_song[];
extern const album_t *const library_first;    /* danh sách demo phát lúc đầu */

typedef enum { LIBRARY_LOADING, LIBRARY_READY, LIBRARY_FAILED } library_state_t;
library_state_t library_state(void);        /* đã có bản nào rồi thì luôn READY */
library_state_t library_load_state(void);   /* của lần tải gần nhất */
unsigned library_version(void);               /* đổi mỗi khi các kệ có nội dung mới */
void library_load(void);                      /* tải lại; bản cũ còn dùng tới khi có bản mới. Demo thì không làm gì */
void library_tick(void);                      /* gọi định kỳ; demo thì không làm gì */

const album_t *library_open(const album_t *a);         /* mở danh sách; con trỏ trả về dùng được tới lần mở sau */
int  library_count(const album_t *a);         /* a: do library_open() trả về. Số bài; -1 đang tải, -2 không tải được */
song_t library_song_at(const album_t *a, int i);
int  library_current(const album_t *a);       /* bài đang phát nằm ở dòng nào; -1: không có */
void library_play(const album_t *a, int at);  /* chưa tải các bài thì tải xong mới phát */
const album_t *library_playing(void);         /* danh sách đang phát; NULL: không có nhạc, hoặc đang phát thứ khác */
#endif
