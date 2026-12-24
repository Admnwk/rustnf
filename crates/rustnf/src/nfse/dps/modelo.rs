// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O modelo da DPS: os campos entram direto do JSON do contrato (serde).

use super::*;

pub const AMBIENTE_PRODUCAO: u8 = 1;
pub const AMBIENTE_HOMOLOGACAO: u8 = 2;
pub const EMITENTE_PRESTADOR: u8 = 1;

/// Nacional (`cmun` + `cep`) ou exterior (`pais` ISO, `cod_postal`, `cidade`, `estado`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Endereco {
    pub logradouro: String,
    pub numero: String,
    pub bairro: String,
    pub cmun: String,
    pub cep: String,
    pub complemento: String,
    pub pais: String,
    pub cod_postal: String,
    pub cidade: String,
    pub estado: String,
}

/// Endereco de obra/evento/imovel: CEP (nacional) ou exterior.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EnderecoSimples {
    pub logradouro: String,
    pub numero: String,
    pub bairro: String,
    pub cep: String,
    pub complemento: String,
    pub cod_postal: String,
    pub cidade: String,
    pub estado: String,
}

/// Tomador, intermediario, fornecedor ou destinatario: `documento` (CPF/CNPJ) OU `nif` OU `sem_nif` (0/1/2).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pessoa {
    pub nome: String,
    pub documento: String,
    pub nif: String,
    pub sem_nif: Option<u8>,
    pub caepf: String,
    pub im: String,
    pub endereco: Option<Endereco>,
    pub fone: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prestador {
    #[serde(flatten)]
    pub pessoa: Pessoa,
    /// 1 nao optante, 2 MEI, 3 ME/EPP.
    pub op_simples: u8,
    /// So' ME/EPP (E0162/E0166).
    pub apuracao_sn: Option<u8>,
    pub regime_especial: u8,
}

impl Default for Prestador {
    fn default() -> Self {
        Prestador {
            pessoa: Pessoa::default(),
            op_simples: 1,
            apuracao_sn: None,
            regime_especial: 0,
        }
    }
}

