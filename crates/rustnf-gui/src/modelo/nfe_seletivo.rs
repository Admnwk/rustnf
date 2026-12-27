// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O Imposto Seletivo do produto na janela (NT 2026.013 e IT 2026.004): quando perguntar, o que perguntar para cada
//! situacao, a conta e o grupo `seletivo` do pedido. As tabelas e a conta sao da biblioteca
//! ([`rustnf::reforma::seletivo`]); a situacao e' sempre a pessoa que escolhe. Sem janela.

use chrono::NaiveDate;
use rustnf::reforma::calendario::inicio_cobranca;
use rustnf::reforma::seletivo::{
    self, cst, regra_da_base, ClassIS, CstIS, EntradaIS, ItemIS, ProdutoIS,
};
use rustnf::reforma::ErroReforma;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::mascara::{
    centavos_para_dinheiro, dinheiro_para_centavos, quantidade_com_milhar, so_digitos,
};
use super::nfe_fiscal::Icms;
use super::nfe_nova::{
    centesimos_de_percentual, decimal, imposto_centavos, ContextoNfe, ItemNfe, PassoNfe,
    PendenciaNfe,
};

/// Quem compra pronto e revende: o imposto ja' foi pago por quem fabricou ou importou.
pub const JA_TRIBUTADO: &str = "410003";
/// Quem fabrica ou importa: a primeira venda paga o imposto.
pub const PRIMEIRA_VENDA: &str = "000001";

/// O documento da nota na tabela: a NF-e ou a NFC-e.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Documento {
    /// NF-e (55).
    Nfe,
    /// NFC-e (65).
    Nfce,
}

impl Documento {
    fn codigo(self) -> &'static str {
        match self {
            Self::Nfe => "nfe",
            Self::Nfce => "nfce",
        }
    }
}

/// O que a pessoa respondeu do Imposto Seletivo do produto, como digitado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SeletivoDoItem {
    /// A situacao (`cClassTribIS`); vazia = nao respondeu.
    pub classe: String,
    /// A situacao que valeria sem a suspensao (`cClassTribRegIS`).
    pub classe_regular: String,
    /// Teor alcoolico, em percentual.
    pub teor: String,
    /// A base, em dinheiro; vazia = a que o programa calcula, onde ele sabe calcular.
    pub base: String,
    /// Quantidade na unidade da tabela (a vintena de cigarros).
    pub quantidade: String,
    /// Aliquota, so' onde a tabela oficial nao a traz (veiculos).
    pub aliquota: String,
    /// Litros de alcool vendidos no ano anterior (pequeno produtor).
    pub litros: String,
}

impl SeletivoDoItem {
    /// Nada foi respondido.
    #[must_use]
    pub fn vazio(&self) -> bool {
        *self == Self::default()
    }

    /// O que o cadastro guarda: a base e a quantidade sao de cada venda.
    #[must_use]
    pub fn do_cadastro(&self) -> Self {
        Self {
            base: String::new(),
            quantidade: String::new(),
            ..self.clone()
        }
    }
}

fn texto(dia: NaiveDate) -> String {
    dia.format("%Y-%m-%d").to_string()
}

fn ncm(i: &ItemNfe) -> Option<String> {
    Some(so_digitos(&i.ncm, 8)).filter(|n| n.len() == 8)
}

fn excecao(i: &ItemNfe) -> Option<&str> {
    Some(i.extipi.trim()).filter(|e| !e.is_empty())
}

/// As linhas da tabela oficial para o NCM do produto no dia: uma, ou uma por excecao da TIPI.
fn linhas(i: &ItemNfe, dia: NaiveDate) -> Vec<&'static ProdutoIS> {
    // CALADO-OK: o NCM tem 8 digitos e o dia vem do calendario; sem linha, o produto nao esta' na lista e nada se pergunta
    ncm(i)
        .and_then(|n| seletivo::produtos(&n, &texto(dia), None).ok())
        // CALADO-OK: sem linha na tabela, nada se pergunta
        .unwrap_or_default()
}

/// O produto esta' na lista do Imposto Seletivo no dia?
#[must_use]
pub fn sujeito(i: &ItemNfe, dia: NaiveDate) -> bool {
    !linhas(i, dia).is_empty()
}

