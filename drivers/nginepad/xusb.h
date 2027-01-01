// SPDX-License-Identifier: MPL-2.0
// Single-pad XUSB wire codec. See docs/nginepad-protocol.md for the layouts.
#pragma once

#include <stddef.h>
#include <stdint.h>
#include <string.h>

namespace nginepad {

inline constexpr uint32_t get_information   = 0x80006000;
inline constexpr uint32_t get_capabilities  = 0x8000e004;
inline constexpr uint32_t get_led_state     = 0x8000e008;
inline constexpr uint32_t get_gamepad_state = 0x8000e00c;
inline constexpr uint32_t set_gamepad_state = 0x8000a010;
inline constexpr uint32_t get_battery_info  = 0x8000e018;
inline constexpr uint32_t wait_for_input    = 0x8000e3ac;

// Local software identity only. No physical USB vendor allocation.
inline constexpr uint16_t vendor_id = 0;
inline constexpr uint16_t product_id = 0x4e47;
inline constexpr uint16_t revision = 0x0100;
inline constexpr size_t state_size = 29;
inline constexpr size_t legacy_state_size = 20;

struct State {
    uint32_t packet = 0;
    int16_t lx = 0, ly = 0, rx = 0, ry = 0;
    uint8_t lt = 0, rt = 0, led = 0;
};

enum class Status { ok, unsupported, invalid, too_small };

struct Result {
    Status status;
    size_t bytes;
};

namespace wire {

inline constexpr uint16_t version = 0x0103;

inline void write16(uint8_t* dst, uint16_t value) noexcept {
    dst[0] = static_cast<uint8_t>(value);
    dst[1] = static_cast<uint8_t>(value >> 8);
}

inline void write32(uint8_t* dst, uint32_t value) noexcept {
    write16(dst, static_cast<uint16_t>(value));
    write16(dst + 2, static_cast<uint16_t>(value >> 16));
}

inline void axes(uint8_t* dst, const State& state) noexcept {
    dst[0] = state.lt;
    dst[1] = state.rt;
    write16(dst + 2, static_cast<uint16_t>(state.lx));
    write16(dst + 4, static_cast<uint16_t>(state.ly));
    write16(dst + 6, static_cast<uint16_t>(state.rx));
    write16(dst + 8, static_cast<uint16_t>(state.ry));
}

// One software device per pad. The local index is independent of XInput's
// player number. The fourth byte of a battery request selects the accessory.
inline bool selector(const uint8_t* src, size_t size, size_t expected = 3) noexcept {
    return size == expected && src[0] >= 1 && src[0] <= 4 && src[1] == 1 && src[2] == 0;
}

inline bool input_selector(uint32_t ioctl, const uint8_t* src, size_t size) noexcept {
    return (ioctl == wait_for_input && size == 0) || (src && selector(src, size));
}

} // namespace wire

// The caller synchronizes State and owns the pending request queue. Dispatch
// wait_for_input only when ready to complete the request with a fresh sample.
// METHOD_BUFFERED may alias input and output, even at unaligned addresses.
inline Result dispatch(uint32_t ioctl, const void* input, size_t in_size,
                       void* output, size_t out_size, State& state) noexcept {
    constexpr Result invalid{Status::invalid, 0};
    if (in_size != 0 && !input) return invalid;
    const auto* src = static_cast<const uint8_t*>(input);
    uint8_t reply[36]{};
    size_t bytes = 0;

    switch (ioctl) {
    case get_information:
        if (in_size != 0) return invalid;
        bytes = 12;
        wire::write16(reply, wire::version);
        reply[2] = 1; // One local slot.
        wire::write16(reply + 8, vendor_id);
        wire::write16(reply + 10, product_id);
        break;

    case get_gamepad_state:
    case wait_for_input:
        if (ioctl == get_gamepad_state && in_size == 1 && src[0] == 0) {
            bytes = legacy_state_size;
            reply[0] = 1;
            reply[2] = 0xff; // No audio endpoint.
            wire::write32(reply + 3, state.packet);
            wire::axes(reply + 10, state);
        } else {
            if (!wire::input_selector(ioctl, src, in_size)) return invalid;
            bytes = state_size;
            wire::write16(reply, wire::version);
            reply[2] = 1; // Connected.
            reply[4] = 0xff;
            wire::write32(reply + 5, state.packet);
            reply[10] = 20; // Embedded report length including its two-byte header.
            wire::axes(reply + 13, state);
        }
        break;

    case get_capabilities: {
        if (!wire::selector(src, in_size)) return invalid;
        const bool extended = src[0] >= 2;
        bytes = extended ? 36 : 24;
        wire::write16(reply, extended ? 0x0102 : 0x0101);
        reply[2] = 1; // XINPUT_DEVTYPE_GAMEPAD
        reply[3] = 1; // XINPUT_DEVSUBTYPE_GAMEPAD
        if (extended) {
            wire::write16(reply + 6, vendor_id);
            wire::write16(reply + 8, product_id);
            wire::write16(reply + 10, revision);
        }
        // Full trigger and thumbstick resolution. Button and motor masks stay zero.
        memset(reply + (extended ? 18 : 6), 0xff, 10);
        break;
    }

    case get_led_state:
        if (!wire::selector(src, in_size)) return invalid;
        bytes = 3;
        wire::write16(reply, 0x0101);
        reply[2] = state.led;
        break;

    case set_gamepad_state:
        // Index, player indicator, left/right motor speed, update flags.
        if (in_size != 5 || src[0] != 0 || src[4] == 0 || src[4] > 3) return invalid;
        if ((src[4] & 1) != 0) {
            if (src[1] > 0x0e) return invalid;
            state.led = src[1];
        }
        // Acknowledge motor commands without advertising or driving any motors.
        return {Status::ok, 0};

    case get_battery_info:
        if (!wire::selector(src, in_size, 4) || src[3] > 1) return invalid;
        bytes = 4;
        wire::write16(reply, 0x0102);
        if (src[3] == 0) {
            reply[2] = 1; // Wired controller.
            reply[3] = 3; // Full. The absent headset reports disconnected/empty.
        }
        break;

    default:
        return {Status::unsupported, 0};
    }

    if (out_size < bytes) return {Status::too_small, 0};
    if (!output) return invalid;
    memcpy(output, reply, bytes);
    return {Status::ok, bytes};
}

} // namespace nginepad
