use crate::rdv::{
    self,
    modulo_registro_digital_voto::{self as rdv_module, Eleicoes::eleicoesSA, VotosCargo},
};

use chrono::{self, NaiveDateTime};
use duckdb::{self as duckdb, ToSql, params};
use rasn::{self, AsnType, types::constraints::Value};
use std::{any::Any, fmt::format, str};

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

pub const ELEICOES_TEMPLATE: &str = "
INSERT INTO eleicoes (
    entidadeResultadoRDV_rdv_identificacao_secao,
    entidadeResultadoRDV_rdv_identificacao_local,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
    entidadeResultadoRDV_rdv_fase,
    entidadeResultadoRDV_rdv_pleito,
    idEleicao,
    tipoCedulaSA,
    origemVotosSA
)
VALUES (
    ?::NumeroSecao,
    ?::NumeroLocal,
    ?::NumeroZona,
    ?::CodigoMunicipio,
    ?::Fase,
    ?::IDPleito,
    ?::IDEleicao,
    ?::TipoCedulaSA,
    ?::OrigemVotosSA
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
            rdv_module::TipoVoto::nuloAposSuspensaoCargoSemCandidato => "nuloAposSuspensaoCargoSemCandidato",
        }
    }
}

impl VotosCargo {
	pub fn execute_on(
		&self,
		parent_eleicao: u32,
		parent_rdv_pleito: u32,
		parent_rdv_fase: &String,
		parent_rdv_mun: u32,
		parent_rdv_zon: u16,
		parent_rdv_loc: u16,
		parent_rdv_sec: u16,
		votos_cargos_adr: &mut duckdb::Appender<'_>,
		votos_adr: &mut duckdb::Appender<'_>,
	) -> duckdb::Result<usize> {
		

		// eleicoes_idEleicao IDEleicao NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_fase Fase NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
		// eleicoes_entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
		// idCargo_typeEnum CodigoCargoConsulta_typeEnum NOT NULL,
		// idCargo_value CodigoCargoConsulta_value NOT NULL,
		// quantidadeEscolhas QuantidadeEscolhas NOT NULL,

		votos_cargos_adr.append_row(
			params![
				parent_eleicao,
				parent_rdv_pleito,
				parent_rdv_fase,
				parent_rdv_mun,
				parent_rdv_zon,
				parent_rdv_loc,
				parent_rdv_sec,
				self.id_cargo.context_type_id(),
                self.id_cargo.into_u8(),
                self.quantidade_escolhas.0
			]
		)?;

        // votosCargos_idCargo_value CodigoCargoConsulta_value NOT NULL,
        // votosCargos_idCargo_typeEnum CodigoCargoConsulta_typeEnum NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_fase Fase NOT NULL,
        // votosCargos_eleicoes_entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
        // votosCargos_eleicoes_idEleicao IDEleicao NOT NULL,
        // tipoVoto TipoVoto NOT NULL,
        // digitacao VotoDigitado,

        // flush the appender to ensure foreign keys will be available downstream
        votos_cargos_adr.flush()?;

        for voto in &self.votos {
            let digitacao_opt: Option<&str> = voto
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
                self.id_cargo.into_u8(),
                self.id_cargo.context_type_id(),
                parent_rdv_sec,
                parent_rdv_loc,
                parent_rdv_zon,
                parent_rdv_mun,
                parent_rdv_fase,
                parent_rdv_pleito,
                parent_eleicao,
                <rdv_module::TipoVoto as Into<&'static str>>::into(voto.tipo_voto),
                digitacao_opt
            ])?;
            
        }
		return Ok(0);
	}
	
}

