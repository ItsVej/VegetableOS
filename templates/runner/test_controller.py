"""GARM adapter boundary tests: no daemon, credentials, network or Incus needed."""
import base64
import contextlib
import io
import json
from pathlib import Path
import socket
import subprocess
import struct
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch
from types import SimpleNamespace

import controller
import lifecycle
from test_runner import jit_config

TOKEN = 'host-instance-token-DO-NOT-LEAK'
WRAPPER = 'wrapper-with-' + TOKEN


def bootstrap():
    return {'provider_id': 'ci-aaaaaaaaaaaa', 'name': 'garm-runner', 'repo_url': 'https://github.com/ItsVej/private',
            'image': 'a' * 64, 'instance-token': TOKEN, 'pool_id': 'private-pool',
            'metadata-url': 'http://127.0.0.1:9997/api/v1/metadata',
            'callback-url': 'http://127.0.0.1:9997/api/v1/callbacks',
            'jit_config_enabled': True, 'flavor': 'vegetableos-ci',
            'extra_specs': {'runner_install_template': WRAPPER, 'evil': 'ignored'}}


class Adapter(unittest.TestCase):
    def setUp(self):
        patch.object(lifecycle, 'broker', return_value='bounded-test-token').start()
        self.addCleanup(patch.stopall)

    def test_worker_delivers_only_jit_and_reports_real_creation(self):
        request = controller.bootstrap(bootstrap()) | {'provider_id': 'ci-aaaaaaaaaaaa'}
        self.assertNotIn('extra_specs', request)
        self.assertNotIn(WRAPPER, json.dumps(request))
        settings = {'ephemeral': True, 'disableUpdate': True,
                    'gitHubUrl': 'https://github.com/ItsVej/private', 'agentName': 'garm-runner'}
        jit = jit_config(settings)
        files = json.loads(base64.b64decode(jit))
        files['.credentials_rsaparams'] = 'e30='
        output = io.StringIO()
        calls = []
        def garm(request, suffix, payload=None):
            calls.append((suffix, payload))
            return base64.b64decode(files['.' + suffix.split('/')[1]]) if payload is None else b''
        # Execute the actual lifecycle with mocked host operations. All guest argv,
        # file-channel inputs and output are examined, not just adapter arguments.
        def incus(*args, **kwargs):
            if args[0] == 'list':
                return '[]'
            if '--property=ActiveState' in args:
                return 'inactive'
            if '--property=Result' in args:
                return 'success'
            return ''
        with tempfile.TemporaryDirectory() as directory:
            with (patch.object(controller.sys, 'stdin', io.StringIO(json.dumps(request) + '\ngo\n')),
                  contextlib.redirect_stdout(output), patch.object(controller, 'garm', side_effect=garm),
                  patch.object(lifecycle, 'ADMISSIONS', Path(directory)),
                  patch.object(lifecycle, 'LOCK', Path(directory) / 'lock'),
                  patch.object(lifecycle, 'repository_allowed') as admission,
                  patch.object(lifecycle, 'command', return_value='{}') as command,
                  patch.object(lifecycle, 'incus', side_effect=incus) as host,
                  patch.object(lifecycle, 'destroy') as destroy):
                controller.worker()
                admission.assert_called_once()
                destroy.assert_called_once()
                delivery = [c for c in host.call_args_list if c.args[0] == 'file']
                self.assertEqual(len(delivery), 2)
                self.assertEqual(delivery[0].kwargs['data'], 'bounded-test-token')
                self.assertNotIn('bounded-test-token', output.getvalue())
                for call in host.call_args_list:
                    self.assertNotIn('bounded-test-token', str(call.args))
                delivered = delivery[1].kwargs['data']
                lifecycle.validate_jit(delivered, 'ItsVej/private')
                for secret in (TOKEN, WRAPPER, 'metadata-url', 'extra_specs'):
                    self.assertNotIn(secret, str(host.call_args_list))
                    self.assertNotIn(secret, str(command.call_args_list))
                    self.assertNotIn(secret, output.getvalue())
                self.assertEqual(json.loads(output.getvalue())['provider_id'][:3], 'ci-')
                self.assertEqual(calls[-1], ('status', {'status': 'terminated', 'message': 'host runner terminated'}))

    def test_401_403_and_expired_token_fail_before_guest_without_retry(self):
        for code in (401, 403):
            request = controller.bootstrap(bootstrap()) | {'provider_id': 'ci-aaaaaaaaaaaa'}
            response = Mock(status=code)
            response.read.return_value = TOKEN.encode()
            connection = Mock()
            connection.getresponse.return_value = response
            output = io.StringIO()
            with (self.subTest(code=code), patch.object(controller.sys, 'stdin', io.StringIO(json.dumps(request) + '\ngo\n')),
                  contextlib.redirect_stdout(output),
                  patch.object(controller.http.client, 'HTTPConnection', return_value=connection),
                  patch.object(lifecycle, 'run') as run, patch.object(lifecycle, 'command') as command):
                with self.assertRaises(SystemExit) as error:
                    controller.worker()
                self.assertEqual(str(error.exception), 'runner refused or failed')
                run.assert_not_called()
                command.assert_not_called()
                self.assertEqual(connection.request.call_count, 1)
                response.read.assert_not_called()
                self.assertEqual(output.getvalue(), '')
                self.assertIn('Authorization', connection.request.call_args.kwargs['headers'])

    def test_peer_credentials_refuse_non_root_even_with_valid_json(self):
        peer = Mock()
        peer.getsockopt.return_value = struct.pack('3i', 123, 1000, 1000)
        self.assertFalse(controller.peer_allowed(peer))
        # Exercise HTTP refusal too, including generic diagnostics.
        with tempfile.TemporaryDirectory() as directory:
            with controller.Server(str(Path(directory) / 'socket'), controller.Handler) as server:
                server.controller = Mock()
                thread = threading.Thread(target=server.serve_forever)
                thread.start()
                try:
                    with socket.socket(socket.AF_UNIX) as client:
                        client.connect(server.server_address)
                        with patch.object(controller, 'peer_allowed', return_value=False):
                            client.sendall(b'POST /provider HTTP/1.0\r\nContent-Length: 2\r\n\r\n{}')
                            response = client.recv(4096)
                            self.assertIn(b'403', response)
                    server.controller.dispatch.assert_not_called()
                finally:
                    server.shutdown()
                    thread.join()

    def test_cancel_waits_for_teardown_and_uses_owned_controller_pool(self):
        host = controller.Controller()
        key = ('controller', 'pool', 'ci-aaaaaaaaaaaa')
        process = Mock()
        process.poll.return_value = None
        process.terminate.side_effect = lambda: events.append('SIGTERM')
        process.wait.side_effect = lambda **kwargs: events.append('teardown-completed')
        host.jobs[key] = process, {'provider_id': key[2]}
        events = []
        with patch.object(lifecycle, '_destroy', side_effect=lambda name: events.append(name)):
            host.dispatch('DeleteInstance', 'other-controller', 'pool', key[2], {})
            self.assertEqual(events, [])
            host.dispatch('DeleteInstance', 'controller', 'pool', key[2], {})
        self.assertEqual(events, ['SIGTERM', 'teardown-completed', key[2]])
        self.assertEqual(host.jobs, {})

    def test_create_supervises_live_worker_and_drops_wrapper_before_spawn(self):
        host = controller.Controller()
        result = {'provider_id': 'ci-aaaaaaaaaaaa', 'name': 'garm-runner', 'status': 'running'}
        process = Mock()
        process.stdout.readline.return_value = json.dumps(result) + '\n'
        process.poll.return_value = None
        with (patch.object(lifecycle.uuid, 'uuid4', return_value=SimpleNamespace(hex='a' * 32)),
              patch.object(controller.subprocess, 'Popen', return_value=process) as spawn,
              patch.object(controller.select, 'select', return_value=([process.stdout], [], []))):
            self.assertEqual(host.dispatch('CreateInstance', 'controller', 'private-pool', '', bootstrap()), result)
            child = json.loads(process.stdin.write.call_args.args[0])
            self.assertNotIn('extra_specs', child)
            self.assertNotIn(WRAPPER, json.dumps(child))
            self.assertNotIn(TOKEN, str(spawn.call_args))
            process.terminate.assert_not_called()
            process.stdin.close.assert_not_called()  # Ready waits for response acknowledgement.
            self.assertEqual(host.dispatch('ListInstances', 'other', 'private-pool', '', {}), [])
            self.assertEqual(host.dispatch('GetInstance', 'controller', 'private-pool', result['provider_id'], {}), result)

    def test_disconnect_during_create_cancels_worker(self):
        process = Mock()
        process.poll.return_value = None
        host = controller.Controller()
        with (patch.object(lifecycle, '_destroy') as destroy,
              patch.object(controller.subprocess, 'Popen', return_value=process),
              patch.object(controller.select, 'select', return_value=([], [], []))):
            with self.assertRaises(TimeoutError):
                host.dispatch('CreateInstance', 'controller', 'private-pool', '',
                                                  bootstrap(), disconnected=lambda: True)
        process.terminate.assert_called_once()
        process.wait.assert_called_once_with(timeout=controller.TEARDOWN_WAIT)
        allocated = json.loads(process.stdin.write.call_args.args[0])['provider_id']
        destroy.assert_called_once_with(allocated)
        self.assertEqual(host.jobs, {})

    def test_cancel_timeout_still_destroys_before_removing_registry_entry(self):
        host = controller.Controller()
        keys = [('controller', 'pool', 'ci-' + char * 12) for char in ('a', 'b')]
        processes = []
        for key in keys:
            process = Mock()
            process.poll.return_value = None
            process.wait.side_effect = [subprocess.TimeoutExpired('worker', controller.TEARDOWN_WAIT), None]
            host.jobs[key] = process, {'provider_id': key[2]}
            processes.append(process)
        def destroy(name):
            self.assertTrue(any(key[2] == name for key in host.jobs))
        with patch.object(lifecycle, '_destroy', side_effect=destroy) as cleanup:
            host.dispatch('RemoveAllInstances', 'controller', 'pool', '', {})
        self.assertEqual(host.jobs, {})
        self.assertEqual(cleanup.call_count, 2)
        for process in processes:
            process.kill.assert_called_once()
            self.assertGreaterEqual(process.wait.call_args_list[0].kwargs['timeout'], 240)

    def test_concurrent_creates_boot_without_holding_registry_lock(self):
        host = controller.Controller()
        booting = threading.Barrier(2)
        results, errors = [], []
        def spawn(*args, **kwargs):
            process = Mock()
            process.poll.return_value = None
            def result():
                name = json.loads(process.stdin.write.call_args.args[0])['provider_id']
                return json.dumps({'provider_id': name, 'status': 'running'}) + '\n'
            process.stdout.readline.side_effect = result
            return process
        def ready(*args):
            # Both creates must reach the boot wait together, well within curl's
            # 300s budget; this fails if the first create holds the registry lock.
            booting.wait(timeout=3)
            return ([args[0][0]], [], [])
        def create():
            try:
                results.append(host.dispatch('CreateInstance', 'controller', 'private-pool', '', bootstrap()))
            except BaseException as error:
                errors.append(error)
        with (patch.object(controller.subprocess, 'Popen', side_effect=spawn),
              patch.object(controller.select, 'select', side_effect=ready),
              patch.object(lifecycle, '_destroy')):
            threads = [threading.Thread(target=create) for _ in range(2)]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join(10)
                self.assertFalse(thread.is_alive())
        self.assertEqual(errors, [])
        self.assertEqual(len(results), 2)
        self.assertEqual(len(host.jobs), 2)

    def test_cancel_unwinds_real_lifecycle_before_host_status(self):
        request = controller.bootstrap(bootstrap()) | {'provider_id': 'ci-aaaaaaaaaaaa'}
        events = []
        def host(*args, **kwargs):
            if args[0] == 'list':
                return '[]'
            if '--property=ActiveState' in args:
                controller.signal.getsignal(controller.signal.SIGTERM)(15, None)
            return ''
        with tempfile.TemporaryDirectory() as directory:
            with (patch.object(controller.sys, 'stdin', io.StringIO(json.dumps(request) + '\ngo\n')),
                  contextlib.redirect_stdout(io.StringIO()),
                  patch.object(controller, 'fetch_jit', return_value=jit_config()),
                  patch.object(controller, 'status', side_effect=lambda _r, state: events.append(state)),
                  patch.object(lifecycle, 'ADMISSIONS', Path(directory)),
                  patch.object(lifecycle, 'LOCK', Path(directory) / 'lock'),
                  patch.object(lifecycle, 'repository_allowed'),
                  patch.object(lifecycle, 'command', return_value='{}'),
                  patch.object(lifecycle, 'incus', side_effect=host),
                  patch.object(lifecycle, 'destroy', side_effect=lambda name: events.append('destroyed'))):
                with self.assertRaises(SystemExit):
                    controller.worker()
        self.assertEqual(events, ['installing', 'destroyed', 'terminated'])

    def test_wrong_identity_or_external_endpoint_refuses(self):
        request = controller.bootstrap(bootstrap()) | {'provider_id': 'ci-aaaaaaaaaaaa'}
        settings = {'ephemeral': True, 'disableUpdate': True,
                    'gitHubUrl': 'https://github.com/ItsVej/private', 'agentName': 'another-runner'}
        files = json.loads(base64.b64decode(jit_config(settings)))
        files['.credentials_rsaparams'] = 'e30='
        with patch.object(controller, 'garm', side_effect=lambda _r, suffix: base64.b64decode(files['.' + suffix.split('/')[1]])):
            with self.assertRaises(ValueError):
                controller.fetch_jit(request)
        with patch.object(controller.http.client, 'HTTPConnection') as connection:
            with self.assertRaises(ValueError):
                controller.garm(request | {'metadata-url': 'http://192.168.1.1/api/v1/metadata'}, 'credentials/runner')
            connection.assert_not_called()


if __name__ == '__main__':
    unittest.main()