/// O primeiro dia das tabelas oficiais.
#[must_use]
pub fn inicio_da_tabela() -> Option<NaiveDate> {
    seletivo::csts()
        .iter()
        .filter_map(|c| NaiveDate::parse_from_str(&c.ini_vig, "%Y-%m-%d").ok())
        .min()
}

/// O dia em que o cadastro consulta a tabela: hoje, ou o primeiro dia dela, para quem prepara os produtos antes.
#[must_use]
pub fn dia_do_cadastro(hoje: NaiveDate) -> NaiveDate {
    inicio_da_tabela().map_or(hoje, |i| i.max(hoje))
}

/// O mesmo destaque escrito de dois jeitos (`1` e `001`).
fn mesma_excecao(a: &str, b: &str) -> bool {
    let n = |t: &str| t.trim().trim_start_matches('0').to_string();
    n(a) == n(b)
}

/// As excecoes da TIPI que a tabela distingue para este NCM: (codigo, texto). Vazia quando nao ha' o que escolher.
#[must_use]
pub fn excecoes(i: &ItemNfe, dia: NaiveDate) -> Vec<(String, String)> {
    let l = linhas(i, dia);
    if excecao(i).is_none() && l.iter().all(|p| p.extipi.is_none()) {
        return Vec::new();
    }
    l.iter()
        .map(|p| match &p.extipi {
            Some(e) => (e.clone(), format!("Ex {e}: {}", p.descricao)),
            None => (String::new(), "Sem exceção".to_string()),
        })
        .collect()
}

/// As situacoes que a tabela oficial admite para o produto na NF-e do dia: (codigo, nome).
#[must_use]
pub fn situacoes(i: &ItemNfe, dia: NaiveDate) -> Vec<(String, String)> {
    let Some(n) = ncm(i) else { return Vec::new() };
    // CALADO-OK: como em `linhas`: sem linha da tabela nao ha' o que oferecer
    seletivo::classificacoes(Some("nfe"), Some(&texto(dia)), Some(&n))
        // CALADO-OK: sem linha na tabela, a tela nao tem o que oferecer
        .unwrap_or_default()
        .into_iter()
        .map(|k| (k.codigo.clone(), k.nome.clone()))
        .collect()
}

/// As situacoes que servem de "como seria sem a suspensao": as que nao sao, elas mesmas, suspensao.
#[must_use]
pub fn situacoes_regulares(i: &ItemNfe, dia: NaiveDate) -> Vec<(String, String)> {
    situacoes(i, dia)
        .into_iter()
        .filter(|(c, _)| classe(c).is_some_and(|k| !k.ind_gTribRegular))
        .collect()
}

/// Uma resposta que a pessoa clicou; clicar de novo na mesma a desfaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Escolha {
    /// A situacao.
    Situacao(String),
    /// A situacao que valeria sem a suspensao.
    Regular(String),
    /// A excecao da TIPI (vazia = sem excecao).
    Excecao(String),
}

impl Escolha {
    /// A resposta que o produto tem hoje?
    #[must_use]
    pub fn marcada(&self, i: &ItemNfe) -> bool {
        match self {
            Self::Situacao(c) => *c == i.seletivo.classe,
            Self::Regular(c) => *c == i.seletivo.classe_regular,
            Self::Excecao(e) => mesma_excecao(e, &i.extipi),
        }
    }

    /// Poe a resposta no produto (ou a tira, se ja' era ela).
    pub fn aplicar(self, i: &mut ItemNfe) {
        let marcada = self.marcada(i);
        let novo = |c: String| if marcada { String::new() } else { c };
        match self {
            Self::Situacao(c) => i.seletivo.classe = novo(c),
            Self::Regular(c) => i.seletivo.classe_regular = novo(c),
            Self::Excecao(e) => i.extipi = e,
        }
    }
}

fn classe(codigo: &str) -> Option<&'static ClassIS> {
    let c = codigo.trim();
    (!c.is_empty())
        .then(|| seletivo::classificacao(c).ok())
        .flatten()
}

fn tabela_do_cst(k: &ClassIS) -> Option<&'static CstIS> {
    cst(&k.cst).ok()
}

