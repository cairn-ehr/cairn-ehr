# Setting up a node

This page is for the person who installs Cairn for a clinic: it takes you from an empty machine to a
node whose window a clinician can sign in to. You should be comfortable with Linux, PostgreSQL and a
terminal; you do not need to know Cairn's internals.

> [!WARNING]
> Cairn is not yet released for clinical use. Set it up to evaluate, train or test, never to hold real
> patients' records. See [the guide's front page](index.md).

## What a node is

A Cairn **node** is one clinic's copy of the record. On one machine it is four things:

| Part | What it does |
|---|---|
| A **PostgreSQL ≥ 18** database | Holds every event and enforces the safety rules itself, so no client can bypass them ([ADR-0001](../spec/decisions/0001-fat-postgres-thin-daemon.md)). |
| The **`cairn_pgx`** extension | Runs inside PostgreSQL: checks signatures and opens sealed clinical text. |
| **`cairn-node`** | The node's command line: provisioning, backups, staff and site settings, and the long-running *terminal service*. |
| The **window** (`cairn-gui-tauri`) | The clinicians' program. It holds no node key and connects with a login of its own. |

A node that shares records with other nodes also runs `cairn-sync`; see
[Sync and maintenance](admin-sync-and-maintenance.md). For the ideas behind all this, read
[Key ideas](key-ideas.md).

## Prerequisites

