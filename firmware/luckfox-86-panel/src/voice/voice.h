/* Trợ lý giọng nói: một luồng nền giữ phiên với server. Giao diện chỉ gọi các hàm ở đây;
 * trạng thái được chép ra dưới khóa, voice_version() đổi thì mới cần vẽ lại. */
#ifndef VOICE_H
#define VOICE_H
#include "protocol.h"
#include <stdbool.h>
#include <stdint.h>

#define VOICE_LOG 20

typedef enum { VOICE_IDLE, VOICE_CONNECTING, VOICE_LISTENING, VOICE_THINKING, VOICE_SPEAKING } voice_state_t;
typedef struct { uint32_t id; bool from_user; char text[TEXT_MAX]; } voice_line_t;

void voice_start(void);
/* Chạm nút: rảnh → bắt đầu phiên; đang đọc → ngắt lời; đang nghe → kết thúc phiên */
void voice_tap(void);
bool voice_wake_enabled(void);                /* rảnh thì nghe từ đánh thức; mặc định bật, lưu ở "wake_word" */
void voice_set_wake(bool on);
uint32_t voice_version(void);
/* notice: thông báo/lỗi gần nhất, rỗng nếu không có */
voice_state_t voice_get(char *notice, size_t cap);
/* Kiểm tra server đã lưu: có nối được không, thiết bị đã được nhận chưa. Còn chờ nhập mã thì tự hỏi lại tới khi
 * được nhận (LINK_OK) hoặc gọi voice_check(false). Phiên thoại gặp mã đăng ký cũng tự chuyển sang trạng thái này. */
typedef enum { LINK_NONE, LINK_CHECKING, LINK_CODE, LINK_OK, LINK_FAIL } voice_link_t;
void voice_check(bool on);
voice_link_t voice_link(char *text, size_t cap);   /* text: mã đăng ký, hoặc câu báo lỗi */
int voice_level(void);                        /* 0..100: tiếng người nói lúc nghe, tiếng máy lúc trả lời */
int voice_lines(voice_line_t *out);           /* chép tối đa VOICE_LOG dòng, cũ → mới */
#endif
