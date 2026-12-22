/* wifi.c với wpa_cli giả: trạng thái nền, và lần quét không được đè mất lệnh kết nối */
#include "wifi.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); exit(1); } } while (0)

static char dir[] = "/tmp/wifi_XXXXXX";

static void tool(const char *name, const char *body)
{
    char p[64];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    CHECK(f);
    fprintf(f, "#!/bin/sh\n%s\n", body);
    fclose(f);
    chmod(p, 0755);
}

static bool linked(const char *want)
{
    char ssid[WIFI_SSID_MAX];
    int dbm;
    for (int i = 0; i < 200; i++, usleep(50000)) if (wifi_link(ssid, sizeof(ssid), &dbm) && !strcmp(ssid, want) && dbm == -57) return true;
    return false;
}

int main(void)
{
    char path[512];
    CHECK(mkdtemp(dir));
    snprintf(path, sizeof(path), "%s:%s", dir, getenv("PATH"));
    setenv("PATH", path, 1);
    setenv("D", dir, 1);
    tool("wpa_cli", "case $3 in\n"
         "status) echo wpa_state=COMPLETED; echo \"ssid=$(cat $D/ssid)\"; echo ip_address=10.0.0.2;;\n"
         "add_network) echo 1;;\n"
         "select_network) echo Moi > $D/ssid;;\n"
         "scan_results) echo 'bssid / frequency / signal level / flags / ssid'; printf 'aa:bb\\t2412\\t-50\\t[WPA2-PSK]\\tMoi\\n';;\n"
         "remove_network) echo \"$4\" >> $D/removed; echo OK;;\n"
         "save_config) cat $D/save 2>/dev/null || echo OK;;\n"
         "esac");
    tool("iw", "echo 'signal: -57 dBm'");
    tool("killall", "");
    tool("cp", "");
    tool("udhcpc", "");
    snprintf(path, sizeof(path), "%s/ssid", dir);
    FILE *f = fopen(path, "w");
    CHECK(f);
    fputs("Cu\n", f);
    fclose(f);

    wifi_start();
    CHECK(linked("Cu"));                      /* có trạng thái mà không cần mở màn Wi-Fi */
    wifi_scan();
    usleep(300000);                           /* đang quét */
    wifi_connect("Moi", "12345678");
    wifi_scan();
    CHECK(linked("Moi"));
    wifi_op_t op = WIFI_IDLE;
    wifi_net_t nets[WIFI_MAX_NETS];
    for (int i = 0; i < 100 && op != WIFI_OK; i++, usleep(50000)) wifi_get(NULL, 0, NULL, &op, NULL, 0);
    CHECK(op == WIFI_OK);
    wifi_clear_result();
    CHECK(wifi_get(nets, WIFI_MAX_NETS, NULL, &op, NULL, 0) == 1 && op == WIFI_IDLE && !strcmp(nets[0].ssid, "Moi"));

    CHECK(wifi_forget_all());
    char gone[16] = "";
    snprintf(path, sizeof(path), "%s/removed", dir);
    CHECK((f = fopen(path, "r")) && fgets(gone, sizeof(gone), f) && !strcmp(gone, "all\n"));
    fclose(f);
    snprintf(path, sizeof(path), "%s/save", dir);
    CHECK((f = fopen(path, "w")) && fputs("FAIL\n", f) >= 0 && !fclose(f));
    CHECK(!wifi_forget_all());                /* wpa_cli vẫn trả mã 0 khi không lưu được */
    puts("wifi: ok");
    return 0;
}
