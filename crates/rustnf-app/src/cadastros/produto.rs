// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de PRODUTO: a mercadoria da NF-e e da NFC-e. O item do pedido diz `"produto": "cafe"` e a quantidade, e o
//! cadastro completa o codigo, a descricao, o NCM, o CFOP, a unidade, o valor unitario e os grupos de ICMS, PIS e
//! COFINS.
//!
//! # O que o cadastro NAO faz
//!
//! Nenhum valor de imposto e' calculado aqui: a base, o valor do ICMS e o do PIS e da COFINS dependem do item (desconto,
//! frete, seguro, outras despesas) e da operacao, e vao no pedido como sempre foram. O cadastro guarda o que e' do
//! PRODUTO: os codigos (CST ou CSOSN, origem) e as aliquotas padrao. Um grupo que o item traz e' do item inteiro: o
//! cadastro nao mistura o seu grupo com o do pedido. O CFOP do cadastro vale como esta: a venda para outra UF pede o CFOP
//! do item (a conferencia recusa o CFOP que nao casa com o destino). O ICMS pode guardar so' a origem da mercadoria
//! (sem o CST): ela completa o grupo `icms` que o item traz sem `orig`, e nunca cria o grupo.

use rustnf::nfe::montagem::conferir_gtin;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::item::Item;
use super::texto::{apelido, bool_flexivel, chave_normal, decimal, digitos, livre, u8_flexivel};

/// CST do ICMS do regime normal (tabela B do Anexo do Convenio s/n de 1970, com os CST 02, 15, 53 e 61 do monofasico).
const CST_ICMS: [&str; 15] = [
    "00", "02", "10", "15", "20", "30", "40", "41", "50", "51", "53", "60", "61", "70", "90",
];
/// CSOSN do Simples Nacional.
const CSOSN: [&str; 10] = [
    "101", "102", "103", "201", "202", "203", "300", "400", "500", "900",
];

/// O CST do PIS e da COFINS: 01 a 09, 49 a 56, 60 a 67, 70 a 75, 98 e 99.
fn cst_pis_cofins_valido(cst: &str) -> bool {
    cst.len() == 2
        && cst
            .parse::<u8>()
            .is_ok_and(|n| matches!(n, 1..=9 | 49..=56 | 60..=67 | 70..=75 | 98 | 99))
}

/// Um percentual de 0 a 100 com ate 4 casas.
fn percentual(texto: &str, o_que: &str) -> Result<String, String> {
    if texto.trim().is_empty() {
        return Ok(String::new());
    }
    let p = decimal(texto, o_que, 4)?;
    let inteiro: u64 = p
        .split('.')
        .next()
        .unwrap_or("")
        .parse()
        .unwrap_or(u64::MAX);
    let fracao_zero = p
        .split('.')
        .nth(1)
        .is_none_or(|f| f.bytes().all(|b| b == b'0'));
    if inteiro > 100 || (inteiro == 100 && !fracao_zero) {
        return Err(format!("{o_que}: um percentual de 0 a 100"));
    }
    Ok(p)
}

/// O ICMS do produto: o CST (regime normal) ou o CSOSN (Simples), a origem e, se quiser, a aliquota padrao. Sem o
/// codigo, so' a origem (a do produto importado, por exemplo) e nenhuma aliquota.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IcmsDoProduto {
    /// CST (2 digitos) ou CSOSN (3 digitos), o mesmo `icms.codigo` do pedido. Vazio: o grupo guarda so' a origem.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codigo: String,
    /// Origem da mercadoria (`orig`), 0 a 8. Sem ela, 0 (nacional), como no pedido.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "u8_flexivel"
    )]
    pub orig: Option<u8>,
    /// Aliquota do ICMS em percentual (`p_icms`), quando o CST a leva.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub p_icms: String,
}

