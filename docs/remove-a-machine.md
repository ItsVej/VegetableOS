# Remove a machine

For a machine you sold, that broke, or that you no longer need. It works whether
the machine is on or off.

1. In Canopy, open **Machines** and choose the machine.
2. Choose **Remove garlic from the fleet**.
3. Review it in **Approvals** and approve with your passkey.

The machine leaves Canopy and the hub stops accepting it at once. A new
certificate does not help it, and it cannot come back without your passkey. Its
name is free for another machine.

Its workspaces stay on its disk. A machine you removed keeps running them until
you turn it off. Canopy no longer shows them and the hub no longer gives them
models.

**Erase the disk before you sell the machine or give it away.** It holds your work,
the sign-ins in its workspaces, and the SSH key that all your workspaces share. The
hub cannot erase it for you. Someone who has that key and is on your network could
sign in to your other workspaces.

You cannot remove the hub this way. If its disk died, see
[When the hub is down](when-the-hub-is-down.md#its-disk-died). If you ever rebuild
the hub from a recovery copy made before you removed a machine, remove that
machine again.

## Let a machine back in

The hub stops accepting a machine that was off for one to three months, and it does
not know one that joined after the recovery copy it was rebuilt from. You do not
need to install either again. Leave it on. Within a few minutes Canopy shows it as
**Wants to come back**.

1. In Canopy, open **Machines** and choose the machine.
2. Choose **Let garlic back in**.
3. Review it in **Approvals** and approve with your passkey. The model and the disk
   shown there are what the machine says about itself.

It is online again within a minute or so, with its workspaces.

**Did you [replace a lost passkey](owner-authorisation.md#i-lost-my-passkey) while it
was away?** It may still trust the lost one, and Canopy cannot see that. Run
`veg owner recover --finish` once it is back.

A machine you removed asks the same while it is on. It gets nothing until you approve.
If you sold it or do not recognise it, leave it. It disappears from the list a few
minutes after it is turned off.

If another machine has taken its name, remove that machine first.

### It does not ask

Both the hub and the machine need a release that has this. The hub cannot update a
machine that it does not accept, so update the hub in Canopy first. `sudo bootc status`
on the hub then shows the image it runs, ending in `@sha256:…`. Sign in to the machine
with your SSH key, or with a screen and keyboard, and give it the same image:

```sh
sudo bootc switch IMAGE-FROM-THE-HUB
sudo systemctl reboot
```
