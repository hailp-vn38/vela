/* Device MCP: đọc JSON-RPC của server, dựng phản hồi, và hộp thư một chỗ giữa luồng phiên với luồng chạy tool.
 * Server chạy các tool lần lượt nên một chỗ là đủ. Chuỗi trả về do malloc, người nhận tự free.
 * Đặc tả: docs/flows/07-device-mcp.md ở gốc repo */
#ifndef MCP_H
#define MCP_H
#include "voice.h"

void mcp_set_tools(char *list);               /* mảng JSON cho tools/list; giữ luôn chuỗi này */
void mcp_open(const char *session_id);        /* phiên mới: bỏ mọi thứ còn dở của phiên trước */
char *mcp_handle(const char *json);           /* một message "mcp"; NULL nếu không phải trả lời ngay */
char *mcp_take(void);                         /* message mang kết quả tool vừa chạy xong; NULL nếu chưa có */

bool mcp_next(voice_tool_t *call);
void mcp_done(const voice_tool_t *call, const char *text, bool error);
#endif
