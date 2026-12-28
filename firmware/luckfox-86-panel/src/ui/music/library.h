/* Kho nhạc cho màn Khám phá và Danh sách: lấy từ music_catalog.h, hoặc dữ liệu mẫu đưa vào bằng library_demo(). Chỉ gọi trên luồng LVGL */
#ifndef LIBRARY_H
#define LIBRARY_H
#include "player.h"
#include <stdbool.h>
#include <stdint.h>

typedef enum { ALBUM_LIST, ALBUM_SONG, ALBUM_ARTIST } album_kind_t;
typedef struct {
    album_kind_t kind;
    const char *name, *sub;
    uint32_t color, accent;                   /* nền màn; nhãn đĩa */
    int cover;                                /* LIST: bìa 1..7 (assets/nen/bia-*.png); SONG: thứ hạng */
    int count;
    const char *type, *id;                    /* loại và id để mở bằng catalog_open() */
    const char *art;                          /* tệp ảnh bìa; NULL hoặc rỗng: không có */
    const track_t *tracks;                    /* các bài đã có sẵn, count bài; NULL: phải mở mới biết. SONG: để trống, bài nằm trong library_chart */
} album_t;
typedef struct { const char *name; const album_t *albums; int count; } shelf_t;

#define SHELVES 4
extern shelf_t library_shelf[SHELVES];        /* kệ trống thì ẩn */
extern album_t library_chart;                 /* các bài ở kệ Thịnh hành */

typedef enum { LIBRARY_LOADING, LIBRARY_READY, LIBRARY_FAILED } library_state_t;
library_state_t library_state(void);        /* đã có bản nào rồi thì luôn READY */
library_state_t library_load_state(void);   /* của lần tải gần nhất */
unsigned library_version(void);               /* đổi mỗi khi các kệ có nội dung mới */
void library_load(void);                      /* tải lại; bản cũ còn dùng tới khi có bản mới */
void library_tick(void);                      /* gọi định kỳ */

const album_t *library_open(const album_t *a);         /* mở danh sách; con trỏ trả về dùng được tới lần mở sau */
int  library_count(const album_t *a);         /* a: do library_open() trả về. Số bài; -1 đang tải, -2 không tải được */
const track_t *library_song_at(const album_t *a, int i);
int  library_current(const album_t *a);       /* bài đang phát nằm ở dòng nào; -1: không có */
void library_play(const album_t *a, int at);  /* chưa tải các bài thì tải xong mới phát */
const album_t *library_playing(void);         /* danh sách đang phát; NULL: không có nhạc, hoặc đang phát thứ khác */
void library_demo(const shelf_t shelf[SHELVES], const album_t *ranking);      /* kệ có sẵn, không tải gì nữa. ranking: các bài ở kệ Thịnh hành; chuỗi và mảng phải còn mãi */
#endif
