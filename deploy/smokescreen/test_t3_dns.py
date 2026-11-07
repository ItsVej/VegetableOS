import importlib.util
import pathlib
import struct
import unittest
spec = importlib.util.spec_from_file_location('dns', pathlib.Path(__file__).with_name('t3-dns.py'))
dns = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dns)

class DNSTests(unittest.TestCase):
    def query(self, name, kind):
        return struct.pack('!6H', 42, 256, 1, 0, 0, 0) + b''.join(bytes([len(label)])+label.encode() for label in name.split('.')) + b'\x00' + struct.pack('!HH',kind,1)
    def test_only_discovery_queries(self):
        for name, kind in dns.NAMES.items():
            query = self.query(name,kind)
            self.assertEqual(dns.question(query),query)
        for name, kind in [('evil.argotunnel.com',1),('region1.v2.argotunnel.com',28),('example.com',1),('_v2-origintunneld._tcp.argotunnel.com',16)]:
            self.assertIsNone(dns.question(self.query(name,kind)))

    def test_source_must_match_an_explicit_workspace_grant(self):
        import tempfile
        import json
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            state, grants = root / 'state', root / 'grants'
            state.mkdir()
            grants.mkdir()
            (state / '10.231.1.2.json').write_text(json.dumps({'workspace':'alpha'}))
            (grants / 'alpha.json').write_text(json.dumps({'address':'10.231.1.2','install_until':100}))
            with patch.object(dns,'STATE',state), patch.object(dns,'GRANTS',grants):
                self.assertTrue(dns.approved('10.231.1.2'))
                (grants / 'alpha.json').write_text(json.dumps({'address':'10.231.1.3','install_until':100}))
                self.assertFalse(dns.approved('10.231.1.2'))
                (grants / 'alpha.json').unlink()
                with self.assertRaises(FileNotFoundError): dns.approved('10.231.1.2')

    def test_denied_queries_reply_empty_immediately_without_upstream_or_grant_bypass(self):
        from unittest.mock import Mock, patch
        for name, kind in [('region1.v2.argotunnel.com',28),('cfd-features.argotunnel.com',1),('example.com',1)]:
            query = self.query(name,kind)
            for authorized in (True, False):
                channel = Mock()
                with patch.object(dns,'approved',return_value=authorized), patch.object(dns.socket,'socket') as upstream:
                    dns.Handler((query,channel),('10.231.1.2',12345),None)
                upstream.assert_not_called()
                if authorized:
                    response = channel.sendto.call_args[0][0]
                    self.assertEqual(struct.unpack('!6H',response[:12]),(42,0x8180,1,0,0,0))
                    self.assertEqual(response[12:],query[12:])
                    self.assertEqual(channel.sendto.call_args[0][1],('10.231.1.2',12345))
                else:
                    channel.sendto.assert_not_called()
