/* Ngôn ngữ của giao diện. Trong mã vẫn viết tiếng Việt; tr() tra bản tiếng Anh trong lang_en.c.
 * Bảng hằng (static const) thì để nguyên chữ Việt rồi gọi tr() lúc dùng. Thêm chữ mới mà quên dịch thì tests/check_lang.py báo. */
#ifndef LANG_H
#define LANG_H
#include <stddef.h>
#ifdef __GNUC__
#define TR_FORMAT(n) __attribute__((format_arg(n)))      /* trình biên dịch vẫn soát được tham số của printf */
#else
#define TR_FORMAT(n)
#endif

typedef enum { LANG_VI, LANG_EN } lang_t;

lang_t lang_get(void);                        /* gọi từ luồng nào cũng được */
void lang_set(lang_t l);                      /* có lưu lại; màn đang mở phải tự dựng lại */
const char *tr(const char *vi) TR_FORMAT(1);  /* chưa có bản dịch thì trả lại chính nó */
const char *tr_n(const char *vi, long n) TR_FORMAT(1);     /* như trên, n = 1 thì lấy dạng số ít */
const char *month_en(int m);                  /* 1 → "January" */

typedef struct { const char *vi, *en, *one; } phrase_t;    /* one: dạng số ít, NULL = như en */
extern const phrase_t LANG_EN_PHRASE[];
extern const size_t LANG_EN_PHRASES;
#endif
