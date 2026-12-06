-- ============================================================================
-- CUSTOM TYPES
-- ============================================================================
CREATE TYPE DataHoraJE AS TIMESTAMP_S;

CREATE TYPE IDProcessoEleitoral AS UINTEGER;

CREATE TYPE IDPleito AS UINTEGER;

CREATE TYPE IDEleicao AS UINTEGER;

CREATE TYPE IDEleitoral AS UNION (
    idProcessoEleitoral IDProcessoEleitoral,
    idPleito IDPleito,
    idEleicao IDEleicao
);

CREATE TYPE CabecalhoEntidade AS STRUCT (
    dataGeracao DataHoraJE,
    idEleitoral IDEleitoral
);

CREATE TYPE TipoUrna AS ENUM (
    'secao',
    'contingencia',
    'reservaSecao',
    'reservaEncerrandoSecao'
);

CREATE TYPE CodigoMunicipio AS UINTEGER;

CREATE TYPE NumeroZona AS USMALLINT;

CREATE TYPE MunicipioZona AS STRUCT (
    municipio CodigoMunicipio,
    zona NumeroZona
);

CREATE TYPE NumeroLocal AS USMALLINT;

CREATE TYPE NumeroSecao AS USMALLINT;

CREATE TYPE IdentificacaoSecaoEleitoral AS STRUCT (
    municipioZona MunicipioZona,
    local NumeroLocal,
    secao NumeroSecao
);

CREATE TYPE IdentificacaoContingencia AS STRUCT (
    municipioZona MunicipioZona
);

CREATE TYPE IdentificacaoUrna AS UNION (
    identificacaoSecaoEleitoral IdentificacaoSecaoEleitoral,
    identificacaoContingencia IdentificacaoContingencia
);

CREATE TYPE NumeroInternoUrna AS UINTEGER;

CREATE TYPE NumeroSerieFlash AS UTINYINT[4];

CREATE TYPE IdentificadorGeradorMidia AS STRUCT (
    nome VARCHAR,
    serialCertificadoTPM VARCHAR,
    serialInstalacao VARCHAR
);

CREATE TYPE Carga AS STRUCT (
    numeroInternoUrna NumeroInternoUrna,
    numeroSerieFC NumeroSerieFlash,
    identificadorGeradorMidia IdentificadorGeradorMidia,
    dataHoraCarga DataHoraJE,
    codigoCarga VARCHAR
);

CREATE TYPE CorrespondenciaResultado AS STRUCT (
    identificacao IdentificacaoUrna,
    carga Carga
);

CREATE TYPE TipoArquivo AS ENUM (
    'votacaoUE',
    'votacaoRED',
    'saMistaMRParcialCedula',
    'saMistaBUImpressoCedula',
    'saManual',
    'saEletronica'
);

CREATE TYPE TipoApuracao AS ENUM (
    'totalmenteManual',
    'totalmenteEletronica',
    'mistaBU',
    'mistaMR'
);

CREATE TYPE MotivoApuracaoMistaComMR AS ENUM (
    'naoObteveExitoContingencia',
    'indisponibilidadeUrnaContingencia',
    'indisponibilidadeFlashContingencia',
    'problemaEnergiaEletrica',
    'naoFoiPossivelTrocarUrna',
    'naoFoiSolicitadaTrocaUrna',
    'outros'
);

CREATE TYPE ApuracaoMistaMR AS STRUCT (
    tipoApuracao TipoApuracao,
    motivoApuracao MotivoApuracaoMistaComMR
);

CREATE TYPE MotivoApuracaoMistaComBU AS ENUM (
    'urnaDataHoraIncorreta',
    'urnaComDefeito',
    'urnaOutrasecao',
    'urnaPreparadaIncorretamente',
    'urnaChegouAposInicioVotacao',
    'outros'
);

CREATE TYPE ApuracaoMistaBUAE AS STRUCT (
    tipoapuracao TipoApuracao,
    motivoApuracao MotivoApuracaoMistaComBU
);

CREATE TYPE MotivoApuracaoManual AS ENUM (
    'urnaComDefeito',
    'urnaIndisponivelInicio',
    'urnaOutraSecao',
    'outros'
);

