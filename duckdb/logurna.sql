-- enum type for log level
-- documentation for log files available here https://www.tse.jus.br/eleicoes/eleicoes-2026-content/arquivos/log-do-ecossistema/@@display-file/file/log-do-ecossistema.pdf
CREATE TYPE LogLevel AS ENUM (
    'INFO',
    'ALERTA',
    'EXTERNO',
    'ERRO',
    'TRACE',
    'WHAT',
);

CREATE TABLE logurna_staging (
	-- foreign key to entidadeResultadoRDV (present in the root log filename)
    rdv_pleito IDPleito,
    rdv_fase Fase,
    rdv_identificacao_municipioZona_municipio CodigoMunicipio,
    rdv_identificacao_municipioZona_zona NumeroZona,
    -- rdv_identificacao_local NumeroLocal,
    rdv_identificacao_secao NumeroSecao,

    -- file name of the log file inside the log.jez
    -- example: logd.dat, 0204830326092026160654-01.jez
    log_internal_filename VARCHAR,

    log_line_number UINT64,

	-- actual log data, mostly raw
	-- this is a staging table and further analysis will be done to extract structured information
	log_timestamp DataHoraJE,
	log_level LogLevel,
	log_ballot_internal_number NumeroInternoUrna,
	log_subsystem VARCHAR,
	log_message VARCHAR,
	-- from the file I analyzed, it seems to be 16 hex chars -> 8 bytes
	-- I am not actually sure what it is because the documentation does not mention it
	-- maybe the signature of the message?
	log_checksum UBIGINT,

    -- impossible to have a primary key because logs may have more than one 
    -- entry in the same second for the same ballot...

    -- line numbers start at 1
    CHECK (log_line_number > 0),
    
    -- FOREIGN KEY (
    --     rdv_pleito,
    --     rdv_fase,
    --     rdv_identificacao_municipioZona_municipio,
    --     rdv_identificacao_municipioZona_zona,
    --     -- rdv_identificacao_local,
    --     rdv_identificacao_secao,
    -- ) REFERENCES entidadeResultadoRDV (
    --     rdv_pleito,
    --     rdv_fase,
    --     rdv_identificacao_municipioZona_municipio,
    --     rdv_identificacao_municipioZona_zona,
    --     -- rdv_identificacao_local,
    --     rdv_identificacao_secao,
    -- )
);