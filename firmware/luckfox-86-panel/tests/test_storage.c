/* Lưu cấu hình: ghi hỏng thì giá trị cũ còn nguyên. Chạy với HOME là thư mục tạm */
#include "storage.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); return 1; } } while (0)

int main(void)
{
    char s[512], tmp[600];
    snprintf(tmp, sizeof(tmp), "%s/.vela_place.tmp", getenv("HOME"));
    CHECK(store_get_int("place", 7) == 7);
    CHECK(store_set_int("place", -42) && store_get_int("place", 7) == -42);
    CHECK(store_set_str("place", "192.168.1.10:8000"));
    store_get_str("place", s, sizeof(s));
    CHECK(!strcmp(s, "192.168.1.10:8000"));
    CHECK(access(tmp, F_OK));                 /* không để lại file tạm */

    CHECK(!mkdir(tmp, 0700));                 /* chặn chỗ ghi file tạm */
    CHECK(!store_set_str("place", "mới"));
    store_get_str("place", s, sizeof(s));
    CHECK(!strcmp(s, "192.168.1.10:8000"));
    rmdir(tmp);
    CHECK(store_remove("place") && store_get_int("place", 7) == 7);
    CHECK(store_remove("place"));             /* đã xóa rồi */

    CHECK(!store_set_int("khoa_la", 1));      /* chưa khai báo thì store_erase() sẽ sót, nên không cho lưu */
    CHECK(store_set_int("news_seen", 5) && store_set_int("volume", 9) && store_set_int("text_size", 2) && store_set_int("theme", 1) && store_set_int("quiet_from", 60) && store_set_int("quiet_to", 90) && store_set_str("voice_client_id", "id"));
    store_dir("music", s, sizeof(s));
    snprintf(tmp, sizeof(tmp), "%s/art", s);
    CHECK(!mkdir(s, 0700) && !mkdir(tmp, 0700));
    snprintf(tmp, sizeof(tmp), "%s/art/a.raw", s);
    FILE *f = fopen(tmp, "w");
    CHECK(f && !fclose(f));
    char album[512];
    store_dir("album", album, sizeof(album));
    CHECK(!mkdir(album, 0700));
    char scenery[512];
    store_dir("scenery", scenery, sizeof(scenery));
    CHECK(!mkdir(scenery, 0700));
    CHECK(store_erase() && access(s, F_OK) && access(album, F_OK) && access(scenery, F_OK));
    CHECK(store_get_int("news_seen", 0) == 0 && store_get_int("volume", 60) == 60);
    store_get_str("voice_client_id", s, sizeof(s));
    CHECK(!strcmp(s, "id"));                  /* server vẫn nhận ra panel */
    CHECK(store_erase());                     /* không còn gì để xóa cũng là xong */
    puts("storage: ok");
    return 0;
}
