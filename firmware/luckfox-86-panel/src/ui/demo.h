/* Chế độ demo (biến môi trường VELA_DEMO): dữ liệu mẫu và các phiên thoại diễn sẵn, không cần server.
 * Dùng cho phần giao diện chưa có nguồn dữ liệu thật. Không đặt VELA_DEMO thì không làm gì. */
#ifndef DEMO_H
#define DEMO_H
#include <stdbool.h>

/* what: các từ mua|may|nang, nhac, viec, hengio, cau1..cau9 (diễn ngay câu đó), cách nhau bằng dấu phẩy */
void demo_init(const char *what);
bool demo_on(void);
bool demo_call(void);                         /* diễn câu kế tiếp, hoặc dừng câu đang diễn; false = không ở chế độ demo */
void demo_play(int n);                        /* 1..9 */
int  demo_level(void);                        /* mức tiếng giả 0..100; -1 nếu không đang diễn */
#endif
