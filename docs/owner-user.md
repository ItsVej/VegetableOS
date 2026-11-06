# Owner access and migration

New installs create the configured owner username, with fish, a home under
`/var/home`, wheel membership and passwordless sudo. Use `ssh <owner>@<node>` and
prefix privileged commands with `sudo`. An omitted username in old install media
means `owner`. Console passwords are optional; default accounts are password
locked and accept only SSH keys. Root's password is locked in all new installs.

For an existing installation, or a hub set up from generic media with `veg-node init --hub` (which keeps
legacy root key login until an owner exists), keep the current root SSH session open and run:

```sh
veg-node owner-user <name>
```

Workspace creation, start and deletion require this migration first: the control service uses
`ProtectHome=yes` and cannot read legacy root keys. Hub init retains root key login for recovery.

Run this as root on that node (or with sudo). It validates the name, creates the
owner account, copies root's public keys, installs and checks sudo policy, locks
root's password, validates SSH policy, removes root's authorized_keys and reloads
sshd. Empty key lists and system account collisions are refused. Rerunning the
same command is safe and uses the owner's keys if root's file is already gone.

Verify a second session as the owner and `sudo -n true` before closing recovery
access. Root SSH must then fail. The boot unit warns on console and journal while
an old install has not migrated and retains root key login for recovery. Never
remove the old key file manually before the owner path is verified. The T3
`veg-jump` account remains a restricted forwarding account, separate from host
operator access; guest credentials and passkey approvals are unchanged.

Bench checks still required: fresh installed boot, owner login, root login denial,
console password, reboot policy persistence, migration on an old hub, and T3
workspace forwarding after migration. No image or ISO build is part of this task.

Console passwords never enable SSH password or keyboard-interactive login.
Fedora must retain `UsePAM yes`: PAM permits SSH key login for an account whose
console password is locked. We retain the normal password lock rather than `*`
so an optional console password continues to work normally.

For key rotation, edit the owner's `~/.ssh/authorized_keys`, then rerun
`sudo veg-node owner-user <name>` on that machine. This re-syncs the root-owned
key copy used by veg-jump and adoption. Removed keys remain valid for veg-jump
until that sync; sync every affected host before considering rotation complete.

If neither SSH nor console login works, boot trusted live media and mount the
installed system. Repair `/etc/vegetableos/owner-user`, the owner's authorized_keys
and the managed SSH drop-ins; validate with the installed `sshd -t` before
rebooting. Restore SELinux labels on repaired files. Alternatively personalise
trusted install media with VEGCONFIG containing the chosen owner username and
public keys (and an optional console password), then reinstall with explicit disk
wipe consent. Reinstallation replaces local disk data; it does not undo external
actions. Keep the personalised VEGCONFIG media private and erase it after use.
