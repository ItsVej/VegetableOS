import importlib.util
import json
import pathlib
import socket
import struct
import tempfile
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location('edge', pathlib.Path(__file__).with_name('t3-edge.py'))
edge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(edge)


class EdgeTests(unittest.TestCase):
    def test_original_destination_is_exact_ipv4_tcp_edge_port(self):
        for address, port, allowed in [('198.41.192.1', 7844, True), ('198.41.200.254', 7844, True),
                                       ('198.41.193.1', 7844, False), ('198.41.192.1', 443, False),
                                       ('10.231.0.1', 7844, False), ('192.168.1.200', 7844, False),
                                       ('10.231.2.3', 7844, False)]:
            channel = Mock()
            channel.getsockopt.return_value = struct.pack('H', socket.AF_INET) + struct.pack('!H', port) + socket.inet_aton(address) + bytes(8)
            if allowed:
                self.assertEqual(edge.destination(channel), (address, port))
            else:
                with self.assertRaises(ValueError):
                    edge.destination(channel)

    def test_grant_is_source_bound_and_revocation_closes_access(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            state, grants = root / 'state', root / 'grants'
            state.mkdir()
            grants.mkdir()
            (state / '10.231.1.2.json').write_text(json.dumps({'workspace': 'alpha'}))
            grant = grants / 'alpha.json'
            grant.write_text(json.dumps({'address': '10.231.1.2'}))
            with patch.object(edge, 'STATE', state), patch.object(edge, 'GRANTS', grants):
                self.assertTrue(edge.approved('10.231.1.2'))
                grant.write_text(json.dumps({'address': '10.231.1.3'}))
                self.assertFalse(edge.approved('10.231.1.2'))
                grant.unlink()
                with self.assertRaises(FileNotFoundError):
                    edge.approved('10.231.1.2')

    def test_unapproved_or_direct_host_connection_never_dials(self):
        handler = object.__new__(edge.Handler)
        handler.client_address = ('10.231.1.2', 20000)
        handler.request = Mock()
        with patch.object(edge, 'approved', return_value=False), patch.object(edge.socket, 'create_connection') as dial:
            handler.handle()
            dial.assert_not_called()
        with patch.object(edge, 'approved', return_value=True), patch.object(edge, 'destination', side_effect=ValueError), patch.object(edge.socket, 'create_connection') as dial:
            handler.handle()
            dial.assert_not_called()

    def test_relay_preserves_bytes_and_half_close_without_network(self):
        import threading
        client, guest = socket.socketpair()
        upstream, cloud = socket.socketpair()
        with client, guest, upstream, cloud:
            thread = threading.Thread(target=edge.relay, args=(client, upstream, lambda: True))
            thread.start()
            guest.settimeout(2)
            cloud.settimeout(2)
            guest.sendall(b'opaque TLS request')
            guest.shutdown(socket.SHUT_WR)
            self.assertEqual(cloud.recv(100), b'opaque TLS request')
            self.assertEqual(cloud.recv(100), b'')
            cloud.sendall(b'opaque TLS reply')
            cloud.shutdown(socket.SHUT_WR)
            self.assertEqual(guest.recv(100), b'opaque TLS reply')
            self.assertEqual(guest.recv(100), b'')
            thread.join(2)
            self.assertFalse(thread.is_alive())
