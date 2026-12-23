# Install VegetableOS

This takes one spare PC from nothing to a coding agent at work in its own workspace.

## What you need

- **A spare PC** with an x86-64 processor (Intel or AMD) and a drive of **120 GB** or more. 16 GB of memory or
  more is comfortable. Installing erases a whole drive, so copy off anything you want to keep.
- **A network cable** to your router. Wi-Fi works too.
- **A USB stick** of **8 GB** or more. It is erased as well.
- **Your own computer**, with Linux (x86-64) or an Apple silicon Mac, OpenSSH and 15 GB of free space.
- **A domain on Cloudflare**, with [Zero Trust](https://developers.cloudflare.com/cloudflare-one/setup/)
  turned on for that account. This is how you reach your PC from anywhere, and it keeps everyone else out.
- **A ChatGPT subscription** and [T3 Code](https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md) to
  work with an agent. You can connect [other models](fleet-models.md) later.

## 1. Make your installer

Open a terminal on your own computer. On Linux:

```sh
mkdir vegetableos && cd vegetableos
curl -fLo veg https://github.com/ItsVej/VegetableOS/releases/latest/download/veg-x86_64-unknown-linux-musl
chmod +x veg
./veg iso personalize
```

On a Mac:

```sh
mkdir vegetableos && cd vegetableos
curl -fLo veg https://github.com/ItsVej/VegetableOS/releases/latest/download/veg-aarch64-apple-darwin
chmod +x veg
./veg iso personalize
```

If `curl` says 404, there is no public release yet: [build the installer yourself](dev-bench.md#build-the-installer-yourself).

`veg` downloads the installer (about 7 GB), checks its signature, and then asks a few questions. Enter accepts
the suggestion. These need a decision:

- **How many PCs?** `1`. You can add more at any time.
- **Your SSH keys.** Choose **Create dedicated owner key** if you are not sure.
- **Console password.** Choose one and keep it. It lets you sign in at the PC itself when the network does not work.
- **Which drive may the installer erase?** For a PC that has been used before, choose **The largest internal SSD**
  and type `ERASE`. For a new, empty drive, keep **Only an empty drive**.
- **Cloudflare.** Open the link, check the permissions against the list, create the token and paste it.
- **Add this block to `~/.ssh/config` when setup succeeds?** Yes. `veg` reaches your hub through it.

**It worked when** you see "Your installer is ready", followed by two codes that are shown only once:

- the **setup code**, for signing in the first time;
- the **recovery code**, which opens the recovery copy that you download in step 5. Together they bring your setup back
  if the PC's disk dies. Keep the code somewhere other than this PC.

Now delete the API token in Cloudflare; it is not needed again. Keep the `vegetableos` folder private.

## 2. Write the USB stick

Write the file that `veg` named, normally `vegetableos.iso`, to the stick with a disk imager that copies the image as it is, such as balenaEtcher. Ventoy
does not work.

Or use `dd`. Find the stick by its size, and check the name twice: everything on it is lost. On Linux:

```sh
lsblk -o PATH,SIZE,MODEL,TRAN
sudo umount /dev/sdX?*
sudo dd if=vegetableos.iso of=/dev/sdX bs=4M conv=fsync status=progress
```

On a Mac, where `dd` says nothing until it is done; press Ctrl-T to see how far it is:

```sh
diskutil list external
diskutil unmountDisk /dev/diskN
sudo dd if=vegetableos.iso of=/dev/rdiskN bs=4m
```

**It worked when** the imager or `dd` ends without an error.

## 3. Install the PC

1. Connect the network cable and unplug other USB and Thunderbolt drives.
2. In the PC's firmware setup (often F2 or Del while it starts), turn **Secure Boot off** and
   **virtualisation on** (Intel VT-x or AMD SVM), and start in **UEFI** mode.
3. Start the PC from the stick (often F12 shows the boot menu). It shows the drive it chose and installs by itself.
   That takes a while, longer with a slow stick. The screen counts the minutes. Do not turn the PC off.
4. When the PC has turned itself off, remove the stick and turn the PC on again.

**It worked when** the PC's screen shows the address of Canopy, `https://vegos.` followed by your domain. If something
stops, the screen says what happened and what to do.

## 4. Sign in to Canopy

Open that address on your own computer. Sign in with the code Cloudflare emails you, enter your **setup code**, and
choose **Create your passkey**. From now on the passkey is how you approve changes.

**It worked when** you see your PC in Canopy.

## 5. Keep a recovery copy

With one PC, nothing else holds a copy of your setup. In Canopy, open **Settings → Safety** and choose **Download the
encrypted copy**. The first copy appears a few minutes after you signed in, so wait for it. Keep it off this PC. Only the
recovery code from step 1 opens it.

The copy brings back your address, your passkey and your list of PCs
[if the PC's disk dies](when-the-hub-is-down.md#its-disk-died). **It does not hold your workspaces.** Push your work to
Git.

**It worked when** you have the file `vegetableos-hub.recovery` and the recovery code, both somewhere else than on this PC.

## 6. Start a workspace

Canopy's first page shows **Three steps to your first agent**:

1. **Connect a model account.** Choose **Connect an account**, then **Connect ChatGPT**, and sign in. Then choose
   **Turn on ChatGPT**, follow **Review in Approvals** and choose **Approve with passkey**.
2. **Create a workspace.** Back under **Workspaces**, choose **New workspace**, give it a name and choose **Create
   workspace**. Its own page opens. Choose **Start** there.
3. **Open it in T3 Code.** The same page shows how, on your computer or your phone.

[More about each step](start-work.md)

**It worked when** the workspace shows up in T3 Code and an agent answers you there.

## 7. Erase the stick

The stick and the installer file still hold private settings. Erase the stick, then delete the file. On Linux:

```sh
sudo ./veg iso scrub /dev/sdX
rm vegetableos.iso
```

On a Mac:

```sh
diskutil zeroDisk /dev/diskN
rm vegetableos.iso
```

## Add more PCs

To add a PC with Linux that you keep using, see [add a PC you keep using](keep-using-a-pc.md). It needs no stick. For a PC
that VegetableOS may erase, read on.

Your first PC is the hub. Other PCs join it and run more workspaces. On your own computer, install
[cloudflared](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/downloads/),
which lets `veg` reach your hub, and make a new stick:

```sh
./veg iso add
```

The first time, `ssh` asks whether you trust the hub. Compare the fingerprint with the one on the hub's own screen.

Write `vegetableos-add.iso` (not `vegetableos.iso`) to the stick as in step 2, and install the new PC as in step 3, on
the same network as the hub. Its screen then shows a fingerprint. In Canopy, open **Machines**. The new PC is there and
**wants to join**. Compare the fingerprint, tick **The fingerprint on its screen is the same** and choose **Approve with
passkey**. The stick works for more PCs for seven days. Erase it afterwards.

From then on the other PCs keep the recovery copy too. Workspaces are still only on the PC they run on.

If you know from the start that you will install several PCs, answer their number in step 1 and use that one stick for
all of them, the hub first.

You can [remove a PC](remove-a-machine.md) again later.

## If you get stuck

- **You want to make the installer again.** Run `./veg iso personalize` in the same folder. It keeps the download and
  offers to reuse your Cloudflare settings. It writes a new file, such as `vegetableos-2.iso`: write that one to the
  stick, and use the new setup code. If the PC was installed before, its drive is no longer empty: choose **The largest
  internal SSD** this time and type `ERASE`. `ssh` then warns that the hub's key changed: run the `ssh-keygen` line
  that it prints, once.
- **You lost the setup code, or it is older than 14 days.** On the page that asks for it, open **Lost your setup code?** and choose
  **Use root console recovery on this device**. It shows the commands to run on your own computer: use
  `./veg` in the `vegetableos` folder, and install cloudflared first (see [Add more PCs](#add-more-pcs)).
  [The same steps in writing](owner-authorisation.md#trusted-bootstrap-registration--console-recovery)
- **The PC worked before and does not answer now.** See [when the hub is down](when-the-hub-is-down.md).
- **You want to know exactly what the installer does.** See the [installer reference](personalised-install-reference.md).

To run Windows in a workspace, see the [Windows guide](../templates/windows-11/README.md#create-a-windows-workspace-in-canopy).