/// O nome da situacao escolhida.
#[must_use]
pub fn nome_da_situacao(codigo: &str) -> Option<&'static str> {
    classe(codigo).map(|k| k.nome.as_str())
}

/// O que a situacao escolhida pede alem dela.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Perguntas {
    /// O teor alcoolico.
    pub teor: bool,
    /// A base: a regra oficial, em palavras, e se o programa sabe calcula-la.
    pub base: Option<(&'static str, bool)>,
    /// A quantidade, com a unidade da tabela.
    pub quantidade: Option<String>,
    /// A aliquota.
    pub aliquota: bool,
    /// Os litros de alcool do ano anterior.
    pub litros: bool,
    /// A situacao que valeria sem a suspensao.
    pub regular: bool,
}

/// A regra da base (IT 2026.004, secao 5) em palavras, e se o programa a calcula: so' o valor da venda.
fn regra_em_palavras(regras: &[&str]) -> (&'static str, bool) {
    match regras {
        ["VALOR-OPERACAO"] => (
            "Vazio = o valor da venda, menos o desconto e o ICMS destacado (LC 214, arts. 415 a 417).",
            true,
        ),
        ["VALOR-ARREMATE"] => ("O valor do arremate no leilão.", false),
        ["VALOR-CONTABIL"] => (
            "O valor contábil com que o bem entrou no ativo da empresa.",
            false,
        ),
        ["VR-VAREJO-15"] => (
            "15% do preço tabelado de venda no varejo, da quantidade vendida (Lei 15.588, art. 22).",
            false,
        ),
        ["VR-VALOR-LIQUIDO"] => (
            "O valor líquido da primeira venda, sem o ICMS, a CBS e o IBS (Lei 15.588, art. 22).",
            false,
        ),
        _ => (
            "O valor de referência que a empresa declara (LC 214, art. 414). Pergunte ao seu contador.",
            false,
        ),
    }
}

/// O que perguntar para a situacao escolhida; nada enquanto falta a situacao ou a excecao da TIPI.
#[must_use]
pub fn perguntas(i: &ItemNfe, dia: NaiveDate) -> Perguntas {
    let vazio = Perguntas::default();
    let s = &i.seletivo;
    let (Some(k), Some(n)) = (classe(&s.classe), ncm(i)) else {
        return vazio;
    };
    let regular = k.ind_gTribRegular;
    if !tabela_do_cst(k).is_some_and(|c| c.ind_gIS) {
        return vazio;
    }
    let Ok(p) = seletivo::produto(&n, excecao(i), &texto(dia), None) else {
        // CALADO-OK: falta a excecao da TIPI, que a tela pergunta antes e a pendencia cobra
        return vazio;
    };
    let r = classe(&s.classe_regular).filter(|_| regular);
    let paga = |k: &ClassIS| k.tipo_aliquota != "sem";
    Perguntas {
        teor: p.ind_gInfAlcool,
        base: Some(regra_em_palavras(&regra_da_base(k, Some(p)))),
        // CALADO-OK: sem o nome da unidade na tabela, a tela pede a quantidade do mesmo jeito
        quantidade: p.ind_qTrib.then(|| p.u_trib.clone().unwrap_or_default()),
        aliquota: p.p_is.is_none() && (paga(k) || r.is_some_and(paga)),
        litros: k.red_faixa || r.is_some_and(|r| r.red_faixa),
        regular,
    }
}

/// A resposta sem o que sobrou de outra situacao (o teor de quem trocou para "revendo"): o cadastro e' tambem da linha de
/// comando, da API e do MCP, e a biblioteca recusa o campo que a situacao nao admite.
#[must_use]
pub fn so_o_que_vale(i: &ItemNfe, dia: NaiveDate) -> SeletivoDoItem {
    let mut s = i.seletivo.do_cadastro();
    let Some(k) = classe(&s.classe) else {
        return s;
    };
    let leva_conta = tabela_do_cst(k).is_some_and(|c| c.ind_gIS);
    let p = perguntas(i, dia);
    if leva_conta && p == Perguntas::default() {
        // falta a excecao da TIPI: ainda nao se sabe o que a situacao pede
        return s;
    }
    let fica = |vale: bool, t: &mut String| {
        if !vale {
            t.clear();
        }
    };
    fica(p.teor, &mut s.teor);
    fica(p.aliquota, &mut s.aliquota);
    fica(p.litros, &mut s.litros);
    fica(p.regular, &mut s.classe_regular);
    s
}

