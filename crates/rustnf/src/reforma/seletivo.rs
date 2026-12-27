// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Imposto Seletivo (IS) na NF-e e na NFC-e: as tabelas oficiais cClassTribIS e NCMIS, a conferencia e o calculo do item.
//!
//! Dado: `dados/seletivo.json`, do IT 2026.004 v1.00. Leiaute e regras: NT 2026.013 v1.00 (Lei 15.588/2026). [`conferir`]
//! segue a ordem da NT (1011, 1014, 1012, 1016, 1015, 1017) e depois o documento e a coluna "NCM Aplicavel";
//! [`regra_da_base`] diz qual regra de base vale (IT 2026.004, secao 5.3; o VALOR da base e' de quem emite);
//! [`is_do_item`] monta o grupo `IS` na ordem do leiaute; [`total_is`] soma o `ISTot`. Dinheiro em centavos, aliquota e
//! quantidade em x10000.
//!
//! O esquema XSD do leiaute novo ainda nao foi publicado (23/12/2026): a ordem e as ocorrencias sao as da tabela da NT.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;

use super::calculo::{achatar, f, g, xml, No};
use super::{div_arred, escala, fmt2, fmt4, fmt_casas, ErroReforma, Resultado};

const DADOS: &str = include_str!("../../dados/seletivo.json");
/// 100% em x10000.
const CEM: i64 = 1_000_000;
/// VR-VAREJO-15: fumigeno com preco tabelado, 15% do preco de venda a varejo (Lei 15.588/2026 art. 22, I, "a").
pub const PERCENTUAL_VAREJO: i64 = 15;
/// (centilitros de alcool do ano anterior ATE, % de reducao): IT sec. 2, Lei 15.588/2026 art. 22, IV, e Anexo VI.
pub const FAIXAS_PEQUENO_PRODUTOR: [(i64, i64); 3] =
    [(5_000_000, 40), (12_500_000, 20), (25_000_000, 10)];

/// Linha da aba CSTIS.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[allow(non_snake_case)]
pub struct CstIS {
    pub cst: String,
    pub nome: String,
    pub ind_gIS: bool,
    pub ind_gRed: bool,
    pub ini_vig: String,
    pub fim_vig: Option<String>,
}

/// Linha da aba cClassIS.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[allow(non_snake_case)]
pub struct ClassIS {
    pub codigo: String,
    pub cst: String,
    pub nome: String,
    /// "todos", "ncm" (os prefixos de `ncm`) ou "servico" (coluna "NCM Aplicavel").
    pub aplica: String,
    pub ncm: Vec<String>,
    /// "produto" (NCMIS), "codigo" (o `p_is` daqui) ou "sem".
    pub tipo_aliquota: String,
    pub p_is: Option<String>,
    pub p_red: Option<String>,
    /// Reducao pela faixa do pequeno produtor de bebida alcoolica.
    pub red_faixa: bool,
    pub ind_gTribRegular: bool,
    pub regra_base: Option<String>,
    /// nfe, nfce, dere, dir, duimp.
    pub documentos: Vec<String>,
    pub lc_214: Option<String>,
    pub lei_15588: Option<String>,
    pub outras_normas: Option<String>,
    pub link: Option<String>,
    pub ini_vig: String,
    pub fim_vig: Option<String>,
}

/// Linha da tabela NCMIS.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[allow(non_snake_case)]
pub struct ProdutoIS {
    pub ncm: String,
    pub extipi: Option<String>,
    pub descricao: String,
    pub anexo: String,
    pub p_is: Option<String>,
    /// Preenchida = a aliquota nao e' numero fixo (veiculos) e `p_is` vem vazio.
    pub regra_aliquota: Option<String>,
    pub ad_rem: Option<String>,
    pub u_trib: Option<String>,
    pub fator_importacao: Option<String>,
    pub regra_base: Option<String>,
    pub ind_adRemIS: bool,
    pub ind_qTrib: bool,
    pub ind_gInfAlcool: bool,
    pub ini_vig: String,
    pub fim_vig: Option<String>,
}

/// De onde vieram as tabelas, com as divergencias da propria fonte.
#[derive(Debug, Clone, Deserialize)]
pub struct Procedencia {
    pub fonte: String,
    pub sha256_cclasstribis: String,
    pub sha256_ncmis: String,
    pub divergencias: Vec<String>,
}

#[derive(Deserialize)]
struct Bruto {
    #[serde(flatten)]
    origem: Procedencia,
    cst: Vec<CstIS>,
    codigos: Vec<ClassIS>,
    produtos: Vec<ProdutoIS>,
}

struct Dados {
    origem: Procedencia,
    cst: Vec<CstIS>,
    codigos: Vec<ClassIS>,
    produtos: BTreeMap<String, Vec<ProdutoIS>>,
}

fn dados() -> &'static Dados {
    static D: OnceLock<Dados> = OnceLock::new();
    D.get_or_init(|| {
        let b: Bruto = serde_json::from_str(DADOS).expect("dados/seletivo.json invalido");
        let mut produtos: BTreeMap<String, Vec<ProdutoIS>> = BTreeMap::new();
        for p in b.produtos {
            produtos.entry(p.ncm.clone()).or_default().push(p);
        }
        Dados {
            origem: b.origem,
            cst: b.cst,
            codigos: b.codigos,
            produtos,
        }
    })
}

/// De onde vieram as tabelas embutidas.
pub fn procedencia() -> &'static Procedencia {
    &dados().origem
}

fn erro<T>(mensagem: impl Into<String>, regra: &str) -> Resultado<T> {
    Err(ErroReforma::novo(mensagem, regra))
}

