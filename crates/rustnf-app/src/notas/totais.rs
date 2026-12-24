// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os totais de uma lista de notas: quantas, quanto valem as autorizadas e quanto valem as canceladas, em decimal
//! exato (nunca `f64`), e a frase que a tela e a linha de comando mostram.
//!
//! A conta e' pura: recebe os registros do indice e nao le arquivo. A cancelada nunca entra na soma da autorizada.

use rustnf::nfe::Decimal;
pub use rustnf::texto::{plural, quantas};
use serde_json::{json, Value};

use super::nfe::{Registro as RegistroNfe, Situacao as SituacaoNfe};
use super::{Registro, Situacao};

/// Em qual soma a nota entra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Classe {
    /// A nota vale: soma no valor autorizado.
    Autorizada,
    /// A nota foi cancelada: soma no valor cancelado, nunca no autorizado.
    Cancelada,
    /// Nao entra em nenhuma soma; o motivo vai para a frase.
    Fora(Motivo),
}

/// Por que uma nota fica fora das somas. Cada tela so' fala do motivo que existe nela: a NFS-e so' tem a
/// substituida; a NF-e e a NFC-e, a denegada, a sem resposta e a inutilizada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motivo {
    Substituida,
    Denegada,
    SemResposta,
    Inutilizada,
}

impl Classe {
    /// NFS-e: a em analise fiscal ainda vale (o pedido de cancelamento aguarda decisao do fisco; o DANFSe a imprime sem
    /// marca, ver [`Situacao::para_danfse`]); a substituida foi trocada por outra nota, que carrega o valor.
    fn da_nfse(s: Situacao) -> Self {
        match s {
            Situacao::Autorizada | Situacao::AnaliseFiscal => Self::Autorizada,
            Situacao::Cancelada => Self::Cancelada,
            Situacao::Substituida => Self::Fora(Motivo::Substituida),
        }
    }

    /// NF-e e NFC-e: so' o uso autorizado vale; a denegada nao vale, a pendente e o EPEC ainda nao tem resposta.
    fn da_nfe(s: SituacaoNfe) -> Self {
        match s {
            SituacaoNfe::Autorizada => Self::Autorizada,
            SituacaoNfe::Cancelada => Self::Cancelada,
            SituacaoNfe::Denegada => Self::Fora(Motivo::Denegada),
            SituacaoNfe::Pendente | SituacaoNfe::Epec => Self::Fora(Motivo::SemResposta),
            SituacaoNfe::Inutilizada => Self::Fora(Motivo::Inutilizada),
        }
    }
}

/// Os totais de uma lista de notas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totais {
    /// Quantas notas ha na lista.
    pub notas: usize,
    /// Quantas estao autorizadas.
    pub autorizadas: usize,
    /// O valor das autorizadas.
    pub valor_autorizado: Decimal,
    /// Quantas estao canceladas.
    pub canceladas: usize,
    /// O valor das canceladas (separado: nunca entra no autorizado).
    pub valor_cancelado: Decimal,
    /// Quantas nao entram em soma nenhuma (substituidas, denegadas, sem resposta).
    pub fora_da_soma: usize,
    /// Das fora da soma: quantas foram substituidas (NFS-e).
    pub substituidas: usize,
    /// Das fora da soma: quantas foram denegadas.
    pub denegadas: usize,
    /// Das fora da soma: quantas ainda nao tem resposta (pendente ou EPEC).
    pub sem_resposta: usize,
    /// Das fora da soma: quantas foram inutilizadas.
    pub inutilizadas: usize,
    /// Quantas notas, de qualquer situacao, tem o valor ilegivel: ficam de fora das somas e sao contadas aqui.
    pub ilegiveis: usize,
}

