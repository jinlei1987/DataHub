# /// script
# requires-python = ">=3.12"
# dependencies = ["asyncssh==2.25.0", "bcrypt==5.1.0"]
# ///
"""只监听本机随机端口，提供隔离的 SSH、SFTP 和凭据往返测试。"""

import asyncio
import zipfile
import tarfile
import io
import os
from pathlib import Path
import secrets
import tempfile

import asyncssh


async def handle(process: asyncssh.SSHServerProcess) -> None:
    # 不执行收到的命令，固定回复只用于验证通道和退出码。
    if process.command:
        process.stdout.write("fixture-ok\n")
    else:
        process.stdout.write("terminal-ready\n")
        await process.stdin.readline()
    process.exit(0)


async def run(folder: Path) -> int:
    remote = folder / "remote"
    remote.mkdir()
    with zipfile.ZipFile(remote / "plain.zip", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("folder/test.txt", "hello")
    with zipfile.ZipFile(remote / "escape.zip", "w") as z:
        z.writestr("../bad", "invalid")
    with tarfile.open(remote / "plain.tgz", "w:gz") as t:
        item = tarfile.TarInfo("folder/test.txt")
        item.size = 5
        t.addfile(item, io.BytesIO(b"hello"))
    key = asyncssh.generate_private_key("ssh-ed25519")
    client = asyncssh.generate_private_key("ssh-ed25519")
    password = secrets.token_hex(24)
    client.write_private_key(folder / "client", passphrase=password)

    class Fixture(asyncssh.SSHServer):
        def connection_requested(
            self, dest_host: str, dest_port: int, orig_host: str, orig_port: int
        ) -> bool:
            return dest_host == "127.0.0.1" and dest_port > 1024

        def begin_auth(self, username: str) -> bool:
            return True

        def password_auth_supported(self) -> bool:
            return True

        def public_key_auth_supported(self) -> bool:
            return True

        def validate_password(self, username: str, submitted: str) -> bool:
            return username == "tester" and secrets.compare_digest(
                submitted, password
            )

        def validate_public_key(
            self, username: str, public: asyncssh.SSHKey
        ) -> bool:
            return username == "tester" and public == client.convert_to_public()

    async with asyncssh.listen(
        "127.0.0.1",
        0,
        server_factory=Fixture,
        server_host_keys=[key],
        process_factory=handle,
        sftp_factory=lambda chan: asyncssh.SFTPServer(chan, chroot=remote),
    ) as service:
        (folder / "fixture").write_text(
            f"{service.get_port()}\n{key.get_fingerprint()}\n{password}",
            encoding="utf-8",
        )
        proc = await asyncio.create_subprocess_exec(
            "cargo", "test", "--locked", "--manifest-path",
            "src-tauri/Cargo.toml", "ssh_fixture", "--", "--ignored",
            env={**os.environ, "OPSHUB_SSH_FIXTURE": str(folder)},
        )
        return await proc.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="opshub-ssh-") as temp:
        raise SystemExit(asyncio.run(run(Path(temp).resolve())))