fn curto(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

// ----------------------------------------------------------------------------------------- entrada

/// Dia da emissao, completo ('AAAA-MM-DD', com ou sem hora): a vigencia comeca em 02/02 e so' o mes nao diz de que lado
/// a nota cai.
fn dia(data: &str) -> Resultado<String> {
    let t = data.trim();
    let d = t.get(..10).filter(|d| {
        let forma = d.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
        forma
            && matches!(t.as_bytes().get(10), None | Some(b'T' | b' '))
            && NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()
    });
    match d {
        Some(d) => Ok(d.to_string()),
        None => erro(
            format!(
                "data de emissao invalida: '{}' (use AAAA-MM-DD)",
                curto(data, 20)
            ),
            "data",
        ),
    }
}

fn mes(mes_ref: Option<&str>) -> Resultado<Option<String>> {
    let Some(s) = informado(mes_ref) else {
        return Ok(None);
    };
    let b = s.as_bytes();
    let ok = b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().chain(&b[5..]).all(u8::is_ascii_digit)
        && matches!(s.get(5..).and_then(|m| m.parse::<u8>().ok()), Some(1..=12));
    if ok {
        Ok(Some(s.to_string()))
    } else {
        erro(
            format!(
                "mes da nota referenciada invalido: '{}' (use AAAA-MM)",
                curto(s, 20)
            ),
            "mes_ref",
        )
    }
}

fn ncm8(ncm: &str) -> Resultado<String> {
    let s = ncm.trim().replace('.', "");
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        Ok(s)
    } else {
        erro(
            format!(
                "NCM invalido para o Imposto Seletivo: '{}' (8 digitos)",
                curto(ncm, 12)
            ),
            "ncm",
        )
    }
}

fn ex3(extipi: Option<&str>) -> Resultado<Option<String>> {
    let Some(s) = informado(extipi) else {
        return Ok(None);
    };
    if s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit()) {
        Ok(Some(format!("{s:0>3}")))
    } else {
        erro(
            format!("EXTIPI invalido: '{}' (ate 3 digitos)", curto(s, 8)),
            "extipi",
        )
    }
}

/// O texto sem as pontas; `None` quando vazio.
fn informado(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

/// Numero nao negativo em x10^casas (meio-para-o-par), com ate `inteiros` digitos antes da virgula (o tamanho do campo
/// na NT). Vazio e' recusado: campo em branco nao vira imposto zero.
fn num(v: Option<&str>, campo: &str, casas: u32, inteiros: u32) -> Resultado<i64> {
    let Some(s) = informado(v) else {
        return erro(format!("{campo}: informe o valor"), campo);
    };
    let invalido = || {
        ErroReforma::novo(
            format!(
                "{campo}: '{}' nao e' um numero valido (nao negativo)",
                curto(s, 20)
            ),
            campo,
        )
    };
    if s.contains('-') {
        return Err(invalido());
    }
    let n = escala(s, casas, campo).map_err(|_| invalido())?;
    if inteiros > 3 && parece_milhar(s) {
        return erro(
            format!("{campo}: '{s}' e' ambiguo (milhar ou decimal?); mande sem separador de milhar e com 2 ou 4 casas"),
            campo,
        );
    }
    match i64::try_from(n) {
        Ok(n) if i128::from(n) < 10i128.pow(inteiros + casas) => Ok(n),
        _ => erro(
            format!("{campo}: valor fora da faixa ({inteiros} digitos inteiros)"),
            campo,
        ),
    }
}

/// Numero do JSON nao tem milhar: 100.125 vira '100.1250', que o [`parece_milhar`] nao confunde.
fn numero_json(s: &str) -> String {
    let decimal = s.contains('.') && !s.contains(['e', 'E']);
    if decimal {
        format!("{s}0")
    } else {
        s.to_string()
    }
}

/// '1.500' em campo onde 1500 caberia (dinheiro, litros, quantidade): milhar pt-BR ou 1,5? Ler como 1,5 tributaria mil
/// vezes menos. Aliquota e teor (ate 3 inteiros) nao tem milhar. Texto com
/// 3 casas vai com 2 ou 4.
pub(super) fn parece_milhar(s: &str) -> bool {
    s.strip_prefix('+')
        .unwrap_or(s)
        .split_once(['.', ','])
        .is_some_and(|(i, f)| (1..=3).contains(&i.len()) && !i.starts_with('0') && f.len() == 3)
}

/// Numero da tabela embutida em x10000.
fn da_tabela(v: Option<&str>) -> Resultado<Option<i64>> {
    v.map(|s| num(Some(s), "tabela do Imposto Seletivo", 4, 3))
        .transpose()
}

// ----------------------------------------------------------------------------------------- consulta

/// Vigente no `dia`, ou em algum dia do `mes` (AAAA-MM; '-31' como texto cobre qualquer fim de mes).
fn vale(ini_vig: &str, fim_vig: Option<&str>, dia: Option<&str>, mes: Option<&str>) -> bool {
    let cobre = |ini: &str, fim: &str| ini_vig <= fim && fim_vig.is_none_or(|x| ini <= x);
    dia.is_some_and(|d| cobre(d, d))
        || mes.is_some_and(|m| cobre(&format!("{m}-01"), &format!("{m}-31")))
}

/// As linhas da aba CSTIS.
pub fn csts() -> &'static [CstIS] {
    &dados().cst
}