CREATE TYPE ApuracaoTotalmenteManualDigitacaoAE AS STRUCT (
    tipoapuracao TipoApuracao,
    motivoApuracao MotivoApuracaoManual
);

CREATE TYPE MotivoApuracaoEletronica AS ENUM (
    'naoFoiPossivelReuperarResultado',
    'urnaNaoChegouMidiaDefeituosa',
    'urnaNaoChegouMidiaExtraviada',
    'outros'
);

CREATE TYPE ApuracaoEletronica AS STRUCT (
    tipoapuracao TipoApuracao,
    motivoApuracao MotivoApuracaoEletronica
);

CREATE TYPE TipoApuracaoSA AS UNION (
    apuracaoMistaMR ApuracaoMistaMR,
    apuracaoMistaBUAE ApuracaoMistaBUAE,
    apuracaoTotalmenteManual ApuracaoTotalmenteManualDigitacaoAE,
    apuracaoEletronica ApuracaoEletronica
);

CREATE TYPE Urna AS STRUCT (
    tipoUrna TipoUrna,
    versaoVotacao VARCHAR,
    correspondenciaResultado CorrespondenciaResultado,
    tipoArquivo TipoArquivo,
    numeroSerieFV NumeroSerieFlash,
    motivoUtilizacaoSA TipoApuracaoSA
);

CREATE TYPE Fase AS ENUM (
    'simulado',
    'oficial',
    'treinamento'
);

CREATE TYPE CargoConstitucional AS ENUM (
    'presidente',
    'vicePresidente',
    'governador',
    'viceGovernador',
    'senador',
    'deputadoFederal',
    'deputadoEstadual',
    'deputadoDistrital',
    'primeiroSuplenteSenador',
    'segundoSuplenteSenador',
    'prefeito',
    'vicePrefeito',
    'vereador'
);

CREATE TYPE NumeroCargoConsultaLivre AS UTINYINT;

CREATE TYPE CodigoCargoConsulta AS UNION (
    cargoConstitucional CargoConstitucional,
    numeroCargoConsultaLivre NumeroCargoConsultaLivre
);

CREATE TYPE QuantidadeEscolhas AS UTINYINT;

CREATE TYPE TipoVoto AS ENUM (
    'legenda',
    'nominal',
    'branco',
    'nulo',
    'brancoAposSuspensao',
    'nuloAposSuspensao',
    'nuloPorRepeticao',
    'nuloCargoSemCandidato',
    'nuloAposSuspensaoCargoSemCandidato'
);

CREATE TYPE VotoDigitado AS VARCHAR(5);

CREATE TYPE TipoCedulaSA AS ENUM (
    'majoritario',
    'proporcional'
);

CREATE TYPE OrigemVotosSA AS ENUM (
    'cedula',
    'rdv',
    'bu'
);

CREATE TYPE EntidadeRegistroDigitalVoto AS STRUCT (
    pleito IDPleito,
    fase Fase,
    identificacao IdentificacaoSecaoEleitoral
);

CREATE TYPE CodigoCargoConsulta_typeEnum AS ENUM (
    'cargoConstitucional',
    'numeroCargoConsultaLivre'
);

CREATE TYPE CodigoCargoConsulta_value AS UTINYINT;


-- ============================================================================
-- TABLES
-- ============================================================================

