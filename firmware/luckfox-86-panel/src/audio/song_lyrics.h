/* Lời của bài đang phát. player.c hỏi music-player mỗi khi một bài bắt đầu.
 * Mọi hàm gọi được từ luồng bất kỳ và trả về ngay. */
#ifndef SONG_LYRICS_H
#define SONG_LYRICS_H
#include "player.h"

#define SONG_LINES 200

/* at: mili giây; text rỗng: đoạn dạo nhạc */
typedef struct { int at; char text[160]; } song_line_t;
typedef struct {
    char id[32];                              /* bài của lời này */
    bool timed;                               /* false: không có mốc thời gian, mọi at là 0 */
    bool loading;
    int n;                                    /* 0: không có lời, hoặc chưa tải xong */
    song_line_t line[SONG_LINES];
} song_lyrics_t;

bool song_lyrics_get(song_lyrics_t *out, unsigned *seen);        /* khoảng 32 KB; false = chưa có gì mới từ lần trước */

/* ---- player.c gọi ---- */
void song_lyrics_want(const char *id);             /* vừa mở bài này: bỏ lời của bài khác */
void song_lyrics_lost(void);                       /* không phát được bài, nên cũng không hỏi lời */
struct cJSON *song_lyrics_ask(const track_t *t);   /* lệnh cần gửi, người gọi xóa; NULL = đã có lời của bài này */
void song_lyrics_event(const struct cJSON *e);
#endif