/// O ICMS que a nota destaca no item: fica fora da base ate' 2032 (LC 214, art. 417, par. 4o).
pub(super) fn icms_destacado(i: &ItemNfe, c: &ContextoNfe, venda: i64) -> i64 {
    if !destaca_icms(i, c) {
        return 0;
    }
    // CALADO-OK: a aliquota vazia ou ilegivel ja' e' pendencia do produto
    imposto_centavos(
        venda,
        // CALADO-OK: a pendencia do ICMS ja' pede a aliquota
        centesimos_de_percentual(&i.aliquota_icms).unwrap_or(0),
    )
}

fn destaca_icms(i: &ItemNfe, c: &ContextoNfe) -> bool {
    let manual = i.icms_codigo.as_ref().is_some_and(|x| !x.trim().is_empty());
    !c.sem_ie && !manual && i.icms_efetivo(c.crt) == Some(Icms::Tributado)
}

fn base_centavos(i: &ItemNfe, c: &ContextoNfe, automatica: bool) -> Option<i64> {
    let digitada = i.seletivo.base.trim();
    if !digitada.is_empty() {
        return dinheiro_para_centavos(digitada);
    }
    let venda = i.liquido_centavos().filter(|_| automatica)?;
    Some(venda - icms_destacado(i, c, venda))
}

/// A entrada da biblioteca; `None` quando nao ha' o que informar: produto fora da lista no dia, sem resposta, ou situacao
/// que o documento nao admite na NFC-e (la' o grupo nao e' obrigatorio).
fn entrada(i: &ItemNfe, c: &ContextoNfe, doc: Documento) -> Option<EntradaIS> {
    let s = &i.seletivo;
    if s.classe.trim().is_empty() || !sujeito(i, c.hoje) {
        return None;
    }
    let codigo = s.classe.trim();
    if doc == Documento::Nfce
        && classe(codigo).is_some_and(|k| !k.documentos.iter().any(|d| d == doc.codigo()))
    {
        return None;
    }
    let p = perguntas(i, c.hoje);
    let numero =
        |pede: bool, t: &str| Some(t.trim().replace(',', ".")).filter(|t| pede && !t.is_empty());
    // com milhar (`120.000,00`); o que nao se le ja' e' pendencia, e vai como digitado
    let grande = |pede: bool, t: &str| {
        let t = t.trim();
        (pede && !t.is_empty()).then(|| quantidade_com_milhar(t).unwrap_or_else(|| t.to_string()))
    };
    let reg = Some(s.classe_regular.trim()).filter(|r| p.regular && !r.is_empty());
    Some(EntradaIS {
        // CALADO-OK: a situacao vem da lista oficial, sempre de 6 digitos; outra coisa a biblioteca recusa
        cst: codigo.get(..3).unwrap_or_default().to_string(),
        cclass_trib_is: codigo.to_string(),
        data: texto(c.hoje),
        ncm: ncm(i),
        extipi: excecao(i).map(str::to_string),
        documento: doc.codigo().to_string(),
        mes_ref: None,
        base: p
            .base
            .and_then(|(_, auto)| base_centavos(i, c, auto))
            .map(decimal),
        p_is: numero(p.aliquota, &s.aliquota),
        q_trib: grande(p.quantidade.is_some(), &s.quantidade),
        p_alcool: numero(p.teor, &s.teor),
        litros_alcool: grande(p.litros, &s.litros),
        cst_reg: reg.and_then(|r| r.get(..3)).map(str::to_string),
        cclass_trib_is_reg: reg.map(str::to_string),
        ajuste_tolerancia: None,
    })
}

/// A situacao respondida leva a conta do imposto e so' existe na NF-e (transferencia, consumo do fabricante, leilao...)?
#[must_use]
pub fn so_na_nfe(i: &ItemNfe, dia: NaiveDate) -> bool {
    let na_nfce = |k: &ClassIS| k.documentos.iter().any(|d| d == Documento::Nfce.codigo());
    sujeito(i, dia)
        && classe(&i.seletivo.classe)
            .is_some_and(|k| !na_nfce(k) && tabela_do_cst(k).is_some_and(|c| c.ind_gIS))
}