impl IcmsDoProduto {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self) -> Result<(), String> {
        let c = self.codigo.trim().to_string();
        if c.is_empty() {
            if self.orig.is_none() || !self.p_icms.trim().is_empty() {
                return Err(
                    "icms.codigo: informe o CST ou o CSOSN (sem ele, o grupo guarda so' a origem, icms.orig)".into(),
                );
            }
        } else if !(CST_ICMS.contains(&c.as_str()) || CSOSN.contains(&c.as_str())) {
            return Err(
                "icms.codigo: informe o CST (2 digitos, regime normal) ou o CSOSN (3 digitos, Simples Nacional)".into(),
            );
        }
        self.codigo = c;
        if self.orig.is_some_and(|o| o > 8) {
            return Err("icms.orig: a origem da mercadoria vai de 0 a 8".into());
        }
        self.p_icms = percentual(&self.p_icms, "icms.p_icms")?;
        Ok(())
    }

    fn para_pedido(&self) -> Value {
        let mut m = Map::new();
        m.insert("codigo".into(), json!(self.codigo));
        if let Some(o) = self.orig {
            m.insert("orig".into(), json!(o));
        }
        if !self.p_icms.is_empty() {
            m.insert("p_icms".into(), json!(self.p_icms));
        }
        Value::Object(m)
    }
}

/// O PIS ou a COFINS do produto: o CST e, se quiser, a aliquota padrao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PisCofinsDoProduto {
    /// CST (2 digitos).
    pub cst: String,
    /// Aliquota em percentual (`aliquota`), quando o CST a leva.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub aliquota: String,
}

impl PisCofinsDoProduto {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self, o_que: &str) -> Result<(), String> {
        let c = self.cst.trim().to_string();
        if !cst_pis_cofins_valido(&c) {
            return Err(format!(
                "{o_que}.cst: informe o CST de 2 digitos (01 a 09, 49 a 56, 60 a 67, 70 a 75, 98 ou 99)"
            ));
        }
        self.cst = c;
        self.aliquota = percentual(&self.aliquota, &format!("{o_que}.aliquota"))?;
        Ok(())
    }

    fn para_pedido(&self) -> Value {
        let mut m = Map::new();
        m.insert("cst".into(), json!(self.cst));
        if !self.aliquota.is_empty() {
            m.insert("aliquota".into(), json!(self.aliquota));
        }
        Value::Object(m)
    }
}

/// A classificacao do IBS/CBS do produto: o CST e o `cClassTrib`. A base (`vbc`) e' do item.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IbsCbsDoProduto {
    /// CST do IBS/CBS (3 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cst: String,
    /// Classificacao tributaria (`cClassTrib`, 6 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cclass_trib: String,
}

impl IbsCbsDoProduto {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self) -> Result<(), String> {
        for (campo, o_que, tamanho) in [
            (&mut self.cst, "ibscbs.cst", 3),
            (&mut self.cclass_trib, "ibscbs.cclass_trib", 6),
        ] {
            let d = digitos(campo);
            if d.len() != tamanho || d.len() != campo.trim().len() {
                return Err(format!("{o_que}: informe {tamanho} digitos"));
            }
            *campo = d;
        }
        if !self.cclass_trib.starts_with(&self.cst) {
            return Err("ibscbs.cclass_trib: os 3 primeiros digitos sao o CST".into());
        }
        Ok(())
    }
}

/// O Imposto Seletivo do produto (NT 2026.013): a classificacao e o que nao muda de uma venda para outra. A base e a
/// quantidade tributavel sao do item. O CSTIS sao os 3 primeiros digitos da classificacao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SeletivoDoProduto {
    /// `cClassTribIS` (6 digitos): 410003 para quem revende o produto ja' tributado, 000001 na primeira venda.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cclass_trib_is: String,
    /// `pAlcool`: teor alcoolico em percentual, com ate 1 casa (bebidas).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub p_alcool: String,
    /// `pIS`, so' onde a tabela oficial nao traz a aliquota (veiculos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub p_is: String,
    /// `vTotalAlcoolFornecido`: litros de alcool do ano anterior (pequeno produtor, 200013 a 200015).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub litros_alcool: String,
    /// `cClassTribRegIS`: como seria sem a suspensao (classificacoes 550).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cclass_trib_is_reg: String,
}

