#!/usr/bin/env python3

import argparse
import glob
from pathlib import Path
from typing import Optional, Sequence
import duckdb


def parse_arguments(
	argv: Optional[Sequence[str]] = None,
) -> tuple[list[Path], list[Path], Path, dict[str, str]]:
	parser = argparse.ArgumentParser(
		description="Select DuckDB files to concatenate and an output database path."
	)
	parser.add_argument(
		"databases",
		nargs="+",
		help="input database paths or glob patterns, e.g. 'data/*.db'",
	)
	parser.add_argument(
		"--schema-def-files",
		nargs="+",
		required=True,
		help="SQL schema definition paths or glob patterns, e.g. 'schemas/*.sql'",
	)
	parser.add_argument(
		"-o",
		"--output",
		required=True,
		type=Path,
		help="path for the output database",
	)
	parser.add_argument(
		"--threads",
		type=int,
		help="number of DuckDB threads to use",
	)
	parser.add_argument(
		"--preserve-insertion-order",
		action=argparse.BooleanOptionalAction,
		default=False,
		help="preserve insertion order (use --no-preserve-insertion-order to disable)",
	)
	parser.add_argument(
		"--memory-limit",
		default="100MB",
		help="DuckDB memory limit, e.g. 512MB or 4GB (default: 100MB)",
	)
	args = parser.parse_args(argv)

	databases = list(
		dict.fromkeys(
			Path(match)
			for pattern in args.databases
			for match in sorted(glob.glob(pattern, recursive=True))
		)
	)
	schema_def_files = list(
		dict.fromkeys(
			Path(match)
			for pattern in args.schema_def_files
			for match in sorted(glob.glob(pattern, recursive=True))
		)
	)
	if not databases:
		parser.error("no database files matched the supplied paths or patterns")
	if not schema_def_files:
		parser.error("no schema definition files matched the supplied paths or patterns")

	config: dict[str, str] = {"memory_limit": args.memory_limit}
	if args.threads is not None:
		config["threads"] = str(args.threads)
	config["preserve_insertion_order"] = str(args.preserve_insertion_order).lower()

	return databases, schema_def_files, args.output, config


def main() -> None:
	databases, schema_def_files, output_database, config = parse_arguments()

	# exit with error if already exists
	if output_database.exists():
		print(f"Error: output database {output_database} already exists")
		exit(1)

	# connect with maximum memory
	out_con = duckdb.connect(str(output_database), read_only=False, config=config)
	out_con.execute("SET enable_progress_bar = true;")

	table_names = [
			"entidadeResultadoRDV",
			"historicoCodigosCarga",
			"eleicoes",
			"votosCargos",
			"votos",
			"logurna_staging"
		]

	STAGING_SCHEMA = "staging"
	FINAL_SCHEMA = "main"

	# transaction.execute_batch(& format!("CREATE SCHEMA IF NOT EXISTS {FINAL_SCHEMA}; USE {FINAL_SCHEMA};"))?;
	out_con.execute(f"CREATE SCHEMA IF NOT EXISTS {FINAL_SCHEMA}; USE {FINAL_SCHEMA};")

	# create tables in the main schema based on the sql files
	for schema_def_file in schema_def_files:
		schema_input = schema_def_file.read_text()
		out_con.execute(schema_input)

	for db in databases:
		print(f"Concatenating {db} into {output_database}")

		# attache the source db as read only
		out_con.execute(f"ATTACH DATABASE '{db}' AS staging_db (READ_ONLY);")

		# move each table from staging schema (in the staging db) to main schema
		for t in table_names:
			print(f"Copying table {t} from staging_db.{STAGING_SCHEMA} to {FINAL_SCHEMA}")
			out_con.execute(f"INSERT INTO {FINAL_SCHEMA}.{t} SELECT * FROM staging_db.{STAGING_SCHEMA}.{t};")

		# detach the source db
		out_con.execute("DETACH DATABASE staging_db;")

if __name__ == "__main__":
	main()