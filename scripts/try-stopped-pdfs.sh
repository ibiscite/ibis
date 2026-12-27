#!/usr/bin/env bash
# Run on Linux with strace and the desktop session available.
set -eu
cd "$(dirname "$0")/.."
command -v strace >/dev/null
cargo nextest run -p ibis-engine write::zotero::app::ibis_reads_and_writes_what_the_zotero_app_answers
cargo nextest run -p ibis --test daemon stopped::an_undo_of_a_new_reference stopped::a_reference_added_again_after_an_undo_that_stopped stopped::a_batch_stopped_between_pdfs stopped::a_drive_without_exclusive_rename
