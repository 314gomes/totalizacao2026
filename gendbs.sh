RUST_BACKTRACE=1
DATA_PATH=${1:?Usage: $0 DATA_PATH MANIFEST_PATH [cargo-arguments...]}
MANIFEST_PATH=${2:?Usage: $0 DATA_PATH MANIFEST_PATH [cargo-arguments...]}
shift 2

for t in 1 2; do
  for state in AC AL AP AM BA CE DF ES GO MA MT MS MG PA PB PR PE PI RJ RN RS RO RR SC SP SE TO ZZ; do
    SUFIX="${t}t_${state}"
    echo "Processing ${SUFIX}..."
    
    ZIP_ARCHIVE="${DATA_PATH}/bu_imgbu_logjez_rdv_vscmr_2026_${SUFIX}.zip"
    DB_PATH="${DATA_PATH}/database_${SUFIX}.db"

    # run with all other params
    cargo run --manifest-path "$MANIFEST_PATH" -r -- --db-path "$DB_PATH" --zip-archives "$ZIP_ARCHIVE" "$@"
  done
done