CREATE TABLE entidadeResultadoRDV (
    rdv_pleito IDPleito NOT NULL,
    rdv_fase Fase NOT NULL,
    rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    rdv_identificacao_local NumeroLocal NOT NULL,
    rdv_identificacao_secao NumeroSecao NOT NULL,
    cabecalho CabecalhoEntidade NOT NULL,
    urna Urna NOT NULL,
    CHECK (rdv_pleito IS NOT NULL),
    CHECK (rdv_pleito BETWEEN 0 AND 99999),
    CHECK (rdv_identificacao_municipioZona_municipio IS NOT NULL),
    CHECK (rdv_identificacao_municipioZona_municipio BETWEEN 1 AND 99999),
    CHECK (rdv_identificacao_municipioZona_zona IS NOT NULL),
    CHECK (rdv_identificacao_municipioZona_zona BETWEEN 1 AND 9999),
    CHECK (rdv_identificacao_local IS NOT NULL),
    CHECK (rdv_identificacao_local BETWEEN 1 AND 9999),
    CHECK (rdv_identificacao_secao IS NOT NULL),
    CHECK (rdv_identificacao_secao BETWEEN 1 AND 9999),
    CHECK (cabecalho.idEleitoral IS NOT NULL),
    CHECK (
        (union_tag(cabecalho.idEleitoral) != 'idEleicao'
                OR
                (cabecalho.idEleitoral.idEleicao BETWEEN 0 AND 99999))
    ),
    CHECK (
        (union_tag(cabecalho.idEleitoral) != 'idPleito'
                OR
                (cabecalho.idEleitoral.idPleito IS NOT NULL))
    ),
    CHECK (
        (union_tag(cabecalho.idEleitoral) != 'idPleito'
                OR
                (cabecalho.idEleitoral.idPleito BETWEEN 0 AND 99999))
    ),
    CHECK (
        (union_tag(cabecalho.idEleitoral) != 'idProcessoEleitoral'
                OR
                (cabecalho.idEleitoral.idProcessoEleitoral BETWEEN 0 AND 99999))
    ),
    CHECK (urna.correspondenciaResultado IS NOT NULL),
    CHECK (urna.correspondenciaResultado.carga IS NOT NULL),
    CHECK (urna.correspondenciaResultado.carga.numeroInternoUrna IS NOT NULL),
    CHECK (urna.correspondenciaResultado.carga.numeroInternoUrna BETWEEN 0 AND 99999999),
    CHECK (urna.correspondenciaResultado.identificacao IS NOT NULL),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoContingencia'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoContingencia.municipioZona IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoContingencia'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoContingencia.municipioZona.municipio IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoContingencia'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoContingencia.municipioZona.municipio BETWEEN 1 AND 99999))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoContingencia'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoContingencia.municipioZona.zona IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoContingencia'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoContingencia.municipioZona.zona BETWEEN 1 AND 9999))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.local IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.local BETWEEN 1 AND 9999))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.municipioZona IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.municipioZona.municipio IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.municipioZona.municipio BETWEEN 1 AND 99999))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.municipioZona.zona IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.municipioZona.zona BETWEEN 1 AND 9999))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.secao IS NOT NULL))
    ),
    CHECK (
        (union_tag(urna.correspondenciaResultado.identificacao) != 'identificacaoSecaoEleitoral'
                OR
                (urna.correspondenciaResultado.identificacao.identificacaoSecaoEleitoral.secao BETWEEN 1 AND 9999))
    ),
    PRIMARY KEY (
        rdv_pleito,
        rdv_fase,
        rdv_identificacao_municipioZona_municipio,
        rdv_identificacao_municipioZona_zona,
        rdv_identificacao_local,
        rdv_identificacao_secao
    )
);

CREATE TABLE historicoCodigosCarga (
    entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    entidadeResultadoRDV_rdv_fase Fase NOT NULL,
    entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
    historicoCodigosCarga VARCHAR NOT NULL,
    FOREIGN KEY (
        entidadeResultadoRDV_rdv_pleito,
        entidadeResultadoRDV_rdv_fase,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        entidadeResultadoRDV_rdv_identificacao_local,
        entidadeResultadoRDV_rdv_identificacao_secao
    ) REFERENCES entidadeResultadoRDV (
        rdv_pleito,
        rdv_fase,
        rdv_identificacao_municipioZona_municipio,
        rdv_identificacao_municipioZona_zona,
        rdv_identificacao_local,
        rdv_identificacao_secao
    )
);

