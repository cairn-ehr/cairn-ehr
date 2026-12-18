# Sync and maintenance

This page is for the person who keeps nodes running and talking to each other: pairing nodes, the two
sync daemons, the quarantine pen, the duplicate-check worker, upgrades, and moving misfiled entries that
the window cannot yet move.

> [!WARNING]
> Cairn is not yet released for clinical use. Use these steps to evaluate, train or test, never with real
> patients' records. See [the guide's front page](index.md).

## Two planes, two daemons

Nodes exchange two kinds of signed event, and each has its own daemon:

| Plane | What travels | Daemon | Transport |
|---|---|---|---|
| **Node plane** (federation) | who this node is, and which peers it trusts | `cairn-node serve` / `run` | TLS, pinned to each peer's key |
| **Clinical plane** | every clinical and identity event | `cairn-sync serve` / `run` | plain TCP, meant to run inside a WireGuard tunnel |

Both are append-only: syncing is a set union of signed events, checked by the receiving database. Neither
daemon merges anything.

## A login for the daemons

The daemons should connect as an unprivileged login, so that the database's own checks bind them. As the
owner:

```bash
cairn-node provision-runtime-role --role cairn_runtime
psql -d cairn -c "ALTER ROLE cairn_runtime PASSWORD '…'"
```

Then point the daemons at it. `cairn-node --key /var/lib/cairn/node.key status`, run as that login, should
say `db_floor ENFORCED`; `BYPASSABLE` means the login could write past the checks.

## Pairing nodes and node-plane sync

Peering is **mutual** ([ADR-0017](../spec/decisions/0017-federation-admission-sovereignty-peering-and-trust-anchors.md)):
each node adds the other, after a person on each side has checked the other's fingerprint.

```bash
# On node A: make a signed offer and send it to B's operator by any channel.
cairn-node --key /var/lib/cairn/node.key pair-offer
# On node B: accept it. It prints A's fingerprint and waits for you to type YES.
cairn-node --key /var/lib/cairn/node.key pair-accept '<the offer from A>'
```

Before typing `YES`, compare the fingerprint with the one A's operator reads to you from
`cairn-node identity` (by phone, in person: never from the same message as the offer). Then do the same
the other way round. `cairn-node peers` lists peers, active and revoked; `cairn-node unpeer <node_id>`
revokes one.

Run node-plane sync unattended with the runtime login:

```bash
cairn-node --key /var/lib/cairn/node.key run --listen 0.0.0.0:7843 --peer 10.8.0.2:7843 --interval-secs 5
```

`run` serves this node's node-plane events and pulls from the peer every few seconds, surviving dropped
links. `serve --listen …` only serves. A restored node re-peers from empty: its trust resets.

## Clinical-plane sync: `cairn-sync`

`cairn-sync` takes its connection only as `--conn` (it does not read `CAIRN_CONN`) and the node's key as
`--key` (default `node.key`; its custody key is read from `<key>.unwrap`). Use the runtime login.

```bash
# Installs the extension and the schema the daemon needs (a node set up with cairn-node init has them).
cairn-sync init --conn "$SYNC_CONN"

# Unattended: serve this node's clinical events, pull from one peer, log one JSON line per cycle.
cairn-sync run --conn "$SYNC_CONN" --key /var/lib/cairn/node.key \
    --listen 10.8.0.1:7844 --peer 10.8.0.2:7844 --peer-name clinic-b \
    --log /var/log/cairn/sync-clinic-b.jsonl
```

| Command | Purpose |
|---|---|
| `serve --conn … --listen HOST:PORT --key …` | serve only |
| `run … [--interval-ms N] [--page N] [--duration-s N]` | serve and pull on a loop (default every 2000 ms; `--duration-s 0`, the default, runs until stopped); it also re-checks events this build earlier admitted without being able to interpret them |
| `pull --conn … --peer HOST:PORT --peer-name NAME [--full]` | one pull; `--full` re-offers everything from the start |

Run it under a supervisor (systemd or launchd) with restart on failure, as for the terminal service in
[Setting up a node](admin-setting-up-a-node.md).