/// A linha do CSTIS; o que nao existe e' recusado (UB02-10, 1014).
pub fn cst(codigo: &str) -> Resultado<&'static CstIS> {
    let k = codigo.trim();
    dados().cst.iter().find(|c| c.cst == k).ok_or_else(|| {
        let tem: Vec<&str> = dados().cst.iter().map(|c| c.cst.as_str()).collect();
        ErroReforma::novo(
            format!(
                "CSTIS inexistente: '{}' (a tabela do Imposto Seletivo tem {}) -- NT 2026.013 UB02-10, rejeicao 1014",
                curto(k, 5),
                tem.join(", ")
            ),
            "UB02-10/1014",
        )
    })
}

fn codigo_de(codigo: &str) -> Option<&'static ClassIS> {
    let k = codigo.trim();
    dados().codigos.iter().find(|c| c.codigo == k)
}

/// A linha do cClassTribIS; o que nao existe e' recusado (UB03-10, 1015).
pub fn classificacao(codigo: &str) -> Resultado<&'static ClassIS> {
    codigo_de(codigo).ok_or_else(|| {
        ErroReforma::novo(
            format!(
                "cClassTribIS inexistente: '{}' (tabela do IT 2026.004 v1.00) -- NT 2026.013 UB03-10, rejeicao 1015",
                curto(codigo.trim(), 8)
            ),
            "UB03-10/1015",
        )
    })
}

fn ncm_admitido(k: &ClassIS, ncm: &str) -> bool {
    k.aplica == "todos" || (k.aplica == "ncm" && k.ncm.iter().any(|p| ncm.starts_with(p.as_str())))
}

/// Para o seletor da tela: filtra por documento, por vigencia na `data` e pelo NCM do item. Com `ncm` e `data`, NCM fora
/// da NCMIS nesse dia = lista vazia (o item nao leva o grupo).
pub fn classificacoes(
    documento: Option<&str>,
    data: Option<&str>,
    ncm: Option<&str>,
) -> Resultado<Vec<&'static ClassIS>> {
    let doc = documento.map(doc_de).transpose()?;
    let d = data.map(dia).transpose()?;
    let n = ncm.map(ncm8).transpose()?;
    if let (Some(n), Some(d)) = (&n, &d) {
        if !sujeito(n, d, None)? {
            return Ok(Vec::new());
        }
    }
    Ok(dados()
        .codigos
        .iter()
        .filter(|k| doc.is_none_or(|x| k.documentos.iter().any(|y| y == x)))
        .filter(|k| d.is_none() || vale(&k.ini_vig, k.fim_vig.as_deref(), d.as_deref(), None))
        .filter(|k| n.as_deref().is_none_or(|n| ncm_admitido(k, n)))
        .collect())
}

fn doc_de(documento: &str) -> Resultado<&'static str> {
    match documento.trim().to_lowercase().as_str() {
        "55" | "nfe" => Ok("nfe"),
        "65" | "nfce" => Ok("nfce"),
        "dere" => Ok("dere"),
        "dir" => Ok("dir"),
        "duimp" => Ok("duimp"),
        k => erro(
            format!(
                "documento fiscal desconhecido no Imposto Seletivo: '{}' (nfe, nfce, dere, dir, duimp, 55 ou 65)",
                curto(k, 10)
            ),
            "documento",
        ),
    }
}

/// As linhas da NCMIS do NCM (uma por EXTIPI). Com `mes_ref` (AAAA-MM da chave da nota referenciada: devolucao,
/// complementar e as notas de credito/debito da excecao da UB01-25) valem primeiro as linhas daquele mes; sem linha la',
/// as do dia da emissao.
pub fn produtos(
    ncm: &str,
    data: &str,
    mes_ref: Option<&str>,
) -> Resultado<Vec<&'static ProdutoIS>> {
    let (d, m, n) = (dia(data)?, mes(mes_ref)?, ncm8(ncm)?);
    // CALADO-OK: NCM fora da NCMIS = lista vazia; o `produto` recusa com a 1011 e o `sujeito` responde false
    let linhas = dados().produtos.get(&n).map_or(&[][..], Vec::as_slice);
    let filtra = |d: Option<&str>, m: Option<&str>| -> Vec<&'static ProdutoIS> {
        linhas
            .iter()
            .filter(|p| vale(&p.ini_vig, p.fim_vig.as_deref(), d, m))
            .collect()
    };
    let do_mes = filtra(None, m.as_deref());
    Ok(if do_mes.is_empty() {
        filtra(Some(&d), None)
    } else {
        do_mes
    })
}

/// O NCM esta' na NCMIS com linha vigente (UB01-25 veda o grupo IS fora dela; UB01-30 o exige, com as excecoes da nota).
pub fn sujeito(ncm: &str, data: &str, mes_ref: Option<&str>) -> Resultado<bool> {
    Ok(!produtos(ncm, data, mes_ref)?.is_empty())
}

/// A linha do item. Recusa NCM fora da tabela (1011) e destaque da TIPI que a tabela nao lista.
pub fn produto(
    ncm: &str,
    extipi: Option<&str>,
    data: &str,
    mes_ref: Option<&str>,
) -> Resultado<&'static ProdutoIS> {
    let linhas = produtos(ncm, data, mes_ref)?;
    let ex = ex3(extipi)?;
    let n = ncm8(ncm)?;
    if linhas.is_empty() {
        return erro(
            format!(
                "NCM {n} nao esta sujeito ao Imposto Seletivo em {} (tabela NCMIS): tire o grupo IS do item -- NT 2026.013 \
                 UB01-25, rejeicao 1011",
                dia(data)?
            ),
            "UB01-25/1011",
        );
    }
    escolher(&linhas, ex.as_deref(), &n)
}