CREATE TABLE eleicoes (
    entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    entidadeResultadoRDV_rdv_fase Fase NOT NULL,
    entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
    idEleicao IDEleicao NOT NULL,
    tipoCedulaSA TipoCedulaSA,
    origemVotosSA OrigemVotosSA,
    CHECK (tipoCedulaSA IS NULL == origemVotosSA IS NULL),
    CHECK (idEleicao BETWEEN 0 AND 99999),
    PRIMARY KEY (
        entidadeResultadoRDV_rdv_identificacao_secao,
        entidadeResultadoRDV_rdv_identificacao_local,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        entidadeResultadoRDV_rdv_fase,
        entidadeResultadoRDV_rdv_pleito,
        idEleicao
    ),
    FOREIGN KEY (
        entidadeResultadoRDV_rdv_pleito,
        entidadeResultadoRDV_rdv_fase,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        entidadeResultadoRDV_rdv_identificacao_local,
        entidadeResultadoRDV_rdv_identificacao_secao
    ) REFERENCES entidadeResultadoRDV (
        rdv_pleito,
        rdv_fase,
        rdv_identificacao_municipioZona_municipio,
        rdv_identificacao_municipioZona_zona,
        rdv_identificacao_local,
        rdv_identificacao_secao
    )
);

CREATE TABLE votosCargos (
    eleicoes_idEleicao IDEleicao NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_fase Fase NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
    eleicoes_entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
    idCargo_typeEnum CodigoCargoConsulta_typeEnum NOT NULL,
    idCargo_value CodigoCargoConsulta_value NOT NULL,
    quantidadeEscolhas QuantidadeEscolhas NOT NULL,
    CHECK (idCargo_typeEnum != 'CargoConstitucional' OR idCargo_value IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13)),
    CHECK (idCargo_typeEnum != 'NumeroCargoConsultaLivre' OR idCargo_value BETWEEN 25 AND 99),
    CHECK (quantidadeEscolhas BETWEEN 1 AND 50),
    PRIMARY KEY (
        eleicoes_idEleicao,
        eleicoes_entidadeResultadoRDV_rdv_pleito,
        eleicoes_entidadeResultadoRDV_rdv_fase,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_local,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_secao,
        idCargo_typeEnum,
        idCargo_value
    ),
    FOREIGN KEY (
        eleicoes_entidadeResultadoRDV_rdv_identificacao_secao,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_local,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        eleicoes_entidadeResultadoRDV_rdv_fase,
        eleicoes_entidadeResultadoRDV_rdv_pleito,
        eleicoes_idEleicao
    ) REFERENCES eleicoes (
        entidadeResultadoRDV_rdv_identificacao_secao,
        entidadeResultadoRDV_rdv_identificacao_local,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        entidadeResultadoRDV_rdv_fase,
        entidadeResultadoRDV_rdv_pleito,
        idEleicao
    )
);

CREATE TABLE votos (
    votosCargos_idCargo_value CodigoCargoConsulta_value NOT NULL,
    votosCargos_idCargo_typeEnum CodigoCargoConsulta_typeEnum NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_secao NumeroSecao NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_local NumeroLocal NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona NumeroZona NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio CodigoMunicipio NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_fase Fase NOT NULL,
    votosCargos_eleicoes_entidadeResultadoRDV_rdv_pleito IDPleito NOT NULL,
    votosCargos_eleicoes_idEleicao IDEleicao NOT NULL,
    tipoVoto TipoVoto NOT NULL,
    digitacao VotoDigitado,
    CHECK (LENGTH(digitacao) BETWEEN 1 AND 5),
    CHECK (digitacao ~ '^[0-9 ]*$'),
    FOREIGN KEY (
        votosCargos_eleicoes_idEleicao,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_pleito,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_fase,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_local,
        votosCargos_eleicoes_entidadeResultadoRDV_rdv_identificacao_secao,
        votosCargos_idCargo_typeEnum,
        votosCargos_idCargo_value
    ) REFERENCES votosCargos (
        eleicoes_idEleicao,
        eleicoes_entidadeResultadoRDV_rdv_pleito,
        eleicoes_entidadeResultadoRDV_rdv_fase,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_municipio,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_municipioZona_zona,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_local,
        eleicoes_entidadeResultadoRDV_rdv_identificacao_secao,
        idCargo_typeEnum,
        idCargo_value
    )
);

