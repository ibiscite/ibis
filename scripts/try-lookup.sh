#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# The daemon uses a temporary profile, and the library tests use a local server.
cargo nextest run -p ibis --test daemon \
    a_dropped_pdf_is_reviewed_saved_citable_and_undone_in_one_picker_connection
cargo nextest run -p ibis-engine --lib \
    a_pasted_link_shows_in_its_row_before_it_is_sent \
    a_lookup_sends_only_the_ticked_rows \
    a_lookup_sends_nothing_unticked_changed_or_alike
