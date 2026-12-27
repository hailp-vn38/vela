/* Chế độ demo (biến môi trường VELA_DEMO): dữ liệu mẫu và các phiên thoại diễn sẵn, không cần server.
 * Dùng cho phần giao diện chưa có nguồn dữ liệu thật. Không đặt VELA_DEMO thì không làm gì. */
#ifndef DEMO_H
#define DEMO_H

/* what: các từ mua|may|nang, nhac, viec | viec1..viec7 (số lời nhắc), hengio | hengio2 | hengio3, tin | tinx<chủ đề><tin> (mở một tin, vd tinx01) | tinnghe (đang đọc), loa | loamat | loakhong (loa Bluetooth, xem speakers.h), cau1..cau9 (diễn ngay câu đó),
 * reo | reodai (đến giờ nhắc), hetgio, toigio (hết giờ hẹn, đến giờ nhắc sau 3 giây), baothuc (báo thức sau 3 giây), loi1..loi7 (báo lỗi, thứ tự như voice_fault_t), cách nhau bằng dấu phẩy */
void demo_init(const char *what);
/* Phím của bản sim: 1..9 diễn câu đó; r, d: đến giờ nhắc (ngắn, dài); t: hết giờ hẹn; l: lỗi kế tiếp. Không ở chế độ demo thì không làm gì */
void demo_key(char key);
#endif
