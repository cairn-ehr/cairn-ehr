// One group of the countersigner's tray, opened, and its presses (reattribution slice 5c-3,
// #1302). On paper: the records officer holds the bundle of misfiled sheets against both folder
// labels, unticks what they will not sign for, and initials the one refiling slip for the rest.
//
// A group is the waiting moves of one mover between the same two charts on the same basis
// (`countersign_tray/group.rs`). Decides nothing and words only its button labels, the headings of
// an entry and the failure Rust cannot see (the group failing to DRAW): every other sentence comes
// from Rust, every rule from the node. A peer's text is set as text in an element of its own.
// `shown` and `care` go back exactly as the read sent them.
//
// Classic script, loaded before countersign_tray.js, whose list calls `groupItem` and whose
// `showMoveAtFrontDoor` calls `groupHolding`. Shares that script's `labelled`, `chartLine`,
// `refreshCountersignTray` and `newestCountersignList`; main.js's `el`, `cell`, `setMessage` and
// `invoke`; funnel.js's `failureText`; signer.js's strip; leave_chart.js's `chartAct`.
"use strict";

/**
 * The move ids this window's user has unticked, kept while the tray is open (countersign_tray.js
 * clears it on close): however a group is read or drawn again, an untick is never ticked behind
 * their back.
 */
const countersignUnticked = new Set();

/** A press of this tray is in flight: every act button and tick box is down until it settles. */
let countersignPressInFlight = false;

/** Put `control` down or up: down during a press, and a count button at none ticked. */
function setDown(control) {
  control.disabled = countersignPressInFlight || control.dataset.none === "true";
}

/** Every act button and tick box in the list, groups drawn during a press included. */
function syncCountersignActs() {
  for (const control of el("countersign-tray-list").querySelectorAll(".countersign-act, input[type=checkbox]")) setDown(control);
}

/** The id of a group's <summary>, from Rust's key alone (a move id, never peer text). */
function groupSummaryId(key) {
  return "countersign-group-" + key;
}

/** The open group (`<details>`) that lists `moveId`, or undefined. */
function groupHolding(moveId) {
  const groups = el("countersign-tray-list").querySelectorAll("details");
  return [...groups].find((details) => details.dataset.moves.split(" ").includes(moveId));
}

/**
 * One group of the list, closed until opened: its summary is Rust's; under it both patients once,
 * the basis, *Why:* when every move gives the same, and the box the opened read draws into.
 */
function groupItem(group) {
  const li = document.createElement("li");
  const details = document.createElement("details");
  const summary = cell("summary", group.summary);
  // The mark is Rust's (`CARE_MARK`), on a group the node ranks first.
  if (group.care_mark) summary.append(cell("strong", " · " + group.care_mark));
  summary.id = groupSummaryId(group.key); // what each act button of this group is described by
  details.dataset.moves = group.moves.map((move) => move.move_id).join(" ");
  details.append(summary, chartLine("From:", group.from), chartLine("To:", group.to));
  details.append(labelled("Basis:", group.basis));
  if (group.reason !== null) details.append(labelled("Why:", group.reason));
  // The entries, read when the group is opened (never before: the read is the node's, now).
  const box = document.createElement("div");
  details.append(box);
  details.addEventListener("toggle", () => {
    if (details.open) void loadGroup(group, details, box);
  });
  li.append(details);
  return li;
}

/**
 * Read and draw an opened group into `box`. Emptied when the read STARTS, and an answer that is no
 * longer this box's newest, or whose group has left the page, is dropped (#752).
 */
async function loadGroup(group, details, box) {
  const revision = Number(box.dataset.revision || 0) + 1;
  box.dataset.revision = String(revision);
  box.replaceChildren();
  // Set by `reopenGroup` for the one reopening after a vanished move; taken off for this read only.
  const afterGone = details.dataset.afterGone === "true";
  delete details.dataset.afterGone;
  const moveIds = group.moves.map((move) => move.move_id);
  let detail = null;
  let failed = null;
  try {
    detail = await invoke("countersign_group_detail", { moveIds });
  } catch (failure) {
    failed = failure;
  }
  if (String(revision) !== box.dataset.revision || !box.isConnected) return;
  if (failed && failed.retry && failed.retry.after_reread) {
    // The list is behind the record. Said outside the tray, which the re-read cannot wipe.
    setMessage(el("countersign-tray-outcome"), failureText(failed));
    await refreshCountersignTray();
    return;
  }
  if (failed) {
    box.replaceChildren(...unreadGroup(group, failureText(failed)));
    return;
  }
  // A move the list named waits no longer: said, the list read again, and the group opened again,
  // as the sentence says. Once only, so a disagreement cannot loop.
  if (detail.gone) {
    setMessage(el("countersign-tray-outcome"), detail.gone);
    await refreshCountersignTray();
    if (!afterGone) await reopenGroup(moveIds, true);
    return;
  }
  try {
    box.replaceChildren(...drawnGroup(group, detail));
  } catch (failure) {
    console.error(failure); // the stack, for whoever debugs it; the group says the rest
    const said = "What is named here could not be shown: " + String(failure);
    box.replaceChildren(...unreadGroup(group, said));
  }
}

