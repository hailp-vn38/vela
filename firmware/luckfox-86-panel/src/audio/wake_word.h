/* Bộ phát hiện từ đánh thức "Alexa": model microWakeWord chạy bằng TFLite Micro. Chỉ gọi từ luồng thu. */
#ifndef WAKE_WORD_H
#define WAKE_WORD_H
#include <stdbool.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define WAKE_WORD "Alexa"

bool wake_word_init(void);                    /* false = không nạp được model */
void wake_word_reset(void);                   /* gọi khi bắt đầu nghe lại; khoảng 1 giây đầu chưa phát hiện */
bool wake_word_feed(const int16_t *pcm, int n);   /* PCM 16 kHz mono; true = vừa nghe thấy từ đánh thức */
#ifdef __cplusplus
}
#endif
#endif
