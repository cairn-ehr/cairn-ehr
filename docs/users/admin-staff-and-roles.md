# Staff and roles

This page is for the site administrator who decides who may sign in to Cairn and what each person may do:
the key vault and its first superuser, enrolling and re-keying staff, supervision, the countersigner right,
and the few site-wide settings that live at the node's console.

> [!WARNING]
> Cairn is not yet released for clinical use. Use these steps to evaluate, train or test, never with real
> patients' records. See [the guide's front page](index.md).

## How staff sign

Every clinical act in Cairn is signed by the person who did it
([ADR-0053](../spec/decisions/0053-per-write-human-authorship.md)). Each member of staff has their own
signing key, sealed under their own passphrase and kept in the node's **key vault**
([ADR-0083](../spec/decisions/0083-the-human-key-vault.md)). At the window a clinician types their staff ID
and passphrase, and the vault releases their key for that one act. Nobody is "logged in"; the next person
simply types their own. What clinicians see is described in [Signing in](signing-in.md).

The vault's tables are granted to no login. Wrong guesses are counted and slowed. The vault is never
synchronised to other nodes and never written to a Cairn backup (see
[Backup and recovery](admin-backup-and-recovery.md#what-a-restore-does-not-bring-back)).

| Role | Signs clinical acts | Notes |
|---|---|---|
| clinician, nurse | yes | |
| student | yes | Every signed note needs a co-signature, by role. |
| admin | no | Only a superuser may enrol or re-key an admin. |
| superuser | **never** | Enrols, judges keys, grants rights. A superuser's key is never held between acts. |

Any member who is not a superuser can be given the **enroller** role by a superuser, which lets them enrol
and re-key staff in person.

> [!IMPORTANT]
> **Console commands** in this page are `cairn-node` subcommands run on the node's own machine with the
> **owner's** connection in `CAIRN_CONN` (see [Setting up a node](admin-setting-up-a-node.md)); most of them
> refuse a database on another machine. Before the first sign-in, check that the server's statement logging
> cannot write passphrases to its log (`cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §16).

## The first superuser

A new node's vault is empty. Enrol its first superuser, and set the shared passphrase that unlocks a
terminal before anyone may use it:

```bash
cairn-node vault-bootstrap-superuser --staff-id boss --display-name "Site Admin" --email it@example.org
cairn-node vault-set-terminal-passphrase
psql -d cairn -At -c "SELECT staff_id, role, enrolled_by FROM vault_member"   # boss|superuser|console
```

Each passphrase is prompted for twice with no echo. (`CAIRN_VAULT_PASSPHRASE` and
`CAIRN_TERMINAL_PASSPHRASE` exist for scripted tests. They are two variables on purpose: one exported for
both would make the shared terminal passphrase the superuser's.) `--phone`, `--email` and `--hint` are
optional; a hint is shown at sign-in, so it must never be the passphrase.

The same `vault-bootstrap-superuser` command enrols a new superuser when the last one is locked out.

## Enrolling staff in person

Enrolment happens face to face, in the window, under **Enrol staff**
([ADR-0085](../spec/decisions/0085-in-person-enrolment-and-re-key.md)):

1. A superuser, or a member holding the **enroller** role, types their own staff ID and passphrase into the
   signer strip.
2. They fill in the newcomer's staff ID, display name, role, and a phone or an email that works without
   any hospital login.
3. The newcomer types their own new passphrase twice and presses **Enrol**. The enroller never sees it.

A key approved by a superuser is **confirmed** at once. A key approved by an enroller is **unconfirmed** and
waits on the superuser's worklist (below). Optionally, unconfirmed keys can stop signing after a number of
days; the window warns the holder a week ahead. It is off by default:

```bash
cairn-node vault-set-unconfirmed-expiry --days 30
cairn-node vault-set-unconfirmed-expiry --none
```

**A forgotten passphrase** is a **re-key**: under **Forgotten passphrase**, an enroller or superuser vouches
in the signer strip and the member types a new passphrase twice. They keep the same identity with a new key;
the old passphrase stops working and, if tried, says when it was replaced and by whom. A re-key never
changes a role. **Change my passphrase** is the member's own act and keeps the same key.

A superuser is never re-keyed from the window. At the console:

```bash
cairn-node vault-rekey-superuser --staff-id boss
```

## The superuser's panel

**Superuser: enrollers and keys** is a collapsed section of the window. The superuser types their own
credential into the signer strip, then presses a button; the passphrase is cleared after every press. No
button asks "are you sure?": a confirmation dialog is not a safety mechanism in Cairn, and each act is signed,
audited and undone by another act.

*Who may enrol staff, and who may countersign moves to another chart* lists every member who is not a
superuser, each with:

- **Grant** / **Withdraw**: the enroller role.
- **Countersigner: Grant** / **Countersigner: Withdraw**: the right to countersign a move of a misfiled entry
  (not offered for admins).
- **Repudiate key**: the member's current key, for a key found later to be stolen or misused.

*Keys waiting for a superuser* lists unconfirmed keys (and doubtful ones, below) with **Confirm** and
**Repudiate**.

### After a key is repudiated

([ADR-0086](../spec/decisions/0086-who-may-act-after-a-repudiation.md),
[ADR-0093](../spec/decisions/0093-a-repudiated-signature-counts-as-unsigned.md))

- The member's next signature is refused ("Your signing key is no longer enrolled here"). Give them a new
  key from **Forgotten passphrase**. Once a superuser has repudiated a key, **only a superuser** may re-key
  that member.
- What they signed with that key now **counts as unsigned** until they sign it again with their new key.
  Nothing is deleted.
- Unconfirmed keys that a repudiated enroller had approved become **doubtful** and appear on the worklist for a
  superuser to confirm or repudiate.
- A superuser's key is never repudiated from the window. At the console, repudiate it and then issue a new
  one:

  ```bash
  cairn-node vault-repudiate-superuser-key --staff-id boss
  cairn-node vault-rekey-superuser --staff-id boss
  ```

## Supervision and co-signing

**Supervision: who supervises whom** lists every non-superuser member
([ADR-0094](../spec/decisions/0094-supervision-and-the-mandatory-co-sign.md)). A superuser, or a member
holding the right to assign supervision, can press:

- **Link a supervisor** (type the supervisor's staff ID first) and **Unlink** *name*;
- **Require co-signing** / **Lift co-signing**: every signed note by that member then needs a supervisor's
  co-signature. A student needs it by role, so a student's row has neither button;
- **Grant** / **Withdraw assign-supervision right**.

The same acts exist at the console, where nobody needs to approve them:

```bash
cairn-node supervision-list
cairn-node supervision-set --op link-supervisor --staff-id jdoe --supervisor drsmith
cairn-node supervision-set --op require-cosign --staff-id jdoe
```

`--op` is one of `link-supervisor`, `unlink-supervisor`, `require-cosign`, `lift-cosign`, `grant-assigner`,
`withdraw-assigner`; `--supervisor` is given for the two link operations only. Lifting co-signing does not
countersign earlier notes.

## The countersigner right

Moving a misfiled entry to the right chart sometimes needs a second person's countersignature, the
two-person rule ([ADR-0119](../spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md); for the
clinician's side see [Moving a misfiled entry](moving-a-misfiled-entry.md)). Who should hold the right is
site policy; the intent is a records officer and the senior clinicians. Superusers and admins cannot hold
it. Grant it from the superuser's panel, or at the console:

```bash
cairn-node countersigner-list
cairn-node countersigner-set --staff-id records1 --grant
cairn-node countersigner-set --staff-id records1 --withdraw
```

## Site settings at the console

**The medication warning threshold** ([ADR-0104](../spec/decisions/0104-the-warning-threshold.md)) decides
which findings count as a warning when a medication is charted. The default, `allergy-hit`, warns on an
allergy hit only; `adverse-effect` also warns on a previous adverse effect. No setting turns allergy warnings
off. See [Medications](medications.md) for what clinicians see.

```bash
cairn-node medication-set-warning-threshold --level adverse-effect
cairn-node medication-set-warning-threshold --default
```

The setting is **not in any backup**: after a restore it is back at the default, so set it again.

**The note-draft quarantine** is how long a note draft nobody types into waits before it goes into the
record unsigned (default 180 minutes):

```bash
cairn-node note-set-quarantine --minutes 120
cairn-node note-set-quarantine --default
```

## The duplicate-check worker's login

The worker that looks for duplicate charts writes only through the `cairn_matcher` role
([ADR-0117](../spec/decisions/0117-the-matchers-writes-are-its-own-roles.md)); no window login holds it.
Grant it to the login the worker uses, as the owner:

```sql
GRANT cairn_matcher TO matcher_login;
```

A node loaded before this role existed refuses the worker's first write ("permission denied for table
match_pending") until you run that grant. Running the worker is covered in
[Sync and maintenance](admin-sync-and-maintenance.md#the-duplicate-check-worker).

## Key files for console commands

A few `cairn-node` commands need a person's signature rather than the node's: `reattribute` and its
countersign/withdraw verbs, `sensitivity-withdraw`, `identify-patient --link` and `shred --attest-as`. They
do not use the vault; they take a signing **key file** made by `enroll-human`. Here the global `--key` names
the person's key file, which is minted (sealed, with its own recovery code) if it does not exist:

```bash
cairn-node --key /home/drsmith/drsmith.key enroll-human --registration-id MED0001234 --role clinician
```

Give each person a distinguishing `--registration-id` (a licence number) or `--handle`: two people enrolled
with neither collide and are refused
([ADR-0044](../spec/decisions/0044-enroll-fail-closed-on-actor-id-collision.md)). Keep `--role` consistent;
a different role makes a separate actor for the same person.

## Current limitations

- **Not released for clinical use**, and staff management has had one human pass on a test rig.
- **The vault is per node and does not sync.** Each node enrols its own staff; actor-registry sync is a
  later slice.
- **No backup carries the vault.** After a restore, every member needs a new key (see
  [Backup and recovery](admin-backup-and-recovery.md)). An operator's own `pg_dump` or disk snapshot *does*
  copy the sealed keys: leave out the `vault_*` tables, or guard that copy like the live node.
- **Only the console can repudiate a superuser.** A site whose owner cannot reach the node's console cannot
  repudiate a stolen superuser key, and a superuser enrolled outside the vault cannot be repudiated by any
  door ([#929](https://github.com/cairn-ehr/cairn-ehr/issues/929)).
- **Open questions about guessing**: someone else's wrong guesses can hold a member at the maximum wait
  ([#903](https://github.com/cairn-ehr/cairn-ehr/issues/903)), and a superuser's key could still sign a
  clinical event outside the window ([#900](https://github.com/cairn-ehr/cairn-ehr/issues/900)).
- **The expiry bounds nothing against an enroller**: an enroller's re-key restarts an unconfirmed person's
  clock. A site that needs a hard bound must work the superuser's worklist.
