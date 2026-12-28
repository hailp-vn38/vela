#include "http.h"
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

/* Yêu cầu HTTP/1.0: server trả thân nguyên khối (không chunked) rồi đóng kết nối */
static int exchange(const char *host, int port, const char *req, char *out, size_t cap, size_t *body, int timeout_ms)
{
    int fd = tcp_dial(host, port, timeout_ms);
    if (fd < 0) return -1;
    if (tcp_send_all(fd, req, strlen(req))) { close(fd); return -1; }

    size_t len = 0;
    for (;;) {
        struct pollfd pf = { .fd = fd, .events = POLLIN };
        if (len + 1 >= cap || poll(&pf, 1, timeout_ms) != 1) { close(fd); return -1; }
        ssize_t r = recv(fd, out + len, cap - 1 - len, 0);
        if (r < 0) { close(fd); return -1; }
        if (r == 0) break;
        len += (size_t)r;
    }
    close(fd);
    out[len] = 0;
    int status;
    char *b = strstr(out, "\r\n\r\n");
    if (!b || sscanf(out, "HTTP/%*s %d", &status) != 1) return -1;
    *body = len - (size_t)(b + 4 - out);
    memmove(out, b + 4, *body + 1);
    return status;
}

int http_post_json(const url_t *u, const char *headers, const char *body, char *out, size_t cap, int timeout_ms)
{
    char req[2048];
    size_t len;
    int n = snprintf(req, sizeof(req), "POST %s HTTP/1.0\r\nHost: %s:%d\r\nContent-Type: application/json\r\n"
                     "Content-Length: %zu\r\n%s\r\n%s", u->path, u->host, u->port, strlen(body), headers, body);
    return n < (int)sizeof(req) ? exchange(u->host, u->port, req, out, cap, &len, timeout_ms) : -1;
}

int http_get(const char *host, int port, const char *path, char *out, size_t cap, int timeout_ms)
{
    size_t len;
    return http_get_data(host, port, path, "", out, cap, &len, timeout_ms);
}

int http_get_data(const char *host, int port, const char *path, const char *headers, char *out, size_t cap, size_t *len, int timeout_ms)
{
    char req[1024];
    int n = snprintf(req, sizeof(req), "GET %s HTTP/1.0\r\nHost: %s\r\n%s\r\n", path, host, headers);
    return n < (int)sizeof(req) ? exchange(host, port, req, out, cap, len, timeout_ms) : -1;
}

int http_get_stream(const url_t *u, const char *headers, bool (*sink)(void *arg, const void *data, size_t n), void *arg, int timeout_ms)
{
    char buf[4096];
    int n = snprintf(buf, sizeof(buf), "GET %s HTTP/1.0\r\nHost: %s:%d\r\n%s\r\n", u->path, u->host, u->port, headers);
    if (n >= (int)sizeof(buf)) return -1;
    int fd = tcp_dial(u->host, u->port, timeout_ms), status = -1;
    if (fd < 0) return -1;
    bool ok = !tcp_send_all(fd, buf, strlen(buf)), body = false;
    size_t len = 0;
    while (ok) {
        struct pollfd pf = { .fd = fd, .events = POLLIN };
        ssize_t r = poll(&pf, 1, timeout_ms) == 1 ? recv(fd, buf + len, sizeof(buf) - 1 - len, 0) : -1;
        if (r <= 0) { ok = r == 0 && body; break; }
        len += (size_t)r;
        char *from = buf;
        if (!body) {
            buf[len] = 0;
            from = strstr(buf, "\r\n\r\n");
            if (!from) { ok = len < sizeof(buf) - 1; continue; }
            if (sscanf(buf, "HTTP/%*s %d", &status) != 1) { ok = false; break; }
            if (status != 200) break;
            from += 4;
            body = true;
        }
        size_t k = len - (size_t)(from - buf);
        ok = !k || sink(arg, from, k);
        len = 0;
    }
    close(fd);
    return ok ? status : -1;
}
