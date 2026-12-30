#ifndef IBIS_NATIVE_H
#define IBIS_NATIVE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint8_t *data;
    size_t len;
} IbisUtf8;

typedef struct IbisLink IbisLink;
// Reader thread, in order. 1 reply, 2 change, 0 disconnected. Copy any
// bytes needed after return. Never block, throw, send or close here.
typedef void (*IbisFrame)(void *context, uint8_t event, const uint8_t *data, size_t len);
// Any worker, blocking. Paths borrowed through return, null config for default.
// Own the returned handle until close. NULL if opening failed.
IbisLink *ibis_link_open(IbisUtf8 program, IbisUtf8 config);
// Any thread before sending. Borrow handle. Keep context and callback alive through close.
bool ibis_link_on_frame(const IbisLink *handle, IbisFrame callback, void *context);
// One ordered worker. Borrow handle and bytes through return. Reply callback
// precedes success. 0 success, 1 disconnected, 2 timed out, 3 invalid input.
uint8_t ibis_link_send(const IbisLink *handle, const uint8_t *data, size_t len);
// Any thread. Borrow live handle, including during send. True for a private engine.
bool ibis_link_private(const IbisLink *handle);
// Any thread. Borrow live handle, including during send. Snapshot of session liveness.
bool ibis_link_alive(const IbisLink *handle);
// Any thread. Borrow live handle, including during send. Interrupt it, then close separately.
void ibis_link_cancel(const IbisLink *handle);
// Exclusively after calls return, off callback thread. Consumes handle and joins callbacks.
void ibis_link_close(IbisLink *handle);

// The diagnostics report when no engine answers, from ShellFacts as JSON,
// copied into out as UTF-8. Returns its length, or 0 when unread or too long.
size_t ibis_native_diagnostics_unreachable(IbisUtf8 facts, uint8_t *out, size_t capacity);
size_t ibis_native_page_photo(IbisUtf8 text, IbisUtf8 page, IbisUtf8 prefix, uint8_t *out, size_t capacity);
// The interface language for the system's preferred languages (a JSON array
// of tags, best first), as the engine negotiates it: its tag copied into out
// as UTF-8. Returns its length, or 0 when unread or too long.
size_t ibis_native_language(IbisUtf8 preferred, uint8_t *out, size_t capacity);
// Why this test build may not open the person's own Ibis folder, copied into
// out as UTF-8. Returns its length, or 0 when Ibis may start.
size_t ibis_native_refusal(uint8_t *out, size_t capacity);
// Whether this build may change what the system keeps for the person's own
// Ibis, such as its start at login.
bool ibis_native_may_touch_own(void);
// Whether IBIS_PSEUDO_LANGUAGE turns on a pseudo-language for review.
bool ibis_native_pseudo_on(void);
// Whether that pseudo-language runs right to left (ar-XB).
bool ibis_native_pseudo_right_to_left(void);
// A shell word in that pseudo-language, placeholders kept, copied into out as
// UTF-8. Returns its length, or 0 when none is on, unread or too long.
size_t ibis_native_pseudo(IbisUtf8 text, uint8_t *out, size_t capacity);

// Main thread. Capture the external target before making the panel key.
// A canonical site name in static UTF-8 storage, or NULL.
typedef enum IbisCaptureChoice {
    IbisCaptureUnavailable = 0,
    IbisCaptureOff = 1,
    IbisCaptureDefault = 2,
    IbisCaptureCopyOnly = 3,
    IbisCapturePaste = 4,
} IbisCaptureChoice;
size_t ibis_native_capture_identity(int32_t expected_pid, uint8_t *out, size_t capacity);
uint32_t ibis_native_opening_focus(int32_t expected_pid);
// Main thread: the shortcut came while the picker is open, and another app has the keyboard.
bool ibis_native_press_takes_target(void);
IbisUtf8 ibis_native_capture(intptr_t window_number, int32_t expected_pid, uint32_t opening,
                            IbisUtf8 app_id, IbisUtf8 identity, IbisCaptureChoice choice);
// Main thread, once after a capture: the selection (0), browser identifier (1) or kind of file
// an editor's title names (2), copied into out as UTF-8. Returns its length, or 0 when none or too long.
size_t ibis_native_take_text(uint8_t which, uint8_t *out, size_t capacity);
void ibis_native_cancel(void);
// Main thread: the person pressed Return. What they copy after it is never replaced.
void ibis_native_pressed(void);
// With after_press, the request counts the clipboard from ibis_native_pressed.
uint32_t ibis_native_begin(bool after_press);
// Main thread, once at launch: a paste never saves what Ibis's text fields copied.
void ibis_native_watch_own_copies(void);
// Main thread: Ibis's own plain-text copy, which no paste gives back. The one
// way Swift writes the clipboard. Returns whether the clipboard holds it.
bool ibis_native_copy_text(IbisUtf8 text);
// Borrow UTF-8 for this call only. NULL with length 0 means absent.
// A return value of 0 means no delivery receipt. With give_back, a paste saves
// what the clipboard held, where macOS would not ask, to put back once it lands.
uint32_t ibis_native_write(uint32_t request, IbisUtf8 text, IbisUtf8 html, IbisUtf8 rtf, bool paste,
                           bool give_back);
// Main thread: the clipboard still holds this citation or its own give-back.
bool ibis_native_copy_current(uint32_t receipt);
// What Return would do now, as DeliveryEffect JSON copied into out: paste-sent
// means a paste can be offered, anything else explains Copy. Returns its length.
// This passive decision does not grant permission to post a key event.
size_t ibis_native_paste_decision(int32_t expected_pid, bool enabled, uint8_t *out, size_t capacity);
bool ibis_native_secure_input_enabled(void);
// Main thread, passive. Both Accessibility and PostEvent must be granted.
// Unscoped status for updates and the menu. Neither check authorizes delivery.
bool ibis_native_paste_granted(void);
bool ibis_native_full_paste_granted(void);
void ibis_native_request_paste_access(void);

// Worker thread, after the panel has been hidden. Consumes the write receipt.
// The nonblocking liveness callback is borrowed through the final native post.
// Call it for every nonzero receipt of a paste write, with a NULL callback when
// the engine is gone: a paste that becomes a copy loses its transient marker,
// and a landed paste gives back the clipboard it saved a second later.
// What happened is copied into out as DeliveryEffect JSON. Returns its length.
size_t ibis_native_paste(uint32_t token, void *peer, bool (*peer_open)(void *), uint8_t *out, size_t capacity);

#endif
