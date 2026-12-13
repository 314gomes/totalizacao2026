#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
binary="${script_dir}/target/release/data-ingester"

if ! command -v systemd-run >/dev/null 2>&1; then
    echo "error: systemd-run is required to apply the cgroup memory limit" >&2
    exit 127
fi

if [[ ! -x "${binary}" ]]; then
    echo "error: release binary not found: ${binary}" >&2
    echo "Build it with: cargo build --release --manifest-path ${script_dir}/Cargo.toml" >&2
    exit 127
fi

exec systemd-run \
    --scope \
    --user \
    --property=MemoryMax=550M \
    -- \
    "${binary}" "$@"
