/* Thiết bị âm thanh S16 mono. Bo: tiến trình aplay/arecord; máy tính: SDL (pcm_sim.c). */
#ifndef PCM_H
#define PCM_H
#include <stdbool.h>
#include <stdint.h>

#define MIC_RATE 16000
#define SPK_RATE 24000
#define MUSIC_RATE 48000
#define MIC_FRAME (MIC_RATE * 60 / 1000)      /* 60 ms, theo WebSocket Voice Protocol V1 */
#define SPK_FRAME (SPK_RATE * 60 / 1000)

int  pcm_level(const int16_t *s, int n);     /* độ to 0..100, cho Orb (mic.c) */

/* Thiết bị treo cũng không được chặn mãi: quá khoảng 2 giây không nhúc nhích thì coi là hỏng */
bool pcm_out_open(int rate);                  /* lời đọc và nhạc dùng chung một loa, không mở cùng lúc */
bool pcm_out_write(const int16_t *s, int n);  /* chặn theo nhịp phát; false = thiết bị hỏng hoặc bị ngắt */
void pcm_out_close(void);                     /* chờ phát hết rồi đóng */
void pcm_out_abort(void);                     /* cắt tiếng ngay; gọi được từ luồng khác */

/* Tiếng ngắn ở MIC_RATE, trả về ngay. Cùng tần số với micro nên phát được cả khi micro đang mở; pcm_out_open cắt nó nếu chưa dứt */
void pcm_chime(const int16_t *s, int n);

bool pcm_in_open(void);
bool pcm_in_read(int16_t *s, int n);          /* chặn tới khi đủ n mẫu */
void pcm_in_close(void);
#endif
