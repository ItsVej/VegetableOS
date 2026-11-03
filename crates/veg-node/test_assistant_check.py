import io
import json
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).with_name('assistant-check.py')


class Response(io.BytesIO):
    status = 200


class ProbeTest(unittest.TestCase):
    def probe(self, fail=False):
        calls = []

        class Opener:
            def open(self, request, timeout):
                url = request if isinstance(request, str) else request.full_url
                calls.append(request)
                if url.endswith('/global/health'):
                    body = {'version': '1.19.5'}
                elif url.endswith('/doc'):
                    body = {'openapi': '3.1.0', 'info': {'version': '1.0.0'}}
                elif url.endswith('/mcp'):
                    body = {'error': 'refused'} if fail else {'result': {'serverInfo': {'name': 'vegetableos-fleet'}}}
                else:
                    body = {'status': 'completed'}
                return Response(json.dumps(body).encode())

        with patch('urllib.request.build_opener', return_value=Opener()), \
             patch.object(Path, 'read_text', return_value='synthetic-capability'), \
             patch('time.sleep'):
            runpy.run_path(str(SCRIPT))
        return calls

    def test_actual_probes_use_only_codex_and_existing_guest_capability(self):
        calls = self.probe()
        self.assertEqual(len(calls), 4)
        model = calls[-1]
        self.assertEqual(json.loads(model.data), {
            'model': 'gpt-6.1-sol', 'input': 'Reply OK.', 'max_output_tokens': 16})
        self.assertEqual(model.get_header('Authorization'), 'Bearer synthetic-capability')
        self.assertIsNone(calls[-2].get_header('Authorization'))

    def test_fleet_refusal_aborts_acceptance(self):
        with self.assertRaises(SystemExit) as failure:
            self.probe(fail=True)
        self.assertEqual(failure.exception.code, 1)


if __name__ == '__main__':
    unittest.main()
