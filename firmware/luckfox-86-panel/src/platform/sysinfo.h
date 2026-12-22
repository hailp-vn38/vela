#ifndef SYSINFO_H
#define SYSINFO_H
void sysinfo_init(void);      /* đặt múi giờ (bo: đọc /etc/TZ) */
int  sysinfo_wifi_level(void); /* -1 = không có wlan0/mất kết nối, 0..3 = số vạch */
/* IPv4 của giao diện mạng ("wlan0", "eth0"); trả 0 nếu không có */
int  sysinfo_ip(const char *ifname, char *out, int len);
/* Thông tin liên kết Wi-Fi từ `iw dev wlan0 link` (lưu đệm 3 giây). Trả 0 nếu chưa kết nối. */
int  sysinfo_wifi_link(char *ssid, int len, int *dbm, float *tx_mbit);
#endif