fn escolher<'a>(linhas: &[&'a ProdutoIS], ex: Option<&str>, ncm: &str) -> Resultado<&'a ProdutoIS> {
    let mut achada = None;
    for p in linhas {
        if ex3(p.extipi.as_deref())?.as_deref() != ex {
            continue;
        }
        if achada.is_some() {
            // tabela trocou de linha no meio do mes da nota referenciada
            return erro(
                format!(
                    "NCM {ncm}: a tabela NCMIS tem mais de uma linha no mes da nota referenciada; emita sem o mes e com a data"
                ),
                "mes_ref",
            );
        }
        achada = Some(*p);
    }
    achada.ok_or_else(|| {
        let tem: Vec<&str> = linhas.iter().map(|p| p.extipi.as_deref().unwrap_or("sem destaque")).collect();
        ErroReforma::novo(
            format!(
                "NCM {ncm}: a tabela NCMIS nao lista o EXTIPI {} (tem: {}); confira o destaque da TIPI no cadastro do produto",
                ex.unwrap_or("vazio"),
                tem.join(", ")
            ),
            "extipi",
        )
    })
}

// ----------------------------------------------------------------------------------------- conferencia

/// O que [`conferir`] achou. `produto` so' e' `None` nos codigos de servico (000006, DeRE).
#[derive(Debug, Clone, Copy)]
pub struct Conferido {
    pub cst: &'static CstIS,
    pub classe: &'static ClassIS,
    pub produto: Option<&'static ProdutoIS>,
}

/// CSTIS + cClassTribIS + NCM do item contra as tabelas, na ordem da NT. `e.mes_ref` (AAAA-MM) = mes da chave da nota
/// referenciada, SO' nas notas que a excecao da NT cita (finNFe 2 e 4, credito 01/03/04/06, debito 04/09): a vigencia
/// vale no dia da emissao OU naquele mes.
pub fn conferir(e: &EntradaIS) -> Resultado<Conferido> {
    let d = dia(&e.data)?;
    let m = mes(e.mes_ref.as_deref())?;
    let doc = doc_de(&e.documento)?;
    let ncm = informado(e.ncm.as_deref());
    let p = match codigo_de(&e.cclass_trib_is).filter(|k| k.aplica == "servico") {
        Some(k) if ncm.is_some() => {
            return erro(
                format!(
                    "cClassTribIS {} e' so' de servico: nao se aplica a mercadoria com NCM",
                    k.codigo
                ),
                "ncm",
            );
        }
        Some(_) => None,
        None => Some(produto(
            // CALADO-OK: sem NCM o `produto` recusa "NCM invalido para o Imposto Seletivo"
            ncm.unwrap_or(""),
            e.extipi.as_deref(),
            &d,
            m.as_deref(),
        )?),
    };
    let c = cst(&e.cst)?;
    if !vale(&c.ini_vig, c.fim_vig.as_deref(), Some(&d), m.as_deref()) {
        return erro(
            format!(
                "CSTIS {} fora da vigencia em {d} -- NT 2026.013 UB02-15, rejeicao 1012",
                c.cst
            ),
            "UB02-15/1012",
        );
    }
    let cod = e.cclass_trib_is.trim();
    if cod.get(..3) != Some(c.cst.as_str()) {
        return erro(
            format!(
                "CSTIS {} incompativel com o cClassTribIS '{}' (os 3 primeiros digitos sao o CSTIS) -- NT 2026.013 UB02-20, \
                 rejeicao 1016",
                c.cst,
                curto(cod, 8)
            ),
            "UB02-20/1016",
        );
    }
    let k = classificacao(cod)?;
    conferir_codigo(k, &d, m.as_deref())?;
    conferir_documento(k, doc)?;
    if let Some(p) = p {
        conferir_ncm(k, &p.ncm)?;
    }
    Ok(Conferido {
        cst: c,
        classe: k,
        produto: p,
    })
}

fn conferir_documento(k: &ClassIS, doc: &str) -> Resultado<()> {
    if k.documentos.iter().any(|x| x == doc) {
        return Ok(());
    }
    erro(
        format!(
            "cClassTribIS {} nao e' admitido em {} (vale em: {}) -- IT 2026.004 sec. 2",
            k.codigo,
            doc.to_uppercase(),
            k.documentos.join(", ")
        ),
        "documento",
    )
}

fn conferir_codigo(k: &ClassIS, d: &str, m: Option<&str>) -> Resultado<()> {
    if vale(&k.ini_vig, k.fim_vig.as_deref(), Some(d), m) {
        return Ok(());
    }
    erro(
        format!(
            "cClassTribIS {} fora de vigencia em {d} -- NT 2026.013 UB03-20, rejeicao 1017",
            k.codigo
        ),
        "UB03-20/1017",
    )
}

fn conferir_ncm(k: &ClassIS, ncm: &str) -> Resultado<()> {
    if ncm_admitido(k, ncm) {
        return Ok(());
    }
    let tem = if k.ncm.is_empty() {
        "nenhum: so servico".to_string()
    } else {
        k.ncm.join(", ")
    };
    erro(
        format!("cClassTribIS {} nao se aplica ao NCM {ncm} (NCM que comecam por {tem}) -- IT 2026.004 sec. 2", k.codigo),
        "ncm",
    )
}

// ----------------------------------------------------------------------------------------- base de calculo

