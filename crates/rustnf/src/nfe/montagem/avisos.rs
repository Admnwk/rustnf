// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Canal de avisos da montagem: o que a nota tem de estranho sem ser recusado. Aviso nunca impede a montagem (a recusa
//! continua sendo [`super::ErroMontagem`]) e nao muda o XML. Os avisos:
//!
//! * **PIS/COFINS por regime** (`regime_pis_cofins` do pedido, que nao vai ao XML): o CST ou a aliquota do item nao
//!   combina com o regime informado. Fontes: Lei 10.637/2002, art. 2o (1,65%), art. 3o (credito) e art. 8o (quem fica
//!   no cumulativo); Lei 10.833/2003, art. 2o (7,6%), art. 3o e art. 10; Lei 9.715/1998, art. 8o, I (0,65%); Lei
//!   9.718/1998, art. 8o (3%); tabela de CST do PIS e da COFINS no MOC 7.00, Anexo I, grupos Q e S. Monofasico,
//!   aliquota zero, substituicao, suspensao, isencao e sem incidencia (CST 02 a 09, 49, 70 a 75, 98 e 99) nao geram aviso.
//! * **CFOP fora da Tabela de CFOP** (MOC 7.00, I08-04, rejeicao 770 "CFOP Inexistente", com a observacao "implementacao
//!   a criterio da UF"): o CFOP nao esta na tabela, nao vale na NF-e (`indNFe` 0) ou esta fora da vigencia na data de
//!   emissao. A montagem nao recusa o que a UF pode aceitar.
//! * **CFOP de combustivel sem o grupo `comb`** (LA01-20, rejeicao 660, facultativa): CFOP com `indComb` 1 ou 2 e o item
//!   sem o grupo de combustivel.
//! * **NCM fora da tabela da NCM** (rejeicao 778, "NCM inexistente"): o NCM de 8 digitos nao esta na tabela embutida
//!   ([`crate::ncm`]) ou esta fora da vigencia na data de emissao. A tabela embutida envelhece (a Gecex a muda algumas
//!   vezes por ano): um NCM criado depois dela seria aceito pela SEFAZ, e por isso a montagem avisa e nao recusa.
//! * **Credito presumido sem a declaracao de pagamento ao fornecedor** (`xDecPag`, UB122a-20 da NT 2025.002 v1.60, rejeicao
//!   1325): o cCredPres a exige e a regra so' entra na 3a onda; entre o PL_010i e ela a nota passa, e o aviso sai.
//! * **Produto sujeito ao Imposto Seletivo sem o grupo `IS`** (UB01-30 da NT 2026.013, rejeicao 1013, so' na NF-e
//!   55): o NCM esta na tabela NCMIS e o item vai sem o grupo, com a cobranca ja' iniciada ou com a regra ja' em vigor. A
//!   conferencia ([`super::conferir`]) recusa a nota desde a data da regra; a montagem sozinha so' avisa. Quem revende o bem
//!   ja' tributado tambem informa o grupo, com o cClassTribIS 410003.
//! * **Regime normal sem o grupo do IBS/CBS** (UB12-10 da NT 2025.002 v1.62, rejeicao 1115, CRT 3): a homologacao recusa
//!   desde 01/07/2026 (a data pode variar por UF); em producao a regra nao tem data, e o cronograma da NT diz que o
//!   preenchimento "permanece obrigatorio conforme a legislacao vigente". Por isso a montagem avisa e nao recusa.
//! * **Devolucao sem o fornecimento** (NT 2026.005, secao 2.4): o item repete o IBS/CBS da nota de origem, que depende do
//!   regime de quem a emitiu e da data dela; sem o campo a montagem usa os desta nota.
//! * **Imposto Seletivo antes da cobranca**: o `vIS` maior que zero numa nota anterior ao inicio da cobranca.

use chrono::Datelike;

use super::formato::{na_uf, Dec};
use super::modelo::{Nota, PisCofins};
use super::{uf_nota, vigencia};
use crate::reforma::calculo::AVISO_SEM_DEC_PAG;

/// Regime do PIS e da COFINS do emitente do regime normal (CRT 3): o XML nao o distingue, porque lucro real e lucro
/// presumido sao ambos CRT 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegimePisCofins {
    /// Cumulativo (lucro presumido ou arbitrado; Lei 10.637, art. 8o, II, e Lei 10.833, art. 10, II): PIS 0,65% e
    /// COFINS 3%, sem credito.
    Cumulativo,
    /// Nao cumulativo (lucro real): PIS 1,65% e COFINS 7,6%, com credito.
    NaoCumulativo,
}

