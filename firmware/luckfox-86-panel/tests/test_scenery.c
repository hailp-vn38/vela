/* Ảnh phong cảnh. Chạy với HOME là thư mục tạm, music-player giả; có tệp "offline" trong HOME thì như mất mạng */
#include "album.h"
#include "scenery.h"
#include "storage.h"
#include <dirent.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define SOON(c) do { for (int i_ = 0; i_ < 2000 && !(c); i_++) usleep(5000); CHECK(c); } while (0)

static uint32_t px[ALBUM_SIDE * ALBUM_SIDE];

static int files(const char *dir)
{
    int n = 0;
    DIR *d = opendir(dir);
    for (struct dirent *e; d && (e = readdir(d));) n += e->d_name[0] != '.';
    if (d) closedir(d);
    return n;
}

static void put(const char *dir, const char *name, off_t size)
{
    char p[600];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (f) fclose(f);
    CHECK(!truncate(p, size));
}

static int newest(void) { return scenery_next(0); }

int main(void)
{
    char dir[500];
    const char *home = getenv("HOME");
    store_dir("scenery", dir, sizeof(dir));
    mkdir(dir, 0700);
    put(dir, "5.bgr", ALBUM_BYTES);
    put(dir, "3.bgr", ALBUM_BYTES);
    put(dir, "6.bgr", 100); put(dir, "7.part", 9);           /* mất điện giữa lúc tải */
    put(home, "offline", 0);

    scenery_init();
    CHECK(files(dir) == 2 && scenery_get().count == 2 && !scenery_get().left);
    CHECK(newest() == -5 && scenery_next(-5) == -3 && scenery_next(-3) == -5 && scenery_next(9) == -5);         /* 9: ảnh album hiện trước khi đổi nguồn */
    CHECK(scenery_has(-3) && !scenery_has(3) && !scenery_has(-4) && !scenery_has(0));
    CHECK(!scenery_refresh());                /* đang tắt thì không gọi ra mạng */

    scenery_set(true);
    SOON(scenery_get().failed);
    CHECK(scenery_get().count == 2 && scenery_get().left == SCENERY_KEEP - 2);            /* mất mạng: giữ bộ đang có */
    char p[600];
    snprintf(p, sizeof(p), "%s/offline", home);
    unlink(p);
    SOON(scenery_get().count == SCENERY_KEEP);
    CHECK(!scenery_get().failed);
    memset(px, 0, sizeof(px));
    CHECK(album_read(newest(), px) && px[0] == 0xff090807u && px[ALBUM_SIDE * ALBUM_SIDE - 1] == 0xff090807u);

    SOON(!scenery_has(-3));                   /* tới giờ thì ảnh mới thay ảnh cũ nhất */
    CHECK(scenery_get().count == SCENERY_KEEP);
    int old = newest();
    CHECK(scenery_refresh());
    SOON(!scenery_has(old));                  /* cả bộ đã mới */
    scenery_set(false);
    usleep(300000);                           /* lần tải đang dở vẫn chạy nốt */
    old = newest();
    CHECK(files(dir) == SCENERY_KEEP);
    usleep(1500000);
    CHECK(newest() == old);
    printf(fails ? "scenery: %d lỗi\n" : "scenery: ok\n", fails);
    return fails != 0;
}
