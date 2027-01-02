use crate::rdv::modulo_registro_digital_voto::{self as rdv_module, VotosCargo};

use duckdb::{self as duckdb, ToSql, params};
use std::io;
use std::str;

fn from_utf8(bytes: &[u8]) -> duckdb::Result<&str> {
    std::str::from_utf8(bytes).map_err(|error| {
        duckdb::Error::FromSqlConversionFailure(0, duckdb::types::Type::Text, Box::new(error))
    })
}

pub enum WorkerDataToDB {
    RDV(rdv_module::EntidadeResultadoRDV),
    Log(Vec<LogurnaStagingRow>),
}

pub const ENTIDADE_RESULTADO_RDV_TEMPLATE: &str = "
INSERT INTO entidadeResultadoRDV (
    rdv_pleito,
    rdv_fase,
    rdv_identificacao_municipioZona_municipio,
    rdv_identificacao_municipioZona_zona,
    rdv_identificacao_local,
    rdv_identificacao_secao,
	cabecalho,
	urna
)
VALUES (
	-- rdv: EntidadeRegistroDigitalVoto
	?::IDPleito,
	?::Fase,
	-- Top-level columns (4 params)
	?::CodigoMunicipio,   -- id_municipioZona_municipio (CodigoMunicipio)
	?::NumeroZona,  -- id_municipioZona_zona (NumeroZona)
	?::NumeroLocal,  -- id_local (NumeroLocal)
	?::NumeroSecao,  -- id_secao (NumeroSecao)

	-- cabecalho: CabecalhoEntidade STRUCT (1 tag + 3 union candidate params + 1 timestamp = 5 params)
	STRUCT_PACK(
		dataGeracao := ?::TIMESTAMP_S,
		idEleitoral := (
			CASE ?::UTINYINT
				WHEN 1 THEN union_value(idProcessoEleitoral := ?::UINTEGER)::IDEleitoral
				WHEN 2 THEN union_value(idPleito := ?::UINTEGER)::IDEleitoral
				WHEN 3 THEN union_value(idEleicao := ?::UINTEGER)::IDEleitoral
			END
		)
	),

	-- urna: Urna STRUCT
	STRUCT_PACK(
		tipoUrna := ?::TipoUrna,
		versaoVotacao := ?::VARCHAR,
		correspondenciaResultado := STRUCT_PACK(
			identificacao := (
				CASE ?::UTINYINT
					WHEN 0 THEN union_value(
						identificacaoSecaoEleitoral := STRUCT_PACK(
							municipioZona := STRUCT_PACK(
								municipio := ?::UINTEGER,
								zona := ?::USMALLINT
							),
							local := ?::USMALLINT,
							secao := ?::USMALLINT
						)
					)::IdentificacaoUrna
					WHEN 1 THEN union_value(
						identificacaoContingencia := STRUCT_PACK(
							municipioZona := STRUCT_PACK(
								municipio := ?::UINTEGER,
								zona := ?::USMALLINT
							)
						)
					)::IdentificacaoUrna
				END
			),
			carga := STRUCT_PACK(
				numeroInternoUrna := ?::UINTEGER,
				numeroSerieFC := LIST_VALUE(?::UTINYINT, ?::UTINYINT, ?::UTINYINT, ?::UTINYINT)::UTINYINT[4],
				identificadorGeradorMidia := STRUCT_PACK(
					nome := ?::VARCHAR,
					serialCertificadoTPM := ?::VARCHAR,
					serialInstalacao := ?::VARCHAR
				),
				dataHoraCarga := ?::TIMESTAMP_S,
				codigoCarga := ?::VARCHAR
			)
		),
		tipoArquivo := ?::TipoArquivo,
		numeroSerieFV := LIST_VALUE(?::UTINYINT, ?::UTINYINT, ?::UTINYINT, ?::UTINYINT)::UTINYINT[4],

		motivoUtilizacaoSA := (
			CASE ?::BOOLEAN
				WHEN TRUE THEN
                    CASE ?::UTINYINT 
                        WHEN 0 THEN union_value(
                            apuracaoMistaMR := STRUCT_PACK(
                                tipoApuracao := ?::VARCHAR,
                                motivoApuracao := ?::VARCHAR
                            )
                        )::TipoApuracaoSA
                        WHEN 1 THEN union_value(
                            apuracaoMistaBUAE := STRUCT_PACK(
                                tipoapuracao := ?::VARCHAR,
                                motivoApuracao := ?::VARCHAR
                            )
                        )::TipoApuracaoSA
                        WHEN 2 THEN union_value(
                            apuracaoTotalmenteManual := STRUCT_PACK(
                                tipoapuracao := ?::VARCHAR,
                                motivoApuracao := ?::VARCHAR
                            )
                        )::TipoApuracaoSA
                        WHEN 3 THEN union_value(
                            apuracaoEletronica := STRUCT_PACK(
                                tipoapuracao := ?::VARCHAR,
                                motivoApuracao := ?::VARCHAR
                            )
                        )::TipoApuracaoSA
                    END
				ELSE NULL::TipoApuracaoSA
			END
		)
	)
);
";