/// A regra da base de calculo do item (IT 2026.004 sec. 5.3). Vazio = o item nao leva base (CST 400/410). Duas regras
/// (importacao de fumigeno) = o MAIOR dos dois valores.
pub fn regra_da_base(k: &'static ClassIS, p: Option<&'static ProdutoIS>) -> Vec<&'static str> {
    let Some(da_classe) = k.regra_base.as_deref() else {
        return Vec::new();
    };
    match (da_classe, p.and_then(|p| p.regra_base.as_deref())) {
        (_, None) | ("VALOR-ARREMATE" | "VALOR-CONTABIL" | "RECEITA-PROPRIA", _) => vec![da_classe],
        ("VALOR-ADUANEIRO-II", Some(do_produto)) => vec![da_classe, do_produto],
        (_, Some(do_produto)) => vec![do_produto],
    }
}

/// VR-VAREJO-15: 15% do preco de venda a varejo tabelado (o total do item), em centavos.
pub fn base_varejo(preco_varejo: &str) -> Resultado<i64> {
    let v = num(Some(preco_varejo), "preco_varejo", 2, 13)?;
    Ok(div_arred(i128::from(v) * i128::from(PERCENTUAL_VAREJO), 100) as i64) // 15% de um i64 cabe em i64
}

/// % de reducao pela soma de litros de ALCOOL fornecidos no ano anterior (o `vTotalAlcoolFornecido`): ate 50.000 = 40;
/// ate 125.000 = 20; ate 250.000 = 10. Acima disso nao ha reducao: recusa (use o codigo sem reducao).
pub fn reducao_pequeno_produtor(litros_alcool: Option<&str>) -> Resultado<i64> {
    let litros = num(litros_alcool, "litros_alcool", 2, 13)?;
    match FAIXAS_PEQUENO_PRODUTOR.iter().find(|(ate, _)| litros <= *ate) {
        Some((_, pct)) => Ok(*pct),
        None => erro(
            format!(
                "{} litros de alcool no ano anterior passam de 250.000: sem reducao de pequeno produtor (use o cClassTribIS \
                 sem reducao) -- Lei 15.588/2026 art. 22, IV",
                fmt2(litros)
            ),
            "litros_alcool",
        ),
    }
}

// ----------------------------------------------------------------------------------------- item

/// Entrada do [`is_do_item`] e do [`conferir`] (numeros em texto decimal). `base` = vBCIS pela [`regra_da_base`] (obrigatoria nos CST
/// 000/200/550, vedada nos 400/410). `p_is` so' onde a NCMIS nao traz numero (veiculos); nos demais, se vier, tem de ser o
/// da tabela. `q_trib` = quantidade na unidade da NCMIS (vintena de cigarro). `litros_alcool` = `vTotalAlcoolFornecido`:
/// declara pequeno produtor, entao so' com 200013-200015 (no item ou na tributacao regular). `cst_reg`/
/// `cclass_trib_is_reg` = como seria a tributacao sem a suspensao (CST 550). `documento` = nfe/55 ou nfce/65.
/// `ajuste_tolerancia` = "-0.01", "0" ou "0.01" somado ao vIS calculado: o centavo que fecha o preco anunciado
/// ([`super::valor_final`]).
#[derive(Debug, Clone, Default)]
pub struct EntradaIS {
    pub cst: String,
    pub cclass_trib_is: String,
    pub data: String,
    pub ncm: Option<String>,
    pub extipi: Option<String>,
    pub documento: String,
    pub mes_ref: Option<String>,
    pub base: Option<String>,
    pub p_is: Option<String>,
    pub q_trib: Option<String>,
    pub p_alcool: Option<String>,
    pub litros_alcool: Option<String>,
    pub cst_reg: Option<String>,
    pub cclass_trib_is_reg: Option<String>,
    pub ajuste_tolerancia: Option<String>,
}

impl EntradaIS {
    /// Do JSON do pedido (os nomes dos campos desta struct). Valor = texto ou numero; campo desconhecido, bool, lista e objeto sao
    /// recusados com o nome do campo.
    pub fn de_json(v: &Value) -> Resultado<EntradaIS> {
        let Some(o) = v.as_object() else {
            return erro("Imposto Seletivo: esperado um objeto", "entrada");
        };
        let mut e = EntradaIS::default();
        for (k, x) in o {
            let t = match x {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                Value::Number(n) if n.is_i64() || n.is_u64() => Some(n.to_string()),
                Value::Number(n) => Some(numero_json(
                    &super::texto_de_f64(n.as_f64().unwrap_or(f64::NAN))
                        .map_err(|m| ErroReforma::novo(format!("{k}: {m}"), k))?,
                )),
                _ => return erro(format!("{}: esperado texto ou numero", curto(k, 20)), k),
            };
            match k.as_str() {
                "cst" => e.cst = t.unwrap_or_default(), // CALADO-OK: vazio = recusa 1014 "CSTIS inexistente"
                // CALADO-OK: vazio = recusa 1016 "CSTIS incompativel com o cClassTribIS"
                "cclass_trib_is" => e.cclass_trib_is = t.unwrap_or_default(),
                "data" => e.data = t.unwrap_or_default(), // CALADO-OK: vazio = recusa "data de emissao invalida"
                "ncm" => e.ncm = t,
                "extipi" => e.extipi = t,
                // CALADO-OK: vazio = recusa "documento fiscal desconhecido"
                "documento" => e.documento = t.unwrap_or_default(),
                "mes_ref" => e.mes_ref = t,
                "base" => e.base = t,
                "p_is" => e.p_is = t,
                "q_trib" => e.q_trib = t,
                "p_alcool" => e.p_alcool = t,
                "litros_alcool" => e.litros_alcool = t,
                "cst_reg" => e.cst_reg = t,
                "cclass_trib_is_reg" => e.cclass_trib_is_reg = t,
                "ajuste_tolerancia" => e.ajuste_tolerancia = t,
                _ => {
                    return erro(
                        format!("Imposto Seletivo: campo desconhecido '{}'", curto(k, 20)),
                        k,
                    )
                }
            }
        }
        Ok(e)
    }
}

