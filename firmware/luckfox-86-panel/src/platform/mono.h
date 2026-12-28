/* Đồng hồ chạy đều từ lúc bật máy: không nhảy khi giờ được chỉnh qua mạng. Gọi được từ mọi luồng */
#ifndef MONO_H
#define MONO_H
#include <stdint.h>
int64_t mono_ms(void);
double mono_s(void);
#endif
