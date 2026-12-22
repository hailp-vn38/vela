/* Kho nhạc cho màn Khám phá và Danh sách. Hiện chỉ có dữ liệu mẫu của chế độ demo; có nguồn thật thì thay library.c */
#ifndef LIBRARY_H
#define LIBRARY_H
#include <stdbool.h>
#include <stdint.h>

typedef struct { const char *title, *artist; uint32_t color, accent; int length; } song_t;      /* length: giây */
typedef enum { ALBUM_LIST, ALBUM_SONG, ALBUM_ARTIST } album_kind_t;
typedef struct {
    album_kind_t kind;
    const char *name, *sub;
    uint32_t color, accent;                   /* nền màn; nhãn đĩa */
    int cover;                                /* LIST: bìa 1..7 (assets/nen/bia-*.png); SONG: thứ hạng */
    const uint8_t *songs;                     /* chỉ số trong library_song; SONG thì để trống, bài nằm trong library_chart */
    int count;
} album_t;
typedef struct { const char *name; const album_t *albums; int count; } shelf_t;

#define SHELVES 4
extern const shelf_t library_shelf[SHELVES];
extern const song_t library_song[];
extern const album_t library_chart, *const library_first;      /* first: danh sách demo phát lúc đầu */
#endif