impl SeletivoDoProduto {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self) -> Result<(), String> {
        for (campo, o_que, obrigatorio) in [
            (&mut self.cclass_trib_is, "seletivo.cclass_trib_is", true),
            (
                &mut self.cclass_trib_is_reg,
                "seletivo.cclass_trib_is_reg",
                false,
            ),
        ] {
            let c = campo.trim().to_string();
            let vazio_que_pode = c.is_empty() && !obrigatorio;
            if !vazio_que_pode && (c.len() != 6 || !c.bytes().all(|b| b.is_ascii_digit())) {
                return Err(format!("{o_que}: informe 6 digitos"));
            }
            *campo = c;
        }
        self.p_is = percentual(&self.p_is, "seletivo.p_is")?;
        self.p_alcool = percentual(&self.p_alcool, "seletivo.p_alcool")?;
        if self
            .p_alcool
            .split_once('.')
            .is_some_and(|(_, f)| f.len() > 1)
        {
            return Err("seletivo.p_alcool: no maximo 1 casa decimal".into());
        }
        if self.litros_alcool.trim().is_empty() {
            self.litros_alcool.clear();
        } else {
            self.litros_alcool = decimal(&self.litros_alcool, "seletivo.litros_alcool", 2)?;
        }
        Ok(())
    }

    /// Completa o grupo que o item traz SEM classificacao: a do cadastro e o que vem com ela. O item que ja' diz a
    /// classificacao fica como veio (o teor de uma classificacao tributada seria recusado na 410003).
    fn completar(&self, destino: &mut Map<String, Value>) {
        if destino.contains_key("cst") || destino.contains_key("cclass_trib_is") {
            return;
        }
        // CALADO-OK: o cadastro so' guarda classificacao de 6 digitos; menos que isso, a montagem da nota recusa o CST
        let cst = |c: &str| c.get(..3).unwrap_or_default().to_string();
        destino.insert("cst".into(), json!(cst(&self.cclass_trib_is)));
        destino.insert("cclass_trib_is".into(), json!(self.cclass_trib_is));
        if !self.cclass_trib_is_reg.is_empty() {
            destino
                .entry("cst_reg")
                .or_insert_with(|| json!(cst(&self.cclass_trib_is_reg)));
        }
        for (chave, valor) in [
            ("cclass_trib_is_reg", &self.cclass_trib_is_reg),
            ("p_alcool", &self.p_alcool),
            ("p_is", &self.p_is),
            ("litros_alcool", &self.litros_alcool),
        ] {
            if !valor.is_empty() {
                destino.entry(chave).or_insert_with(|| json!(valor));
            }
        }
    }
}

/// Um produto. Os campos vazios ficam fora do JSON. Os nomes sao os do item do pedido da NF-e (`itens[]`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Produto {
    /// Codigo do produto (`cProd`): e' com ele que se pede o item. Unico, sem diferenca de maiusculas e de acentos.
    pub codigo: String,
    /// Descricao (`xProd`).
    pub descricao: String,
    /// NCM, 8 digitos (2 digitos, `00`, para o que nao e' mercadoria).
    pub ncm: String,
    /// CFOP padrao (4 digitos). Sem ele, o item do pedido informa.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cfop: String,
    /// O produto e' de fabricacao propria (sim) ou comprado para revender (nao, o padrao). So' a janela usa: com ele ela
    /// escolhe o CFOP da venda pelo destino (5101/6101 contra 5102/6102) quando o cadastro nao fixa o `cfop`. Na linha de
    /// comando, na API e no MCP o item (ou o `cfop` do cadastro) informa o CFOP, como sempre.
    #[serde(
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "bool_flexivel"
    )]
    pub producao_propria: bool,
    /// Unidade comercial (`uCom`, ate 6 caracteres).
    pub unidade: String,
    /// Valor unitario padrao (`vUnCom`, ate 10 casas), quando o item nao traz.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub valor_unitario: String,
    /// GTIN (`cEAN`): 8, 12, 13 ou 14 digitos, ou vazio para `SEM GTIN`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gtin: String,
    /// CEST, 7 digitos (mercadoria com substituicao tributaria).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cest: String,
    /// Codigo do beneficio fiscal da UF (`cBenef`, 8 ou 10 caracteres).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cbenef: String,
    /// `EXTIPI` (2 ou 3 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extipi: String,
    /// O ICMS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icms: Option<IcmsDoProduto>,
    /// O PIS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pis: Option<PisCofinsDoProduto>,
    /// A COFINS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cofins: Option<PisCofinsDoProduto>,
    /// A classificacao do IBS/CBS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ibscbs: Option<IbsCbsDoProduto>,
    /// O Imposto Seletivo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seletivo: Option<SeletivoDoProduto>,
}

