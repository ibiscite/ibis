#ifndef IBIS_NATIVE_H
#define IBIS_NATIVE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint8_t *data;
    size_t len;
} IbisUtf8;

typedef enum {
    IbisPasteSent = 0,
    IbisCopied = 1,
    IbisPasteOff = 2,
    IbisNoTarget = 3,
    IbisCopyOnly = 4,
    IbisTargetChanged = 5,
    IbisSecureField = 6,
    IbisSecureInput = 7,
    IbisPasteUnavailable = 8,
    IbisNoPermission = 9,
    IbisAccessibilityRequired = 10,
    IbisSelectionNotShown = 11,
    IbisClipboardChanged = 12,
    IbisUnsupportedSystem = 13,
    IbisPasteExpired = 14,
    IbisElevatedApp = 15,
    IbisTerminal = 16,
    IbisRemoteDesktop = 17,
    IbisVirtualMachine = 18,
    IbisNonstandardShortcut = 19,
    IbisCitationNotSelected = 20,
    IbisZotero = 21,
    IbisKeyReleaseFailed = 22,
    IbisPartialInput = 23,
} IbisDelivery;

// The exact outcome and reason, encoded as the engine contract's DeliveryEffect JSON.
size_t ibis_native_delivery_effect(IbisDelivery delivery, uint8_t *out, size_t capacity);

uint64_t ibis_native_picker_draft_retention_seconds(void);
// The diagnostics report when no engine answers, from ShellFacts as JSON,
// copied into out as UTF-8. Returns its length, or 0 when unread or too long.
size_t ibis_native_diagnostics_unreachable(IbisUtf8 facts, uint8_t *out, size_t capacity);

// Main thread. Capture the external target before making the panel key.
int32_t ibis_native_command_key(uint16_t preferred, uint8_t lower_ascii);
// A canonical site name in static UTF-8 storage, or NULL.
typedef enum IbisCaptureChoice {
    IbisCaptureUnavailable = 0,
    IbisCaptureOff = 1,
    IbisCaptureDefault = 2,
    IbisCaptureCopyOnly = 3,
} IbisCaptureChoice;
uint32_t ibis_native_opening_focus(int32_t expected_pid);
IbisUtf8 ibis_native_capture(intptr_t window_number, int32_t expected_pid, uint32_t opening,
                            IbisUtf8 app_id, IbisCaptureChoice choice);
// Main thread, once after a capture: the short selection in the app in front,
// copied into out as UTF-8. Returns its length, or 0 when none or too long.
size_t ibis_native_take_selection(uint8_t *out, size_t capacity);
void ibis_native_cancel(void);
uint32_t ibis_native_begin(void);
// Main thread, once at launch: a paste never saves what Ibis's text fields copied.
void ibis_native_watch_own_copies(void);
// Main thread: Ibis's own plain-text copy, which no paste gives back. The one
// way Swift writes the clipboard. Returns whether the clipboard holds it.
bool ibis_native_copy_text(IbisUtf8 text);
// Borrow UTF-8 for this call only. NULL with length 0 means absent.
// A return value of 0 means no delivery receipt. With give_back, a paste saves
// what the clipboard held, where macOS would not ask, to put back after the OS accepts the paste keys.
uint32_t ibis_native_write(uint32_t request, IbisUtf8 text, IbisUtf8 html, IbisUtf8 rtf, bool paste,
                           bool give_back);
// IbisPasteSent means a paste can be offered. Other values explain Copy.
// This passive decision does not grant permission to post a key event.
IbisDelivery ibis_native_paste_decision(int32_t expected_pid, bool enabled, bool preserving_selection);
bool ibis_native_secure_input_enabled(void);
// Main thread, passive. Both Accessibility and PostEvent must be granted.
bool ibis_native_paste_granted(void);
void ibis_native_request_paste_access(void);

// Worker thread, after the panel has been hidden. Consumes the write receipt.
// The nonblocking liveness callback is borrowed through the final native post.
// Call it for every nonzero receipt of a paste write, with a NULL callback when
// the engine is gone: a paste that becomes a copy loses its transient marker,
// and an accepted paste gives back the clipboard it saved a second later.
IbisDelivery ibis_native_paste(uint32_t token, void *peer, bool (*peer_open)(void *));

#endif