/// O grupo IS do item: centavos e x10000.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemIS {
    pub cst: String,
    pub cclass_trib_is: String,
    pub v_bc: i64,
    pub p_is: i64,
    pub ad_rem: i64,
    pub q_trib: i64,
    pub p_red: Option<i64>,
    /// pAliqEfetIS (= `p_is` sem reducao).
    pub p_efetiva: i64,
    pub v_is: i64,
    pub v_trib_reg: Option<i64>,
    pub regra_base: Vec<&'static str>,
    /// O dia com que o calculo foi feito: a montagem confere com o do `dhEmi`.
    pub data: String,
    /// `nfe` ou `nfce`: a montagem confere com o modelo da nota.
    pub documento: String,
    /// O NCM e o EXTIPI do calculo: a montagem confere com os do item.
    pub ncm: String,
    pub extipi: Option<String>,
    /// AAAA-MM da nota referenciada, quando a vigencia foi a dela.
    pub mes_ref: Option<String>,
    pub arvore: Vec<No>,
}

impl ItemIS {
    /// [(caminho, texto)] na ordem do leiaute -- 'IS/gIS/vBCIS' -> '100.00'.
    pub fn tags(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        achatar(&self.arvore, "", &mut out);
        out
    }

    /// Os codigos do grupo pronto valem na `data` dele (ou no `mes_ref`)? A mesma conferencia do calculo, sem refazer a
    /// conta: serve a quem guarda o grupo ou muda a data dele.
    pub fn conferir_tabelas(&self) -> Resultado<()> {
        let tags = self.tags();
        let texto = |c: &str| tags.iter().find(|(n, _)| n == c).map(|(_, t)| t.clone());
        let e = EntradaIS {
            cst: self.cst.clone(),
            cclass_trib_is: self.cclass_trib_is.clone(),
            data: self.data.clone(),
            documento: self.documento.clone(),
            ncm: Some(self.ncm.clone()),
            extipi: self.extipi.clone(),
            mes_ref: self.mes_ref.clone(),
            cst_reg: texto("IS/gIS/gTribRegular/CSTRegIS"),
            cclass_trib_is_reg: texto("IS/gIS/gTribRegular/cClassTribRegIS"),
            ..EntradaIS::default()
        };
        let c = conferir(&e)?;
        if let Some(p) = c.produto {
            regular(c.classe, p, &e)?;
        }
        Ok(())
    }

    /// O grupo IS em XML, sem namespace (filho de `imposto`).
    pub fn xml(&self) -> String {
        let mut s = String::new();
        xml(&self.arvore, &mut s);
        s
    }
}

#[derive(Default)]
struct Aliq {
    p_is: i64,
    ad_rem: i64,
    red: Option<i64>,
    efetiva: i64,
}

fn aliquotas(k: &ClassIS, p: &ProdutoIS, e: &EntradaIS) -> Resultado<Aliq> {
    if k.tipo_aliquota == "sem" {
        return Ok(Aliq::default());
    }
    let informada = informado(e.p_is.as_deref())
        .map(|v| num(Some(v), "p_is", 4, 3))
        .transpose()?;
    let p_is = match (da_tabela(p.p_is.as_deref())?, informada) {
        (Some(t), Some(i)) if i != t => {
            return erro(
                format!(
                    "pIS {} difere da tabela do Imposto Seletivo ({})",
                    fmt4(i),
                    fmt4(t)
                ),
                "p_is",
            );
        }
        (Some(t), _) => t,
        (None, Some(i)) => i,
        (None, None) => {
            return erro(
                format!(
                    "NCM {}: a tabela NCMIS nao traz o pIS ({}); informe a aliquota do veiculo",
                    p.ncm,
                    p.regra_aliquota.as_deref().unwrap_or("sem aliquota") // ja' e' o texto de uma recusa
                ),
                "p_is",
            );
        }
    };
    // CALADO-OK: NCMIS sem adRemIS = produto sem especifica; o gerador da tabela recusa indicador 1 sem o valor
    let ad_rem = da_tabela(p.ad_rem.as_deref())?.unwrap_or(0);
    let red = if k.red_faixa {
        Some(reducao_pequeno_produtor(e.litros_alcool.as_deref())? * 10_000)
    } else {
        da_tabela(k.p_red.as_deref())?
    };
    Ok(match red {
        None => Aliq {
            p_is,
            ad_rem,
            red,
            efetiva: p_is,
        },
        Some(r) => Aliq {
            p_is,
            ad_rem: if r == CEM { 0 } else { ad_rem },
            red,
            efetiva: div_arred(i128::from(p_is) * i128::from(CEM - r), i128::from(CEM)) as i64, // <= p_is
        },
    })
}

/// vBCIS x aliquota/100 + adRemIS x qTrib, arredondado UMA vez (13v2), em centavos.
fn valor(base: i64, efetiva: i64, ad_rem: i64, q_trib: i64) -> Resultado<i64> {
    // centavos x (% em x10000) = 1e-8 de real; adRem x10000 vezes qTrib x10000 = 1e-8 de real
    let soma = i128::from(base) * i128::from(efetiva) + i128::from(ad_rem) * i128::from(q_trib);
    let v = div_arred(soma, 1_000_000);
    if v >= 10i128.pow(15) {
        return erro("vIS: valor fora da faixa (13 digitos inteiros)", "vIS");
    }
    Ok(v as i64) // < 1e15
}

