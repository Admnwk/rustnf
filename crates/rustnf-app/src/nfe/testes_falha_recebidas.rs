// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O ensaio da pasta que falha em cada ponto ([`super::testes_falha_da_pasta`]) nos documentos RECEBIDOS: a sincronizacao, a
//! manifestacao e a baixa por chave. Alem das regras de la', o que o Ambiente Nacional cobra:
//!
//! 1. o cursor nunca passa por um documento que a pasta nao tem;
//! 2. a espera que ele mandou (o fim da fila, o 656) fica na pasta ou, se ela nao grava, na resposta: quem pede antes da hora
//!    bloqueia o CNPJ;
//! 3. a manifestacao registrada chega a' pasta depois que o disco volta.

use rustnf::nfe::sefaz::evento::TipoManifestacao;

use super::testes_ambiente_nacional::NoLote;
use super::testes_com_estado::{Base, NotaNaSefaz};
use super::testes_comuns::entre;
use super::testes_dfe::proc_nfe;
use super::testes_falha_da_pasta::{Feito, Loja, Operacao, Resposta};
use super::testes_sequencias::rodar;
use super::{baixar, manifestar, sincronizar};
use crate::notas::nfe::{NotasRecebidas, Recebida};

const EMPRESA: &str = "11222333000181";
const FORNECEDOR: &str = "11222333000262";
const AMBIENTE: &str = "homologacao";

fn do_fornecedor(chave: &str) -> bool {
    &chave[6..20] == FORNECEDOR
}

/// As notas de que a empresa e' a destinataria, pela chave.
fn notas_contra(b: &Base) -> impl Iterator<Item = (&String, &NotaNaSefaz)> {
    (b.notas.iter())
        .map(|((_, c), n)| (c, n))
        .filter(|(c, _)| do_fornecedor(c))
}

/// A chave da primeira nota recebida, se a loja tem alguma.
pub(super) fn primeira(b: &Base) -> Option<String> {
    notas_contra(b).next().map(|(c, _)| c.clone())
}

fn pasta(l: &Loja) -> NotasRecebidas {
    l.notas[0].recebidas().unwrap()
}

/// O fornecedor emite `quantas` notas contra a empresa.
fn chegam(l: &Loja, numeros: std::ops::RangeInclusive<u64>, no_lote: NoLote) {
    let mut c = l.lados[0].0.clone();
    c.emitente.cnpj = FORNECEDOR.into();
    for n in numeros {
        let (proc, chave) = proc_nfe(&c, n);
        let mut b = l.sefaz.base();
        b.receber(&proc, &chave);
        b.nacional.o_ultimo_sai(no_lote);
    }
}

/// O fornecedor cancela a primeira.
fn cancelam(l: &Loja) {
    let mut b = l.sefaz.base();
    let chave = primeira(&b).unwrap();
    b.nacional.cancelar(&chave);
    for ((_, c), n) in &mut b.notas {
        n.cancelada |= *c == chave;
    }
}

fn buscar(l: &Loja) -> Feito {
    rodar(sincronizar(&l.ctx(0), None))
        .unwrap()
        .map(|r| Resposta::de(r.para_json(), r.erro()))
}

fn responder(l: &Loja, chave: &str, tipo: TipoManifestacao) -> Feito {
    rodar(manifestar(&l.ctx(0), chave, tipo, None))
        .unwrap()
        .map(|r| Resposta::de(r.para_json(), r.erro()))
}

fn baixa(l: &Loja, ciencia: bool) -> Feito {
    rodar(baixar(&l.ctx(0), &l.de_antes, ciencia))
        .unwrap()
        .map(|r| Resposta::de(r.para_json(), r.erro()))
}

/// Duas notas na pasta, so' em resumo, e a hora da espera ja passou.
fn buscadas(l: &Loja) {
    chegam(l, 1..=2, NoLote::Inteiro);
    buscar(l).unwrap();
    l.passar(3700);
}

fn com_ciencia(l: &Loja) {
    buscadas(l);
    let chave = primeira(&l.sefaz.base()).unwrap();
    responder(l, &chave, TipoManifestacao::Ciencia).unwrap();
}