/// Os motivos da substituicao (`infDPS/subst/cMotivo`, tipo `TSCodJustSubst` dos esquemas 1.01 e 1.02 do portal da
/// NFS-e, <https://www.gov.br/nfse>), com o texto do esquema.
pub const MOTIVOS_SUBSTITUICAO: &[(&str, &str)] = &[
    ("01", "Desenquadramento de NFS-e do Simples Nacional"),
    ("02", "Enquadramento de NFS-e no Simples Nacional"),
    ("03", "Inclusao retroativa de imunidade/isencao para NFS-e"),
    ("04", "Exclusao retroativa de imunidade/isencao para NFS-e"),
    (
        "05",
        "Rejeicao de NFS-e pelo tomador ou pelo intermediario se responsavel pelo recolhimento do tributo",
    ),
    ("99", "Outros"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Substituicao {
    pub chave: String,
    pub motivo: Valor,
    pub texto: String,
}

impl Default for Substituicao {
    fn default() -> Self {
        Substituicao {
            chave: String::new(),
            motivo: Valor::from("99"),
            texto: String::new(),
        }
    }
}

/// Comercio exterior (`serv/comExt`). Leiaute producao: `valor_moeda` (vServMoeda), `num_di` e `num_re`. Leiaute
/// nt009 (Release 2): sem o vServMoeda; `num_fatura`/`valor_fatura` (opcionais), `num_duimp` (15) e `num_due` (14)
/// no lugar do nDI e do nRE, e `contrato_cambio` (nContCambio). `modo` 5 (consumo concomitante) so' no nt009.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ComercioExterior {
    pub modo: u8,
    pub vinculo: u8,
    pub moeda: Valor,
    /// So' leiaute producao.
    pub valor_moeda: Valor,
    pub mec_prestador: Valor,
    pub mec_tomador: Valor,
    pub mov_temp_bens: u8,
    pub mdic: u8,
    /// So' leiaute producao.
    pub num_di: String,
    /// So' leiaute producao.
    pub num_re: String,
    /// So' leiaute nt009 (nFatura, ate 20 digitos).
    pub num_fatura: String,
    /// So' leiaute nt009 (vFatura, na moeda de `moeda`).
    pub valor_fatura: Option<Valor>,
    /// So' leiaute nt009 (nDUIMP, 15 posicoes).
    pub num_duimp: String,
    /// So' leiaute nt009 (nDUE, 14 posicoes).
    pub num_due: String,
    /// So' leiaute nt009 (nContCambio, ate 20 digitos).
    pub contrato_cambio: String,
}

impl Default for ComercioExterior {
    fn default() -> Self {
        ComercioExterior {
            modo: 0,
            vinculo: 0,
            moeda: Valor::default(),
            valor_moeda: Valor::default(),
            mec_prestador: Valor::from("00"),
            mec_tomador: Valor::from("00"),
            mov_temp_bens: 0,
            mdic: 0,
            num_di: String::new(),
            num_re: String::new(),
            num_fatura: String::new(),
            valor_fatura: None,
            num_duimp: String::new(),
            num_due: String::new(),
            contrato_cambio: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Obra {
    pub codigo: String,
    pub cib: String,
    pub endereco: Option<EnderecoSimples>,
    pub inscricao_imobiliaria: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AtividadeEvento {
    pub nome: String,
    pub inicio: String,
    pub fim: String,
    pub identificacao: String,
    pub endereco: Option<EnderecoSimples>,
    /// So' leiaute nt009 (atvEvento/cMun): municipio do evento, so' nos subitens 12.13 e 17.10 e diferente do local da
    /// prestacao (E0393, E0394).
    pub cmun: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InfoComplementar {
    pub id_doc_tecnico: String,
    pub doc_referencia: String,
    pub pedido: String,
    pub itens_pedido: Vec<String>,
    pub texto: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Servico {
    pub ctribnac: Valor,
    pub descricao: String,
    pub cmun_prestacao: String,
    pub pais_prestacao: String,
    pub ctribmun: String,
    pub cnbs: String,
    pub cod_interno: String,
    pub comercio_exterior: Option<ComercioExterior>,
    pub obra: Option<Obra>,
    pub evento: Option<AtividadeEvento>,
    pub complemento: Option<InfoComplementar>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DocDeducao {
    pub tipo: u8,
    pub emissao: String,
    pub valor_dedutivel: Valor,
    pub valor_deducao: Valor,
    pub chave_nfse: String,
    pub chave_nfe: String,
    pub nfse_mun_cmun: String,
    pub nfse_mun_numero: String,
    pub nfse_mun_verif: String,
    pub nfnfs_numero: String,
    pub nfnfs_modelo: String,
    pub nfnfs_serie: String,
    pub doc_fiscal: String,
    pub doc: String,
    pub descricao_outras: String,
    pub fornecedor: Option<Pessoa>,
}

/// Leiaute nt009: documento de ajuste (deducao/reducao) da base -- ISSQN (tpAjusteBC 2-99) ou repasse/reembolso
/// que tira da base do IBS/CBS (101-105, 199; substitui o gReeRepRes). Identificacao: UM de (dfe_tipo + dfe_chave),
/// (outro_cmun + outro_numero + outro_descricao), (doc_numero + doc_descricao).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DocAjusteBC {
    pub tipo: Valor,
    pub valor_total: Valor,
    pub valor_aplicado: Valor,
    pub emissao: String,
    pub competencia: String,
    pub tipo_descricao: String,
    pub dfe_tipo: Option<u8>,
    pub dfe_tipo_descricao: String,
    pub dfe_chave: String,
    pub outro_cmun: String,
    pub outro_numero: String,
    pub outro_descricao: String,
    pub doc_numero: String,
    pub doc_descricao: String,
    pub fornecedor: Option<Pessoa>,
}

/// UMA forma: percentual OU valor OU documentos (leiaute producao, docDedRed) / ajustes (leiaute nt009, docAjusteBC).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Deducao {
    pub percentual: Option<Valor>,
    pub valor: Option<Valor>,
    pub documentos: Vec<DocDeducao>,
    pub ajustes: Vec<DocAjusteBC>,
    /// So' leiaute nt009 (vAjusteBCIBSCBSComExt, pode ser negativo): ajuste da base do IBS/CBS no comercio exterior,
    /// so' em exportacao pelo prestador ou importacao pelo tomador/intermediario (E0500, E0501).
    pub comercio_exterior: Option<Valor>,
}

/// Leiaute nt009, gAjusteBCLocImoveis (so' cTribNac 99.03, E0939). `valor` cheio, sem a copropriedade.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AjusteLocImovel {
    pub tipo: Valor,
    pub valor: Valor,
    pub descricao: String,
}

/// Leiaute nt009, gUnidImob: `cib` OU `endereco` (CEP obrigatorio; bairro opcional).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UnidadeImobiliaria {
    pub cib: String,
    pub endereco: Option<EnderecoSimples>,
    pub inscricao: String,
    pub ajustes: Vec<AjusteLocImovel>,
}

/// Leiaute nt009, gLocacao. Em 99.03 o vServ e os descontos sao estes totais x copropriedade (E0433/E0434/E0443).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LocacaoImovel {
    pub copropriedade: Valor,
    pub valor_total: Valor,
    pub desconto_incondicionado: Option<Valor>,
    pub desconto_condicionado: Option<Valor>,
    pub vencimento: String,
}

/// Leiaute nt009, grupo imovel do IBSCBS (exceto obra).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Imovel {
    pub cmun: String,
    pub locacao: Option<LocacaoImovel>,
    pub unidades: Vec<UnidadeImobiliaria>,
}

/// Leiaute nt009, bensMoveis (obrigatorio so' em cTribNac 99.04.01, E0963/E0967).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BemMovel {
    pub ncm: String,
    pub descricao: String,
    pub quantidade: Valor,
}

/// Leiaute nt009, gDetCobranca: uma parcela da cobranca ([`TIPO_DET_COBRANCA`]); `descricao` so' com 999.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DetCobrancaCondominio {
    pub tipo: Valor,
    pub valor: Valor,
    pub descricao: String,
}

