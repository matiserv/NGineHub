// SPDX-License-Identifier: MIT
// Standalone LED SDK consumer. No NGine headers, protocol or game directory.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <array>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <filesystem>
#include <string>

#pragma comment(lib, "advapi32.lib")

namespace {
bool check(LSTATUS status, const char* operation) {
    if (status == ERROR_SUCCESS) return true;
    std::fprintf(stderr, "%s failed (Windows error %ld)\n", operation, status);
    return false;
}

// Only this test process sees the volatile tree as HKLM. Never write to the
// real machine provider or reuse a key belonging to another test.
class TestRegistry {
    std::wstring name;
    HKEY root = nullptr;
    bool mapped = false;

public:
    bool prepare(const wchar_t* provider) {
        name = L"Software\\NGineHub-LedTest-" + std::to_wstring(GetCurrentProcessId())
             + L"-" + std::to_wstring(GetTickCount64());
        DWORD disposition = 0;
        HKEY key = nullptr;
        if (!check(RegCreateKeyExW(HKEY_CURRENT_USER, name.c_str(), 0, nullptr,
                                  REG_OPTION_VOLATILE, KEY_ALL_ACCESS, nullptr,
                                  &key, &disposition), "Create private test key")) return false;
        if (disposition != REG_CREATED_NEW_KEY) {
            RegCloseKey(key);
            std::fputs("Private test key already exists\n", stderr);
            return false;
        }
        root = key;
        constexpr auto path =
            L"SOFTWARE\\Classes\\CLSID\\{A6519E67-7632-4375-AFDF-CAA889744403}\\ServerBinary";
        HKEY server = nullptr;
        if (!check(RegCreateKeyExW(root, path, 0, nullptr, REG_OPTION_VOLATILE,
                                  KEY_SET_VALUE, nullptr, &server, nullptr),
                   "Create test ServerBinary")) return false;
        const auto bytes = static_cast<DWORD>((std::wcslen(provider) + 1) * sizeof(wchar_t));
        const auto result = RegSetValueExW(server, nullptr, 0, REG_SZ,
                                           reinterpret_cast<const BYTE*>(provider), bytes);
        RegCloseKey(server);
        if (!check(result, "Write test ServerBinary")) return false;
        mapped = check(RegOverridePredefKey(HKEY_LOCAL_MACHINE, root), "Map test HKLM");
        return mapped;
    }

    bool clear() {
        if (!root) return true;
        const bool restored = !mapped ||
            check(RegOverridePredefKey(HKEY_LOCAL_MACHINE, nullptr), "Restore process HKLM");
        RegCloseKey(root);
        root = nullptr;
        return check(RegDeleteTreeW(HKEY_CURRENT_USER, name.c_str()), "Delete test key")
            && restored;
    }

    ~TestRegistry() { clear(); }
};

template<typename T>
T entry(HMODULE module, const char* name) {
    const auto address = GetProcAddress(module, name);
    if (!address) std::fprintf(stderr, "Missing LED SDK export %s\n", name);
    T function = nullptr;
    static_assert(sizeof(function) == sizeof(address));
    std::memcpy(&function, &address, sizeof(function));
    return function;
}

bool accepted(bool ok, const char* operation) {
    if (!ok) std::fprintf(stderr, "%s returned false\n", operation);
    return ok;
}

bool exercise(HMODULE module, TestRegistry& registry, const wchar_t* provider) {
    const auto init = entry<bool (__cdecl*)()>(module, "LogiLedInit");
    const auto fill = entry<bool (__cdecl*)(int, int, int)>(module, "LogiLedSetLighting");
    const auto bitmap = entry<bool (__cdecl*)(unsigned char*)>(module, "LogiLedSetLightingFromBitmap");
    const auto key = entry<bool (__cdecl*)(int, int, int, int)>(module, "LogiLedSetLightingForKeyWithKeyName");
    const auto zone = entry<bool (__cdecl*)(int, int, int, int, int)>(module, "LogiLedSetLightingForTargetZone");
    const auto shutdown = entry<void (__cdecl*)()>(module, "LogiLedShutdown");
    if (!init || !fill || !bitmap || !key || !zone || !shutdown) return false;
    if (!accepted(init(), "LogiLedInit")) return false;

    std::array<unsigned char, 21 * 6 * 4> pixels{};
    for (size_t i = 0; i < pixels.size(); i += 4) {
        pixels[i] = 30;
        pixels[i + 1] = 20;
        pixels[i + 2] = 10;
        pixels[i + 3] = 255;
    }
    bool ok = GetModuleHandleW(provider) != nullptr;
    if (!ok) std::fputs("The requested LED provider was not loaded\n", stderr);
    ok = ok && accepted(fill(100, 0, 0), "LogiLedSetLighting")
        && accepted(bitmap(pixels.data()), "LogiLedSetLightingFromBitmap")
        && accepted(key(0x1e, 0, 100, 0), "LogiLedSetLightingForKeyWithKeyName")
        && accepted(zone(3, 1, 0, 0, 100), "LogiLedSetLightingForTargetZone");
    // Discard the registry fixture even if the parent aborts during inspection.
    if (registry.clear() && ok) {
        std::puts("ready");
        std::fflush(stdout);
        std::getchar();
    } else {
        ok = false;
    }
    shutdown();
    return ok;
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    if ((argc != 2 && argc != 3) || !std::filesystem::path(argv[1]).is_absolute()
        || (argc == 3 && !std::filesystem::path(argv[2]).is_absolute())) {
        std::fputs("Usage: client.exe <absolute-provider-path> [absolute-wrapper-path]\n", stderr);
        return 2;
    }
    TestRegistry registry;
    if (argc == 3 && !registry.prepare(argv[1])) return 1;
    const auto module = LoadLibraryExW(argv[argc - 1], nullptr,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!module) {
        std::fprintf(stderr, "LoadLibraryExW failed (Windows error %lu)\n", GetLastError());
        return 1;
    }
    const bool ok = exercise(module, registry, argv[1]);
    FreeLibrary(module);
    return ok ? 0 : 1;
}
