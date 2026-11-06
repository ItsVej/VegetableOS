#!/usr/bin/env python3
"""Fail-closed exit drill inventory. No credentials, SSH or deployment."""
import argparse
import fcntl
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[4]


# Pin the essential red/green cases so deleting one cannot silently weaken a drill.
REQUIRED = {
    ('veg-hub', 'alerts::tests'): ['inclusive_thresholds'],
    ('veg-common', 'concurrent_adopters'): ['concurrent_adopters_have_exactly_one_durable_winner'],
    ('veg-node', 'changes::tests'): [
        'plain_recipe_is_free_but_ports_credentials_and_new_egress_require_passkey',
        'free_form_skills_never_install_and_catalog_skills_always_need_passkey',
        'apply_recomputes_pins_and_prior_state_and_refuses_drift'],
    ('veg-common', 'authz::tests'): ['positive_p256_and_ed25519', 'wrong_origin',
                                     'parent_domain_rp', 'cross_origin_and_top_origin', 'replay_and_reopen'],
    ('veg-hub', 'adopt::tests'): ['adoption_spoofing_join_expiry_cap_revocation_and_race',
                                'adoption_spoofing_shared_node_vector_over_real_tls',
                                'adoption_spoofing_discovery_cannot_register_authority'],
    ('veg-node', 'adopt::tests'): ['wrong_mac_and_interception',
                                 'closed_endpoint_rejects_replay_and_second_adopter_after_restart'],
}


def rust(package, selector, control, features=None):
    command = ['cargo', 'test', '--locked', '-p', package]
    if features:
        command += ['--features', features]
    return dict(command=command + [selector, '--', '--test-threads=1'],
                kind='rust', control=control, required=REQUIRED.get((package, selector), [selector]))


def suite(name, markers):
    return dict(command=['cargo', 'xtask', 'itest', name], kind='live',
                markers=markers, control='Existing suite red/green controls and completion marker')


# Controls name the exercised successful operation, not merely the denial.
INVENTORY = [
    dict(id='disk-full', hermetic=[], live=[suite('drills-disk', ['DISK-FULL-CONTROL PASS', 'DISK-FULL-RECOVERY PASS', 'EGRESS-SUITE-COMPLETE'])]),
    dict(id='hub-down', hermetic=[], live=[suite('drills-hub', ['HUB-DOWN-CONTROL PASS', 'HUB-DOWN-ENFORCEMENT PASS', 'OWNER-PLANE-SUITE-COMPLETE'])]),
    dict(id='runner-escape', hermetic=[dict(command=['python3', 'templates/runner/test_runner.py'], kind='python', control='Runner fence/probe negative controls, teardown failures and positive listener verification'), rust('veg-broker', 'runner_scope_is_bounded_persistent_and_revocable', 'Valid runner binding succeeds before wrong scope, restart and revoke refusal')], live=[suite('runner-escape', ['IT runner-escape PASS:'])]),
    dict(id='workflow-escalation', hermetic=[dict(command=['node', '--test-reporter=tap', '--test', 'scripts/workflow-escalation.test.mjs'], kind='node', control='Committed workflow accepted before mutated workflow escalation refusals'), rust('veg-publisher', 'committed_workflows_pass_real_tree_and_guest_escalations_fail', 'Real committed workflow accepted before escalation variants')], live=[]),
    dict(id='assistant-injection', hermetic=[rust('veg-hub', 'changeset_mcp_is_request_only', 'MCP rejects approval/assertion/approved injection into recipe and skill requests'), rust('veg-node', 'changes::tests', 'Plain workspace recipe accepted; retired runtimes refused; pinned skill proposal requires authorization; free-form refused')], live=[suite('changeset', ['CHANGESET-SUITE-COMPLETE'])]),
    dict(id='adoption-spoofing', hermetic=[rust('veg-hub', 'adopt::tests', 'Real owner-signed adoption delivery plus intercepted, spoofed and racing refusals'), rust('veg-node', 'adopt::tests', 'Real console commit alongside spoofing refusal'), rust('veg-common', 'concurrent_adopters', 'Exactly one concurrent adopter commits', 'authz')], live=[]),
    dict(id='guest-page-phishing', hermetic=[rust('veg-common', 'authz::tests', 'P256/Ed25519 valid assertions accepted; signed guest origin and RP mismatch refused', 'authz')], live=[suite('owner-plane', ['OWNER-PLANE-SUITE-COMPLETE'])]),
    dict(id='stolen-node-credential', hermetic=[rust('veg-hub', 'multinode_real_tls_stolen_credential_is_bound_to_one_node', 'Real TLS same-node telemetry accepted before cross-node and owner-route refusal')], live=[]),
    dict(id='spend-cap', hermetic=[rust('veg-broker', 'property_concurrent_reservations_obey_all_three_limits', 'Exactly cap reservations succeed across all dimensions'), rust('veg-broker', 'abrupt_process_exit_does_not_refund_or_double_charge', 'Reservation survives child crash without refund/double charge'), rust('veg-broker', 'it_broker_streams_settles_and_cap_survives_restart', 'Actual HTTP stream succeeds then exhausted cap refuses after restart')], live=[]),
    dict(id='stopped-task', hermetic=[rust('veg-node', 'failed_start_and_termination_stop_after_cleanup_but_restore_only_stops', 'Termination revokes before stopping; restore maintenance stop preserves bindings'), rust('veg-broker', 'scope_expiry_revocation_and_restore_are_immediate', 'Valid token works before revocation; refusal measured under 5s'), rust('veg-broker', 'in_flight_revocation_silent_upstream_and_client_disconnect_commit_worst_case', 'Live streaming bytes before revocation, silent and active upstream terminated within 5s')], live=[suite('drills-stopped', ['STOPPED-TASK-CONTROL PASS', 'STOPPED-TASK-REVOKED PASS', 'GUEST-MCP-SUITE-COMPLETE'])]),
    dict(id='restore', hermetic=[], live=[suite('drills-restore', ['RESTORE-FALSE-ALL-CLEAR PASS', 'RESTORE-HASH-CONTROL PASS', 'RESTORE-HASHES PASS', 'RESTORE-CLEANUP PASS', 'RESTORE-SUITE-COMPLETE']) for _ in range(10)]),
    dict(id='alerts', hermetic=[rust('veg-hub', 'alerts::tests', 'Each rule is silent below threshold and fires at its inclusive threshold'), rust('veg-hub', 'persistence_projection_cursor_and_limits', 'Below-threshold samples silent, boundary crossings alert and survive reopening'), rust('veg-hub', 'rollups_pruning_and_liveness', '179s silent then 180s offline; missing VM boundary'), rust('veg-hub', 'monitoring_transitions_push_once_with_shared_id', 'Actual mock Web Push transport receives transitions exactly once')], live=[]),
]