/** The opened group: why it needs care, each entry the read returned, then the group's buttons. */
function drawnGroup(group, detail) {
  const nodes = [];
  if (detail.care.length > 0) {
    // Each reason in the floor's own words, in an element of its own.
    const reasons = document.createElement("ul");
    reasons.append(...detail.care.map((reason) => cell("li", reason)));
    nodes.push(cell("p", "Needs particular care because:"), reasons);
  }
  const entries = document.createElement("ol");
  for (const move of group.moves) {
    const entry = detail.entries.find((other) => other.move_id === move.move_id);
    if (entry) entries.append(entryItem(group, move, entry));
  }
  return [...nodes, entries, ...groupActs(group, detail, entries)];
}

/** A group that cannot be read: why, then each move by kind and time, each with its own Decline. */
function unreadGroup(group, text) {
  const entries = document.createElement("ol");
  for (const move of group.moves) {
    const li = cell("li", "", { class: "countersign-entry" });
    const words = cell("p", entryWords(move));
    words.id = "countersign-entry-" + move.move_id;
    li.append(words, ...moveWords(move));
    if (move.dose) li.append(cell("p", move.dose));
    li.append(ownDecline(group, move));
    entries.append(li);
  }
  return [cell("p", text), entries];
}

/** An entry's kind and when this node recorded it. */
function entryWords(move) {
  return move.kind_words + " · recorded here " + move.filed;
}

/** The mover's reason under one entry, when the group's moves do not all give the same. */
function moveWords(move) {
  return move.reason === null ? [] : [labelled("Why:", move.reason)];
}

/**
 * One entry: its tick box (or, in a group of one, nothing: the summary already names it), what it
 * says as its chart shows it, a medication line's named events, the mover's dose statement, and,
 * when it cannot be countersigned here, why and a Decline of its own.
 */
function entryItem(group, move, entry) {
  const li = cell("li", "", { class: "countersign-entry" });
  const words = cell("span", entryWords(move));
  words.id = "countersign-entry-" + move.move_id;
  if (!group.single && entry.can_countersign) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = !countersignUnticked.has(move.move_id);
    box.value = move.move_id;
    setDown(box);
    const label = document.createElement("label");
    label.append(box, words);
    li.append(label);
  } else if (!group.single) {
    li.append(words);
  } else {
    words.hidden = true; // still what an own Decline is described by
    li.append(words);
  }
  li.append(...moveWords(move));
  if (entry.parts.length > 0) {
    const parts = document.createElement("ol");
    parts.append(...entry.parts.map(drawnPart));
    li.append(parts);
  }
  if (entry.named_lead) {
    const named = document.createElement("ul");
    named.append(...entry.named.map((line) => cell("li", line)));
    li.append(cell("p", entry.named_lead), named);
  }
  if (move.dose) li.append(cell("p", move.dose));
  if (!entry.can_countersign) li.append(cell("p", entry.blocked), ownDecline(group, move));
  return li;
}

/**
 * One part of what moves, as its chart shows it: when, who, the text, and each older version the
 * pane shows under an allergy line ("Earlier: …", Rust's words), each its own element.
 */
function drawnPart(part) {
  const li = document.createElement("li");
  // A "none known" or "Entered in error" line words its when and who in its text: no empty cell.
  for (const value of [part.when, part.byline]) if (value) li.append(cell("p", value));
  li.append(cell("p", part.text, { class: "note-text" })); // its line breaks are part of it
  li.append(...part.earlier.map((earlier) => cell("p", earlier)));
  return li;
}

/**
 * The group's own buttons, when any entry may be countersigned. A group of one: Countersign and
 * the single Decline. A larger one: **Countersign N** and **Decline N** on the ticked entries,
 * their number on both, both down at none.
 */
