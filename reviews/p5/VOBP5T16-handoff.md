# VOBP5T16 handoff

## Round 7 remediation

- Only new hub blocks and resume files opt in to the sudo invoking user's
  ownership. Existing files and rollback copies retain their original owner.
  Plain output preparation never transfers a file to the sudo user.
- Sudo setup prints the SSH alias and tells the owner to add it to their normal
  user's `~/.ssh/config`. It neither reads nor writes the SSH config nor creates
  `.ssh`. Non-sudo behavior is unchanged.
- A version 1 config with `--fleet` is refused before setup; there is no upgrade.
  Drop `--fleet` for a single-machine stick, or create a fleet profile with
  `veg iso personalize --fleet` without `--config`.
- Both flagged and guided paths check config size before setup, including a
  maximum-size placeholder hub block, verification and bootstrap metadata.
  Input, output and device checks precede setup. Device capacity uses the input
  ISO size because personalization replaces a fixed-size partition in place;
  the existing byte-preservation test confirms the finished size is identical.
- Regression tests cover owner selection without privileged chown, sudo SSH
  output without directory creation, and an at-limit config refusing setup.

## PR text

First-run setup provisions Cloudflare inline when a hub profile lacks its hub
block. Private output publication and rollback preserve existing file owners;
new hub and resume files use the sudo invoking user. Under sudo, the SSH alias
is printed for manual addition to the owner's SSH config.

Version 1 profiles remain single-machine profiles. `--fleet --config <v1>`
fails early with instructions to drop `--fleet` for a single-machine stick, or
create a fleet profile with `veg iso personalize --fleet` without `--config`.
There is no automatic version 1 to version 2 conversion. Media preflight reserves
space for the largest setup-produced hub block and bootstrap metadata before
any Cloudflare resource is created.

```mermaid
flowchart LR
    Profile[Validate profile and worst-case size] --> Local[Check ISO and destination]
    Local --> Setup[Inline Cloudflare setup]
    Setup --> Private[Publish private hub and resume outputs]
    Private --> Media[Write and verify personalised media]
    Setup --> SSH[Under sudo print SSH alias for owner]
```

Validation runs locally on `db-xps-02` in the assigned worktree, with
`CARGO_INCREMENTAL=0`: `mise run check` **passed** (94.15 seconds) and
`mise run deny` **passed**. CLI regression suite: 122 passed, 2 ignored.
No privileged ownership change, SSH, credential access or external write is
part of this remediation.