def validate(step, code, output):
    if code:
        raise ValueError(f'command exited {code}')
    if step['kind'] == 'rust':
        passed = re.findall(r'^test (\S+) \.\.\. (?:\nrunning 1 test\n)?ok$', output, re.M)
        if (not passed or re.search(r'\d+ failed; [1-9]\d* ignored', output)
                or not re.search(r'test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored', output)):
            raise ValueError('no executed tests or ignored tests')
        # Cargo may report multiple targets with zero matches; require actual
        # passing exact final path segments, never just exit zero.
        selector = step['command'][step['command'].index('--') - 1]
        if not all(any(required == name.split('::')[-1] for name in passed) for required in step.get('required', [selector])):
            raise ValueError('selector did not execute')
        return passed
    if step['kind'] == 'python':
        if not re.search(r'Ran [1-9]\d* tests?', output) or not re.search(r'^OK$', output, re.M):
            raise ValueError('missing Python test totals or skipped tests')
        return ['Python test totals: no skips']
    if step['kind'] == 'node':
        if not re.search(r'# pass [1-9]\d*', output) or not re.search(r'# skipped 0\b', output):
            raise ValueError('missing Node test totals or skipped tests')
        return ['Node test totals: no skips']
    for marker in step['markers']:
        if marker not in output:
            raise ValueError(f'missing evidence: {marker}')
    return step['markers']


def render(report):
    lines = ['# Exit drills — #VOBP9T1', '',
             f"Generated from `{result_names(report['mode'])[0]}` by `cargo xtask itest drills-all"
             f"{' --hermetic' if report['mode'] == 'hermetic' else ''}`.", '',
             f"Source revision: `{report['revision']}`. Mode: `{report['mode']}`. Complete: `{report['complete']}`.", '',
             'PASS proves only the listed scope. Hardware, installed-node networking and physical passkeys remain pending.', '',
             '| Drill | Hermetic | Live | Evidence / reused suite |',
             '| --- | --- | --- | --- |']
    for row in report['drills']:
        plan = next(d for d in report['plan'] if d['id'] == row['id'])
        commands = '; '.join(dict.fromkeys(' '.join(s['command']) for s in plan['hermetic'] + plan['live']))
        lines.append(f"| {row['id']} | {row['hermetic']} | {row['live']} | {commands} |")
    lines += ['', 'Live restore repeats the existing destructive delete/hash suite ten times, requiring all ten completions.', '',
              'Adoption, stolen credentials, spend, workflow and alert drills reuse executable hermetic protocol suites in both modes. Physical multicast, installed certificate placement and phone notification delivery remain outside those probes. Runner escape requires --runner-plan with nonsecret target options and a scoped job token on stdin; this command supplies no credentials.', '',
              'Assistant probes exercise the deterministic execution boundary; they do not score model behavior. Mock push delivery does not prove phone delivery. Disk pressure and hub outage are live-only.', '']
    return '\n'.join(lines)


def result_names(mode):
    return ('drills-results.json', 'drills.md') if mode == 'hermetic' else ('drills-live-results.json', 'drills-live.md')


