/* Thu micro ở luồng riêng. MIC_WAKE: chỉ chờ từ đánh thức, tiếng không rời thiết bị. MIC_SEND: nén Opus 16 kHz/60 ms.
 * Nghe thấy từ đánh thức thì tự chuyển sang MIC_SEND mà không đóng micro, để giữ tiếng nói trong lúc đang kết nối. */
#ifndef MIC_H
#define MIC_H
#include <stdbool.h>
#include <stdint.h>

#define OPUS_PACKET_MAX 1500

typedef enum { MIC_OFF, MIC_WAKE, MIC_SEND } mic_mode_t;

void mic_start(void (*on_packet)(void));      /* on_packet: có gói mới, vừa được đánh thức hoặc micro hỏng; gọi từ luồng thu */
void mic_set(mic_mode_t m);                   /* đổi chế độ thì bỏ các gói còn chờ; trùng chế độ thì giữ */
bool mic_woken(void);                         /* đã nghe thấy từ đánh thức kể từ mic_set(MIC_WAKE) */
bool mic_spoken(void);                        /* đã có tiếng nói kể từ lúc MIC_SEND, không tính từ đánh thức */
void mic_wait_closed(void);                   /* chờ thiết bị thu đóng hẳn sau mic_set(MIC_OFF) */
int  mic_level(void);                         /* độ to 0..100 khi đang gửi */
int  mic_take(uint8_t *pkt);                  /* độ dài gói, 0 nếu hết, -1 nếu không thu được từ micro */
#endif