impl rdv_module::DataHoraJE {
    fn to_sql(&self) -> duckdb::Result<duckdb::types::ToSqlOutput<'_>> {
        let s = from_utf8(&self.0)?;
        if s.len() != 15 || !s.is_ascii() {
            return Err(duckdb::Error::FromSqlConversionFailure(
                0,
                duckdb::types::Type::Text,
                Box::new(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Expected timestamp in YYYYMMDDTHHMMSS format, got {s:?}"),
                )),
            ));
        }
        // Convert "YYYYMMDDTHHMMSS" -> "YYYY-MM-DD HH:MM:SS"
        let iso = format!(
            "{}-{}-{} {}:{}:{}",
            &s[0..4],
            &s[4..6],
            &s[6..8],
            &s[9..11],
            &s[11..13],
            &s[13..15]
        );
        Ok(duckdb::types::ToSqlOutput::Owned(
            duckdb::types::Value::Text(iso),
        ))
    }
}

impl rdv_module::IDEleitoral {
    fn to_sql(&self) -> duckdb::Result<duckdb::types::ToSqlOutput<'_>> {
        match self {
            rdv_module::IDEleitoral::idProcessoEleitoral(rdv_module::IDProcessoEleitoral(v)) => {
                v.to_sql()
            }
            rdv_module::IDEleitoral::idPleito(rdv_module::IDPleito(v)) => v.to_sql(),
            rdv_module::IDEleitoral::idEleicao(rdv_module::IDEleicao(v)) => v.to_sql(),
        }
    }
}

impl rdv_module::IDEleitoral {
    pub fn context_type_id(&self) -> u8 {
        match self {
            Self::idProcessoEleitoral(_) => 1,
            Self::idPleito(_) => 2,
            Self::idEleicao(_) => 3,
        }
    }
}

impl rdv_module::IdentificacaoUrna {
    pub fn context_type_id(&self) -> u8 {
        match self {
            Self::identificacaoSecaoEleitoral(_) => 0,
            Self::identificacaoContingencia(_) => 1,
        }
    }
}

impl rdv_module::CodigoCargoConsulta {
    pub fn context_type_id(&self) -> &str {
        match self {
            Self::cargoConstitucional(_) => "cargoConstitucional",
            Self::numeroCargoConsultaLivre(_) => "numeroCargoConsultaLivre",
        }
    }
    pub fn into_u8(&self) -> u8 {
        match &self {
            Self::cargoConstitucional(a) => *a as u8,
            Self::numeroCargoConsultaLivre(a) => a.0,
        }
    }
}

impl rdv_module::TipoApuracaoSA {
    pub fn context_type_id(&self) -> u8 {
        match self {
            Self::apuracaoMistaMR(_) => 0,
            Self::apuracaoMistaBUAE(_) => 1,
            Self::apuracaoTotalmenteManual(_) => 2,
            Self::apuracaoEletronica(_) => 3,
        }
    }
            
}

fn origem_votos_sql_value(value: Option<&rdv_module::OrigemVotosSA>) -> String {
    value
        .map(|value| format!("{value:?}"))
        .unwrap_or_else(|| "N/A".to_string())
}

