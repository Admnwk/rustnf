// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sequencias sorteadas de venda, EPEC, retomada, correcao, cancelamento, inutilizacao e troca de ambiente
//! contra a SEFAZ com estado ([`super::testes_com_estado`]), com a rede caindo no meio. O defeito de emissao mora na
//! SEQUENCIA das respostas, e teste de um passo nao o ve. O que se confere:
//!
//! * nunca duas notas valendo para a mesma venda, salvo a que a pasta ja' manda cancelar;
//! * nunca numero repetido, inutilizado e usado, ou usado e inutilizado;
//! * nunca nota na SEFAZ que a pasta nao tenha;
//! * nunca nota sem saida: com a rede boa, quem segue o que o programa diz termina sem pendencia.
//!
//! A mesma semente da' sempre a mesma sequencia. `RUSTNF_SEQUENCIAS=5000` roda mais sequencias que o padrao, e
//! `RUSTNF_SEQUENCIAS_INICIO` diz a primeira semente.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::future::Future;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rustnf::assinatura::cert_a1::Certificado;
use rustnf::nfe::sefaz::ClienteSefaz;
use serde_json::{json, Value};

use super::testes_com_estado::{Simulada, Sorteio, DEFEITO};
use super::testes_comuns::{agora, certificado, config, pedido};
use super::{
    cancelar, config_sefaz, corrigir_em_epec, emitir, epec, epec_substituindo, inutilizar, retomar,
    Contexto, Retomada,
};
use crate::config::Config;
use crate::erro::Erro;
use crate::nfce::{self, Modo};
use crate::notas::nfe::{ambiente_de, NotasNfe, Registro, Situacao};
use crate::testes_comuns::PastaTemporaria;

/// Quantas sequencias o teste roda sem pedir mais.
const SEQUENCIAS: u64 = 150;
/// Quantas acoes cada sequencia tem, no maximo.
const PASSOS: usize = 14;
/// Quantas voltas a pessoa precisa, no maximo, para resolver tudo com a rede boa.
const VOLTAS: usize = 6;
const JUSTIFICATIVA: &str = "Justificativa do ensaio com mais de quinze letras";

/// Roda ate' o fim, ou ate' o programa "morrer" no meio de uma chamada (`None`): a tarefa e' solta como esta'.
pub(super) fn rodar<F: Future>(f: F) -> Option<F::Output> {
    let mut f = std::pin::pin!(f);
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(x) => Some(x),
        Poll::Pending => None,
    }
}

pub(super) fn a1() -> &'static Certificado {
    static A1: OnceLock<Certificado> = OnceLock::new();
    A1.get_or_init(certificado)
}

#[derive(Debug, Clone)]
struct Venda {
    ambiente: &'static str,
    modelo: &'static str,
    /// O valor e' o que identifica a venda: cada uma tem o seu.
    valor: String,
    /// O pedido leva um erro que a SEFAZ recusa, ate' a pessoa corrigir.
    defeito: bool,
    /// O cliente desistiu: a nota se cancela e a venda nao se emite de novo.
    desistiu: bool,
}

/// Um emitente: a pasta de notas, os quatro clientes (dois modelos, dois ambientes) e as vendas do dia.
struct Mundo {
    _pasta: PastaTemporaria,
    notas: [NotasNfe; 2],
    lados: Vec<(Config, ClienteSefaz<Simulada>)>,
    sefaz: Simulada,
    vendas: Vec<Venda>,
    ambiente: &'static str,
    relogio: Arc<AtomicI64>,
    sorteio: Sorteio,
}

fn do_modelo(modelo: &str) -> usize {
    usize::from(modelo == "65")
}

fn tp_amb(ambiente: &str) -> &'static str {
    if ambiente == "producao" {
        "1"
    } else {
        "2"
    }
}