pub(super) fn operacoes() -> Vec<Operacao> {
    let op = |nome, antes, fazer| Operacao {
        nome,
        antes,
        fazer,
        repete: false,
    };
    vec![
        op(
            "sincronizar",
            |l| {
                chegam(l, 1..=3, NoLote::Inteiro);
                cancelam(l);
            },
            buscar,
        ),
        op(
            "sincronizar com um que nao abre e um que falta",
            |l| {
                chegam(l, 1..=1, NoLote::Inteiro);
                chegam(l, 2..=2, NoLote::Ilegivel);
                chegam(l, 3..=3, NoLote::Pulado);
                chegam(l, 4..=4, NoLote::Inteiro);
            },
            buscar,
        ),
        op(
            "reler o que nao abriu",
            |l| {
                chegam(l, 1..=2, NoLote::Ilegivel);
                buscar(l).unwrap();
                l.passar(3700);
                chegam(l, 3..=3, NoLote::Inteiro);
            },
            buscar,
        ),
        op(
            "reler sem consultas sobrando",
            |l| {
                chegam(l, 1..=2, NoLote::Ilegivel);
                buscar(l).unwrap();
                l.passar(3700);
                l.sefaz.base().nacional.no_limite = true;
            },
            buscar,
        ),
        op(
            "buscar o que falta sem consultas sobrando",
            |l| {
                chegam(l, 1..=1, NoLote::Inteiro);
                chegam(l, 2..=2, NoLote::Pulado);
                chegam(l, 3..=5, NoLote::Inteiro);
                l.sefaz.base().nacional.no_limite = true;
            },
            buscar,
        ),
        op("dar a ciencia", buscadas, |l| {
            responder(l, &l.de_antes, TipoManifestacao::Ciencia)
        }),
        op("confirmar depois da ciencia", com_ciencia, |l| {
            responder(l, &l.de_antes, TipoManifestacao::Confirmacao)
        }),
        op(
            "repetir a ciencia que ficou sem resposta",
            |l| {
                buscadas(l);
                l.perder_a_resposta();
                let chave = primeira(&l.sefaz.base()).unwrap();
                responder(l, &chave, TipoManifestacao::Ciencia).unwrap();
                l.rede_boa();
            },
            |l| responder(l, &l.de_antes, TipoManifestacao::Ciencia),
        ),
        op(
            "baixar dando a ciencia",
            |l| chegam(l, 1..=1, NoLote::Inteiro),
            |l| baixa(l, true),
        ),
        op("baixar a que tem ciencia", com_ciencia, |l| baixa(l, false)),
        op(
            "baixar sem consultas sobrando",
            |l| {
                buscadas(l);
                l.sefaz.base().nacional.no_limite = true;
            },
            |l| baixa(l, false),
        ),
    ]
}

/// A hora de Brasilia que a frase tem de dizer: sem segundos, e nunca antes de `unix`.
fn hora(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix + 59, 0)
        .unwrap()
        .with_timezone(&rustnf::nfse::base::brasilia())
        .format("%H:%M")
        .to_string()
}

/// A pasta e a resposta logo depois da operacao. `espera_antes` = a hora que o Ambiente Nacional ja tinha mandado esperar; sem
/// `resposta`, o programa morreu.
pub(super) fn conferir(
    l: &Loja,
    espera_antes: Option<i64>,
    resposta: Option<&Feito>,
    texto: &str,
) -> Result<(), String> {
    let b = l.sefaz.base();
    if primeira(&b).is_none() {
        return Ok(());
    }
    let p = pasta(l);
    let (cursor, ilegiveis) = (
        p.cursor(AMBIENTE, EMPRESA).unwrap(),
        p.para_reler().unwrap().a_reler,
    );
    let na_pasta = p.listar().unwrap();
    for (i, chave) in (b.nacional.chaves_ate(cursor.ult_nsu.valor()).iter()).enumerate() {
        let nsu = i as u64 + 1;
        let a_buscar = ilegiveis.iter().any(|n| n.parse() == Ok(nsu))
            || (cursor.lacunas.iter()).any(|f| (f.inicio.valor()..=f.fim.valor()).contains(&nsu));
        if !a_buscar && !na_pasta.iter().any(|r| r.chave == *chave) {
            return Err("5. o cursor passou por um documento que a pasta nao tem".into());
        }
    }
    let Some(resposta) = resposta else {
        return Ok(());
    };
    if let Some(ate) = b.nacional.espera().filter(|e| espera_antes != Some(*e)) {
        let na_pasta = cursor.espera.is_some_and(|e| e.ate.timestamp() == ate);
        let dita = texto.contains(&hora(ate));
        if !na_pasta && !dita {
            return Err("6. a espera mandada nao esta na pasta nem na resposta".into());
        }
        if !na_pasta && resposta.is_ok() {
            return Err("6. a resposta e' de sucesso, e a espera mandada nao esta na pasta".into());
        }
    }
    let Ok(r) = resposta else {
        return Ok(());
    };
    let Some(chave) = r.json["chave"].as_str() else {
        return Ok(());
    };
    let linha = na_pasta.iter().find(|x| x.chave == chave);
    if r.json["pasta_nao_lida"] == true {
        return Ok(());
    }
    if let Some(dita) = r.json["completa"].as_bool() {
        let ha = linha.is_some_and(|x| x.completa);
        if dita != ha {
            return Err(format!(
                "3. a resposta diz completa: {dita}; na pasta: {ha}"
            ));
        }
    }
    let situacao = linha.map(|x| x.situacao.texto());
    if r.json["situacao"].as_str() != situacao {
        return Err(format!(
            "3. a resposta diz {}, e na pasta: {situacao:?}",
            r.json["situacao"]
        ));
    }
    let evento = if r.json["ciencia"].is_object() {
        &r.json["ciencia"]
    } else {
        &r.json
    };
    if evento["guardado"] == false
        && evento["status"] == "registrado"
        && !texto.contains("MESMA manifestacao")
    {
        return Err(
            "7. a pasta nao guardou a manifestacao, e a resposta nao diz como acerta-la".into(),
        );
    }
    if let (Some(true), Some(protocolo)) =
        (evento["guardado"].as_bool(), evento["protocolo"].as_str())
    {
        if !linha.is_some_and(|x| x.eventos.iter().any(|e| e.protocolo == protocolo)) {
            return Err(
                "3. a resposta diz que guardou a manifestacao, e ela nao esta na pasta".into(),
            );
        }
    }
    Ok(())
}

