#include "weather.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static wx_t w;

static void parse(void)
{
    static char s[16384];
    static const char *const HOURLY[] = { "temperature_2m", "apparent_temperature", "relative_humidity_2m", "wind_speed_10m", "precipitation_probability", "weather_code" };
    static const char *const VALUE[] = { "-1.6", "17.5", "81", "5.8", "10", "51" };
    int n = sprintf(s, "{\"utc_offset_seconds\":25200,\"hourly\":{\"time\":[1797872400]");
    for (int k = 0; k < 6; k++) {
        n += sprintf(s + n, ",\"%s\":[", HOURLY[k]);
        for (int i = 0; i < 48; i++) n += sprintf(s + n, "%s%s", i ? "," : "", i == 40 && !k ? "null" : VALUE[k]);
        n += sprintf(s + n, "]");
    }
    int daily = n;
    sprintf(s + n, "},\"daily\":{\"temperature_2m_max\":[19.3,20],\"temperature_2m_min\":[10.7,15],\"weather_code\":[95,3],\"precipitation_probability_max\":[80,null],\"sunrise\":[1797895776,1797982206],\"sunset\":[1797934853,1798021284]}}");
    CHECK(!weather_parse(s, &w) && w.hours == 40 && w.days == 2 && w.offset == 25200 && w.start == 1797872400);
    CHECK(w.hour[0].temp == -2 && w.hour[0].feels == 18 && w.hour[0].humidity == 81 && w.hour[0].wind == 6);
    CHECK(w.hour[0].kind == WX_CLOUDY);       /* mã mưa phùn nhưng xác suất chỉ 10 % */
    CHECK(w.day[0].kind == WX_STORM && w.day[0].high == 19 && w.day[0].low == 11 && w.day[1].kind == WX_CLOUDY && w.day[1].sunset == 1798021284);
    CHECK(weather_hour(&w, 1797872400) == 0 && weather_hour(&w, 1797872400 + 16 * 3600 + 3599) == 16);
    CHECK(weather_hour(&w, 1797872400 + 17 * 3600) == -1 && weather_hour(&w, 0) == -1);
    sprintf(s + daily, "}}");
    CHECK(weather_parse(s, &w));
    const char *bad[] = { "", "<html>", "[]", "{}", "{\"error\":true,\"reason\":\"x\"}", "{\"utc_offset_seconds\":0,\"hourly\":{\"time\":[1],\"temperature_2m\":[1]}}" };
    for (unsigned i = 0; i < sizeof(bad) / sizeof(*bad); i++) CHECK(weather_parse(bad[i], &w));
}

static void rain(const char *hours, int from, const char *want)      /* '.' tạnh, 'm' mưa nhỏ, 'M' mưa to, 'd' dông */
{
    char got[96];
    memset(&w, 0, sizeof(w));
    for (int i = 0; i < 48; i++) w.hour[i].kind = WX_CLOUDY;
    for (int i = 0; hours[i]; i++) w.hour[from + i].kind = hours[i] == 'm' ? WX_DRIZZLE : hours[i] == 'M' ? WX_HEAVY : hours[i] == 'd' ? WX_STORM : WX_CLOUDY;
    weather_summary(&w, from, false, got, sizeof(got));
    if (strcmp(got, want)) { printf("FAIL %s từ %d: \"%s\", cần \"%s\"\n", hours, from, got, want); fails++; }
}

static void summary(void)
{
    rain("", 9, "Nhiều mây. 24 giờ tới không mưa");
    rain("......mmm", 9, "Nhiều mây. Mưa từ 15:00 đến 18:00");
    rain("......m..m...m", 9, "Nhiều mây. Mưa từ 15:00 đến 19:00");
    rain("mmm", 22, "Mưa nhỏ đến 01:00");
    rain("M", 9, "Mưa to đến 10:00");
    rain("ddd", 9, "Có dông. Mưa đến 12:00");
    rain("mmmmmmmmmmmmmmmmmmmmmmmm", 9, "Mưa nhỏ suốt 24 giờ tới");
    rain(".......................mm", 9, "Nhiều mây. Mưa từ 08:00");
    CHECK(!strcmp(weather_name(WX_CLEAR, true), "Trời quang") && !strcmp(weather_name(WX_CLEAR, false), "Trời nắng"));
}

static void places(void)
{
    place_t p[WX_FOUND];
    CHECK(places_parse("{\"results\":[{\"name\":\"Huế\",\"latitude\":16.46,\"longitude\":107.6,\"admin1\":\"Thừa Thiên Huế\",\"country\":\"Việt Nam\"},{\"name\":\"X\"},{\"name\":\"Y\",\"latitude\":1,\"longitude\":2}]}", p) == 2);
    CHECK(!strcmp(p[0].name, "Huế") && !strcmp(p[0].area, "Thừa Thiên Huế, Việt Nam") && p[0].lat > 16.4 && !strcmp(p[1].name, "Y") && !p[1].area[0]);
    CHECK(places_parse("{\"generationtime_ms\":0.1}", p) == 0);
    CHECK(places_parse("<html>", p) == -1);
}

int main(void)
{
    parse();
    summary();
    places();
    printf("weather: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
