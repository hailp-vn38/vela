/* Phía sau voice.h: phiên thoại thật (session.c), hoặc phiên diễn sẵn của chế độ demo (ui/demo/demo.c). Nghĩa của từng hàm: xem voice.h */
#ifndef DRIVER_H
#define DRIVER_H
#include "voice.h"

typedef struct {
    void (*tap)(void);
    bool (*speak)(const char *text);
    bool (*read)(char (*text)[SPEAK_MAX], int n);
    void (*read_skip)(void);
    void (*read_stop)(void);
    int  (*level)(void);
    bool (*tap_only)(void);
} voice_driver_t;

extern const voice_driver_t session_driver;
void voice_use(const voice_driver_t *d);      /* gọi lúc khởi động, trước vòng lặp chính; mặc định là session_driver */
#endif
