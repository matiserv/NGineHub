// SPDX-License-Identifier: MPL-2.0
// One root device per virtual controller. File cleanup and the watchdog can
// run outside the sequential queue. Only the owner can publish input.
#define WIN32_NO_STATUS
#include <windows.h>
#undef WIN32_NO_STATUS
#include <wdf.h>
#include "control.h"

namespace {
constexpr GUID control = {0x3e231253,0x1518,0x47d5,{0x90,0xa9,0x88,0x25,0xfa,0x5c,0x01,0xb6}};
constexpr GUID xusb = {0xec87f1e3,0xc13b,0x4100,{0xb5,0xf7,0x8b,0x84,0xd5,0x42,0x60,0xcb}};

struct Device {
    SRWLOCK lock;
    nginepad::Port port;
    WDFQUEUE pending;
    WDFTIMER watchdog;
};
struct Guard {
    SRWLOCK* lock;
    explicit Guard(Device* d) : lock(&d->lock) { AcquireSRWLockExclusive(lock); }
    ~Guard() { ReleaseSRWLockExclusive(lock); }
    Guard(const Guard&) = delete;
    Guard& operator=(const Guard&) = delete;
};
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(Device, context)
struct FileState { bool cleaned; };
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(FileState, file_state)
EVT_WDF_DRIVER_DEVICE_ADD add;
EVT_WDF_FILE_CLEANUP close_file;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL request;
EVT_WDF_TIMER tick;

NTSTATUS result(nginepad::Status status) {
    switch (status) {
    case nginepad::Status::ok: return STATUS_SUCCESS;
    case nginepad::Status::unsupported: return STATUS_INVALID_DEVICE_REQUEST;
    case nginepad::Status::too_small: return STATUS_BUFFER_TOO_SMALL;
    default: return STATUS_INVALID_PARAMETER;
    }
}

// A manual queue gives WDF ownership of cancellation and file teardown.
void notify(Device* d) {
    WDFREQUEST pending;
    while (NT_SUCCESS(WdfIoQueueRetrieveNextRequest(d->pending, &pending))) {
        if (!d->port.owner) {
            WdfRequestComplete(pending, STATUS_DEVICE_NOT_CONNECTED);
            continue;
        }
        void* out = nullptr;
        size_t length = 0;
        auto status = WdfRequestRetrieveOutputBuffer(pending, nginepad::state_size, &out, &length);
        if (!NT_SUCCESS(status)) {
            WdfRequestComplete(pending, status);
            continue;
        }
        auto reply = nginepad::dispatch(nginepad::wait_for_input, nullptr, 0,
                                       out, length, d->port.state);
        WdfRequestCompleteWithInformation(pending, result(reply.status), reply.bytes);
    }
}

void tick(WDFTIMER timer) {
    auto* d = context(static_cast<WDFDEVICE>(WdfTimerGetParentObject(timer)));
    Guard guard(d);
    // The timer can wake early or race with a fresh report. Keep the
    // deadline relative to the most recent report, even in that case.
    const auto now = GetTickCount64();
    if (const auto delay = d->port.remaining(now)) {
        WdfTimerStart(timer, WDF_REL_TIMEOUT_IN_MS(delay));
    } else if (d->port.expire(now)) {
        notify(d);
    }
}

void close_file(WDFFILEOBJECT file) {
    auto device = WdfFileObjectGetDevice(file);
    auto* d = context(device);
    Guard guard(d);
    // Cleanup can precede a queued CLAIM. Never re-open a cleaned file.
    file_state(file)->cleaned = true;
    if (d->port.release(file)) {
        WdfDeviceSetDeviceInterfaceState(device, &xusb, nullptr, FALSE);
        notify(d);
    }
}

void request(WDFQUEUE queue, WDFREQUEST req, size_t out_size, size_t in_size, ULONG code) {
    auto device = WdfIoQueueGetDevice(queue);
    auto* d = context(device);
    const auto file = WdfRequestGetFileObject(req);
    void* in = nullptr;
    void* out = nullptr;
    if (in_size > 32 ||
        (in_size && !NT_SUCCESS(WdfRequestRetrieveInputBuffer(req, in_size, &in, nullptr))) ||
        (out_size && !NT_SUCCESS(WdfRequestRetrieveOutputBuffer(req, out_size, &out, nullptr)))) {
        WdfRequestComplete(req, STATUS_INVALID_PARAMETER);
        return;
    }
    Guard guard(d);
    if (!file || file_state(file)->cleaned) {
        WdfRequestComplete(req, STATUS_FILE_CLOSED);
        return;
    }
    if (code == nginepad::claim) {
        if (d->port.owner) {
            WdfRequestComplete(req, STATUS_DEVICE_BUSY);
            return;
        }
        if (out_size || !d->port.take(file, static_cast<const uint8_t*>(in), in_size)) {
            WdfRequestComplete(req, STATUS_INVALID_PARAMETER);
            return;
        }
        WdfDeviceSetDeviceInterfaceState(device, &xusb, nullptr, TRUE);
        WdfRequestComplete(req, STATUS_SUCCESS);
        return;
    }
    if (!d->port.owner) {
        WdfRequestComplete(req, STATUS_DEVICE_NOT_CONNECTED);
        return;
    }
    if (code == nginepad::submit) {
        if (out_size || !d->port.update(file, static_cast<const uint8_t*>(in), in_size, GetTickCount64())) {
            WdfRequestComplete(req, STATUS_INVALID_PARAMETER);
            return;
        }
        if (d->port.moving()) WdfTimerStart(d->watchdog, WDF_REL_TIMEOUT_IN_MS(nginepad::timeout_ms));
        notify(d);
        WdfRequestComplete(req, STATUS_SUCCESS);
        return;
    }
    if (code == nginepad::wait_for_input) {
        if (!nginepad::wire::input_selector(code, static_cast<const uint8_t*>(in), in_size)) {
            WdfRequestComplete(req, STATUS_INVALID_PARAMETER);
            return;
        }
        if (out_size < nginepad::state_size) {
            WdfRequestComplete(req, STATUS_BUFFER_TOO_SMALL);
            return;
        }
        if (WdfIoQueueGetState(d->pending, nullptr, nullptr) & WdfIoQueuePnpHeld) {
            WdfRequestComplete(req, STATUS_DEVICE_NOT_READY);
            return;
        }
        ULONG count = 0;
        WdfIoQueueGetState(d->pending, &count, nullptr);
        auto status = count >= 64 ? STATUS_DEVICE_BUSY : WdfRequestForwardToIoQueue(req, d->pending);
        if (!NT_SUCCESS(status)) WdfRequestComplete(req, status);
        return;
    }
    auto reply = nginepad::dispatch(code, in, in_size, out, out_size, d->port.state);
    WdfRequestCompleteWithInformation(req, result(reply.status), reply.bytes);
}

NTSTATUS add(WDFDRIVER, PWDFDEVICE_INIT init) {
    WDF_FILEOBJECT_CONFIG files;
    WDF_FILEOBJECT_CONFIG_INIT(&files, nullptr, nullptr, close_file);
    WDF_OBJECT_ATTRIBUTES attrs;
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, FileState);
    WdfDeviceInitSetFileObjectConfig(init, &files, &attrs);
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attrs, Device);
    attrs.SynchronizationScope = WdfSynchronizationScopeNone;
    attrs.ExecutionLevel = WdfExecutionLevelPassive;
    WDFDEVICE device;
    auto status = WdfDeviceCreate(&init, &attrs, &device);
    if (!NT_SUCCESS(status)) return status;

    auto* d = context(device);
    InitializeSRWLock(&d->lock);
    d->port = {};
    WDF_IO_QUEUE_CONFIG config;
    WDF_IO_QUEUE_CONFIG_INIT(&config, WdfIoQueueDispatchManual);
    config.PowerManaged = WdfFalse;
    status = WdfIoQueueCreate(device, &config, WDF_NO_OBJECT_ATTRIBUTES, &d->pending);
    if (!NT_SUCCESS(status)) return status;
    WDF_TIMER_CONFIG timer;
    WDF_TIMER_CONFIG_INIT(&timer, tick);
    timer.AutomaticSerialization = FALSE;
    WDF_OBJECT_ATTRIBUTES_INIT(&attrs);
    attrs.ParentObject = device;
    status = WdfTimerCreate(&timer, &attrs, &d->watchdog);
    if (!NT_SUCCESS(status)) return status;
    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&config, WdfIoQueueDispatchSequential);
    config.EvtIoDeviceControl = request;
    status = WdfIoQueueCreate(device, &config, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
    if (!NT_SUCCESS(status)) return status;
    status = WdfDeviceCreateDeviceInterface(device, &xusb, nullptr);
    if (!NT_SUCCESS(status)) return status;
    WdfDeviceSetDeviceInterfaceStateEx(device, &xusb, nullptr, FALSE);
    return WdfDeviceCreateDeviceInterface(device, &control, nullptr);
}
} // namespace

extern "C" DRIVER_INITIALIZE DriverEntry;
extern "C" NTSTATUS DriverEntry(PDRIVER_OBJECT driver, PUNICODE_STRING registry) {
    WDF_DRIVER_CONFIG config;
    WDF_DRIVER_CONFIG_INIT(&config, add);
    return WdfDriverCreate(driver, registry, WDF_NO_OBJECT_ATTRIBUTES, &config, WDF_NO_HANDLE);
}
