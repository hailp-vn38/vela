/* Phát Opus 24 kHz ở luồng riêng. Một lượt nói: speaker_push × n, speaker_end, rồi on_done. */
#ifndef SPEAKER_H
#define SPEAKER_H
#include <stdbool.h>
#include <stdint.h>

void speaker_start(void (*on_done)(void));    /* on_done: loa đã phát hết lượt, gọi từ luồng phát */
void speaker_push(const uint8_t *pkt, int len); /* hàng đợi đầy thì chặn tới khi có chỗ */
void speaker_end(void);                       /* đã nhận đủ gói của lượt */
void speaker_abort(void);                     /* bỏ lượt đang phát ngay */
bool speaker_idle(void);                      /* không còn gì để phát */
void speaker_wait_free(void);                 /* trước khi mở loa cho tiếng khác: chờ micro đóng hẳn và giọng máy đọc xong */

int  speaker_level(void);                     /* độ to 0..100 của tiếng đang phát */
int  speaker_volume(void);                    /* 0..100 */
void speaker_set_volume(int pct, bool save);
void speaker_scale(int16_t *s, int n);        /* chỉnh theo âm lượng */
void speaker_rise(int ms);                    /* báo thức: to dần từ rất nhỏ trong từng này ms, tới âm lượng đã chọn nhưng ít nhất 30 %. 0 = thôi */
#endif