impl Produto {
    /// Completa um item do pedido (so' o que falta: o que o item traz vale). Os campos simples entram um a um; os grupos
    /// `icms`, `pis` e `cofins` entram inteiros quando o item nao os traz (o grupo do item e' do item); o `ibscbs` so'
    /// completa o CST e o `cClassTrib` do grupo que o item ja traz sem eles (a base do IBS/CBS e' do item, e o cadastro
    /// nao a inventa), e o `seletivo`, do mesmo modo, o grupo que o item traz sem a classificacao.
    pub fn completar(&self, item: &mut Map<String, Value>) {
        use crate::config::completar;
        for (chave, valor) in [
            ("codigo", &self.codigo),
            ("descricao", &self.descricao),
            ("ncm", &self.ncm),
            ("cfop", &self.cfop),
            ("unidade", &self.unidade),
            ("valor_unitario", &self.valor_unitario),
            ("gtin", &self.gtin),
            ("cest", &self.cest),
            ("cbenef", &self.cbenef),
            ("extipi", &self.extipi),
        ] {
            // o preco da etiqueta fica no lugar do preco do cadastro: os dois juntos recusam o pedido
            let informado = |v: &Value| !v.is_null() && v.as_str().is_none_or(|t| !t.is_empty());
            if chave == "valor_unitario" && item.get("preco_etiqueta").is_some_and(informado) {
                continue;
            }
            if !valor.is_empty() {
                completar(item, chave, json!(valor));
            }
        }
        let grupos = [
            (
                "icms",
                self.icms
                    .as_ref()
                    .filter(|g| !g.codigo.is_empty())
                    .map(IcmsDoProduto::para_pedido),
            ),
            (
                "pis",
                self.pis.as_ref().map(PisCofinsDoProduto::para_pedido),
            ),
            (
                "cofins",
                self.cofins.as_ref().map(PisCofinsDoProduto::para_pedido),
            ),
        ];
        for (chave, grupo) in grupos {
            if let Some(g) = grupo {
                completar(item, chave, g);
            }
        }
        // so' a origem: completa o grupo que o item traz sem ela, nunca cria o grupo
        if let (
            Some(IcmsDoProduto {
                codigo,
                orig: Some(o),
                ..
            }),
            Some(Value::Object(destino)),
        ) = (&self.icms, item.get_mut("icms"))
        {
            if codigo.is_empty() && !destino.contains_key("orig") {
                destino.insert("orig".into(), json!(o));
            }
        }
        if let (Some(g), Some(Value::Object(destino))) = (&self.ibscbs, item.get_mut("ibscbs")) {
            if !destino.contains_key("cst") && !destino.contains_key("cclass_trib") {
                destino.insert("cst".into(), json!(g.cst));
                destino.insert("cclass_trib".into(), json!(g.cclass_trib));
            }
        }
        if let (Some(g), Some(Value::Object(destino))) = (&self.seletivo, item.get_mut("seletivo"))
        {
            g.completar(destino);
        }
    }
}

