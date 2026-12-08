#!/bin/sh
set -eu

: "${OPENVM_RUST_TOOLCHAIN:=nightly-2026-03-17}"

revision=$(git rev-parse --verify HEAD 2>/dev/null || true)
docker build --platform linux/amd64 \
  --build-arg OPENVM_RUST_TOOLCHAIN="${OPENVM_RUST_TOOLCHAIN}" \
  --build-arg SCROLL_ZKVM_GIT_REVISION="$revision" \
  -t build-guest:local .

container_id=$(docker create --platform linux/amd64 build-guest:local make build-guest-local)
trap 'docker rm -f "$container_id" >/dev/null 2>&1 || true' EXIT
docker start -a "$container_id" || true
exit_code=$(docker inspect --format '{{.State.ExitCode}}' "$container_id")
if [ "$exit_code" -ne 0 ]; then
  echo "Guest build container exited with status $exit_code" >&2
  exit "$exit_code"
fi
# A failed start can leave the container in the created state with exit code 0.
[ "$(docker inspect --format '{{.State.Status}}' "$container_id")" = exited ]

mkdir -p releases/dev
for project in chunk batch; do
  for digest in exe vm; do
    file="${project}-circuit/${project}_${digest}_commit.rs"
    docker cp "${container_id}:/app/crates/circuits/${file}" "crates/circuits/${file}"
  done
done
docker cp "${container_id}:/app/releases/dev/." releases/dev/