- PostgreSQL 18 or later, with its server development files (`pg_config`), on the node's machine.
- The toolchains to build from source: rustup, `cargo-pgrx` at the pinned version, and on Linux the
  WebKit/GTK development libraries for the window. The exact list and versions are in
  [Getting started §1](../developers/getting-started.md#1-prerequisites); follow it rather than a list
  copied here.
- A PostgreSQL login that is a **database superuser**. This guide calls it the **owner**. Some steps
  read the server's access rules, which only a superuser may do.

> [!IMPORTANT]
> Use one checkout for every program on a node. The window and the terminal service refuse a database
> prepared by a different build ("prepared by a different build"), and an older binary can undo a fix a
> newer one made ([#1228](https://github.com/cairn-ehr/cairn-ehr/issues/1228)).

## 1. Build from source

```bash
git clone https://github.com/cairn-ehr/cairn-ehr.git
cd cairn-ehr
cargo build --release -p cairn-node -p cairn-sync
cargo build --release --manifest-path cairn-gui/Cargo.toml -p cairn-gui-tauri
```

The programs land in `target/release/` and `cairn-gui/target/release/`. Copy them to an install
directory of their own (for example `/opt/cairn/bin`) rather than running them from `target/`; the
update mechanism replaces a program at the path it runs from (see
[Sync and maintenance](admin-sync-and-maintenance.md#updating-a-node)).

Build and install the `cairn_pgx` extension into the same PostgreSQL 18 the node will use, as
[Getting started §4](../developers/getting-started.md#4-the-in-database-extension-cairn_pgx) describes
(`cargo pgrx init --pg18 …`, then `cargo pgrx install` in `extensions/cairn_pgx`). Point it at the
PostgreSQL 18 `pg_config`, not whichever `pg_config` happens to be first on `PATH`.

## 2. A cluster that trusts no one

Every rule in `pg_hba.conf` must ask for a password with `scram-sha-256`. The window's provisioning step
**refuses** a server where any rule (including one in an included file) says `trust`, naming the file and
line, and it refuses rules edited since the server last loaded them. A `trust` rule would let anyone on
the machine connect as any login, the window's included, with no password.

For a new cluster, set the owner's password and the method before the first start:

```bash
initdb -D /var/lib/cairn/pgdata -U cairn_owner --auth=scram-sha-256 --pwfile=/root/owner.pw \
    -E UTF8 --locale=C.UTF-8
```

For an existing cluster, change every `trust` (and `md5`) line to `scram-sha-256`, make sure each login's
password was set under SCRAM, and reload the server.

Create the database in UTF-8 (`cairn-node` refuses any other encoding) and install the extension:

```bash
createdb -E UTF8 --locale=C.UTF-8 -T template0 cairn
psql -d cairn -c "CREATE EXTENSION IF NOT EXISTS cairn_pgx"
```

> [!WARNING]
> **Check the server's logging settings before anyone signs in.** A clinician's passphrase and a sealed key
> travel as statement parameters, and PostgreSQL can write those into its log. The query to run and the
> safe values are in `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §16 (*Statement logging can write a
> passphrase…*). PostgreSQL's defaults are safe.

## 3. Provision the node: `cairn-node init`

`cairn-node` takes two global options, **before** the subcommand: the connection (`--conn`, or the
`CAIRN_CONN` environment variable) and the node key's path (`--key`, default `node.key` in the current
directory). Use an absolute key path and the same one for every command: backup health and other files
are kept beside it. Pass connection strings through `CAIRN_CONN`, not `--conn`, on any machine where
other accounts can list processes.

```bash
export CAIRN_CONN="host=127.0.0.1 port=5432 user=cairn_owner password=… dbname=cairn"
cairn-node --key /var/lib/cairn/node.key init --name clinic-a --address clinic-a.lan:7843
cairn-node --key /var/lib/cairn/node.key status
```

`init` loads the schema, mints the node's signing key and its separate custody (unwrap) key, sealed under
an **operational passphrase** you choose (prompted for, or taken from `CAIRN_KEY_PASSPHRASE`), and prints
a **recovery code** once. Write the recovery code on paper and store it off-site: it is the only way back
from a dead disk (see [Backup and recovery](admin-backup-and-recovery.md)). `--address` is the address
other nodes will reach this node on (port 7843 is `cairn-node serve`'s default).

`--insecure-plaintext` writes the keys unsealed with no recovery code. Use it only on a throwaway test
node.

`status` prints the node's honest state: peers, key health and backup health. Run it whenever you are
unsure what a node holds.

## 4. The window's own login: `provision-window-role`

The window never connects as the owner ([ADR-0084](../spec/decisions/0084-the-window-never-holds-the-owners-keys.md)).
With the owner's connection, create its login:

```bash
export CAIRN_WINDOW_DB_PASSWORD='…'    # no spaces or quotes: it goes into a connection string
cairn-node --key /var/lib/cairn/node.key provision-window-role --role cairn_window_login
```

This is also the **upgrade step**: it loads or upgrades the schema, which the window never does. Re-run it
after installing every new build. The password reaches the server only as a SCRAM verifier; without the
variable, a new login's password is prompted for.

## 5. The first superuser and the terminal passphrase

Before anyone can sign in, the key vault needs its first **superuser** and the terminal-unlock
passphrase. Both are console commands, described in [Staff and roles](admin-staff-and-roles.md#the-first-superuser).

## 6. The terminal service

The window holds no node key, so the two acts the node itself signs (registering a patient, and putting an
abandoned note draft into the record) run in `cairn-node terminal-service` on the database's machine
([ADR-0109](../spec/decisions/0109-the-terminal-service-and-the-keyless-window.md)). Without it, pressing
*Register* waits about 10 s and then says the service did not answer.

Give the service its own login, with the owner's connection:

```bash
export CAIRN_TERMINAL_SERVICE_DB_PASSWORD='…'   # no spaces, quotes, & or <
cairn-node --key /var/lib/cairn/node.key provision-terminal-service-role --role cairn_terminal_service_login
```

Run it under a supervisor that restarts it on failure. It never prompts, so a sealed key needs
`CAIRN_KEY_PASSPHRASE` in its environment. It exits with an error if its first connection fails, and with
status 75 when an upgrade changes the schema, so that the supervisor restarts it from the new program. On
Linux, a system unit with an environment file readable by its owner only (mode 0600):

```ini
# /etc/systemd/system/cairn-terminal-service.service
[Unit]
Description=Cairn terminal service

[Service]
User=cairn
EnvironmentFile=/etc/cairn/terminal-service.env
ExecStart=/opt/cairn/bin/cairn-node --key /var/lib/cairn/node.key terminal-service
Restart=on-failure
RestartSec=1

[Install]
WantedBy=multi-user.target
```

```bash
# /etc/cairn/terminal-service.env (mode 0600)
CAIRN_CONN=host=127.0.0.1 port=5432 user=cairn_terminal_service_login password=… dbname=cairn
CAIRN_KEY_PASSPHRASE=…
```

Its log should say `terminal service running`. The tested user-unit and macOS `launchd` versions, and a
checklist that proves the restart works, are in `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §38.

> [!NOTE]
> Keeping the operational passphrase in a file next to the key is the price of an unattended service:
> anyone who can read both files holds the node's signing identity. Protect the file as you protect the key.

## 7. Launch the window

On the node's own machine, give the window its login through the environment:

```bash
CAIRN_CONN="host=127.0.0.1 port=5432 user=cairn_window_login password=… dbname=cairn" \
    /opt/cairn/bin/cairn-gui-tauri
```

| Option | Meaning |
|---|---|
| `--key-hold-seconds N` | How long a clinician's key stays held after an act (0, the default, is a shared terminal; at most 900). |
| `--idle-lock-minutes N` | Re-lock after this many idle minutes (1 to 240, default 15). |
| `--patient <uuid>` | Open straight onto one chart instead of the patient search. |

The window refuses a database on another machine (it would send passphrases and keys in clear), a database
prepared by another build, and, for every signature, a login with more access than a window may have.
Each refusal says which. Signing in is described in [Signing in](signing-in.md).

**Trying the window with no database.** `--mock` runs it on sample data: nothing is written anywhere, there
is no lock screen and no vault, clinical writes are refused, and a registered patient exists only until
the window closes.

```bash
cd cairn-gui
cargo run -p cairn-gui-tauri -- --mock
```

## 8. Terminals on other machines

A window on another machine of the clinic's network reaches the node only through a **gateway** inside the
terminal service, over TLS pinned in both directions; PostgreSQL itself keeps listening only on its own
machine ([ADR-0110](../spec/decisions/0110-the-pinned-terminal-gateway.md)). In outline:

1. As the owner, check the access rules and record the route; note the fingerprint it prints:
   `cairn-node --key /var/lib/cairn/node.key gateway-setup --upstream 127.0.0.1:5432`
2. Add `--gateway-listen 0.0.0.0:5433` after `terminal-service` in the service's command line and restart it.
3. At the terminal, the first launch takes the node's fingerprint, **typed** as you read it out:
   `CAIRN_CONN="host=<node> port=5433 user=cairn_window_login password=… dbname=cairn" cairn-gui-tauri --terminal-dir <dir> --node-fingerprint <fingerprint>`.
   It is refused as "not admitted" and shows the terminal's own fingerprint.
4. At the node, as the owner: `cairn-node list-terminals`, then
   `cairn-node admit-terminal <terminal fingerprint> --label "ward desk"`.
   `cairn-node revoke-terminal <fingerprint>` ends a terminal for good: its open sessions close within 2 s.

On a Raspberry Pi terminal, `packaging/terminal/install.sh` sets up a kiosk and an installer that keeps the
window in step with the node ([ADR-0112](../spec/decisions/0112-a-terminal-follows-its-node.md)); its
`README.md` in that folder explains each file. The full ceremony, with every expected sentence, is in
`cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §39 and §41.

> [!WARNING]
> **Do not deploy remote terminals at a real site yet.** The gateway must not ship to a site before the
> release channel exists, which waits on the project's genesis ceremony
> ([#1182](https://github.com/cairn-ehr/cairn-ehr/issues/1182)). Until then a facility has one usable
> terminal: the one on the database's machine.

## 9. A node for training: synthetic patients

Cairn marks the **patient**, not the node, as invented
([ADR-0115](../spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md)). A training chart lives
beside real ones, the way a dummy chart stamped TRAINING sits in the real trolley. The mark is set at
registration, lasts for the chart's whole life, cannot be changed, and the database refuses any link
between a synthetic chart and a real one. Everything recorded on the chart is synthetic because the chart
is.

- In the window, press **Register a training patient instead…** on the front door. A band reading
  *SYNTHETIC PATIENT — not a real person* stays above the chart.
- At the console, with the owner's connection:
  `cairn-node --key /var/lib/cairn/node.key patient-register --synthetic --name "…" --birth-date 1980-04-02`,
  or `cairn-node --key /var/lib/cairn/node.key register-john-doe --synthetic` for an invented
  unidentified patient. Both sign with the node key.
- To load an invented cohort in bulk, `scripts/import_synthetic_cohort.py` reads a SyntheticHealthData
  `cohort.sqlite` and registers every patient with `--synthetic`. Its header is its runbook; read it
  first. It connects as the owner.

There is no node-wide "training node" switch: that idea ([ADR-0114](../spec/decisions/0114-a-node-says-at-genesis-that-its-data-is-invented.md))
was withdrawn before it was built. Synthetic charts are **not** barred from sync; they replicate like any
other chart.

## Current limitations

- **Not released for clinical use.** Nothing ships to a clinic until repeated whole-project review cycles
  pass.
- **One usable terminal per facility** until the remote-terminal gateway ships, after the genesis ceremony
  ([#1182](https://github.com/cairn-ehr/cairn-ehr/issues/1182)).
- **No packaged install.** Everything is built from source; a Cairn-installed PostgreSQL is still being
  designed ([#910](https://github.com/cairn-ehr/cairn-ehr/issues/910)).
- **The Pi packaging has not yet run on a real Pi**; `packaging/terminal/README.md` says so.
- **`cairn-node`'s clinical commands run only as the owner** today
  ([#1216](https://github.com/cairn-ehr/cairn-ehr/issues/1216)).
- **An older window shows a synthetic chart as real**, and charts loaded before the mark existed are
  unmarked.
