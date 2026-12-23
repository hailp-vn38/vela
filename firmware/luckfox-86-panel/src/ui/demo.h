/* Chế độ demo (biến môi trường VELA_DEMO): dữ liệu mẫu và các phiên thoại diễn sẵn, không cần server.
 * Dùng cho phần giao diện chưa có nguồn dữ liệu thật. Không đặt VELA_DEMO thì không làm gì. */
#ifndef DEMO_H
#define DEMO_H
#include "home_data.h"
#include "library.h"
#include <stdbool.h>

/* what: các từ mua|may|nang, nhac, viec | viec1..viec7 (số lời nhắc), hengio | hengio2 | hengio3, tin | tinx<chủ đề><tin> (mở một tin, vd tinx01) | tinnghe (đang đọc), loa | loamat | loakhong (loa Bluetooth, xem speakers.h), cau1..cau9 (diễn ngay câu đó),
 * reo | reodai (đến giờ nhắc), hetgio, toigio (hết giờ hẹn, đến giờ nhắc sau 3 giây), baothuc (báo thức sau 3 giây), loi1..loi7 (báo lỗi, thứ tự như voice_fault_t), cách nhau bằng dấu phẩy */
void demo_init(const char *what);
bool demo_on(void);
bool demo_call(void);                         /* diễn câu kế tiếp, hoặc dừng câu đang diễn; false = không ở chế độ demo */
void demo_play(int n);                        /* 1..9 */
void demo_event(char what);                   /* r, d: đến giờ nhắc (ngắn, dài); t: hết giờ hẹn; l: lỗi kế tiếp */
void demo_music(music_cmd_t cmd, int at);     /* giả làm trình phát; at: giây, cho MUSIC_SEEK */
void demo_play_list(const album_t *list, int at);      /* at: bài thứ mấy trong danh sách, từ 0 */
const album_t *demo_list(int *at);            /* danh sách đang phát; NULL: không có nhạc, hoặc không ở chế độ demo */
int  demo_level(void);                        /* mức tiếng giả 0..100; -1 nếu không đang diễn */
#endif