/// vIS com o centavo do `ajuste_tolerancia` (UB11-10 da NT 2026.013, observacao 2). So' com aliquota e sem ficar negativo.
fn com_ajuste(v: i64, e: &EntradaIS, it: &ItemIS) -> Resultado<i64> {
    let Some(s) = informado(e.ajuste_tolerancia.as_deref()) else {
        return Ok(v);
    };
    let centavo = 10i128.pow(16);
    let a = match escala(s, 18, "ajuste_tolerancia")? {
        0 => return Ok(v),
        a if a == centavo => 1,
        a if a == -centavo => -1,
        _ => 0,
    };
    if a == 0 || (it.p_efetiva == 0 && it.ad_rem == 0) || v + a < 0 {
        return erro(
            "ajuste_tolerancia do Imposto Seletivo: so' 0,01 a mais ou a menos, em item com aliquota e sem deixar o valor negativo",
            "ajuste_tolerancia",
        );
    }
    Ok(v + a)
}

/// O grupo `IS` do item, conferido e calculado.
pub fn is_do_item(e: &EntradaIS) -> Resultado<ItemIS> {
    let Conferido {
        cst: c,
        classe: k,
        produto,
    } = conferir(e)?;
    let Some(p) = produto.filter(|_| matches!(doc_de(&e.documento), Ok("nfe" | "nfce"))) else {
        return erro(
            "o grupo IS calculado aqui e' o da NF-e/NFC-e; DeRE, DIR e Duimp tem outro leiaute (na importacao a aliquota ainda \
             leva o fator da NCMIS)",
            "documento",
        );
    };
    let mut it = ItemIS {
        cst: c.cst.clone(),
        cclass_trib_is: k.codigo.clone(),
        regra_base: regra_da_base(k, Some(p)),
        data: dia(&e.data)?,
        documento: doc_de(&e.documento)?.to_string(),
        ncm: p.ncm.clone(),
        extipi: ex3(e.extipi.as_deref())?,
        mes_ref: mes(e.mes_ref.as_deref())?,
        ..ItemIS::default()
    };
    let mut nos = vec![
        f("CSTIS", c.cst.clone()),
        f("cClassTribIS", k.codigo.clone()),
    ];
    let reg = regular(k, p, e)?;
    if !c.ind_gIS {
        for (nome, v) in [
            ("base", &e.base),
            ("p_is", &e.p_is),
            ("q_trib", &e.q_trib),
            ("p_alcool", &e.p_alcool),
            ("litros_alcool", &e.litros_alcool),
            ("ajuste_tolerancia", &e.ajuste_tolerancia),
        ] {
            if informado(v.as_deref()).is_some() {
                return erro(
                    format!(
                        "CSTIS {} ({}) nao leva o grupo gIS: tire {nome}",
                        c.cst, c.nome
                    ),
                    nome,
                );
            }
        }
        it.arvore = vec![g("IS", nos)];
        return Ok(it);
    }

    it.v_bc = num(e.base.as_deref(), "base", 2, 13)?;
    let mut gis = vec![f("vBCIS", fmt2(it.v_bc))];
    let declara = k.red_faixa || reg.is_some_and(|r| r.red_faixa);
    if informado(e.litros_alcool.as_deref()).is_some() && !declara {
        return erro(
            "litros_alcool (vTotalAlcoolFornecido) declara pequeno produtor de bebida alcoolica: so' vai com o cClassTribIS \
             200013, 200014 ou 200015 -- NT 2026.013 UB05c",
            "litros_alcool",
        );
    }
    if p.ind_gInfAlcool {
        let teor = num(e.p_alcool.as_deref(), "p_alcool", 1, 2)?;
        let mut alcool = vec![f("pAlcool", fmt_casas(i128::from(teor), 1))];
        if declara {
            alcool.push(f(
                "vTotalAlcoolFornecido",
                fmt2(num(e.litros_alcool.as_deref(), "litros_alcool", 2, 13)?),
            ));
        }
        gis.push(g("gInfAlcool", alcool));
    } else if informado(e.p_alcool.as_deref()).is_some() {
        return erro(
            "p_alcool: o produto nao leva o grupo gInfAlcool (tabela NCMIS, ind_gInfAlcool = 0)",
            "p_alcool",
        );
    }

    if informado(e.p_is.as_deref()).is_some()
        && k.tipo_aliquota == "sem"
        && reg.is_none_or(|r| r.tipo_aliquota == "sem")
    {
        return erro(
            format!(
                "p_is: o cClassTribIS {} nao tem aliquota a aplicar",
                reg.unwrap_or(k).codigo
            ),
            "p_is",
        );
    }
    let a = aliquotas(k, p, e)?;
    (it.p_is, it.ad_rem, it.p_red, it.p_efetiva) = (a.p_is, a.ad_rem, a.red, a.efetiva);
    gis.push(f("pIS", fmt4(it.p_is)));
    if p.ind_adRemIS {
        gis.push(f("adRemIS", fmt4(it.ad_rem)));
    }
    if p.ind_qTrib {
        it.q_trib = num(e.q_trib.as_deref(), "q_trib", 4, 11)?;
        if it.q_trib == 0 {
            return erro(
                "q_trib: quantidade tributavel zerada -- NT 2026.013, leiaute UB10",
                "q_trib",
            );
        }
        let Some(unidade) = &p.u_trib else {
            return erro("uTrib ausente na tabela NCMIS", "uTrib");
        };
        gis.push(f("uTrib", unidade.clone()));
        gis.push(f("qTrib", fmt4(it.q_trib)));
    } else if informado(e.q_trib.as_deref()).is_some() {
        return erro(
            "q_trib: o produto nao leva quantidade tributavel (tabela NCMIS, ind_qTrib = 0)",
            "q_trib",
        );
    }
    if c.ind_gRed {
        let Some(red) = it.p_red else {
            return erro("pRedIS ausente na tabela cClassTribIS", "pRedAliqIS");
        };
        gis.push(g(
            "gRed",
            vec![
                f("pRedAliqIS", fmt4(red)),
                f("pAliqEfetIS", fmt4(it.p_efetiva)),
            ],
        ));
    }
    it.v_is = com_ajuste(valor(it.v_bc, it.p_efetiva, it.ad_rem, it.q_trib)?, e, &it)?;
    gis.push(f("vIS", fmt2(it.v_is)));
    if let Some(r) = reg {
        let a = aliquotas(r, p, e)?;
        let v = valor(it.v_bc, a.efetiva, a.ad_rem, it.q_trib)?;
        it.v_trib_reg = Some(v);
        let mut gr = vec![
            f("CSTRegIS", r.cst.clone()),
            f("cClassTribRegIS", r.codigo.clone()),
            f("pAliqEfetRegIS", fmt4(a.efetiva)),
        ];
        if p.ind_adRemIS {
            gr.push(f("adRemRegIS", fmt4(a.ad_rem)));
        }
        gr.push(f("vTribRegIS", fmt2(v)));
        gis.push(g("gTribRegular", gr));
    }
    nos.push(g("gIS", gis));
    it.arvore = vec![g("IS", nos)];
    Ok(it)
}

