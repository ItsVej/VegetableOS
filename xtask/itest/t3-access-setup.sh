# Only disposable VM keys, generated here; PRIVATE keys never enter a guest.
install -d -m 700 /run/t3-access
chcon -t ssh_home_t /run/t3-access
ssh-keygen -q -t ed25519 -N '' -f /run/t3-access/owner
ssh-keygen -q -t ed25519 -N '' -f /run/t3-access/wrong
veg-node init --hub --owner-ssh-key /run/t3-access/owner.pub
