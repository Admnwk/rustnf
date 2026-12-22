// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O guia da emissao na janela: a orientacao da biblioteca ([`rustnf::nfe::orientacao`]) para um retorno da SEFAZ (o
//! que houve, o que fazer e onde) e as datas dos proximos dias em que a nota conferida passa a ser recusada
//! ([`rustnf::nfe::montagem::previsao`]). Sem janela.

use chrono::NaiveDate;
use rustnf::nfe::montagem::{Mudanca, Recusa};
use rustnf::nfe::orientacao::{orientar, Passo};
use rustnf::nfe::vigencias::Ambiente;

/// Janela da previsao na conferencia, em dias (a mesma da CLI).
pub const DIAS_DA_PREVISAO: u32 = rustnf_app::nfe::DIAS_PADRAO;

/// A orientacao para um retorno da SEFAZ, como a tela mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiaSefaz {
    /// O que aconteceu com a nota; vazio quando a biblioteca so' tem a orientacao geral.
    pub o_que_houve: String,
    /// O que fazer; vazio quando a biblioteca so' tem a orientacao geral.
    pub o_que_fazer: String,
    /// Onde corrigir: o produto (`nItem`) e o campo, em palavras; vazio quando nao se sabe.
    pub onde: String,
    /// A regra do MOC ou da NT de onde vem a orientacao.
    pub regra: String,
    /// O passo seguinte.
    pub passo: Passo,
}

impl GuiaSefaz {
    /// A orientacao para o `cStat` e o motivo como a SEFAZ os escreveu. `None` quando a biblioteca so' tem a orientacao
    /// geral da classe e o motivo nao aponta produto: as frases da tela ja' dizem o mesmo.
    #[must_use]
    pub fn de(cstat: &str, motivo: &str) -> Option<Self> {
        let o = orientar(cstat, motivo);
        let onde = onde(o.campo.as_deref(), o.item);
        if o.especifica {
            Some(Self {
                o_que_houve: sem_comando(&o.o_que_houve),
                o_que_fazer: sem_comando(&o.o_que_fazer),
                onde,
                regra: o.regra,
                passo: o.passo,
            })
        } else if onde.is_empty() {
            None
        } else {
            Some(Self {
                o_que_houve: String::new(),
                o_que_fazer: String::new(),
                onde,
                regra: String::new(),
                passo: o.passo,
            })
        }
    }

    /// O caminho e' corrigir a nota e enviar de novo (o numero continua livre).
    #[must_use]
    pub fn corrige(&self) -> bool {
        self.passo == Passo::Corrigir
    }
}

/// O campo do leiaute em palavras de quem emite; o nome do leiaute quando a tela nao o conhece.
#[must_use]
pub fn rotulo_do_campo(campo: &str) -> String {
    match campo {
        "NCM" => "NCM do produto",
        "CFOP" => "CFOP do produto",
        "CST" => "situação tributária (CST) do produto",
        "CSOSN" => "situação tributária do Simples (CSOSN) do produto",
        "cEAN" => "código de barras (GTIN) do produto",
        "vDesc" => "desconto do produto",
        "dhEmi" => "data e hora de emissão",
        "dhCont" => "data e hora de entrada em contingência",
        "nNF" => "número da nota",
        "tpAmb" => "ambiente (produção ou homologação), nas Configurações",
        "cUF" => "UF do emitente, nas Configurações",
        "emit/CNPJ" => "CNPJ do emitente, nas Configurações",
        "dest" => "cliente",
        "dest/CPF" => "CPF do cliente",
        "CSC" => "código de segurança (CSC), nas Configurações da NFC-e",
        "card" => "pagamento com cartão",
        outro => outro,
    }
    .to_string()
}

fn onde(campo: Option<&str>, item: Option<u32>) -> String {
    let mut partes = Vec::new();
    if let Some(i) = item {
        partes.push(format!("produto {i}"));
    }
    if let Some(c) = campo.filter(|c| !c.is_empty()) {
        partes.push(rotulo_do_campo(c));
    }
    partes.join(", ")
}

/// Tira o comando da linha de comando que a tabela da biblioteca cita (`(no rustnf: ...)`): na janela o caminho e'
/// o botao.
fn sem_comando(texto: &str) -> String {
    let mut s = texto.to_string();
    while let Some(i) = s.find("(no rustnf") {
        let fim = s[i..].find(')').map_or(s.len(), |f| i + f + 1);
        let inicio = if s[..i].ends_with(' ') { i - 1 } else { i };
        s.replace_range(inicio..fim, "");
    }
    s.trim().to_string()
}

fn data(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn recusa(r: &Recusa) -> String {
    if r.cstat.is_empty() {
        r.texto.clone()
    } else {
        format!("{} (código {})", r.texto, r.cstat)
    }
}

/// As datas dos proximos dias em que a nota passa a ser recusada, uma frase por recusa nova, na ordem das datas. So'
/// as datas que afetam a nota; a recusa que deixa de existir nao aparece (a conferencia so' pede a previsao da nota
/// que ja' passa hoje). No fim, uma frase por ambiente em que uma recusa que ja' vinha da vespera parou a conferencia.
#[must_use]
pub fn avisos_da_previsao(mudancas: &[Mudanca]) -> Vec<String> {
    let mut v = Vec::new();
    for m in mudancas.iter().filter(|m| !m.novas.is_empty()) {
        let mut origem: Vec<String> = Vec::new();
        for r in &m.regras {
            if !origem.iter().any(|o| o == r.nt) {
                origem.push(r.nt.to_string());
            }
        }
        if m.virada_do_ano {
            origem.push("virada do ano".into());
        }
        if m.inicio_da_cobranca {
            origem.push("início da cobrança do IBS e da CBS".into());
        }
        let ambiente = no_ambiente(m.ambiente);
        for r in &m.novas {
            v.push(format!(
                "A partir de {}, {ambiente}, esta nota passa a ser recusada: {}. Emita antes dessa data ou ajuste a nota. Origem: {}.",
                data(m.dia),
                recusa(r),
                origem.join("; ")
            ));
        }
    }
    for ambiente in [Ambiente::Producao, Ambiente::Homologacao] {
        if mudancas
            .iter()
            .any(|m| m.parcial && !m.afeta() && m.ambiente == ambiente)
        {
            v.push(format!(
                "A conferência das próximas datas {} parou antes do fim numa das datas, por uma recusa que já vinha da véspera: as regras seguintes não foram vistas.",
                no_ambiente(ambiente)
            ));
        }
    }
    v
}

fn no_ambiente(a: Ambiente) -> &'static str {
    match a {
        Ambiente::Producao => "em produção",
        Ambiente::Homologacao => "em homologação",
    }
}

#[cfg(test)]
mod testes;
