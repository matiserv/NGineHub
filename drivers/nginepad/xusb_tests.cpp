// SPDX-License-Identifier: MPL-2.0
// Standalone C++17 contract tests. No WDK, device, or driver installation.
#include "control.h"

#include <stdio.h>
#include <stdlib.h>

namespace {
using namespace nginepad;

void check(bool passed, const char* expression, int line) {
    if (!passed) {
        fprintf(stderr, "xusb_tests.cpp(%d) %s failed\n", line, expression);
        abort();
    }
}
#define CHECK(expression) check((expression), #expression, __LINE__)

constexpr uint8_t query[]{1, 1, 0};
constexpr uint8_t extended[]{2, 1, 0};
constexpr uint8_t legacy[]{0};
constexpr uint8_t pad[]{2, 1, 0, 0};
constexpr uint8_t headset[]{2, 1, 0, 1};
constexpr State sample{0x89abcdef, -32768, 32767, -2, 0x1234, 0x96, 0xff, 5};

bool equal(const State& a, const State& b) {
    return a.packet == b.packet && a.lx == b.lx && a.ly == b.ly &&
           a.rx == b.rx && a.ry == b.ry && a.lt == b.lt && a.rt == b.rt &&
           a.led == b.led;
}

// For each GET, try undersized, exact, and oversized output. Exercise the
// shared input/output buffer used by METHOD_BUFFERED with one-byte guards.
template<size_t N>
void verify(uint32_t code, const uint8_t* input, size_t count,
            const uint8_t (&expected)[N], const State& before = sample) {
    State state = before;
    for (size_t capacity = 0; capacity <= N + 1; ++capacity) {
        uint8_t shared[N + 3];
        memset(shared, 0xa5, sizeof(shared));
        if (count) memcpy(shared + 1, input, count);
        uint8_t wanted[sizeof(shared)];
        memcpy(wanted, shared, sizeof(shared));
        const auto result = dispatch(code, count ? shared + 1 : nullptr, count,
                                     shared + 1, capacity, state);
        if (capacity < N) {
            CHECK(result.status == Status::too_small && result.bytes == 0);
        } else {
            memcpy(wanted + 1, expected, N);
            CHECK(result.status == Status::ok && result.bytes == N);
        }
        CHECK(memcmp(shared, wanted, sizeof(shared)) == 0);
        CHECK(equal(state, before));
    }
    const auto no_output = dispatch(code, input, count, nullptr, N, state);
    CHECK(no_output.status == Status::invalid && no_output.bytes == 0);
    CHECK(equal(state, before));
}

void reports() {
    constexpr uint8_t modern[]{
        3, 1, 1, 0, 0xff, 0xef, 0xcd, 0xab, 0x89, 0, 20, 0, 0,
        0x96, 0xff, 0, 0x80, 0xff, 0x7f, 0xfe, 0xff, 0x34, 0x12,
        0, 0, 0, 0, 0, 0
    };
    constexpr uint8_t old[]{
        1, 0, 0xff, 0xef, 0xcd, 0xab, 0x89, 0, 0, 0,
        0x96, 0xff, 0, 0x80, 0xff, 0x7f, 0xfe, 0xff, 0x34, 0x12
    };
    static_assert(sizeof(modern) == state_size && sizeof(old) == legacy_state_size);
    verify(0x8000e00c, query, sizeof(query), modern);
    verify(0x8000e00c, legacy, sizeof(legacy), old);
    verify(0x8000e3ac, nullptr, 0, modern);
    verify(0x8000e3ac, query, sizeof(query), modern);

    constexpr uint8_t neutral[29]{3, 1, 1, 0, 0xff, 0, 0, 0, 0, 0, 20};
    verify(get_gamepad_state, query, sizeof(query), neutral, {});
    constexpr uint8_t maximum_packet[29]{
        3, 1, 1, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 20
    };
    verify(wait_for_input, nullptr, 0, maximum_packet, State{0xffffffff});
}

void discovery() {
    constexpr uint8_t info[]{3, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0x47, 0x4e};
    constexpr uint8_t caps[24]{
        1, 1, 1, 1, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255
    };
    constexpr uint8_t caps_ex[36]{
        2, 1, 1, 1, 0, 0, 0, 0, 0x47, 0x4e, 0, 1, 0, 0, 0, 0, 0, 0,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 255
    };
    constexpr uint8_t wired[]{2, 1, 1, 3};
    constexpr uint8_t disconnected[]{2, 1, 0, 0};
    verify(0x80006000, nullptr, 0, info);
    verify(0x8000e004, query, sizeof(query), caps);
    verify(0x8000e004, extended, sizeof(extended), caps_ex);
    verify(0x8000e018, pad, sizeof(pad), wired);
    verify(0x8000e018, headset, sizeof(headset), disconnected);
}

void indicators() {
    State state = sample;
    auto apply = [&](uint8_t mode, uint8_t flags, uint8_t expected) {
        const uint8_t command[]{0, mode, 0x8c, 0x7a, flags};
        const auto result = dispatch(0x8000a010, command, sizeof(command), nullptr, 0, state);
        CHECK(result.status == Status::ok && result.bytes == 0);
        State wanted = sample;
        wanted.led = expected;
        CHECK(equal(state, wanted));
        const uint8_t led[]{1, 1, expected};
        verify(0x8000e008, query, sizeof(query), led, state);
    };
    apply(8, 1, 8);
    apply(0xff, 2, 8); // Ignore the LED byte on a motor-only request.
    apply(14, 3, 14);
    apply(0, 1, 0);
}

void malformed() {
    auto reject = [](uint32_t code, const uint8_t* input, size_t size,
                     Status error = Status::invalid) {
        State state = sample;
        uint8_t output[64];
        memset(output, 0x5a, sizeof(output));
        const auto result = dispatch(code, input, size, output, sizeof(output), state);
        CHECK(result.status == error && result.bytes == 0);
        CHECK(equal(state, sample));
        for (auto byte : output) CHECK(byte == 0x5a);
    };
    const uint8_t wrong_slot[]{1, 1, 1, 0};
    const uint8_t bad_version[]{1, 2, 0, 0};
    const uint8_t unknown_type[]{2, 1, 0, 2};
    const uint32_t queries[]{get_gamepad_state, get_capabilities, get_led_state,
                             wait_for_input, get_battery_info};
    for (const auto code : queries) {
        const size_t size = code == get_battery_info ? 4 : 3;
        reject(code, wrong_slot, size);
        reject(code, bad_version, size);
        reject(code, nullptr, size);
        reject(code, pad, size - 1);
        if (code != wait_for_input) reject(code, nullptr, 0);
    }
    reject(0xffffffff, nullptr, 0, Status::unsupported);
    reject(get_information, legacy, sizeof(legacy));
    reject(get_gamepad_state, wrong_slot, 1);
    reject(get_battery_info, unknown_type, sizeof(unknown_type));
    const uint8_t invalid_sets[][5]{
        {1, 6, 0, 0, 1}, {0, 15, 0, 0, 1}, {0, 6, 0, 0, 0}, {0, 6, 0, 0, 5}
    };
    for (const auto& command : invalid_sets)
        reject(set_gamepad_state, command, sizeof(command));
    reject(set_gamepad_state, nullptr, 5);
    reject(set_gamepad_state, pad, sizeof(pad));
}

void port_lifetime() {
    Port port{};
    Port other{};
    int file_a = 0, file_b = 0;
    constexpr uint8_t claim_a[]{'N', 'G', 'P', '1', 0xee, 0xcd, 0xab, 0x89};
    constexpr uint8_t claim_b[]{'N', 'G', 'P', '1', 0xff, 0xff, 0xff, 0xff};
    constexpr uint8_t zero_token[]{'N', 'G', 'P', '1', 0, 0, 0, 0};
    constexpr uint8_t wrong_magic[]{'N', 'G', 'P', '2', 1, 0, 0, 0};
    constexpr uint8_t movement[]{0, 0x80, 0xff, 0x7f, 0xfe, 0xff, 0x34, 0x12, 0x96, 0xff};
    constexpr uint8_t idle[10]{};
    CHECK(!port.update(&file_a, movement, sizeof(movement), 0));
    CHECK(!port.take(nullptr, claim_a, sizeof(claim_a)));
    CHECK(!port.take(&file_a, nullptr, sizeof(claim_a)));
    CHECK(!port.take(&file_a, claim_a, sizeof(claim_a) - 1));
    CHECK(!port.take(&file_a, wrong_magic, sizeof(wrong_magic)));
    CHECK(!port.take(&file_a, zero_token, sizeof(zero_token)));
    CHECK(!port.owner && equal(port.state, {}));

    CHECK(port.take(&file_a, claim_a, sizeof(claim_a)));
    CHECK(!port.take(&file_b, claim_b, sizeof(claim_b)));
    CHECK(!port.release(&file_b));
    CHECK(!port.update(&file_b, movement, sizeof(movement), 500));
    CHECK(!port.update(&file_a, nullptr, sizeof(movement), 500));
    CHECK(!port.update(&file_a, movement, sizeof(movement) - 1, 500));
    CHECK(port.owner == &file_a && equal(port.state, State{0x89abcdee}));
    CHECK(!port.moving() && !port.expire(1000));

    // Two simultaneous ports keep distinct packets. Verify the claim token
    // through the XUSB response before sending the first sample.
    CHECK(other.take(&file_b, claim_b, sizeof(claim_b)));
    constexpr uint8_t claimed[29]{
        3, 1, 1, 0, 0xff, 0xee, 0xcd, 0xab, 0x89, 0, 20
    };
    verify(get_gamepad_state, query, sizeof(query), claimed, port.state);
    CHECK(other.update(&file_b, idle, sizeof(idle), 1000));
    CHECK(other.state.packet == 0 && !other.moving());

    const uint8_t led[]{0, 5, 0, 0, 1};
    CHECK(dispatch(set_gamepad_state, led, sizeof(led), nullptr, 0, port.state).status == Status::ok);
    CHECK(port.update(&file_a, movement, sizeof(movement), 1000));
    CHECK(port.moving() && equal(port.state, sample));
    CHECK(port.remaining(1000 + timeout_ms - 1) == 1);
    CHECK(!port.expire(1000 + timeout_ms - 1));
    CHECK(port.update(&file_a, movement, sizeof(movement), 1100));
    CHECK(port.remaining(1000 + timeout_ms) == 100);
    CHECK(!port.expire(1000 + timeout_ms));
    CHECK(!port.update(&file_b, idle, sizeof(idle), 1100 + timeout_ms - 1));
    CHECK(port.expire(1100 + timeout_ms));
    CHECK(!port.remaining(1100 + timeout_ms));
    CHECK(!port.moving() && port.state.led == 5);
    constexpr uint8_t timed_out[29]{
        3, 1, 1, 0, 0xff, 0xf1, 0xcd, 0xab, 0x89, 0, 20
    };
    verify(wait_for_input, nullptr, 0, timed_out, port.state);
    CHECK(!port.expire(1200 + timeout_ms));
    CHECK(port.state.packet == 0x89abcdf1);

    CHECK(port.update(&file_a, movement, sizeof(movement), 2100));
    CHECK(port.release(&file_a));
    CHECK(!port.owner && equal(port.state, {}));
    CHECK(!port.expire(2100 + timeout_ms));
    CHECK(!port.release(&file_a));
    CHECK(port.take(&file_b, claim_b, sizeof(claim_b)));
    CHECK(!port.update(&file_a, movement, sizeof(movement), 3000));
    CHECK(equal(port.state, State{0xffffffff}));
    CHECK(other.owner == &file_b && equal(other.state, {}));
}
} // namespace

int main() {
    reports();
    discovery();
    indicators();
    malformed();
    port_lifetime();
    puts("NGinePad XUSB tests passed");
    return 0;
}