fn tipo_cedula_sql_value(value: Option<&rdv_module::TipoCedulaSA>) -> String {
    value
        .map(|value| format!("{value:?}"))
        .unwrap_or_else(|| "N/A".to_string())
}

impl From<rdv_module::TipoVoto> for &'static str {
    fn from(value: rdv_module::TipoVoto) -> Self {
        // legenda = 1,
        // nominal = 2,
        // branco = 3,
        // nulo = 4,
        // brancoAposSuspensao = 5,
        // nuloAposSuspensao = 6,
        // nuloPorRepeticao = 7,
        // nuloCargoSemCandidato = 8,
        // nuloAposSuspensaoCargoSemCandidato = 9,
        match value {
            rdv_module::TipoVoto::legenda => "legenda",
            rdv_module::TipoVoto::nominal => "nominal",
            rdv_module::TipoVoto::branco => "branco",
            rdv_module::TipoVoto::nulo => "nulo",
            rdv_module::TipoVoto::brancoAposSuspensao => "brancoAposSuspensao",
            rdv_module::TipoVoto::nuloAposSuspensao => "nuloAposSuspensao",
            rdv_module::TipoVoto::nuloPorRepeticao => "nuloPorRepeticao",
            rdv_module::TipoVoto::nuloCargoSemCandidato => "nuloCargoSemCandidato",
            rdv_module::TipoVoto::nuloAposSuspensaoCargoSemCandidato => {
                "nuloAposSuspensaoCargoSemCandidato"
            }
        }
    }
}

struct RdvParentKey {
    pleito: u32,
    fase: String,
    municipio: u32,
    zona: u16,
    local: u16,
    secao: u16,
}

impl rdv_module::EntidadeResultadoRDV {
    fn parent_key(&self) -> RdvParentKey {
        RdvParentKey {
            pleito: self.rdv.pleito.0,
            fase: format!("{:?}", self.rdv.fase),
            municipio: self.rdv.identificacao.municipio_zona.municipio.0,
            zona: self.rdv.identificacao.municipio_zona.zona.0,
            local: self.rdv.identificacao.local.0,
            secao: self.rdv.identificacao.secao.0,
        }
    }

