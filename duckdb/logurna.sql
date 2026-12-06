CREATE TABLE logurna_staging (
	-- foreign key to entidadeResultadoRDV (present in the log filename)
    entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
    entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
    entidadeResultadoRDV_rdv_fase Fase NOT NULL,

	-- actual log data, mostly raw
	-- this is a staging table and further analysis will be done to extract structured information
	log_timestamp DataHoraJE,
	log_level VARCHAR,
	log_ballot_internal_number NumeroInternoUrna,
	log_subsystem VARCHAR,
	log_message VARCHAR,
	-- from the file I analyzed, it seems to be 16 hex chars -> 8 bytes
	-- I am not actually sure what it is because the documentation does not mention it
	-- maybe the signature of the message?
	log_checksum UBIGINT,

    FOREIGN KEY (
        entidadeResultadoRDV_rdv_pleito,
        entidadeResultadoRDV_rdv_fase,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        entidadeResultadoRDV_rdv_identificacao_local,
        entidadeResultadoRDV_rdv_identificacao_secao,
    ) REFERENCES entidadeResultadoRDV (
        rdv_pleito,
        rdv_fase,
        rdv_identificacao_municipioZona_municipio,
        rdv_identificacao_municipioZona_zona,
        rdv_identificacao_local,
        rdv_identificacao_secao,
    )
);