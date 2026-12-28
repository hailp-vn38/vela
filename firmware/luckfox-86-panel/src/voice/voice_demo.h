/* Diễn một phiên thoại không cần server hay micro, cho chế độ demo (ui/demo/demo.c). Chỉ gọi khi phiên thật đang rảnh.
 * Giao diện đọc kết quả qua voice.h như phiên thật: nghe → hỏi → đáp → dừng. */
#ifndef VOICE_DEMO_H
#define VOICE_DEMO_H
#include "voice.h"
void voice_demo_listen(void);                 /* mở phiên, xóa lỗi cũ */
void voice_demo_ask(const char *text);        /* người dùng vừa nói xong */
void voice_demo_reply(const char *text);
void voice_demo_stop(void);
void voice_demo_fault(voice_fault_t f, const char *text);
void voice_demo_read(int at);                  /* như voice_read() đang đọc đoạn at; -1 = xong */
#endif
