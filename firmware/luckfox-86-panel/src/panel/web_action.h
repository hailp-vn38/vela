/* Lời nhắc và hẹn giờ đặt từ trang web. Chỉ gọi trên luồng LVGL */
#ifndef WEB_ACTION_H
#define WEB_ACTION_H
struct cJSON;

/* o: {"action": tên, ...}. NULL = xong, không thì mã lỗi cho trang web; lỗi thì không đổi gì. Các lệnh:
 *   timer_start {seconds, name}, timer_pause {id, paused}, timer_cancel {id}; id là countdown[].id
 *   reminder_add {text, time "HH:MM", date "YYYY-MM-DD" hoặc days, wake}, reminder_remove {id}; không có date và days: lần tới gần nhất */
const char *web_action(const struct cJSON *o);
#endif
