/* Tạo và đọc message của WebSocket Voice Protocol V1 + phản hồi OTA. Thuần dữ liệu, không I/O.
 * Đặc tả: docs/reference/websocket-protocol-v1.md, docs/guides/device-enrollment-and-admission.md */
#ifndef PROTOCOL_H
#define PROTOCOL_H
#include <stdbool.h>
#include <stddef.h>

#define TEXT_MAX    2048
#define SESSION_MAX 128

typedef enum { MSG_IGNORED, MSG_HELLO, MSG_STT, MSG_LLM, MSG_TTS_START, MSG_TTS_SENTENCE, MSG_TTS_STOP, MSG_MCP, MSG_SPEECH_REJECTED } msg_type_t;
typedef struct { msg_type_t type; char session_id[SESSION_MAX]; char text[TEXT_MAX]; } msg_t;

typedef struct { char ws_url[400]; char token[512]; char code[32]; } ota_t;

extern const char HELLO_JSON[];
void msg_listen_start(const char *session_id, char *out, size_t cap);
void msg_abort(const char *session_id, char *out, size_t cap);
void msg_direct_speech(const char *session_id, const char *text, char *out, size_t cap);

void msg_parse(const char *json, msg_t *m);
/* 0 nếu có ws_url (được phép kết nối) hoặc code (mã đăng ký đang chờ), -1 nếu phản hồi không dùng được */
int ota_parse(const char *json, ota_t *o);

/* Server có thể gửi mã đăng ký bằng dòng stt "Mã kết nối: 123456. …". Đúng dạng đó thì chép mã ra code */
bool enroll_code(const char *stt, char *code, size_t cap);

/* Nối s vào dst (cap byte), cắt đúng ranh giới ký tự UTF-8 khi hết chỗ */
void utf8_append(char *dst, size_t cap, const char *s);
#endif
