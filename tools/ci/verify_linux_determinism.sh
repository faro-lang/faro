#!/usr/bin/env bash
# Local cross-OS byte-determinism verifier (native macOS vs. Linux Docker container).
# Builds `faro` on both host and `rust:stable-bookworm` (with `z3` installed), emits
# SHA-256 manifests via `tools/ci/verify_gates.py`, and asserts byte-for-byte parity.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PLATFORM="${FARO_DOCKER_PLATFORM:-linux/amd64}"
TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/faro_det_cross_os.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

HOST_MANIFEST="$TMP_DIR/host.sha256"
LINUX_MANIFEST="$TMP_DIR/linux.sha256"

echo "==> [1/3] Building native host faro binary and emitting host SHA-256 manifest"
(cd "$REPO_ROOT" && make build)
python3 "$REPO_ROOT/tools/ci/verify_gates.py" \
  --faro-bin "$REPO_ROOT/target/debug/faro" \
  --repo-root "$REPO_ROOT" \
  --emit-determinism-manifest "$HOST_MANIFEST"

echo "==> [2/3] Building Linux ($PLATFORM) faro binary in Docker (with z3) and emitting Linux SHA-256 manifest"
docker run --rm --platform "$PLATFORM" \
  -v "$REPO_ROOT:/work:ro" \
  -v "$TMP_DIR:/out" \
  rust:bookworm \
  bash -euo pipefail -c '
    apt-get update -qq >/dev/null
    apt-get install -y -qq z3 python3 >/dev/null
    z3 --version
    mkdir -p /tmp/src
    cp -a /work/Cargo.toml /work/Cargo.lock /work/crates /work/examples /work/tools /tmp/src/
    cd /tmp/src
    cargo build --locked --bin faro
    python3 tools/ci/verify_gates.py \
      --faro-bin target/debug/faro \
      --repo-root /tmp/src \
      --check-examples \
      --require-z3
    python3 tools/ci/verify_gates.py \
      --faro-bin target/debug/faro \
      --repo-root /tmp/src \
      --emit-determinism-manifest /out/linux.sha256
  '

echo "==> [3/3] Diffing host vs. Linux ($PLATFORM) SHA-256 manifests"
python3 "$REPO_ROOT/tools/ci/verify_gates.py" \
  --diff-manifests "$HOST_MANIFEST" "$LINUX_MANIFEST"
