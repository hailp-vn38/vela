#include "lyrics.h"
#include "demo.h"
#include "home_data.h"
#include "song_lyrics.h"
#include <string.h>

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

static song_lyrics_t song;

static const lyrics_t *song_words(void)
{
    static lyric_t line[SONG_LINES];
    static lyrics_t all[2];                   /* thay nhau, để lời mới là con trỏ mới */
    static unsigned seen, turn;
    if (song_lyrics_get(&song, &seen)) {
        for (int i = 0; i < song.n; i++) line[i] = (lyric_t){ song.line[i].at, song.line[i].text };
        all[++turn % 2] = (lyrics_t){ song.timed, line, song.n };
    }
    return song.n ? &all[turn % 2] : NULL;
}

bool lyrics_loading(void) { return !demo_on() && song.loading; }

const lyrics_t *lyrics_now(void)
{
    if (!demo_on()) return song_words();
    static const lyrics_t TIMED = { true, VINH, sizeof(VINH) / sizeof(*VINH) }, PLAIN = { false, PHO, sizeof(PHO) / sizeof(*PHO) };
    if (!home_data.music.on) return NULL;
    if (!strcmp(home_data.music.title, "Đêm trên vịnh")) return &TIMED;
    return strcmp(home_data.music.title, "Phố sau mưa") ? NULL : &PLAIN;
}
