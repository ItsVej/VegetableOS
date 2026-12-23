# Runs inside a workspace each time it starts, never on the machine.
# Ubuntu waits forever after its kernel crashes, and the workspace still counts as running.
# The machines themselves restart after ten seconds too.
mkdir -p /etc/sysctl.d
printf 'kernel.panic = 10\n' > /etc/sysctl.d/50-vegetableos-recover.conf
echo 10 > /proc/sys/kernel/panic
