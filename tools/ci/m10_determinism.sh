#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
exec python3 -B tools/ci/m10/portable.py --due --repeat 2 --compare
