#!/usr/bin/python3
"""Native Antigravity CLI pointed at the broker gateway.

Google's installer and `agy update` own ~/.local/bin/agy; this only supplies
the workspace capability and served Gemini models through agy's gateway
environment. Maintenance commands run unchanged.
"""
import importlib.util
import os
from pathlib import Path
import sys


def acp():
    # Reuse the ACP launcher's broker discovery and environment.
    path = Path.home()/'.local/share/vegetableos/antigravity-acp/launch.py'
    spec = importlib.util.spec_from_file_location('agy_acp_launch', path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main():
    binary = str(Path.home()/'.local/bin/agy')
    args = sys.argv[1:]
    if args[:1] in (['update'], ['upgrade'], ['install'], ['changelog'], ['help'], ['--help'], ['--version']):
        os.execv(binary, ['agy', *args])
    try:
        launch = acp()
        token = launch.capability()
        env = launch.environment(token, Path.home()/'.gemini', launch.discover(token))
        # agy keeps its own home; only the gateway settings are supplied.
        for key in ('GEMINI_HOME', 'ANTIGRAVITY_HARNESS_PATH', 'AGY_ACP_FORCE_FILE_STORAGE', 'AGY_ACP_ENABLE_GATEWAY_AUTH'):
            env.pop(key, None)
        os.execve(binary, ['agy', *args], env)
    except (OSError, ValueError, ImportError, AttributeError):
        sys.exit('Antigravity unavailable: start the workspace, check its runtime and the hub model connection')


if __name__ == '__main__':
    main()
