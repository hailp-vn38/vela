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
#define SPEAK_MAX 2048                        /* byte; server nhận tối đa 1024 ký tự */
/* Lúc rảnh: mở phiên và nhờ server đọc nguyên văn text, đọc xong thì nghe tiếp một lúc. Không đọc được thì thôi, không báo lỗi.
 * false: đang bận, lời này bị bỏ */
bool voice_speak(const char *text);
/* Lúc rảnh: đọc lần lượt n đoạn trong một phiên, hết thì đóng phiên chứ không nghe. Không đọc được thì báo lỗi như khi gọi. false: đang bận */
#define READ_MAX 16
bool voice_read(char (*text)[SPEAK_MAX], int n);
int voice_reading(void);                      /* đang đọc đoạn thứ mấy, -1 = không đọc */
void voice_read_skip(void);
void voice_read_stop(void);
bool voice_wake_enabled(void);                /* rảnh thì nghe từ đánh thức; mặc định bật, lưu ở "wake_word" */
void voice_set_wake(bool on);
bool voice_tap_only(void);                    /* từ đánh thức đang tắt, hoặc đang phát nhạc nên micro tắt: phải chạm mới gọi được */
uint32_t voice_version(void);
/* notice: thông báo/lỗi gần nhất, rỗng nếu không có */
voice_state_t voice_get(char *notice, size_t cap);
/* Loại của thông báo đó, để giao diện chọn hình và nút */
typedef enum {
    FAULT_NONE,
    FAULT_NO_WIFI,                            /* lõi thoại không báo loại này: giao diện tự đổi từ FAULT_NO_SERVER */
    FAULT_NO_SERVER,                          /* không nối được tới server */
    FAULT_DENIED,                             /* server chưa cho phép thiết bị */
    FAULT_ADDRESS,                            /* chưa đặt địa chỉ server, hoặc địa chỉ sai */
    FAULT_REFUSED,                            /* server trả lời nhưng không mở được phiên */
    FAULT_LOST,                               /* đứt giữa phiên */
    FAULT_MIC
} voice_fault_t;
voice_fault_t voice_fault(uint32_t *id);      /* id tăng mỗi lần có lỗi mới, kể cả khi trùng loại */
/* Kiểm tra server đã lưu: có nối được không, thiết bị đã được nhận chưa. Còn chờ nhập mã thì tự hỏi lại tới khi
 * được nhận (LINK_OK) hoặc gọi voice_check(false). Phiên thoại gặp mã đăng ký cũng tự chuyển sang trạng thái này. */
typedef enum { LINK_NONE, LINK_CHECKING, LINK_CODE, LINK_OK, LINK_FAIL, LINK_UNREACHABLE } voice_link_t;   /* UNREACHABLE: không nối được tới địa chỉ đã lưu */
void voice_check(bool on);
voice_link_t voice_link(char *text, size_t cap);   /* text: mã đăng ký, hoặc câu báo lỗi */
/* Tool cho trợ lý (Device MCP). Luồng giao diện lấy từng lệnh, chạy, rồi trả kết quả.
 * list: mảng JSON {name, description, inputSchema}, do malloc, gọi trước voice_start() */
typedef struct { uint32_t session; double id; char name[64]; char *args; } voice_tool_t;   /* args: object JSON, người lấy tự free */
void voice_set_tools(char *list);
bool voice_tool_next(voice_tool_t *call);
void voice_tool_done(const voice_tool_t *call, const char *text, bool error);
int voice_level(void);                        /* 0..100: tiếng người nói lúc nghe, tiếng máy lúc trả lời */
int voice_lines(voice_line_t *out);           /* chép tối đa VOICE_LOG dòng, cũ → mới */
#endif