impl RegimePisCofins {
    /// `cumulativo` ou `nao_cumulativo`.
    #[must_use]
    pub fn de_texto(t: &str) -> Option<Self> {
        match t.trim().to_lowercase().as_str() {
            "cumulativo" => Some(Self::Cumulativo),
            "nao_cumulativo" => Some(Self::NaoCumulativo),
            _ => None,
        }
    }

    /// (aliquota basica do PIS, da COFINS) em percentual.
    fn basicas(self) -> (&'static str, &'static str) {
        match self {
            Self::Cumulativo => ("0.65", "3"),
            Self::NaoCumulativo => ("1.65", "7.6"),
        }
    }
}

/// Que aviso e'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TipoAviso {
    /// O CST ou a aliquota do PIS ou da COFINS nao combina com o `regime_pis_cofins`.
    PisCofinsRegime,
    /// O CFOP nao esta na Tabela de CFOP, nao vale na NF-e ou esta fora da vigencia (I08-04, 770, a criterio da UF).
    CfopForaDaTabela,
    /// CFOP de combustivel (`indComb` 1 ou 2) sem o grupo `comb` no item (LA01-20, 660, facultativa).
    CfopCombustivelSemGrupo,
    /// O NCM de 8 digitos nao esta na tabela da NCM embutida ou esta fora da vigencia na data de emissao (778).
    NcmForaDaTabela,
    /// Credito presumido sem o `xDecPag` que o cCredPres exige, antes da 3a onda da NT 2025.002 v1.60 (1325).
    CreditoSemDeclaracao,
    /// O NCM do item e' sujeito ao Imposto Seletivo e o item vai sem o grupo `IS` (UB01-30, 1013).
    SemImpostoSeletivo,
    /// O item leva `vIS` numa nota anterior ao inicio da cobranca do Imposto Seletivo.
    SeletivoAntesDaCobranca,
    /// Emitente do regime normal (CRT 3) com item sem o grupo do IBS/CBS (UB12-10, 1115).
    SemIbsCbs,
    /// Devolucao ou retorno sem dizer o regime e a data da nota de fornecimento (NT 2026.005, secao 2.4).
    DevolucaoSemFornecimento,
    /// Nao e' da montagem, e' de quem emite: a nota saiu autorizada, mas a mesma venda ja esta num EPEC (cancelar esta).
    VendaJaEmEpec,
}

impl TipoAviso {
    /// Codigo estavel do aviso, para quem filtra por ele.
    #[must_use]
    pub fn codigo(self) -> &'static str {
        match self {
            Self::PisCofinsRegime => "pis_cofins_regime",
            Self::CfopForaDaTabela => "cfop_fora_da_tabela",
            Self::CfopCombustivelSemGrupo => "cfop_combustivel_sem_grupo",
            Self::NcmForaDaTabela => "ncm_fora_da_tabela",
            Self::CreditoSemDeclaracao => "credito_sem_declaracao",
            Self::SemImpostoSeletivo => "sem_imposto_seletivo",
            Self::SeletivoAntesDaCobranca => "seletivo_antes_da_cobranca",
            Self::SemIbsCbs => "sem_ibscbs",
            Self::DevolucaoSemFornecimento => "devolucao_sem_fornecimento",
            Self::VendaJaEmEpec => "venda_ja_em_epec",
        }
    }
}

/// Um aviso da montagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    /// Que aviso e'.
    pub tipo: TipoAviso,
    /// O item (a partir de 1), ou `None` quando e' da nota.
    pub item: Option<usize>,
    /// O texto, para quem emite.
    pub mensagem: String,
}

fn aviso(tipo: TipoAviso, item: Option<usize>, mensagem: String) -> Aviso {
    Aviso {
        tipo,
        item,
        mensagem,
    }
}

/// Os avisos da nota, em ordem de item. Nao confere o que a montagem recusa: uma nota recusada nao tem aviso.
#[must_use]
pub fn avisos(n: &Nota) -> Vec<Aviso> {
    let mut v = Vec::new();
    pis_cofins(n, &mut v);
    cfop(n, &mut v);
    ncm(n, &mut v);
    credito_sem_declaracao(n, &mut v);
    imposto_seletivo(n, &mut v);
    sem_ibscbs(n, &mut v);
    devolucao_sem_fornecimento(n, &mut v);
    v
}

