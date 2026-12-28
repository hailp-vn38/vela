#include "device.h"
#include "protocol.h"
#include "tcp.h"
#include "utf8.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static void urls(void)
{
    url_t u;
    CHECK(!url_parse("ws://10.0.0.2:8000/voice/v1/?a=b", &u) && u.port == 8000 && !strcmp(u.host, "10.0.0.2") && !strcmp(u.path, "/voice/v1/?a=b"));
    CHECK(!url_parse("http://host", &u) && u.port == 80 && !strcmp(u.path, "/"));
    CHECK(url_parse("wss://host/", &u));
    CHECK(url_parse("ws://:80/", &u));
    CHECK(url_parse("ws://h:99999/", &u));
    CHECK(url_parse("ws://h:8x/", &u));
    char o[200];
    CHECK(!server_ota_url("10.0.0.2", o, sizeof(o)) && !strcmp(o, "http://10.0.0.2:8000/voice/ota/"));
    CHECK(!server_ota_url("vela.local:9000", o, sizeof(o)) && !strcmp(o, "http://vela.local:9000/voice/ota/"));
    CHECK(server_ota_url("", o, sizeof(o)));
    CHECK(server_ota_url("a b", o, sizeof(o)));
    CHECK(server_ota_url("http://a", o, sizeof(o)));
}

static void messages(void)
{
    msg_t m;
    msg_parse("{\"type\":\"stt\",\"session_id\":\"x\",\"text\":\"xin chào\"}", &m);
    CHECK(m.type == MSG_STT && !strcmp(m.text, "xin chào") && !strcmp(m.session_id, "x"));
    msg_parse("{\"type\":\"llm\",\"text\":\"câu một\"}", &m);
    CHECK(m.type == MSG_LLM && !strcmp(m.text, "câu một"));
    msg_parse("{\"type\":\"tts\",\"state\":\"stop\"}", &m);
    CHECK(m.type == MSG_TTS_STOP);
    msg_parse("{\"type\":\"mcp\",\"payload\":{}}", &m);
    CHECK(m.type == MSG_MCP);
    const char *ignored[] = { "", "[]", "{", "null", "{\"type\":1}", "{\"type\":\"tts\"}" };
    for (unsigned i = 0; i < sizeof(ignored) / sizeof(*ignored); i++) { msg_parse(ignored[i], &m); CHECK(m.type == MSG_IGNORED); }
    char b[512];
    msg_listen_start("a\"b", b, sizeof(b));
    CHECK(!strcmp(b, "{\"type\":\"listen\",\"state\":\"start\",\"mode\":\"auto\",\"session_id\":\"a\\\"b\"}"));
}

static void ota(void)
{
    ota_t o;
    CHECK(!ota_parse("{\"websocket\":{\"url\":\"ws://h/\",\"token\":\"t\"}}", &o) && !strcmp(o.ws_url, "ws://h/") && !strcmp(o.token, "t"));
    CHECK(!ota_parse("{\"activation\":{\"code\":\"123456\"}}", &o) && !o.ws_url[0] && !strcmp(o.code, "123456"));
    CHECK(ota_parse("{\"websocket\":{\"url\":\"ws://h/\",\"token\":\"t\\r\\nX: y\"}}", &o));
    CHECK(ota_parse("{}", &o));
    CHECK(ota_parse("<html>", &o));
}

static void enroll(void)
{
    char c[32] = "";
    CHECK(enroll_code("Mã kết nối: 048213. Mở web, chọn Agent → Thêm thiết bị và nhập mã này.", c, sizeof(c)) && !strcmp(c, "048213"));
    CHECK(!enroll_code("Mã kết nối đã hết hạn. Hãy mở lại kết nối để lấy mã mới.", c, sizeof(c)));
    CHECK(!enroll_code("Mấy giờ rồi", c, sizeof(c)));
}

static void utf8(void)
{
    char b[6] = "ab";
    utf8_append(b, sizeof(b), "cế");          /* "ế" cần 3 byte, chỉ còn 2 */
    CHECK(!strcmp(b, "abc"));
    utf8_append(b, sizeof(b), "đe");
    CHECK(!strcmp(b, "abcđ"));
}

int main(void)
{
    urls(); messages(); ota(); enroll(); utf8();
    printf(fails ? "%d lỗi\n" : "protocol: ok\n", fails);
    return fails != 0;
}