/// O grupo calculado pela biblioteca, ou a recusa dela; `None` quando o item nao leva o grupo.
#[must_use]
pub fn calculo(
    i: &ItemNfe,
    c: &ContextoNfe,
    doc: Documento,
) -> Option<Result<ItemIS, ErroReforma>> {
    entrada(i, c, doc).map(|e| seletivo::is_do_item(&e))
}

/// O imposto do item em centavos, mesmo antes de ele ser cobrado.
fn devido(i: &ItemNfe, c: &ContextoNfe, doc: Documento) -> i64 {
    // CALADO-OK: a conta que nao fecha e' pendencia do produto, e a nota nao sai
    calculo(i, c, doc)
        .and_then(Result::ok)
        .map_or(0, |g| g.v_is)
}

/// O imposto que soma no total da nota, em centavos: so' do inicio da cobranca em diante.
#[must_use]
pub fn cobrado(i: &ItemNfe, c: &ContextoNfe, doc: Documento) -> i64 {
    if c.hoje < inicio_cobranca() {
        return 0;
    }
    devido(i, c, doc)
}

/// O grupo `seletivo` do pedido (so' os codigos e os valores: a biblioteca refaz a conta).
#[must_use]
pub fn grupo_json(i: &ItemNfe, c: &ContextoNfe, doc: Documento) -> Option<Value> {
    let e = entrada(i, c, doc)?;
    let mut m = Map::new();
    m.insert("cst".into(), json!(e.cst));
    m.insert("cclass_trib_is".into(), json!(e.cclass_trib_is));
    for (chave, valor) in [
        ("base", e.base),
        ("p_is", e.p_is),
        ("q_trib", e.q_trib),
        ("p_alcool", e.p_alcool),
        ("litros_alcool", e.litros_alcool),
        ("cst_reg", e.cst_reg),
        ("cclass_trib_is_reg", e.cclass_trib_is_reg),
    ] {
        if let Some(v) = valor {
            m.insert(chave.into(), json!(v));
        }
    }
    Some(Value::Object(m))
}

/// A conta em uma linha, para a pessoa conferir. `None` sem o grupo, sem imposto a pagar ou com a conta por fechar.
#[must_use]
pub fn conta(i: &ItemNfe, c: &ContextoNfe) -> Option<String> {
    let g = calculo(i, c, Documento::Nfe)?.ok()?;
    if g.v_bc == 0 && g.v_is == 0 {
        return None;
    }
    let quando = if c.hoje < inicio_cobranca() {
        format!(
            " A cobrança começa em {}: até lá ele vai na nota e não soma no total.",
            inicio_cobranca().format("%d/%m/%Y")
        )
    } else {
        " Soma no total da nota.".to_string()
    };
    Some(format!(
        "Imposto Seletivo: R$ {} sobre a base de R$ {}.{quando}",
        centavos_para_dinheiro(g.v_is),
        centavos_para_dinheiro(g.v_bc)
    ))
}