/// Leiaute nt009, gCobranca. A soma dos `valor` = vServ; com `detalhes`, `valor` = soma deles. `descricao` so' com 99.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CobrancaCondominio {
    pub tipo: Valor,
    pub valor: Valor,
    pub descricao: String,
    pub detalhes: Vec<DetCobrancaCondominio>,
}

/// Leiaute nt009, gDesconto: 1 incondicionado, 2 condicionado; soma por tipo = vDescIncond / vDescCond da DPS.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DescontoCondominio {
    pub tipo: Valor,
    pub valor: Valor,
    pub descricao: String,
}

/// Leiaute nt009, grupo `condominios` do IBSCBS: so' na atividade de condominio (cTribNac 99.05). Fonte: XSD da
/// Producao Restrita de 24/11/2026, `tiposComplexos_v1.01.xsd` (TCRTCInfoCondominios e filhos) e `tiposSimples_v1.01.xsd`
/// (TSRTCTpCobranca, TSRTCTpDetCobranca, TSRTCTpDesconto). O Anexo I de 24/11/2026 nao tem o grupo: as regras sao as da
/// documentacao do XSD.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Condominio {
    /// dVencOrig: vencimento original das taxas cobradas do condomino.
    pub vencimento: String,
    pub cobrancas: Vec<CobrancaCondominio>,
    pub descontos: Vec<DescontoCondominio>,
}

/// tpCobranca (TSRTCTpCobranca).
pub const TIPO_COBRANCA_CONDOMINIO: &[(&str, &str)] = &[
    ("01", "Condominio Ordinario"),
    ("02", "Condominio Privativo"),
    ("03", "Fundo de Promocao e Propaganda (FPP)"),
    ("04", "Impostos e Taxas"),
    ("05", "Fundo de Reserva"),
    ("99", "Outra Cobranca"),
];

