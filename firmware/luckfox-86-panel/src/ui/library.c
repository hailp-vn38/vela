#include "library.h"

const song_t library_song[] = {
    { "Đêm trên vịnh", "Sóng Đêm", 0xc23a3f, 0xffc15a, 256 },
    { "Phố sau mưa", "Hiên Nhà", 0x235f96, 0x8fd3ff, 221 },
    { "Chuyến tàu cuối", "Mây Lang Thang", 0x5d3a86, 0xa78bff, 305 },
    { "Ngủ quên trên đồi", "Hiên Nhà", 0x1f6e5a, 0x7fe0b8, 198 },
    { "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 0xa8452f, 0xffc15a, 274 },
    { "Mùa gió", "Sóng Đêm", 0x235f96, 0xfff3e2, 233 },
    { "Tách trà nguội", "Mây Lang Thang", 0x93401f, 0xff8d5c, 187 },
    { "Hải đăng", "Người Gác Đèn", 0x8f2730, 0x8fd3ff, 242 },
    { "Tiếng ve", "Hiên Nhà", 0x1f6e5a, 0xffe8a8, 209 },
    { "Ngày mai trời nắng", "Sóng Đêm", 0xa8452f, 0xffe8a8, 215 },
};

static const uint8_t ALL[] = { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9 };
static const uint8_t SONG_DEM[] = { 0, 5, 9 }, HIEN_NHA[] = { 1, 3, 8 }, LANG_THANG[] = { 2, 6 }, GAC_DEN[] = { 4, 7 };

#define LIST(name, sub, color, cover) { ALBUM_LIST, name, sub ", 10 bài", color, 0xfff3e2, cover, ALL, 10 }
#define RAIN   LIST("Chiều mưa ở nhà", "Gợi ý cho hôm nay", 0x235f96, 1)
#define NIGHT  LIST("Đêm trên vịnh", "Sóng Đêm", 0x4b3a9c, 2)
#define SUNSET LIST("Hoàng hôn", "Acoustic", 0x8f2730, 5)
static const album_t PICKS[] = {
    RAIN, NIGHT, LIST("Cà phê sáng", "Nhẹ nhàng, không lời", 0xa8452f, 3), LIST("Lên núi", "Nhạc đi đường", 0x1f6e5a, 4), SUNSET,
    LIST("Chạy bộ", "Nhịp nhanh", 0x5d3a86, 6), LIST("Lửa trại", "Hát cùng nhau", 0x93401f, 7),
};
#define RANK(n, name, artist, color, accent) { ALBUM_SONG, name, artist, color, accent, n }
static const album_t CHART[] = {
    RANK(1, "Đêm trên vịnh", "Sóng Đêm", 0xc23a3f, 0xffc15a), RANK(2, "Phố sau mưa", "Hiên Nhà", 0x235f96, 0x8fd3ff),
    RANK(3, "Chuyến tàu cuối", "Mây Lang Thang", 0x5d3a86, 0xa78bff), RANK(4, "Ngủ quên trên đồi", "Hiên Nhà", 0x1f6e5a, 0x7fe0b8),
    RANK(5, "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 0xa8452f, 0xffc15a), RANK(6, "Mùa gió", "Sóng Đêm", 0x235f96, 0xfff3e2),
    RANK(7, "Tách trà nguội", "Mây Lang Thang", 0x93401f, 0xff8d5c), RANK(8, "Hải đăng", "Người Gác Đèn", 0x8f2730, 0x8fd3ff),
    RANK(9, "Tiếng ve", "Hiên Nhà", 0x1f6e5a, 0xffe8a8), RANK(10, "Ngày mai trời nắng", "Sóng Đêm", 0xa8452f, 0xffe8a8),
};
static const album_t ARTISTS[] = {
    { ALBUM_ARTIST, "Sóng Đêm", "Nghệ sĩ, 3 bài", 0xc23a3f, 0xffc15a, 0, SONG_DEM, 3 }, { ALBUM_ARTIST, "Hiên Nhà", "Nghệ sĩ, 3 bài", 0x1f6e5a, 0x7fe0b8, 0, HIEN_NHA, 3 },
    { ALBUM_ARTIST, "Mây Lang Thang", "Nghệ sĩ, 2 bài", 0x5d3a86, 0xa78bff, 0, LANG_THANG, 2 }, { ALBUM_ARTIST, "Người Gác Đèn", "Nghệ sĩ, 2 bài", 0x235f96, 0x8fd3ff, 0, GAC_DEN, 2 },
};
static const album_t HEARD[] = { SUNSET, NIGHT, RAIN };

const album_t library_chart = LIST("Thịnh hành", "Nghe nhiều nhất", 0x5d3a86, 6), *const library_first = &PICKS[1];
const shelf_t library_shelf[SHELVES] = { { "Gợi ý", PICKS, 7 }, { "Thịnh hành", CHART, 10 }, { "Nghệ sĩ", ARTISTS, 4 }, { "Đã nghe", HEARD, 3 } };
