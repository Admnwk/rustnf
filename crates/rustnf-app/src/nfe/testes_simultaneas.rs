// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Varias emissoes ao mesmo tempo na mesma pasta (duas janelas, um lote em processos separados): a que nao disse o numero leva
//! o seguinte, sem erro e sem buraco; o numero dito no pedido nao muda.

use std::sync::Barrier;

use serde_json::{json, Value};

use super::emissao::preparar_e_gravar;
use super::testes_comuns::*;
use super::Contexto;
use crate::erro::Erro;
use crate::notas::nfe::{NotasNfe, Situacao};

/// Quantas emissoes saem juntas.
const JUNTAS: u64 = 8;

/// `JUNTAS` emissoes do mesmo pedido, cada uma num fio com a pasta aberta por ela, como processos separados.
fn emitir_juntas(c: &Cenario, pedido: &Value, epec: Option<&str>) -> Vec<Result<u64, Erro>> {
    let largada = Barrier::new(JUNTAS as usize);
    std::thread::scope(|s| {
        let fios: Vec<_> = (0..JUNTAS)
            .map(|_| {
                s.spawn(|| {
                    let notas = NotasNfe::abrir(c.pasta.caminho().join("notas")).unwrap();
                    let ctx = Contexto::novo(&c.cliente, &c.certificado, &c.config, Some(&notas))
                        .com_agora(agora());
                    largada.wait();
                    preparar_e_gravar(&ctx, pedido.clone(), false, epec, None)
                        .map(|(p, _, _)| p.numero)
                })
            })
            .collect();
        fios.into_iter().map(|f| f.join().unwrap()).collect()
    })
}

fn em_ordem(r: Vec<Result<u64, Erro>>) -> Vec<u64> {
    let mut n: Vec<u64> = r.into_iter().map(|r| r.expect("a emissao saiu")).collect();
    n.sort_unstable();
    n
}

#[test]
fn as_notas_emitidas_juntas_levam_numeros_seguidos_sem_erro() {
    let c = Cenario::novo("nfe-juntas", vec![]);
    let numeros = em_ordem(emitir_juntas(&c, &pedido(), None));
    assert_eq!(numeros, (1..=JUNTAS).collect::<Vec<_>>());
    let guardadas = c.notas.listar().unwrap();
    assert_eq!(guardadas.len() as u64, JUNTAS);
    assert!(guardadas.iter().all(|r| r.situacao == Situacao::Pendente));
    assert!(c.notas.pulados(HOM, "1").unwrap().is_empty(), "sem buraco");
}

#[test]
fn os_epec_emitidos_juntos_tambem() {
    let c = Cenario::novo("nfe-epec-juntos", vec![]);
    let mut p = pedido();
    p["x_just"] = json!("Falha de internet na matriz");
    let numeros = em_ordem(emitir_juntas(&c, &p, Some("")));
    assert_eq!(numeros, (1..=JUNTAS).collect::<Vec<_>>());
}

#[test]
fn o_numero_dito_no_pedido_sai_numa_so_e_as_outras_sao_recusadas() {
    let c = Cenario::novo("nfe-juntas-numero", vec![]);
    let mut p = pedido();
    p["numero"] = json!(5);
    let r = emitir_juntas(&c, &p, None);
    let saiu: Vec<u64> = r.iter().filter_map(|r| r.as_ref().ok().copied()).collect();
    assert_eq!(saiu, [5], "ninguem troca o numero que a pessoa escolheu");
    // tomado antes ou durante a gravacao, a recusa e' a mesma e diz quem tem o numero
    let chave = &c.notas.listar().unwrap()[0].chave;
    for e in r.iter().filter_map(|r| r.as_ref().err()) {
        assert!(
            matches!(e, Erro::Recusa { campo, .. } if campo == "nNF"),
            "{e:?}"
        );
        assert!(e.to_string().contains(chave.as_str()), "{e}");
    }
    assert_eq!(c.notas.listar().unwrap().len(), 1);
}
