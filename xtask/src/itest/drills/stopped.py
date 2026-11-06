# Inserted into guest-mcp's existing revoked-token probe; token stays in memory.
import time
control = urllib.request.Request('http://10.231.0.1:8444/v1/models', headers={'Authorization': 'Bearer ' + token})
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
with opener.open(control, timeout=2) as response:
    assert response.status == 200
print('STOPPED-TASK-CONTROL PASS')
started = time.monotonic()
process = subprocess.Popen(['veg-node', 'workspace', 'stop', 'alpha'])
try:
    while True:
        try:
            with opener.open(control, timeout=2) as response:
                assert response.status == 200
        except urllib.error.HTTPError as error:
            assert error.code == 401, error.code
            assert time.monotonic() - started < 5, 'broker denial exceeded five seconds'
            break
        assert time.monotonic() - started < 5, 'stopped task retained broker access'
        time.sleep(0.05)
    print('STOPPED-TASK-REVOKED PASS')
finally:
    # VM shutdown may take longer; the measured boundary is broker denial.
    assert process.wait(timeout=120) == 0
