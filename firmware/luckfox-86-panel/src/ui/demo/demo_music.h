/* Trình phát giả và kho nhạc mẫu của chế độ demo, đứng sau music_data.h và library.h */
#ifndef DEMO_MUSIC_H
#define DEMO_MUSIC_H
#include <stdbool.h>
void demo_music_init(bool play_now);              /* play_now: đang phát dở một bài */
void demo_music_next(void);                   /* chưa có nhạc thì phát danh sách mẫu */
void demo_music_stop(void);
#endif