    fn insert_main_on(
        &self,
        key: &RdvParentKey,
        rdv_stmt: &mut duckdb::Statement<'_>,
    ) -> duckdb::Result<()> {
        let (sec_mun, sec_zona, sec_local, sec_secao, cont_mun, cont_zona) =
            match &self.urna.correspondencia_resultado.identificacao {
                rdv_module::IdentificacaoUrna::identificacaoSecaoEleitoral(s) => (
                    s.municipio_zona.municipio.0,
                    s.municipio_zona.zona.0,
                    s.local.0,
                    s.secao.0,
                    0, // dummy valid municipio
                    0, // dummy valid zona
                ),
                rdv_module::IdentificacaoUrna::identificacaoContingencia(c) => (
                    0, // dummy valid municipio
                    0, // dummy valid zona
                    0, // dummy valid local
                    0, // dummy valid secao
                    c.municipio_zona.municipio.0,
                    c.municipio_zona.zona.0,
                ),
            };
        let (tipo_apuracao_string, motivo_apuracao_string) = match &self.urna.motivo_utilizacao_sa {
            Some(rdv_module::TipoApuracaoSA::apuracaoMistaMR(a)) => (
                format!("{:?}", a.tipo_apuracao),
                format!("{:?}", a.motivo_apuracao),
            ),
            Some(rdv_module::TipoApuracaoSA::apuracaoMistaBUAE(a)) => (
                format!("{:?}", a.tipoapuracao),
                format!("{:?}", a.motivo_apuracao),
            ),
            Some(rdv_module::TipoApuracaoSA::apuracaoTotalmenteManual(a)) => (
                format!("{:?}", a.tipoapuracao),
                format!("{:?}", a.motivo_apuracao),
            ),
            Some(rdv_module::TipoApuracaoSA::apuracaoEletronica(a)) => (
                format!("{:?}", a.tipoapuracao),
                format!("{:?}", a.motivo_apuracao),
            ),
            None => ("".to_string(), "".to_string()),
        };
        rdv_stmt.execute(duckdb::params![
            // top level columns
            key.pleito,
            key.fase,
            key.municipio,
            key.zona,
            key.local,
            key.secao,
            // cabecalho
            self.cabecalho.data_geracao.to_sql()?, // it is a string formatted
            // CHOICE
            self.cabecalho.id_eleitoral.context_type_id(),
            self.cabecalho.id_eleitoral.to_sql()?,
            self.cabecalho.id_eleitoral.to_sql()?,
            self.cabecalho.id_eleitoral.to_sql()?,
            // urna
            format!("{:?}", self.urna.tipo_urna),
            from_utf8(&self.urna.versao_votacao)?,
            // urna.correspondenciaResultado.identificacao (IdentificacaoUrna UNION)
            self.urna
                .correspondencia_resultado
                .identificacao
                .context_type_id(),
            sec_mun,
            sec_zona,
            sec_local,
            sec_secao,
            cont_mun,
            cont_zona,
            // urna.correspondenciaResultado.carga (Carga STRUCT)
            self.urna
                .correspondencia_resultado
                .carga
                .numero_interno_urna
                .0,
            // self.urna.correspondencia_resultado.carga.numero_serie_fc.0.as_ref() as &[u8],
            self.urna.correspondencia_resultado.carga.numero_serie_fc.0[0],
            self.urna.correspondencia_resultado.carga.numero_serie_fc.0[1],
            self.urna.correspondencia_resultado.carga.numero_serie_fc.0[2],
            self.urna.correspondencia_resultado.carga.numero_serie_fc.0[3],
            from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .nome
            )?,
            from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .serial_certificado_tpm
            )?,
            from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .serial_instalacao
            )?,
            self.urna
                .correspondencia_resultado
                .carga
                .data_hora_carga
                .to_sql()?,
            from_utf8(&self.urna.correspondencia_resultado.carga.codigo_carga)?,
            // urna trailing fields
            format!("{:?}", self.urna.tipo_arquivo),
            // self.urna.numero_serie_fv.0.as_ref(),
            self.urna.numero_serie_fv.0[0],
            self.urna.numero_serie_fv.0[1],
            self.urna.numero_serie_fv.0[2],
            self.urna.numero_serie_fv.0[3],
            // urna motivoUtilizacaoSA
            // is it present?
            self.urna.motivo_utilizacao_sa.is_some(),

            if let Some(motivo) = &self.urna.motivo_utilizacao_sa {
                motivo.context_type_id()
            } else {
                0
            },
            // relative to apuracaoMistaMR
            tipo_apuracao_string,
            motivo_apuracao_string,

            // relative to apuracaoMistaBUAE
            tipo_apuracao_string,
            motivo_apuracao_string,

            // relative to apuracaoTotalmenteManual
            tipo_apuracao_string,
            motivo_apuracao_string,

            // relative to apuracaoEletronica
            tipo_apuracao_string,
            motivo_apuracao_string,

        ])?;

        Ok(())
    }

    fn append_history_on(
        &self,
        key: &RdvParentKey,
        historico_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        let mut row_count = 0;
        for historico in &self.rdv.historico_codigos_carga {
            historico_adr.append_row(params![
                key.pleito,
                key.fase,
                key.municipio,
                key.zona,
                key.secao,
                from_utf8(historico)?,
            ])?;
            row_count += 1;
        }

        Ok(row_count)
    }

    fn append_elections_on(
        &self,
        key: &RdvParentKey,
        eleicoes_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        self.rdv.eleicoes.append_elections_on(key, eleicoes_adr)
    }

    fn append_vote_cargos_on(
        &self,
        key: &RdvParentKey,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        self.rdv
            .eleicoes
            .append_vote_cargos_on(key, votos_cargos_adr)
    }

    fn append_votes_on(
        &self,
        key: &RdvParentKey,
        votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        self.rdv.eleicoes.append_votes_on(key, votos_adr)
    }
}

