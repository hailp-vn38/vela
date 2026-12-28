/* Mọi cài đặt đổi được từ trang web: X(tên trong JSON, nhỏ nhất, lớn nhất, kiểu). web.c soát lệnh theo bảng này; web_panel.c đọc và đặt
 * từng cái bằng get_<tên>(), set_<tên>(), thiếu hàm nào thì không biên dịch được. */
#ifndef WEB_SETTINGS_H
#define WEB_SETTINGS_H

typedef enum { WEB_NUMBER, WEB_OR_ZERO, WEB_SWITCH } web_kind_t;       /* OR_ZERO: thêm số 0 ngoài khoảng; SWITCH: true hoặc false */

#define WEB_SETTINGS(X) \
    X(volume, 0, 100, WEB_NUMBER) \
    X(brightness, 5, 100, WEB_NUMBER) \
    X(idle, 15, 600, WEB_OR_ZERO)             /* giây; 0: không nghỉ màn */ \
    X(saver_day, 5, 100, WEB_NUMBER) \
    X(saver_night, 5, 100, WEB_NUMBER) \
    X(saver_photos, 0, 2, WEB_NUMBER)         /* photos_t */ \
    X(saver_every, 10, 86400, WEB_NUMBER)     /* giây */ \
    X(wake_word, 0, 1, WEB_SWITCH) \
    X(chime, 0, 1, WEB_SWITCH) \
    X(quiet_nightly, 0, 1, WEB_SWITCH) \
    X(quiet_from, 0, 1439, WEB_NUMBER)        /* phút trong ngày */ \
    X(quiet_to, 0, 1439, WEB_NUMBER) \
    X(english, 0, 1, WEB_SWITCH) \
    X(text_size, 0, 3, WEB_NUMBER)            /* text_size_t */ \
    X(theme, 0, 2, WEB_NUMBER)                /* theme_t */

#define WEB_KEEP (-1)                         /* lệnh không nhắc tới: giữ nguyên */
#define WEB_FIELD(name, min, max, kind) int name;
typedef struct { WEB_SETTINGS(WEB_FIELD) } web_change_t;
#undef WEB_FIELD
#endif
