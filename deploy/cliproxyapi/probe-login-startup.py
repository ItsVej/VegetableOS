#!/usr/bin/python3
"""Owner-only live startup check. Starts/cancels OAuth; never completes consent.

Preparation keeps an active adapter and its ready marker unchanged. If the
adapter is already stopped, preparation clears readiness; models stay unavailable
until sign-in completes and the route is activated. Run only during
sign-in troubleshooting, with no other sign-in in progress. This does not enable or modify a model route. OAuth
URLs/codes are kept only in memory and never printed or saved.
"""
import argparse
import json
import os
from pathlib import Path
import socket
import time

SOCKET='/run/vegetableos/model-login.sock'
PIDS=Path('/sys/fs/cgroup/system.slice/vegetableos-model-login.service/pids.events')


def request(action,owner):
    with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as connection:
        connection.settimeout(5)
        connection.connect(SOCKET)
        connection.sendall((action+' '+owner).encode())
        connection.shutdown(socket.SHUT_WR)
        data=b''
        while len(data)<=65536:
            chunk=connection.recv(4096)
            if not chunk:break
            data+=chunk
        if len(data)>65536:raise ValueError('oversized response')
    return json.loads(data)


def denials():
    return int(PIDS.read_text().split()[1])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--attempts',type=int,default=1)
    options=parser.parse_args()
    if not 1<=options.attempts<=20:parser.error('attempts must be 1–20')
    if os.geteuid()!=0 or Path('/etc/vegetableos/role').read_text().strip()!='hub':
        raise ValueError('run as root on the hub')
    owner=os.urandom(32).hex()
    for attempt in range(options.attempts):
        before=denials()
        value=request('start:antigravity',owner)
        if value.get('error'):raise ValueError('sign-in busy or unavailable; no session cancelled')
        try:
            deadline=time.monotonic()+20
            while time.monotonic()<deadline:
                value=request('poll',owner)
                if value.get('state')!='waiting' or value.get('url'):break
                time.sleep(.05)
            ok=value.get('state')=='waiting' and bool(value.get('url')) and bool(value.get('callback'))
            print(json.dumps({'attempt':attempt+1,'state':value.get('state'),'url_available':bool(value.get('url')),'pid_denials':denials()-before}),flush=True)
            if not ok:raise ValueError('provider startup failed or timed out')
        finally:request('cancel',owner)
        # Let the cancelled worker release its cross-process login lock.
        time.sleep(.15)
    print('LOGIN-STARTUP PASS')


if __name__=='__main__':
    try:main()
    except (OSError,ValueError):raise SystemExit('Startup check did not pass; ensure the service is running and idle. No OAuth details were logged')
