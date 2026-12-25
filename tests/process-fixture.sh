#!/bin/sh
# 使用临时 Linux PID 命名空间，唯一信号目标为本脚本创建的 sleep。
set -eu
docker run --pull=never --rm --network none -i --read-only --cap-drop ALL \
  -v "$PWD/src-tauri/src/ops/processes.py:/fixture.py:ro" python:3.12-slim-bookworm python - <<'PY'
import json
import signal
import subprocess as sp
def run(*args):
    return sp.check_output(["python", "-I", "/fixture.py", *args], text=True)
child = sp.Popen(["sleep", "60"])
record = next(p for p in map(json.loads, run("processes").splitlines()) if p["pid"] == child.pid)
key = record["key"]
assert json.loads(run("identify",key)) == "sleep"
assert json.loads(run("processPorts",key)) in (None, [])
try:
    run("terminate",key+"1")
except sp.CalledProcessError as exc:
    assert exc.returncode == 4
else:
    raise AssertionError("expected stale process refusal")
assert child.poll() is None
run("terminate",key)
assert child.wait(timeout=3) == -signal.SIGTERM
print("PID identity and TERM OK")
PY