/// O item que espelha a nota de fornecimento sem dizer o regime dela, quando ele pode ser outro: na devolucao de compra, o
/// do fornecedor (a comprada no exterior nao tem nota dele); no que volta de venda propria, o da empresa no ano da venda, e o do
/// Simples de antes da tabela da NT 2026.005, em que a nota levava o `gIBSCBS`.
fn devolucao_sem_fornecimento(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    if !super::partes::tabela_sn_vigente(&n.emissao, &uf, n.tp_amb)
        // CALADO-OK: o tipo de credito ou debito invalido tem recusa propria na montagem
        || !super::partes::espelha_o_fornecimento(n).unwrap_or(false)
    {
        return;
    }
    let meses = |it: &super::modelo::Item| {
        super::seletivo::meses_referenciados(n, it, "")
            // CALADO-OK: a referencia que nao se le tem recusa propria na montagem
            .unwrap_or_default()
    };
    // o item sem o grupo tambem conta se a nota de origem ja' o levava
    let com_grupo = |it: &super::modelo::Item| {
        it.ibscbs.is_some()
            || meses(it)
                .iter()
                .any(|m| m.as_str() >= PRIMEIRO_MES_COM_GRUPO)
    };
    let sem = || (n.itens.iter()).filter(|it| it.fornecimento.is_none() && com_grupo(it));
    let compra = n.fin_nfe == 4 && n.tp_nf == 1;
    let texto = if compra {
        if n.id_dest == 3 || sem().next().is_none() {
            return;
        }
        "devolucao de compra sem o regime do fornecedor: o IBS/CBS do item repete o da nota de compra, mesmo que quem devolve \
         seja do Simples ou MEI (NT 2026.005, secao 2.4), e sem `itens[].fornecimento` (crt, tp_regime_ibscbs e emissao dela) vale o regime de quem devolve. Se o \
         fornecedor e' de outro regime, informe o campo"
    } else {
        // no mes em que a tabela entrou a chave nao diz o dia
        let entrada = vigencia("pl_010h", n.tp_amb).format("%Y-%m").to_string();
        let simples = matches!(n.emit.crt, 1 | 2);
        // o regime muda na virada do ano; a opcao do Simples pelo regime regular, a cada semestre (LC 123/2006, art. 13, par. 11)
        let agora = na_uf(&n.emissao, &uf).date_naive();
        let periodo = agora.format(if simples && agora.month() > 6 {
            "%Y-07"
        } else {
            "%Y-01"
        });
        let periodo = periodo.to_string();
        let pode_ser_outro = |it: &super::modelo::Item| {
            (meses(it).iter()).any(|m| {
                *m < periodo || (simples && n.emit.tp_regime_ibscbs.is_none() && *m <= entrada)
            })
        };
        if !sem().any(pode_ser_outro) {
            return;
        }
        "a venda que volta e' de um ano anterior (no Simples, de outro semestre), ou de antes da tabela do Simples (14/12/2026 em producao, 26/10/2026 em \
         homologacao): o IBS/CBS do item repete o da nota dela (NT 2026.005, secao 2.4). Se o regime da empresa era outro, ou \
         se a nota do Simples levou o gIBSCBS, informe `itens[].fornecimento` com o crt, o tp_regime_ibscbs e a emissao dela"
    };
    v.push(aviso(
        TipoAviso::DevolucaoSemFornecimento,
        None,
        texto.into(),
    ));
}

/// Mes (AAAA-MM) da primeira nota cuja devolucao ou complemento ja' leva o grupo (UB12-10, excecao 1).
const PRIMEIRO_MES_COM_GRUPO: &str = "2027-01";

/// Quem nao destaca o IBS e a CBS (Simples ou MEI) repete na devolucao o grupo da nota de compra do regime normal, que o leva
/// desde 01/01/2027 (NT 2026.005, secao 2.4; UB12-10 da NT 2025.002, excecao 1).
fn compra_do_regime_normal_sem_ibscbs(n: &Nota, v: &mut Vec<Aviso>) {
    if n.emit.crt == 3 || n.emit.tp_regime_ibscbs == Some(1) {
        return;
    }
    let falta = |it: &super::modelo::Item| {
        it.ibscbs.is_none()
            && it.combustivel.is_none()
            && it.fornecimento.is_some_and(|f| {
                (f.crt == 3 || f.tp_regime_ibscbs == Some(1))
                    && f.emissao.format("%Y-%m").to_string().as_str() >= PRIMEIRO_MES_COM_GRUPO
            })
    };
    for k in (n.itens.iter().enumerate()).filter_map(|(i, it)| falta(it).then_some(i + 1)) {
        v.push(aviso(
            TipoAviso::SemIbsCbs,
            Some(k),
            format!(
                "item {k}: devolucao sem o IBS e a CBS (`ibscbs`), que a nota de compra leva: o item repete o dela, mesmo que \
                 quem devolve seja do Simples ou MEI (NT 2026.005, secao 2.4)"
            ),
        ));
    }
}

