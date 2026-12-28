#include "mcp.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static void expect(char *got, const char *part)
{
    if (!got || !strstr(got, part)) { printf("FAIL: cần \"%s\", được \"%s\"\n", part, got ? got : "(null)"); fails++; }
    free(got);
}

static char *ask(const char *payload)
{
    char m[512];
    snprintf(m, sizeof(m), "{\"type\":\"mcp\",\"session_id\":\"a\",\"payload\":%s}", payload);
    return mcp_handle(m);
}

#define CALL(id, args) "{\"jsonrpc\":\"2.0\",\"id\":" #id ",\"method\":\"tools/call\",\"params\":{\"name\":\"self.x\"" args "}}"

int main(void)
{
    voice_tool_t c, old;
    mcp_open("a\"b");
    expect(ask("{\"id\":1,\"method\":\"tools/list\"}"), "\"result\":{\"tools\":[]}");
    mcp_set_tools(strdup("[{\"name\":\"self.x\"}]"));
    expect(ask("{\"id\":2,\"method\":\"tools/list\"}"), "{\"type\":\"mcp\",\"session_id\":\"a\\\"b\",\"payload\":{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"self.x\"}]}}}");
    expect(ask("{\"id\":3,\"method\":\"initialize\"}"), "\"protocolVersion\":\"2024-11-05\"");
    expect(ask("{\"id\":4,\"method\":\"resources/list\"}"), "-32601");
    expect(ask("{\"id\":5,\"method\":\"tools/call\"}"), "-32602");
    expect(ask(CALL(6, ",\"arguments\":[1]")), "-32602");
    CHECK(!ask("{\"method\":\"notifications/initialized\"}") && !ask("null") && !ask("7") && !mcp_handle("{") && !mcp_handle("{\"type\":\"mcp\"}"));
    CHECK(!mcp_next(&c) && !mcp_take());

    CHECK(!ask(CALL(7, "")) && mcp_next(&c) && c.id == 7 && !strcmp(c.name, "self.x") && !strcmp(c.args, "{}") && !mcp_next(&old));
    free(c.args);
    mcp_done(&c, "Hỏng", true);
    expect(mcp_take(), "\"id\":7,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"Hỏng\"}],\"isError\":true}");
    CHECK(!mcp_take());

    CHECK(!ask(CALL(8, "")) && !ask(CALL(9, ",\"arguments\":{\"n\":1}")) && mcp_next(&c) && c.id == 9);    /* server bỏ lệnh 8 vì quá giờ */
    free(c.args);

    CHECK(!ask(CALL(1, "")) && mcp_next(&old));
    mcp_open("b");                            /* phiên mới cũng đếm id từ 1 */
    mcp_done(&old, "muộn", false);
    CHECK(!mcp_take());
    free(old.args);
    CHECK(!ask(CALL(1, "")));
    mcp_open("c");
    CHECK(!mcp_next(&c));                     /* lệnh chưa chạy của phiên đã đóng thì bỏ */
    printf(fails ? "mcp: %d lỗi\n" : "mcp: ok\n", fails);
    return fails != 0;
}
