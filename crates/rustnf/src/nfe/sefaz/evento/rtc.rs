// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Eventos da apuracao do IBS e da CBS (Reforma Tributaria).
//!
//! NT 2025.002-RTC v1.53, item 8: 13 eventos de NF-e modelo 55 mais o cancelamento generico `110001`, todos recebidos
//! na SVRS (SEFAZ Virtual do Rio Grande do Sul), de um evento por envio (item 8.2). O leiaute de cada um confere com o
//! pacote "Schema dos eventos da NT 2025.002 v1.40 - RTC" do Portal Nacional da NF-e (publicado em 27/07/2026), mais o
//! `e110001` do pacote 010h v1.03 (que inclui os eventos novos na lista de cancelaveis).
//!
//! O `cOrgao` do `infEvento` e' a UF da chave (P08: "Informar o codigo da UF para este evento").
//!
//! NT 2026.011 v1.00 (Portal Nacional da NF-e, 07/12/2026), que tira os eventos da NT 2025.002 e os consolida, 1o lote
//! (homologacao 11/01/2027, producao 18/01/2027; linha `nt2026_011.lote1` de [`crate::nfe::vigencias`]): `211122`
//! (credito de CBS na devolucao de venda anterior a 2027, item 2.13, autorizado no Ambiente Nacional, `cOrgao` 91) e
//! `211134` (aceite de credito por nota de debito, item 2.17, SVRS). Leiaute: `e211122_v1.00.xsd` e
//! `e211134_v1.00.xsd` do pacote PL_010i v1.02. Antes da data do ambiente os dois sao recusados aqui, e tambem o
//! `110001` que cancela um `211122`.
//!
//! 2o lote da NT 2026.011 (homologacao 08/03/2027, producao 05/04/2027; linha `nt2026_011.lote2`): 10 eventos novos
//! ([`LOTE2_NT2026_011`]) e, na mesma data, o leiaute novo do 112130 (`dPerda`, `vIS` e `gEstornoCred` com a chave da
//! nota de aquisicao), do 211124 (`dPerda`) e do 211110 (`xDecPag`), o 112110 tambem do destinatario, o 112150 com a
//! janela de 3 meses da emissao, o 110001 restrito aos cancelaveis de [`CANCELAVEIS_LOTE2`] e o 211150 e os
//! estornos 211154/211158 tambem na NFC-e ([`MODELO_65_LOTE2`]). Antes da data do ambiente o leiaute antigo sai igual e
//! os tipos novos sao recusados. O pacote PL_010i v1.02 so' traz do 2o lote o XSD do 110001, 112110, 212110 e 212120: o
//! resto segue as tabelas da NT (`NT_2026.011_v1.00_Eventos_RTC.txt`), ainda sem esquema oficial nem conferencia na
//! SVRS.
//!
//! Ficaram **fora**: `412150` e `412154` (1o lote da NT 2026.011, autor Fisco; so' como alvo do `110001`), `211120`
//! (eliminado pela propria NT, versao 1.40), `412120` e `412130` (autor Fisco) e `110300` (vinculacao de pagamento, NT
//! 2026.006, evento que a NF-e de hoje nao usa aqui): nenhum e' evento que o contribuinte emitente ou destinatario
//! registre pelos eventos desta NT.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};

use super::super::erro::ErroSefaz;
use super::super::pedidos::{chave_valida, chave_valida_qualquer};
use super::super::tabela::uf_valida;
use super::comum::{montar, protocolo, texto_curto, Cabecalho, Montado};
use crate::nfe::montagem::{dh, documento_cnpj_cpf, uf_codigo, uf_sigla, Dec};
use crate::nfe::vigencias::Ambiente;
use crate::reforma::credpres;

/// `tpEvento` do cancelamento de evento (generico).
pub const CANCELAMENTO_DE_EVENTO: &str = "110001";

/// Um tipo de evento da apuracao.
#[derive(Debug, Clone, Copy)]
pub struct TipoRtc {
    /// `tpEvento`.
    pub tipo: &'static str,
    /// `descEvento`, como o enumerado do XSD (com acento).
    pub descricao: &'static str,
    /// `tpAutor` aceitos (1 emitente, 2 destinatario, 8 sucessora).
    pub autores: &'static [&'static str],
    /// O grupo repetido por item, quando ha.
    pub grupo: Option<&'static str>,
    /// Nomes da tag de quantidade e da de unidade do grupo, quando ha.
    pub quantidade: Option<(&'static str, &'static str)>,
}

const fn t(
    tipo: &'static str,
    descricao: &'static str,
    autores: &'static [&'static str],
    grupo: Option<&'static str>,
    quantidade: Option<(&'static str, &'static str)>,
) -> TipoRtc {
    TipoRtc {
        tipo,
        descricao,
        autores,
        grupo,
        quantidade,
    }
}

/// Os 13 eventos de apuracao da NT 2025.002, os 2 do contribuinte no 1o lote e os 10 do 2o lote da NT 2026.011 e o
/// cancelamento generico, com a descricao do XSD (a dos tipos do 2o lote, da tabela da NT).
pub const EVENTOS: &[TipoRtc] = &[
    t("110001", "Cancelamento de Evento", &[], None, None),
    t(
        "112110",
        "Informação de efetivo pagamento integral para liberar crédito presumido do adquirente",
        &["1"],
        None,
        None,
    ),
    t(
        "112120",
        "Importação em ALC/ZFM não convertida em isenção",
        &["1"],
        Some("gConsumo"),
        Some(("qtde", "unidade")),
    ),
    t(
        "112124",
        "Declaração de tributo de bem não internalizado em área incentivada",
        &["1"],
        Some("gTribRegular"),
        None,
    ),
    t(
        "112130",
        "Perecimento, perda, roubo ou furto durante o transporte contratado pelo fornecedor",
        &["1"],
        Some("gPerecimento"),
        Some(("qPerecimento", "uPerecimento")),
    ),
    t(
        "112140",
        "Fornecimento não realizado com pagamento antecipado",
        &["1"],
        Some("gItemNaoFornecido"),
        Some(("qNaoFornecida", "uNaoFornecida")),
    ),
    t(
        "112150",
        "Atualização da Data de Previsão de Entrega",
        &["1"],
        None,
        None,
    ),
    t(
        "112160",
        "Informação de Pagamento Antecipado",
        &["1"],
        Some("gPagAntecipado"),
        None,
    ),
    t(
        "211110",
        "Solicitação de Apropriação de crédito presumido",
        &["1", "2"],
        Some("gCredPresOper"),
        None,
    ),
    t(
        "211114",
        "Solicitação de Estorno de Crédito presumido apropriado via nota",
        &["1", "2"],
        Some("gCredPresOper"),
        None,
    ),
    t(
        "211118",
        "Solicitação de Estorno de Crédito presumido apropriado via evento",
        &["1", "2"],
        Some("gCredPresOper"),
        None,
    ),
    t(
        "211122",
        "Solicitação de Apropriação de Crédito de CBS relativo a bens recebidos em devolução de vendas anteriores a janeiro/2027",
        &["1", "2"],
        Some("gCreditoCBS"),
        None,
    ),
    t(
        "211124",
        "Perecimento, perda, roubo ou furto durante o transporte contratado pelo adquirente",
        &["2"],
        Some("gPerecimento"),
        Some(("qPerecimento", "uPerecimento")),
    ),
    t(
        "211128",
        "Aceite de débito na apuração por emissão de nota de crédito",
        &["2"],
        None,
        None,
    ),
    t(
        "211130",
        "Imobilização de Item",
        &["2"],
        Some("gImobilizacao"),
        Some(("qImobilizado", "uImobilizado")),
    ),
    t(
        "211134",
        "Aceite de crédito na apuração por emissão de nota de débito",
        &["2"],
        None,
        None,
    ),
    t(
        "211140",
        "Solicitação de Apropriação de Crédito de Combustível",
        &["2"],
        Some("gConsumoComb"),
        Some(("qComb", "uComb")),
    ),
    t(
        "211144",
        "Solicitação de Estorno de Apropriação de Crédito de Combustível",
        &["2"],
        Some("gConsumoComb"),
        Some(("qComb", "uComb")),
    ),
    t(
        "211150",
        "Solicitação de Apropriação de Crédito para bens e serviços que dependem de atividade do adquirente",
        &["2"],
        Some("gCredito"),
        None,
    ),
    t(
        "211154",
        "Solicitação de Estorno de Crédito para bens e serviços que dependem de atividade do adquirente (apropriado por solicitação)",
        &["2"],
        Some("gCredito"),
        None,
    ),
    t(
        "211158",
        "Solicitação de Estorno de Crédito para bens e serviços que dependem de atividade do adquirente (apropriado automaticamente)",
        &["2"],
        Some("gCredito"),
        None,
    ),
    t(
        "211170",
        "Declaração de IBS incidente sobre entrada de bem em área incentivada",
        &["2"],
        Some("gTribIBS"),
        None,
    ),
    t(
        "211180",
        "Percentuais de participação na aquisição de consórcio",
        &["2"],
        None,
        None,
    ),
    t(
        "211190",
        "Solicitação de Estorno de Crédito (Genérico)",
        &["2"],
        Some("gCredito"),
        None,
    ),
    t(
        "212110",
        "Manifestação sobre Pedido de Transferência de Crédito de IBS em Operação de Sucessão",
        &["8"],
        None,
        None,
    ),
    t(
        "212120",
        "Manifestação sobre Pedido de Transferência de Crédito de CBS em Operação de Sucessão",
        &["8"],
        None,
        None,
    ),
];

