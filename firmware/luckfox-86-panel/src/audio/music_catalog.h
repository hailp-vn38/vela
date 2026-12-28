/* Kho nhạc: gợi ý, bảng xếp hạng, nghệ sĩ và các bài của một danh sách, lấy qua music-player (player.h).
 * Mọi hàm gọi được từ luồng bất kỳ và trả về ngay. */
#ifndef MUSIC_CATALOG_H
#define MUSIC_CATALOG_H
#include "player.h"

#define CATALOG_SHELF 10                      /* số bìa mỗi kệ */
#define CATALOG_TRACKS PLAYER_LIST
#define CATALOG_ART 320                       /* cạnh ảnh bìa, cùng số với ART_SIDE của music-player */

/* art: tệp ảnh CATALOG_ART×CATALOG_ART, XRGB8888, rỗng nếu không có; color: nền hợp với ảnh, 0 nếu không có */
typedef struct { char kind[12], id[80], title[96], sub[96], art[192]; uint32_t color; } card_t;
typedef struct {
    card_t picks, chart, lists[CATALOG_SHELF], artists[CATALOG_SHELF];
    track_t picks_track[CATALOG_TRACKS], chart_track[CATALOG_TRACKS];
    int picks_n, chart_n, lists_n, artists_n;
} catalog_t;

typedef enum { CATALOG_LOADING, CATALOG_READY, CATALOG_FAILED } catalog_state_t;
void catalog_load(void);                      /* tải lại; bản cũ còn dùng được tới khi có bản mới */
catalog_state_t catalog_state(void);
bool catalog_get(catalog_t *out, unsigned *seen);      /* false = chưa có gì mới từ lần trước */

void catalog_open(const char *kind, const char *id);
int  catalog_page(track_t out[CATALOG_TRACKS]);        /* số bài của danh sách vừa mở; -1 đang tải, -2 không tải được */

/* ---- player.c gọi, trên luồng sự kiện ---- */
void catalog_event(const struct cJSON *e);
void catalog_lost(void);                      /* music-player đã thoát */
#endif
