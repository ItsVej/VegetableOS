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
