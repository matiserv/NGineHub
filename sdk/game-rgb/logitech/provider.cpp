// SPDX-License-Identifier: MIT
// NGine LED provider for the Windows Logitech LED SDK 9.00 C interface.
// A single local client per process. All rendering and timing are in NGine.
// No hooks, background threads, SDK binaries or installation code in this DLL.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <initializer_list>

namespace {
constexpr unsigned maxData = 5120;
constexpr unsigned effect = 0x4e470000; // NGine extension to the LED protocol
static_assert(sizeof(int) == 4 && sizeof(bool) == 1);

SRWLOCK lock = SRWLOCK_INIT;
struct Guard {
    Guard() { AcquireSRWLockExclusive(&lock); }
    ~Guard() { ReleaseSRWLockExclusive(&lock); }
};

struct Channel {
    HANDLE pipe = INVALID_HANDLE_VALUE;
    bool initialized = false;
    int target = 7;
    ULONGLONG retry = 0;
    wchar_t title[129]{};

    void close() {
        if (pipe != INVALID_HANDLE_VALUE) CloseHandle(pipe);
        pipe = INVALID_HANDLE_VALUE;
    }
    ~Channel() { close(); }

    bool write(unsigned cmd, const void* data = nullptr, unsigned size = 0) {
        struct { DWORD bytes, op; unsigned char data[maxData]; } packet;
        if (size > maxData || (size && !data)) return false;
        packet.bytes = 8 + size;
        packet.op = cmd;
        if (size) std::memcpy(packet.data, data, size);
        DWORD written = 0;
        // A message-mode pipe in NOWAIT mode accepts a whole packet or none.
        // Never block a game's render thread waiting for the server to drain.
        if (WriteFile(pipe, &packet, packet.bytes, &written, nullptr))
            return written == packet.bytes;
        close();
        return false;
    }

    bool connect() {
        if (pipe != INVALID_HANDLE_VALUE) return true;
        const auto now = GetTickCount64();
        if (now < retry) return false;
        retry = now + 250;
        DWORD session;
        if (!ProcessIdToSessionId(GetCurrentProcessId(), &session)) return false;
        wchar_t name[64];
        swprintf_s(name, L"\\\\.\\pipe\\LGS_LED_SDK-%08lx", session);
        pipe = CreateFileW(name, GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                           SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS, nullptr);
        if (pipe == INVALID_HANDLE_VALUE) return false;
        DWORD mode = PIPE_NOWAIT;
        if (!SetNamedPipeHandleState(pipe, &mode, nullptr, nullptr) ||
            !write(0x801, title, static_cast<unsigned>((std::wcslen(title) + 1) * sizeof(wchar_t))) ||
            (target != 7 && !write(0x803, &target, sizeof(target)))) {
            close();
            return false;
        }
        retry = 0;
        return true;
    }
} client;

bool init(const char* label) {
    Guard guard;
    if (client.initialized && client.pipe != INVALID_HANDLE_VALUE) return true;
    client.retry = 0;
    client.target = 7;
    client.title[0] = 0;
    if (label && *label) {
        const auto len = strnlen_s(label, 129);
        if (len <= 128) {
            const int n = MultiByteToWideChar(CP_ACP, 0, label, static_cast<int>(len),
                                              client.title, 128);
            client.title[n] = 0;
        }
    }
    // The listener identifies the caller from the pipe even for an empty title.
    client.initialized = client.connect();
    return client.initialized;
}

bool sendBytes(unsigned cmd, const void* data, unsigned size) {
    Guard guard;
    if (!client.initialized || !client.connect()) return false;
    if (!client.write(cmd, data, size)) return false;
    if (cmd == 0x803) client.target = *static_cast<const int*>(data);
    return true;
}
bool send(unsigned cmd, std::initializer_list<int> args = {}) {
    return sendBytes(cmd, args.begin(), static_cast<unsigned>(args.size() * sizeof(int)));
}
bool rgb(int r, int g, int b) {
    return static_cast<unsigned>(r) <= 100 && static_cast<unsigned>(g) <= 100 &&
           static_cast<unsigned>(b) <= 100;
}
} // namespace

