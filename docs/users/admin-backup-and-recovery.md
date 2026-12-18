# Backup and recovery

This page is for the person responsible for a node's durability: how to take a backup, prove it is good,
restore it after a disk dies, and rehearse that restore before you need it. It also says plainly what a
restore brings back and what it cannot.

> [!WARNING]
> Cairn is not yet released for clinical use. Use these steps to evaluate, train or test, never with real
> patients' records. See [the guide's front page](index.md).

## What a Cairn backup is

A backup is another copy of the record, kept the way a second node would keep it
([ADR-0026](../spec/decisions/0026-node-durability-and-disaster-recovery.md)). `cairn-node backup` appends the
node's signed events to a **medium**, a file on a volume you attach (an encrypted disk, ideally one you can
carry off-site). A restore checks every event's signature as it applies it, so a tampered or bit-rotted
medium is caught by the same checks that catch a hostile peer.

| File | Where | What it holds |
|---|---|---|
| the medium (e.g. `clinic-a.cairn`) | the backup volume | every signed event, in both planes (the node's own and the clinical one) |
| `<medium>.localstate` | beside the medium | a **sealed export**: the node's custody key, the keys that open sealed clinical text, and the registry of who may sign |
| `backup-status.json` | beside the node key | the node's record of its last backup, used by `verify-backup` and `status` |

The medium is **not encrypted by Cairn**: protecting it at rest is the volume's job. The sealed export *is*
encrypted, under the node's operational passphrase and its recovery code. The node's own **signing key is
never backed up**, by design: a stolen backup can give read access but never the power to sign as the node.

### The two secrets

- **The operational passphrase**, chosen at `cairn-node init`, which the backup needs to seal the export.
- **The recovery code**, printed once by `init`. Keep it on paper, off-site, away from the medium. A restore
  needs it to open the export.

Lose both and the node's sealed clinical text cannot be recovered; Cairn will not pretend otherwise. A node
provisioned before the custody key was split off (it ran `establish-unwrap-key`) holds **two** recovery
codes; keep both ([ADR-0066](../spec/decisions/0066-identity-dies-with-the-disk-custody-must-not.md)).

## Take a backup

```bash
export CAIRN_CONN="host=127.0.0.1 port=5432 user=cairn_owner password=… dbname=cairn"
export CAIRN_KEY_PASSPHRASE='…'
cairn-node --key /var/lib/cairn/node.key backup --to /mnt/cairn-backup/clinic-a.cairn
```

The example uses the owner's login. The event capture itself needs only the runtime grants (the role
`provision-runtime-role` makes, see [Sync and maintenance](admin-sync-and-maintenance.md)); if you run the job
as a runtime login instead, confirm that `verify-backup` passes, since the sealed export reads more than the
events. Use the **same `--key` path** as everywhere else:
the backup records its health beside it. Write to the same medium path every night; the medium is
append-only.

Read what it prints. It counts each plane separately, says how well the medium identifies its own node
(`self-marker SIGNED` is the strong answer), and ends with `local-state exported to …`.

> [!IMPORTANT]
> **Give the backup the passphrase.** Without it (an unattended job with no `CAIRN_KEY_PASSPHRASE`) the
> events are still written and the command still succeeds, but the sealed export is **skipped**, with a
> warning. A medium without a fresh export restores sealed clinical text only where the medium itself
> carries the key. `verify-backup` will then fail with `backup STALE` or `backup INCOMPLETE`.

## Verify it: `verify-backup`, after every backup

`verify-backup` reads the medium **without applying it**, checks every record's signature and the chain, and
compares the medium with the node's own record of its last backup. Run it **after** `backup`, with the same
`--key` (it reads `backup-status.json` beside that path):

```bash
cairn-node --key /var/lib/cairn/node.key verify-backup --from /mnt/cairn-backup/clinic-a.cairn
```

It connects to no database and reads no key material, but the global connection option is still required
(it is ignored): keep `CAIRN_CONN` set, or pass any value. It exits 0 only when the kit is restorable, and
exits **1** with a one-line verdict otherwise, for example:

