# User guide

This guide is for the people who **use** Cairn: the clinicians who read and write the chart through
the reference window, and the site administrators who install and run a Cairn node. It describes
what the software does **today**. For how it is designed and why, read the
[architecture spec](../spec/index.md); to build or change it, read the
[Developer manual](../developers/index.md).

> [!WARNING]
> **Cairn is not yet released for clinical use. Do not put real patient data into it.**
> What exists is an early, working clinical application, built and tested one slice at a time.
> Before any pilot, open findings from the project's whole-project reviews must be closed, several
> human test passes (timings against paper, screen-reader and keyboard-only checks) must be run,
> and the signed release channel that ships builds to terminals has to be created. Until then, use
> Cairn with invented or synthetic patients only (see
> [Training patients](finding-and-registering-patients.md)).

---

## What Cairn is, in one paragraph

Cairn is an **offline-first electronic health record**. Each site runs its own **node**: a
PostgreSQL database plus the `cairn-node` program, on hardware the site owns (as small as a
Raspberry Pi). Clinicians work in the **reference window**, a desktop program that talks only to its
own node, so a lost internet or intranet connection never stops them reading the local record or
writing to it. Nodes exchange records with each other when they can reach each other. Nothing in
the chart is ever silently changed or deleted: every entry is a signed, permanent record, and a
correction is a new entry that points at the old one, as it would be on paper.

---

## What you can do today

### For clinicians (the reference window)

| Task | Page |
|---|---|
| Sign in for an act, say who is at the terminal, see what waits for your signature | [Signing in](signing-in.md) |
| Search for a patient, register a new one, register an unidentified patient | [Finding and registering patients](finding-and-registering-patients.md) |
| Review a possible duplicate, link two charts of one person, undo a link | [Duplicates and linked charts](duplicates-and-linked-charts.md) |
| Write, save, sign, add to and sign off a progress note; supervision and co-signing | [Progress notes](progress-notes.md) |
| Record, correct and de-label allergies; how the drug-allergy check works | [Allergies](allergies.md) |
| Chart a medication or a whole list, withhold, release or stop a drug | [Medications](medications.md) |
| Move a note written in the wrong patient's chart; countersign a move | [Moving a misfiled entry](moving-a-misfiled-entry.md) |

Read **[Key ideas](key-ideas.md)** first. Several things behave differently from other EHRs you may
have used — on purpose — and knowing why saves surprises.

### For site administrators (the console)

| Task | Page |
|---|---|
| Install a node, prepare its database, start the terminal service, launch the window | [Setting up a node](admin-setting-up-a-node.md) |
| Create the first superuser, enrol clinicians, supervision, countersigners, site settings | [Staff and roles](admin-staff-and-roles.md) |
| Back up a node, verify the backup, restore onto new hardware | [Backup and recovery](admin-backup-and-recovery.md) |
| Connect nodes, sync, run the duplicate check, update terminals, console-only repairs | [Sync and maintenance](admin-sync-and-maintenance.md) |

---

## What is not there yet

So that nobody goes looking for it:

- **No prescriptions.** In this release, "prescribing" a medication means **charting** it: recording
  that the patient takes or is to start it. Nothing is printed or sent to a pharmacy.
- **No orders, results, problem list or received documents.** These are designed but not built.
- **Some corrections are console-only.** A misfiled progress note can be moved from the window;
  allergy lines, medication lines and demographic entries can so far be moved only by an
  administrator at the console. Demographic details beyond those taken at registration cannot yet
  be entered from the window.
- **One terminal per facility, for now.** Until the signed release channel exists, the only fully
  supported terminal is the one on the node's own machine (see
  [Setting up a node](admin-setting-up-a-node.md)).

Each page ends with a **Current limitations** section for its own area.

---

## Trying the window without a database

The window has a built-in **fixture mode** that shows invented patients and writes nothing
anywhere. It is the quickest way to see what the screens look like, and it is the mode the
project's accessibility checks use. A developer build is needed; from a checkout of the
repository:

```bash
cd cairn-gui
cargo run -p cairn-gui-tauri -- --mock
```

[Getting started](../developers/getting-started.md#5-the-reference-window-cairn-gui) lists the
toolchain this needs.

---

## Getting help and reporting problems

- **Something behaves differently from this guide?** Either the guide or the software is wrong, and
  both are bugs. Open an issue on [GitHub](https://github.com/cairn-ehr/cairn-ehr/issues), saying
  what you did, what you expected and what you saw.
- **A workflow that is slower or harder than on paper is a defect** under the project's governing
  law (paper-parity). Describe the paper workflow and where the software loses to it: that is a
  genuine contribution, no code needed.
- **A suspected security or privacy problem** must **not** go in a public issue. Report it privately,
  as described in [Governance §9](../principles/GOVERNANCE.md#9-responsible-disclosure-security).