/// tpDetCobranca (TSRTCTpDetCobranca).
pub const TIPO_DET_COBRANCA: &[(&str, &str)] = &[
    ("001", "Cond. Comum CRD"),
    ("002", "Cond. Comum M2"),
    ("003", "Cond. Comum Fixo"),
    ("004", "Cond. Comum Fracao"),
    ("005", "Cond. Comum Percentual"),
    ("006", "Condominio CMM"),
    ("007", "Energia Eletrica"),
    ("008", "Agua"),
    ("009", "Ar Condicionado"),
    ("010", "Telefone"),
    ("011", "Internet"),
    ("012", "Controle de Pragas"),
    ("013", "Exaustao"),
    ("014", "Gas"),
    ("015", "IPTU"),
    ("016", "Taxa Area"),
    ("017", "Manutencao"),
    ("018", "Multa"),
    ("019", "Seguro"),
    ("020", "Taxa Bombeiro"),
    ("021", "Taxa Administracao"),
    ("022", "Taxa Foro"),
    ("023", "Limpeza"),
    ("024", "Taxa de Lixo"),
    ("025", "Tapume"),
    ("026", "Instalacao Alarme"),
    ("027", "Seguranca"),
    ("028", "Fundo de Promocao e Propaganda"),
    ("029", "Analise de Projeto"),
    ("030", "Fundo de Reserva"),
    ("031", "Laudos e Vistorias"),
    ("032", "Deteccao de Fumaca"),
    ("033", "Reanalise de Projeto"),
    ("034", "Taxa Extra"),
    ("035", "Area Vaga"),
    ("036", "Condominio Irrecuperavel"),
    ("999", "Outro"),
];

/// tpDetCobranca aceito por tpCobranca: regra E0982 do Anexo I PRODREST v1.02 de 08/12/2026 (linha 659; o 99 so' com 999).
pub const DET_COBRANCA_POR_TIPO: &[(&str, &[&str])] = &[
    (
        "01",
        &[
            "001", "002", "003", "004", "005", "006", "018", "035", "036", "999",
        ],
    ),
    (
        "02",
        &[
            "007", "008", "009", "010", "011", "012", "013", "014", "017", "018", "019", "023",
            "025", "026", "027", "029", "031", "032", "033", "034", "999",
        ],
    ),
    ("03", &["018", "028", "999"]),
    ("04", &["015", "016", "020", "021", "022", "024", "999"]),
    ("05", &["018", "030", "999"]),
    ("99", &["999"]),
];

