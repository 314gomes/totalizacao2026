import argparse
from pathlib import Path
import duckdb


def parse_arguments(
	argv: list[str] | None = None,
) -> tuple[Path, str, dict[str, str]]:
	parser = argparse.ArgumentParser(
		description="Open a DuckDB database and inspect a schema."
	)
	parser.add_argument(
		"database",
		type=Path,
		help="path to the DuckDB database file",
	)
	parser.add_argument(
		"schema",
		help="schema name to select",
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

	config: dict[str, str] = {"memory_limit": args.memory_limit}
	if args.threads is not None:
		config["threads"] = str(args.threads)
	config["preserve_insertion_order"] = str(args.preserve_insertion_order).lower()

	return args.database, args.schema, config


def quote_identifier(identifier: str) -> str:
	return '"' + identifier.replace('"', '""') + '"'


if __name__ == "__main__":
	database, schema, config = parse_arguments()

	with duckdb.connect(str(database), read_only=True, config=config) as con:
		con.sql(f"USE {quote_identifier(schema)};").show()

		con.sql("PRAGMA show_tables;").show()

		# con.sql("SHOW TABLES;").show()
		con.sql("""
		SELECT * FROM entidadeResultadoRDV;
		""").show()


		# con.sql("""
		# SELECT COUNT(urna.correspondenciaResultado.carga.numeroInternoUrna),
		# COUNT(DISTINCT urna.correspondenciaResultado.carga.numeroInternoUrna)
		# FROM entidadeResultadoRDV;
		# """).show()


		con.sql("""
		SELECT * FROM historicoCodigosCarga;
		""").show()

		con.sql("""
		SELECT * FROM eleicoes;
		""").show()

		con.sql("""
		SELECT * FROM votosCargos;
		""").show()

		con.sql("""
		SELECT * FROM votos;
		""").show()

		# count votes for president (cargoConstitucional = 1)
		con.sql("""
		SELECT COUNT(*) as votes_for_president_rdv
		FROM votos
		WHERE idCargo_typeEnum = 'cargoConstitucional'
		AND idCargo_value = 1;
		""").show()

		# count how many were cast for each candidate (digitacao)
		con.sql("""
		SELECT digitacao, COUNT(*) FROM votos WHERE idCargo_typeEnum = 'cargoConstitucional' AND idCargo_value = 1 GROUP BY digitacao
		ORDER BY COUNT(*) DESC;
		""").show()

		# count how many log lines were processed
		con.sql("""
			SELECT COUNT(*) as log_lines_count
			FROM logurna_staging;
		""").show()

		# count how many votes appear in the log lines
		con.sql("""
			SELECT COUNT(*) as votes_count_from_logs FROM logurna_staging
			WHERE logurna_staging.log_message == 'O voto do eleitor foi computado'
		""").show()

		# count log lines containing NULL fields
		con.sql("""
			SELECT COUNT(*) as log_lines_with_null_fields_count
			FROM logurna_staging
			WHERE COLUMNS(*) IS NULL;
		""").show()

		# list ballots whose count of votes in the log lines does not match the count of votes in the votos table
		# also select the type of ballot
		# ignore files ending with ME.jez
		con.sql("""
			CREATE TEMP VIEW logurna_votes_count AS
			SELECT l.rdv_pleito, l.rdv_fase, l.rdv_identificacao_municipioZona_municipio, l.rdv_identificacao_municipioZona_zona, l.rdv_identificacao_secao, COUNT(*) as votes_count_from_logs
			FROM logurna_staging l
			WHERE l.log_message == 'O voto do eleitor foi computado'
			AND l.log_internal_filename NOT LIKE '%MI.jez'
			GROUP BY l.rdv_pleito, l.rdv_fase, l.rdv_identificacao_municipioZona_municipio, l.rdv_identificacao_municipioZona_zona, l.rdv_identificacao_secao;
		""").show()

		con.sql("""
			CREATE TEMP VIEW votos_count AS
			SELECT v.rdv_pleito, v.rdv_fase, v.rdv_identificacao_municipioZona_municipio, v.rdv_identificacao_municipioZona_zona, v.rdv_identificacao_secao, COUNT(*) as votes_count_from_votos
			FROM votos v
			WHERE v.idCargo_typeEnum = 'cargoConstitucional' AND v.idCargo_value = 1
			GROUP BY v.rdv_pleito, v.rdv_fase, v.rdv_identificacao_municipioZona_municipio, v.rdv_identificacao_municipioZona_zona, v.rdv_identificacao_secao;
		""").show()

		con.sql("""
			SELECT l.rdv_pleito as pleito,
			l.rdv_fase as fase,
			l.rdv_identificacao_municipioZona_municipio as municipio,
			l.rdv_identificacao_municipioZona_zona as zona,
			l.rdv_identificacao_secao as secao,
			l.votes_count_from_logs as votos_log,
			v.votes_count_from_votos as votos_rdv,
			rdv.urna.tipoUrna as tipo

			FROM logurna_votes_count l
			
			JOIN votos_count v ON l.rdv_pleito = v.rdv_pleito
			AND l.rdv_fase = v.rdv_fase
			AND l.rdv_identificacao_municipioZona_municipio = v.rdv_identificacao_municipioZona_municipio
			AND l.rdv_identificacao_municipioZona_zona = v.rdv_identificacao_municipioZona_zona
			AND l.rdv_identificacao_secao = v.rdv_identificacao_secao
			AND l.votes_count_from_logs != v.votes_count_from_votos
			
			JOIN entidadeResultadoRDV rdv ON l.rdv_pleito = rdv.rdv_pleito
			AND l.rdv_fase = rdv.rdv_fase
			AND l.rdv_identificacao_municipioZona_municipio = rdv.rdv_identificacao_municipioZona_municipio
			AND l.rdv_identificacao_municipioZona_zona = rdv.rdv_identificacao_municipioZona_zona
			AND l.rdv_identificacao_secao = rdv.rdv_identificacao_secao
		""").show()