impl Mundo {
    fn novo(semente: u64) -> Self {
        let pasta = PastaTemporaria::nova("sequencias");
        let raiz = pasta.caminho().join("notas");
        let sefaz = Simulada::nova(semente);
        let relogio = Arc::new(AtomicI64::new(agora().timestamp()));
        let base = config(&pasta);
        let mut lados = Vec::new();
        for ambiente in ["homologacao", "producao"] {
            let mut c = base.clone();
            c.nfe.ambiente = ambiente.into();
            c.nfce.ambiente = ambiente.into();
            for c in [c.clone(), c.como_nfce()] {
                let r = Arc::clone(&relogio);
                let cliente =
                    ClienteSefaz::com_transporte(config_sefaz(&c).unwrap(), sefaz.clone())
                        .unwrap()
                        .com_relogio(move || instante(&r))
                        .com_dormir(|_: Duration| Box::pin(async {}));
                lados.push((c, cliente));
            }
        }
        Self {
            notas: [
                NotasNfe::abrir(&raiz).unwrap(),
                NotasNfe::abrir_nfce(&raiz).unwrap(),
            ],
            _pasta: pasta,
            lados,
            sefaz,
            vendas: Vec::new(),
            ambiente: "producao",
            relogio,
            sorteio: Sorteio::novo(semente ^ 0x5EFA_2000),
        }
    }