/// O codigo da tributacao regular: exigido quando ind_gTribRegular = 1, vedado quando 0 (IT sec. 2).
fn regular(k: &ClassIS, p: &ProdutoIS, e: &EntradaIS) -> Resultado<Option<&'static ClassIS>> {
    let (cr, kr) = (
        informado(e.cst_reg.as_deref()),
        informado(e.cclass_trib_is_reg.as_deref()),
    );
    let tem = cr.is_some() || kr.is_some();
    if !k.ind_gTribRegular {
        if tem {
            return erro(
                format!(
                    "cClassTribIS {} nao admite o grupo gTribRegular -- IT 2026.004 sec. 2",
                    k.codigo
                ),
                "gTribRegular",
            );
        }
        return Ok(None);
    }
    if !tem {
        return erro(
            format!(
                "cClassTribIS {} exige a tributacao regular (cst_reg e cclass_trib_is_reg: como seria sem a suspensao) -- IT \
                 2026.004 sec. 2",
                k.codigo
            ),
            "gTribRegular",
        );
    }
    let c = cst(cr.unwrap_or(""))?; // CALADO-OK: vazio = recusa 1014 "CSTIS inexistente"
    let r = classificacao(kr.unwrap_or(""))?; // CALADO-OK: vazio = recusa 1015 "cClassTribIS inexistente"
    if r.cst != c.cst {
        return erro(
            format!(
                "CSTRegIS {} incompativel com o cClassTribRegIS {} (os 3 primeiros digitos sao o CST)",
                c.cst, r.codigo
            ),
            "gTribRegular",
        );
    }
    if r.ind_gTribRegular {
        return erro(
            format!(
                "cClassTribRegIS {} tambem e' suspensao: informe a tributacao que valeria sem ela",
                r.codigo
            ),
            "gTribRegular",
        );
    }
    conferir_codigo(r, &dia(&e.data)?, mes(e.mes_ref.as_deref())?.as_deref())?;
    conferir_ncm(r, &p.ncm)?;
    if r.regra_base.as_deref() == Some("VALOR-ADUANEIRO-II") {
        return erro(
            format!(
                "cClassTribRegIS {} e' de importacao: a aliquota leva o fator da NCMIS e o calculo nao e' feito aqui",
                r.codigo
            ),
            "importacao",
        );
    }
    conferir_documento(r, doc_de(&e.documento)?)?;
    Ok(Some(r))
}

/// `ISTot` da nota (centavos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TotalIS {
    pub v_is: i64,
}

impl TotalIS {
    pub fn tags(&self) -> Vec<(String, String)> {
        vec![("ISTot/vIS".into(), fmt2(self.v_is))]
    }

    pub fn xml(&self) -> String {
        format!("<ISTot><vIS>{}</vIS></ISTot>", fmt2(self.v_is))
    }
}

/// `ISTot` = soma do vIS dos itens (W33-10, 1075). Vai sempre que ALGUM item leva o grupo IS, mesmo isento (W31-20,
/// 1117); `None` = nenhum item com o grupo (W31-10, 1073).
pub fn total_is(itens: &[&ItemIS]) -> Option<TotalIS> {
    (!itens.is_empty()).then(|| TotalIS {
        v_is: itens.iter().map(|i| i.v_is).sum(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    #[test]
    fn duas_linhas_no_mes_da_referenciada_nao_escolhe_calado() {
        let a = produto("22030000", None, "2027-02-02", None).unwrap();
        let b = ProdutoIS {
            p_is: Some("5".into()),
            ..a.clone()
        };
        assert_eq!(
            escolher(&[a, &b], None, "22030000").unwrap_err().regra,
            "mes_ref"
        );
        assert_eq!(
            escolher(&[a], None, "22030000").unwrap().p_is.as_deref(),
            Some("4.2")
        );
    }
}