/// `tpEventoAut` aceitos pelo `110001`: o enumerado do `e110001_v1.00.xsd` do pacote 010h v1.03 somado ao do pacote
/// PL_010i v1.02 (NT 2025.002 v1.60 e NT 2026.011 v1.00), que tira da lista os eventos "nao passiveis de cancelamento"
/// e poe os novos. Vale ate o 2o lote da NT 2026.011; dele em diante, [`CANCELAVEIS_LOTE2`].
pub const CANCELAVEIS: &[&str] = &[
    "110300", "112110", "112120", "112124", "112130", "112140", "112150", "112160", "211110",
    "211120", "211122", "211124", "211128", "211130", "211140", "211150", "211158", "211170",
    "211190", "212110", "212120", "412120", "412130", "412140", "412150", "412154", "420110",
    "420120", "420130", "420140", "420150", "420160", "420170",
];

/// `tpEventoAut` do `110001` do 2o lote da NT 2026.011 em diante: os 13 da P23-10 do item 2.32
/// (`NT_2026.011_v1.00_Eventos_RTC.txt:2248-2249`) e o `110300` (vinculo do pagamento), que o
/// `PL_010i_v1.03/e110001_v1.00.xsd:39` (21/12/2026) devolveu; o v1.02 o tirava. Quem confere a P23-10 na SEFAZ e' o
/// schema (rejeicao 215). O que saiu (211110, 211140, 211150, 112110, 112150, 212110...) se corrige pelo evento de
/// estorno, nao pelo cancelamento.
pub const CANCELAVEIS_LOTE2: &[&str] = &[
    "110300", "112120", "112124", "112130", "112140", "112160", "211122", "211124", "211130",
    "211158", "211170", "211190", "412150", "412154",
];

/// Eventos do 1o lote da NT 2026.011 (`NT_2026.011_v1.00_Eventos_RTC`, cronograma da versao 1.00): nao existem antes
/// da linha `nt2026_011.lote1` de [`crate::nfe::vigencias`] no ambiente. `412150` e `412154` sao do Fisco: aqui so'
/// contam como alvo do `110001`.
pub const LOTE1_NT2026_011: &[&str] = &["211122", "211134", "412150", "412154"];

/// Eventos do 2o lote da NT 2026.011 (cronograma da versao 1.00, `:100-120`): nao existem antes da linha
/// `nt2026_011.lote2` de [`crate::nfe::vigencias`] no ambiente.
pub const LOTE2_NT2026_011: &[&str] = &[
    "112124", "112160", "211114", "211118", "211144", "211154", "211158", "211170", "211180",
    "211190",
];

/// Eventos que tambem existem na NFC-e (modelo 65) do 2o lote em diante ("Modelo: NF-e modelo 55 / NFC-e modelo 65",
/// `:1554`, `:1614`, `:1677`), e o `110001` que cancela um deles.
pub const MODELO_65_LOTE2: &[&str] = &["211150", "211154", "211158"];

/// O estorno e o evento que ele estorna, pelo `idEvento` (P23-20, rejeicao 1351).
pub const ESTORNA: &[(&str, &str)] = &[
    ("211118", "211110"),
    ("211144", "211140"),
    ("211154", "211150"),
];

/// `xDecPag` do 211110 do 2o lote (P33, `:804-828`, 549 ou 557 caracteres): `[0]` com acento, `[1]` sem.
pub const X_DEC_PAG: [&str; 2] = [
    "Declaro, para fins de apropriação do crédito presumido solicitado, relativo à operação registrada no documento \
fiscal eletrônico a que se refere este evento: I - já ter efetuado o pagamento integral do valor da operação ao \
fornecedor, nos termos do art. 126, § 5º, II, da Lei Complementar nº 214, de 16 de janeiro de 2025; II - estar \
ciente de que a prestação de declaração falsa sujeita-me às penalidades administrativas e sanções penais \
previstas na legislação, sem prejuízo do estorno do crédito indevidamente apropriado com os acréscimos legais.",
    "Declaro, para fins de apropriacao do credito presumido solicitado, relativo a operacao registrada no documento \
fiscal eletronico a que se refere este evento: I - ja ter efetuado o pagamento integral do valor da operacao ao \
fornecedor, nos termos do art. 126, paragrafo 5o, II, da Lei Complementar no 214, de 16 de janeiro de 2025; II - \
estar ciente de que a prestacao de declaracao falsa sujeita-me as penalidades administrativas e sancoes penais \
previstas na legislacao, sem prejuizo do estorno do credito indevidamente apropriado com os acrescimos legais.",
];

/// Eventos autorizados no Ambiente Nacional, nao na SVRS (NT 2026.011 v1.00, item 2.1 e P23-10 do 211122, rejeicao
/// 1355); o `110001` que cancela um deles tambem vai ao Ambiente Nacional (P23-20 do item 2.32).
pub const NO_AMBIENTE_NACIONAL: &[&str] = &["211122"];

/// O tipo do evento, ou o que o `110001` cancela.
fn alvo_de<'a>(tipo: &'a str, evento_cancelado: &'a str) -> &'a str {
    if tipo == CANCELAMENTO_DE_EVENTO {
        evento_cancelado.trim()
    } else {
        tipo
    }
}

/// Onde o evento e' autorizado: `"AN"` (Ambiente Nacional) ou `"SVRS"`. No `110001` vale o evento que se cancela.
#[must_use]
pub fn autorizador_rtc(tipo: &str, evento_cancelado: &str) -> &'static str {
    if NO_AMBIENTE_NACIONAL.contains(&alvo_de(tipo, evento_cancelado)) {
        "AN"
    } else {
        "SVRS"
    }
}

/// Modelos de nota em que o evento (ou o que o `110001` cancela) existe; o `65` so' a partir do 2o lote da NT 2026.011
/// (a data, [`evento_rtc`] confere).
#[must_use]
pub fn modelo_aceito(tipo: &str, evento_cancelado: &str) -> &'static [&'static str] {
    if MODELO_65_LOTE2.contains(&alvo_de(tipo, evento_cancelado)) {
        &["55", "65"]
    } else {
        &["55"]
    }
}

/// O evento (ou o que o `110001` cancela) ainda nao existe no `dia` e no ambiente? Devolve o inicio e o lote.
fn antes_do_lote(
    alvo: &str,
    dia: NaiveDate,
    ambiente: Ambiente,
) -> Option<(NaiveDate, &'static str)> {
    [
        ("nt2026_011.lote1", LOTE1_NT2026_011, "1o lote"),
        ("nt2026_011.lote2", LOTE2_NT2026_011, "2o lote"),
    ]
    .into_iter()
    .filter(|(_, tipos, _)| tipos.contains(&alvo))
    .find_map(|(chave, _, nome)| {
        crate::nfe::vigencias::inicio(chave, ambiente)
            .filter(|i| dia < *i)
            .map(|i| (i, nome))
    })
}

/// O 2o lote da NT 2026.011 ja' vale no `dia` e no ambiente?
fn no_lote2(dia: NaiveDate, ambiente: Ambiente) -> bool {
    crate::nfe::vigencias::inicio("nt2026_011.lote2", ambiente).is_some_and(|i| dia >= i)
}

/// `tpNF` da nota x `tpAutor` (2P21-30/-40, rejeicao 1347): o `tpAutor` que o tipo exige na nota de saida (`1`) e na
/// de entrada (`0`). `None` = o tipo nao tem essa regra.
fn autor_por_tpnf(tipo: &str, nf: &str) -> Option<&'static str> {
    match (tipo, nf) {
        ("112110", "1") | ("211110" | "211114" | "211118", "0") => Some("1"),
        ("112110", "0") | ("211110" | "211114" | "211118", "1") => Some("2"),
        _ => None,
    }
}

/// `descEvento` no dia do evento: o do 212110 e do 212120 passa a "Operacoes de Sucessao" (plural) no 2o lote da NT
/// 2026.011 ("Atualizacao na descricao do evento", cronograma `:116-120`; `PL_010i_v1.02/e212110_v1.00.xsd`); antes
/// dele, "Operacao" (pacote da v1.40). A NT 2025.002 v1.60, do PL_010i, nao muda esses eventos.
fn descricao_no_dia(tipo: &TipoRtc, dia: NaiveDate, ambiente: Ambiente) -> String {
    if no_lote2(dia, ambiente) && matches!(tipo.tipo, "212110" | "212120") {
        tipo.descricao
            .replace("em Operação de Sucessão", "em Operações de Sucessão")
    } else {
        tipo.descricao.to_string()
    }
}

