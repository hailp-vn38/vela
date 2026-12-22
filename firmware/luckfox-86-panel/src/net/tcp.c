#include "tcp.h"
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

int url_parse(const char *s, url_t *u)
{
    memset(u, 0, sizeof(*u));
    const char *p = strstr(s, "://");
    if (!p || (size_t)(p - s) >= sizeof(u->scheme)) return -1;
    memcpy(u->scheme, s, (size_t)(p - s));
    if (strcmp(u->scheme, "ws") && strcmp(u->scheme, "http")) return -1;   /* chưa hỗ trợ TLS */
    p += 3;
    size_t auth = strcspn(p, "/?#"), host = strcspn(p, ":/?#");
    if (host == 0 || host >= sizeof(u->host)) return -1;
    memcpy(u->host, p, host);
    u->port = 80;
    if (host < auth) {
        char *end;
        long port = strtol(p + host + 1, &end, 10);
        if (end != p + auth || port < 1 || port > 65535) return -1;
        u->port = (int)port;
    }
    int n = snprintf(u->path, sizeof(u->path), "%s%s", p[auth] == '/' ? "" : "/", p + auth);
    return n < (int)sizeof(u->path) ? 0 : -1;
}

static int dial_one(const struct addrinfo *a, int timeout_ms)
{
    int fd = socket(a->ai_family, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    fcntl(fd, F_SETFD, FD_CLOEXEC);                       /* aplay/arecord/wpa_cli không giữ socket */
    int fl = fcntl(fd, F_GETFL), err = 0, one = 1;
    socklen_t el = sizeof(err);
    fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    if (connect(fd, a->ai_addr, a->ai_addrlen) < 0 && errno != EINPROGRESS) { close(fd); return -1; }
    struct pollfd pf = { .fd = fd, .events = POLLOUT };
    if (poll(&pf, 1, timeout_ms) != 1 || getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &el) || err) { close(fd); return -1; }
    fcntl(fd, F_SETFL, fl);
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    struct timeval tv = { .tv_sec = 5 };                  /* server ngừng đọc: send() lỗi thay vì treo mãi */
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    return fd;
}

int tcp_dial(const char *host, int port, int timeout_ms)
{
    char service[8];
    snprintf(service, sizeof(service), "%d", port);
    struct addrinfo hint = { .ai_family = AF_UNSPEC, .ai_socktype = SOCK_STREAM }, *list;
    if (getaddrinfo(host, service, &hint, &list)) return -1;
    int fd = -1;
    for (struct addrinfo *a = list; a && fd < 0; a = a->ai_next) fd = dial_one(a, timeout_ms);
    freeaddrinfo(list);
    return fd;
}

int tcp_send_all(int fd, const void *p, size_t n)
{
    const char *b = p;
    while (n) {
        ssize_t r = send(fd, b, n, 0);                    /* SIGPIPE đã bị bỏ qua (voice_start) */
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return -1;
        b += r; n -= (size_t)r;
    }
    return 0;
}