impl Item for Produto {
    const ARQUIVO: &'static str = "produtos.json";
    const LISTA: &'static str = "produtos";
    const ROTULO: &'static str = "produto";
    const ROTULO_DA_CHAVE: &'static str = "codigo";
    const COLUNAS: &'static [&'static str] = &[
        "codigo",
        "descricao",
        "ncm",
        "cfop",
        "unidade",
        "valor_unitario",
        "gtin",
        "cest",
        "cbenef",
        "extipi",
        "icms.codigo",
        "icms.orig",
        "icms.p_icms",
        "pis.cst",
        "pis.aliquota",
        "cofins.cst",
        "cofins.aliquota",
        "ibscbs.cst",
        "ibscbs.cclass_trib",
        "producao_propria",
        "seletivo.cclass_trib_is",
        "seletivo.p_alcool",
        "seletivo.p_is",
        "seletivo.litros_alcool",
        "seletivo.cclass_trib_is_reg",
    ];

    fn chave(&self) -> &str {
        &self.codigo
    }

    fn normalizar(&mut self) -> Result<(), String> {
        self.codigo = apelido(&self.codigo, "codigo")?;
        self.descricao = livre(&self.descricao, "descricao", 120)?;
        if self.descricao.is_empty() {
            return Err("descricao: obrigatoria".into());
        }
        let ncm = digitos(&self.ncm);
        if !matches!(ncm.len(), 2 | 8)
            || self
                .ncm
                .chars()
                .any(|c| !(c.is_ascii_digit() || c == '.' || c == ' '))
        {
            return Err("ncm: informe o NCM, 8 digitos (00 para o que nao e' mercadoria)".into());
        }
        self.ncm = ncm;
        if !self.cfop.trim().is_empty() {
            let c = digitos(&self.cfop);
            if c.len() != 4
                || c.len() != self.cfop.trim().replace('.', "").len()
                || !matches!(c.as_bytes()[0], b'1'..=b'3' | b'5'..=b'7')
            {
                return Err("cfop: informe o CFOP, 4 digitos (5102, 6102, ...)".into());
            }
            self.cfop = c;
        } else {
            self.cfop.clear();
        }
        self.unidade = self.unidade.trim().to_uppercase();
        if self.unidade.is_empty() || self.unidade.chars().count() > 6 {
            return Err(
                "unidade: informe a unidade comercial (UN, KG, CX...), ate 6 caracteres".into(),
            );
        }
        self.unidade = livre(&self.unidade, "unidade", 6)?;
        if !self.valor_unitario.trim().is_empty() {
            self.valor_unitario = decimal(&self.valor_unitario, "valor_unitario", 10)?;
        } else {
            self.valor_unitario.clear();
        }
        let gtin = self.gtin.trim().to_uppercase();
        if gtin.is_empty() || gtin == "SEM GTIN" {
            self.gtin.clear();
        } else {
            conferir_gtin(&gtin).map_err(|m| format!("gtin: {m}"))?;
            self.gtin = gtin;
        }
        if !self.cest.trim().is_empty() {
            let c = digitos(&self.cest);
            if c.len() != 7 || self.cest.chars().any(|x| !(x.is_ascii_digit() || x == '.')) {
                return Err("cest: informe o CEST, 7 digitos".into());
            }
            self.cest = c;
        } else {
            self.cest.clear();
        }
        self.cbenef = self.cbenef.trim().to_uppercase();
        if !self.cbenef.is_empty()
            && (!matches!(self.cbenef.len(), 8 | 10)
                || !self.cbenef.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err("cbenef: o codigo do beneficio fiscal tem 8 ou 10 caracteres".into());
        }
        self.extipi = self.extipi.trim().to_string();
        if !self.extipi.is_empty()
            && (!matches!(self.extipi.len(), 2 | 3)
                || !self.extipi.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err("extipi: informe 2 ou 3 digitos".into());
        }
        if let Some(g) = &mut self.icms {
            if g.vazio() {
                self.icms = None;
            } else {
                g.normalizar()?;
            }
        }
        for (grupo, o_que) in [(&mut self.pis, "pis"), (&mut self.cofins, "cofins")] {
            if grupo.as_ref().is_some_and(PisCofinsDoProduto::vazio) {
                *grupo = None;
            } else if let Some(g) = grupo {
                g.normalizar(o_que)?;
            }
        }
        if self.ibscbs.as_ref().is_some_and(IbsCbsDoProduto::vazio) {
            self.ibscbs = None;
        } else if let Some(g) = &mut self.ibscbs {
            g.normalizar()?;
        }
        if self.seletivo.as_ref().is_some_and(SeletivoDoProduto::vazio) {
            self.seletivo = None;
        } else if let Some(g) = &mut self.seletivo {
            g.normalizar()?;
        }
        Ok(())
    }

    fn nome(&self) -> &str {
        &self.descricao
    }

    fn texto_de_busca(&self) -> String {
        chave_normal(&format!(
            "{} {} {} {}",
            self.codigo, self.descricao, self.ncm, self.gtin
        ))
    }

    fn resumo(&self) -> Value {
        let mut r = json!({
            "codigo": self.codigo,
            "descricao": self.descricao,
            "ncm": self.ncm,
            "unidade": self.unidade,
        });
        if !self.valor_unitario.is_empty() {
            r["valor_unitario"] = json!(self.valor_unitario);
        }
        r
    }

    fn linha(&self) -> Vec<String> {
        vec![
            self.codigo.clone(),
            self.descricao.clone(),
            self.ncm.clone(),
            self.unidade.clone(),
            self.valor_unitario.clone(),
        ]
    }

    fn descricao_curta(&self) -> String {
        format!("{} ({})", self.codigo, self.descricao)
    }

    fn mostrar_usado(&self) -> Value {
        json!({"codigo": self.codigo, "descricao": self.descricao})
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn produto() -> Produto {
        Produto {
            codigo: "Cafe".into(),
            descricao: "Cafe torrado 500g".into(),
            ncm: "0901.21.00".into(),
            unidade: "un".into(),
            ..Produto::default()
        }
    }

    #[test]
    fn normaliza_os_codigos() {
        let mut p = produto();
        p.cfop = "5.102".into();
        p.valor_unitario = "15,90".into();
        p.gtin = "7891000100103".into();
        p.cest = "17.099.00".into();
        p.icms = Some(IcmsDoProduto {
            codigo: " 102 ".into(),
            orig: Some(0),
            p_icms: String::new(),
        });
        p.pis = Some(PisCofinsDoProduto {
            cst: "49".into(),
            aliquota: String::new(),
        });
        p.normalizar().unwrap();
        assert_eq!(
            (
                p.ncm.as_str(),
                p.cfop.as_str(),
                p.unidade.as_str(),
                p.valor_unitario.as_str(),
                p.cest.as_str(),
            ),
            ("09012100", "5102", "UN", "15.90", "1709900")
        );
        assert_eq!(p.icms.as_ref().unwrap().codigo, "102");
        // o limite do percentual: 100 passa, 100,0001 nao
        for (aliquota, passa) in [("100", true), ("100,0000", true), ("100,0001", false)] {
            let mut g = PisCofinsDoProduto {
                cst: "01".into(),
                aliquota: aliquota.into(),
            };
            assert_eq!(g.normalizar("pis").is_ok(), passa, "{aliquota}");
        }
    }

    #[test]
    fn campo_vazio_fica_fora_do_json() {
        let mut p = produto();
        p.gtin = "SEM GTIN".into();
        p.icms = Some(IcmsDoProduto::default());
        p.pis = Some(PisCofinsDoProduto::default());
        p.ibscbs = Some(IbsCbsDoProduto::default());
        p.normalizar().unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"codigo": "Cafe", "descricao": "Cafe torrado 500g", "ncm": "09012100", "unidade": "UN"})
        );
    }

    #[test]
    fn recusa_o_que_nao_confere() {
        for mudar in [
            |p: &mut Produto| p.descricao = " ".into(),
            |p: &mut Produto| p.descricao = "x".repeat(121),
            |p: &mut Produto| p.ncm = "0901".into(),
            |p: &mut Produto| p.ncm = "0901210A".into(),
            |p: &mut Produto| p.cfop = "4102".into(),
            |p: &mut Produto| p.cfop = "510".into(),
            |p: &mut Produto| p.unidade = " ".into(),
            |p: &mut Produto| p.unidade = "UNIDADE".into(),
            |p: &mut Produto| p.valor_unitario = "-1".into(),
            |p: &mut Produto| p.gtin = "7891000100104".into(),
            |p: &mut Produto| p.cest = "123".into(),
            |p: &mut Produto| p.cbenef = "SP123".into(),
            |p: &mut Produto| p.extipi = "1".into(),
            |p: &mut Produto| p.codigo = "a/b".into(),
            |p: &mut Produto| {
                p.icms = Some(IcmsDoProduto {
                    codigo: "01".into(),
                    ..IcmsDoProduto::default()
                });
            },
            |p: &mut Produto| {
                p.icms = Some(IcmsDoProduto {
                    codigo: "00".into(),
                    orig: Some(9),
                    ..IcmsDoProduto::default()
                });
            },
            |p: &mut Produto| {
                p.icms = Some(IcmsDoProduto {
                    codigo: "00".into(),
                    p_icms: "101".into(),
                    ..IcmsDoProduto::default()
                });
            },
            |p: &mut Produto| {
                p.pis = Some(PisCofinsDoProduto {
                    cst: "10".into(),
                    ..PisCofinsDoProduto::default()
                });
            },
            |p: &mut Produto| {
                p.cofins = Some(PisCofinsDoProduto {
                    cst: "01".into(),
                    aliquota: "7,60001".into(),
                });
            },
            |p: &mut Produto| {
                p.ibscbs = Some(IbsCbsDoProduto {
                    cst: "000".into(),
                    cclass_trib: "200001".into(),
                });
            },
        ] {
            let mut p = produto();
            mudar(&mut p);
            assert!(p.normalizar().is_err(), "{p:?}");
        }
    }

    #[test]
    fn completa_so_o_que_o_item_nao_traz() {
        let mut p = produto();
        p.cfop = "5102".into();
        p.valor_unitario = "15.90".into();
        p.icms = Some(IcmsDoProduto {
            codigo: "00".into(),
            orig: Some(0),
            p_icms: "18".into(),
        });
        p.pis = Some(PisCofinsDoProduto {
            cst: "01".into(),
            aliquota: "1.65".into(),
        });
        p.cofins = Some(PisCofinsDoProduto {
            cst: "01".into(),
            aliquota: "7.6".into(),
        });
        p.ibscbs = Some(IbsCbsDoProduto {
            cst: "000".into(),
            cclass_trib: "000001".into(),
        });
        p.normalizar().unwrap();
        let mut item = json!({
            "quantidade": "2",
            "valor_unitario": "14.00",
            "cfop": "6102",
            "icms": {"codigo": "40"},
            "ibscbs": {"vbc": "28.00"}
        });
        p.completar(item.as_object_mut().unwrap());
        assert_eq!(item["valor_unitario"], "14.00");
        // o campo vazio e' campo que nao veio: vale o preco do cadastro
        let mut vazio = json!({"quantidade": "2", "preco_etiqueta": ""});
        p.completar(vazio.as_object_mut().unwrap());
        assert_eq!(vazio["valor_unitario"], json!(p.valor_unitario));
        assert!(!p.valor_unitario.is_empty());
        // com o preco da etiqueta, o do cadastro nao entra
        let mut pela_etiqueta = json!({"quantidade": "2", "preco_etiqueta": "14.00"});
        p.completar(pela_etiqueta.as_object_mut().unwrap());
        assert!(
            pela_etiqueta.get("valor_unitario").is_none(),
            "{pela_etiqueta}"
        );
        assert_eq!(pela_etiqueta["codigo"], json!(p.codigo));
        assert_eq!(item["cfop"], "6102");
        assert_eq!(item["icms"], json!({"codigo": "40"}));
        assert_eq!(item["pis"], json!({"cst": "01", "aliquota": "1.65"}));
        assert_eq!(item["cofins"], json!({"cst": "01", "aliquota": "7.6"}));
        assert_eq!(
            item["ibscbs"],
            json!({"vbc": "28.00", "cst": "000", "cclass_trib": "000001"})
        );
        assert_eq!(item["codigo"], "Cafe");
        assert_eq!(item["ncm"], "09012100");
        assert_eq!(item["unidade"], "UN");
        assert!(item.get("gtin").is_none());
    }

    #[test]
    fn icms_so_com_a_origem_completa_o_grupo_do_item_e_nunca_o_cria() {
        let mut p = produto();
        p.icms = Some(IcmsDoProduto {
            codigo: " ".into(),
            orig: Some(1),
            p_icms: String::new(),
        });
        p.normalizar().unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap()["icms"],
            json!({"orig": 1}),
            "sem codigo, o JSON guarda so' a origem"
        );
        let mut sem = json!({"quantidade": "1"});
        p.completar(sem.as_object_mut().unwrap());
        assert!(sem.get("icms").is_none(), "o grupo do item nao se cria");
        let mut com = json!({"icms": {"codigo": "102"}});
        p.completar(com.as_object_mut().unwrap());
        assert_eq!(com["icms"], json!({"codigo": "102", "orig": 1}));
        let mut com_orig = json!({"icms": {"codigo": "102", "orig": 0}});
        p.completar(com_orig.as_object_mut().unwrap());
        assert_eq!(com_orig["icms"], json!({"codigo": "102", "orig": 0}));
        // sem codigo, a aliquota nao tem a que se referir; e sem a origem nao sobra nada a guardar
        for g in [
            IcmsDoProduto {
                codigo: String::new(),
                orig: Some(0),
                p_icms: "18".into(),
            },
            IcmsDoProduto {
                codigo: String::new(),
                orig: None,
                p_icms: "18".into(),
            },
        ] {
            let mut p = produto();
            p.icms = Some(g);
            assert!(p.normalizar().unwrap_err().starts_with("icms.codigo"));
        }
    }

    #[test]
    fn producao_propria_le_sim_e_nao_do_json_e_do_csv() {
        for (valor, esperado) in [
            (json!(true), Some(true)),
            (json!(false), Some(false)),
            (json!("sim"), Some(true)),
            (json!("Não"), Some(false)),
            (json!("TRUE"), Some(true)),
            (json!("1"), Some(true)),
            (json!(""), Some(false)),
            (json!("talvez"), None),
            (json!(2), None),
        ] {
            let lido = serde_json::from_value::<Produto>(json!({
                "codigo": "x", "descricao": "x", "ncm": "00", "unidade": "UN", "producao_propria": valor
            }));
            assert_eq!(lido.ok().map(|p| p.producao_propria), esperado, "{valor}");
        }
        let mut p = produto();
        p.normalizar().unwrap();
        assert!(serde_json::to_value(&p)
            .unwrap()
            .get("producao_propria")
            .is_none());
        p.producao_propria = true;
        assert_eq!(serde_json::to_value(&p).unwrap()["producao_propria"], true);
        // a linha de comando nao usa: o item fica como estava
        let mut item = json!({"quantidade": "1"});
        p.completar(item.as_object_mut().unwrap());
        assert!(item.get("producao_propria").is_none());
    }

    #[test]
    fn ibscbs_do_item_nao_se_mistura_e_nao_se_cria() {
        let mut p = produto();
        p.ibscbs = Some(IbsCbsDoProduto {
            cst: "000".into(),
            cclass_trib: "000001".into(),
        });
        p.normalizar().unwrap();
        let mut sem = json!({"quantidade": "1"});
        p.completar(sem.as_object_mut().unwrap());
        assert!(sem.get("ibscbs").is_none());
        let mut com = json!({"ibscbs": {"vbc": "1", "cst": "200"}});
        p.completar(com.as_object_mut().unwrap());
        assert_eq!(com["ibscbs"], json!({"vbc": "1", "cst": "200"}));
    }

    /// O Imposto Seletivo do cadastro completa o grupo que o item traz sem a classificacao; nunca cria o grupo nem mistura
    /// o teor do cadastro com a classificacao que o item ja' diz.
    #[test]
    fn o_seletivo_completa_o_grupo_sem_classificacao() {
        let mut p = produto();
        p.seletivo = Some(SeletivoDoProduto {
            cclass_trib_is: " 000001 ".into(),
            p_alcool: "5,0".into(),
            ..SeletivoDoProduto::default()
        });
        p.normalizar().unwrap();
        let completo = |item: Value| {
            let Value::Object(mut m) = item else { panic!() };
            p.completar(&mut m);
            m.get("seletivo").cloned()
        };
        assert_eq!(completo(json!({})), None);
        assert_eq!(
            completo(json!({"seletivo": {"base": "10.00"}})),
            Some(
                json!({"base": "10.00", "cst": "000", "cclass_trib_is": "000001", "p_alcool": "5.0"})
            )
        );
        let do_item = json!({"cst": "410", "cclass_trib_is": "410003"});
        assert_eq!(
            completo(json!({"seletivo": do_item.clone()})),
            Some(do_item)
        );
        let com = |g: SeletivoDoProduto| {
            let mut p = produto();
            p.seletivo = Some(g);
            p.normalizar().map(|()| p.seletivo)
        };
        assert_eq!(com(SeletivoDoProduto::default()), Ok(None));
        for ruim in [
            SeletivoDoProduto {
                p_alcool: "5".into(),
                ..SeletivoDoProduto::default()
            },
            SeletivoDoProduto {
                cclass_trib_is: "41000".into(),
                ..SeletivoDoProduto::default()
            },
            SeletivoDoProduto {
                cclass_trib_is: "000001".into(),
                p_alcool: "5,25".into(),
                ..SeletivoDoProduto::default()
            },
            SeletivoDoProduto {
                cclass_trib_is: "550001".into(),
                cclass_trib_is_reg: "1".into(),
                ..SeletivoDoProduto::default()
            },
        ] {
            assert!(com(ruim.clone()).is_err(), "{ruim:?}");
        }
    }
}