| Verdict | Meaning |
|---|---|
| `backup TORN`, `backup UNSOUND`, `backup FAILED self-verification` | the file is damaged or tampered with |
| `backup EMPTY`, `backup INCOMPLETE` | the medium would restore less than the node holds, or no export has ever recorded its coverage |
| `backup SHORT` | the medium holds less than this node's last backup to this path |
| `backup STALE` | the sealed export lags the events; run `backup` again with the passphrase |
| `backup COVERAGE-UNKNOWN` | the evidence to judge coverage is missing (often a wrong `--key` path) |

Each verdict names its own remedy. A nightly job is simply the two in sequence:

```bash
#!/bin/sh
set -e
KEY=/var/lib/cairn/node.key
MEDIUM=/mnt/cairn-backup/clinic-a.cairn
cairn-node --key "$KEY" backup --to "$MEDIUM"
cairn-node --key "$KEY" verify-backup --from "$MEDIUM"
```

`cairn-node --key /var/lib/cairn/node.key status` also reports backup health.

## Restore after a disk dies

A restore rebuilds the node from the medium into a **fresh, empty database**, under a **new** node identity
that is recorded as superseding the dead one. You need only the medium (with its `.localstate` beside it),
the recovery code, and a new passphrase: nothing about the dead node's configuration.

1. Prepare an empty database with the extension, as in [Setting up a node](admin-setting-up-a-node.md):

   ```bash
   createdb -E UTF8 --locale=C.UTF-8 -T template0 cairn
   psql -d cairn -c "CREATE EXTENSION IF NOT EXISTS cairn_pgx"
   ```

2. Run the restore with the **owner's** connection (it loads the schema), and a `--key` path where no key
   files exist yet:

   ```bash
   export CAIRN_CONN="host=127.0.0.1 port=5432 user=cairn_owner password=… dbname=cairn"
   cairn-node --key /var/lib/cairn/node.key restore --from /mnt/cairn-backup/clinic-a.cairn
   ```

   It asks for a passphrase for the **new** key (or reads `CAIRN_KEY_PASSPHRASE`), prints a **new** recovery
   code once (write it down: it replaces the old one for this node), and then asks for the **old** node's
   recovery code to open the export. For a medium that carries several nodes' enrolments, name the dead
   node with `--superseded-node <hex node id>`.

3. Read the summary to the end, then the exit status
   ([ADR-0071](../spec/decisions/0071-a-restore-that-left-records-behind-exits-incomplete.md),
   [ADR-0072](../spec/decisions/0072-a-restore-loses-no-record-silently.md)):

| Exit | Meaning | What to do |
|---|---|---|
| **0** | Every record on the medium reached this node's log. | Continue with *After a restore*. If the summary names records this build cannot classify, `cairn-node deferred` lists them; an upgrade makes them count. |
| **3** INCOMPLETE | The node **is** restored, but records did not come back. Each cause is named on stderr with its remedy: a torn tail, records past a break in the chain, records in a plane this build cannot route, records held in the quarantine pen, or no registry of signers. | Penned records: recover the export and run `cairn-sync requeue --conn "$CAIRN_CONN" --key /var/lib/cairn/node.key` (it uses the same exit 3 until the pen is empty). No registry: restore again, into another fresh database, once the export is found. |
| **1** BLOCKED | The ceremony could not finish: the recovery code could not be read at all, the export could not be decoded, recovered keys could not be installed, or the database failed. Checked first, so it outranks 3. | Fix the named cause and restore again. |

A **wrong** recovery code is not exit 1: the restore carries on without the custody key and usually lands on
3. The restore does not ask you to confirm the medium's identity; it prints what it could establish and
continues ([ADR-0068](../spec/decisions/0068-provenance-warns-never-gates-on-the-restore-path.md)).

### The recovery code from a file

With no terminal (a script, a drill), name a file holding the old code
([ADR-0069](../spec/decisions/0069-the-restore-takes-its-recovery-code-from-a-file.md)):

```bash
cairn-node --key /var/lib/cairn/node.key restore --from /mnt/cairn-backup/clinic-a.cairn \
    --old-recovery-code-file /run/cairn/old-code
```

