#!/usr/bin/env python3
"""Recipe bench entrypoint. No hidden policy, provisioning or publication bypass."""
import argparse
from pathlib import Path
import subprocess


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dry-run',action='store_true')
    args=parser.parse_args()
    root=Path(__file__).resolve().parents[2]
    subprocess.run(['python3',str(root/'recipes/rakazo/test_runtime.py')],check=True)
    if args.dry_run:
        print('IT recipe rakazo dry-run: pinned catalog, Compose restrictions, source patch, publication refusal verified. No VM started.')
        print('LIVE REQUIRED: Phase 6 node-approved install; broker synthetic delegation; direct-socket negative controls and packet capture; sign-up refusal; MCP stdio off; skill-write absence. No live pass claimed.')
        return
    # A live install must use the node's approved change-set adapter, which is
    # deliberately absent in Phase 5. Never turn a bench flag into authorization.
    raise SystemExit('BLOCKED: Phase 6 approved-change-set executor not available; live Rakazo installation and delegation cannot run safely. Dry-run is not live acceptance.')


if __name__ == '__main__': main()
