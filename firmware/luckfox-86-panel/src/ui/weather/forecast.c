#include "forecast.h"
#include "lang.h"

#define TOO_OLD (24 * 3600)

static wx_t wx;
static int hour = -1, age = -1;
static uint32_t version, seen;
static bool demo;

const wx_t *forecast_get(int *now) { *now = hour; return hour < 0 ? NULL : &wx; }
uint32_t forecast_version(void) { return version; }
int forecast_age(void) { return age; }

bool forecast_place(char *name, size_t cap)
{
    if (weather_place(name, cap) || !demo) return name[0];
    lv_strlcpy(name, "Hà Nội", cap);
    return true;
}

sky_t forecast_sky(wx_kind_t k) { return k >= WX_DRIZZLE ? SKY_RAIN : k >= WX_CLOUDY ? SKY_CLOUDY : SKY_CLEAR; }

const char *forecast_icon(wx_kind_t k, bool night)
{
    static const char *const ICON[] = { "weather-sunny", "weather-partly-cloudy", "weather-cloudy", "weather-fog", "weather-snowy",
                                        "weather-rainy", "weather-pouring", "weather-lightning-rainy" };
    if (night && k == WX_CLEAR) return "weather-night";
    return night && k == WX_PARTLY ? "weather-night-partly-cloudy" : ICON[k];
}

bool forecast_night(const wx_t *w, int h)
{
    time_t t = w->start + h * 3600;
    return t < w->day[h / 24].sunrise || t > w->day[h / 24].sunset;
}

static void tick(lv_timer_t *t)
{
    (void)t;
    static lang_t said;                       /* chữ trong home_data theo ngôn ngữ này */
    uint32_t v = weather_version();
    if (!demo) {
        if (v != seen || age >= 0) weather_get(&wx, &age);
    }
    int now = age < 0 || age > TOO_OLD ? -1 : weather_hour(&wx, time(NULL));
    if (v == seen && now == hour && said == lang_get()) return;
    seen = v;
    said = lang_get();
    hour = now;
    version++;
    home_data.weather.on = now >= 0;
    if (now < 0) return;
    const wx_hour_t *h = &wx.hour[now];
    home_data.weather.temp = h->temp;
    home_data.weather.sky = forecast_sky(h->kind);
    lv_strlcpy(home_data.weather.text, weather_name(h->kind, forecast_night(&wx, now)), sizeof(home_data.weather.text));
}

void forecast_update(void) { tick(NULL); }

/* Hôm nay và bảy ngày sau: nóng nhất lúc 15 giờ, bây giờ đúng temp độ; mưa thì rơi trong năm giờ tới và mỗi hai ngày */
void forecast_demo(int temp, sky_t sky)
{
    static const int SWING[24] = { -4, -4, -5, -5, -5, -5, -4, -3, -1, 1, 2, 3, 4, 4, 5, 5, 4, 3, 1, 0, -1, -2, -3, -3 };
    wx_kind_t kind = sky == SKY_CLEAR ? WX_CLEAR : WX_CLOUDY;
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    demo = true;
    age = 0;
    wx.offset = (int)tm.tm_gmtoff;
    wx.start = t - (tm.tm_hour * 60 + tm.tm_min) * 60 - tm.tm_sec;
    wx.hours = WX_HOURS;
    wx.days = WX_DAYS;
    for (int i = 0; i < WX_HOURS; i++) {
        bool rain = sky == SKY_RAIN && (i - tm.tm_hour + 48) % 48 < 5;
        int v = temp + SWING[i % 24] - SWING[tm.tm_hour];
        wx.hour[i] = (wx_hour_t){ .temp = v, .feels = v + 1, .humidity = rain ? 88 : 70, .wind = 8, .chance = rain ? 80 : 10, .kind = rain ? WX_DRIZZLE : kind };
    }
    for (int d = 0; d < WX_DAYS; d++) {
        time_t day = wx.start + d * 86400;
        wx.day[d] = (wx_day_t){ .high = temp + 5 - SWING[tm.tm_hour], .low = temp - 5 - SWING[tm.tm_hour], .kind = sky == SKY_RAIN && d % 2 == 0 ? WX_DRIZZLE : kind,
                                .sunrise = day + 6 * 3600 + 1800, .sunset = day + 17 * 3600 + 1200 };
    }
    hour = -1;
    tick(NULL);
}

void forecast_init(void)
{
    tick(NULL);
    lv_timer_create(tick, 1000, NULL);
}
