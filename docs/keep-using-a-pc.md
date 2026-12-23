# Add a PC you keep using

VegetableOS can run in a virtual machine on a PC with Linux. The PC keeps its own system, files and programs. You create
workspaces on it like on any other machine.

To give a whole PC to VegetableOS instead, use a stick: [add more PCs](install.md#add-more-pcs).

## What the PC needs

- Linux with systemd: Arch, Debian, Ubuntu, Fedora, or a system based on one of them
- An Intel or AMD processor with virtualisation turned on
- 16 GB of memory or more, and 59 GB of free disk space
- Its own Wi-Fi or cable, on the same network as your hub
- SSH from your computer, as someone who may use `sudo`

## Add it

On the computer where you set up your hub:

```sh
./veg machine add my-laptop
```

`my-laptop` is what you type after `ssh`. For that computer itself, leave the name out.

If you were given a folder with `veg` and a release in it, run `veg` in that folder. It then copies the installer to the
PC over SSH, and neither of them downloads anything.

The command first shows how much memory and disk it will use, and changes nothing until you agree. It then installs
VegetableOS, which takes about 15 minutes. You can close the terminal: the PC continues by itself, and the same command
shows how far it is. At the end you get a link. Open it on your phone or computer, choose a name and approve with your
passkey.

The virtual machine uses at most half of the PC's memory and processor. Choose another amount with `--memory 8`.
Running the command again with another amount changes it, and restarts the machine. That also brings the program on the PC
up to the release of your `veg`.

## Later

- `./veg machine status my-laptop` shows what it does and how much it uses.
- `./veg machine remove my-laptop` erases it with every workspace on it. The PC's own system and files stay. Then
  [remove the machine in Canopy](remove-a-machine.md) too.
- On the PC, `sudo systemctl stop vegetableos-machine` turns it off until the PC restarts.
- If your hub got another address, run `./veg machine add my-laptop` again. A fixed address in your router avoids this.

## Good to know

- **When the PC sleeps, its workspaces stop.** They continue within seconds after it wakes. You get no message on your
  phone about it.
- **Agents cannot reach the PC itself**: not its files, not its programs, not its containers. They can use the internet
  and the network the PC is on, also when that is someone else's.
- **Other machines cannot reach the workspaces on it.** Workspaces on this PC can open SSH to those on your other
  machines, but not the other way around. Canopy, T3 Code and your phone reach them as usual.
- **If something on the PC clears all firewall rules**, the machine loses its network within seconds, shuts down and
  comes back behind new rules.
- **Whoever is root on the PC can read the workspaces on it**, and so can anyone with its disk if that is not encrypted.
- **The disk is shared.** When less than 5 GB is free, the machine pauses. It continues by itself above 8 GB.
- **With a VPN that takes all traffic**, workspaces have no internet. They never get into the VPN.
- **Shutting down the PC can take up to three minutes**, because the machine in it shuts down first.
- **It does not warn you when the hub is down.** Any other machine does.
- **Updates come through Canopy**, as for every machine. QEMU, the wall around it, gets its updates from the PC's own
  system, and uses them after the next restart.

## Its recovery copy

This machine also keeps the locked copy that can [replace your hub](when-the-hub-is-down.md#its-disk-died). It answers
SSH only from the PC itself. Add this to `~/.ssh/config`, and use
`--from owner@my-laptop-vegetableos`:

```
Host my-laptop-vegetableos
    HostName 127.0.0.1
    Port 4722
    ProxyJump my-laptop
```