/// O tipo de evento de apuracao, se `tipo` e' um.
#[must_use]
pub fn tipo_rtc(tipo: &str) -> Option<&'static TipoRtc> {
    EVENTOS.iter().find(|e| e.tipo == tipo)
}

/// Um item (`det/@nItem` da NF-e) de um evento por item. Os valores vao em texto decimal (`10.50` ou `10,50`). O que
/// nao existe no grupo do tipo tem de ficar `None` (ou vazio): informado e' erro, porque costuma ser campo trocado.
#[derive(Debug, Clone, Default)]
pub struct ItemRtc {
    /// `nItem`: o item da NF-e, de 1 a 990.
    pub item: u32,
    /// `vIBS` (ou `vCredIBS` no 211150, 211154, 211158 e 211190; nao existe no 211122).
    pub v_ibs: Option<String>,
    /// `vCBS` (ou `vCredCBS` no 211150, 211154, 211158, 211190 e 211122; `vTribRegCBS` no 112124).
    pub v_cbs: Option<String>,
    /// Quantidade (`qtde`, `qPerecimento`...), ate 11 inteiros e 4 casas.
    pub quantidade: Option<String>,
    /// Unidade (ate 6 caracteres).
    pub unidade: Option<String>,
    /// So' no 112130 antes do 2o lote: `vIBS` do estorno do credito.
    pub v_ibs_estorno: Option<String>,
    /// So' no 112130 antes do 2o lote: `vCBS` do estorno do credito.
    pub v_cbs_estorno: Option<String>,
    /// `vBCCredPres` no 211110; `vBC` no 211170.
    pub v_bc: Option<String>,
    /// So' no 211110: `cCredPres`, 2 digitos.
    pub c_cred_pres: Option<String>,
    /// So' no 211110: `pCredPres` do IBS.
    pub p_cred_ibs: Option<String>,
    /// `vCredPres` do IBS no 211110; `vCredPresIBS` no 211114 e no 211118.
    pub v_cred_ibs: Option<String>,
    /// So' no 211110: `pCredPres` da CBS.
    pub p_cred_cbs: Option<String>,
    /// `vCredPres` da CBS no 211110; `vCredPresCBS` no 211114 e no 211118.
    pub v_cred_cbs: Option<String>,
    /// So' no 112130 do 2o lote, opcional: `vIS`.
    pub v_is: Option<String>,
    /// So' no 112130 do 2o lote: os creditos a estornar (`gEstornoCred`, 1 a 990).
    pub estornos: Vec<EstornoCred>,
    /// So' no 112160: as chaves das NF-e (modelo 55) de pagamento antecipado (`gRefNFe`, 1 a 99).
    pub refs_nfe: Vec<String>,
    /// 112124 (`CSTReg`) e 211170 (`CST`): 3 digitos.
    pub cst: Option<String>,
    /// 112124 (`cClassTribReg`) e 211170 (`cClassTrib`): 6 digitos.
    pub c_class_trib: Option<String>,
    /// 112124 e 211170: aliquota efetiva do IBS da UF.
    pub p_ibs_uf: Option<String>,
    /// 112124 e 211170: valor do IBS da UF.
    pub v_ibs_uf: Option<String>,
    /// 112124 e 211170: aliquota efetiva do IBS do municipio.
    pub p_ibs_mun: Option<String>,
    /// 112124 e 211170: valor do IBS do municipio.
    pub v_ibs_mun: Option<String>,
    /// So' no 112124: aliquota efetiva da CBS (o valor vai em `v_cbs`).
    pub p_cbs: Option<String>,
    /// So' no 211190: `cMotivo` (1, 2 ou 9).
    pub c_motivo: Option<String>,
    /// So' no 211190: `xMotivo` (1 a 500 caracteres).
    pub x_motivo: Option<String>,
}

/// Um credito a estornar no 112130 do 2o lote (`gEstornoCred`, P30-P32): a chave da nota de aquisicao e os valores.
#[derive(Debug, Clone, Default)]
pub struct EstornoCred {
    /// `refNFe`: a chave da nota de aquisicao.
    pub ref_nfe: String,
    /// `vIBS` do credito a estornar.
    pub v_ibs: Option<String>,
    /// `vCBS` do credito a estornar.
    pub v_cbs: Option<String>,
}

/// Um ente do consorcio no 211180 (`gPercParticipacao`): UM de `uf` (sigla ou codigo), `municipio` (IBGE, 7 digitos)
/// ou `uniao` (sai `91`), e o `percentual`.
#[derive(Debug, Clone, Default)]
pub struct Participacao {
    /// UF (sigla ou codigo IBGE): `cUFEnteGov`.
    pub uf: Option<String>,
    /// Municipio (IBGE, 7 digitos): `cMunEnteGov`.
    pub municipio: Option<String>,
    /// A Uniao: `cUniao` 91.
    pub uniao: bool,
    /// `pParticipacao`.
    pub percentual: Option<String>,
}

/// Os dados de um evento de apuracao.
#[derive(Debug, Clone)]
pub struct EventoRtc<'a> {
    /// A chave da NF-e (modelo 55; a NFC-e, modelo 65, so' nos de [`MODELO_65_LOTE2`] do 2o lote em diante).
    pub chave: &'a str,
    /// `tpEvento` (um de [`EVENTOS`]).
    pub tipo: &'a str,
    /// `nSeqEvento`, de 1 a 99. No `110001` e' a sequencia do evento que se cancela.
    pub seq: u32,
    /// Ambiente.
    pub ambiente: Ambiente,
    /// Data e hora do evento.
    pub quando: DateTime<FixedOffset>,
    /// Versao do aplicativo do autor (ate 20 caracteres).
    pub ver_aplic: &'a str,
    /// CNPJ ou CPF de quem registra; `None` = o emitente da chave.
    pub autor: Option<&'a str>,
    /// UF (sigla ou codigo) de quem registra; `None` = a da chave, so' se o autor e' o emitente.
    pub uf_autor: Option<&'a str>,
    /// So' onde ha 2 autores (211110, 211114, 211118; 112110 do 2o lote) escolhe (1 ou 2); `None` = sai do `tp_nf`,
    /// senao do autor.
    pub tp_autor: Option<&'a str>,
    /// Os itens, nos eventos por item.
    pub itens: Vec<ItemRtc>,
    /// `indAceitacao` do 211128, 211134, 212110 e 212120.
    pub aceite: Option<bool>,
    /// `dPrevEntrega` do 112150.
    pub data_entrega: Option<NaiveDate>,
    /// `tpEventoAut` do 110001: o evento que se cancela.
    pub evento_cancelado: &'a str,
    /// `nProtEvento` do 110001: o protocolo do evento que se cancela.
    pub protocolo_evento: &'a str,
    /// So' no 112150, opcional: o dia da emissao da NF-e no fuso da UF (a chave so' traz o ano e o mes). Informado, a
    /// nova data nao passa de 90 dias dele (Decreto 12.955/2026, art. 11, par. 10, I, redacao do Decreto 13.194/2026)
    /// e, do 2o lote em diante, fica de 0 a 3 meses dele (2P23-10/-20).
    pub emissao_nota: Option<NaiveDate>,
    /// So' no 112150, opcional: a data prevista que o evento troca. Informada, a prorrogacao so' sai ate ela (par. 10,
    /// II, mesma redacao).
    pub previsao_anterior: Option<NaiveDate>,
    /// 2o lote, so' no 112110, 211110, 211114 e 211118: o `tpNF` da nota (`"0"` entrada, `"1"` saida). Escolhe o
    /// `tpAutor` quando omitido e confere o informado (2P21-30/-40, rejeicao 1347).
    pub tp_nf: Option<&'a str>,
    /// 2o lote, 112130 e 211124: `dPerda`, a data do perecimento, perda, roubo ou furto.
    pub data_perda: Option<NaiveDate>,
    /// 211118, 211144 e 211154: o `Id` do evento que se estorna (`ID` + tipo + chave + sequencia, 54 caracteres).
    pub id_evento: &'a str,
    /// 2o lote, 211110: poe o `xDecPag` (o `cCredPres` com `indDecPag` 1 exige; o com 0 recusa).
    pub declaracao_pagamento: bool,
    /// O `xDecPag` sem acento ([`X_DEC_PAG`]`[1]`).
    pub sem_acento: bool,
    /// 211180: os entes do consorcio (a soma da 100).
    pub participacoes: Vec<Participacao>,
}