> [!WARNING]
> **`cairn-sync serve` (and `run`) ships clinical events to any puller that reaches its port.** It does not
> refuse an unknown puller; it only withholds custody. A peer you have paired with receives the keys that
> open sealed clinical bodies (such as medications); anyone else receives those bodies still sealed, but
> also the plain parts every event carries (which chart, what kind of event, when, signed by which key) and
> any event that is not sealed, such as demographics. The connection itself is not encrypted. Therefore:
>
> - run the clinical plane **only inside a WireGuard (or equivalent) tunnel** between peers, and bind
>   `--listen` to the tunnel's address, never to a LAN or public interface;
> - firewall the port so only peers can reach it;
> - `--conn` appears in the process list: keep the password out of it where you can, and run the daemon on a
>   machine no one else logs into.
>
> A test pins this behaviour on purpose (an unadmitted puller replicates events but gains no custody); see
> [ADR-0115](../spec/decisions/0115-a-patient-is-marked-synthetic-at-registration.md) for why a node-level
> refusal was withdrawn.

## The quarantine pen

An event that a node cannot accept is **penned**, never silently dropped, and the pull says so every cycle.

- **Clinical plane.** `cairn-sync quarantine --conn …` lists penned events with the peer, the reason and any
  retry error. Fix the cause (often: upgrade this node, or recover a key), then release them with
  `cairn-sync requeue --conn … --key /var/lib/cairn/node.key`. It exits **3** while rows are still held and
  **1** if the run itself failed. Rows it cannot release keep their key and wait for the next run.
- **Node plane.** `cairn-node quarantine` lists penned node-plane events, one JSON object per line.
  `cairn-node ack-quarantine <digest>` permanently excludes one: use it only when you are sure the event
  should never apply (for example, a second, different event reusing an id this node already holds).

Two read-only checks help here: `cairn-node deferred` lists events admitted but not yet understood by this
build (an upgrade makes them count), and `cairn-node event <id>` says whether this node holds a given event,
which is the check to make before repeating a write whose outcome was unclear. `cairn-node reproject`
(owner only) rebuilds the derived tables from the log after a fix.

## The duplicate-check worker

Cairn looks for duplicate charts after registration, so the front desk never has to. A separate program,
`cairn-matcher watch`, does it on each node. It never links anyone; it only proposes pairs for a human to
judge. In short:

