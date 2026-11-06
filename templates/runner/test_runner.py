#!/usr/bin/env python3
import base64
import errno
import json
import subprocess
import tempfile
import importlib.util
import multiprocessing
import time
import signal
import stat
from types import SimpleNamespace
from pathlib import Path
import unittest
from unittest.mock import patch

import lifecycle as runner
import bench


def jit_config(settings=None, extra=None):
    encode = lambda value: base64.b64encode(json.dumps(value).encode()).decode()
    return encode({'.runner': encode(settings or {'ephemeral': True, 'disableUpdate': True, 'gitHubUrl': 'https://github.com/ItsVej/private'}),
                   '.credentials': encode({})} | (extra or {}))


class LifecycleTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        patch.object(runner, 'PENDING_REVOKE', Path(directory.name) / 'pending').start()
        self.broker = patch.object(runner, 'broker', return_value='bounded-test-token').start()
        self.addCleanup(patch.stopall)

    def test_teardown_for_success_failure_timeout_and_partial_create(self):
        for failure in [None, 'init', 'init-timeout', 'init-cancel', 'start', 'file', 'timeout', 'job', 'cancel']:
            calls = []
            alive = []
            def incus(*args, **kwargs):
                calls.append((args, kwargs))
                op = args[0]
                if op == 'list':
                    return json.dumps([{'name': n, 'expanded_devices': {}} for n in alive])
                if op == 'init':
                    alive.append(args[2])
                    if failure == 'init-timeout':
                        raise subprocess.TimeoutExpired('init', 60)
                    if failure == 'init-cancel':
                        raise KeyboardInterrupt()
                if op == 'delete':
                    self.assertEqual(signal.getsignal(signal.SIGTERM), signal.SIG_IGN)
                    self.assertEqual(signal.getsignal(signal.SIGHUP), signal.SIG_IGN)
                    alive.clear()
                if op == failure:
                    raise RuntimeError('injected failure')
                if op == 'exec' and '--property=ActiveState' in args:
                    if failure == 'cancel':
                        raise KeyboardInterrupt()
                    if failure == 'timeout':
                        raise subprocess.TimeoutExpired('exec', 60)
                    return 'failed' if failure == 'job' else 'inactive'
                if op == 'exec' and '--property=Result' in args:
                    return 'success'
                return ''
            with (self.subTest(failure=failure), patch.object(runner, 'repository_allowed'),
                  patch.object(runner, 'command'), patch.object(runner, 'LOCK', Path(tempfile.gettempdir()) / 'vobp7t2-test.lock'), patch.object(runner, 'incus', side_effect=incus)):
                if failure:
                    with self.assertRaises((RuntimeError, subprocess.TimeoutExpired, KeyboardInterrupt)):
                        runner.run('ItsVej/private', 'a' * 64, jit_config())
                else:
                    runner.run('ItsVej/private', 'a' * 64, jit_config())
                self.assertEqual(alive, [])
                self.assertEqual(self.broker.call_args.args[0]['command'], 'invalidate_workspace')
                delivery = [c for c in calls if c[0][0] == 'file']
                for args, kwargs in delivery:
                    self.assertNotIn(jit_config(), args)
                    self.assertEqual(kwargs['data'], 'bounded-test-token' if args[-1].endswith('/veg-task-token') else jit_config())
                    self.assertNotIn('bounded-test-token', args)
                    if args[-1].endswith('/veg-task-token'):
                        self.assertIn('--uid=1000', args)
                    self.assertIn('--mode=0600', args)

    def test_issuance_failure_creates_no_vm_and_revokes(self):
        self.broker.side_effect = [RuntimeError('unavailable'), 'ok']
        with (patch.object(runner, 'repository_allowed'), patch.object(runner, 'command'),
              patch.object(runner, 'LOCK', Path(tempfile.gettempdir()) / 'vobp7t3-test.lock'),
              patch.object(runner, 'incus', return_value='[]') as incus):
            with self.assertRaisesRegex(RuntimeError, 'unavailable'):
                runner.run('ItsVej/private', 'a' * 64, jit_config())
            self.assertFalse(any(c.args[0] == 'init' for c in incus.call_args_list))
            self.assertEqual(self.broker.call_args.args[0]['command'], 'invalidate_workspace')

    def test_broker_errors_and_transfer_timeout_are_redacted(self):
        # Exercise the real helper, bypassing the normal lifecycle mock.
        with (patch.object(runner.Path, 'read_text', return_value='{"state_dir":"/private"}'),
              patch.object(runner.socket, 'socket') as socket):
            socket.return_value.__enter__.return_value.makefile.side_effect = ValueError('bounded-test-token')
            with self.assertRaises(RuntimeError) as error:
                type(self).real_broker({'command': 'issue_runner', 'job': 'ci-aaaaaaaaaaaa', 'ttl': 1200})
            self.assertNotIn('bounded-test-token', str(error.exception))
        with patch.object(runner.subprocess, 'run', side_effect=subprocess.TimeoutExpired('incus', 1, output='bounded-test-token')):
            with self.assertRaises(RuntimeError) as error:
                type(self).real_command(['/usr/bin/incus', 'file', 'push', '-'], data='bounded-test-token')
            self.assertNotIn('bounded-test-token', str(error.exception))

    real_broker = staticmethod(runner.broker)
    real_command = staticmethod(runner.command)

    def test_sweeper_revokes_and_deletes_even_when_broker_fails(self):
        old = {'name': 'ci-aaaaaaaaaaaa', 'type': 'virtual-machine',
               'expanded_devices': {'eth0': {'type': 'nic', 'network': 'vegbr-ci'}}}
        with patch.object(runner, 'incus', side_effect=[json.dumps([old]), '[]']):
            runner.sweep()
        self.assertEqual(self.broker.call_args.args[0],
                         {'command': 'invalidate_workspace', 'workspace': old['name']})
        self.broker.side_effect = RuntimeError('broker unavailable')
        with patch.object(runner, 'incus', side_effect=[json.dumps([old]), json.dumps([old]), '', '[]']) as incus:
            with self.assertRaisesRegex(RuntimeError, 'broker unavailable'):
                runner.sweep()
            self.assertTrue(any(c.args[:2] == ('delete', '--force') for c in incus.call_args_list))

    def test_pending_revocation_retried_after_vm_disappears(self):
        self.broker.side_effect = RuntimeError('offline')
        with patch.object(runner, 'incus', return_value='[]'):
            with self.assertRaises(RuntimeError):
                runner.destroy('ci-aaaaaaaaaaaa')
            pending = runner.PENDING_REVOKE / 'ci-aaaaaaaaaaaa'
            self.assertTrue(pending.exists())
            self.assertEqual(pending.stat().st_mode & 0o777, 0o600)
            self.broker.side_effect = None
            self.broker.return_value = 'ok'
            runner.sweep()
            self.assertFalse(pending.exists())

    def test_real_broker_reply_validation(self):
        for command, result, valid in [('issue_runner', 'a'*64, True),
                ('issue_runner', 'ok', False), ('issue_runner', 'g'*64, False),
                ('invalidate_workspace', 'ok', True), ('invalidate_workspace', 'a'*64, False),
                ('issue_runner', None, False)]:
            with (self.subTest(command=command, result=result),
                  patch.object(runner.Path, 'read_text', return_value='{"state_dir":"/private"}'),
                  patch.object(runner.socket, 'socket') as socket):
                socket.return_value.__enter__.return_value.makefile.return_value.__enter__.return_value.readline.return_value = json.dumps({'result': result}).encode()
                if valid:
                    self.assertEqual(type(self).real_broker({'command': command}), result)
                else:
                    with self.assertRaisesRegex(RuntimeError, 'runner broker operation failed'):
                        type(self).real_broker({'command': command})

    def test_probe_routes_precede_callback(self):
        calls = []
        def incus(*args, **kwargs):
            calls.append(args)
            if args[0] == 'list':
                return '[]'
            if '--property=ActiveState' in args:
                return 'inactive'
            if '--property=Result' in args:
                return 'success'
            return ''
        def probe(name):
            self.assertIn(('exec', name, '--user', '0', '--', 'ip', 'route', 'replace', 'default', 'via', '10.233.0.1'), calls)
            self.assertIn(('exec', name, '--user', '0', '--', 'ip', '-6', 'route', 'replace', 'default', 'dev', 'eth0'), calls)
        with tempfile.TemporaryDirectory() as directory:
            with (patch.object(runner, 'LOCK', Path(directory) / 'lock'), patch.object(runner, 'repository_allowed'),
                  patch.object(runner, 'command'), patch.object(runner, 'incus', side_effect=incus)):
                runner.run('ItsVej/private', 'a' * 64, jit_config(), probe=probe)

    def test_maximum_lifetime_always_tears_down(self):
        with (patch.object(runner, 'repository_allowed'), patch.object(runner, 'command'),
              patch.object(runner, 'incus', return_value=''),
              patch.object(runner, 'LOCK', Path(tempfile.gettempdir()) / 'vobp7t2-test.lock'),
              patch.object(runner, 'allocate_address', return_value='10.233.0.2'),
              patch.object(runner.time, 'monotonic', side_effect=[0, 21601]),
              patch.object(runner, 'destroy') as destroy):
            with self.assertRaises(TimeoutError):
                runner.run('ItsVej/private', 'a' * 64, jit_config())
            destroy.assert_called_once()

    def test_jit_refuses_persistent_updating_and_path_injection(self):
        runner.validate_jit(jit_config(), 'ItsVej/private')
        for bad in ['invalid', jit_config({'ephemeral': False, 'disableUpdate': True}),
                    jit_config({'ephemeral': True}), jit_config(extra={'../escape': 'e30='})]:
            with self.assertRaises(ValueError):
                runner.validate_jit(bad, 'ItsVej/private')

    def test_sweep_only_runner_names_and_creation_time(self):
        now = 1793600000
        def vm(name, age):
            return {'name': name, 'type': 'virtual-machine', 'expanded_devices': {'eth0': {'type': 'nic', 'network': 'vegbr-ci'}}, 'created_at': runner.datetime.fromtimestamp(now-age, runner.timezone.utc).isoformat()}
        old = vm('ci-aaaaaaaaaaaa', runner.MAX_LIFETIME)
        young = vm('ci-bbbbbbbbbbbb', runner.MAX_LIFETIME-1)
        workspace = vm('ws-demo', runner.MAX_LIFETIME+1)
        malformed = vm('ci-cccccccccccc', 0)
        del malformed['created_at']
        future = vm('ci-dddddddddddd', -60)
        container = old | {'type': 'container'}
        wrong_nic = old | {'expanded_devices': {'eth0': {'type': 'nic', 'network': 'vegbr-ws'}}}
        nanos = old | {'created_at': '2020-01-02T03:04:05.123456789Z', 'name': 'ci-eeeeeeeeeeee'}
        with patch.object(runner, 'incus', return_value=json.dumps([old, young, workspace, malformed, future, container, wrong_nic, nanos])), patch.object(runner, 'destroy') as destroy:
            runner.sweep(now)
            self.assertEqual([c.args[0] for c in destroy.call_args_list], [old['name'], malformed['name'], nanos['name']])

    def test_sweep_continues_on_delete_failure_and_reports_it(self):
        with patch.object(runner, 'incus', return_value=json.dumps([{'name': n, 'type': 'virtual-machine', 'expanded_devices': {'eth0': {'type': 'nic', 'network': 'vegbr-ci'}}} for n in ['ci-aaaaaaaaaaaa', 'ci-bbbbbbbbbbbb']])), patch.object(runner, 'destroy', side_effect=RuntimeError('failure')) as destroy:
            with self.assertRaises(RuntimeError):
                runner.sweep()
            self.assertEqual(destroy.call_count, 2)

    def test_unavailable_daemon_is_not_successful_deletion(self):
        with patch.object(runner, 'incus', side_effect=RuntimeError('unavailable')):
            with self.assertRaises(RuntimeError):
                runner.destroy('ci-aaaaaaaaaaaa')

    def test_repository_visibility_identity_and_pool_scoping(self):
        spec = importlib.util.spec_from_file_location('hub_check', Path(__file__).with_name('hub-check.py'))
        hub = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hub)
        good = {'id': 42, 'private': True, 'visibility': 'private', 'full_name': 'ItsVej/private', 'owner': {'login': 'ItsVej'}}
        for changed in [{}, {'private': False}, {'visibility': 'public'}, {'visibility': 'internal'}, {'full_name': 'ItsVej/public'}, {'id': 43}, {'owner': {'login': 'other'}}]:
            if changed:
                with self.assertRaises(ValueError):
                    hub.admission('ItsVej/private', jit_config(), good | changed, 42, 100)
            else:
                record = hub.admission('ItsVej/private', jit_config(), good, 42, 100)
                with patch.object(runner, 'root_json', side_effect=[{'ItsVej/private': 42}, record]), patch.object(runner.time, 'time', return_value=101), patch.object(runner.Path, 'unlink') as unlink:
                    runner.repository_allowed('ItsVej/private', jit_config())
                    unlink.assert_called_once()
                for checked_at in (101, 106, 41):
                    with patch.object(runner, 'root_json', side_effect=[{'ItsVej/private': 42}, record | {'checked_at': checked_at}]), patch.object(runner.time, 'time', return_value=101), patch.object(runner.Path, 'unlink'):
                        runner.repository_allowed('ItsVej/private', jit_config())
                for mutation in [{'checked_at': 0}, {'checked_at': 107}, {'checked_at': 200}, {'checked_at': '101'}, {'checked_at': None}, {'checked_at': True}, {'checked_at': float('nan')}, {'jit_sha256': 'bad'}, {'private': False}]:
                    with patch.object(runner, 'root_json', side_effect=[{'ItsVej/private': 42}, record | mutation]), patch.object(runner.time, 'time', return_value=101):
                        with self.assertRaises(ValueError):
                            runner.repository_allowed('ItsVej/private', jit_config())

    def test_admission_file_permissions_and_symlinks(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'result'
            path.write_text('{}')
            link = Path(directory) / 'link'
            link.symlink_to(path)
            # Isolate the file check from ancestor checks: ordinary /tmp is
            # correctly rejected as an admission ancestor in production.
            with patch.object(Path, 'parents', new=property(lambda _self: [])):
                for uid, mode, allowed in [(0, stat.S_IFREG | 0o600, True), (1000, stat.S_IFREG | 0o600, False), (0, stat.S_IFREG | 0o644, False)]:
                    with patch.object(runner.os, 'fstat', return_value=SimpleNamespace(st_uid=uid, st_mode=mode)):
                        if allowed:
                            self.assertEqual(runner.root_json(path), {})
                        else:
                            with self.assertRaises(ValueError):
                                runner.root_json(path)
                with self.assertRaises(OSError):
                    runner.root_json(link)
            with self.assertRaises(ValueError):
                runner.root_json(path)

    def test_jit_repository_binding(self):
        for url in ['https://github.com/ItsVej', 'https://github.com/ItsVej/public', 'https://github.com/ItsVej/private/', 'https://github.com/other/private']:
            with self.assertRaises(ValueError):
                runner.validate_jit(jit_config({'ephemeral': True, 'disableUpdate': True, 'gitHubUrl': url}), 'ItsVej/private')

    def test_concurrent_allocation(self):
        # Separate processes exercise flock and list+NIC reservation together.
        with tempfile.TemporaryDirectory() as directory, multiprocessing.Manager() as manager:
            live = manager.list()
            results = manager.list()
            def worker():
                def incus(*args, **kwargs):
                    if args[0] == 'list':
                        time.sleep(0.02)
                        return json.dumps(list(live))
                    if args[:3] == ('config', 'device', 'set'):
                        address = next(a.split('=', 1)[1] for a in args if a.startswith('ipv4.address='))
                        live.append({'name': args[3], 'expanded_devices': {'eth0': {'ipv4.address': address}}})
                        results.append(address)
                    if '--property=ActiveState' in args:
                        return 'inactive'
                    if '--property=Result' in args:
                        return 'success'
                    return ''
                with (patch.object(runner, 'LOCK', Path(directory) / 'lock'), patch.object(runner, 'repository_allowed'),
                      patch.object(runner, 'command'), patch.object(runner, 'incus', side_effect=incus), patch.object(runner, 'destroy')):
                    runner.run('ItsVej/private', 'a' * 64, jit_config())
            processes = [multiprocessing.get_context('fork').Process(target=worker) for _ in range(4)]
            for process in processes:
                process.start()
            for process in processes:
                process.join(10)
                self.assertEqual(process.exitcode, 0)
            self.assertEqual(len(set(results)), 4)


class BenchTests(unittest.TestCase):
    def test_peer_precheck_stays_inside_identified_ci_vm(self):
        good = {'name': 'ci-aaaaaaaaaaaa', 'type': 'virtual-machine', 'status': 'Running',
                'expanded_devices': {'eth0': {'type': 'nic', 'network': 'vegbr-ci', 'ipv4.address': '10.233.0.3'}}}
        for peers in ([], [good | {'type': 'container'}], [good | {'name': 'ws-aaaaaaaaaaaa'}],
                      [good | {'expanded_devices': {}}], [good, good]):
            with patch.object(runner, 'incus', return_value=json.dumps(peers)) as incus:
                with self.assertRaises(ValueError):
                    bench.peer_alive(('10.233.0.3', 9000))
                self.assertEqual(incus.call_count, 1)
        with patch.object(runner, 'incus', side_effect=[json.dumps([good]), '']) as incus:
            bench.peer_alive(('10.233.0.3', 9000))
            args = incus.call_args.args
            self.assertEqual(args[:2], ('exec', good['name']))
            self.assertEqual(args[-2:], ('10.233.0.3', '9000'))
            compile(args[-3], '<peer check>', 'exec')

    def test_probe_rule_matches_exact_tcp_flow_before_drop(self):
        for source, host, protocol in [('10.233.0.2', '192.168.1.1', 'ip'),
                                       ('fd00:233::2', 'fd00::1', 'ip6')]:
            self.assertEqual(bench.probe_rule(source, host, 9000, 42, 'probe'),
                             ['insert', 'rule', 'bridge', 'veg_ci', 'prerouting', 'position', '42',
                              'meta', 'ibrname', 'vegbr-ci', protocol, 'saddr', source,
                              protocol, 'daddr', host, 'tcp', 'dport', '9000', 'counter', 'comment', '"probe"'])

    def test_probe_counter_requires_delta_and_always_cleans_up(self):
        for after, failure in [(0, False), (1, False), (0, True)]:
            with (self.subTest(after=after, failure=failure),
                  patch.object(bench, 'drop_packets', return_value={('bridge', 'prerouting', 42): 999}),
                  patch.object(bench, 'probe_counter', side_effect=[(43, 0), (43, after), (43, after)]),
                  patch.object(runner, 'command') as command):
                def probe():
                    with bench.denial_counter('10.233.0.2', '192.168.1.1', 9000):
                        if failure:
                            raise RuntimeError('guest failed')
                if after == 0 or failure:
                    with self.assertRaises(RuntimeError):
                        probe()
                else:
                    probe()
                self.assertEqual(command.call_args_list[0].args[0][0:9],
                                 ['/usr/sbin/nft', 'insert', 'rule', 'bridge', 'veg_ci',
                                  'prerouting', 'position', '42', 'meta'])
                self.assertEqual(bench.probe_counter.call_count, 1 if failure else 2)
                self.assertEqual(command.call_args.args[0],
                                 ['/usr/sbin/nft', 'delete', 'rule', 'bridge', 'veg_ci',
                                  'prerouting', 'handle', '43'])

    def test_probe_counter_reads_nft_chain_json(self):
        listing = {'nftables': [{'metainfo': {'json_schema_version': 1}},
                   {'chain': {'family': 'bridge', 'table': 'veg_ci', 'name': 'prerouting', 'handle': 1}},
                   {'rule': {'family': 'bridge', 'table': 'veg_ci', 'chain': 'prerouting',
                             'handle': 43, 'comment': 'probe',
                             'expr': [{'match': {'op': '==', 'left': {'meta': {'key': 'ibrname'}},
                                                 'right': 'vegbr-ci'}},
                                      {'counter': {'packets': 7, 'bytes': 420}}]}}]}
        with patch.object(runner, 'command', return_value=json.dumps(listing)) as command:
            self.assertEqual(bench.probe_counter('probe'), (43, 7))
            self.assertEqual(command.call_args.args[0], ['/usr/sbin/nft', '-j', 'list', 'chain',
                                                       'bridge', 'veg_ci', 'prerouting'])

    def test_guest_checks_compile_and_survive_optimization(self):
        import ast
        tree = ast.parse(Path(bench.__file__).read_text())
        self.assertFalse(any(isinstance(node, ast.Assert) for node in ast.walk(tree)))
        snippets = [node.value for node in ast.walk(tree) if isinstance(node, ast.Constant)
                    and isinstance(node.value, str) and node.value.startswith('import socket')]
        self.assertEqual(len(snippets), 3)
        for code in snippets:
            compile(code, '<guest>', 'exec', optimize=2)
            self.assertFalse(any(isinstance(node, ast.Assert) for node in ast.walk(ast.parse(code))))
        connect = next(code for code in snippets if 'allowed,source' in code)
        for allowed, failure in [('no', None), ('yes', TimeoutError()),
                                 *[('no', OSError(code, 'failed')) for code in
                                   (errno.ECONNREFUSED, errno.EHOSTUNREACH, errno.ENETUNREACH)]]:
            with patch('sys.argv', ['probe', '10.233.0.1', '4750', allowed, '']), patch('socket.socket') as socket:
                socket.return_value.connect.side_effect = failure
                with self.assertRaises(SystemExit):
                    exec(compile(connect, '<guest>', 'exec', optimize=2), {})

        with patch('sys.argv', ['probe', '10.233.0.1', '4750', 'no', '']), patch('socket.socket') as socket:
            socket.return_value.connect.side_effect = TimeoutError()
            exec(compile(connect, '<guest>', 'exec', optimize=2), {})


if __name__ == '__main__':
    unittest.main()