/// O aviso e' um so', da nota: quem nao manda o grupo nao o manda em item nenhum, e um aviso por item repetiria a frase.
fn sem_ibscbs(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    let producao = n.tp_amb == 1;
    let desde = chrono::NaiveDate::from_ymd_opt(2026, if producao { 1 } else { 7 }, 1);
    let simples_no_regular = n.emit.tp_regime_ibscbs == Some(1);
    compra_do_regime_normal_sem_ibscbs(n, v);
    if !(n.emit.crt == 3 || simples_no_regular)
        || desde.is_none_or(|d| na_uf(&n.emissao, &uf).date_naive() < d)
    {
        return;
    }
    let tabela = vigencia("pl_010h", n.tp_amb);
    let dispensado = |it: &super::modelo::Item| {
        // o MEI nao informa o grupo, e a devolucao da compra dele repete isso (NT 2026.005, secoes 2.3 e 2.4)
        (it.fornecimento)
            .is_some_and(|f| f.crt == 4 && f.emissao >= tabela)
            ||
        // excecao 2: so' o combustivel da tabela monofasica, que e' publicada a parte; na duvida, nada se diz
        it.combustivel.is_some()
            || (matches!(n.fin_nfe, 2 | 4)
                && super::seletivo::meses_referenciados(n, it, "")
                    // CALADO-OK: a referencia que nao se le tem recusa propria na montagem
                    .unwrap_or_default()
                    .iter()
                    .any(|m| m.as_str() < PRIMEIRO_MES_COM_GRUPO))
    };
    let itens: Vec<usize> = (n.itens.iter().enumerate())
        .filter(|(_, it)| it.ibscbs.is_none() && !dispensado(it))
        .map(|(i, _)| i + 1)
        .collect();
    let quais = match itens.as_slice() {
        [] => return,
        [k] => format!("o item {k} vai"),
        [primeiro, .., ultimo] if itens.len() == n.itens.len() => {
            format!("os itens {primeiro} a {ultimo} vao")
        }
        varios => {
            let mostra: Vec<String> = varios.iter().take(10).map(ToString::to_string).collect();
            let mais = match varios.len() - mostra.len() {
                0 => String::new(),
                m => format!(" e mais {m}"),
            };
            format!("os itens {}{mais} vao", mostra.join(", "))
        }
    };
    if simples_no_regular {
        v.push(aviso(
            TipoAviso::SemIbsCbs,
            None,
            format!(
                "{quais} sem o IBS e a CBS (`ibscbs`), que a empresa do Simples no regime regular dos dois (tpRegimeIBSCBS 1) \
                 destaca na nota (LC 214/2025, art. 41, par. 3o)"
            ),
        ));
        return;
    }
    let o_que = if producao {
        "a SEFAZ ainda nao recusa em producao, mas o preenchimento e' obrigatorio pela legislacao desde 01/01/2026 (NT \
         2025.002 v1.62, UB12-10)"
    } else {
        "a SEFAZ recusa em homologacao desde 01/07/2026 (rejeicao 1115, Grupo IBSCBS nao informado; NT 2025.002 v1.62, \
         UB12-10)"
    };
    v.push(aviso(
        TipoAviso::SemIbsCbs,
        None,
        format!(
            "{quais} sem o IBS e a CBS (`ibscbs`), que o regime normal (CRT 3) informa: {o_que}"
        ),
    ));
}

