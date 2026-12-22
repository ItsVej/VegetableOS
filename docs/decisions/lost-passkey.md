# A lost passkey can be replaced with the owner's SSH key

Decided 2026-12-22. This replaces the earlier choice to offer "no unsigned
rotation escape hatch", under which a lost passkey left the fleet without an owner
until every machine was reinstalled.

## Decision

`veg owner recover` runs on the owner's computer. Over the owner's SSH, root on
the hub accepts one new setup code. The owner enters it on the existing setup page
in Canopy and registers a new passkey there. The command then takes that public
passkey to every machine, again over the owner's SSH, and root on each machine
pins it.

Root on a machine, reached with the owner's SSH key or at the console, already
pins the first owner and can change anything on it. The command makes that
authority usable. It adds none.

## What holds

- Each machine changes its own pin in one transaction, only for the same Canopy
  address. The hub cannot do it for a member: the root commands are not in the
  control socket's grammar, the relay, the fleet MCP or the tenant MCP.
- The authorization database stays. Used approvals stay used, and nothing the lost
  passkey signed is accepted afterwards. The lost passkey moves to the history of
  replaced ones, and a machine never accepts one of those again.
- Only the hash of the setup code leaves the owner's computer. The code replaces
  exactly the passkey that was pinned when root accepted it, so it works once. It
  lasts 15 minutes and five wrong tries lock it. It allows one registration of its
  own. While the code is open the hub refuses an ordinary replacement, so whoever has
  the lost passkey cannot choose the next one there.
- The hub's web process restarts from the read-only image before it sees the code,
  and all owner sessions end when the new passkey is registered. A sign-in with
  the lost passkey that was still being checked opens none.
- A saved address may belong to another machine by now. Each machine is told which
  one is meant and refuses, before it changes anything, if it is not that one. This
  also holds for an address given with `--machine`: it must be a machine that the
  hub lists.
- The hub's web process keeps that list. The command accepts only well-formed IDs
  from it and sends them as data, never as part of a command line.
- Each attempt is written to `/var/lib/vegetableos/authorization/break-glass.jsonl`
  and the journal before anything changes.

## What an attacker can do

| Attacker has | Can | Cannot |
| --- | --- | --- |
| Only the hub's web process | Interfere while the owner is recovering: it serves the page and sees the code, so it could register a passkey of its own | Start a recovery, or change a pin at any other time |
| Only the owner's Cloudflare Access sign-in | Use up the five tries during those 15 minutes; run the command again | Start a recovery or register a passkey without the code |
| Only one member | Change what that member itself trusts, as before | Change the hub or another member |
| The lost passkey | Approve until the machine it asks has been changed | Approve anything there afterwards |
| The owner's SSH key | Replace the owner | It could already do so: this key is root everywhere |

The first row is the risk that the first setup already carries, for the same
reason: a browser only offers a passkey to the page at the fleet's own address.
Restarting the hub's process first removes anything that lived only in its memory.
If the hub may be compromised, reinstall it first.

## Not chosen

- **Also asking for the recovery code.** It opens a copy of the hub. Members do not
  know it, and an owner who lost both would be stuck again.
- **Letting the hub pass the new passkey on.** That would make the hub an authority
  over the owner's identity.
