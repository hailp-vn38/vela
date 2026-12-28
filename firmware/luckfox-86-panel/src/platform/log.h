/* Ghi một dòng kèm giờ ra stderr; trên bo, S99lvgl nối vào /tmp/t_s.log. Gọi được từ mọi luồng.
 * Đừng ghi token, mật khẩu hay nội dung hội thoại. */
#ifndef LOG_H
#define LOG_H
void log_line(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#endif
