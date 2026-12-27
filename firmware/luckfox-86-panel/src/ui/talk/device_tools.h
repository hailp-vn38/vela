/* Bảng tool cho trợ lý: tên, mô tả, tham số và việc làm. Thiết kế: docs/tool-thiet-bi.md
 * Không gọi thẳng LVGL để test được; phần cần LVGL nằm sau các hàm panel_* (device_panel.c). Chỉ gọi trên luồng giao diện. */
#ifndef DEVICE_TOOLS_H
#define DEVICE_TOOLS_H
#include "weather.h"
#include <stdbool.h>

char *device_tools_list(void);                /* mảng JSON cho tools/list; do malloc */
/* args: object JSON. Trả câu hoặc JSON cho LLM, do malloc; NULL = còn đợi, gọi device_tools_poll() đều đặn tới khi có */
char *device_tools_run(const char *name, const char *args, bool *error);
char *device_tools_poll(bool *error);

/* ---- device_panel.c ---- */
void device_panel_init(void);                 /* gọi trước voice_start() */
bool panel_open(const char *screen);          /* false: không có màn này */
const char *panel_screen(void);               /* tên màn đang mở, như tham số của self.screen.open */
void panel_music_found(void);                 /* mở danh sách bài mà player_search() vừa gọi sẽ tìm được */
void panel_music(void);                       /* mở màn nhạc sau khi vừa đổi bài */
void panel_sleep(void);                       /* nghỉ màn khi phiên thoại đã xong */
const wx_t *panel_weather(int *hour, int *age_s);      /* NULL nếu chưa có hoặc quá cũ */
bool panel_place(char *name, size_t cap);
void panel_show_forecast(const char *day, const char *text, int temp, wx_kind_t kind);
#endif
