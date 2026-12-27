/* Bài đang phát, cho giao diện. Chỉ gọi trên luồng LVGL */
#ifndef MUSIC_DATA_H
#define MUSIC_DATA_H
#include "lvgl.h"
#include "lyrics.h"
#include "player.h"
#include <stdbool.h>

typedef struct {
    bool on;                                  /* đang có bài, kể cả lúc tạm dừng */
    bool paused, shuffle, repeat;             /* repeat: lặp một bài */
    char id[32], title[64], artist[64];       /* artist: là câu báo lỗi khi không phát được */
    uint32_t color, accent;
    int length, at;                           /* giây; at: đã phát bao nhiêu */
} music_t;
const music_t *music_now(void);

/* Lệnh điều khiển nhạc từ các nút */
typedef enum { MUSIC_PAUSE, MUSIC_NEXT, MUSIC_PREV, MUSIC_SHUFFLE, MUSIC_REPEAT, MUSIC_SEEK } music_cmd_t;
void music_command(music_cmd_t cmd, int at);  /* at: giây, cho MUSIC_SEEK */
void music_seek_ms(int ms);
int music_played_ms(void);                    /* như at, tính bằng mili giây, tăng đều để chạy hình */
void music_play_list(const track_t *t, int n, int at);      /* phát từ bài thứ at, tính từ 0 */
bool music_play_query(const char *query);     /* tìm rồi phát bài đầu tiên; false: nguồn này không tìm được (demo) */
void music_sync(void);                        /* hỏi lại trạng thái ngay, không đợi nhịp */
void music_init(void);
/* Nhãn đĩa: ảnh bìa, chưa có bìa thì hai màu của bài; tự xoay khi đang phát. img là đĩa vẽ bằng disc_render() với nguồn là
 * lv_image_dsc_t, tâm nhãn (cx,cy), bán kính r, độ sáng pct %. Vẽ lại đĩa thì gọi music_label_draw() */
void music_label(lv_obj_t *img, int cx, int cy, int r, int pct);
void music_label_draw(lv_obj_t *img);

/* ---- nguồn nhạc: trình phát thật (player.h), hoặc bài mẫu của chế độ demo (demo_music.c) ---- */
typedef struct {
    void (*get)(music_t *out);
    int  (*ms)(void);
    bool (*sounding)(void);                   /* đĩa có quay không */
    bool (*cover)(uint32_t *out, unsigned *seen);      /* như player_cover(); NULL: nguồn không có ảnh */
    void (*command)(music_cmd_t cmd, int at);
    void (*seek_ms)(int ms);
    void (*play_list)(const track_t *t, int n, int at);
    bool (*play_query)(const char *query);
    const lyrics_t *(*lyrics)(void);
    bool (*lyrics_loading)(void);
} music_source_t;
void music_use(const music_source_t *s);
#endif