A path keeps the code out of the process list, shell history and the environment. `/dev/stdin` and a named
pipe work too; a blank file is refused. Without the flag and without a terminal, a medium with an export
beside it is refused before anything is restored. Do not confuse it with the **new** code the command prints.

### After a restore

- **Re-peer.** Trust resets on restore: pair again with every peer (`pair-offer` / `pair-accept`, see
  [Sync and maintenance](admin-sync-and-maintenance.md)).
- **Logins.** Run `provision-window-role` and `provision-terminal-service-role` again, and restart the terminal
  service.
- **Staff.** The vault is empty. Bring back the first superuser, who also needs their name again, then set the
  terminal passphrase:

  ```bash
  cairn-node vault-rekey-superuser --staff-id boss --display-name "Site Admin"
  cairn-node vault-set-terminal-passphrase
  ```

  The superuser then gives every other member a new key from **Forgotten passphrase** in the window (with
  their name and a contact). Their old signatures stay theirs. See [Staff and roles](admin-staff-and-roles.md).
- **Site settings.** The medication warning threshold is back at its default; set it again, and re-check
  any other console setting you had changed.
- **Remote terminals.** The node now has a new key, and the fingerprint terminals pinned was the old node's:
  run `gateway-setup` again and re-pin and re-admit each terminal.
- **The duplicate check.** A restore queues every chart for a re-check; make sure the worker runs.

## What a restore does and does not bring back

A restore **recovers every event the medium captured** (each one verified), rebuilds every chart from them,
reads every sealed body whose key the export carried, **honours every erasure** made before the capture,
and returns the node to service under a new, supersede-linked identity.

### What a restore does not bring back

- **Anything written after the last backup.**
- **The dead node's signing key**: the restored node signs as a new node.
- **The key vault**: clinicians' sealed keys are never in a Cairn backup
  ([ADR-0083](../spec/decisions/0083-the-human-key-vault.md)), so everyone is re-keyed.
- **Sealed clinical text, if the export cannot be opened** (lost or wrong recovery code, stale or missing
  export). The events are there; their sealed contents stay unreadable.
- **Erasure does not reach media already written.** A body shredded after a backup still has its key on that
  older medium. That is what a backup is; finishing an erasure across backups means rotating the old media
  out ([ADR-0067](../spec/decisions/0067-a-restore-reads-the-clinical-plane.md)).

One part of a restore is not signature-checked: the registry of signers is trusted on the export's seal
alone. The restore prints this.

## Rehearse a restore

A backup you have never restored is a hope. Rehearse on a **separate machine or a separate database**, with
a **different `--key` path** from the live node's (restore refuses to run beside an existing custody key
anyway), and never pair the rehearsal node with live peers: it would announce itself as the live node's
successor.

After the rehearsal restore, confirm that a sealed body really opened, not only that rows arrived; the
last query must print readable medication text:

```bash
psql -d cairn_drill -tAc "SELECT count(*) FROM event_dek"
psql -d cairn_drill -tAc "SELECT count(*) FROM event_clear"
psql -d cairn_drill -tAc "SELECT left(twin,60) FROM event_clear LIMIT 2"
```

To time the ceremony at realistic scale, `scripts/measure_dr_restore.py` seeds a node, backs it up and
restores it; its procedure is `crates/cairn-node/results/RUNBOOK.md`.

## Current limitations

- **Not released for clinical use**, and the restore's time budget (10 minutes unattended) has been measured
  only on development hardware ([#512](https://github.com/cairn-ehr/cairn-ehr/issues/512)).
- **The ceremony has one more step than its paper counterpart**: the old recovery code is a separate prompt
  ([#512](https://github.com/cairn-ehr/cairn-ehr/issues/512)).
- **Exit 0 is a claim about records, not provisioning**: a medium with no clinical records whose export
  failed to apply can still exit 0 ([#613](https://github.com/cairn-ehr/cairn-ehr/issues/613)). Read the
  summary, not only the status.
- **Your own `pg_dump` or disk snapshot copies the vault's sealed keys**, which Cairn's backup deliberately
  leaves out. Exclude the `vault_*` tables or guard that copy like the live node.
- **Restoring a federated node** re-peers from empty; a whole-facility recovery procedure across several
  nodes is not yet written.