    fn ctx(&self, modelo: &str) -> Contexto<'_, Simulada> {
        let m = do_modelo(modelo);
        let (config, cliente) = &self.lados[2 * usize::from(self.ambiente == "producao") + m];
        Contexto::novo(cliente, a1(), config, Some(&self.notas[m]))
            .com_agora(instante(&self.relogio))
    }

    fn anotar(&self, linha: String) {
        self.sefaz.base().diario.push(linha);
    }

    /// Passa o tempo entre uma acao e outra.
    fn esperar(&mut self) {
        let mut s = i64::try_from(5 + self.sorteio.ate(600)).unwrap();
        // de vez em quando a pessoa so' volta no outro dia
        let um_dia = self.sorteio.chance(5);
        if um_dia {
            s += 24 * 3600;
            self.anotar("  um dia depois".into());
        }
        self.relogio.fetch_add(s, Ordering::Relaxed);
        self.sefaz.base().sincronizar(um_dia);
    }

    fn registros(&self, modelo: &str) -> Vec<Registro> {
        self.notas[do_modelo(modelo)].listar().unwrap()
    }

    /// As linhas da venda na pasta, menos as canceladas.
    fn da_venda(&self, v: &Venda) -> Vec<Registro> {
        let mut l = self.registros(v.modelo);
        l.retain(|r| {
            r.valor == v.valor && r.ambiente == v.ambiente && r.situacao != Situacao::Cancelada
        });
        l
    }

    /// As vendas do ambiente de agora sem nota nenhuma na pasta: so' elas se emitem (de novo).
    fn abertas(&self) -> Vec<usize> {
        (0..self.vendas.len())
            .filter(|&i| {
                let v = &self.vendas[i];
                v.ambiente == self.ambiente && !v.desistiu && self.da_venda(v).is_empty()
            })
            .collect()
    }

    fn pedido_da(v: &Venda) -> Value {
        let mut p = pedido();
        // a data sai do relogio, como no uso
        p.as_object_mut().unwrap().remove("emissao");
        if v.modelo == "65" {
            p.as_object_mut().unwrap().remove("dest");
        }
        p["itens"][0]["quantidade"] = json!("1");
        p["itens"][0]["valor_unitario"] = json!(v.valor);
        p["pagamentos"][0]["valor"] = json!(v.valor);
        if v.defeito {
            p["inf_cpl"] = json!(DEFEITO);
        }
        p
    }

    /// A pessoa le a recusa e, quase sempre, corrige o pedido.
    fn talvez_corrigir_o_pedido(&mut self, i: usize) {
        if self.vendas[i].defeito && self.sorteio.chance(70) {
            self.vendas[i].defeito = false;
        }
    }

    fn vender(&mut self) {
        let n = self.vendas.len();
        let modelo = if self.sorteio.chance(50) { "55" } else { "65" };
        self.vendas.push(Venda {
            ambiente: self.ambiente,
            modelo,
            valor: format!("{}.{:02}", 10 + n, n % 100),
            defeito: self.sorteio.chance(25),
            desistiu: false,
        });
        self.emitir_a_venda(n);
    }

    fn emitir_a_venda(&mut self, i: usize) {
        let modo = self.sorteio.ate(6);
        let v = self.vendas[i].clone();
        let p = Self::pedido_da(&v);
        let ctx = self.ctx(v.modelo);
        let fim = if v.modelo == "65" {
            let modo = match modo {
                0 | 1 => Modo::Offline,
                2 => Modo::OfflineSeNecessario,
                _ => Modo::Normal,
            };
            self.anotar(format!("  emite a venda {i} (65, {modo:?})"));
            dizer(rodar(nfce::emitir(&ctx, p, true, modo)), |e| match e {
                nfce::Emissao::Enviada(x) => format!("{:?}", x.situacao),
                nfce::Emissao::Offline(_) => "off-line".into(),
            })
        } else if modo < 2 {
            self.anotar(format!("  emite a venda {i} (55, EPEC)"));
            dizer(rodar(epec(&ctx, em_epec(p), true)), |r| {
                format!("{:?}", r.situacao)
            })
        } else {
            self.anotar(format!("  emite a venda {i} (55)"));
            dizer(rodar(emitir(&ctx, p, true)), |e| {
                format!("{:?}", e.situacao)
            })
        };
        self.anotar(format!("  -> {fim}"));
        self.talvez_corrigir_o_pedido(i);
    }

    /// A venda parada sai em outro EPEC, no lugar da NF-e sem resposta.
    fn substituir(&mut self) {
        let paradas: Vec<(usize, String)> = (0..self.vendas.len())
            .filter(|&i| self.vendas[i].modelo == "55" && self.vendas[i].ambiente == self.ambiente)
            .filter_map(|i| {
                let l = self.da_venda(&self.vendas[i]);
                let r = l
                    .iter()
                    .find(|r| r.situacao == Situacao::Pendente && r.substituida_por.is_empty())?;
                Some((i, r.chave.clone()))
            })
            .collect();
        if paradas.is_empty() {
            return;
        }
        let (i, chave) = paradas[self.sorteio.ate(paradas.len())].clone();
        self.anotar(format!("  EPEC no lugar da pendente da venda {i}"));
        let p = em_epec(Self::pedido_da(&self.vendas[i]));
        let ctx = self.ctx("55");
        let fim = dizer(rodar(epec_substituindo(&ctx, p, true, Some(&chave))), |r| {
            format!("{:?} substitui={}", r.registrado.situacao, r.substitui)
        });
        self.anotar(format!("  -> {fim}"));
    }

    fn retomar(&mut self, modelo: &str) {
        self.anotar(format!("  retoma ({modelo})"));
        let ctx = self.ctx(modelo);
        let fim = dizer(rodar(retomar(&ctx)), |v: Vec<Retomada>| {
            v.iter()
                .map(|r| {
                    format!(
                        "n.{} {} {} {:?} {}",
                        r.numero,
                        r.acao,
                        r.status,
                        r.situacao,
                        r.a_fazer()
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        });
        self.anotar(format!("  -> {fim}"));
    }

    fn cancelar_a_nota(&mut self, modelo: &str, chave: &str) {
        self.anotar(format!("  cancela {}", numero(chave)));
        let ctx = self.ctx(modelo);
        let fim = dizer(rodar(cancelar(&ctx, chave, JUSTIFICATIVA, None)), |r| {
            format!("{:?}", r.situacao)
        });
        self.anotar(format!("  -> {fim}"));
    }

    fn inutilizar_o_numero(&mut self, n: u64) {
        self.anotar(format!("  inutiliza {n}"));
        let ctx = self.ctx("55");
        let fim = dizer(rodar(inutilizar(&ctx, None, n, n, JUSTIFICATIVA)), |r| {
            format!("guardada={}", r.guardada)
        });
        self.anotar(format!("  -> {fim}"));
    }

    /// O cliente desiste de uma venda autorizada.
    fn desistir(&mut self) {
        let prontas: Vec<(usize, String)> = (0..self.vendas.len())
            .filter(|&i| self.vendas[i].ambiente == self.ambiente && !self.vendas[i].desistiu)
            .filter_map(|i| {
                let l = self.da_venda(&self.vendas[i]);
                match l.as_slice() {
                    [r] if r.situacao == Situacao::Autorizada => Some((i, r.chave.clone())),
                    _ => None,
                }
            })
            .collect();
        if prontas.is_empty() {
            return;
        }
        let (i, chave) = prontas[self.sorteio.ate(prontas.len())].clone();
        self.vendas[i].desistiu = true;
        self.cancelar_a_nota(self.vendas[i].modelo, &chave);
    }

    /// Faz o que a pasta diz que falta: cancelar ou inutilizar a substituida e corrigir a recusada (a off-line e a em EPEC).
    fn fazer_o_que_falta(&mut self) {
        for r in self.registros("55") {
            if r.ambiente != self.ambiente {
                continue;
            }
            match r.a_fazer() {
                "cancelar" => self.cancelar_a_nota("55", &r.chave),
                "inutilizar" => self.inutilizar_o_numero(r.numero_inteiro()),
                _ => {}
            }
        }
        for modelo in ["55", "65"] {
            for r in self.registros(modelo) {
                if r.ambiente == self.ambiente && r.corrigivel() {
                    self.corrigir_a_recusada(modelo, &r);
                }
            }
        }
    }

    fn corrigir_a_recusada(&mut self, modelo: &str, r: &Registro) {
        let i = (0..self.vendas.len())
            .find(|&i| {
                let v = &self.vendas[i];
                v.modelo == modelo && v.ambiente == r.ambiente && v.valor == r.valor
            })
            .unwrap();
        self.talvez_corrigir_o_pedido(i);
        let mut p = Self::pedido_da(&self.vendas[i]);
        p["numero"] = json!(r.numero_inteiro());
        p["serie"] = json!(r.serie);
        if modelo == "55" {
            self.anotar(format!("  corrige a nota em EPEC {}", r.numero));
            let ctx = self.ctx("55");
            let fim = dizer(rodar(corrigir_em_epec(&ctx, p, true, &r.chave)), |e| {
                format!("{:?}", e.situacao)
            });
            self.anotar(format!("  -> {fim}"));
            return;
        }
        let modo = if self.sorteio.chance(50) {
            Modo::Normal
        } else {
            Modo::Offline
        };
        self.anotar(format!("  corrige a off-line {} ({modo:?})", r.numero));
        let ctx = self.ctx("65");
        let fim = dizer(rodar(nfce::corrigir(&ctx, p, true, modo, &r.chave)), |_| {
            "corrigida".into()
        });
        self.anotar(format!("  -> {fim}"));
    }

    /// So' na NF-e: o programa nao inutiliza numero da NFC-e.
    fn pulado(&self) -> Option<u64> {
        self.notas[0]
            .pulados(ambiente_de(self.ambiente), "1")
            .unwrap()
            .first()
            .copied()
    }

    fn passo(&mut self) {
        self.esperar();
        match self.sorteio.ate(20) {
            0..=4 => self.vender(),
            5 | 6 => {
                let abertas = self.abertas();
                if !abertas.is_empty() {
                    let i = abertas[self.sorteio.ate(abertas.len())];
                    self.emitir_a_venda(i);
                }
            }
            7 | 8 => self.retomar("55"),
            9 => self.retomar("65"),
            10..=14 => self.substituir(),
            15 | 16 => self.fazer_o_que_falta(),
            17 => self.desistir(),
            18 => {
                if let Some(n) = self.pulado() {
                    self.inutilizar_o_numero(n);
                }
            }
            _ => {
                self.ambiente = if self.ambiente == "producao" {
                    "homologacao"
                } else {
                    "producao"
                };
                self.anotar(format!("  passa para {}", self.ambiente));
            }
        }
    }

    /// O que vale a qualquer momento, mesmo com a rede caida.
    fn conferir_sempre(&self) -> Result<(), String> {
        let pasta: Vec<Registro> = ["55", "65"]
            .iter()
            .flat_map(|m| self.registros(m))
            .collect();
        let base = self.sefaz.base();
        if let Some(r) = base.indevidas.first() {
            return Err(format!("a SEFAZ recusou: {r}"));
        }
        let na_pasta = |amb: &str, chave: &str| {
            pasta
                .iter()
                .find(|r| r.chave == chave && tp_amb(&r.ambiente) == amb)
        };
        for (amb, chave) in base.notas.keys() {
            if na_pasta(amb, chave).is_none() {
                return Err(format!(
                    "a nota {} esta na SEFAZ e nao na pasta",
                    numero(chave)
                ));
            }
        }
        for ((amb, _, valor), chaves) in base.por_venda() {
            let sem_aviso = chaves
                .iter()
                .filter(|c| na_pasta(&amb, c).is_some_and(|r| r.substituida_por.is_empty()))
                .count();
            if sem_aviso > 1 {
                return Err(format!(
                    "a venda de {valor} tem {} notas valendo e a pasta nao manda cancelar nenhuma",
                    chaves.len()
                ));
            }
        }
        Ok(())
    }

    /// A rede volta e a pessoa faz o que o programa diz, nos dois ambientes.
    fn resolver_tudo(&mut self) {
        self.sefaz.base().saudavel = true;
        for v in &mut self.vendas {
            v.defeito = false;
        }
        for ambiente in ["homologacao", "producao"] {
            self.ambiente = ambiente;
            self.anotar(format!("rede boa, {ambiente}"));
            for _ in 0..VOLTAS {
                self.esperar();
                // a confirmacao do EPEC vencido pede uma hora
                self.relogio.fetch_add(3600, Ordering::Relaxed);
                self.retomar("55");
                self.retomar("65");
                self.fazer_o_que_falta();
                if self.resolvido() {
                    break;
                }
                for i in 0..self.vendas.len() {
                    let v = self.vendas[i].clone();
                    if v.desistiu && v.ambiente == ambiente {
                        for r in self.da_venda(&v) {
                            if r.situacao == Situacao::Autorizada {
                                self.cancelar_a_nota(v.modelo, &r.chave);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Nada pendente no ambiente de agora: nem nota, nem o cancelamento de quem desistiu.
    fn resolvido(&self) -> bool {
        let sem_pendencia = ["55", "65"].iter().all(|m| {
            self.registros(m)
                .iter()
                .filter(|r| r.ambiente == self.ambiente)
                .all(|r| {
                    r.a_fazer().is_empty()
                        && !matches!(r.situacao, Situacao::Pendente | Situacao::Epec)
                })
        });
        sem_pendencia
            && self
                .vendas
                .iter()
                .filter(|v| v.desistiu && v.ambiente == self.ambiente)
                .all(|v| self.da_venda(v).is_empty())
    }

    /// O que vale depois de resolver tudo.
    fn conferir_no_fim(&self) -> Result<(), String> {
        for modelo in ["55", "65"] {
            let notas = &self.notas[do_modelo(modelo)];
            for r in self.registros(modelo) {
                let onde = format!("a nota {} ({modelo}, {})", r.numero, r.ambiente);
                let base = self.sefaz.base();
                let la = base
                    .notas
                    .get(&(tp_amb(&r.ambiente).to_string(), r.chave.clone()));
                match r.situacao {
                    Situacao::Autorizada => {
                        let Some(n) = la.filter(|n| !n.cancelada) else {
                            return Err(format!("{onde} esta autorizada so' na pasta"));
                        };
                        if !notas.ler_proc(&r.chave).unwrap().contains(&n.xml) {
                            return Err(format!("{onde}: o XML guardado nao e' o autorizado"));
                        }
                    }
                    Situacao::Cancelada if la.is_some_and(|n| n.cancelada) => {}
                    Situacao::Epec if r.a_fazer() == Registro::COM_O_CONTADOR => {}
                    s => return Err(format!("{onde} ficou sem saida: {}", s.texto())),
                }
            }
        }
        let valendo = self.sefaz.base().por_venda();
        for (i, v) in self.vendas.iter().enumerate() {
            let id = (
                tp_amb(v.ambiente).to_string(),
                v.modelo.to_string(),
                v.valor.clone(),
            );
            let n = valendo.get(&id).map_or(0, BTreeSet::len);
            let devia = usize::from(!v.desistiu && !self.da_venda(v).is_empty());
            if n != devia {
                return Err(format!(
                    "a venda {i} terminou com {n} notas valendo, e devia ter {devia}"
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn instante(r: &AtomicI64) -> DateTime<Utc> {
    DateTime::from_timestamp(r.load(Ordering::Relaxed), 0).unwrap()
}

fn numero(chave: &str) -> &str {
    chave[25..34].trim_start_matches('0')
}

pub(super) fn em_epec(mut p: Value) -> Value {
    p["x_just"] = json!("Falha na comunicacao com a SEFAZ de origem");
    p
}

/// O fim de uma acao em uma linha do diario. Erro interno do programa derruba o teste.
fn dizer<T>(r: Option<Result<T, Erro>>, f: impl Fn(T) -> String) -> String {
    match r {
        None => "o programa fechou no meio".into(),
        Some(Ok(x)) => f(x),
        Some(Err(Erro::Interno)) => panic!("erro interno"),
        Some(Err(e)) => format!("recusou: {e}"),
    }
}

/// Uma sequencia inteira; o erro traz o que quebrou e o diario.
fn simular(semente: u64, passos: usize) -> Result<(), (String, String)> {
    let mut m = Mundo::novo(semente);
    let mut fazer = || {
        for i in 0..passos {
            m.anotar(format!("passo {}", i + 1));
            m.passo();
            m.conferir_sempre()?;
        }
        m.resolver_tudo();
        m.conferir_sempre()?;
        m.conferir_no_fim()
    };
    fazer().map_err(|e| (e, m.sefaz.base().diario.join("\n")))
}

fn do_ambiente(nome: &str, padrao: u64) -> u64 {
    std::env::var(nome).map_or(padrao, |v| v.parse().unwrap())
}

/// O tipo da falha: a mesma frase, sem os numeros.
fn tipo(e: &str) -> String {
    e.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// O exemplo mais curto de um tipo de falha.
struct Exemplo {
    vezes: usize,
    passos: usize,
    semente: u64,
    falha: String,
    diario: String,
}

/// Roda as sementes e guarda, de cada tipo de falha, quantas vezes veio e o menor comeco de sequencia que a mostra.
fn procurar(sementes: impl Iterator<Item = u64>) -> BTreeMap<String, Exemplo> {
    let mut achados: BTreeMap<String, Exemplo> = BTreeMap::new();
    for semente in sementes {
        let Err((falha, diario)) = simular(semente, PASSOS) else {
            continue;
        };
        let novo = Exemplo {
            vezes: 0,
            passos: PASSOS,
            semente,
            falha: falha.clone(),
            diario,
        };
        let e = achados.entry(tipo(&falha)).or_insert(novo);
        e.vezes += 1;
        // reduzir custa: duas sementes de cada tipo ja' dao um exemplo curto
        if e.vezes > 2 {
            continue;
        }
        for passos in 1..e.passos {
            match simular(semente, passos) {
                Err((f, diario)) if tipo(&f) == tipo(&falha) => {
                    let vezes = e.vezes;
                    *e = Exemplo {
                        vezes,
                        passos,
                        semente,
                        falha: f,
                        diario,
                    };
                    break;
                }
                _ => {}
            }
        }
    }
    achados
}

/// Uma em cada duas sementes: as duas metades rodam ao mesmo tempo.
fn conferir_a_metade(resto: u64) {
    let inicio = do_ambiente("RUSTNF_SEQUENCIAS_INICIO", 0);
    let quantas = do_ambiente("RUSTNF_SEQUENCIAS", SEQUENCIAS);
    let achados = procurar((inicio..inicio + quantas).filter(|s| s % 2 == resto));
    let mut relato = String::new();
    for e in achados.values() {
        // CALADO-OK: escrever numa String nao falha
        let _ = write!(
            relato,
            "\n===== {} vez(es): {}\nsemente {}, {} passos\n{}\n",
            e.vezes, e.falha, e.semente, e.passos, e.diario
        );
    }
    assert!(achados.is_empty(), "{relato}");
}

#[test]
fn nunca_duplica_a_venda_nem_o_numero_nem_deixa_nota_sem_saida_sementes_pares() {
    conferir_a_metade(0);
}

#[test]
fn nunca_duplica_a_venda_nem_o_numero_nem_deixa_nota_sem_saida_sementes_impares() {
    conferir_a_metade(1);
}
