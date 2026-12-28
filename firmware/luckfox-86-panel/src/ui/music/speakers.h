/* Loa Bluetooth để phát nhạc: tìm, nối, âm lượng. Chỉ gọi trên luồng LVGL.
 * Hiện chỉ có dữ liệu mẫu của chế độ demo; khi có trình Bluetooth thật thì thay phần thân speakers.c, giao diện giữ nguyên. */
#ifndef SPEAKERS_H
#define SPEAKERS_H
#include <stdbool.h>
#include <stdint.h>

typedef struct { const char *name; bool known; } speaker_t;      /* known: đã từng nối */
typedef enum { SPEAKER_FINE, SPEAKER_FAILED, SPEAKER_LOST } speaker_trouble_t;      /* nối không được, đang nối thì mất */

typedef struct {
    bool ready;                               /* false: panel không có Bluetooth, giao diện ẩn mọi lối vào */
    bool finding;
    int count;                                /* số loa thấy được, loa sóng mạnh đứng trước */
    int linking, on;                          /* loa đang nối, loa đang dùng; -1: không có */
    int volume;                               /* của loa đang dùng, 0..100 */
    speaker_trouble_t trouble;
    int troubled;                             /* loa bị lỗi */
} speakers_t;

const speakers_t *speakers(void);
#define SPEAKERS_MAX 8
const speaker_t *speaker_at(int i);           /* 0..SPEAKERS_MAX-1; loa đã từng nối có mặt cả khi chưa tìm */
uint32_t speakers_version(void);              /* tăng khi có gì đổi, trừ âm lượng */

void speakers_find(void);
void speakers_link(int i);                    /* đang dùng loa khác thì thôi loa đó khi nối xong */
void speakers_cancel(void);                   /* thôi tìm, thôi nối */
void speakers_leave(bool forget);             /* thôi dùng loa Bluetooth, nhạc về loa panel */
void speakers_set_volume(int pct);
void speakers_clear_trouble(bool resume);     /* resume: phát tiếp ở loa panel nhạc đã dừng vì mất loa */

void speakers_demo(const char *what);         /* loa: đã nối; loamat: mất loa sau 3 giây; loakhong: tìm không thấy loa nào */
#endif
