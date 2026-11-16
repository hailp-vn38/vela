#pragma once
#include <string>
class Settings {
public:
    Settings(const std::string&, bool = false) {}
    std::string GetString(const std::string&, const std::string& d = "") { return d; }
    void SetString(const std::string&, const std::string&) {}
    bool GetBool(const std::string&, bool d = false) { return d; }
    int32_t GetInt(const std::string&, int32_t d = 0) { return d; }
};
