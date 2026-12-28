/* Màu theo vai trò, để màn không phải tự hỏi đang ở cảnh nền nào. bay: màu riêng của màn đó ở Vịnh biển, vì ở đó mỗi màn một bảng màu;
 * hai cảnh kia dùng chung một bộ. Cảnh nền khác nhau về bố cục thì vẫn hỏi land_on(), city_on(). */
#ifndef SKIN_H
#define SKIN_H
#include <stdint.h>

uint32_t skin_ink(uint32_t bay);              /* chữ trên nền màn */
uint32_t skin_lit(uint32_t bay);              /* chữ trên các bậc ruộng cao (sáng nhất), trên ô kính */
uint32_t skin_bar(uint32_t bay);              /* nền đục của thanh, nút nằm đè lên màn */
uint32_t skin_key(uint32_t bay);              /* nút chính, phần đã chạy, chỗ cần chú ý */
uint32_t skin_pick(uint32_t bay, uint32_t terrace, uint32_t city);      /* màu không thuộc vai trò nào ở trên */
#endif
