/* Phần trạng thái mà luồng phiên ghi và giao diện đọc (nội bộ của voice/) */
#ifndef MODEL_H
#define MODEL_H
#include "voice.h"
void model_state(voice_state_t s);
voice_state_t model_current(void);
void model_fault(voice_fault_t f, const char *text);     /* FAULT_NONE, "": xóa lỗi cũ */
void model_link(voice_link_t l, const char *text);
void model_add(bool from_user, const char *text);
void model_append(const char *text);          /* nối vào dòng cuối */
void model_read(int at);                      /* xem voice_reading() */
#endif