/// O Imposto Seletivo se cobra desde o inicio da cobranca do IBS e da CBS da nota: antes dele o `vIS` do grupo nao soma no
/// total. O produto sujeito leva o grupo desde esse inicio, ou desde a data da UB01-30 no ambiente, o que vier primeiro.
fn imposto_seletivo(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    let dia = na_uf(&n.emissao, &uf).date_naive();
    let exigencia = super::seletivo::inicio_da_exigencia(n);
    if dia >= n.inicio_cobranca || dia >= exigencia {
        let quando = exigencia.format("%d/%m/%Y");
        for k in super::seletivo::itens_sem_o_grupo(n) {
            let ncm = n.itens[k - 1].ncm.trim();
            v.push(aviso(
                TipoAviso::SemImpostoSeletivo,
                Some(k),
                format!(
                    "item {k}: o NCM {ncm} e' sujeito ao Imposto Seletivo e o item vai sem o grupo IS (rejeicao 1013, \
                     desde {quando}); quem revende o produto ja' tributado informa o CSTIS 410 com o cClassTribIS \
                     410003, e o produtor rural e' dispensado"
                ),
            ));
        }
    }
    if dia >= n.inicio_cobranca {
        return;
    }
    for (i, it) in n.itens.iter().enumerate() {
        let k = i + 1;
        if it.seletivo.as_ref().is_some_and(|s| s.v_is > 0) {
            v.push(aviso(
                TipoAviso::SeletivoAntesDaCobranca,
                Some(k),
                format!(
                    "item {k}: o item leva Imposto Seletivo e a cobranca dele so' comeca em {}: ate la' o vIS nao soma no \
                     total da nota",
                    n.inicio_cobranca.format("%d/%m/%Y")
                ),
            ));
        }
    }
}

fn credito_sem_declaracao(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    let dia = na_uf(&n.emissao, &uf).date_naive();
    if dia < vigencia("pl_010i", n.tp_amb) || dia >= vigencia("nt2025_002.v1_60_onda3", n.tp_amb) {
        return; // antes a tag nao existe; depois a montagem recusa
    }
    for (i, it) in n.itens.iter().enumerate() {
        let Some(ib) = it.ibscbs.as_ref().filter(|b| b.falta_dec_pag) else {
            continue;
        };
        let ccp = ib
            .tags()
            .into_iter()
            .find(|(c, _)| c.ends_with("/gCredPresOper/cCredPres"))
            .map_or_else(String::new, |(_, t)| t);
        let k = i + 1;
        v.push(aviso(
            TipoAviso::CreditoSemDeclaracao,
            Some(k),
            format!("item {k}: {}", AVISO_SEM_DEC_PAG.replace("{ccp}", &ccp)),
        ));
    }
}

fn ncm(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    let dia = na_uf(&n.emissao, &uf).date_naive();
    let tabela = crate::ncm::tabela();
    let quando = tabela
        .vigente_em()
        .map_or_else(String::new, |d| format!(" de {}", d.format("%d/%m/%Y")));
    for (i, it) in n.itens.iter().enumerate() {
        let k = i + 1;
        let c: String = it.ncm.chars().filter(char::is_ascii_digit).collect();
        if c.len() != 8 {
            continue;
        }
        match tabela.validar(&c, dia).situacao {
            crate::ncm::Situacao::Inexistente => v.push(aviso(
                TipoAviso::NcmForaDaTabela,
                Some(k),
                format!("item {k}: o NCM {} nao esta na tabela da NCM{quando} (rejeicao 778, NCM inexistente); se o codigo for mais novo que a tabela, confira no Portal Unico Siscomex", crate::ncm::formatar(&c)),
            )),
            crate::ncm::Situacao::ForaDeVigencia => v.push(aviso(
                TipoAviso::NcmForaDaTabela,
                Some(k),
                format!("item {k}: o NCM {} nao esta vigente em {dia} na tabela da NCM (rejeicao 778, NCM inexistente)", crate::ncm::formatar(&c)),
            )),
            _ => {}
        }
    }
}

fn cfop(n: &Nota, v: &mut Vec<Aviso>) {
    let Ok(uf) = uf_nota(n) else { return };
    let dia = na_uf(&n.emissao, &uf).date_naive();
    for (i, it) in n.itens.iter().enumerate() {
        let k = i + 1;
        let c: String = it.cfop.chars().filter(char::is_ascii_digit).collect();
        let Some(r) = crate::cfop::info(&c) else {
            v.push(aviso(
                TipoAviso::CfopForaDaTabela,
                Some(k),
                format!("item {k}: o CFOP {c} nao esta na Tabela de CFOP do Portal da NF-e (I08-04, rejeicao 770, a criterio da UF)"),
            ));
            continue;
        };
        if n.modelo == 55 && r.ind_nfe == 0 {
            v.push(aviso(
                TipoAviso::CfopForaDaTabela,
                Some(k),
                format!("item {k}: o CFOP {c} nao pode ser usado na NF-e (Tabela de CFOP, indNFe 0; I08-04, rejeicao 770, a criterio da UF)"),
            ));
        } else if !crate::cfop::vigente(&c, dia) {
            v.push(aviso(
                TipoAviso::CfopForaDaTabela,
                Some(k),
                format!("item {k}: o CFOP {c} nao esta vigente em {dia} (I08-04, rejeicao 770, a criterio da UF)"),
            ));
        }
        if r.ind_comb != 0 && it.combustivel.is_none() {
            v.push(aviso(
                TipoAviso::CfopCombustivelSemGrupo,
                Some(k),
                format!("item {k}: o CFOP {c} e' de combustivel (Tabela de CFOP, indComb {}) e o item nao tem o grupo comb (LA01-20, rejeicao 660, facultativa)", r.ind_comb),
            ));
        }
    }
}

