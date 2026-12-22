#include "http.h"
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

/* Yêu cầu HTTP/1.0: server trả thân nguyên khối (không chunked) rồi đóng kết nối */
static int exchange(const char *host, int port, const char *req, char *out, size_t cap, int timeout_ms)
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
    memmove(out, b + 4, strlen(b + 4) + 1);
    return status;
}

int http_post_json(const url_t *u, const char *headers, const char *body, char *out, size_t cap, int timeout_ms)
{
    char req[2048];
    int n = snprintf(req, sizeof(req), "POST %s HTTP/1.0\r\nHost: %s:%d\r\nContent-Type: application/json\r\n"
                     "Content-Length: %zu\r\n%s\r\n%s", u->path, u->host, u->port, strlen(body), headers, body);
    return n < (int)sizeof(req) ? exchange(u->host, u->port, req, out, cap, timeout_ms) : -1;
}

int http_get(const char *host, int port, const char *path, char *out, size_t cap, int timeout_ms)
{
    char req[1024];
    int n = snprintf(req, sizeof(req), "GET %s HTTP/1.0\r\nHost: %s\r\n\r\n", path, host);
    return n < (int)sizeof(req) ? exchange(host, port, req, out, cap, timeout_ms) : -1;
}
