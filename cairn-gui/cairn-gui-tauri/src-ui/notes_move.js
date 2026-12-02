// Move a misfiled note to the right chart (reattribution slice 5a, #1219). For now this file holds
// the three calls (where it may go, the move, the withdraw); the buttons and the marks' drawing
// arrive in a later task of the slice.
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

/**
 * File the move: `args` is `{ patientId, eventId, to, reason, credential }`. Answers a MoveReport
 * `{ text, waits, reasons, behind_the_record }`, or rejects with an ErrorView.
 */
async function sendMove(args) {
  return invoke("move_note", args);
}

/**
 * Withdraw a move waiting on this chart: `args` is `{ patientId, moveId, credential }`. Answers
 * `{ text, behind_the_record }`, or rejects with an ErrorView.
 */
async function sendWithdraw(args) {
  return invoke("withdraw_note_move", args);
}