// Both the static import library and the game-supplied DLL resolve these names.
#define LED extern "C" __declspec(dllexport) bool __cdecl
LED LogiLedInit() { return init(nullptr); }
LED LogiLedInitWithName(const char* name) { return init(name); }
extern "C" __declspec(dllexport) void __cdecl LogiLedShutdown() {
    Guard guard;
    client.close();
    client.initialized = false;
}
LED LogiLedGetSdkVersion(int* major, int* minor, int* build) {
    if (!major || !minor || !build) return false;
    *major = 9;
    *minor = 0;
    *build = 0;
    return true;
}
LED LogiLedSetTargetDevice(int mask) {
    return (mask & ~7) == 0 && send(0x803, {mask});
}
LED LogiLedSaveCurrentLighting() { return send(0x804); }
LED LogiLedRestoreLighting() { return send(0x805); }
LED LogiLedSetLighting(int r, int g, int b) {
    return rgb(r,g,b) && send(0x802, {r,g,b});
}
LED LogiLedSetLightingFromBitmap(unsigned char* bitmap) {
    return bitmap && sendBytes(0x810, bitmap, 21 * 6 * 4);
}
LED LogiLedExcludeKeysFromBitmap(int* keys, int count) {
    return count >= 0 && count <= static_cast<int>(maxData / sizeof(int)) &&
           sendBytes(0x813, keys, static_cast<unsigned>(count) * 4);
}
LED LogiLedSetLightingForKeyWithScanCode(int k, int r, int g, int b) {
    return rgb(r,g,b) && send(0x806, {k,r,g,b});
}
LED LogiLedSetLightingForKeyWithHidCode(int k, int r, int g, int b) {
    return rgb(r,g,b) && send(0x807, {k,r,g,b});
}
LED LogiLedSetLightingForKeyWithQuartzCode(int k, int r, int g, int b) {
    return rgb(r,g,b) && send(0x808, {k,r,g,b});
}
LED LogiLedSetLightingForKeyWithKeyName(int k, int r, int g, int b) {
    return rgb(r,g,b) && send(0x809, {k,r,g,b});
}
LED LogiLedSaveLightingForKey(int key) { return send(0x811, {key}); }
LED LogiLedRestoreLightingForKey(int key) { return send(0x812, {key}); }
LED LogiLedSetLightingForTargetZone(int device, int zone, int r, int g, int b) {
    const int count = device == 0 ? 5 : device == 3 || device == 8 ? 2 :
                      device == 4 ? 1 : device == 14 ? 4 : 0;
    return zone >= 0 && zone < count && rgb(r,g,b) && send(0x820, {device,zone,r,g,b});
}

LED LogiLedFlashLighting(int r, int g, int b, int duration, int interval) {
    return rgb(r,g,b) && duration >= 0 && interval > 0 &&
           send(effect+1, {r,g,b,duration,interval});
}
LED LogiLedPulseLighting(int r, int g, int b, int duration, int interval) {
    return rgb(r,g,b) && duration >= 0 && interval > 0 &&
           send(effect+2, {r,g,b,duration,interval});
}
LED LogiLedStopEffects() { return send(effect+3); }
LED LogiLedFlashSingleKey(int key, int r, int g, int b, int duration, int interval) {
    return rgb(r,g,b) && duration >= 0 && interval > 0 &&
           send(effect+4, {key,r,g,b,duration,interval});
}
LED LogiLedPulseSingleKey(int key, int r, int g, int b, int toR, int toG, int toB,
                          int duration, bool repeat) {
    return rgb(r,g,b) && rgb(toR,toG,toB) && duration > 0 &&
           send(effect+5, {key,r,g,b,toR,toG,toB,duration,repeat});
}
LED LogiLedStopEffectsOnKey(int key) { return send(effect+6, {key}); }

// No vendor configuration UI. Leave all caller-supplied defaults untouched.
LED LogiLedGetConfigOptionNumber(const wchar_t*, double*) { return false; }
LED LogiLedGetConfigOptionBool(const wchar_t*, bool*) { return false; }
LED LogiLedGetConfigOptionColor(const wchar_t*, int*, int*, int*) { return false; }
LED LogiLedGetConfigOptionRect(const wchar_t*, int*, int*, int*, int*) { return false; }
LED LogiLedGetConfigOptionString(const wchar_t*, wchar_t*, int) { return false; }
LED LogiLedGetConfigOptionKeyInput(const wchar_t*, wchar_t*, int) { return false; }
LED LogiLedGetConfigOptionSelect(const wchar_t*, wchar_t*, int*, const wchar_t*, int) {
    return false;
}
LED LogiLedGetConfigOptionRange(const wchar_t*, int*, int, int) { return false; }
LED LogiLedSetConfigOptionLabel(const wchar_t*, wchar_t*) { return false; }
