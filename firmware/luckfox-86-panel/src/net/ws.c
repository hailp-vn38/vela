/* Dựa trên ui/src/platform/ws.c của luckfox-86-panel-ui (MIT), thêm header, khung nhị phân và mã đóng. */
#include "ws.h"
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/socket.h>
#include <unistd.h>

#define PARTIAL_MS  3000             /* chờ phần còn lại của một khung đã bắt đầu */
#define MESSAGE_MAX (256 * 1024)
enum { OP_CLOSE = 8, OP_PING = 9, OP_PONG = 10 };

static void random_bytes(uint8_t *p, size_t n)
{
    FILE *f = fopen("/dev/urandom", "rb");
    size_t got = f ? fread(p, 1, n, f) : 0;
    if (f) fclose(f);
    while (got < n) p[got++] = (uint8_t)rand();
}

/* Đọc đúng n byte. 1 = đủ, 0 = hết giờ trước byte đầu tiên, -1 = lỗi */
static int recv_all(int fd, void *p, size_t n, int timeout_ms)
{
    uint8_t *b = p;
    for (int first = 1; n; ) {
        struct pollfd pf = { .fd = fd, .events = POLLIN };
        int r = poll(&pf, 1, first ? timeout_ms : PARTIAL_MS);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return r == 0 && first ? 0 : -1;
        ssize_t k = recv(fd, b, n, 0);
        if (k <= 0) return -1;
        b += k; n -= (size_t)k; first = 0;
    }
    return 1;
}

static void b64(const uint8_t *in, int n, char *out)
{
    static const char t[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    int o = 0;
    for (int i = 0; i < n; i += 3) {
        uint32_t v = (uint32_t)in[i] << 16 | (i + 1 < n ? in[i + 1] << 8 : 0) | (i + 2 < n ? in[i + 2] : 0);
        out[o++] = t[v >> 18 & 63]; out[o++] = t[v >> 12 & 63];
        out[o++] = i + 1 < n ? t[v >> 6 & 63] : '=';
        out[o++] = i + 2 < n ? t[v & 63] : '=';
    }
    out[o] = 0;
}

int ws_connect(ws_t *w, const url_t *u, const char *headers, int timeout_ms)
{
    memset(w, 0, sizeof(*w));
    w->fd = -1;
    int fd = tcp_dial(u->host, u->port, timeout_ms);
    if (fd < 0) return -1;

    uint8_t key[16];
    char k64[32], req[2048], hdr[4096];
    random_bytes(key, sizeof(key));
    b64(key, sizeof(key), k64);
    int n = snprintf(req, sizeof(req), "GET %s HTTP/1.1\r\nHost: %s:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                     "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n%s\r\n", u->path, u->host, u->port, k64, headers);
    if (n >= (int)sizeof(req) || tcp_send_all(fd, req, (size_t)n)) { close(fd); return -1; }

    size_t hl = 0;                                        /* từng byte: không nuốt mất khung đầu tiên */
    do {
        if (hl >= sizeof(hdr) - 1 || recv_all(fd, hdr + hl, 1, timeout_ms) != 1) { close(fd); return -1; }
        hl++;
    } while (hl < 4 || memcmp(hdr + hl - 4, "\r\n\r\n", 4));
    hdr[hl] = 0;
    int status = -1;
    sscanf(hdr, "HTTP/%*s %d", &status);
    if (status != 101) { close(fd); return status; }

    w->cap = 8192;
    w->buf = malloc(w->cap);
    if (!w->buf) { close(fd); return -1; }
    w->fd = fd;
    return 0;
}

int ws_send(ws_t *w, int op, const void *p, size_t n)
{
    if (w->fd < 0 || n > 65535) return -1;
    uint8_t *f = malloc(n + 8), *b = f;
    if (!f) return -1;
    *b++ = (uint8_t)(0x80 | op);
    if (n < 126) *b++ = (uint8_t)(0x80 | n);
    else { *b++ = 0x80 | 126; *b++ = (uint8_t)(n >> 8); *b++ = (uint8_t)n; }
    uint8_t *mask = b;
    for (int i = 0; i < 4; i++) *b++ = (uint8_t)rand();
    for (size_t i = 0; i < n; i++) b[i] = ((const uint8_t *)p)[i] ^ mask[i & 3];
    int r = tcp_send_all(w->fd, f, (size_t)(b - f) + n);
    free(f);
    return r;
}

static int control_frame(ws_t *w, int op, size_t n)
{
    uint8_t c[125];
    if (n > sizeof(c) || (n && recv_all(w->fd, c, n, PARTIAL_MS) != 1)) return -1;
    if (op == OP_PING) return ws_send(w, OP_PONG, c, n);
    if (op == OP_CLOSE) { w->close_code = n >= 2 ? c[0] << 8 | c[1] : 1005; return -1; }
    return 0;
}

int ws_recv(ws_t *w, int timeout_ms)
{
    if (w->fd < 0) return WS_CLOSED;
    w->len = 0;
    for (int type = WS_NONE;;) {
        uint8_t h[2], e[8];
        int r = recv_all(w->fd, h, 2, type ? PARTIAL_MS : timeout_ms);
        if (r <= 0) return r == 0 && !type ? WS_NONE : WS_CLOSED;
        int op = h[0] & 0x0f;
        uint64_t n = h[1] & 0x7f;
        int ext = n == 126 ? 2 : n == 127 ? 8 : 0;
        if (h[1] & 0x80) return WS_CLOSED;                /* server không được che khung */
        if (ext) {
            if (recv_all(w->fd, e, (size_t)ext, PARTIAL_MS) != 1) return WS_CLOSED;
            n = 0;
            for (int i = 0; i < ext; i++) n = n << 8 | e[i];
        }
        if (op >= OP_CLOSE) {
            if (n > 125 || control_frame(w, op, (size_t)n)) return WS_CLOSED;
            if (!type) return WS_NONE;                    /* trả quyền cho vòng lặp phiên */
            continue;
        }
        if (n > MESSAGE_MAX - w->len) return WS_CLOSED;
        if (w->len + n + 1 > w->cap) {
            size_t cap = w->len + (size_t)n + 1;
            uint8_t *nb = realloc(w->buf, cap);
            if (!nb) return WS_CLOSED;
            w->buf = nb; w->cap = cap;
        }
        if (n && recv_all(w->fd, w->buf + w->len, (size_t)n, PARTIAL_MS) != 1) return WS_CLOSED;
        w->len += (size_t)n;
        if (op) type = op;                                /* 0 = khung nối tiếp */
        if (h[0] & 0x80) { w->buf[w->len] = 0; return type; }
    }
}

void ws_close(ws_t *w)
{
    if (w->fd >= 0) {
        static const uint8_t normal[2] = { 1000 >> 8, 1000 & 0xff };
        ws_send(w, OP_CLOSE, normal, sizeof(normal));
        close(w->fd);
    }
    w->fd = -1;
    free(w->buf);
    w->buf = NULL;
}