/// A ultima manifestacao que a SEFAZ tem da nota: tipo e protocolo.
fn manifestacao(n: &NotaNaSefaz) -> Option<(&str, &str)> {
    let e = n.eventos.last()?;
    let ret = &e[e.find("<retEvento")?..];
    Some((
        entre(ret, "<tpEvento>", "</tpEvento>"),
        entre(ret, "<nProt>", "</nProt>"),
    ))
}

fn sabe_da(r: &Recebida, m: (&str, &str)) -> bool {
    r.manifestacao == m.0
        && r.eventos
            .iter()
            .any(|e| e.tipo == m.0 && e.protocolo == m.1)
}

/// O disco voltou: a pessoa busca de novo depois da espera, e repete a manifestacao que a pasta nao guardou.
pub(super) fn curar(l: &Loja) -> Result<(), String> {
    if primeira(&l.sefaz.base()).is_none() {
        return Ok(());
    }
    for _ in 0..4 {
        l.passar(3700);
        buscar(l).map_err(|e| format!("a busca nao roda: {e}"))?;
        let na_pasta = pasta(l).listar().unwrap();
        let faltam: Vec<(String, TipoManifestacao)> = notas_contra(&l.sefaz.base())
            .filter_map(|(c, n)| manifestacao(n).map(|m| (c, m)))
            .filter(|(c, m)| !na_pasta.iter().any(|r| r.chave == **c && sabe_da(r, *m)))
            .map(|(c, m)| (c.clone(), TipoManifestacao::de_codigo(m.0).unwrap()))
            .collect();
        for (chave, tipo) in faltam {
            responder(l, &chave, tipo).map_err(|e| format!("a manifestacao nao se repete: {e}"))?;
        }
        if diferencas(l).is_ok() {
            break;
        }
    }
    diferencas(l)
}

/// A pasta contra o Ambiente Nacional.
fn diferencas(l: &Loja) -> Result<(), String> {
    let (b, p) = (l.sefaz.base(), pasta(l));
    let na_pasta = p.listar().unwrap();
    for (chave, n) in notas_contra(&b) {
        let Some(r) = na_pasta.iter().find(|r| r.chave == *chave) else {
            return Err("a nota recebida nao chegou a' pasta".into());
        };
        if r.completa != b.nacional.liberada(chave) {
            return Err(format!("a nota recebida ficou completa: {}", r.completa));
        }
        if r.cancelada != n.cancelada {
            return Err(format!("a nota recebida ficou cancelada: {}", r.cancelada));
        }
        if manifestacao(n).is_some_and(|m| !sabe_da(r, m)) {
            return Err("a manifestacao esta na SEFAZ e nao na pasta".into());
        }
    }
    let cursor = p.cursor(AMBIENTE, EMPRESA).unwrap();
    if cursor.ult_nsu.valor() != b.nacional.ultimo_nsu()
        || cursor.tem_lacunas()
        || !p.para_reler().unwrap().a_reler.is_empty()
    {
        return Err("a fila do Ambiente Nacional nao se leu ate' o fim".into());
    }
    Ok(())
}