impl<'a> EventoRtc<'a> {
    /// Evento sem autor distinto do emitente, sem itens e sem os campos de tipo; preencha o que o tipo pede.
    #[must_use]
    pub fn novo(
        chave: &'a str,
        tipo: &'a str,
        seq: u32,
        ambiente: Ambiente,
        quando: DateTime<FixedOffset>,
        ver_aplic: &'a str,
    ) -> Self {
        EventoRtc {
            chave,
            tipo,
            seq,
            ambiente,
            quando,
            ver_aplic,
            autor: None,
            uf_autor: None,
            tp_autor: None,
            itens: Vec::new(),
            aceite: None,
            data_entrega: None,
            evento_cancelado: "",
            protocolo_evento: "",
            emissao_nota: None,
            previsao_anterior: None,
            tp_nf: None,
            data_perda: None,
            id_evento: "",
            declaracao_pagamento: false,
            sem_acento: false,
            participacoes: Vec::new(),
        }
    }
}

/// Numero do XSD: ate `inteiros` digitos inteiros e `casas` casas fixas (ou de `casas` a `casas_max`).
fn valor(
    v: Option<&String>,
    campo: &str,
    inteiros: usize,
    casas: u32,
    casas_max: Option<u32>,
) -> Result<String, ErroSefaz> {
    let Some(s) = v.filter(|s| !s.trim().is_empty()) else {
        return Err(ErroSefaz::novo(format!("{campo}: obrigatorio"), campo));
    };
    let d = Dec::parse(s, campo).map_err(|e| ErroSefaz::novo(e.mensagem, campo))?;
    if d.negativo() {
        return Err(ErroSefaz::novo(
            format!("{campo}: valor negativo ({})", d.fixo(d.casas())),
            campo,
        ));
    }
    let teto = casas_max.unwrap_or(casas);
    if d.casas() > teto {
        return Err(ErroSefaz::novo(
            format!(
                "{campo}: {} tem mais de {teto} casas decimais",
                d.fixo(d.casas())
            ),
            campo,
        ));
    }
    let saida = d.fixo(if casas_max.is_some() {
        casas.max(d.casas())
    } else {
        casas
    });
    if saida.split('.').next().unwrap_or("").len() > inteiros {
        return Err(ErroSefaz::novo(
            format!("{campo}: {saida} passa de {inteiros} digitos inteiros"),
            campo,
        ));
    }
    Ok(saida)
}

/// O texto que [`valor`] devolveu, de volta em numero.
fn dec_de(s: &str) -> Dec {
    Dec::parse(s, "x").unwrap_or(Dec::ZERO)
}

/// Exatamente `n` digitos.
fn digitos(v: Option<&String>, campo: &str, n: usize) -> Result<String, ErroSefaz> {
    let s = v.map_or("", |x| x.trim());
    if s.len() != n || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroSefaz::novo(format!("{campo}: {n} digitos"), campo));
    }
    Ok(s.to_string())
}

/// Chave referenciada (`refNFe`, P26-10/P30a-10 = rejeicao 1348: UF, ano e mes, CNPJ ou CPF e DV). `so_55`: a nota de
/// pagamento antecipado do 112160 e' NF-e modelo 55.
fn ref_nfe(v: &str, campo: &str, so_55: bool) -> Result<String, ErroSefaz> {
    let c = chave_valida_qualquer(v)
        .map_err(|e| ErroSefaz::novo(format!("{campo}: {} (rejeicao 1348)", e.mensagem), campo))?;
    if so_55 && c.modelo != "55" {
        return Err(ErroSefaz::novo(
            format!(
                "{campo}: a nota de pagamento antecipado e' NF-e modelo 55, nao {}",
                c.modelo
            ),
            campo,
        ));
    }
    Ok(c.chave)
}

/// `gTribRegular` do 112124 (P26-P33, `reg` = `Reg`, com a CBS) ou o miolo do `gTribIBS` do 211170 (P28-P32, `reg`
/// vazio, sem a CBS).
fn trib(it: &ItemRtc, reg: &str, com_cbs: bool) -> Result<String, ErroSefaz> {
    let cst = digitos(it.cst.as_ref(), &format!("CST{reg}"), 3)?;
    let cct = digitos(it.c_class_trib.as_ref(), &format!("cClassTrib{reg}"), 6)?;
    let mut out = format!("<CST{reg}>{cst}</CST{reg}><cClassTrib{reg}>{cct}</cClassTrib{reg}>");
    let mut pares = vec![
        ("IBSUF", &it.p_ibs_uf, &it.v_ibs_uf),
        ("IBSMun", &it.p_ibs_mun, &it.v_ibs_mun),
    ];
    if com_cbs {
        pares.push(("CBS", &it.p_cbs, &it.v_cbs));
    }
    for (nome, p, v) in pares {
        let (pt, vt) = (format!("pAliqEfet{reg}{nome}"), format!("vTrib{reg}{nome}"));
        out.push_str(&format!(
            "<{pt}>{}</{pt}><{vt}>{}</{vt}>",
            valor(p.as_ref(), &pt, 3, 2, Some(4))?,
            valor(v.as_ref(), &vt, 13, 2, None)?
        ));
    }
    Ok(out)
}

/// `gEstornoCred` do 112130 do 2o lote (P30-P32, 1 a 990 por item).
fn estornos(lista: &[EstornoCred], n: u32) -> Result<String, ErroSefaz> {
    if lista.is_empty() || lista.len() > 990 {
        return Err(ErroSefaz::novo(
            format!(
                "nItem {n}: gEstornoCred de 1 a 990 (chave da nota de aquisicao, vIBS e vCBS do credito)"
            ),
            "gEstornoCred",
        ));
    }
    let mut out = String::new();
    for e in lista {
        out.push_str(&format!(
            "<gEstornoCred><refNFe>{}</refNFe><vIBS>{}</vIBS><vCBS>{}</vCBS></gEstornoCred>",
            ref_nfe(&e.ref_nfe, "refNFe", false)?,
            valor(e.v_ibs.as_ref(), "vIBS", 13, 2, None)?,
            valor(e.v_cbs.as_ref(), "vCBS", 13, 2, None)?
        ));
    }
    Ok(out)
}

/// O campo `k` do item existe no tipo (e na data: o 112130 troca de leiaute no 2o lote)?
fn aceita(tipo: &str, lote2: bool, k: &str) -> bool {
    let estoque = matches!(k, "v_ibs" | "v_cbs" | "quantidade" | "unidade");
    let trib = matches!(
        k,
        "cst" | "c_class_trib" | "p_ibs_uf" | "v_ibs_uf" | "p_ibs_mun" | "v_ibs_mun"
    );
    match tipo {
        "112130" => {
            estoque
                || if lote2 {
                    matches!(k, "v_is" | "estornos")
                } else {
                    matches!(k, "v_ibs_estorno" | "v_cbs_estorno")
                }
        }
        "211110" => matches!(
            k,
            "v_bc" | "c_cred_pres" | "p_cred_ibs" | "v_cred_ibs" | "p_cred_cbs" | "v_cred_cbs"
        ),
        "211114" | "211118" => matches!(k, "v_cred_ibs" | "v_cred_cbs"),
        "211122" => k == "v_cbs",
        "211150" | "211154" | "211158" => matches!(k, "v_ibs" | "v_cbs"),
        "211190" => matches!(k, "v_ibs" | "v_cbs" | "c_motivo" | "x_motivo"),
        "112124" => trib || matches!(k, "p_cbs" | "v_cbs"),
        "211170" => trib || k == "v_bc",
        "112160" => k == "refs_nfe",
        _ => estoque,
    }
}

/// Os campos de `it` que o tipo nao tem, em ordem alfabetica.
fn campos_que_sobram(tipo: &str, lote2: bool, it: &ItemRtc) -> Vec<&'static str> {
    let presentes: [(&'static str, bool); 24] = [
        ("c_class_trib", it.c_class_trib.is_some()),
        ("c_cred_pres", it.c_cred_pres.is_some()),
        ("c_motivo", it.c_motivo.is_some()),
        ("cst", it.cst.is_some()),
        ("estornos", !it.estornos.is_empty()),
        ("p_cbs", it.p_cbs.is_some()),
        ("p_cred_cbs", it.p_cred_cbs.is_some()),
        ("p_cred_ibs", it.p_cred_ibs.is_some()),
        ("p_ibs_mun", it.p_ibs_mun.is_some()),
        ("p_ibs_uf", it.p_ibs_uf.is_some()),
        ("quantidade", it.quantidade.is_some()),
        ("refs_nfe", !it.refs_nfe.is_empty()),
        ("unidade", it.unidade.is_some()),
        ("v_bc", it.v_bc.is_some()),
        ("v_cbs", it.v_cbs.is_some()),
        ("v_cbs_estorno", it.v_cbs_estorno.is_some()),
        ("v_cred_cbs", it.v_cred_cbs.is_some()),
        ("v_cred_ibs", it.v_cred_ibs.is_some()),
        ("v_ibs", it.v_ibs.is_some()),
        ("v_ibs_estorno", it.v_ibs_estorno.is_some()),
        ("v_ibs_mun", it.v_ibs_mun.is_some()),
        ("v_ibs_uf", it.v_ibs_uf.is_some()),
        ("v_is", it.v_is.is_some()),
        ("x_motivo", it.x_motivo.is_some()),
    ];
    presentes
        .into_iter()
        .filter(|(k, tem)| *tem && !aceita(tipo, lote2, k))
        .map(|(k, _)| k)
        .collect()
}

