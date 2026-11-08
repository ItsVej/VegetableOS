import importlib.util,json,pathlib,tempfile,unittest,os
from unittest.mock import patch
spec=importlib.util.spec_from_file_location('accounts',pathlib.Path(__file__).with_name('accounts.py'))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class RoutingTests(unittest.TestCase):
 def test_defaults_persistence_reload_and_validation(self):
  with tempfile.TemporaryDirectory() as tmp:
   root=pathlib.Path(tmp);root.chmod(0o700)
   (root/'broker-key').write_text('fixture')
   self.assertTrue(m.routing(root)['enabled'])
   settings={'enabled':False,'subagents':False,'ttl_minutes':120,'rebind_on':'any'}
   with patch.object(m.subprocess,'run') as run:
    run.return_value.returncode=0
    result=m.set_routing(root,settings)
    self.assertTrue(result['active']);self.assertEqual(len(run.call_args_list),2)
   self.assertEqual(m.routing(root),settings)
   template={'access':{},'routing':{'retry':{'request-retry':0}}}
   generated=m.configuration(root,template,{})
   self.assertFalse(generated['routing']['session-affinity'])
   self.assertEqual(generated['routing']['session-affinity-ttl'],'120m')
   self.assertEqual(generated['routing']['retry'],{'request-retry':0})
   self.assertEqual((root/'routing.json').stat().st_mode & 0o777,0o600)
   for field,value in [('enabled',1),('ttl_minutes',True),('ttl_minutes',0),('ttl_minutes',1441),('rebind_on','evil')]:
    bad=dict(settings);bad[field]=value
    with self.assertRaises(ValueError):m.set_routing(root,bad)
   self.assertEqual(m.routing(root),settings)
   (root/'routing.json').unlink();(root/'routing.json').symlink_to('/etc/passwd')
   with self.assertRaises(ValueError):m.routing(root)
 def test_can_configure_before_first_provider_connection(self):
  with tempfile.TemporaryDirectory() as tmp:
   root=pathlib.Path(tmp)/'adapter'
   with patch.object(m.subprocess,'run') as run:
    run.return_value.returncode=3
    result=m.set_routing(root,dict(m.ROUTING_DEFAULTS))
    self.assertFalse(result['active']);run.assert_called_once()
   self.assertEqual(m.routing(root),m.ROUTING_DEFAULTS)
   self.assertFalse((root/'ready').exists())
if __name__=='__main__':unittest.main()
