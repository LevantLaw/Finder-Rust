#!/bin/bash
set -euo pipefail
exec python3 "$(cd "$(dirname "$0")/.." && pwd)/run.py" testing run "$@"
