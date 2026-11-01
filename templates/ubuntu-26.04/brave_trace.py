"""Fail on attempted off-loopback network connections, even unsuccessful ones."""
import ipaddress
import re


def verify_connects(trace):
    calls = [line for line in trace.splitlines() if 'connect(' in line]
    assert calls, 'strace captured no connects (empty/inactive tracer)'
    internet = []
    for line in calls:
        if 'sa_family=AF_INET' in line:
            addresses = re.findall(r'(?:inet_addr\("|inet_pton\(AF_INET6, ")([^" ]+)', line)
            assert len(addresses) == 1, 'unparsed internet connect: ' + line
            assert ipaddress.ip_address(addresses[0]).is_loopback, 'external connect attempt: ' + line
            internet.append(line)
        else:
            assert 'sa_family=AF_UNIX' in line or 'sa_family=AF_NETLINK' in line, 'unparsed connect: ' + line
    print(f'TEMPLATE-BRAVE-NO-CONNECT PASS: strace launch/render/shutdown; {len(calls)} connects, '
          f'{len(internet)} loopback, {len(calls) - len(internet)} local IPC; 0 external attempts', flush=True)