fn dec(s: &str) -> Dec {
    Dec::parse(s, "aliquota").unwrap_or(Dec::ZERO)
}

/// CST de credito (50 a 56) e de credito presumido (60 a 67).
fn cst_de_credito(cst: &str) -> bool {
    matches!(cst.parse::<u8>(), Ok(50..=56 | 60..=67))
}

fn pis_cofins(n: &Nota, v: &mut Vec<Aviso>) {
    let Some(regime) = n.regime_pis_cofins else {
        return;
    };
    // A LC 214/2025, art. 542, revoga a partir de 1o/1/2027 os artigos das leis acima que este aviso usa (incisos IX, X,
    // XVIII e XXI; efeito pelo art. 544, III, na redacao da LC 227/2026): o aviso so' vale para a emissao ate 2026.
    let Ok(uf) = uf_nota(n) else { return };
    if crate::reforma::calendario::ano_da_reforma_em(na_uf(&n.emissao, &uf).date_naive()) >= 2027 {
        return;
    }
    if n.emit.crt != 3 {
        v.push(aviso(
            TipoAviso::PisCofinsRegime,
            None,
            format!(
                "regime_pis_cofins informado para emitente do Simples Nacional (CRT {}): o PIS e a COFINS do \
                 optante vao no DAS (Lei 10.637/2002, art. 8o, III; Lei 10.833/2003, art. 10, III) e o campo so' \
                 vale para o CRT 3",
                n.emit.crt
            ),
        ));
        return;
    }
    for (i, it) in n.itens.iter().enumerate() {
        for (nome, pc) in [("PIS", &it.pis), ("COFINS", &it.cofins)] {
            if let Some(pc) = pc {
                if let Some(m) = conferir(regime, nome, pc) {
                    v.push(aviso(
                        TipoAviso::PisCofinsRegime,
                        Some(i + 1),
                        format!("item {}: {m}", i + 1),
                    ));
                }
            }
        }
    }
}

fn conferir(regime: RegimePisCofins, nome: &str, pc: &PisCofins) -> Option<String> {
    let cst = pc.cst.trim();
    if cst_de_credito(cst) && regime == RegimePisCofins::Cumulativo {
        return Some(format!(
            "{nome} com CST {cst} (credito) e regime cumulativo: o credito e' do regime nao cumulativo (Lei \
             10.637/2002, art. 3o; Lei 10.833/2003, art. 3o) e o cumulativo nao o admite (Lei 10.637, art. 8o, II; \
             Lei 10.833, art. 10, II)"
        ));
    }
    if cst != "01" {
        return None;
    }
    let (pis, cofins) = regime.basicas();
    let basica = dec(if nome == "PIS" { pis } else { cofins });
    let informada = pc.aliquota.as_deref().map(dec)?;
    if informada.eh_zero() || informada.menos(basica).m == 0 {
        return None;
    }
    let (texto, lei) = match regime {
        RegimePisCofins::Cumulativo => (
            "cumulativo",
            "Lei 9.715/1998, art. 8o, I (PIS 0,65%) e Lei 9.718/1998, art. 8o (COFINS 3%)",
        ),
        RegimePisCofins::NaoCumulativo => (
            "nao cumulativo",
            "Lei 10.637/2002, art. 2o (PIS 1,65%) e Lei 10.833/2003, art. 2o (COFINS 7,6%)",
        ),
    };
    let ressalva = if regime == RegimePisCofins::NaoCumulativo {
        "; vale se a receita e' das que o art. 8o da Lei 10.637 e o art. 10 da Lei 10.833 mantem no cumulativo"
    } else {
        ""
    };
    Some(format!(
        "{nome} com CST 01 e aliquota {} no regime {texto}: a aliquota basica e' {} ({lei}){ressalva}",
        informada.fixo(informada.casas().max(2)),
        basica.fixo(basica.casas().max(2)),
    ))
}