impl rdv_module::Eleicoes {
    fn for_each_election(
        &self,
        mut f: impl FnMut(
            u32,
            Option<&rdv_module::TipoCedulaSA>,
            Option<&rdv_module::OrigemVotosSA>,
            &[VotosCargo],
        ) -> duckdb::Result<()>,
    ) -> duckdb::Result<()> {
        match self {
            Self::eleicoesSA(elections) => {
                for election in elections {
                    f(
                        election.id_eleicao.0,
                        Some(&election.tipo_cedula_sa),
                        Some(&election.origem_votos_sa),
                        &election.votos_cargos,
                    )?;
                }
            }
            Self::eleicoesVota(elections) => {
                for election in elections {
                    f(election.id_eleicao.0, None, None, &election.votos_cargos)?;
                }
            }
        }
        Ok(())
    }

    fn append_elections_on(
        &self,
        key: &RdvParentKey,
        eleicoes_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        let mut row_count = 0;
        self.for_each_election(|id, tipo_cedula, origem_votos, _| {
            let tipo_cedula = tipo_cedula_sql_value(tipo_cedula);
            let origem_votos = origem_votos_sql_value(origem_votos);
            eleicoes_adr.append_row(params![
                key.pleito,
                key.fase,
                key.municipio,
                key.zona,
                key.secao,
                id,
                origem_votos,
                tipo_cedula
            ])?;
            row_count += 1;
            Ok(())
        })?;
        Ok(row_count)
    }

    fn append_vote_cargos_on(
        &self,
        key: &RdvParentKey,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        let mut row_count = 0;
        self.for_each_election(|id, tipo_cedula, origem_votos, cargos| {
            let tipo_cedula = tipo_cedula_sql_value(tipo_cedula);
            let origem_votos = origem_votos_sql_value(origem_votos);
            for cargo in cargos {
                votos_cargos_adr.append_row(params![
                    key.pleito,
                    key.fase,
                    key.municipio,
                    key.zona,
                    key.secao,
                    id,
                    origem_votos,
                    tipo_cedula,
                    cargo.id_cargo.context_type_id(),
                    cargo.id_cargo.into_u8(),
                    cargo.quantidade_escolhas.0
                ])?;
                row_count += 1;
            }
            Ok(())
        })?;
        Ok(row_count)
    }

    fn append_votes_on(
        &self,
        key: &RdvParentKey,
        votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<u64> {
        let mut row_count = 0;
        self.for_each_election(|id, tipo_cedula, origem_votos, cargos| {
            let tipo_cedula = tipo_cedula_sql_value(tipo_cedula);
            let origem_votos = origem_votos_sql_value(origem_votos);
            for cargo in cargos {
                for voto in &cargo.votos {
                    let digitacao_opt = voto
                        .digitacao
                        .as_ref()
                        .map(|d| std::str::from_utf8(d.0.as_slice()))
                        .transpose()
                        .map_err(|e| {
                            duckdb::Error::FromSqlConversionFailure(
                                0,
                                duckdb::types::Type::Text,
                                Box::new(e),
                            )
                        })?;

                    votos_adr.append_row(params![
                        key.pleito,
                        key.fase,
                        key.municipio,
                        key.zona,
                        key.secao,
                        id,
                        origem_votos,
                        tipo_cedula,
                        cargo.id_cargo.context_type_id(),
                        cargo.id_cargo.into_u8(),
                        <rdv_module::TipoVoto as Into<&'static str>>::into(voto.tipo_voto),
                        digitacao_opt
                    ])?;
                    row_count += 1;
                }
            }
            Ok(())
        })?;
        Ok(row_count)
    }
}

pub fn insert_rdv_on(
    rdv: rdv_module::EntidadeResultadoRDV,
    rdv_stmt: &mut duckdb::Statement<'_>,
    historico_adr: &mut duckdb::Appender<'_>,
    eleicoes_adr: &mut duckdb::Appender<'_>,
    votos_cargos_adr: &mut duckdb::Appender<'_>,
    votos_adr: &mut duckdb::Appender<'_>,
) -> duckdb::Result<u64> {
    let parent_key = rdv.parent_key();
    let mut row_count = 1;

    rdv.insert_main_on(&parent_key, rdv_stmt)?;
    row_count += rdv.append_history_on(&parent_key, historico_adr)?;
    row_count += rdv.append_elections_on(&parent_key, eleicoes_adr)?;
    row_count += rdv.append_vote_cargos_on(&parent_key, votos_cargos_adr)?;
    row_count += rdv.append_votes_on(&parent_key, votos_adr)?;

    Ok(row_count)
}

pub struct LogurnaStagingRow {
    pub rdv_pleito: u32,
    pub rdv_fase: String,
    pub rdv_identificacao_municipio_zona_municipio: u32,
    pub rdv_identificacao_municipio_zona_zona: u16,
    // pub rdv_identificacao_local: u16,
    pub rdv_identificacao_secao: u16,

