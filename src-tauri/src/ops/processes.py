"""经已认证 SSH 会话运行。只采集进程名和资源统计，禁止读取参数和环境。"""

import json
import os
import pwd
import signal
import subprocess
import sys
from pathlib import Path

PROC = Path("/proc")
HZ = os.sysconf("SC_CLK_TCK")
PAGE = os.sysconf("SC_PAGE_SIZE")
BOOT = int(
    next(
        s.split()[1]
        for s in (PROC / "stat").read_text().splitlines()
        if s.startswith("btime ")
    )
)


def identity(pid: int) -> tuple:
    raw = (PROC / str(pid) / "stat").read_text(errors="replace")
    prefix, values = raw.rsplit(")", 1)
    fields = values.split()
    return prefix.split("(", 1)[1], fields, int(fields[19])


def processes() -> None:
    uptime = float((PROC / "uptime").read_text().split()[0])
    items = []
    for path in PROC.iterdir():
        if not path.name.isdecimal():
            continue
        try:
            pid = int(path.name)
            name, fields, ticks = identity(pid)
            uid = path.stat().st_uid
            try:
                user = pwd.getpwuid(uid).pw_name
            except KeyError:
                user = str(uid)
            age = max(1.0, uptime - ticks / HZ)
            cpu = round(100 * (int(fields[11]) + int(fields[12])) / HZ / age, 2)
            items.append(
                dict(
                    pid=pid,
                    name=name,
                    user=user,
                    parent=int(fields[1]),
                    state=fields[0],
                    threads=int(fields[17]),
                    cpu=cpu,
                    rss=int(fields[21]) * PAGE,
                    started=BOOT + ticks / HZ,
                    key=f"{pid}:{BOOT}:{ticks}",
                )
            )
        except (OSError, IndexError, ValueError):
            continue
    for row in sorted(items, key=lambda r: -r["cpu"]):
        print(json.dumps(row))


def inspect(action: str, key: str) -> None:
    pid, boot, ticks = map(int, key.split(":"))
    if action == "terminate":
        if (
            pid <= 1
            or not hasattr(os, "pidfd_open")
            or not hasattr(signal, "pidfd_send_signal")
        ):
            sys.exit(3)
        # 先持有内核句柄，再核实启动标识，避免信号发给复用了 PID 的新进程。
        fd = os.pidfd_open(pid)
    name, _, actual = identity(pid)
    if boot != BOOT or actual != ticks:
        sys.exit(4)
    if action == "terminate":
        signal.pidfd_send_signal(fd, signal.SIGTERM)
        return
    if action == "identify":
        print(json.dumps(name))
        return
    ports = []
    try:
        out = subprocess.check_output(
            ["ss", "-H", "-lntup"], timeout=5, stderr=subprocess.DEVNULL
        )
        for line in out.decode(errors="replace").splitlines():
            fields = line.split()
            if len(fields) >= 5 and f"pid={pid}," in line:
                ports.append(fields[0] + " " + fields[4])
    except (OSError, subprocess.SubprocessError):
        ports = None
    if identity(pid)[2] != ticks:
        sys.exit(4)
    print(json.dumps(ports))


if __name__ == "__main__":
    if sys.argv[1] == "processes":
        processes()
    else:
        inspect(sys.argv[1], sys.argv[2])
