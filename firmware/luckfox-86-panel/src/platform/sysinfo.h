#ifndef SYSINFO_H
#define SYSINFO_H
void sysinfo_init(void);      /* đặt múi giờ (bo: đọc /etc/TZ) */
/* IPv4 của giao diện mạng ("wlan0", "eth0"); trả 0 nếu không có */
int  sysinfo_ip(const char *ifname, char *out, int len);
int  sysinfo_uptime(void);    /* số giây từ lúc máy khởi động */
int  sysinfo_free_mb(void);   /* RAM còn dùng được; 0 nếu không đọc được. Bản sim: số giả */
int  sysinfo_disk_mb(int *total);              /* chỗ còn trống trên phân vùng gốc; 0 nếu không đọc được */
#endif
