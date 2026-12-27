from pathlib import Path
import duckdb

if __name__ == "__main__":
	with duckdb.connect("database.db", read_only = True) as con:
		# select "staging" schema
		con.sql("USE staging;").show()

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