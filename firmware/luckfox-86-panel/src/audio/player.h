/* Phát nhạc: chạy music-player (crates/music) làm tiến trình con, giữ hàng đợi và đưa tiếng ra loa.
 * Mọi hàm gọi được từ luồng bất kỳ và trả về ngay, trừ player_hold(). */
#ifndef PLAYER_H
#define PLAYER_H
#include <stdbool.h>
#include <stdint.h>

#define PLAYER_FOUND 5                        /* số bài giữ lại mỗi lần tìm */

#define PLAYER_LIST 50                        /* số bài tối đa của một danh sách */
#define PLAYER_COVER 292                      /* cạnh ảnh bìa, cùng số với COVER_SIDE của music-player */

typedef struct { char id[32], title[96], artist[64]; int seconds; } track_t;
typedef struct {
    bool on;                                  /* đang có bài, kể cả lúc tạm dừng */
    bool paused, shuffle, repeat;             /* repeat: lặp một bài */
    track_t track;
    int at;                                   /* giây */
    char error[64];                           /* vì sao không phát được; rỗng nếu không có gì */
} player_t;

void player_start(void (*on_change)(void));   /* on_change: bắt đầu hoặc thôi cần loa */
void player_get(player_t *out);
int  player_ms(void);                         /* đang ở mili giây thứ mấy của bài; tăng đều khi có tiếng */
/* Chép bìa của bài đang mở, XRGB8888; false = chưa có, hoặc vẫn là bìa lần trước. seen: 0 để lấy lại */
bool player_cover(uint32_t out[PLAYER_COVER * PLAYER_COVER], unsigned *seen);

typedef enum { FIND_PANEL, FIND_WEB, FINDERS } finder_t;      /* màn hình và trợ lý; trang web. Mỗi bên có kết quả riêng */
void player_search(finder_t who, const char *query);
int  player_found(finder_t who, track_t out[PLAYER_FOUND]);  /* số bài; -1 đang tìm, -2 không tìm được */

void player_play(const track_t *t);           /* rồi tới các bài hợp với nó */
void player_play_list(const track_t *t, int n, int at);      /* phát từ bài thứ at, tính từ 0; hết thì tới các bài hợp với bài cuối */
void player_play_query(const char *query);    /* tìm rồi phát bài đầu tiên */
void player_pause(bool on);
void player_skip(int step);                   /* 1 bài sau; -1 bài trước, đang giữa bài thì nghe lại từ đầu */
void player_seek(int at);
void player_seek_ms(int ms);                  /* để tới đúng đầu một câu hát */
void player_stop(void);
void player_shuffle(bool on);
void player_repeat(bool on);

/* Nhường loa. player_hold(true) chờ loa đóng hẳn, vài chục ms; hết người giữ thì nhạc tự phát tiếp */
typedef enum { HOLD_VOICE = 1, HOLD_ALERT = 2 } hold_t;
void player_hold(hold_t who, bool on);
bool player_busy(void);                       /* đang giữ loa hoặc sắp mở: micro không được mở (xem docs/phan-cung.md) */
bool player_waiting(void);                    /* có nhạc đang chờ hết phiên thoại để phát */
bool player_requested(void);                  /* như trên, và nhạc được yêu cầu ngay trong phiên này */

/* ---- cho music_catalog.c ---- */
struct cJSON;
track_t player_track(const struct cJSON *o);  /* một phần tử của "tracks" */
const char *player_bin(void);                 /* tệp chạy music-player; scenery.c cũng dùng */
bool player_command(const char *cmd, const char *kind, const char *id);       /* gửi tới music-player; false = không chạy được nó */
#endif
