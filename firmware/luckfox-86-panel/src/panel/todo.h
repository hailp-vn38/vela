/* Việc cần làm: việc tự làm, không có giờ và không reo (việc có giờ là lời nhắc, xem reminder.h). Chỉ gọi trên luồng LVGL.
 * Lưu ở khóa "todos". Việc đã xong được giữ tới hết ngày để xem lại. */
#ifndef TODO_H
#define TODO_H
#include <stdbool.h>
#include <stdint.h>

#define TODOS 32                              /* tính cả việc đã xong; đầy thì việc xong lâu nhất nhường chỗ */
#define TODO_TEXT 128

typedef struct {
    int id;
    int day;                                  /* đã xong: ngày làm xong, theo day_number(); 0 = lúc đó panel chưa có giờ */
    uint32_t ticked;                          /* vừa đánh dấu xong, còn hoàn tác được; 0 = không. Không lưu */
    char text[TODO_TEXT];
} todo_t;
extern const todo_t *const todo;              /* todo_open việc chưa xong, thêm trước đứng trước; rồi tới việc đã xong, mới nhất đứng trước. Chỉ đọc */
extern int todo_open, todo_count, todo_rev;   /* count tính cả việc đã xong; rev tăng mỗi khi danh sách đổi */
extern bool todo_saved;                       /* lần đổi gần nhất đã ghi được ra file */

void todo_load(void);                         /* đọc file; chưa gọi thì không ghi gì (chế độ demo) */
int todo_add(const char *text);               /* trả về vị trí; -1 = đã đủ, -2 = không ghi được ra file nên không thêm */
int todo_find(int id);                        /* -1 = không còn */
int todo_left(void);                          /* số việc chưa xong, không kể việc vừa đánh dấu */
void todo_tick(int i, uint32_t ticked);       /* đánh dấu xong nhưng còn hoàn tác được; hết hạn thì người gọi todo_finish() */
void todo_finish(int i);                      /* chuyển việc chưa xong sang phần đã xong */
void todo_mark(int i, bool done);             /* nhờ từ ngoài màn: chuyển việc sang đã xong hoặc chưa xong, kể cả việc vừa chạm; đã đúng thì thôi */
int todo_redo(int i);                         /* việc đã xong về cuối phần chưa xong; trả về vị trí mới */
void todo_remove(int i);
void todo_tidy(void);                         /* sang ngày mới thì bỏ các việc đã xong; gọi trước khi hiện hoặc kể chúng */
#endif
