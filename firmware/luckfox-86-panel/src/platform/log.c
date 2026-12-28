#include "log.h"
#include <stdarg.h>
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#define LOG_MAX (256 * 1024)                  /* /tmp nằm trong RAM: đầy thì xóa làm lại */

void log_line(const char *fmt, ...)
{
    char at[24], text[400];
    struct stat sb;
    struct tm tm;
    time_t now = time(NULL);
    va_list a;
    va_start(a, fmt);
    vsnprintf(text, sizeof(text), fmt, a);
    va_end(a);
    localtime_r(&now, &tm);
    strftime(at, sizeof(at), "%Y-%m-%d %H:%M:%S", &tm);
    if (!fstat(STDERR_FILENO, &sb) && S_ISREG(sb.st_mode) && sb.st_size > LOG_MAX) (void)!ftruncate(STDERR_FILENO, 0);
    fprintf(stderr, "%s %s\n", at, text);
}