- Run **exactly one** worker per node, under a supervisor, with a login granted `cairn_matcher`
  (see [Staff and roles](admin-staff-and-roles.md#the-duplicate-check-workers-login)).
- Start it from the repository root: `uv run --project matcher --extra pipeline cairn-matcher watch`
  (connection from the standard `PG*` variables or `--dsn`).
- Check that it keeps up: `cairn-node duplicate-check`, or `cairn-node duplicate-check --patient <uuid>` for
  one chart.

Everything else (statement timeouts, flags, systemd and launchd units, what a restore does to the queue) is
in [Running the duplicate check](../developers/running-the-duplicate-check.md).

## Updating a node

An upgrade disturbs no one who is working
([ADR-0111](../spec/decisions/0111-an-older-window-works-above-a-floor.md)). The database records a
**floor**: a window at or above it keeps working and shows *An update is waiting; it installs when this
terminal is next idle.* with an **Update now** button. A window below the floor finishes the chart in hand,
opens no other and registers nothing. A window only restarts into the program installed at its own path, and
only if that program fits the database.

1. Build the new release of every program from one checkout (see
   [Setting up a node](admin-setting-up-a-node.md)).
2. Install each program **beside** the old one, then rename over it. Never write over a running program:
   ```bash
   cp target/release/cairn-node /opt/cairn/bin/cairn-node.new && mv -f /opt/cairn/bin/cairn-node.new /opt/cairn/bin/cairn-node
   ```
3. As the owner, run `cairn-node provision-window-role --role cairn_window_login`, which upgrades the schema,
   then `cairn-node provision-terminal-service-role --role cairn_terminal_service_login`. While the schema
   replays it waits for each lock for 2 s at a time and names the sessions holding it; clinicians' presses
   keep working.
4. The terminal service notices the changed schema, exits with status 75, and its supervisor restarts it from
   the new program. Restart `cairn-sync` and the node-plane daemon yourself.
5. Install the new window program at each window's install path. Idle windows restart into it; a busy one
   shows the update line until **Update now** or the next idle moment.

The tested procedure, with every expected sentence, is `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §40.

### The signed release channel

Terminals are meant to follow their node by themselves
([ADR-0112](../spec/decisions/0112-a-terminal-follows-its-node.md)). The owner takes one release, signed
offline by the project's steward, into the node, and each Raspberry Pi terminal fetches its new window
through the gateway and installs it with a root-owned installer:

```bash
cairn-node release-intake /path/to/bundle.cbor --genesis-root /path/to/channel-root.cbor   # the first time
cairn-node release-intake /path/to/bundle.cbor                                             # after that
cairn-node release-status
```

**No release channel exists yet.** The channel's first trust file comes from the project's genesis ceremony
([#1182](https://github.com/cairn-ehr/cairn-ehr/issues/1182)), a human act that has not taken place, so
there is no bundle to take in. `cairn-gui/cairn-gui-tauri/results/RUNBOOK.md` §41 rehearses the whole path
with throwaway keys; none of those may ever touch a real node.

## Moving a misfiled entry at the console

When something was signed into the wrong chart, it is moved whole to the right one by a new event; nothing is
deleted, and the chart it leaves keeps a record of the move
([ADR-0118](../spec/decisions/0118-reattribution-moves-whole-statements-by-overlay.md)). From the window a
clinician can move a **note** and countersign a waiting move (see
[Moving a misfiled entry](moving-a-misfiled-entry.md)). **Allergy lines, "no known allergies" statements,
medication lines and demographic entries** can be moved only at the console for now.

```bash
cairn-node reattribute <any event of the entry> --to <correct chart> \
    --reason "Charted on the wrong patient" --basis misfiled --attester-key /home/drsmith/drsmith.key
cairn-node reattribution-pending [--chart <uuid>]
cairn-node reattribution-countersign --move <move id> --attester-key /home/records1/records1.key
cairn-node reattribution-withdraw --move <move id> --attester-key /home/drsmith/drsmith.key
```

The `--attester-key` is a person's key file from `enroll-human` (see
[Staff and roles](admin-staff-and-roles.md#key-files-for-console-commands)); its passphrase is prompted for,
or read from `CAIRN_ATTESTER_PASSPHRASE`. `--basis` is one of `misfiled` (the default), `wrong-chart`,
`wrong-mark`, `identity-theft`, `other`.

- **Moves at once:** your own entry, recorded in the last 24 hours, between two charts on the same side of the
  training line, with no dispute open on either, on any basis but identity theft (a medication line only if
  no dose is recorded as given).
- **Waits for a countersignature** from a second person holding the countersigner right
  ([ADR-0119](../spec/decisions/0119-reattribution-tier-3-is-the-two-person-rule.md)): everything else,
  including every demographic entry. Nothing moves until it is given; the mover can withdraw meanwhile, and a
  countersigner who declines withdraws it too. The database refuses an unsafe countersignature in its own words.
- **Medication lines:** a line reconciled with another must be separated first (`medication-separate`). A
  line with a dose recorded as given needs `--dose-received-by destination` and a countersignature; with
  `source` or `unknown` the move is refused and the line stays where it is.

Moving an entry shows it to everyone who can read the destination chart, and it takes that chart's
chart-wide sensitivity grade.

## Current limitations

- **Not released for clinical use.** Nothing ships to a clinic until repeated whole-project review cycles pass.
- **The clinical-plane daemon is still the proof-of-concept daemon**: plain TCP, no refusal of unknown pullers,
  `--conn` only on the command line (see the warning above).
- **Staff do not travel between nodes.** The vault and the registry of signers are node-local, and a peer's
  clinician-signed events are currently held in the pen
  ([#1239](https://github.com/cairn-ehr/cairn-ehr/issues/1239)). A leaked, unrepudiated old key could still
  inject events through a peer or a medium.
- **No release channel** until the genesis ceremony
  ([#1182](https://github.com/cairn-ehr/cairn-ehr/issues/1182)); updates are installed by hand.
- **Keep every program on a node at the same build**: an older binary of the same schema generation can undo
  an in-place fix ([#1228](https://github.com/cairn-ehr/cairn-ehr/issues/1228)).
- **Allergy, medication and demographic entries move only at the console** until the window learns them
  ([#1302](https://github.com/cairn-ehr/cairn-ehr/issues/1302)); a note wrong for every patient still cannot
  be retracted.
