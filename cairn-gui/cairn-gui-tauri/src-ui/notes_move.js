// Move a misfiled note to the right chart (reattribution slice 5a, #1219). This task brings only
// the read of where it may go; the move itself and its UI arrive in a later task of the slice.
//
// What is decided elsewhere, not in this file: which charts are offered (this terminal's charts
// opened in this sitting, without the open record's own charts), how each row reads, and the
// sentence when there are none (cairn-gui-tauri's `reattribution/destinations.rs`, tested there).
//
// Classic script, loaded right after notes_discard.js, sharing main.js's `invoke`.
"use strict";

/**
 * Where the note on screen may be moved: `{ rows, sentence }`, each row a person row (`row`) and
 * when it was opened here (`opened`). `patientId` is the chart on screen; the backend refuses any
 * other. Every row is then openable, as a search's rows are.
 */
async function loadMoveDestinations(patientId) {
  return invoke("move_destinations", { patientId });
}