impl Totais {
    /// O JSON dos totais: as contagens, os valores como texto decimal com 2 casas e ponto (`"3959.40"`) e a `frase`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let decimal = |v: Decimal| dinheiro(v).replace('.', "").replace(',', ".");
        json!({
            "notas": self.notas,
            "autorizadas": self.autorizadas,
            "valor_autorizado": decimal(self.valor_autorizado),
            "canceladas": self.canceladas,
            "valor_cancelado": decimal(self.valor_cancelado),
            "fora_da_soma": self.fora_da_soma,
            "substituidas": self.substituidas,
            "denegadas": self.denegadas,
            "sem_resposta": self.sem_resposta,
            "inutilizadas": self.inutilizadas,
            "ilegiveis": self.ilegiveis,
            "frase": self.frase(),
        })
    }

    fn somar(&mut self, classe: Classe, valor: &str) {
        self.notas += 1;
        let valor = Decimal::ler(valor.trim());
        match classe {
            Classe::Autorizada => self.autorizadas += 1,
            Classe::Cancelada => self.canceladas += 1,
            Classe::Fora(motivo) => {
                self.fora_da_soma += 1;
                *match motivo {
                    Motivo::Substituida => &mut self.substituidas,
                    Motivo::Denegada => &mut self.denegadas,
                    Motivo::SemResposta => &mut self.sem_resposta,
                    Motivo::Inutilizada => &mut self.inutilizadas,
                } += 1;
            }
        }
        let Some(valor) = valor else {
            self.ilegiveis += 1;
            return;
        };
        match classe {
            Classe::Autorizada => self.valor_autorizado = self.valor_autorizado.mais(valor),
            Classe::Cancelada => self.valor_cancelado = self.valor_cancelado.mais(valor),
            Classe::Fora(_) => {}
        }
    }

    /// Os totais das NFS-e de `registros`.
    #[must_use]
    pub fn da_nfse<'a>(registros: impl IntoIterator<Item = &'a Registro>) -> Self {
        let mut t = Self::default();
        for r in registros {
            t.somar(Classe::da_nfse(r.situacao), &r.valor_servico);
        }
        t
    }

    /// Os totais das NF-e ou das NFC-e de `registros`.
    #[must_use]
    pub fn da_nfe<'a>(registros: impl IntoIterator<Item = &'a RegistroNfe>) -> Self {
        let mut t = Self::default();
        for r in registros {
            t.somar(Classe::da_nfe(r.situacao), &r.valor);
        }
        t
    }

    /// A soma de dois totais (o pacote junta os tres modelos).
    #[must_use]
    pub fn mais(self, o: Self) -> Self {
        Self {
            notas: self.notas + o.notas,
            autorizadas: self.autorizadas + o.autorizadas,
            valor_autorizado: self.valor_autorizado.mais(o.valor_autorizado),
            canceladas: self.canceladas + o.canceladas,
            valor_cancelado: self.valor_cancelado.mais(o.valor_cancelado),
            fora_da_soma: self.fora_da_soma + o.fora_da_soma,
            substituidas: self.substituidas + o.substituidas,
            denegadas: self.denegadas + o.denegadas,
            sem_resposta: self.sem_resposta + o.sem_resposta,
            inutilizadas: self.inutilizadas + o.inutilizadas,
            ilegiveis: self.ilegiveis + o.ilegiveis,
        }
    }

    /// A frase das notas que valem (`self`) com as de teste a parte: a nota sem valor fiscal nunca entra na soma da outra.
    #[must_use]
    pub fn frase_com_teste(&self, teste: &Self) -> String {
        match (self.notas, teste.notas) {
            (_, 0) => self.frase(),
            (0, _) => format!("De teste, sem valor fiscal: {}", teste.frase()),
            (_, n) => format!("{} · {n} de teste fora da soma", self.frase()),
        }
    }

    /// A frase dos totais, numa linha: `12 notas · R$ 3.959,40 autorizadas · 1 cancelada (R$ 120,00)`. O que nao
    /// existe nao aparece (sem cancelada, a frase nao fala de cancelada).
    #[must_use]
    pub fn frase(&self) -> String {
        let mut partes = vec![quantas(self.notas, "nota", "notas")];
        if self.autorizadas > 0 {
            partes.push(format!(
                "R$ {} {}",
                dinheiro(self.valor_autorizado),
                plural(self.autorizadas, "autorizada", "autorizadas")
            ));
        }
        if self.canceladas > 0 {
            partes.push(format!(
                "{} (R$ {})",
                quantas(self.canceladas, "cancelada", "canceladas"),
                dinheiro(self.valor_cancelado)
            ));
        }
        if self.fora_da_soma > 0 {
            partes.push(format!("{} fora da soma", self.motivos_fora()));
        }
        if self.ilegiveis > 0 {
            partes.push(format!(
                "{} com valor ilegível, fora das somas",
                self.ilegiveis
            ));
        }
        partes.join(" · ")
    }
}

impl Totais {
    /// Os motivos das notas fora da soma, so' os que existem: `1 substituída`, `1 denegada e 2 sem resposta`.
    fn motivos_fora(&self) -> String {
        let mut partes: Vec<String> = [
            (self.substituidas, "substituída", "substituídas"),
            (self.denegadas, "denegada", "denegadas"),
            (self.sem_resposta, "sem resposta", "sem resposta"),
            (self.inutilizadas, "inutilizada", "inutilizadas"),
        ]
        .into_iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, um, varios)| quantas(n, um, varios))
        .collect();
        match partes.pop() {
            Some(ultima) if partes.is_empty() => ultima,
            Some(ultima) => format!("{} e {ultima}", partes.join(", ")),
            None => String::new(),
        }
    }
}

/// O decimal como dinheiro brasileiro: milhar com ponto, centavos com virgula e sempre 2 casas (`3.959,40`).
#[must_use]
pub fn dinheiro(valor: Decimal) -> String {
    let texto = valor.to_string();
    let (sinal, texto) = texto
        .strip_prefix('-')
        .map_or(("", texto.as_str()), |t| ("-", t));
    let (inteira, fracao) = texto.split_once('.').unwrap_or((texto, ""));
    let mut centavos = fracao.trim_end_matches('0').to_string();
    while centavos.len() < 2 {
        centavos.push('0');
    }
    let mut agrupada = String::new();
    for (i, c) in inteira.chars().enumerate() {
        if i > 0 && (inteira.len() - i) % 3 == 0 {
            agrupada.push('.');
        }
        agrupada.push(c);
    }
    format!("{sinal}{agrupada},{centavos}")
}