/// Leiaute de producao (XSD `nfse-esquemas_xsd-v1-01-20260209`) -- o padrao.
pub const LEIAUTE_PRODUCAO: &str = "producao";
/// Leiaute 1.02 da Producao Restrita de 08/12/2026 (`esquemas-xsd-producao-restrita-20261208`, Releases 1 a 3 da NT
/// 009 v1.02; antes, o de 24/11/2026 com `versao="1.01"`). Release 1: finNFSe antes de cLocEmi, vAjusteBC, CST/cClassTrib direto em trib, imovel com
/// gLocacao/gUnidImob, bensMoveis, xDescServ no fim do cServ. Release 2: indDest/dest saem do IBSCBS e vao para o
/// infDPS depois do toma (indDest obrigatorio mesmo sem o grupo IBSCBS), comExt com nFatura/vFatura/nDUIMP/nDUE/
/// nContCambio, atvEvento/cMun e vAjusteBCIBSCBSComExt. Release 3 (1.02): `versao="1.02"`, xTpDesconto antes de
/// vDesconto no gDesconto do condominio, no maximo 10 gAjusteBCLocImoveis, chave com serie da DPS + codigo
/// alfanumerico, emitRepres na NFS-e. Regras: Anexo I PRODREST `anexo_i-sefin_adn-dps_nfse-snnfse_prodrest-v1-02-20261208.xlsx`.
pub const LEIAUTE_NT009: &str = "nt009";
/// O padrao: o leiaute que o ambiente recebe no dia em que a DPS e' montada ([`leiaute_no_dia`]).
pub const LEIAUTE_AUTO: &str = "auto";
pub const LEIAUTES: [&str; 3] = [LEIAUTE_AUTO, LEIAUTE_PRODUCAO, LEIAUTE_NT009];
/// Primeiro dia (Brasilia) do nt009 na Producao Restrita: Release 2 em 24/11/2026. Desde entao o esquema dela exige
/// o finNFSe no infDPS, que o leiaute de producao nao tem; desde 08/12/2026 (Release 3) ela so' recebe `versao="1.02"`.
pub const NT009_PRODUCAO_RESTRITA_DESDE: (i32, u32, u32) = (2026, 11, 24);
/// Dia (Brasilia) em que os Releases 1, 2 e 3 da NT 009 entraram em producao: 08/12/2026, e so' nos endpoints NOVOS
/// da Sefin Nacional e do ADN (leiaute 1.02). Os endpoints de producao em uso (1.01) seguem com o leiaute da NT 004
/// (Anexo I v1.01 de 09/02/2026) ate uma NT futura marcar o fim deles; noticia da SE/CGNFS-e "Releases 1, 2 e 3 da Nota
/// Tecnica 009 entram em producao em 08 de dezembro", atualizada em 07/12/2026
/// (<https://www.gov.br/nfse/pt-br/noticias/releases-1-2-e-3-da-nota-tecnica-009-entram-em-producao-em-07-de-dezembro>).
/// Por isso o `leiaute` "auto" nao usa esta data: em producao ele segue no leiaute de producao ([`leiaute_no_dia`]),
/// salvo no cliente com `ClienteNfse::no_leiaute("nt009")`, que usa os endpoints 1.02 (`sefin::SEFIN_PRODUCAO_102`,
/// publicados em 08/12/2026) e monta a DPS em "auto" no nt009.
pub const NT009_PRODUCAO_DESDE: (i32, u32, u32) = (2026, 12, 8);

