import json
import unittest
import configure


class ConfigTest(unittest.TestCase):
    def config(self, **changes):
        return dict(guest_hostname='bot.example.net', guest_zone='example.net',
                    owner_access_zone='example.com', owner_hostnames=['fleet.example.com', 'ssh.example.com'], **changes)

    def test_domains_fail_closed(self):
        good = self.config()
        self.assertEqual(configure.validate(good), 'bot.example.net')
        for key, value in [
            ('guest_hostname', 'bot.example.com'), ('guest_hostname', 'fleet.example.com'),
            ('guest_hostname', 'BOT.example.net'), ('guest_hostname', '127.0.0.1'),
            ('guest_hostname', 'bot.example.net.'), ('guest_hostname', 'https://bot.example.net'),
            ('guest_zone', 'other.net'), ('guest_zone', 'example.com'),
            ('owner_hostnames', []), ('owner_hostnames', ['app.example.net']),
        ]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                configure.validate({**good, key: value})

    def test_parent_of_trusted_domain_is_rejected(self):
        for guest, trusted in [('example.org', 'rp.example.org'),
                               ('other.test', 'fleet.other.test'),
                               ('owner.test', 'sub.owner.test')]:
            config = {**self.config(), 'guest_hostname': guest, 'guest_zone': guest,
                      'owner_access_zone': 'access.separate.test', 'owner_hostnames': [trusted]}
            with self.subTest(guest=guest, trusted=trusted), self.assertRaises(ValueError):
                configure.validate(config)

    def test_publication_and_runtime_contract(self):
        files = configure.render(self.config())
        self.assertEqual(json.loads(files['deployment.json'])['broker_base_url'],
                         'http://10.231.0.1:8444/v1')
        self.assertEqual(json.loads(files['deployment.json'])['egress_additions'], ['exp.host:443'])
        self.assertIn('does not sign you in', files['phone.html'])
        self.assertNotIn('token', files['phone.html'])


if __name__ == '__main__':
    unittest.main()
