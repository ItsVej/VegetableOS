import importlib.util
import ipaddress
import pathlib
import unittest
from unittest.mock import patch, Mock
import socket
import socketserver
import threading
import time
import tempfile
import json

spec = importlib.util.spec_from_file_location('guard', pathlib.Path(__file__).with_name('guard.py'))
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)

class PolicyTests(unittest.TestCase):
    def test_exact_https_names_only(self):
        self.assertEqual(guard.destination('example.com:443', ['example.com']), 'example.com')
        for target in ['evil.example.com:443', 'example.com.evil:443', 'example.com:80',
                       '127.0.0.1:443', 'example.com.:443', 'EXAMPLE.COM:443', 'example.com:443/x']:
            with self.assertRaises(ValueError):
                guard.destination(target, ['example.com'])

    def test_workspace_grants_are_exact_and_expire(self):
        with tempfile.TemporaryDirectory() as directory:
            policies = pathlib.Path(directory)
            (policies / 'workspaces').mkdir()
            (policies / 'workspaces' / 'alpha.json').write_text(json.dumps({'example.com': 200}))
            with patch.object(guard, 'POLICIES', policies), patch.object(guard.time, 'time', return_value=100):
                self.assertEqual(guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2'), ['ssh.github.com', 'example.com'])
                self.assertEqual(guard.workspace_policy({'workspace':'beta'}, [], '10.231.1.3'), ['ssh.github.com'])
            with patch.object(guard, 'POLICIES', policies), patch.object(guard.time, 'time', return_value=200):
                self.assertEqual(guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2'), ['ssh.github.com'])
            with self.assertRaises(ValueError):
                guard.workspace_policy({'workspace':'../alpha'}, [], '10.231.1.2')

    def test_all_dns_answers_checked_and_connection_pinned(self):
        self.assertEqual(guard.checked_addresses(['93.184.216.34']), ['93.184.216.34'])
        for ip in ['127.0.0.1','10.0.0.1','172.16.0.1','192.168.1.1','100.64.0.1',
                   '169.254.169.254','0.0.0.0','224.0.0.1','192.0.2.1','198.18.0.1',
                   '::1','fe80::1','::ffff:93.184.216.34','2606:4700::1111']:
            with self.assertRaises(ValueError):
                guard.checked_addresses(['93.184.216.34',ip])
        with self.assertRaises(ValueError):
            guard.checked_addresses([])

    def test_policy_and_numeric_labels(self):
        for policy in ("example.com", {}, [123], None):
            with self.assertRaises(ValueError):
                guard.destination('example.com:443', policy)
        for host in ('1.2.3', '0x7f.1', 'example.0xff'):
            with self.assertRaises(ValueError):
                guard.destination(host + ':443', [host])

    def test_resolver_asks_for_ipv4_and_ignores_aaaa(self):
        answers = [(socket.AF_INET, 1, 6, '', ('93.184.216.34', 443)),
                   (socket.AF_INET6, 1, 6, '', ('2606:4700::1111', 443, 0, 0))]
        with patch.object(socket, 'getaddrinfo', return_value=answers) as resolver:
            self.assertEqual(guard.resolve('dual.test'), ['93.184.216.34'])
            self.assertEqual(resolver.call_args.kwargs['family'], socket.AF_INET)

    def test_overall_header_deadline(self):
        stream = Mock()
        stream.recv.return_value = b'x'
        with patch.object(guard.time, 'monotonic', side_effect=[0, 1, 9, 10]):
            with self.assertRaises(ValueError):
                guard.headers(stream)
        self.assertEqual(stream.recv.call_count, 2)

    def test_tunnel_lifetime(self):
        client, upstream = Mock(), Mock()
        client.recv.return_value = b'active'
        with patch.object(guard, 'TUNNEL_SECONDS', 2), patch.object(guard.time, 'monotonic', side_effect=[0, 0, 1, 1, 2]), patch.object(guard.select, 'select', return_value=([client], [], [])):
            guard.tunnel(client, upstream)
        upstream.sendall.assert_called_once_with(b'active')

    def test_bind_before_bridge_address_exists(self):
        with guard.Server(('192.0.2.123', 0), guard.Guard) as server:
            self.assertEqual(server.server_address[0], '192.0.2.123')

    def test_bad_backend_response_denied(self):
        identity, policy, upstream, client = Mock(), Mock(), Mock(), Mock()
        identity.read_text.return_value = '{"template":"test"}'
        policy.read_text.return_value = '["example.com"]'
        upstream.__enter__ = Mock(return_value=upstream)
        upstream.__exit__ = Mock(return_value=False)
        client.recv.side_effect = list(bytes([c]) for c in b'CONNECT example.com:443 HTTP/1.1\r\n\r\n')
        with patch.object(guard, 'STATE') as state, patch.object(guard, 'POLICIES') as policies, patch.object(guard, 'resolve', return_value=['93.184.216.34']), patch.object(socket, 'create_connection', return_value=upstream), patch.object(guard, 'headers', side_effect=[b'CONNECT example.com:443 HTTP/1.1\r\n\r\n', b'broken\r\n\r\n']):
            state.__truediv__.return_value = identity
            policies.__truediv__.return_value = policy
            guard.Guard(client, ('10.231.1.2', 1), Mock())
        self.assertIn(b'403 Forbidden', client.sendall.call_args.args[0])

    def test_freebind_and_per_source_slots(self):
        done = threading.Event()
        class Hold(socketserver.BaseRequestHandler):
            def handle(self):
                done.wait(2)
        with patch.object(guard, 'SOURCE_LIMIT', 1):
            with guard.Server(('127.0.0.1', 0), Hold) as server:
                self.assertEqual(server.socket.getsockopt(socket.SOL_IP, socket.IP_FREEBIND), 1)
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    with socket.create_connection(server.server_address) as first:
                        for _ in range(100):
                            if server.sources: break
                            time.sleep(.01)
                        with socket.create_connection(server.server_address) as second:
                            second.settimeout(1)
                            self.assertEqual(second.recv(1), b'')
                        self.assertEqual(server.sources, {'127.0.0.1': 1})
                finally:
                    done.set()
                    server.shutdown()
                    thread.join()

    def test_smokescreen_backend_is_loopback_only(self):
        self.assertEqual(guard.backend_config(), 'ip: 127.0.0.1\nport: 4751\n')

if __name__ == '__main__':
    unittest.main()

class T3ConnectTests(unittest.TestCase):
    def test_connect_exact_hosts_install_expiry_and_removal(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            connect = root / 'workspaces' / 't3-connect'
            connect.mkdir(parents=True)
            grant = connect / 'alpha.json'
            grant.write_text(json.dumps({'address':'10.231.1.2','install_until':200}))
            with patch.object(guard, 'POLICIES', root), patch.object(guard.time, 'time', return_value=100):
                self.assertEqual(set(guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2')), {'ssh.github.com','clerk.t3.codes','relay.t3.codes','github.com','release-assets.githubusercontent.com','objects.githubusercontent.com','api.github.com','registry.npmjs.org','t3.codes'})
                self.assertEqual(guard.workspace_policy({'workspace':'beta'}, [], '10.231.1.3'), ['ssh.github.com'])
            with patch.object(guard, 'POLICIES', root), patch.object(guard.time, 'time', return_value=200):
                self.assertEqual(guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2'), ['ssh.github.com','clerk.t3.codes','relay.t3.codes','github.com','release-assets.githubusercontent.com','objects.githubusercontent.com'])
                permanent = guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2')
                for host in ['github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com']:
                    self.assertEqual(guard.destination(host + ':443', permanent), host)
                    for target in [host + ':80', host + ':7844', 'evil.' + host + ':443', host + '.evil:443']:
                        with self.assertRaises(ValueError):
                            guard.destination(target, permanent)
                for host in ['api.github.com', 'registry.npmjs.org', 't3.codes']:
                    with self.assertRaises(ValueError):
                        guard.destination(host + ':443', permanent)
                with self.assertRaises(ValueError):
                    guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.3')
                grant.write_text(json.dumps({'address':'10.231.1.2','install_until':'forever'}))
                with self.assertRaises(ValueError):
                    guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2')
                grant.unlink()
                self.assertEqual(guard.workspace_policy({'workspace':'alpha'}, [], '10.231.1.2'), ['ssh.github.com'])