/// O leiaute que o ambiente (`tpAmb`) recebe em `dia` nos endpoints que o rustnf usa: na Producao Restrita, nt009 a partir
/// de [`NT009_PRODUCAO_RESTRITA_DESDE`] (antes, o de producao); em producao, sempre o de producao, porque o nt009 de
/// producao so' e' recebido nos endpoints novos ([`NT009_PRODUCAO_DESDE`]). E' a escolha do `leiaute` "auto".
pub fn leiaute_no_dia(ambiente: u8, dia: chrono::NaiveDate) -> &'static str {
    if ambiente == AMBIENTE_PRODUCAO {
        return LEIAUTE_PRODUCAO;
    }
    let (a, m, d) = NT009_PRODUCAO_RESTRITA_DESDE;
    let desde = chrono::NaiveDate::from_ymd_opt(a, m, d).expect("data valida");
    if dia >= desde {
        LEIAUTE_NT009
    } else {
        LEIAUTE_PRODUCAO
    }
}
pub(super) const TIPO_AJUSTE_BC: &[&str] = &[
    "2", "5", "6", "7", "8", "9", "99", "101", "102", "103", "104", "105", "199",
];
/// tpAjusteBC de repasse/reembolso (base do IBS/CBS; liberam o ajuste em E0435/E0445).
pub const TIPO_AJUSTE_BC_REPASSE: [&str; 6] = ["101", "102", "103", "104", "105", "199"];
/// tpAjusteBC so' do ISSQN: vedados nos documentos quando ja' ha' pAjusteBCISSQN/vAjusteBCISSQN (E0462, Anexo I PRODREST
/// AI:433 -- a coluna REGRA lista 2/5/6/7/8/9/99; a MENSAGEM acrescenta o 105, vale a regra).
pub const TIPO_AJUSTE_BC_SO_ISSQN: [&str; 7] = ["2", "5", "6", "7", "8", "9", "99"];
pub(super) const TIPO_AJUSTE_LOC_IMOVEL: &[&str] = &["01", "02", "03", "04", "99"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TributacaoMunicipal {
    pub tributacao: u8,
    pub retencao: u8,
    /// pAliq (max 5%, E0595): quando vai depende do regime e do convenio do municipio (Anexo I E0617/E0619 nao
    /// optante: so' com convenio NAO ativo; E0621/E0625/E0628 Simples ME/EPP: conforme apuracao e retencao).
    pub aliquota: Option<Valor>,
    pub pais_resultado: String,
    pub imunidade: Option<u8>,
    pub suspensao_tipo: Option<u8>,
    pub suspensao_processo: String,
    pub beneficio_numero: String,
    pub beneficio_reducao_valor: Option<Valor>,
    pub beneficio_reducao_percentual: Option<Valor>,
    /// 1 isencao, 2 reducao em percentual, 3 reducao em valor, 4 aliquota diferenciada. Nao vai no XML: liga as regras que
    /// dependem dele. A isencao e a aliquota diferenciada so' saem com ele, porque nao levam reducao.
    pub beneficio_tipo: Option<u8>,
}

impl Default for TributacaoMunicipal {
    fn default() -> Self {
        TributacaoMunicipal {
            tributacao: 1,
            retencao: 1,
            aliquota: None,
            pais_resultado: String::new(),
            imunidade: None,
            suspensao_tipo: None,
            suspensao_processo: String::new(),
            beneficio_numero: String::new(),
            beneficio_reducao_valor: None,
            beneficio_reducao_percentual: None,
            beneficio_tipo: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PisCofins {
    pub cst: Valor,
    pub base: Option<Valor>,
    pub aliquota_pis: Option<Valor>,
    pub aliquota_cofins: Option<Valor>,
    pub valor_pis: Option<Valor>,
    pub valor_cofins: Option<Valor>,
    pub tipo_retencao: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TributacaoFederal {
    pub pis_cofins: Option<PisCofins>,
    pub retencao_cp: Option<Valor>,
    pub retencao_irrf: Option<Valor>,
    pub retencao_csll: Option<Valor>,
}

/// UMA forma (Lei 12.741): valores OU percentuais OU percentual do Simples OU nada (indTotTrib 0).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TotalTributos {
    pub valor_federal: Option<Valor>,
    pub valor_estadual: Option<Valor>,
    pub valor_municipal: Option<Valor>,
    pub percentual_federal: Option<Valor>,
    pub percentual_estadual: Option<Valor>,
    pub percentual_municipal: Option<Valor>,
    pub percentual_sn: Option<Valor>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Valores {
    pub servico: Valor,
    pub recebido: Option<Valor>,
    pub desconto_incondicionado: Option<Valor>,
    pub desconto_condicionado: Option<Valor>,
    pub deducao: Option<Deducao>,
    pub municipal: TributacaoMunicipal,
    pub federal: Option<TributacaoFederal>,
    pub total: TotalTributos,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DocReembolso {
    pub tipo: Valor,
    pub emissao: String,
    pub competencia: String,
    pub valor: Valor,
    pub dfe_tipo: Option<u8>,
    pub dfe_tipo_descricao: String,
    pub dfe_chave: String,
    pub outro_cmun: String,
    pub outro_numero: String,
    pub outro_descricao: String,
    pub doc_numero: String,
    pub doc_descricao: String,
    pub tipo_descricao: String,
    pub fornecedor: Option<Pessoa>,
}

/// Grupo da Reforma. Leiaute producao = 1.01 vigente (NT 004 + `tpRetPisCofins` da NT 007); leiaute nt009 = XSD da
/// Producao Restrita de 24/11/2026 (`LEIAUTE_NT009`): `imovel` e `bens_moveis` so' la; `imovel_*` e `reembolsos` so'
/// na producao (no nt009 o reembolso vai em `Valores.deducao.ajustes`, tpAjusteBC 101-105/199). No nt009 `ind_dest`
/// e `destinatario` vao no infDPS (Release 2), nao dentro do IBSCBS. Prazos de destaque por servico: Ato
/// Conjunto RFB/CGIBS no 4/2026 (fica com o integrador). O emissor manda a CLASSIFICACAO (codigos do contador); o SEFIN calcula.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IbsCbs {
    pub cind_op: String,
    pub cst: String,
    pub cclass_trib: String,
    pub ind_dest: u8,
    pub fin: u8,
    pub ind_final: Option<u8>,
    pub tp_oper: Option<u8>,
    pub refs_nfse: Vec<String>,
    pub tp_ente_gov: Option<u8>,
    pub destinatario: Option<Pessoa>,
    pub imovel_cib: String,
    pub imovel_endereco: Option<EnderecoSimples>,
    pub imovel_inscricao: String,
    pub reembolsos: Vec<DocReembolso>,
    /// So' leiaute nt009.
    pub imovel: Option<Imovel>,
    /// So' leiaute nt009.
    pub bens_moveis: Vec<BemMovel>,
    /// So' leiaute nt009 e cTribNac 99.05 (grupo `condominios`).
    pub condominio: Option<Condominio>,
    pub ccred_pres: String,
    pub cst_regular: String,
    pub cclass_trib_regular: String,
    pub dif_uf: Option<Valor>,
    pub dif_mun: Option<Valor>,
    pub dif_cbs: Option<Valor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Dps {
    pub prestador: Prestador,
    pub servico: Servico,
    pub valores: Valores,
    /// cLocEmi (IBGE 7).
    pub cmun_emissor: Valor,
    /// nDPS: sem zero a esquerda, ate 15 digitos; NUNCA reaproveitar.
    pub numero: Valor,
    pub serie: Valor,
    /// Data do fato gerador (default: hoje).
    pub competencia: Option<String>,
    pub ambiente: u8,
    /// 1 prestador, 2 tomador, 3 intermediario.
    pub emitente: u8,
    pub tomador: Option<Pessoa>,
    pub intermediario: Option<Pessoa>,
    pub substituicao: Option<Substituicao>,
    pub ibscbs: Option<IbsCbs>,
    pub motivo_emissao_ti: Option<u8>,
    pub chave_rejeitada: String,
    /// dhEmi em ISO 8601 (default: agora, -03:00; sem fuso = Brasilia).
    pub emissao: Option<String>,
    pub ver_aplic: String,
    pub ctribnac_estrito: bool,
    /// "auto" (padrao: o que o ambiente recebe no dia da montagem, [`leiaute_no_dia`]), "producao" ou "nt009" (XSD da
    /// Producao Restrita de 24/11/2026).
    pub leiaute: String,
    /// O municipio de INCIDENCIA do ISS esta' ativo no Sistema Nacional na competencia. Nao vai no XML: liga as regras que mudam
    /// com ele (por exemplo, o nao optante so' informa a aliquota com o municipio fora). `None` = nao se sabe: so' se recusa o que
    /// as duas situacoes recusam.
    pub convenio_ativo: Option<bool>,
}

impl Default for Dps {
    fn default() -> Self {
        Dps {
            prestador: Prestador::default(),
            servico: Servico::default(),
            valores: Valores::default(),
            cmun_emissor: Valor::default(),
            numero: Valor::default(),
            serie: Valor::from(1u32),
            competencia: None,
            ambiente: AMBIENTE_HOMOLOGACAO,
            emitente: EMITENTE_PRESTADOR,
            tomador: None,
            intermediario: None,
            substituicao: None,
            ibscbs: None,
            motivo_emissao_ti: None,
            chave_rejeitada: String::new(),
            emissao: None,
            ver_aplic: "rustnf".into(),
            ctribnac_estrito: true,
            leiaute: LEIAUTE_AUTO.into(),
            convenio_ativo: None,
        }
    }
}
