/* Lời của bài đang phát, cho màn lời bài hát: lời mẫu ở chế độ demo, còn lại lấy từ song_lyrics.h. Chỉ gọi trên luồng LVGL */
#ifndef LYRICS_H
#define LYRICS_H
#include <stdbool.h>

typedef struct { int at; const char *text; } lyric_t;      /* at: ms từ đầu bài; text rỗng: đoạn dạo nhạc */
typedef struct { bool timed; const lyric_t *line; int count; } lyrics_t;      /* timed: có mốc thời gian, tùy bài */

const lyrics_t *lyrics_now(void);             /* NULL: không có lời, hoặc chưa tải xong. Lời đổi thì con trỏ đổi */
bool lyrics_loading(void);
#endif
