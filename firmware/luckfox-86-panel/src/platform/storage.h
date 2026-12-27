/* Lưu số nguyên nhỏ (điểm cao nhất, cài đặt) ra file, mỗi khóa một file.
 * Bo: /data/<khóa> (phân vùng userdata, giữ qua reboot). Mac: ~/.<khóa> */
#ifndef STORAGE_H
#define STORAGE_H
#include <stdbool.h>
int  store_get_int(const char *key, int def);
/* Khóa mới phải khai báo trong bảng SETTING của storage.c, không thì không lưu được.
 * Ghi: mất điện giữa chừng thì còn nguyên giá trị cũ. false = không lưu được (đã ghi log) */
bool store_set_int(const char *key, int val);
#include <stddef.h>
void store_get_str(const char *key, char *out, size_t cap);   /* một dòng; rỗng nếu chưa có */
bool store_set_str(const char *key, const char *val);
bool store_remove(const char *key);           /* về mặc định; chưa có sẵn thì cũng là xong */
void store_dir(const char *key, char *out, size_t cap);       /* thư mục riêng cho một chương trình khác ghi, ví dụ music-player */
/* Xóa mọi khóa và thư mục trên, trừ định danh của thiết bị. false = còn sót khóa; thư mục còn sót thì chỉ ghi log, vì trong đó không có cài đặt */
bool store_erase(void);
#endif