fn credito_presumido(it: &ItemRtc, lote2: bool) -> Result<String, ErroSefaz> {
    let c = it.c_cred_pres.as_deref().unwrap_or("").trim().to_string();
    if c.len() != 2 || !c.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroSefaz::novo(
            "cCredPres: 2 digitos (tabela cCredPres, Anexo IV da NT)",
            "cCredPres",
        ));
    }
    let vbc = valor(it.v_bc.as_ref(), "vBCCredPres", 13, 2, None)?;
    let mut m = format!("<vBCCredPres>{vbc}</vBCCredPres><cCredPres>{c}</cCredPres>");
    for (g, p, v, regra, rejeicao) in [
        (
            "gIBSCredPres",
            &it.p_cred_ibs,
            &it.v_cred_ibs,
            "P29-10",
            "1358",
        ),
        (
            "gCBSCredPres",
            &it.p_cred_cbs,
            &it.v_cred_cbs,
            "P32-10",
            "1359",
        ),
    ] {
        if p.is_none() && v.is_none() {
            continue;
        }
        let pt = valor(p.as_ref(), "pCredPres", 3, 2, Some(4))?;
        let vt = valor(v.as_ref(), "vCredPres", 13, 2, None)?;
        // 2o lote (`:858-890`): vCredPres = vBCCredPres x pCredPres, com 0,01 de tolerancia; o produto arredondado a 2
        // casas (meio para cima) antes; como a SEFAZ arredonda, a NT nao diz
        let calc = dec_de(&vbc)
            .vezes(dec_de(&pt))
            .vezes(dec_de("0.01"))
            .arred(2);
        if lote2 && dec_de(&vt).menos(calc).abs().maior(dec_de("0.01")) {
            return Err(ErroSefaz::novo(
                format!(
                    "nItem {}: vCredPres {vt} difere de vBCCredPres x pCredPres = {} (tolerancia 0,01; NT 2026.011 \
                     {regra}, rejeicao {rejeicao})",
                    it.item,
                    calc.fixo(2)
                ),
                "vCredPres",
            ));
        }
        m.push_str(&format!(
            "<{g}><pCredPres>{pt}</pCredPres><vCredPres>{vt}</vCredPres></{g}>"
        ));
    }
    // Tabela cCredPres: 2P25a-10/1055, 2P26-10/1053, 2P26-20/1054, 2P30-10/1050 e 2P30-20/1058 (NT 2025.002 v1.53).
    let tem = |p: &Option<String>, v: &Option<String>| p.is_some() || v.is_some();
    if let Some(v) = credpres::conferir_grupos(
        &c,
        tem(&it.p_cred_ibs, &it.v_cred_ibs),
        tem(&it.p_cred_cbs, &it.v_cred_cbs),
    ) {
        return Err(ErroSefaz::novo(
            format!(
                "nItem {}: {} (NT 2025.002 {}, rejeicao {})",
                it.item, v.mensagem, v.regra_evento, v.rejeicao
            ),
            v.campo,
        ));
    }
    Ok(m)
}

fn com_estoque(
    tipo: &str,
    quantidade: Option<(&str, &str)>,
    it: &ItemRtc,
    lote2: bool,
) -> Result<String, ErroSefaz> {
    let (tq, tu) = quantidade.unwrap_or(("qtde", "unidade"));
    let mut estoque = format!(
        "<{tq}>{}</{tq}><{tu}>{}</{tu}>",
        valor(it.quantidade.as_ref(), tq, 11, 4, None)?,
        texto_curto(it.unidade.as_deref().unwrap_or(""), tu, 6)?
    );
    let mut v_is = String::new();
    if tipo == "112130" && lote2 {
        // P26a vIS 0-1 e P30 gEstornoCred 1-990 (`:521-530`)
        if it.v_is.is_some() {
            v_is = format!(
                "<vIS>{}</vIS>",
                valor(it.v_is.as_ref(), "vIS", 13, 2, None)?
            );
        }
        estoque.push_str(&estornos(&it.estornos, it.item)?);
    } else if tipo == "112130" {
        estoque.push_str(&format!(
            "<vIBS>{}</vIBS><vCBS>{}</vCBS>",
            valor(it.v_ibs_estorno.as_ref(), "vIBS", 13, 2, None)?,
            valor(it.v_cbs_estorno.as_ref(), "vCBS", 13, 2, None)?
        ));
    }
    Ok(format!(
        "<vIBS>{}</vIBS><vCBS>{}</vCBS>{v_is}<gControleEstoque>{estoque}</gControleEstoque>",
        valor(it.v_ibs.as_ref(), "vIBS", 13, 2, None)?,
        valor(it.v_cbs.as_ref(), "vCBS", 13, 2, None)?
    ))
}

/// O miolo do grupo de um item.
fn miolo(
    tipo: &str,
    grupo: &str,
    quantidade: Option<(&str, &str)>,
    it: &ItemRtc,
    lote2: bool,
) -> Result<String, ErroSefaz> {
    let n = it.item;
    Ok(match (tipo, grupo) {
        ("211110", _) => credito_presumido(it, lote2)?,
        // 211114 P25-P26 (`:958-959`), 211118 P26-P27 (`:1035-1036`)
        ("211114" | "211118", _) => format!(
            "<vCredPresIBS>{}</vCredPresIBS><vCredPresCBS>{}</vCredPresCBS>",
            valor(it.v_cred_ibs.as_ref(), "vCredPresIBS", 13, 2, None)?,
            valor(it.v_cred_cbs.as_ref(), "vCredPresCBS", 13, 2, None)?
        ),
        (_, "gCreditoCBS") => format!(
            "<vCredCBS>{}</vCredCBS>",
            valor(it.v_cbs.as_ref(), "vCredCBS", 13, 2, None)?
        ),
        (_, "gCredito") => {
            let mut m = format!(
                "<vCredIBS>{}</vCredIBS><vCredCBS>{}</vCredCBS>",
                valor(it.v_ibs.as_ref(), "vCredIBS", 13, 2, None)?,
                valor(it.v_cbs.as_ref(), "vCredCBS", 13, 2, None)?
            );
            if tipo == "211190" {
                // P27-P28 (`:1892-1895`)
                let mo = it.c_motivo.as_deref().unwrap_or("").trim();
                if !matches!(mo, "1" | "2" | "9") {
                    return Err(ErroSefaz::novo(
                        "cMotivo: 1 (valor a maior sem nota de reducao), 2 (destinatario errado) ou 9 (outros)",
                        "cMotivo",
                    ));
                }
                m.push_str(&format!(
                    "<cMotivo>{mo}</cMotivo><xMotivo>{}</xMotivo>",
                    texto_curto(it.x_motivo.as_deref().unwrap_or(""), "xMotivo", 500)?
                ));
            }
            m
        }
        // 112124 P25-P33 (`:433-443`)
        (_, "gTribRegular") => trib(it, "Reg", true)?,
        // 211170 P26-P32
        (_, "gTribIBS") => format!(
            "<vBC>{}</vBC>{}",
            valor(it.v_bc.as_ref(), "vBC", 13, 2, None)?,
            trib(it, "", false)?
        ),
        // 112160 P23-P26 (`:711-715`)
        (_, "gPagAntecipado") => {
            if it.refs_nfe.is_empty() || it.refs_nfe.len() > 99 {
                return Err(ErroSefaz::novo(
                    format!("nItem {n}: gRefNFe de 1 a 99 chaves de nota de pagamento antecipado"),
                    "gRefNFe",
                ));
            }
            let mut m = String::new();
            for r in &it.refs_nfe {
                m.push_str(&format!(
                    "<gRefNFe><refNFe>{}</refNFe></gRefNFe>",
                    ref_nfe(r, "refNFe", true)?
                ));
            }
            m
        }
        _ => com_estoque(tipo, quantidade, it, lote2)?,
    })
}

