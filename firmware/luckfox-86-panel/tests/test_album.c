/* Kho ảnh. Chạy với HOME là thư mục tạm */
#include "album.h"
#include "storage.h"
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static uint8_t body[ALBUM_BYTES + 5];
static uint32_t px[ALBUM_SIDE * ALBUM_SIDE];

static int add(uint8_t blue, size_t n)
{
    album_upload_t u;
    memset(body, 0, ALBUM_BYTES);
    body[0] = blue; body[1] = 2; body[2] = 3;
    body[ALBUM_BYTES - 1] = 9;
    memcpy(body + ALBUM_BYTES, "\xff\xd8\xff" "ab", 5);
    CHECK(album_begin(&u));
    for (size_t i = 0; i < n; i += 100003) album_write(&u, body + i, n - i < 100003 ? n - i : 100003);
    return album_end(&u);
}

static album_state_t wait_photo(int id)
{
    album_state_t s = ALBUM_WAIT;
    for (int i = 0; i < 600 && s == ALBUM_WAIT; i++) { usleep(5000); s = album_photo(id, px); }
    return s;
}

static void put(const char *dir, const char *name)
{
    char p[600];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (f) fclose(f);
}

static bool has(const char *dir, const char *name)
{
    char p[600];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    return !access(p, F_OK);
}

int main(void)
{
    char dir[500], path[600];
    uint8_t thumb[16];
    int ids[8];
    store_dir("album", dir, sizeof(dir));
    mkdir(dir, 0700);
    put(dir, "4.sel"); put(dir, "2.sel"); put(dir, "2.bgr"); snprintf(path, sizeof(path), "%s/2.bgr", dir); CHECK(!truncate(path, ALBUM_BYTES));
    put(dir, "7.bgr.tmp"); put(dir, "7.jpg");            /* mất điện giữa lúc tải */
    put(dir, "3.bgr"); put(dir, "ghi-chu.txt"); put(dir, "5.txt.bak"); put(dir, "6.png");          /* tệp cụt, tệp lạ */
    album_init();
    CHECK(album_chosen(2) && !has(dir, "4.sel") && album_remove(2));         /* nhớ qua lần chạy sau, không để sót dấu của ảnh đã mất */
    CHECK(album_count() == 0 && !has(dir, "7.bgr.tmp") && !has(dir, "7.jpg") && has(dir, "ghi-chu.txt") && has(dir, "5.txt.bak") && has(dir, "6.png"));

    uint32_t v = album_version();
    CHECK(add(10, sizeof(body)) == 8 && add(20, sizeof(body)) == 9 && add(30, sizeof(body)) == 10);
    CHECK(album_version() != v && album_list(ids, 8) == 3 && ids[0] == 10 && ids[2] == 8);
    CHECK(album_list(ids, 1) == 1 && ids[0] == 10);
    CHECK(album_thumb(9, thumb, sizeof(thumb)) == 5 && !memcmp(thumb + 3, "ab", 2) && !album_thumb(3, thumb, sizeof(thumb)));

    CHECK(album_next(0) == 10 && album_next(10) == 9 && album_next(8) == 10 && album_next(99) == 10);
    CHECK(album_read(9, px) && px[0] == 0xff030214 && !album_read(77, px));

    /* chọn cho màn chờ */
    CHECK(album_shown(8) && !album_chosen(8) && !album_shown(99) && !album_choose(99, true));
    CHECK(album_choose(8, true) && album_chosen(8) && !album_shown(9) && album_next(0) == 8 && album_next(8) == 8 && has(dir, "8.sel"));
    CHECK(album_choose(9, true) && album_next(9) == 8 && album_next(8) == 9 && album_next(10) == 9);
    CHECK(album_choose(8, false) && !has(dir, "8.sel") && album_next(9) == 9);

    /* thiếu dữ liệu thì không để lại gì */
    v = album_version();
    CHECK(!add(1, ALBUM_BYTES) && !add(1, 1000) && album_count() == 3 && album_version() == v);
    CHECK(!has(dir, "11.bgr") && !has(dir, "11.bgr.tmp") && !has(dir, "11.jpg.tmp"));

    /* đọc cho giao diện */
    CHECK(album_photo(10, px) == ALBUM_WAIT);
    album_want((int[]){ 10, 9 }, 2);
    CHECK(wait_photo(10) == ALBUM_READY && px[0] == 0xff03021e && px[ALBUM_SIDE * ALBUM_SIDE - 1] == 0xff090000);
    CHECK(wait_photo(9) == ALBUM_READY && px[0] == 0xff030214);
    album_want((int[]){ 8, 9, 10 }, 3);
    CHECK(wait_photo(8) == ALBUM_READY && album_photo(10, px) == ALBUM_READY);

    CHECK(album_remove(9) && !album_remove(9) && album_count() == 2 && !has(dir, "9.bgr") && !has(dir, "9.jpg") && !has(dir, "9.sel") && album_shown(8));
    CHECK(album_next(9) == 8);                /* ảnh đang hiện vừa bị xóa */
    album_want(NULL, 0);
    CHECK(album_photo(10, px) == ALBUM_WAIT);
    album_want((int[]){ 9 }, 1);
    CHECK(wait_photo(9) == ALBUM_GONE);
    snprintf(path, sizeof(path), "%s/10.bgr", dir);
    CHECK(!truncate(path, 100));
    album_want((int[]){ 10 }, 1);
    CHECK(wait_photo(10) == ALBUM_GONE);
    printf(fails ? "album: %d lỗi\n" : "album: ok\n", fails);
    return fails != 0;
}