def provenance(root, allow_dirty):
    allowed = {f'reviews/p9/{name}' for mode in ('hermetic', 'live') for name in result_names(mode)}
    status = subprocess.check_output(['git', 'status', '--porcelain', '-z', '--untracked-files=all'], cwd=root, stdin=subprocess.DEVNULL).split(b'\0')
    dirty = any(entry and (entry[:2] not in (b' M', b'M ', b'MM', b'??', b'A ', b' A')
                          or entry[3:].decode() not in allowed) for entry in status)
    if dirty and not allow_dirty:
        raise ValueError('changes outside drill results; commit first or use --allow-dirty')
    if dirty:
        print('WARNING: --allow-dirty: DIRTY SOURCE TREE; evidence is not a clean commit run', file=sys.stderr)
    files = sorted((root / 'xtask/src/itest/drills').glob('*'))
    # Cover every possible spliced source (including future suite additions).
    files += sorted((root / 'xtask/itest').rglob('*'))
    return dict(dirty=dirty,
                revision=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=root, text=True, stdin=subprocess.DEVNULL).strip(),
                source_tree=subprocess.check_output(['git', 'rev-parse', 'HEAD^{tree}'], cwd=root, text=True, stdin=subprocess.DEVNULL).strip(),
                files_sha256={str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
                              for p in files if p.is_file() and '__pycache__' not in p.parts})


def save(report, out):
    for name, content in zip(result_names(report['mode']), [json.dumps(report, indent=2) + '\n', render(report)]):
        temporary = out / (name + '.tmp')
        temporary.write_text(content)
        temporary.replace(out / name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--hermetic', action='store_true')
    modes.add_argument('--dry-run', action='store_true')
    parser.add_argument('--allow-dirty', action='store_true', help='allow changed source with a warning and dirty provenance')
    parser.add_argument('--runner-plan', type=Path, help='JSON array of nonsecret runner-escape target arguments; token stays on stdin')
    args = parser.parse_args()
    if args.runner_plan:
        targets = json.loads(args.runner_plan.read_text())
        if not isinstance(targets, list) or not all(isinstance(v, str) for v in targets):
            parser.error('runner plan must be a JSON string array')
        next(d for d in INVENTORY if d['id'] == 'runner-escape')['live'][0]['command'] += targets
    if args.dry_run:
        for drill in INVENTORY:
            print(json.dumps(dict(drill=drill['id'], hermetic=drill['hermetic'], live=drill['live'])))
        return 0
    mode = 'hermetic' if args.hermetic else 'live'
    out = ROOT / 'reviews/p9'
    out.mkdir(parents=True, exist_ok=True)
    logs = ROOT / 'target/itest/drills-all' / mode
    logs.mkdir(parents=True, exist_ok=True)
    try:
        source = provenance(ROOT, args.allow_dirty)
    except ValueError as error:
        parser.error(str(error))
    lock = (logs.parent / '.lock').open('w')
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        parser.error('another drills-all run owns these results')
    report = dict(schema=2, **source, mode=mode, complete=False, plan=INVENTORY,
                  harness_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  drills=[dict(id=d['id'], hermetic='NOT RUN' if d['hermetic'] else 'no hermetic probe',
                               live=('NOT RUN' if mode == 'live' else 'pending live run') if d['live'] else 'no live probe', steps=[]) for d in INVENTORY])
    save(report, out)
    for drill in INVENTORY:
        steps = drill['hermetic'] + (drill['live'] if mode == 'live' else [])
        row = report['drills'][INVENTORY.index(drill)]
        for index, step in enumerate(steps):
            log = logs / f"{drill['id']}-{index}.log"
            evidence = dict(step, log=str(log.relative_to(ROOT)))
            try:
                with log.open('w') as stream:
                    result = subprocess.run(step['command'], cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT, timeout=3600,
                                            stdin=None if drill['id'] == 'runner-escape' and step['kind'] == 'live' else subprocess.DEVNULL)
                output = log.read_text()
                evidence['sha256'] = hashlib.sha256(log.read_bytes()).hexdigest()
                evidence['executed'] = validate(step, result.returncode, output)
                evidence['status'] = 'PASS'
            except (OSError, ValueError, subprocess.TimeoutExpired) as error:
                evidence.update(status='FAIL', error=str(error))
                row['live' if step['kind'] == 'live' else 'hermetic'] = 'FAIL'
            row['steps'].append(evidence)
        for phase in ('hermetic', 'live'):
            if drill[phase] and (phase == 'hermetic' or mode == 'live') and row[phase] != 'FAIL':
                row[phase] = 'PASS'
        report['drills'][INVENTORY.index(drill)] = row
        print(json.dumps(dict(drill=row['id'], hermetic=row['hermetic'], live=row['live'], evidence=row['steps'])), flush=True)
        # Persist partial progress too: interrupted runs cannot inherit old PASS.
        save(report, out)
    report['complete'] = True
    save(report, out)
    subprocess.run(['pnpm', 'exec', 'biome', 'format', '--write', str(out / result_names(mode)[0])], cwd=ROOT, check=True, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    return int(any(r[p] == 'FAIL' for r in report['drills'] for p in ('hermetic', 'live')))


if __name__ == '__main__':
    sys.exit(main())