fn itens(
    tipo: &str,
    grupo: &str,
    quantidade: Option<(&str, &str)>,
    lista: &[ItemRtc],
    lote2: bool,
) -> Result<String, ErroSefaz> {
    // 112124: gTribRegular 0-990, so' na retificacao dos dados da nota (P24, `:433-434`)
    if lista.is_empty() && tipo != "112124" {
        return Err(ErroSefaz::novo(
            format!("evento {tipo}: informe ao menos 1 item ({grupo})"),
            grupo,
        ));
    }
    if lista.len() > 990 {
        return Err(ErroSefaz::novo(
            format!("{grupo}: {} itens, maximo 990", lista.len()),
            grupo,
        ));
    }
    let mut vistos = std::collections::BTreeSet::new();
    let mut out = String::new();
    for it in lista {
        let sobra = campos_que_sobram(tipo, lote2, it);
        if !sobra.is_empty() {
            return Err(ErroSefaz::novo(
                format!(
                    "{grupo}: campo(s) {} nao existe(m) no evento {tipo}",
                    sobra.join(", ")
                ),
                grupo,
            ));
        }
        if !(1..=990).contains(&it.item) {
            return Err(ErroSefaz::novo(
                format!("{grupo}: nItem de 1 a 990 (det/@nItem da NF-e)"),
                "nItem",
            ));
        }
        if !vistos.insert(it.item) {
            return Err(ErroSefaz::novo(
                format!("{grupo}: nItem {} repetido", it.item),
                "nItem",
            ));
        }
        out.push_str(&format!(
            "<{grupo} nItem=\"{}\">{}</{grupo}>",
            it.item,
            miolo(tipo, grupo, quantidade, it, lote2)?
        ));
    }
    Ok(out)
}

/// De quem e' o evento: (`CNPJ` ou `CPF`, documento, autor e' o emitente).
fn autor_do_evento(
    e: &EventoRtc<'_>,
    c: &crate::chave_dfe::Chave,
) -> Result<(&'static str, String, bool), ErroSefaz> {
    let tag_emitente = if c.emitente_cpf { "CPF" } else { "CNPJ" };
    let informado = e.autor.map(str::trim).filter(|s| !s.is_empty());
    let (tag, doc) = match informado {
        None => (tag_emitente, c.emitente.clone()),
        Some(a) => {
            documento_cnpj_cpf(a, "CNPJ").map_err(|x| ErroSefaz::novo(x.mensagem, "CNPJ"))?
        }
    };
    let e_emitente = doc == c.emitente;
    Ok((tag, doc, e_emitente))
}

/// O `tpAutor` do evento: o unico do tipo, ou o escolhido, ou o que o `tpNF` da nota pede, ou 1 se o autor e' o
/// emitente e 2 se nao.
fn tp_autor(
    e: &EventoRtc<'_>,
    autores: &[&str],
    e_emitente: bool,
    nf: &str,
) -> Result<String, ErroSefaz> {
    match e.tp_autor.map(str::trim).filter(|s| !s.is_empty()) {
        None if autores.len() == 1 => Ok(autores[0].to_string()),
        None if !nf.is_empty() => Ok(autor_por_tpnf(e.tipo, nf).unwrap_or("1").to_string()),
        None => Ok(if e_emitente { "1" } else { "2" }.to_string()),
        Some(t) if autores.contains(&t) => Ok(t.to_string()),
        Some(_) => Err(ErroSefaz::novo(
            format!("tpAutor do evento {}: {}", e.tipo, autores.join(" ou ")),
            "tpAutor",
        )),
    }
}

fn c_orgao_autor(
    e: &EventoRtc<'_>,
    c: &crate::chave_dfe::Chave,
    e_emitente: bool,
) -> Result<u32, ErroSefaz> {
    match e.uf_autor.map(str::trim).filter(|s| !s.is_empty()) {
        None if e_emitente => Ok(c.cuf),
        None => Err(ErroSefaz::novo(
            "cOrgaoAutor: informe a UF do autor do evento",
            "cOrgaoAutor",
        )),
        Some(u) => {
            let sigla = uf_valida(u)
                .map_err(|_| ErroSefaz::novo("cOrgaoAutor: UF invalida", "cOrgaoAutor"))?;
            Ok(uf_codigo(sigla).unwrap_or(0))
        }
    }
}

fn detalhe_do_cancelamento(
    e: &EventoRtc<'_>,
    cab: &str,
    va: &str,
    lote2: bool,
) -> Result<String, ErroSefaz> {
    let ev = e.evento_cancelado.trim();
    let lista = if lote2 {
        CANCELAVEIS_LOTE2
    } else {
        CANCELAVEIS
    };
    if !lista.contains(&ev) {
        let mais = if lote2 {
            "; do 2o lote da NT 2026.011 em diante, so' os 13 da P23-10 e o 110300"
        } else {
            ""
        };
        return Err(ErroSefaz::novo(
            format!(
                "tpEventoAut: informe o evento a cancelar (um da lista do e110001; o proprio 110001 nao se cancela{mais})"
            ),
            "tpEventoAut",
        ));
    }
    let p = protocolo(e.protocolo_evento, "nProtEvento")?;
    Ok(format!(
        "{cab}<verAplic>{va}</verAplic><tpEventoAut>{ev}</tpEventoAut><nProtEvento>{p}</nProtEvento>"
    ))
}

/// 112150 pelo Decreto 12.955/2026, art. 11, par. 10 (redacao do Decreto 13.194/2026): I = a data prevista vai ate 90
/// dias da emissao; II = a prorrogacao sai "ate a data prevista antes da alteracao". So' confere o que foi informado.
fn prorrogacao(e: &EventoRtc<'_>, nova: NaiveDate) -> Result<(), ErroSefaz> {
    const FONTE: &str = "Decreto 12.955/2026, art. 11, par. 10";
    let f = |x: NaiveDate| x.format("%Y-%m-%d").to_string();
    if let Some(emi) = e.emissao_nota {
        let c = chave_valida(e.chave)?;
        let aamm = c.chave.get(2..6).unwrap_or("");
        if emi.format("%y%m").to_string() != aamm {
            return Err(ErroSefaz::novo(
                format!(
                    "emissao_nota {} fora do ano e mes da chave ({aamm})",
                    f(emi)
                ),
                "dPrevEntrega",
            ));
        }
        let teto = emi + chrono::Duration::days(90);
        if nova > teto {
            return Err(ErroSefaz::novo(
                format!(
                    "dPrevEntrega: {} passa de 90 dias da emissao (ate {}; {FONTE}, I)",
                    f(nova),
                    f(teto)
                ),
                "dPrevEntrega",
            ));
        }
    }
    if let Some(ant) = e.previsao_anterior {
        let c = chave_valida(e.chave)?;
        let hoje = dh(&e.quando, c.uf);
        let dia_evento = hoje.get(..10).unwrap_or("");
        if nova > ant && dia_evento > f(ant).as_str() {
            return Err(ErroSefaz::novo(
                format!(
                    "dPrevEntrega: prorrogacao em {dia_evento} depois da data prevista {} (so' ate ela; {FONTE}, II)",
                    f(ant)
                ),
                "dPrevEntrega",
            ));
        }
    }
    Ok(())
}

/// 112150 do 2o lote (`:673-680`): 2P23-10 ate 3 meses da emissao (rejeicao 1154) e 2P23-20 nao antes dela (1155). Sem
/// `emissao_nota` vale o ano e mes da chave: o 1o dia do mes e' o piso, o ultimo + 3 meses o teto.
fn previsao_lote2(
    aamm: &str,
    nova: NaiveDate,
    emissao: Option<NaiveDate>,
) -> Result<(), ErroSefaz> {
    let tres = chrono::Months::new(3);
    let (piso, teto) = match emissao {
        Some(emi) => (emi, emi.checked_add_months(tres).unwrap_or(emi)),
        None => {
            let ano = 2000
                + aamm
                    .get(..2)
                    .and_then(|x| x.parse::<i32>().ok())
                    .unwrap_or(0);
            let mes = aamm.get(2..).and_then(|x| x.parse().ok()).unwrap_or(1);
            let piso = NaiveDate::from_ymd_opt(ano, mes, 1).unwrap_or_default();
            let ultimo = piso
                .checked_add_months(chrono::Months::new(1))
                .unwrap_or(piso)
                - chrono::Duration::days(1);
            (piso, ultimo.checked_add_months(tres).unwrap_or(ultimo))
        }
    };
    let f = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    if nova < piso {
        return Err(ErroSefaz::novo(
            format!(
                "dPrevEntrega: {} antes da emissao ({}; NT 2026.011 2P23-20, rejeicao 1155)",
                f(nova),
                f(piso)
            ),
            "dPrevEntrega",
        ));
    }
    if nova > teto {
        return Err(ErroSefaz::novo(
            format!(
                "dPrevEntrega: {} passa de 3 meses da emissao (ate {}; NT 2026.011 2P23-10, rejeicao 1154)",
                f(nova),
                f(teto)
            ),
            "dPrevEntrega",
        ));
    }
    Ok(())
}