    pub log_internal_filename: String,
    pub log_line_number: u64,

    pub log_timestamp: Option<chrono::NaiveDateTime>,
    pub log_level: Option<String>,
    pub log_ballot_internal_number: Option<u32>,
    pub log_subsystem: Option<String>,
    pub log_message: String,
    pub log_checksum: Option<u64>,
}
// build from filename and log line
impl LogurnaStagingRow {
    pub fn new(
        filename: &str,
        internal_filename: &str,
        log_line_number: u64,
        line: &str,
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let invalid_data = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);

        let my_rdv_fase = if filename.starts_with('o') {
            "oficial".into()
        } else {
            "simulado".into()
        };

        let my_rdv_pleito = filename
            .get(1..6)
            .ok_or_else(|| invalid_data(format!("Invalid log filename: {filename:?}")))?
            .parse()
            .map_err(|error| {
                invalid_data(format!(
                    "Invalid pleito in log filename {filename:?}: {error}"
                ))
            })?;
        let my_rdv_identificacao_municipio_zona_municipio = filename
            .get(8..13)
            .ok_or_else(|| invalid_data(format!("Invalid log filename: {filename:?}")))?
            .parse()
            .map_err(|error| {
                invalid_data(format!(
                    "Invalid municipality in log filename {filename:?}: {error}"
                ))
            })?;
        let my_rdv_identificacao_municipio_zona_zona = filename
            .get(13..17)
            .ok_or_else(|| invalid_data(format!("Invalid log filename: {filename:?}")))?
            .parse()
            .map_err(|error| {
                invalid_data(format!(
                    "Invalid zone in log filename {filename:?}: {error}"
                ))
            })?;
        let my_rdv_identificacao_secao = filename
            .get(17..21)
            .ok_or_else(|| invalid_data(format!("Invalid log filename: {filename:?}")))?
            .parse()
            .map_err(|error| {
                invalid_data(format!(
                    "Invalid section in log filename {filename:?}: {error}"
                ))
            })?;

        let parts = line.split('\t').collect::<Vec<&str>>();
        let field = |index: usize, name: &str| {
            parts.get(index).copied().ok_or_else(|| {
                invalid_data(format!(
                    "Missing {name} field in {internal_filename}:{log_line_number}"
                ))
            })
        };

        let parsed_fields = (|| -> Result<_, Box<dyn std::error::Error + Send + Sync>> {
            let timestamp = field(0, "timestamp")?;
            let timestamp_trim_pos = timestamp.len().saturating_sub(19);
            let timestamp = timestamp.get(timestamp_trim_pos..).unwrap_or(timestamp);
            let timestamp =
                chrono::NaiveDateTime::parse_from_str(timestamp, "%d/%m/%Y %H:%M:%S")?;

            let level = field(1, "level")?;
            if !matches!(level, "INFO" | "ALERTA" | "EXTERNO" | "ERRO" | "TRACE" | "WHAT") {
                return Err(invalid_data(format!("Invalid log level: {level:?}")).into());
            }

            let ballot_number = field(2, "ballot number")?.parse()?;
            let subsystem = field(3, "subsystem")?;
            let message = field(4, "message")?;
            let checksum = u64::from_str_radix(field(5, "checksum")?, 16)?;

            Ok((
                timestamp,
                level,
                ballot_number,
                subsystem,
                message,
                checksum,
            ))
        })();

