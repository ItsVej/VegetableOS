# Node ledger migration

The node's writers open the ledger only per operation. A quiet node can retain an
older schema after an OS upgrade, while the broker migrates its separate ledger
on startup.

The enabled `vegetableos-ledger-migrate.service` runs
`veg-node ledger migrate` at boot, before Vej exporter timers, nightly export,
node control/tenant sockets and fleet telemetry. The control and tenant sockets and fleet agent use `Wants=` plus `After=` so
a migration failure does not disconnect control or telemetry. Export services
use `Requires=` plus `After=` because their only job needs ledger data. It uses `Ledger::open_owned` with root ownership, the
same security checks, bounded SQLite lock wait and immediate migration
transaction as node writers. It preserves records, serializes with concurrent
writers, and is safe to repeat. A newer schema logs a clear skip and exits
successfully without modifying the ledger, so rolling back keeps the node reachable.
Other failures fail the migration unit; sockets and telemetry remain reachable.
Ledger reads still refuse unsupported schemas.

Read-only consumers never migrate. Older schemas return the closed status
“ledger not yet migrated; run sudo veg-node ledger migrate on the ledger host”.
Fleet queries return that error; nightly exports report it in source coverage;
telemetry logs it and omits completions. Vej logs it and skips the cycle
successfully, without advancing its cursor. Newer schemas remain refused.

For an already running host after installing the updated binary and units:

```sh
sudo systemctl daemon-reload
sudo systemctl start vegetableos-ledger-migrate.service
sudo systemctl start vegetableos-vej-export@node.service
```

The migration command is host-local administration, not a node control operation;
the node control grammar and its hash are unchanged.
