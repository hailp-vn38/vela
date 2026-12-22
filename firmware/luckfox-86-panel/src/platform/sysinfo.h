#ifndef SYSINFO_H
#define SYSINFO_H
void sysinfo_init(void);      /* đặt múi giờ (bo: đọc /etc/TZ) */
/* IPv4 của giao diện mạng ("wlan0", "eth0"); trả 0 nếu không có */
int  sysinfo_ip(const char *ifname, char *out, int len);
#endif
