#!/bin/sh
# 仅显式执行。使用本机已存在的 Alpine 镜像，禁止拉取、挂载宿主目录或发布端口。
set -eu
fixture_docker() {
  docker --host=unix:///var/run/docker.sock "$@"
}
name="dev-opshub-$(uuidgen | tr '[:upper:]' '[:lower:]')"
OPSHUB_DOCKER_FIXTURE=$(fixture_docker run -d --name "$name" --network none \
  --label opshub.fixture=isolated --pull never alpine:latest \
  sh -c 'printf before >/tmp/sample; echo ready; exec sleep 180')
test -n "$OPSHUB_DOCKER_FIXTURE"
trap 'fixture_docker rm -f "$OPSHUB_DOCKER_FIXTURE" >/dev/null' EXIT
export OPSHUB_DOCKER_FIXTURE
export OPSHUB_DOCKER_TEST=isolated
cargo test --locked --manifest-path src-tauri/Cargo.toml docker_fixture_ -- --ignored --test-threads=1