        let (
            my_log_timestamp,
            my_log_level,
            my_log_ballot_internal_number,
            my_log_subsystem,
            my_log_message,
            my_log_checksum,
        ) = match parsed_fields {
            Ok((timestamp, level, ballot_number, subsystem, message, checksum)) => (
                Some(timestamp),
                Some(level.into()),
                Some(ballot_number),
                Some(subsystem.into()),
                message.into(),
                Some(checksum),
            ),
            Err(_) => (None, None, None, None, line.into(), None),
        };

        Ok(Self {
            rdv_pleito: my_rdv_pleito,
            rdv_fase: my_rdv_fase,
            rdv_identificacao_municipio_zona_municipio:
                my_rdv_identificacao_municipio_zona_municipio,
            rdv_identificacao_municipio_zona_zona: my_rdv_identificacao_municipio_zona_zona,
            // rdv_identificacao_local: my_rdv_identificacao_local,
            rdv_identificacao_secao: my_rdv_identificacao_secao,

            log_internal_filename: internal_filename.into(),
            log_line_number: log_line_number,

            log_timestamp: my_log_timestamp,
            log_level: my_log_level,
            log_ballot_internal_number: my_log_ballot_internal_number,
            log_subsystem: my_log_subsystem,
            log_message: my_log_message,
            log_checksum: my_log_checksum,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::LogurnaStagingRow;

    #[test]
    fn rejects_short_log_filenames() {
        let result = LogurnaStagingRow::new("short", "logd.dat", 1, "");

        assert!(result.is_err());
    }

    #[test]
    fn preserves_malformed_line_when_log_fields_are_missing() {
        let line = "01/01/2026 00:00:00";
        let row = LogurnaStagingRow::new(
            "o12345_01234500010001",
            "logd.dat",
            1,
            line,
        );

        let row = row.unwrap();
        assert_eq!(row.log_timestamp, None);
        assert_eq!(row.log_level, None);
        assert_eq!(row.log_ballot_internal_number, None);
        assert_eq!(row.log_subsystem, None);
        assert_eq!(row.log_checksum, None);
        assert_eq!(row.log_message, line);
    }

    #[test]
    fn preserves_malformed_line_when_timestamp_is_invalid() {
        let line = "not a timestamp\tINFO\t1\tsubsystem\tmessage\t0";
        let row = LogurnaStagingRow::new(
            "o12345_01234500010001-log.jez",
            "021308890410202616515401MI.jez",
            4693,
            line,
        );

        let row = row.unwrap();
        assert_eq!(row.log_timestamp, None);
        assert_eq!(row.log_level, None);
        assert_eq!(row.log_ballot_internal_number, None);
        assert_eq!(row.log_subsystem, None);
        assert_eq!(row.log_checksum, None);
        assert_eq!(row.log_message, line);
    }

    #[test]
    fn preserves_malformed_line_when_log_level_is_unknown() {
        let line = "01/01/2026 00:00:00\tUNKNOWN\t1\tsubsystem\tmessage\t0";
        let row =
            LogurnaStagingRow::new("o12345_01234500010001", "logd.dat", 1, line).unwrap();

        assert_eq!(row.log_timestamp, None);
        assert_eq!(row.log_level, None);
        assert_eq!(row.log_ballot_internal_number, None);
        assert_eq!(row.log_subsystem, None);
        assert_eq!(row.log_checksum, None);
        assert_eq!(row.log_message, line);
    }

    #[test]
    fn parses_valid_log_line() {
        let row = LogurnaStagingRow::new(
            "o12345_01234500010001",
            "logd.dat",
            1,
            "01/01/2026 00:00:00\tINFO\t42\tsubsystem\tmessage\tff",
        )
        .unwrap();

        assert!(row.log_timestamp.is_some());
        assert_eq!(row.log_level.as_deref(), Some("INFO"));
        assert_eq!(row.log_ballot_internal_number, Some(42));
        assert_eq!(row.log_subsystem.as_deref(), Some("subsystem"));
        assert_eq!(row.log_message, "message");
        assert_eq!(row.log_checksum, Some(255));
    }
}