/// O que falta no Imposto Seletivo do produto. Sem resposta nao ha' pendencia: a conferencia da biblioteca avisa e, na data
/// da regra, recusa (1013), com as dispensas dela.
#[must_use]
pub fn pendencias_do_item(i: &ItemNfe, n: usize, nome: &str, c: &ContextoNfe) -> Vec<PendenciaNfe> {
    let mut p = Vec::new();
    let Some(calculo) = calculo(i, c, Documento::Nfe) else {
        return p;
    };
    let mut falta = |msg: String, como: &str| {
        p.push(PendenciaNfe::nova(PassoNfe::OQueVendeu, msg, como).do_item(n));
    };
    let s = &i.seletivo;
    let q = perguntas(i, c.hoje);
    let vazio = |t: &str| t.trim().is_empty();
    let exc = excecoes(i, c.hoje);
    if !exc.is_empty() && !exc.iter().any(|(e, _)| mesma_excecao(e, &i.extipi)) {
        falta(
            format!("Falta dizer qual é o caso de {nome} na tabela do Imposto Seletivo."),
            "Escolha a exceção da TIPI no cartão do produto.",
        );
        return p;
    }
    let sem_resposta = falta_resposta(&q, s, vazio);
    if q.teor && vazio(&s.teor) {
        falta(
            format!("Falta o teor alcoólico de {nome}."),
            "Digite o teor que está no rótulo, em % (por exemplo 5,0).",
        );
    }
    // a biblioteca arredondaria a segunda casa, e o cadastro a recusa depois de a nota sair
    let casas = s
        .teor
        .trim()
        .split_once([',', '.'])
        .map_or(0, |(_, f)| f.trim_end_matches('0').len());
    if q.teor && casas > 1 {
        falta(
            format!("O teor alcoólico de {nome} tem casas demais."),
            "A nota leva o teor com 1 casa decimal (por exemplo 5,2).",
        );
        return p;
    }
    if q.aliquota && vazio(&s.aliquota) {
        falta(
            format!("Falta a alíquota do Imposto Seletivo de {nome}."),
            "A tabela oficial não traz a alíquota do veículo: digite a do modelo.",
        );
    }
    if q.quantidade.is_some() && vazio(&s.quantidade) {
        falta(
            format!("Falta a quantidade de {nome} na unidade do Imposto Seletivo."),
            "Digite quantas vintenas (20 cigarros) a venda tem.",
        );
    }
    if q.litros && vazio(&s.litros) {
        falta(
            format!("Faltam os litros de álcool do ano anterior de {nome}."),
            "O pequeno produtor informa quantos litros de álcool vendeu no ano anterior: a redução depende disso.",
        );
    }
    let ilegivel = |t: &str| !vazio(t) && quantidade_com_milhar(t).is_none();
    for (pede, digitado, o_que) in [
        (
            q.quantidade.is_some(),
            &s.quantidade,
            "A quantidade na unidade",
        ),
        (q.litros, &s.litros, "O número de litros"),
    ] {
        if pede && ilegivel(digitado) {
            falta(
                format!("{o_que} do Imposto Seletivo de {nome} não se lê: \"{digitado}\"."),
                "Digite com vírgula nos decimais e no máximo 2 casas (por exemplo 1.200,50).",
            );
            return p;
        }
    }
    if q.regular && vazio(&s.classe_regular) {
        falta(
            format!("Falta dizer como seria o Imposto Seletivo de {nome} sem a suspensão."),
            "Escolha a situação que valeria se a venda não tivesse a suspensão.",
        );
    }
    if let Some((_, automatica)) = q.base {
        if !vazio(&s.base) && dinheiro_para_centavos(&s.base).is_none() {
            falta(
                format!("A base do Imposto Seletivo de {nome} não serve."),
                "Digite um valor em dinheiro.",
            );
            return p;
        }
        if vazio(&s.base) && !automatica {
            falta(
                format!("Falta a base do Imposto Seletivo de {nome}."),
                "A regra deste produto não é o valor da venda: digite a base no cartão do produto.",
            );
            return p;
        }
    }
    // sem o valor ou a quantidade do produto a conta tambem nao fecha, e eles ja' sao pendencia propria
    if sem_resposta || i.liquido_centavos().is_none() {
        return p;
    }
    match calculo {
        Err(e) => falta(
            format!(
                "O Imposto Seletivo de {nome} não fecha: {}",
                super::mascara::frase(&e.mensagem)
            ),
            "Confira as respostas do Imposto Seletivo no cartão do produto.",
        ),
        Ok(_) if cobrado(i, c, Documento::Nfe) > 0 && destaca_icms(i, c) => falta(
            format!("{nome} paga ICMS e Imposto Seletivo na mesma venda, e esta tela ainda não faz essa conta."),
            "Um imposto entra na base do outro (Constituição, art. 153, § 6º). Emita pelo pedido em JSON, com os valores do seu contador.",
        ),
        Ok(_) => {}
    }
    p
}

/// Falta alguma resposta que impede a conta?
fn falta_resposta(q: &Perguntas, s: &SeletivoDoItem, vazio: impl Fn(&str) -> bool) -> bool {
    (q.teor && vazio(&s.teor))
        || (q.aliquota && vazio(&s.aliquota))
        || (q.quantidade.is_some() && vazio(&s.quantidade))
        || (q.litros && vazio(&s.litros))
        || (q.regular && vazio(&s.classe_regular))
}

#[cfg(test)]
mod testes;
