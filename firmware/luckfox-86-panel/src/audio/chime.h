/* Tiếng "ting" báo phiên thoại vừa nối xong, mời người dùng nói */
#ifndef CHIME_H
#define CHIME_H
void chime_play(void);                        /* trả về ngay; to theo âm lượng của loa */
/* Một hồi chuông "tính-tong" khi hết giờ hẹn hoặc đến giờ nhắc, dài khoảng 0,9 giây. Trả về ngay.
 * Phải nghe được dù loa để nhỏ, nên không nhỏ hơn mức 30 %. Không gọi khi loa đang đọc */
void chime_ring(void);
#endif
