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
    char s[64], tmp[512];
    snprintf(tmp, sizeof(tmp), "%s/.vela_t.tmp", getenv("HOME"));
    CHECK(store_get_int("t", 7) == 7);
    CHECK(store_set_int("t", -42) && store_get_int("t", 7) == -42);
    CHECK(store_set_str("t", "192.168.1.10:8000"));
    store_get_str("t", s, sizeof(s));
    CHECK(!strcmp(s, "192.168.1.10:8000"));
    CHECK(access(tmp, F_OK));                 /* không để lại file tạm */

    CHECK(!mkdir(tmp, 0700));                 /* chặn chỗ ghi file tạm */
    CHECK(!store_set_str("t", "mới"));
    store_get_str("t", s, sizeof(s));
    CHECK(!strcmp(s, "192.168.1.10:8000"));
    rmdir(tmp);
    CHECK(store_remove("t") && store_get_int("t", 7) == 7);
    CHECK(store_remove("t"));                 /* đã xóa rồi */
    puts("storage: ok");
    return 0;
}
