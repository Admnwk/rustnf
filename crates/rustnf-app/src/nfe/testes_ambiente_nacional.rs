// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A distribuicao de DF-e de teste COM ESTADO (NT 2014.002 v1.02d): a fila de NSU da empresa, a nota completa que so' sai a
//! quem manifestou, a espera de uma hora depois do fim da fila e o bloqueio (656) de quem pede antes dela.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use super::testes_comuns::entre;
use super::testes_dfe::{doc_zip, doc_zip_bruto, res_evento, res_nfe, ret_dist};

/// Quantos documentos vao em cada lote: poucos, para a fila ter mais de um.
const POR_LOTE: usize = 2;
const HORA: i64 = 3600;

/// Como o documento sai no lote. Pedido sozinho (`consNSU`), ele sai sempre inteiro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoLote {
    Inteiro,
    /// O lote pula o NSU dele.
    Pulado,
    /// O conteudo nao abre.
    Ilegivel,
}

#[derive(Debug, Clone)]
struct NaFila {
    chave: String,
    esquema: &'static str,
    xml: String,
    no_lote: NoLote,
}

/// O que o Ambiente Nacional tem para a empresa.
#[derive(Debug, Clone, Default)]
pub(super) struct Nacional {
    /// O NSU de cada um e' a posicao, a partir de 1.
    fila: Vec<NaFila>,
    /// O `procNFe` de cada nota e se a manifestacao ja o liberou.
    notas: BTreeMap<String, (String, bool)>,
    pub(super) relogio: Arc<AtomicI64>,
    /// Antes desta hora a distribuicao e' consumo indevido.
    livre_em: i64,
    /// Antes desta hora qualquer consulta e' consumo indevido.
    bloqueada_ate: i64,
    /// A proxima consulta de um NSU ou de uma chave responde 656: o limite de consultas por hora acabou.
    pub(super) no_limite: bool,
}

impl Nacional {
    fn por(&mut self, chave: &str, esquema: &'static str, xml: String, no_lote: NoLote) {
        self.fila.push(NaFila {
            chave: chave.into(),
            esquema,
            xml,
            no_lote,
        });
    }

    pub(super) fn receber(&mut self, proc: &str, chave: &str) {
        self.notas.insert(chave.into(), (proc.to_string(), false));
        self.por(
            chave,
            "resNFe_v1.01.xsd",
            res_nfe(chave, 1),
            NoLote::Inteiro,
        );
    }

    /// O ultimo documento que entrou na fila sai assim no lote.
    pub(super) fn o_ultimo_sai(&mut self, no_lote: NoLote) {
        self.fila.last_mut().unwrap().no_lote = no_lote;
    }

    /// O emitente cancelou a nota.
    pub(super) fn cancelar(&mut self, chave: &str) {
        let xml = res_evento(chave, "110111", 1);
        self.por(chave, "resEvento_v1.01.xsd", xml, NoLote::Inteiro);
    }

    /// O destinatario manifestou: a nota completa entra na fila, menos no desconhecimento.
    pub(super) fn manifestada(&mut self, chave: &str, tipo: &str) {
        let Some((proc, liberada)) = self.notas.get_mut(chave) else {
            return;
        };
        if *liberada || !matches!(tipo, "210200" | "210210" | "210240") {
            return;
        }
        *liberada = true;
        let proc = proc.clone();
        self.por(chave, "procNFe_v4.00.xsd", proc, NoLote::Inteiro);
    }

    pub(super) fn e_recebida(&self, chave: &str) -> bool {
        self.notas.contains_key(chave)
    }

    pub(super) fn liberada(&self, chave: &str) -> bool {
        self.notas.get(chave).is_some_and(|(_, l)| *l)
    }

    /// As chaves dos documentos ate' o NSU.
    pub(super) fn chaves_ate(&self, nsu: u64) -> Vec<String> {
        (self.fila.iter())
            .take(usize::try_from(nsu).unwrap())
            .map(|d| d.chave.clone())
            .collect()
    }

    pub(super) fn ultimo_nsu(&self) -> u64 {
        self.fila.len() as u64
    }

    /// A hora (Unix) ate' quando ele mandou esperar, se ainda vale.
    pub(super) fn espera(&self) -> Option<i64> {
        let ate = self.livre_em.max(self.bloqueada_ate);
        (ate > self.relogio.load(Ordering::Relaxed)).then_some(ate)
    }

    pub(super) fn resumo(&self) -> String {
        format!(
            "fila {} livre em {} bloqueada ate {}",
            self.fila.len(),
            self.livre_em,
            self.bloqueada_ate
        )
    }

    fn documento(&self, i: usize, no_lote: NoLote) -> Option<String> {
        let d = self.fila.get(i)?;
        let nsu = i as u64 + 1;
        match no_lote {
            NoLote::Inteiro => Some(doc_zip(nsu, d.esquema, &d.xml)),
            NoLote::Ilegivel => Some(doc_zip_bruto(nsu, d.esquema, "bm9wZQ==")),
            NoLote::Pulado => None,
        }
    }

    /// A resposta e, se o pedido nao podia ter saido, por que.
    pub(super) fn distribuir(&mut self, corpo: &str) -> (String, Option<String>) {
        let agora = self.relogio.load(Ordering::Relaxed);
        let ultimo = self.ultimo_nsu();
        let ponto = entre(corpo, "<ultNSU>", "</ultNSU>");
        let antes_da_hora =
            agora < self.bloqueada_ate || (!ponto.is_empty() && agora < self.livre_em);
        if antes_da_hora || (ponto.is_empty() && std::mem::take(&mut self.no_limite)) {
            self.bloqueada_ate = agora + HORA;
            let ret = ret_dist("656", "Rejeicao: Consumo Indevido", 0, 0, &[]);
            let indevida = antes_da_hora.then(|| "656 consulta antes da hora".to_string());
            return (ret, indevida);
        }
        let achado = |docs: Vec<String>, ult: u64| {
            if docs.is_empty() {
                ret_dist("137", "Nenhum documento localizado", ult, ultimo, &[])
            } else {
                ret_dist("138", "Documento(s) localizado(s)", ult, ultimo, &docs)
            }
        };
        if !ponto.is_empty() {
            let de: usize = ponto.parse().unwrap();
            let ate = self.fila.len().min(de + POR_LOTE);
            let docs = (de..ate)
                .filter_map(|i| self.documento(i, self.fila[i].no_lote))
                .collect();
            if ate == self.fila.len() {
                self.livre_em = agora + HORA;
            }
            return (achado(docs, ate as u64), None);
        }
        let nsu = entre(corpo, "<NSU>", "</NSU>");
        let i = if nsu.is_empty() {
            let chave = entre(corpo, "<chNFe>", "</chNFe>");
            // a completa, se ja liberada, entrou depois do resumo
            (self.fila.iter())
                .rposition(|d| d.chave == chave && !d.esquema.starts_with("resEvento"))
        } else {
            nsu.parse::<usize>().unwrap().checked_sub(1)
        };
        let doc = i.and_then(|i| self.documento(i, NoLote::Inteiro));
        (achado(doc.into_iter().collect(), ultimo), None)
    }
}
