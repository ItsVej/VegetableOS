# Install VegetableOS

## 1. Personalise your stick

Run `veg iso personalize --fleet` on your own computer. Enter your email,
domain and hostnames (or accept the defaults), then choose the machine settings.
Open the one token link, create the short-lived Cloudflare token and paste it.
Setup writes the installer. Keep the setup code shown at the end: it is shown
once and expires after 14 days. Only its hash goes on the stick.

A version 1 config with `--config` is for a single-machine stick: drop `--fleet`.
There is no automatic version 1 to version 2 upgrade. To create a fleet profile,
run `veg iso personalize --fleet` without `--config`.

Under sudo, setup prints the SSH alias block. Add it to your normal user's
`~/.ssh/config`; setup does not write any SSH config under sudo. New hub and
resume files belong to the invoking user; replaced files keep their owner.

Keep the personal installer private: it contains Wi-Fi and tunnel settings.
Choose the install disk carefully; unattended installation erases that disk.

## 2. Boot the stick

Boot it on your machine. Installation runs unattended and reboots. The hub
starts its tunnel and creates its pool automatically. Its console shows
“Your garden is ready”, the dashboard URL and a QR code for opening it.

## 3. Open your garden

Open the dashboard URL. Enter the emailed Cloudflare code, then enter your
setup code on Canopy’s welcome screen. Choose **Create your passkey** and use
Touch ID or your password manager. Canopy signs you in and opens the dashboard.
Later visits ask only for your passkey after the Cloudflare email code.

Cloudflare is the front door. Your VegetableOS passkey authorises sign-in and
approvals; SSH also requires your owner SSH key. No extra Cloudflare MFA or
App Launcher enrollment is needed.

Lost or expired setup code? Use the documented
[local console recovery](owner-authorisation.md). For media safety, automation,
format contracts and browser configuration, see the
[installer reference](personalised-install-reference.md) and
[Access runbook](runbooks/access.md).
