/* Wi-Fi giả trên máy tính, để dựng giao diện. Mật khẩu đúng là 12345678 */
#ifdef APP_SIM
#include "wifi_radio.h"
#include "lang.h"
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static char mock_cur[WIFI_SSID_MAX] = "MyWiFi";
bool wifi_forget_all(void) { return true; }
static char mock_saved[4][WIFI_SSID_MAX] = { "MyWiFi" };
void radio_status(wifi_status_t *s)
{
    memset(s, 0, sizeof(*s));
    if (mock_cur[0]) { strcpy(s->state, "COMPLETED"); snprintf(s->ssid, sizeof(s->ssid), "%s", mock_cur); strcpy(s->ip, "192.168.1.88"); s->signal = -55; s->connected = true; }
    else strcpy(s->state, "SCANNING");
}
static bool mock_is_saved(const char *n) { for (int i = 0; i < 4; i++) if (!strcmp(mock_saved[i], n)) return true; return false; }
int radio_scan(wifi_net_t *out, wifi_status_t *now)
{
    static const struct { const char *s; int sig; bool sec; } M[] = {
        {"MyWiFi", -55, true}, {"Hang_Xom", -58, true}, {"Quán Cà Phê Free", -66, false},
        {"Tang2_WiFi", -71, true}, {"Nhà_Bên_Cạnh", -79, true}, {"TP-LINK_A3F2", -84, true} };
    sleep(2);
    int n = 0;
    for (unsigned i = 0; i < sizeof(M) / sizeof(M[0]); i++) {
        wifi_net_t *x = &out[n++];
        memset(x, 0, sizeof(*x));
        snprintf(x->ssid, sizeof(x->ssid), "%s", M[i].s);
        x->signal = M[i].sig; x->secured = M[i].sec; x->saved = mock_is_saved(M[i].s);
        x->current = !strcmp(M[i].s, mock_cur);
    }
    radio_status(now);
    return n;
}
void radio_connect(const char *ssid, const char *psk)
{
    sleep(2);
    if (psk && strcmp(psk, "12345678")) { wifi_report(WIFI_BAD_PASS, tr("Sai mật khẩu")); return; }
    snprintf(mock_cur, sizeof(mock_cur), "%s", ssid);
    for (int i = 0; i < 4; i++) if (!mock_saved[i][0] || !strcmp(mock_saved[i], ssid)) { snprintf(mock_saved[i], WIFI_SSID_MAX, "%s", ssid); break; }
    wifi_report(WIFI_OK, tr("Đã kết nối %s · IP 192.168.1.88"), ssid);
}
void radio_forget(const char *ssid)
{
    for (int i = 0; i < 4; i++) if (!strcmp(mock_saved[i], ssid)) mock_saved[i][0] = 0;
    if (!strcmp(mock_cur, ssid)) mock_cur[0] = 0;
    wifi_report(WIFI_IDLE, tr("Đã quên mạng %s"), ssid);
}

void radio_start(void) {}
#endif
