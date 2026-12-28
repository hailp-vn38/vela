/* Tool nhạc */
#include "tool.h"
#include "device_tools.h"
#include "player.h"
#include "utf8.h"
#include <stdio.h>
#include <string.h>

#define MUSIC_WAIT_S 8                        /* server bỏ một lần gọi tool sau thời gian dài hơn thế này */

static char music_query[96];

static bool music_query_arg(const cJSON *args)
{
    const char *given = str_arg(args, "query");
    music_query[0] = 0;
    if (given) utf8_append(music_query, sizeof(music_query), given);
    return music_query[strspn(music_query, " ")];
}

static char *music_found(bool late)
{
    track_t t[PLAYER_FOUND];
    char length[16];
    int n = player_found(FIND_PANEL, t);
    if (n == -1 && !late) return NULL;
    if (n < 0) return tool_fail("Chưa tìm được nhạc, kiểm tra kết nối mạng.");
    if (!n) return tool_fail("Không tìm thấy bài nào cho \"%s\".", music_query);
    cJSON *o = cJSON_CreateObject(), *list = cJSON_AddArrayToObject(o, "songs");
    for (int i = 0; i < n; i++) {
        cJSON *s = cJSON_CreateObject();
        cJSON_AddNumberToObject(s, "number", i + 1);
        cJSON_AddStringToObject(s, "title", t[i].title);
        cJSON_AddStringToObject(s, "artist", t[i].artist);
        snprintf(length, sizeof(length), "%d:%02d", t[i].seconds / 60, t[i].seconds % 60);
        if (t[i].seconds) cJSON_AddStringToObject(s, "length", length);
        cJSON_AddItemToArray(list, s);
    }
    return tool_print(o);
}

static char *search_music(const cJSON *args)
{
    if (!music_query_arg(args)) return tool_fail("Cần query: tên bài, ca sĩ hoặc loại nhạc.");
    player_search(FIND_PANEL, music_query);
    panel_music_found();
    return tool_wait(music_found);
}

static char *music_chosen(bool late)
{
    player_t p;
    player_get(&p);
    if (p.error[0]) return tool_fail("%s.", p.error);
    if (!p.on) return tool_fail("Nhạc vừa bị tắt trên màn hình.");
    if (p.track.id[0]) return tool_say("Sẽ phát \"%s\" của %s khi cuộc trò chuyện kết thúc.", p.track.title, p.track.artist);
    return late ? tool_say("Vẫn đang tìm \"%s\". Tìm được thì sẽ phát khi cuộc trò chuyện kết thúc.", music_query) : NULL;
}

static char *play_music(const cJSON *args)
{
    track_t t[PLAYER_FOUND];
    int number = 0;
    arg_t a = int_arg(args, "number", 1, PLAYER_FOUND, &number);
    if (a != ARG_NONE) {
        int n = player_found(FIND_PANEL, t);
        if (n <= 0) return tool_fail("Chưa có kết quả tìm nào. Dùng self.music.search trước, hoặc truyền query.");
        if (a == ARG_BAD || number > n) return tool_fail("number phải từ 1 đến %d.", n);
        player_play(&t[number - 1]);
        panel_music();
        return music_chosen(true);
    }
    if (!music_query_arg(args)) return tool_fail("Cần query (tên bài, ca sĩ hoặc loại nhạc) hoặc number.");
    player_play_query(music_query);
    panel_music();
    return tool_wait(music_chosen);
}

static char *control_music(const cJSON *args)
{
    const char *action = str_arg(args, "action");
    player_t p;
    player_get(&p);
    if (!action) action = "";
    bool resume = !strcmp(action, "resume"), next = !strcmp(action, "next"), previous = !strcmp(action, "previous");
    if (!resume && !next && !previous && strcmp(action, "pause") && strcmp(action, "stop")) return tool_fail("action phải là một trong: pause, resume, next, previous, stop.");
    if (!p.on) return tool_fail("Không có bài nào đang mở. Dùng self.music.play để mở nhạc.");
    if (next || previous) player_skip(next ? 1 : -1);
    else if (!strcmp(action, "stop")) player_stop();
    else player_pause(!resume);
    if (next) return tool_say("Đã chuyển bài.");
    if (previous) return tool_say("Đã lùi bài.");
    return tool_say(resume ? "Nhạc sẽ phát tiếp khi cuộc trò chuyện kết thúc." : !strcmp(action, "stop") ? "Đã tắt nhạc." : "Đã tạm dừng nhạc.");
}

const tool_t TOOL_MUSIC[] = {
    { "self.music.search",
      "Search YouTube Music and show up to 5 songs on this panel, without playing. Use it when the user wants to see or choose songs. "
      "Then call self.music.play with the `number` they pick.",
      NEEDS("query", STR("query", "Title, artist, or a mood.")), search_music },
    { "self.music.play",
      "Play a song on this panel, followed by similar songs. Pass `query` with what the user asked for (title, artist, or a mood) to play the best match, "
      "or `number` to play a result of self.music.search. "
      "Music only starts once this conversation ends, so answer in a few words and also call `handle_exit_intent` in the same turn.",
      OBJECT(STR("query", "For example \\\"Lạc Trôi Sơn Tùng\\\".") "," INT("number", 1, 5)), play_music },
    { "self.music.control", "Pause, resume, skip or stop the music on this panel. `action`: pause, resume, next, previous, stop. Music is silent while you talk.",
      NEEDS("action", "\"action\":{\"type\":\"string\",\"enum\":[\"pause\",\"resume\",\"next\",\"previous\",\"stop\"]}"), control_music },
    { 0 }
};