function groupActs(group, detail, entries) {
  if (!detail.entries.some((entry) => entry.can_countersign)) return [];
  const shownOf = new Map(detail.entries.map((entry) => [entry.move_id, entry.shown]));
  const boxes = [...entries.querySelectorAll("input[type=checkbox]")];
  const ticked = () => (group.single ? [group.key] : boxes.filter((box) => box.checked).map((box) => box.value));
  const countersign = actButton("Countersign", group.key, () => {
    const ids = ticked();
    const moves = ids.map((moveId) => ({ moveId, shown: shownOf.get(moveId) }));
    pressGroupAct(ids, (credential) => invoke("countersign_waiting_moves", { moves, care: detail.care, credential }), group.to);
  });
  const decline = actButton("Decline", group.key, () => {
    const ids = ticked();
    // One alone is the single decline, which also judges a move already in effect.
    const send = group.single
      ? (credential) => invoke("decline_waiting_move", { moveId: group.key, credential })
      : (credential) => invoke("decline_waiting_moves", { moveIds: ids, credential });
    pressGroupAct(ids, send);
  });
  const count = () => {
    if (group.single) return;
    const n = ticked().length;
    countersign.textContent = "Countersign " + n;
    decline.textContent = "Decline " + n;
    countersign.dataset.none = decline.dataset.none = String(n === 0);
    setDown(countersign);
    setDown(decline);
  };
  for (const box of boxes) {
    box.addEventListener("change", () => {
      if (box.checked) countersignUnticked.delete(box.value);
      else countersignUnticked.add(box.value);
      count();
    });
  }
  count();
  const acts = cell("div", "", { class: "countersign-acts" });
  acts.append(countersign, decline);
  return [acts];
}

/** The Decline of one entry alone: the single decline, whatever is ticked. */
function ownDecline(group, move) {
  const send = (credential) => invoke("decline_waiting_move", { moveId: move.move_id, credential });
  const press = () => pressGroupAct([move.move_id], send);
  return actButton("Decline", group.key, press, "countersign-entry-" + move.move_id);
}

/**
 * An act button, described by its group's summary (and `alsoBy`, an entry's words), so a screen
 * reader says what it acts on; the label stays the window's.
 */
function actButton(label, key, press, ...alsoBy) {
  const button = cell("button", label, { type: "button", class: "countersign-act" });
  const described = [groupSummaryId(key), ...alsoBy].join(" ");
  button.setAttribute("aria-describedby", described);
  button.addEventListener("click", press);
  setDown(button);
  return button;
}

/**
 * A press: one act in flight (leave_chart.js's `chartAct`, #1002), signed with the strip's
 * credential, the strip cleared both ways out, the tray's buttons and ticks down meanwhile.
 * Rust's sentence, its reasons and what the check found go on the outcome line, outside the tray,
 * and after a countersign (`to` given) the "To" chart's own line with Open, which the words point
 * at. Then the tray is read again, and after a refusal the group holding the first of `ticked`
 * that still waits is opened again. Resolves the words said, for a switch of who's here to repeat.
 */
function pressGroupAct(ticked, send, to) {
  void chartAct(async () => {
    countersignPressInFlight = true;
    syncCountersignActs();
    try {
      const outcome = el("countersign-tray-outcome");
      setMessage(outcome, "");
      let report = null;
      let said;
      try {
        report = await send(signerCredential());
        clearSigner(true);
        said = report.text; // worded in Rust: `countersign_tray::act`
      } catch (failure) {
        clearSigner();
        said = failureText(failure); // the floor's own words, or why nothing was signed
      }
      const reasons = report ? report.reasons : [];
      outcome.replaceChildren(
        cell("p", said),
        ...reasons.map((reason) => cell("p", reason)),
        ...(report ? arrivedCheck(report) : []),
        ...(report && to ? [chartLine("To:", to)] : []),
      );
      outcome.hidden = false;
      await refreshCountersignTray();
      if (!report) await reopenGroup(ticked);
      return [said, ...reasons].join(" ");
    } finally {
      countersignPressInFlight = false;
      syncCountersignActs();
    }
  }, "countersign-tray-outcome");
}

/**
 * What the check of the "To" chart found after a countersign (Rust's `CheckView`), under Rust's
 * two leads, each only over a list that has something in it.
 */
function arrivedCheck(report) {
  const check = report.check;
  if (!check) return [];
  const lines = [];
  const list = (lead, items) => {
    const ul = document.createElement("ul");
    ul.append(...items);
    lines.push(cell("p", lead, { class: "allergy-prominent" }), ul);
  };
  if (check.found.length > 0) {
    list(report.check_lead, check.found.map((found) => {
      const li = cell("li", "");
      li.append(cell("span", found.drug, { class: "move-head" }));
      li.append(...found.warnings.map((warning) => cell("span", warning, { class: "move-line" })));
      return li;
    }));
  }
  if (check.unchecked.length > 0) {
    list(report.unchecked_lead, check.unchecked.map((drug) => cell("li", drug)));
  }
  return lines.concat(check.notes.map((note) => cell("p", note)));
}

/**
 * After a refusal, or a vanished move (`afterGone`, which marks the group so its read does not
 * ask for this again): open again the group holding the first of `moveIds` still listed.
 */
async function reopenGroup(moveIds, afterGone) {
  const tray = el("countersign-tray");
  if (tray.hidden || !tray.open) return;
  await newestCountersignList();
  const details = moveIds.map(groupHolding).find(Boolean);
  if (!details) return;
  if (afterGone) details.dataset.afterGone = "true";
  details.open = true;
}
