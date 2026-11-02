import base64
import io
import os
import http.client
import importlib.util
import threading
import unittest
from unittest.mock import patch
from pathlib import Path

spec = importlib.util.spec_from_file_location('channel', Path(__file__).with_name('channel.py'))
channel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(channel)


class ChannelTests(unittest.TestCase):
    def test_exact_routes(self):
        for path in ['/config', '/mcp', '/auth', '/session/ses_a/abort/',
                     '/session/ses_a%2fabort', '/event?directory=/', '/owner/approvals']:
            for method in ['GET', 'POST', 'PATCH']:
                self.assertFalse(channel.allowed(method, path))
        self.assertTrue(channel.allowed('POST', '/session/ses_a/prompt_async'))
        self.assertFalse(channel.allowed('GET', '/session/ses_a/abort'))

    def test_host_auth_and_request_validation_before_incus(self):
        server = channel.http.server.ThreadingHTTPServer(('127.0.0.1', 0), channel.Handler)
        server.authorization = 'Basic ' + base64.b64encode(b'opencode:host-only-secret').decode()
        worker = threading.Thread(target=server.serve_forever)
        worker.start()
        try:
            with patch.object(channel.subprocess, 'Popen') as process:
                for path, auth, body, status in [
                    ('/session', '', '{}', 403),
                    ('/config', server.authorization, '{}', 403),
                    ('/session', server.authorization, '{"directory":"/"}', 400),
                    ('/session/ses_a/prompt_async', server.authorization, '{"parts":[{"type":"file"}]}', 400),
                ]:
                    connection = http.client.HTTPConnection(*server.server_address)
                    connection.request('POST', path, body, {'Authorization': auth})
                    self.assertEqual(connection.getresponse().status, status)
                    connection.close()
                process.assert_not_called()
                class Input(io.BytesIO):
                    def close(self):
                        pass
                child = process.return_value
                child.stdin = Input()
                read_fd, write_fd = os.pipe()
                os.write(write_fd, b'200\n{"id":"ses_test"}')
                os.close(write_fd)
                child.stdout = os.fdopen(read_fd, 'rb', buffering=0)
                child.poll.return_value = 0
                connection = http.client.HTTPConnection(*server.server_address)
                connection.request('POST', '/session', '{}', {'Authorization': server.authorization})
                response = connection.getresponse()
                self.assertEqual(response.status, 200)
                self.assertEqual(response.read(), b'{"id":"ses_test"}')
                connection.close()
                argv = process.call_args.args[0]
                self.assertEqual(argv[:5], ['/usr/bin/incus', 'exec', 'op-operator', '--', '/usr/bin/python3'])
                self.assertEqual(argv[-2:], ['POST', '/session'])
                self.assertNotIn('host-only-secret', repr(process.call_args))
                self.assertNotIn(server.authorization, repr(process.call_args))
                self.assertEqual(child.stdin.getvalue(), b'{}')

        finally:
            server.shutdown()
            server.server_close()
            worker.join()

    def test_disconnect_kills_idle_guest_helper_promptly(self):
        server = channel.http.server.ThreadingHTTPServer(('127.0.0.1', 0), channel.Handler)
        server.authorization = 'Basic test'
        worker = threading.Thread(target=server.serve_forever)
        worker.start()
        read_fd, write_fd = os.pipe()
        killed = threading.Event()
        try:
            with patch.object(channel.subprocess, 'Popen') as process:
                child = process.return_value
                child.stdout = os.fdopen(read_fd, 'rb', buffering=0)
                child.poll.return_value = None
                child.kill.side_effect = killed.set
                os.write(write_fd, b'200\n')
                connection = http.client.HTTPConnection(*server.server_address)
                connection.request('GET', '/event', headers={'Authorization': server.authorization})
                response = connection.getresponse()
                self.assertEqual(response.status, 200)
                response.close()
                connection.close()
                self.assertTrue(killed.wait(1), 'idle guest helper retained after downstream closed')
                self.assertIn('timeout=90', process.call_args.args[0][6])
        finally:
            os.close(write_fd)
            server.shutdown()
            server.server_close()
            worker.join()


if __name__ == '__main__':
    unittest.main()
