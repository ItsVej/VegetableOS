import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('workspace_ssh', Path(__file__).with_name('workspace-ssh.py'))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)


class WorkspaceSSHTests(unittest.TestCase):
    def test_install_is_private_repeatable_and_preserves_personal_configuration(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'home').mkdir()
            home = root / 'home/ubuntu'
            home.mkdir()
            (home / '.ssh').mkdir()
            personal = home / '.ssh/config'
            personal.write_text('Host personal\n    IdentityFile ~/.ssh/personal\n')
            payload = {'private_key': 'fixture-private', 'public_key': 'fixture-public',
                       'proxy': Path(__file__).with_name('ssh-connect.py').read_text(),
                       'known_hosts': Path(__file__).with_name('github_known_hosts').read_text()}
            for _ in range(2):
                installer.install(payload, root, os.getuid(), os.getuid())
            private = home / '.ssh/vegetableos_ed25519'
            self.assertEqual(private.stat().st_mode & 0o777, 0o600)
            self.assertEqual(private.read_text(), 'fixture-private')
            self.assertEqual(personal.read_text(), 'Host personal\n    IdentityFile ~/.ssh/personal\n')
            config = (root / 'etc/ssh/ssh_config.d/50-vegetableos-git.conf').read_text()
            self.assertIn('Port 443', config)
            self.assertIn('Host ws-*', config)
            private.unlink()
            outside = root / 'untouched'
            outside.write_text('sentinel')
            private.symlink_to(outside)
            with self.assertRaises(ValueError):
                installer.install(payload, root, os.getuid(), os.getuid())
            self.assertEqual(outside.read_text(), 'sentinel')

    def test_proxy_keeps_ssh_banner_and_refuses_unapproved_ports(self):
        import socket
        import threading
        from unittest.mock import patch
        spec = importlib.util.spec_from_file_location('ssh_proxy', Path(__file__).with_name('ssh-connect.py'))
        proxy = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(proxy)
        client, server = socket.socketpair()
        client.settimeout(1)
        server.settimeout(1)
        requests = []
        def respond():
            request = b''
            while not request.endswith(b'\r\n\r\n'):
                request += server.recv(1)
            requests.append(request)
            server.sendall(b'HTTP/1.1 200 Connection Established\r\n\r\nSSH-2.0-fixture\r\n')
        thread = threading.Thread(target=respond)
        thread.start()
        try:
            with patch.object(proxy.socket, 'create_connection', return_value=client) as dial:
                with self.assertRaises(ValueError):
                    proxy.connect('ssh.github.com', '22')
                dial.assert_not_called()
                channel = proxy.connect('ssh.github.com', '443')
            channel.settimeout(1)
            self.assertEqual(channel.recv(100), b'SSH-2.0-fixture\r\n')
            self.assertIn(b'CONNECT ssh.github.com:443 HTTP/1.1', requests[0])
        finally:
            client.close()
            server.close()
            thread.join(timeout=2)

    def test_peer_names_use_the_host_relay(self):
        import socket
        import threading
        from unittest.mock import patch
        spec = importlib.util.spec_from_file_location('ssh_proxy', Path(__file__).with_name('ssh-connect.py'))
        proxy = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(proxy)
        for reply, ok, host in [(b'OK\nSSH-2.0-peer\r\n', True, 'ws-demo'), (b'OK\nSSH-2.0-peer\r\n', True, 'ws-demo.node-a'), (b'NO workspace demo was not found\n', False, 'ws-demo')]:
            client, server = socket.socketpair()
            client.settimeout(1)
            server.settimeout(1)
            received = []
            def respond():
                request = b''
                while not request.endswith(b'\n'):
                    request += server.recv(1)
                received.append(request)
                server.sendall(reply)
            thread = threading.Thread(target=respond)
            thread.start()
            try:
                with patch.object(proxy.socket, 'create_connection', return_value=client) as dial:
                    if ok:
                        channel = proxy.peer(host)
                        channel.settimeout(1)
                        self.assertEqual(channel.recv(100), b'SSH-2.0-peer\r\n')
                    else:
                        with self.assertRaisesRegex(ValueError, 'not found'):
                            proxy.peer(host)
                    self.assertEqual(dial.call_args.args[0], ('10.231.0.1', 4763))
                self.assertEqual(received, [host.encode() + b'\n'])
            finally:
                client.close()
                server.close()
                thread.join(timeout=2)
        for bad in ['ws-', 'ws-Demo', 'ws-a..b', 'demo']:
            with self.assertRaises(ValueError):
                proxy.peer(bad)

    def test_directory_swap_cannot_redirect_private_writes(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'home/ubuntu/.ssh').mkdir(parents=True)
            directory = root / 'home/ubuntu/.ssh'
            displaced = directory.with_name('original-ssh')
            outside = root / 'root-owned-target'
            outside.mkdir(mode=0o755)
            original_write = installer.write
            swapped = False
            def race(*args, **kwargs):
                nonlocal swapped
                if not swapped:
                    directory.rename(displaced)
                    directory.symlink_to(outside, target_is_directory=True)
                    swapped = True
                return original_write(*args, **kwargs)
            payload = {'private_key':'fixture-private','public_key':'fixture-public','proxy':'proxy','known_hosts':'known'}
            with patch.object(installer, 'write', side_effect=race):
                installer.install(payload, root, os.getuid(), os.getuid())
            self.assertFalse((outside / 'vegetableos_ed25519').exists())
            self.assertEqual(outside.stat().st_mode & 0o777, 0o755)
            self.assertEqual((displaced / 'vegetableos_ed25519').read_text(), 'fixture-private')
