/* Thu micro ở luồng riêng, nén Opus 16 kHz/60 ms. Chỉ mở thiết bị khi mic_set(true). */
#ifndef MIC_H
#define MIC_H
#include <stdbool.h>
#include <stdint.h>

#define OPUS_PACKET_MAX 1500

void mic_start(void (*on_packet)(void));      /* on_packet: có gói mới hoặc micro hỏng, gọi từ luồng thu */
void mic_set(bool on);                        /* cả bật lẫn tắt đều bỏ các gói còn chờ */
void mic_wait_closed(void);                   /* chờ thiết bị thu đóng hẳn sau mic_set(false) */
int  mic_take(uint8_t *pkt);                  /* độ dài gói, 0 nếu hết, -1 nếu không thu được từ micro */
#endif
