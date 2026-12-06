use crate::rdv::modulo_registro_digital_voto::{self as rdv_module, VotosCargo};

use duckdb::{self as duckdb, ToSql, params};
use std::str;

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
				WHEN TRUE THEN ?::TipoApuracaoSA
				ELSE NULL::TipoApuracaoSA
			END
		)
	),
);
";

impl rdv_module::DataHoraJE {
    fn to_sql(&self) -> duckdb::Result<duckdb::types::ToSqlOutput<'_>> {
        let s = std::str::from_utf8(&self.0).unwrap();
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
            std::str::from_utf8(&self.urna.versao_votacao).unwrap(),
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
            std::str::from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .nome
            )
            .unwrap(),
            std::str::from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .serial_certificado_tpm
            )
            .unwrap(),
            std::str::from_utf8(
                &self
                    .urna
                    .correspondencia_resultado
                    .carga
                    .identificador_gerador_midia
                    .serial_instalacao
            )
            .unwrap(),
            self.urna
                .correspondencia_resultado
                .carga
                .data_hora_carga
                .to_sql()?,
            std::str::from_utf8(&self.urna.correspondencia_resultado.carga.codigo_carga).unwrap(),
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
            // pass the value
            format!("{:?}", self.urna.motivo_utilizacao_sa),
        ])?;

        Ok(())
    }

    fn append_history_on(
        &self,
        key: &RdvParentKey,
        historico_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
        for historico in &self.rdv.historico_codigos_carga {
            historico_adr.append_row(params![
                key.secao,
                key.local,
                key.zona,
                key.municipio,
                key.fase,
                key.pleito,
                std::str::from_utf8(historico).unwrap(),
            ])?;
        }

        Ok(())
    }

    fn append_elections_on(
        &self,
        key: &RdvParentKey,
        eleicoes_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
        self.rdv.eleicoes.append_elections_on(key, eleicoes_adr)
    }

    fn append_vote_cargos_on(
        &self,
        key: &RdvParentKey,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
        self.rdv
            .eleicoes
            .append_vote_cargos_on(key, votos_cargos_adr)
    }

    fn append_votes_on(
        &self,
        key: &RdvParentKey,
        votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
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
    ) -> duckdb::Result<()> {
        self.for_each_election(|id, tipo_cedula, origem_votos, _| {
            let tipo_cedula = tipo_cedula.map(|value| format!("{value:?}"));
            let origem_votos = origem_votos.map(|value| format!("{value:?}"));
            eleicoes_adr.append_row(params![
                key.secao,
                key.local,
                key.zona,
                key.municipio,
                key.fase,
                key.pleito,
                id,
                tipo_cedula,
                origem_votos,
            ])?;
            Ok(())
        })
    }

    fn append_vote_cargos_on(
        &self,
        key: &RdvParentKey,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
        self.for_each_election(|id, _, _, cargos| {
            for cargo in cargos {
                votos_cargos_adr.append_row(params![
                    id,
                    key.pleito,
                    key.fase,
                    key.municipio,
                    key.zona,
                    key.local,
                    key.secao,
                    cargo.id_cargo.context_type_id(),
                    cargo.id_cargo.into_u8(),
                    cargo.quantidade_escolhas.0
                ])?;
            }
            Ok(())
        })
    }

    fn append_votes_on(
        &self,
        key: &RdvParentKey,
        votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<()> {
        self.for_each_election(|id, _, _, cargos| {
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
                        cargo.id_cargo.into_u8(),
                        cargo.id_cargo.context_type_id(),
                        key.secao,
                        key.local,
                        key.zona,
                        key.municipio,
                        key.fase,
                        key.pleito,
                        id,
                        <rdv_module::TipoVoto as Into<&'static str>>::into(voto.tipo_voto),
                        digitacao_opt
                    ])?;
                }
            }
            Ok(())
        })
    }
}

pub fn insert_batch(
    batch: &[rdv_module::EntidadeResultadoRDV],
    rdv_stmt: &mut duckdb::Statement<'_>,
    historico_adr: &mut duckdb::Appender<'_>,
    eleicoes_adr: &mut duckdb::Appender<'_>,
    votos_cargos_adr: &mut duckdb::Appender<'_>,
    votos_adr: &mut duckdb::Appender<'_>,
) -> duckdb::Result<()> {
    let parent_keys = batch
        .iter()
        .map(rdv_module::EntidadeResultadoRDV::parent_key)
        .collect::<Vec<_>>();

    for (rdv, key) in batch.iter().zip(&parent_keys) {
        rdv.insert_main_on(key, rdv_stmt)?;
    }

    for (rdv, key) in batch.iter().zip(&parent_keys) {
        rdv.append_history_on(&key, historico_adr)?;
        rdv.append_elections_on(&key, eleicoes_adr)?;
    }
    historico_adr.flush()?;
    eleicoes_adr.flush()?;

    for (rdv, key) in batch.iter().zip(&parent_keys) {
        rdv.append_vote_cargos_on(key, votos_cargos_adr)?;
    }
    votos_cargos_adr.flush()?;

    for (rdv, key) in batch.iter().zip(&parent_keys) {
        rdv.append_votes_on(key, votos_adr)?;
    }
    votos_adr.flush()?;

    Ok(())
}
