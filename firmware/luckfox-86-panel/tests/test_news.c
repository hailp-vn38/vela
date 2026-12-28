/* Đọc danh sách tin, câu giờ, lời đọc; rồi chạy luồng lấy tin thật với server giả (VELA_SERVER, mock_server.py) */
#include "news.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static news_t n;
static uint8_t px[NEWS_PHOTO_SIZE];

static void parse(void)
{
    static char s[8192];
    char want[8];
    sprintf(s, "{\"fetched_at\":1797940800,\"topics\":["
            "{\"name\":\"Cũ\",\"items\":[{\"id\":1,\"title\":\"A\",\"published_at\":100,\"discovered_at\":150,\"has_image\":true}]},"
            "{\"name\":\"Trống\",\"items\":[]},"
            "{\"name\":\"Mới\",\"items\":[{\"id\":2,\"title\":\"B?\",\"source\":\"Báo\",\"summary\":\"Tóm tắt.\",\"published_at\":200,\"discovered_at\":250},"
            "{\"id\":3,\"title\":\"\"},{\"id\":4,\"title\":\"%0600d\",\"published_at\":90,\"discovered_at\":90}]}]}", 0);
    CHECK(!news_parse(s, &n) && n.count == 2 && n.fetched == 1797940800);
    CHECK(!strcmp(n.topic[0].name, "Mới") && n.topic[0].color == 2 && n.topic[0].count == 2);
    CHECK(n.topic[0].item[0].id == 2 && !n.topic[0].item[0].photo && !strcmp(n.topic[0].item[0].source, "Báo"));
    CHECK(n.topic[1].color == 0 && n.topic[1].item[0].photo && !n.topic[1].item[0].summary[0]);
    CHECK(strlen(n.topic[0].item[1].title) == sizeof(n.topic[0].item[1].title) - 1);
    CHECK(news_fresh(&n, 0) == 3 && news_fresh(&n, 150) == 1 && news_fresh(&n, 250) == 0);
    char say[64];
    news_speech(&n.topic[0].item[0], say, sizeof(say));
    CHECK(!strcmp(say, "B? Tóm tắt."));
    news_speech(&n.topic[1].item[0], say, sizeof(say));
    CHECK(!strcmp(say, "A."));

    /* Cắt chữ dài đúng ranh giới ký tự: "ộ" dài ba byte, 511 byte không chia hết */
    int k = sprintf(s, "{\"topics\":[{\"name\":\"x\",\"items\":[{\"id\":1,\"title\":\"");
    for (int i = 0; i < 300; i++) k += sprintf(s + k, "ộ");
    sprintf(s + k, "\"}]}]}");
    CHECK(!news_parse(s, &n) && strlen(n.topic[0].item[0].title) == 510);
    snprintf(want, sizeof(want), "%s", n.topic[0].item[0].title + 507);
    CHECK(!strcmp(want, "ộ"));

    CHECK(!news_parse("{\"fetched_at\":null,\"topics\":[]}", &n) && !n.count && !n.fetched);
    const char *bad[] = { "", "<html>", "[]", "{}", "{\"error\":{\"code\":\"news_unavailable\"}}" };
    for (unsigned i = 0; i < sizeof(bad) / sizeof(*bad); i++) CHECK(news_parse(bad[i], &n));
}

static void words(void)
{
    char s[64];
    struct tm tm = { .tm_year = 126, .tm_mon = 11, .tm_mday = 23, .tm_hour = 19 };
    time_t at = mktime(&tm);
    static const struct { int after; const char *ago, *fetched; } CASE[] = {
        { -60, "vừa xong", "Lấy lúc 19:00" }, { 59 * 60, "59 phút trước", "Lấy lúc 19:00" }, { 12 * 3600, "12 giờ trước", "Lấy lúc 19:00" },
        { 14 * 3600, "14 giờ trước", "Tin từ 19:00 hôm qua" }, { 50 * 3600, "2 ngày trước", "Tin từ 19:00 ngày 23/12" } };
    for (int i = 0; i < 5; i++) {
        news_ago(at, at + CASE[i].after, s, sizeof(s));
        CHECK(!strcmp(s, CASE[i].ago));
        news_fetched(at, at + CASE[i].after, s, sizeof(s));
        CHECK(!strcmp(s, CASE[i].fetched));
    }
}

static news_state_t wait_state(news_state_t want)
{
    news_state_t s = news_get(NULL, NULL, 0);
    for (int i = 0; i < 600 && s != want; i++) { usleep(5000); s = news_get(&n, NULL, 0); }
    return s;
}

static photo_state_t wait_photo(int64_t id)
{
    photo_state_t s = PHOTO_WAIT;
    news_want(&id, 1);
    for (int i = 0; i < 600 && s == PHOTO_WAIT; i++) { usleep(5000); s = news_photo(id, px); }
    return s;
}

static void server(void)
{
    char why[96];
    const char *address = getenv("VELA_SERVER");
    char good[64];
    if (!address) return;
    snprintf(good, sizeof(good), "%s", address);
    news_start();
    CHECK(wait_state(NEWS_READY) == NEWS_READY && n.count == 1 && n.topic[0].count == 5);
    CHECK(wait_photo(1) == PHOTO_READY && px[0] == 1 && px[1] == 0 && px[2] == 255 && px[NEWS_PHOTO_SIZE - 1] == 255);
    CHECK(wait_photo(404) == PHOTO_NONE);
    for (int64_t id = 2; id <= 5; id++) CHECK(wait_photo(id) == PHOTO_READY && px[0] == id);
    CHECK(news_photo(1, px) == PHOTO_WAIT);   /* ảnh không ai cần đã nhường chỗ */
    setenv("VELA_DEVICE_ID", "denied", 1);
    news_retry();
    CHECK(wait_state(NEWS_FAILED) == NEWS_FAILED);
    news_get(&n, why, sizeof(why));
    CHECK(strstr(why, "chưa cho phép") && n.count == 1);        /* hỏng thì vẫn giữ tin cũ */
    unsetenv("VELA_DEVICE_ID");
    setenv("VELA_SERVER", "127.0.0.1:1", 1);
    for (int i = 0; i < 600 && n.count; i++) { usleep(5000); news_get(&n, why, sizeof(why)); }
    CHECK(!n.count && wait_state(NEWS_FAILED) == NEWS_FAILED);  /* đổi server thì bỏ tin của server cũ */
    news_get(&n, why, sizeof(why));
    CHECK(strstr(why, "Không kết nối được"));
    setenv("VELA_SERVER", good, 1);
    CHECK(wait_state(NEWS_READY) == NEWS_READY);
}

int main(void)
{
    parse();
    words();
    server();
    if (!fails) puts("news: ok");
    return fails != 0;
}