impl rdv_module::Eleicoes {
    pub fn execute_on(
        &self,

        parent_rdv_pleito: u32,
        parent_rdv_fase: String,
        parent_rdv_mun: u32,
        parent_rdv_zon: u16,
        parent_rdv_loc: u16,
        parent_rdv_sec: u16,

        eleicoes_adr: &mut duckdb::Appender<'_>,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
        votos_votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<usize> {
        match &self {
            rdv_module::Eleicoes::eleicoesSA(e) => {
                // Handle eleicoesSA
                for eleicao in e {
                    eleicoes_adr.append_row(duckdb::params![
                        parent_rdv_sec,
                        parent_rdv_loc,
                        parent_rdv_zon,
                        parent_rdv_mun,
                        parent_rdv_fase,
                        parent_rdv_pleito,
                        eleicao.id_eleicao.0,
                        format!("{:?}", eleicao.tipo_cedula_sa),
                        format!("{:?}", eleicao.origem_votos_sa),
                    ])?;

                    // flush the appender to ensure foreign keys will be available downstream
                    eleicoes_adr.flush()?;

					for votocargo in &eleicao.votos_cargos {
						votocargo.execute_on(
							eleicao.id_eleicao.0,
							parent_rdv_pleito,
							&parent_rdv_fase,
							parent_rdv_mun,
							parent_rdv_zon,
							parent_rdv_loc,
							parent_rdv_sec,
							votos_cargos_adr,
							votos_votos_adr
						)?;
					}
                }
            }
            rdv_module::Eleicoes::eleicoesVota(e) => {
                // Handle eleicoesVota
                for eleicao in e {
                    eleicoes_adr.append_row(duckdb::params![
                        parent_rdv_sec,
                        parent_rdv_loc,
                        parent_rdv_zon,
                        parent_rdv_mun,
                        parent_rdv_fase,
                        parent_rdv_pleito,
                        eleicao.id_eleicao.0,
                        // these fields are null
                        Option::<String>::None,
                        Option::<String>::None,
                    ])?;

                    // flush the appender to ensure foreign keys will be available downstream
                    eleicoes_adr.flush()?;

					for votocargo in &eleicao.votos_cargos {
						votocargo.execute_on(
							eleicao.id_eleicao.0,
							parent_rdv_pleito,
							&parent_rdv_fase,
							parent_rdv_mun,
							parent_rdv_zon,
							parent_rdv_loc,
							parent_rdv_sec,
							votos_cargos_adr,
							votos_votos_adr
						)?;
					}

                }
            }
        }

		return Ok(0);
    }
}

impl rdv_module::EntidadeResultadoRDV {
    pub fn execute_on(
        &self,
        rdv_stmt: &mut duckdb::Statement<'_>,
        historico_adr: &mut duckdb::Appender<'_>,
        eleicoes_adr: &mut duckdb::Appender<'_>,
        votos_cargos_adr: &mut duckdb::Appender<'_>,
        votos_adr: &mut duckdb::Appender<'_>,
    ) -> duckdb::Result<usize> {
        let my_rdv_pleito: u32 = self.rdv.pleito.0;
        let my_rdv_fase: String = format!("{:?}", self.rdv.fase);
        let my_rdv_mun: u32 = self.rdv.identificacao.municipio_zona.municipio.0;
        let my_rdv_zon: u16 = self.rdv.identificacao.municipio_zona.zona.0;
        let my_rdv_loc: u16 = self.rdv.identificacao.local.0;
        let my_rdv_sec: u16 = self.rdv.identificacao.secao.0;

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
            my_rdv_pleito,
            my_rdv_fase,
            my_rdv_mun,
            my_rdv_zon,
            my_rdv_loc,
            my_rdv_sec,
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

        // append to historicoCodigosCarga table
        for historico in &self.rdv.historico_codigos_carga {
            historico_adr
                .append_row(params![
                    my_rdv_sec,
                    my_rdv_loc,
                    my_rdv_zon,
                    my_rdv_mun,
                    my_rdv_fase,
                    my_rdv_pleito,
                    std::str::from_utf8(historico).unwrap(),
                ])
                .unwrap();
        }

        // flush the appender to ensure foreign keys will be available downstream
        historico_adr.flush()?;

        // insert into eleicoes table
        self.rdv.eleicoes.execute_on(
            my_rdv_pleito,
            my_rdv_fase,
            my_rdv_mun,
            my_rdv_zon,
            my_rdv_loc,
            my_rdv_sec,
            eleicoes_adr,
            votos_cargos_adr,
            votos_adr,
        )?;
        
        return Ok(0);
    }
}
