#include "demo_music.h"
#include "library.h"
#include "music_data.h"
#include <stdlib.h>

/* ---- dữ liệu mẫu. id của bài là số thứ tự trong ALL ---- */

static const track_t ALL[] = {
    { "0", "Đêm trên vịnh", "Sóng Đêm", 256 },
    { "1", "Phố sau mưa", "Hiên Nhà", 221 },
    { "2", "Chuyến tàu cuối", "Mây Lang Thang", 305 },
    { "3", "Ngủ quên trên đồi", "Hiên Nhà", 198 },
    { "4", "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 274 },
    { "5", "Mùa gió", "Sóng Đêm", 233 },
    { "6", "Tách trà nguội", "Mây Lang Thang", 187 },
    { "7", "Hải đăng", "Người Gác Đèn", 242 },
    { "8", "Tiếng ve", "Hiên Nhà", 209 },
    { "9", "Ngày mai trời nắng", "Sóng Đêm", 215 },
};
/* Màu của từng bài trong ALL */
static const struct { uint32_t color, accent; } LOOK[] = {
    { 0xc23a3f, 0xffc15a }, { 0x235f96, 0x8fd3ff }, { 0x5d3a86, 0xa78bff }, { 0x1f6e5a, 0x7fe0b8 }, { 0xa8452f, 0xffc15a },
    { 0x235f96, 0xfff3e2 }, { 0x93401f, 0xff8d5c }, { 0x8f2730, 0x8fd3ff }, { 0x1f6e5a, 0xffe8a8 }, { 0xa8452f, 0xffe8a8 },
};
static const track_t SONG_DEM[] = {
    { "0", "Đêm trên vịnh", "Sóng Đêm", 256 },
    { "5", "Mùa gió", "Sóng Đêm", 233 },
    { "9", "Ngày mai trời nắng", "Sóng Đêm", 215 },
};
static const track_t HIEN_NHA[] = {
    { "1", "Phố sau mưa", "Hiên Nhà", 221 },
    { "3", "Ngủ quên trên đồi", "Hiên Nhà", 198 },
    { "8", "Tiếng ve", "Hiên Nhà", 209 },
};
static const track_t LANG_THANG[] = {
    { "2", "Chuyến tàu cuối", "Mây Lang Thang", 305 },
    { "6", "Tách trà nguội", "Mây Lang Thang", 187 },
};
static const track_t GAC_DEN[] = {
    { "4", "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 274 },
    { "7", "Hải đăng", "Người Gác Đèn", 242 },
};

#define LIST(name, sub, color, cover) { ALBUM_LIST, name, sub ", 10 bài", color, 0xfff3e2, cover, 10, "", "", "", ALL }
#define RAIN   LIST("Chiều mưa ở nhà", "Gợi ý cho hôm nay", 0x235f96, 1)
#define NIGHT  LIST("Đêm trên vịnh", "Sóng Đêm", 0x4b3a9c, 2)
#define SUNSET LIST("Hoàng hôn", "Acoustic", 0x8f2730, 5)
static const album_t PICKS[] = {
    RAIN, NIGHT, LIST("Cà phê sáng", "Nhẹ nhàng, không lời", 0xa8452f, 3), LIST("Lên núi", "Nhạc đi đường", 0x1f6e5a, 4), SUNSET,
    LIST("Chạy bộ", "Nhịp nhanh", 0x5d3a86, 6), LIST("Lửa trại", "Hát cùng nhau", 0x93401f, 7),
};
#define RANK(n, name, artist, color, accent) { ALBUM_SONG, name, artist, color, accent, n, 0, "", "", "", NULL }
static const album_t CHART[] = {
    RANK(1, "Đêm trên vịnh", "Sóng Đêm", 0xc23a3f, 0xffc15a), RANK(2, "Phố sau mưa", "Hiên Nhà", 0x235f96, 0x8fd3ff),
    RANK(3, "Chuyến tàu cuối", "Mây Lang Thang", 0x5d3a86, 0xa78bff), RANK(4, "Ngủ quên trên đồi", "Hiên Nhà", 0x1f6e5a, 0x7fe0b8),
    RANK(5, "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 0xa8452f, 0xffc15a), RANK(6, "Mùa gió", "Sóng Đêm", 0x235f96, 0xfff3e2),
    RANK(7, "Tách trà nguội", "Mây Lang Thang", 0x93401f, 0xff8d5c), RANK(8, "Hải đăng", "Người Gác Đèn", 0x8f2730, 0x8fd3ff),
    RANK(9, "Tiếng ve", "Hiên Nhà", 0x1f6e5a, 0xffe8a8), RANK(10, "Ngày mai trời nắng", "Sóng Đêm", 0xa8452f, 0xffe8a8),
};
static const album_t ARTISTS[] = {
    { ALBUM_ARTIST, "Sóng Đêm", "Nghệ sĩ, 3 bài", 0xc23a3f, 0xffc15a, 0, 3, "", "", "", SONG_DEM }, { ALBUM_ARTIST, "Hiên Nhà", "Nghệ sĩ, 3 bài", 0x1f6e5a, 0x7fe0b8, 0, 3, "", "", "", HIEN_NHA },
    { ALBUM_ARTIST, "Mây Lang Thang", "Nghệ sĩ, 2 bài", 0x5d3a86, 0xa78bff, 0, 2, "", "", "", LANG_THANG }, { ALBUM_ARTIST, "Người Gác Đèn", "Nghệ sĩ, 2 bài", 0x235f96, 0x8fd3ff, 0, 2, "", "", "", GAC_DEN },
};
static const album_t HEARD[] = { SUNSET, NIGHT, RAIN };
static const album_t RANKING = LIST("Thịnh hành", "Nghe nhiều nhất", 0x5d3a86, 6);
static const shelf_t SHELF[SHELVES] = { { "Gợi ý", PICKS, 7 }, { "Thịnh hành", CHART, 10 }, { "Nghệ sĩ", ARTISTS, 4 }, { "Đã nghe", HEARD, 3 } };

/* Lời mẫu, tự viết */
static const lyric_t VINH[] = {
    { 0, "" }, { 14000, "Thuyền ai thả neo bên kia vịnh" }, { 20000, "Đèn khuya rơi xuống nước thành sao" }, { 27000, "Gió mang mùi muối qua hiên vắng" },
    { 34000, "Mang theo câu chuyện của hôm nào" }, { 42000, "" }, { 56000, "Ta ngồi đếm từng con sóng nhỏ" }, { 62000, "Sóng đi rồi sóng lại quay về" },
    { 69000, "Chỉ có những điều ta chưa nói" }, { 75000, "Trôi xa theo ánh đèn bên kia, trôi mãi chưa về" }, { 84000, "Đêm trên vịnh" }, { 89000, "Đêm rất dài" },
    { 94000, "Ai hát khẽ cho biển ngủ say" }, { 102000, "Đêm trên vịnh" }, { 107000, "Đêm rất xanh" }, { 112000, "Mai nắng lên ta lại khởi hành" }, { 121000, "" },
    { 138000, "Người đi có nhớ bờ đá cũ" }, { 145000, "Nơi hai cái bóng đứng cạnh nhau" }, { 152000, "Thủy triều lên xóa bao dấu bước" },
    { 159000, "Mà không xóa được một lời chào" }, { 168000, "Đêm trên vịnh" }, { 173000, "Đêm rất dài" }, { 178000, "Ai hát khẽ cho biển ngủ say" },
    { 186000, "Đêm trên vịnh" }, { 191000, "Đêm rất xanh" }, { 196000, "Mai nắng lên ta lại khởi hành" }, { 206000, "" },
};
static const lyric_t PHO[] = {
    { 0, "Mưa vừa tạnh trên mái hiên" }, { 0, "Phố còn giữ một vệt đèn" }, { 0, "Ai mang ô đi qua ngõ nhỏ" }, { 0, "Bước chân nghe rất quen" },
    { 0, "Ly cà phê còn hơi ấm" }, { 0, "Tiếng xe xa dần cuối đường" }, { 0, "Ngày trôi chậm như giọt nước" }, { 0, "Đọng hoài trên lá, trên tường, trên những điều còn vương" },
    { 0, "Phố sau mưa" }, { 0, "Trời trong lại" }, { 0, "Mình đi thêm một vòng thôi" }, { 0, "Phố sau mưa" }, { 0, "Đừng về vội" }, { 0, "Để chuyện cũ kịp khô rồi" },
};

/* ---- trình phát giả ---- */

static const track_t *list;                   /* NULL: không có nhạc */
static int count, song;                       /* song: bài thứ mấy trong list */
static bool paused, shuffled, repeating;
static uint32_t started;                      /* lúc bài bắt đầu, đã trừ những quãng dừng */
static int stopped;                           /* đang dừng ở mili giây nào */

static int ms(void) { return !list ? 0 : paused ? stopped : (int)lv_tick_elaps(started); }

static void seek_ms(int at)
{
    stopped = at;
    started = lv_tick_get() - (uint32_t)at;
}

static void play(int n)
{
    song = n % count;
    paused = false;
    seek_ms(0);
}

/* Xáo trộn: bài bất kỳ khác bài đang phát */
static int after(void) { return song + (shuffled && count > 1 ? 1 + rand() % (count - 1) : 1); }

static void play_list(const track_t *t, int n, int at)
{
    list = t;
    count = n;
    play(at);
}

static void get(music_t *m)
{
    if (list && !paused && ms() >= list[song].seconds * 1000) play(repeating ? song : after());
    *m = (music_t){ .on = list, .paused = paused, .shuffle = shuffled, .repeat = repeating, .at = ms() / 1000 };
    if (!list) return;
    const track_t *t = &list[song];
    int look = atoi(t->id);
    m->color = LOOK[look].color;
    m->accent = LOOK[look].accent;
    m->length = t->seconds;
    lv_strlcpy(m->id, t->id, sizeof(m->id));
    lv_strlcpy(m->title, t->title, sizeof(m->title));
    lv_strlcpy(m->artist, t->artist, sizeof(m->artist));
}

static void command(music_cmd_t cmd, int at)
{
    if (!list) return;
    switch (cmd) {
    case MUSIC_NEXT: play(after()); break;
    case MUSIC_PREV: play(ms() > 3000 ? song : song + count - 1); break;      /* đang giữa bài: nghe lại từ đầu */
    case MUSIC_SHUFFLE: shuffled = !shuffled; break;
    case MUSIC_REPEAT: repeating = !repeating; break;
    case MUSIC_SEEK: seek_ms(at * 1000); break;
    case MUSIC_PAUSE:
        seek_ms(ms());
        paused = !paused;
        break;
    }
}

static bool sounding(void) { return list && !paused; }
static bool play_query(const char *query) { (void)query; return false; }

static const lyrics_t *lyrics(void)
{
    static const lyrics_t TIMED = { true, VINH, sizeof(VINH) / sizeof(*VINH) }, PLAIN = { false, PHO, sizeof(PHO) / sizeof(*PHO) };
    int look = list ? atoi(list[song].id) : -1;
    return look == 0 ? &TIMED : look == 1 ? &PLAIN : NULL;
}

static bool lyrics_wait(void) { return false; }

static const music_source_t SOURCE = { .get = get, .ms = ms, .sounding = sounding, .command = command, .seek_ms = seek_ms, .play_list = play_list,
                                       .play_query = play_query, .lyrics = lyrics, .lyrics_loading = lyrics_wait };

void demo_music_next(void)
{
    if (list) music_command(MUSIC_NEXT, 0);
    else library_play(&PICKS[1], 1);
}

void demo_music_init(bool play_now)
{
    music_use(&SOURCE);
    library_demo(SHELF, &RANKING);
    if (!play_now) return;
    library_play(&PICKS[1], 0);
    music_command(MUSIC_SEEK, 100);
}

void demo_music_stop(void)
{
    list = NULL;
    music_sync();
}