/// `idEvento` do estorno (P23): `ID` + tpEvento + chave + nSeqEvento (padrao `TidEvento`,
/// `PL_010i_v1.02/tiposBasico_v1.03.xsd:74-82`), com a chave da propria nota (P23-10, rejeicao 1350) e o tipo que o
/// estorno estorna (P23-20, rejeicao 1351).
fn id_evento(v: &str, chave: &str, tipo: &str) -> Result<String, ErroSefaz> {
    let s = v.trim();
    let b = s.as_bytes();
    let forma = b.len() == 54
        && s.starts_with("ID")
        && b[2..14].iter().all(u8::is_ascii_digit)
        && b[14..26]
            .iter()
            .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        && b[26..].iter().all(u8::is_ascii_digit);
    if !forma {
        return Err(ErroSefaz::novo(
            "idEvento: 'ID' + tpEvento + chave + nSeqEvento (54 caracteres)",
            "idEvento",
        ));
    }
    if &s[8..52] != chave {
        return Err(ErroSefaz::novo(
            "idEvento: a chave difere da chave da NF-e do evento (P23-10, rejeicao 1350)",
            "idEvento",
        ));
    }
    let alvo = ESTORNA
        .iter()
        .find(|(t, _)| *t == tipo)
        .map_or("", |(_, a)| *a);
    if &s[2..8] != alvo {
        return Err(ErroSefaz::novo(
            format!("idEvento: o evento {tipo} so' estorna o {alvo} (P23-20, rejeicao 1351)"),
            "idEvento",
        ));
    }
    if !(1..=99).contains(&s[52..].parse::<u32>().unwrap_or(0)) {
        return Err(ErroSefaz::novo(
            "idEvento: nSeqEvento de 01 a 99",
            "idEvento",
        ));
    }
    Ok(s.to_string())
}

/// `xDecPag` do 211110 do 2o lote (P33-10/-20, `:891-906`) pelo `indDecPag` dos `cCredPres` dos itens.
fn dec_pag(itens: &[ItemRtc], declaracao: bool, sem_acento: bool) -> Result<String, ErroSefaz> {
    let ind: std::collections::BTreeSet<Option<bool>> = itens
        .iter()
        .map(|it| {
            credpres::registro(it.c_cred_pres.as_deref().unwrap_or("")).and_then(|r| r.ind_dec_pag)
        })
        .collect();
    if ind.contains(&Some(true)) && ind.len() > 1 {
        return Err(ErroSefaz::novo(
            "xDecPag: cCredPres que exigem e que nao admitem a declaracao no mesmo evento: separe em dois eventos \
             (P33-10/-20)",
            "xDecPag",
        ));
    }
    let exige = ind.len() == 1 && ind.contains(&Some(true));
    if exige && !declaracao {
        return Err(ErroSefaz::novo(
            "xDecPag: o cCredPres exige a Declaracao de Pagamento ao Fornecedor (indDecPag 1): \
             declaracao_pagamento = true (P33-20, rejeicao 1325)",
            "xDecPag",
        ));
    }
    if declaracao && !exige {
        return Err(ErroSefaz::novo(
            "xDecPag: o cCredPres nao admite a Declaracao de Pagamento ao Fornecedor (indDecPag 0; P33-10, rejeicao \
             1324)",
            "xDecPag",
        ));
    }
    Ok(if declaracao {
        format!("<xDecPag>{}</xDecPag>", X_DEC_PAG[usize::from(sem_acento)])
    } else {
        String::new()
    })
}

/// `gPercParticipacao` do 211180 (P23-P28, `:1829-1834`, 1 a 6000): UM ente por ocorrencia, `nOcor` de 1 em diante;
/// sem repetir ente (P25-10/P26-10/P27-10, rejeicoes 1362-1364) e a soma igual a 100 (P28-10, rejeicao 1365).
fn participacoes(lista: &[Participacao]) -> Result<String, ErroSefaz> {
    if lista.is_empty() || lista.len() > 6000 {
        return Err(ErroSefaz::novo(
            "gPercParticipacao: de 1 a 6000 entes",
            "gPercParticipacao",
        ));
    }
    let mut vistos = std::collections::BTreeSet::new();
    let mut soma = Dec::ZERO;
    let mut out = String::new();
    for (i, p) in lista.iter().enumerate() {
        let i = i + 1;
        let uf = p.uf.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let mun = p
            .municipio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if usize::from(uf.is_some()) + usize::from(mun.is_some()) + usize::from(p.uniao) != 1 {
            return Err(ErroSefaz::novo(
                format!("gPercParticipacao {i}: informe UM ente (uf, municipio ou uniao)"),
                "gPercParticipacao",
            ));
        }
        let (tag, cod, rejeicao) = if let Some(u) = uf {
            let sigla = uf_valida(u).map_err(|_| {
                ErroSefaz::novo(format!("cUFEnteGov: UF invalida ({u})"), "cUFEnteGov")
            })?;
            (
                "cUFEnteGov",
                uf_codigo(sigla).unwrap_or(0).to_string(),
                "1362",
            )
        } else if let Some(m) = mun {
            let m = digitos(Some(&m.to_string()), "cMunEnteGov", 7)?;
            if uf_sigla(m[..2].parse().unwrap_or(0)).is_none() {
                return Err(ErroSefaz::novo(
                    format!("cMunEnteGov: {m} nao comeca pelo codigo IBGE de uma UF"),
                    "cMunEnteGov",
                ));
            }
            ("cMunEnteGov", m, "1363")
        } else {
            ("cUniao", "91".to_string(), "1364")
        };
        if !vistos.insert((tag, cod.clone())) {
            return Err(ErroSefaz::novo(
                format!("{tag} {cod} repetido (NT 2026.011, rejeicao {rejeicao})"),
                tag,
            ));
        }
        let pp = valor(p.percentual.as_ref(), "pParticipacao", 3, 2, Some(4))?;
        soma = soma.mais(dec_de(&pp));
        out.push_str(&format!(
            "<gPercParticipacao nOcor=\"{i}\"><{tag}>{cod}</{tag}><pParticipacao>{pp}</pParticipacao></gPercParticipacao>"
        ));
    }
    let cem = Dec::de_int(100);
    if soma.maior(cem) || cem.maior(soma) {
        return Err(ErroSefaz::novo(
            format!(
                "pParticipacao: a soma e' {}, tem de ser 100 (P28-10, rejeicao 1365)",
                soma.fixo(soma.casas())
            ),
            "pParticipacao",
        ));
    }
    Ok(out)
}

/// O que so' existe em alguns tipos ou datas: informado fora deles e' erro (costuma ser campo trocado).
fn conferir_parametros(e: &EventoRtc<'_>, lote2: bool) -> Result<(), ErroSefaz> {
    let tipo = e.tipo;
    let estorno = ESTORNA.iter().any(|(t, _)| *t == tipo);
    for (nome, informado, campo, vale) in [
        (
            "data_perda",
            e.data_perda.is_some(),
            "dPerda",
            lote2 && matches!(tipo, "112130" | "211124"),
        ),
        ("id_evento", !e.id_evento.is_empty(), "idEvento", estorno),
        (
            "participacoes",
            !e.participacoes.is_empty(),
            "gPercParticipacao",
            tipo == "211180",
        ),
        (
            "declaracao_pagamento",
            e.declaracao_pagamento,
            "xDecPag",
            lote2 && tipo == "211110",
        ),
    ] {
        if informado && !vale {
            return Err(ErroSefaz::novo(
                format!("{nome} ({campo}) nao existe no evento {tipo} nesta data"),
                campo,
            ));
        }
    }
    Ok(())
}

