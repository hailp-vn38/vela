#include "device.h"
#include "storage.h"
#include "tcp.h"
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static pthread_once_t once = PTHREAD_ONCE_INIT;
static char client[40];

static void new_uuid(char *o, size_t cap)
{
    unsigned char b[16] = {0};
    FILE *f = fopen("/dev/urandom", "rb");
    if (f) { if (fread(b, 1, sizeof(b), f) != sizeof(b)) b[0] = 0; fclose(f); }
    b[6] = (unsigned char)((b[6] & 0x0f) | 0x40);
    b[8] = (unsigned char)((b[8] & 0x3f) | 0x80);
    int n = 0;
    for (int i = 0; i < 16; i++)
        n += snprintf(o + n, cap - (size_t)n, "%s%02x", i == 4 || i == 6 || i == 8 || i == 10 ? "-" : "", b[i]);
}

static void load(void)
{
    store_get_str("voice_client_id", client, sizeof(client));
    if (!client[0]) { new_uuid(client, sizeof(client)); store_set_str("voice_client_id", client); }
}

const char *device_id(void)
{
    static _Thread_local char id[64];
    id[0] = 0;
#ifdef APP_BOARD
    FILE *f = fopen("/sys/class/net/wlan0/address", "r");   /* đọc lại mỗi lần: driver Wi-Fi có thể nạp sau app */
    if (f) { if (fgets(id, sizeof(id), f)) id[strcspn(id, "\r\n")] = 0; fclose(f); }
#else
    const char *e = getenv("VELA_DEVICE_ID");
    if (e) snprintf(id, sizeof(id), "%s", e);
#endif
    return id[0] ? id : device_client_id();
}

const char *device_client_id(void) { pthread_once(&once, load); return client; }

int server_ota_url(const char *addr, char *out, size_t cap)
{
    url_t u;
    int n = snprintf(out, cap, "http://%s%s/voice/ota/", addr, strchr(addr, ':') ? "" : ":8000");
    if (!addr[0] || strpbrk(addr, " /\r\n") || n >= (int)cap) return -1;
    return url_parse(out, &u);
}

void server_address(char *out, size_t cap)
{
    const char *e = getenv("VELA_SERVER");
    if (e) snprintf(out, cap, "%s", e);
    else store_get_str("voice_server", out, cap);
}

int server_set_address(const char *addr)
{
    char url[SERVER_MAX + 40];
    if (strlen(addr) >= SERVER_MAX || server_ota_url(addr, url, sizeof(url))) return -1;
    return store_set_str("voice_server", addr) ? 0 : -2;
}
