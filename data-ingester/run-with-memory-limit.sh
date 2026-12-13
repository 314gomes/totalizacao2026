#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
binary="${script_dir}/target/release/data-ingester"
duckdb_library_dir=""

if ! command -v systemd-run >/dev/null 2>&1; then
    echo "error: systemd-run is required to apply the cgroup memory limit" >&2
    exit 127
fi

if [[ ! -x "${binary}" ]]; then
    echo "error: release binary not found: ${binary}" >&2
    echo "Build it with: cargo build --release --manifest-path ${script_dir}/Cargo.toml" >&2
    exit 127
fi

for candidate in "${script_dir}"/target/release/build/libduckdb-sys/*/out; do
    if [[ -f "${candidate}/libduckdb.so" ]]; then
        duckdb_library_dir="${candidate}"
        break
    fi
done

if [[ -z "${duckdb_library_dir}" ]]; then
    echo "error: libduckdb.so not found in the release build output" >&2
    echo "Build it with: cargo build --release --manifest-path ${script_dir}/Cargo.toml" >&2
    exit 127
fi

duckdb_ld_library_path="${duckdb_library_dir}"
if [[ -n "${LD_LIBRARY_PATH:-}" ]]; then
    duckdb_ld_library_path+=":${LD_LIBRARY_PATH}"
fi

exec systemd-run \
    --scope \
    --user \
    --property=MemoryMax=550M \
    -- \
    env "LD_LIBRARY_PATH=${duckdb_ld_library_path}" \
    "${binary}" "$@"
