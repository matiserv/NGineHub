// SPDX-License-Identifier: MPL-2.0
#pragma once
#include "xusb.h"

namespace nginepad {
// Private control interface. METHOD_BUFFERED, FILE_WRITE_ACCESS.
// Neither opcode can carry a button, pointer, request address or device path.
inline constexpr uint32_t claim = 0x8011a000, submit = 0x8011a004;
inline constexpr uint32_t timeout_ms = 600;

inline uint16_t u16le(const uint8_t* src) noexcept {
    return static_cast<uint16_t>(src[0] | (src[1] << 8));
}

struct Port {
    State state;
    void* owner;
    uint64_t last;

    bool take(void* file, const uint8_t* data, size_t count) noexcept {
        if (owner || !file || !data || count != 8 || memcmp(data, "NGP1", 4)) return false;
        const auto token = u16le(data + 4) | (uint32_t(u16le(data + 6)) << 16);
        if (!token) return false;
        state = {};
        state.packet = token;
        owner = file;
        return true;
    }

    bool release(void* file) noexcept {
        if (!owner || file != owner) return false;
        state = {};
        owner = nullptr;
        return true;
    }

    bool update(void* file, const uint8_t* data, size_t count, uint64_t now) noexcept {
        if (!owner || file != owner || !data || count != 10) return false;
        state.lx = static_cast<int16_t>(u16le(data));
        state.ly = static_cast<int16_t>(u16le(data + 2));
        state.rx = static_cast<int16_t>(u16le(data + 4));
        state.ry = static_cast<int16_t>(u16le(data + 6));
        state.lt = data[8];
        state.rt = data[9];
        ++state.packet;
        last = now;
        return true;
    }

    bool moving() const noexcept {
        return state.lx || state.ly || state.rx || state.ry || state.lt || state.rt;
    }
    uint32_t remaining(uint64_t now) const noexcept {
        const auto elapsed = now - last;
        if (!moving() || elapsed >= timeout_ms) return 0;
        return timeout_ms - static_cast<uint32_t>(elapsed);
    }
    bool expire(uint64_t now) noexcept {
        constexpr uint8_t zero[10]{};
        return moving() && !remaining(now) && update(owner, zero, sizeof zero, now);
    }
};
} // namespace nginepad
