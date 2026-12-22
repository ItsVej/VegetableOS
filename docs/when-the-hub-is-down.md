# When the hub is down

Workspaces on other machines keep running, but models, Canopy and approvals go
through the hub.

- **It hung or crashed.** It restarts itself, usually within two minutes. You do
  not need to do anything.
- **It is still silent after five minutes.** Every machine that can reach the
  internet, the hub's own included, sends "Your hub is not answering" to your
  phone. Check the hub's power and network cable. If both are fine, turn it off
  and on. If Canopy still works, the hub works and another machine has lost its
  connection to it.
- **It answers again.** You get "Your hub is back".

You only get these messages on devices where you turned on notifications in
Canopy. A second machine covers a hub that loses power. Nothing can reach your
phone while the internet connection they share is down; the message follows when
it returns, if the hub is still silent.

The hub prepares the messages in advance, encrypted for your device, and they
expire within a day. The machines holding them never receive a notification key.
Until then, a compromised machine could repeat them or send your device a message
it cannot read, which shows as "Fleet needs attention".

## Its disk died

Every hour, and whenever a machine joins, the hub locks a copy of what makes it
your hub, and every other machine keeps the latest one. Your recovery code opens
it. You got that code when you made the installer; Canopy shows under **Settings →
Safety & account** whether copies are being kept.

Replace the disk, or take another machine with a blank one. Then, on the computer
with the `veg` command:

```sh
veg recover stick --from lode@192.168.1.20 --out hub.iso
```

`--from` is any other machine in the fleet, reached with your SSH key, or a copy
you downloaded from Canopy. The command downloads the installer and asks for the recovery code. Write
`hub.iso` to a USB stick and start the new hub from it. It takes over by itself
within minutes: same address, same passkey, and the other machines reconnect with
their workspaces as they were. Delete `hub.iso` and scrub the stick afterwards
(`veg iso scrub`): both can become your hub.

A disk that is not blank is left alone: the installer stops and lists the disks it
found. Make the stick again with `--wipe-disk <serial>` for the one to erase.

What does not come back:

- **Workspaces that lived on the hub itself.** Push your work to Git.
- **Model sign-ins.** They never leave the hub. Connect them again under
  **Models**.
- **Changes since the copy was made**, usually a minute or two. Canopy shows a
  machine that joined after it as **Wants to come back** within a few minutes.
  [Let it back in](remove-a-machine.md#let-a-machine-back-in) with your passkey; its
  workspaces are still there. A machine that you removed after it is back; remove it
  once more. If you replaced your passkey after it, run
  [`veg owner recover`](owner-authorisation.md#i-lost-my-passkey).
- **The hub's SSH key.** Your computer still knows the old one and refuses the new hub.
  Run the `ssh-keygen -R` line that `veg recover stick` printed, once.
- **The hub's console password.** Sign in with your SSH key and set a new one.
- Usage history and notifications you had already dismissed.

Never start the old hub again with its old disk. Two hubs would compete for the
same address.

**No recovery code, or you lost it?** While the hub still works, run
`veg recover code` for a new one. Copies made from then on open with the new code
only.
