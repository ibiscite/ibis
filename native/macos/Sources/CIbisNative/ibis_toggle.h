#ifndef IBIS_TOGGLE_H
#define IBIS_TOGGLE_H

#include <stdbool.h>

typedef struct IbisToggleReceipt IbisToggleReceipt;

// Opens a verified toggle request from an AppKit file-open event.
// NULL leaves the file untouched. A receipt retains its file until answered.
IbisToggleReceipt *ibis_native_open_toggle(const char *path);
// Consumes the receipt after the app has toggled the picker.
bool ibis_native_answer_toggle(IbisToggleReceipt *receipt);

#endif
