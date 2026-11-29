#ifndef IBIS_TOGGLE_H
#define IBIS_TOGGLE_H

#include <stdbool.h>

typedef struct IbisToggleReceipt IbisToggleReceipt;

// Opens a verified toggle request from an AppKit file-open event.
// NULL leaves the file untouched. A receipt retains its file until answered.
IbisToggleReceipt *ibis_native_open_toggle(const char *path);
// Recheck the open file before acting on a request queued during launch.
bool ibis_native_toggle_is_current(const IbisToggleReceipt *receipt);
// Consumes the receipt. Writes the answer only if the picker was toggled.
bool ibis_native_answer_toggle(IbisToggleReceipt *receipt, bool handled);

#endif
