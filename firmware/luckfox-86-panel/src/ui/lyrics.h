/* Lời của bài đang phát, cho màn lời bài hát. Hiện chỉ có lời mẫu của chế độ demo; có nguồn thật thì thay lyrics.c */
#ifndef LYRICS_H
#define LYRICS_H
#include <stdbool.h>

typedef struct { int at; const char *text; } lyric_t;      /* at: ms từ đầu bài; text rỗng: đoạn dạo nhạc */
typedef struct { bool timed; const lyric_t *line; int count; } lyrics_t;      /* timed: có mốc thời gian, tùy bài */

const lyrics_t *lyrics_now(void);             /* NULL: bài này không có lời. Lời đổi thì con trỏ phải đổi */
#endif