fn detalhe_do_evento(
    e: &EventoRtc<'_>,
    tipo: &TipoRtc,
    cab: &str,
    tp: &str,
    va: &str,
    dia: NaiveDate,
    lote2: bool,
) -> Result<String, ErroSefaz> {
    let mut d = format!("{cab}<tpAutor>{tp}</tpAutor><verAplic>{va}</verAplic>");
    match e.tipo {
        "112110" => d.push_str("<indQuitacao>1</indQuitacao>"),
        "112150" => {
            let Some(data) = e.data_entrega else {
                return Err(ErroSefaz::novo(
                    "dPrevEntrega: informe a data",
                    "dPrevEntrega",
                ));
            };
            if !(2000..=2099).contains(&data.year()) {
                return Err(ErroSefaz::novo(
                    "dPrevEntrega: ano de 2000 a 2099",
                    "dPrevEntrega",
                ));
            }
            prorrogacao(e, data)?;
            if lote2 {
                let c = chave_valida(e.chave)?;
                previsao_lote2(&c.aamm, data, e.emissao_nota)?;
            }
            d.push_str(&format!(
                "<dPrevEntrega>{}</dPrevEntrega>",
                data.format("%Y-%m-%d")
            ));
        }
        "211128" | "211134" | "212110" | "212120" => {
            let Some(a) = e.aceite else {
                return Err(ErroSefaz::novo(
                    "indAceitacao: informe aceite (true) ou nao aceite (false)",
                    "indAceitacao",
                ));
            };
            d.push_str(&format!("<indAceitacao>{}</indAceitacao>", u8::from(a)));
        }
        "211180" => d.push_str(&participacoes(&e.participacoes)?),
        _ => {
            if lote2 && matches!(e.tipo, "112130" | "211124") {
                // P22a dPerda (`:514`, `:1203`), antes dos itens
                let Some(dp) = e.data_perda else {
                    return Err(ErroSefaz::novo(
                        "dPerda: informe a data do perecimento, perda, roubo ou furto",
                        "dPerda",
                    ));
                };
                if !(2000..=2099).contains(&dp.year()) {
                    return Err(ErroSefaz::novo("dPerda: ano de 2000 a 2099", "dPerda"));
                }
                d.push_str(&format!("<dPerda>{}</dPerda>", dp.format("%Y-%m-%d")));
            }
            if matches!(e.tipo, "112124" | "211170") {
                // P23 indInternalizacao: so' 0 (`:431-432`, `:1753-1754`)
                d.push_str("<indInternalizacao>0</indInternalizacao>");
            }
            if ESTORNA.iter().any(|(t, _)| *t == e.tipo) {
                d.push_str(&format!(
                    "<idEvento>{}</idEvento>",
                    id_evento(e.id_evento, &chave_valida_qualquer(e.chave)?.chave, e.tipo)?
                ));
            }
            d.push_str(&itens(
                e.tipo,
                tipo.grupo.unwrap_or(""),
                tipo.quantidade,
                &e.itens,
                lote2,
            )?);
            if lote2 && matches!(e.tipo, "211140" | "211144") && dia.year() < 2029 {
                // P25-10 (rejeicao 1357): o IBS do combustivel e' zero ate 2028
                for it in &e.itens {
                    let v = valor(it.v_ibs.as_ref(), "vIBS", 13, 2, None)?;
                    if dec_de(&v).cmp_zero() == std::cmp::Ordering::Greater {
                        return Err(ErroSefaz::novo(
                            format!(
                                "nItem {}: vIBS maior que zero com o evento antes de 2029 (NT 2026.011 P25-10, \
                                 rejeicao 1357)",
                                it.item
                            ),
                            "vIBS",
                        ));
                    }
                }
            }
            if lote2 && e.tipo == "211110" {
                d.push_str(&dec_pag(&e.itens, e.declaracao_pagamento, e.sem_acento)?);
            }
        }
    }
    Ok(d)
}

/// Confere o `tpNF` informado: so' no 112110, 211110, 211114 e 211118 do 2o lote, e so' `0` ou `1`.
fn conferir_tp_nf(tipo: &str, nf: &str, lote2: bool) -> Result<(), ErroSefaz> {
    if nf.is_empty() {
        return Ok(());
    }
    if !(lote2 && autor_por_tpnf(tipo, "1").is_some()) {
        return Err(ErroSefaz::novo(
            "tpNF: so' confere o autor do 112110, 211110, 211114 e 211118, do 2o lote da NT 2026.011 em diante",
            "tpNF",
        ));
    }
    if nf != "0" && nf != "1" {
        return Err(ErroSefaz::novo("tpNF: 0 (entrada) ou 1 (saida)", "tpNF"));
    }
    Ok(())
}

/// Monta o evento de apuracao (sem assinatura).
///
/// # Errors
///
/// [`ErroSefaz`] com o campo e o defeito (e a rejeicao da NT quando ha uma: 574 quando o autor nao bate com o
/// emitente, 1347 quando o `tpAutor` nao bate com o `tpNF`, 1354 antes do ano do evento em producao...).
pub fn evento_rtc(e: &EventoRtc<'_>) -> Result<Montado, ErroSefaz> {
    let c = chave_valida_qualquer(e.chave)?;
    let Some(tipo) = tipo_rtc(e.tipo) else {
        return Err(ErroSefaz::novo(
            format!(
                "evento {} nao e' evento de apuracao do IBS/CBS da NT 2025.002",
                e.tipo
            ),
            "tpEvento",
        ));
    };
    let alvo = alvo_de(e.tipo, e.evento_cancelado);
    if !modelo_aceito(e.tipo, e.evento_cancelado).contains(&c.modelo.as_str()) {
        return Err(ErroSefaz::novo(
            format!(
                "a chave e' do modelo {}: o evento {alvo} e' so' da NF-e (modelo 55)",
                c.modelo
            ),
            "chNFe",
        ));
    }
    if !(1..=99).contains(&e.seq) {
        return Err(ErroSefaz::novo("nSeqEvento: de 1 a 99", "nSeqEvento"));
    }
    let cancelamento = e.tipo == CANCELAMENTO_DE_EVENTO;
    let dia = NaiveDate::parse_from_str(dh(&e.quando, c.uf).get(..10).unwrap_or(""), "%Y-%m-%d")
        .unwrap_or_else(|_| e.quando.date_naive());
    let amb = match e.ambiente {
        Ambiente::Producao => "producao",
        Ambiente::Homologacao => "homologacao",
    };
    if let Some((inicio, lote)) = antes_do_lote(alvo, dia, e.ambiente) {
        return Err(ErroSefaz::novo(
            format!(
                "evento {alvo} so' existe a partir de {} em {amb} (NT 2026.011 v1.00, {lote})",
                inicio.format("%d/%m/%Y")
            ),
            if cancelamento {
                "tpEventoAut"
            } else {
                "tpEvento"
            },
        ));
    }
    let lote2 = no_lote2(dia, e.ambiente);
    if c.modelo == "65" && !lote2 {
        return Err(ErroSefaz::novo(
            format!("evento {alvo} na NFC-e so' a partir do 2o lote da NT 2026.011 ({amb})"),
            "chNFe",
        ));
    }
    // 2o lote: o 112110 tambem do destinatario (nota de entrada); P01-01 (`:305-308`, `:1785-1788`, rejeicao 1354): em
    // producao o 112110 so' a partir de 2028 e o 211170 a partir de 2029
    let autores: &[&str] = if lote2 && e.tipo == "112110" {
        &["1", "2"]
    } else {
        tipo.autores
    };
    let ano_minimo = match e.tipo {
        "112110" => 2028,
        "211170" => 2029,
        _ => 0,
    };
    if lote2 && e.ambiente == Ambiente::Producao && dia.year() < ano_minimo {
        return Err(ErroSefaz::novo(
            format!(
                "evento {} so' em producao a partir de {ano_minimo} (NT 2026.011 P01-01, rejeicao 1354)",
                e.tipo
            ),
            "tpEvento",
        ));
    }
    let nf = e.tp_nf.map_or("", str::trim);
    conferir_tp_nf(e.tipo, nf, lote2)?;
    let (autor_tag, autor_doc, e_emitente) = autor_do_evento(e, &c)?;
    if cancelamento && e.tp_autor.map(str::trim).is_some_and(|s| !s.is_empty()) {
        return Err(ErroSefaz::novo(
            "tpAutor nao existe no cancelamento de evento (110001)",
            "tpAutor",
        ));
    }
    let tp = if cancelamento {
        String::new()
    } else {
        tp_autor(e, autores, e_emitente, nf)?
    };
    if let Some(exigido) = autor_por_tpnf(e.tipo, nf) {
        if tp != exigido {
            let qual = if nf == "1" { "saida" } else { "entrada" };
            return Err(ErroSefaz::novo(
                format!(
                    "tpAutor {tp} incompativel com a nota de {qual} no evento {} (tpAutor {exigido}; rejeicao 1347)",
                    e.tipo
                ),
                "tpAutor",
            ));
        }
    }
    if tp == "1" && !e_emitente {
        return Err(ErroSefaz::novo(
            "autor do evento diverge do emitente da NF-e (rejeicao 574)",
            "CNPJ",
        ));
    }
    if (tp == "2" || tp == "8") && e_emitente && e.autor.is_none() {
        let quem = if tp == "2" {
            "destinatario"
        } else {
            "sucessora"
        };
        return Err(ErroSefaz::novo(
            format!("evento {}: informe o CNPJ ou CPF do autor ({quem})", e.tipo),
            "CNPJ",
        ));
    }
    let orgao_autor = c_orgao_autor(e, &c, e_emitente)?;
    let va = texto_curto(e.ver_aplic, "verAplic", 20)?;
    conferir_parametros(e, lote2)?;
    let cab = format!(
        "<descEvento>{}</descEvento><cOrgaoAutor>{orgao_autor}</cOrgaoAutor>",
        descricao_no_dia(tipo, dia, e.ambiente)
    );
    let det = if cancelamento {
        detalhe_do_cancelamento(e, &cab, &va, lote2)?
    } else {
        detalhe_do_evento(e, tipo, &cab, &tp, &va, dia, lote2)?
    };
    Ok(montar(
        &Cabecalho {
            c_orgao: if autorizador_rtc(e.tipo, e.evento_cancelado) == "AN" {
                super::epec::ORGAO_AMBIENTE_NACIONAL
            } else {
                c.cuf
            },
            ambiente: e.ambiente,
            autor_tag,
            autor: &autor_doc,
            chave: &c.chave,
            tp_evento: e.tipo,
            seq: e.seq,
            uf_fuso: c.uf,
            quando: &e.quando,
        },
        &det,
    ))
}
