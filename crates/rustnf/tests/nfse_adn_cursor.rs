// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cursor da distribuicao da NFS-e pelo ADN (`sincronizar`), com transporte de teste: NSU repetido e NSU menor ou igual
//! ao `ult_nsu` descartados (API que entrega a partir do proprio NSU ou do seguinte), cursor que so' anda, lacuna buscada
//! por `lote=false`, espera de uma hora sem rede, rejeicao e falha sem mexer no cursor, e a gravacao lote a lote.

mod nfse_adn_comum;

use chrono::{DateTime, Duration, Utc};
use nfse_adn_comum::*;
use rustnf::nfse::adn::{
    CursorAdn, DesfechoAdn, FaixaNsuAdn, ESPERA, LACUNAS_POR_RODADA, LACUNA_MAXIMA,
};
use rustnf::nfse::sefin::FalhaRede;
use serde_json::json;

fn nsus(r: &rustnf::nfse::adn::ResultadoAdn) -> Vec<u64> {
    r.documentos.iter().map(|d| d.nsu).collect()
}

fn cursor(ult: u64) -> CursorAdn {
    CursorAdn {
        ult_nsu: ult,
        ..CursorAdn::novo()
    }
}

fn faixa(a: u64, b: u64) -> FaixaNsuAdn {
    FaixaNsuAdn { inicio: a, fim: b }
}

fn uma_hora_depois() -> DateTime<Utc> {
    agora() + ESPERA
}

// ------------------------------------------------------------------------------------------------ o cursor anda

#[tokio::test]
async fn o_cursor_anda_para_o_maior_nsu_e_a_fila_acabada_grava_a_espera() {
    let (c, f) = cliente(vec![
        lote(vec![nota(1), nota(2), nota(3)]),
        lote(vec![nota(4), nota(5)]),
        nenhum_e2220(),
    ]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(nsus(&r), vec![1, 2, 3, 4, 5]);
    assert_eq!(r.lotes, 2);
    assert!(matches!(r.desfecho, DesfechoAdn::NenhumDocumento { ref codigo } if codigo == "E2220"));
    assert_eq!(cur.ult_nsu, 5);
    assert_eq!(cur.espera_ate, Some(uma_hora_depois()));
    assert!(cur.lacunas.is_empty());
    assert!(!r.ha_mais && r.repetidos.is_empty());
    // cada pedido saiu com o ult_nsu que o cursor tinha na hora
    let u = f.urls();
    assert!(
        u[0].ends_with("/DFe/0?cnpjConsulta=11222333000181&lote=true"),
        "{u:?}"
    );
    assert!(
        u[1].ends_with("/DFe/3?cnpjConsulta=11222333000181&lote=true"),
        "{u:?}"
    );
    assert!(
        u[2].ends_with("/DFe/5?cnpjConsulta=11222333000181&lote=true"),
        "{u:?}"
    );
}

#[tokio::test]
async fn nsu_menor_ou_igual_ao_ult_nsu_e_nsu_repetido_sao_descartados() {
    // API que entrega a partir do proprio NSU: o 10 volta, com mais um 11 repetido dentro do lote
    let (c, _) = cliente(vec![
        lote(vec![nota(10), nota(11), nota(11), nota(12)]),
        nenhum_e2220(),
    ]);
    let mut cur = cursor(10);
    let r = c.sincronizar(&mut cur, 1).await;
    assert_eq!(nsus(&r), vec![11, 12]);
    assert_eq!(r.repetidos, vec![10, 11]);
    assert_eq!(cur.ult_nsu, 12);
    assert!(cur.lacunas.is_empty());
}

#[tokio::test]
async fn api_inclusiva_ou_exclusiva_da_o_mesmo_resultado() {
    let inclusiva = vec![lote(vec![nota(5), nota(6), nota(7)]), lote(vec![nota(7)])];
    let exclusiva = vec![lote(vec![nota(6), nota(7)]), nenhum_e2220()];
    let mut saidas = Vec::new();
    for resp in [inclusiva, exclusiva] {
        let (c, _) = cliente(resp);
        let mut cur = cursor(5);
        let r = c.sincronizar(&mut cur, 10).await;
        saidas.push((nsus(&r), cur.ult_nsu, cur.lacunas.clone(), cur.espera_ate));
    }
    assert_eq!(saidas[0], saidas[1]);
    assert_eq!(saidas[0].0, vec![6, 7]);
    assert_eq!(saidas[0].1, 7);
}

#[tokio::test]
async fn o_cursor_nunca_volta_nem_entrega_o_mesmo_nsu_duas_vezes() {
    // a API manda de novo o que ja foi entregue: nada novo, nada anda, e a fila esta em dia
    let (c, _) = cliente(vec![lote(vec![nota(3), nota(4), nota(8)])]);
    let mut cur = cursor(8);
    let r = c.sincronizar(&mut cur, 10).await;
    assert!(r.documentos.is_empty());
    assert_eq!(r.repetidos, vec![3, 4, 8]);
    assert_eq!(cur.ult_nsu, 8);
    assert!(matches!(r.desfecho, DesfechoAdn::NenhumDocumento { .. }));
    assert_eq!(cur.espera_ate, Some(uma_hora_depois()));
}

#[tokio::test]
async fn max_lotes_para_com_ha_mais_e_sem_espera() {
    let (c, f) = cliente(vec![lote(vec![nota(1), nota(2)]), lote(vec![nota(3)])]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 2).await;
    assert_eq!(nsus(&r), vec![1, 2, 3]);
    assert!(r.ha_mais && r.lotes == 2);
    assert_eq!(r.desfecho, DesfechoAdn::Localizados);
    assert_eq!(cur.ult_nsu, 3);
    assert_eq!(cur.espera_ate, None);
    assert_eq!(f.urls().len(), 2);
    // max_lotes zero vale um
    let (c, _) = cliente(vec![lote(vec![nota(1)]), lote(vec![nota(2)])]);
    let mut cur = CursorAdn::novo();
    assert_eq!(c.sincronizar(&mut cur, 0).await.lotes, 1);
}

// ------------------------------------------------------------------------------------------------ espera

#[tokio::test]
async fn antes_do_espera_ate_nao_chama_a_rede() {
    let (c, f) = cliente(vec![lote(vec![nota(1)])]);
    let mut cur = CursorAdn {
        ult_nsu: 9,
        espera_ate: Some(agora() + Duration::minutes(10)),
        lacunas: vec![faixa(3, 4)],
    };
    let antes = cur.clone();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(
        r.desfecho,
        DesfechoAdn::Aguarde {
            ate: agora() + Duration::minutes(10)
        }
    );
    assert!(f.urls().is_empty(), "chamou a rede: {:?}", f.urls());
    assert_eq!(cur, antes);
    assert!(r.documentos.is_empty() && !r.ok());
    // 12:10 UTC = 09:10 em Brasilia
    assert!(r.frase.contains("09:10"), "{}", r.frase);
}

fn meia_hora_depois() -> DateTime<Utc> {
    agora() + Duration::minutes(30)
}
fn uma_hora_e_um_minuto_depois() -> DateTime<Utc> {
    agora() + Duration::minutes(61)
}

#[tokio::test]
async fn a_espera_de_uma_hora_vence_e_a_rede_volta() {
    let (mut c, f) = cliente(vec![nenhum_e2220(), nenhum_e2220()]);
    let mut cur = cursor(5);
    // 1) fila acabada: grava a espera
    c.sincronizar(&mut cur, 10).await;
    assert_eq!(cur.espera_ate, Some(uma_hora_depois()));
    assert_eq!(f.urls().len(), 1);
    // 2) meia hora depois: ainda cedo, sem rede
    c.relogio = meia_hora_depois;
    let r = c.sincronizar(&mut cur, 10).await;
    assert!(matches!(r.desfecho, DesfechoAdn::Aguarde { .. }));
    assert_eq!(f.urls().len(), 1);
    // 3) uma hora e um minuto depois: chama de novo
    c.relogio = uma_hora_e_um_minuto_depois;
    let r = c.sincronizar(&mut cur, 10).await;
    assert!(matches!(r.desfecho, DesfechoAdn::NenhumDocumento { .. }));
    assert_eq!(f.urls().len(), 2);
    assert_eq!(cur.espera_ate, Some(uma_hora_e_um_minuto_depois() + ESPERA));
}

#[tokio::test]
async fn o_lote_com_documentos_tira_a_espera_vencida_do_cursor() {
    let (mut c, _) = cliente(vec![lote(vec![nota(6)]), nenhum_e2220()]);
    c.relogio = uma_hora_e_um_minuto_depois;
    let mut cur = CursorAdn {
        ult_nsu: 5,
        espera_ate: Some(uma_hora_depois()),
        lacunas: vec![],
    };
    c.sincronizar(&mut cur, 10).await;
    assert_eq!(cur.ult_nsu, 6);
}

// ------------------------------------------------------------------------------------------------ rejeicao e falha

#[tokio::test]
async fn rejeicao_e_falha_de_rede_nao_mexem_no_cursor() {
    let casos = [
        recusa(400, "E2245", "sem procuracao"),
        recusa(400, "E2213", "Certificado de transmissao expirado."),
        Resp::F(FalhaRede::Tempo),
        Resp::texto(200, "<html>proxy</html>"),
        recusa(503, "E999", "fora do ar"),
    ];
    for resp in casos {
        let (c, f) = cliente(vec![resp]);
        let mut cur = CursorAdn {
            ult_nsu: 20,
            espera_ate: None,
            lacunas: vec![faixa(3, 4)],
        };
        let antes = cur.clone();
        let r = c.sincronizar(&mut cur, 10).await;
        assert_eq!(cur, antes, "{:?}", r.desfecho);
        assert!(!r.ok() && r.documentos.is_empty());
        // nem a lacuna foi buscada: com a consulta recusada ou sem rede, nao se insiste
        assert_eq!(f.urls().len(), 1, "{:?}", f.urls());
    }
}

#[tokio::test]
async fn a_falha_depois_de_um_lote_entrega_o_lote_e_deixa_o_cursor_nele() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(2)]),
        Resp::F(FalhaRede::Tempo),
    ]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(r.desfecho, DesfechoAdn::Indisponivel);
    assert_eq!(nsus(&r), vec![1, 2]);
    assert_eq!(r.lotes, 1);
    assert_eq!(cur.ult_nsu, 2);
    assert_eq!(cur.espera_ate, None);
}

// ------------------------------------------------------------------------------------------------ lacunas

#[tokio::test]
async fn buraco_no_meio_do_lote_vira_lacuna_buscada_por_lote_false() {
    // lote 1, 2, 5: faltam 3 e 4. O 3 existe (achado), o 4 a API diz que nao existe (E2230)
    let (c, f) = cliente(vec![
        lote(vec![nota(1), nota(2), nota(5)]),
        nenhum_e2220(),
        lote(vec![nota(3)]),
        recusa(404, "E2230", "Nenhum documento com o NSU informado"),
    ]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    let u = f.urls();
    assert!(
        u[2].ends_with("/DFe/3?cnpjConsulta=11222333000181&lote=false"),
        "{u:?}"
    );
    assert!(
        u[3].ends_with("/DFe/4?cnpjConsulta=11222333000181&lote=false"),
        "{u:?}"
    );
    assert_eq!(nsus(&r), vec![1, 2, 5, 3]);
    assert!(cur.lacunas.is_empty());
    assert_eq!(cur.ult_nsu, 5);
}

#[tokio::test]
async fn lacuna_sem_o_e2230_tambem_sai_da_lista_e_a_buscada_com_falha_fica() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(4)]),
        nenhum_e2220(),
        // a lacuna 2: sem codigo, "nenhum documento" no corpo
        Resp::json(
            404,
            json!({"StatusProcessamento": "NENHUM_DOCUMENTO_LOCALIZADO"}),
        ),
        // a lacuna 3: sem resposta; fica no cursor
        Resp::F(FalhaRede::Tempo),
    ]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(cur.lacunas, vec![faixa(3, 3)]);
    assert!(r.detalhe.contains("lacuna 3"), "{}", r.detalhe);
    assert_eq!(cur.ult_nsu, 4);
}

#[tokio::test]
async fn lacuna_que_a_api_nega_com_e2215_ou_e2220_tambem_sai() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(4)]),
        nenhum_e2220(),
        recusa(404, "E2215", "nenhum"),
        nenhum_e2220(),
    ]);
    let mut cur = CursorAdn::novo();
    c.sincronizar(&mut cur, 10).await;
    assert!(cur.lacunas.is_empty());
}

#[tokio::test]
async fn lacuna_so_entrega_o_nsu_pedido() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(3)]),
        nenhum_e2220(),
        // pediu o 2 e a API devolve o 9: nao serve, a lacuna fica
        lote(vec![nota(9)]),
    ]);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(nsus(&r), vec![1, 3]);
    assert_eq!(cur.lacunas, vec![faixa(2, 2)]);
}

#[tokio::test]
async fn salto_grande_e_irrecuperavel_e_fica_fora_do_cursor() {
    let (c, _) = cliente(vec![
        lote(vec![nota(10), nota(10 + LACUNA_MAXIMA + 5)]),
        nenhum_e2220(),
    ]);
    let mut cur = cursor(5);
    let r = c.sincronizar(&mut cur, 10).await;
    // 6..=9 cabe; 11..=514 (504 NSU) passa de 500
    assert_eq!(r.irrecuperaveis, vec![faixa(11, 10 + LACUNA_MAXIMA + 4)]);
    assert_eq!(cur.ult_nsu, 10 + LACUNA_MAXIMA + 5);
}

#[tokio::test]
async fn as_lacunas_de_uma_rodada_sao_limitadas() {
    let mut resp = vec![lote(vec![nota(1), nota(200)]), nenhum_e2220()];
    // 198 lacunas (2..=199 e' uma faixa so'); cada busca responde "nao existe"
    resp.extend((0..LACUNAS_POR_RODADA).map(|_| recusa(404, "E2230", "nenhum")));
    let (c, f) = cliente(resp);
    let mut cur = CursorAdn::novo();
    let r = c.sincronizar(&mut cur, 10).await;
    assert_eq!(f.urls().len(), 2 + LACUNAS_POR_RODADA);
    assert_eq!(cur.lacunas, vec![faixa(2 + LACUNAS_POR_RODADA as u64, 199)]);
    assert!(r.detalhe.contains("resto fica no cursor"), "{}", r.detalhe);
}

// ------------------------------------------------------------------------------------------------ gravar

#[tokio::test]
async fn gravando_recebe_documentos_e_cursor_juntos_a_cada_lote_e_a_espera() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(2), nota(5)]),
        lote(vec![nota(6)]),
        nenhum_e2220(),
        lote(vec![nota(3)]),
        recusa(404, "E2230", "nenhum"),
    ]);
    let mut cur = CursorAdn::novo();
    let mut gravados: Vec<(Vec<u64>, CursorAdn)> = Vec::new();
    let r = c
        .sincronizar_gravando(&mut cur, 10, |docs, novo| {
            gravados.push((docs.iter().map(|d| d.nsu).collect(), novo.clone()));
            Ok::<(), String>(())
        })
        .await
        .unwrap();
    assert_eq!(nsus(&r), vec![1, 2, 5, 6, 3]);
    let por_gravacao: Vec<_> = gravados
        .iter()
        .map(|(d, c)| (d.clone(), c.ult_nsu))
        .collect();
    assert_eq!(
        por_gravacao,
        vec![
            (vec![1, 2, 5], 5),
            (vec![6], 6),
            (vec![], 6),  // o "nenhum documento": so' a espera
            (vec![3], 6), // a lacuna 3
            (vec![], 6),  // a lacuna 4: nao existe
        ]
    );
    assert_eq!(gravados[0].1.lacunas, vec![faixa(3, 4)]);
    assert_eq!(gravados[2].1.espera_ate, Some(uma_hora_depois()));
    assert_eq!(gravados.last().unwrap().1, cur);
}

#[tokio::test]
async fn erro_ao_gravar_para_o_laco_sem_avancar_o_cursor_do_lote() {
    let (c, f) = cliente(vec![lote(vec![nota(1), nota(2)]), lote(vec![nota(3)])]);
    let mut cur = CursorAdn::novo();
    let mut chamadas = 0;
    let r = c
        .sincronizar_gravando(&mut cur, 10, |_, _| {
            chamadas += 1;
            if chamadas == 2 {
                Err("disco cheio".to_string())
            } else {
                Ok(())
            }
        })
        .await;
    assert_eq!(r.unwrap_err(), "disco cheio");
    // o primeiro lote passou; o segundo nao: o cursor fica no 2 e o 3 volta na proxima chamada
    assert_eq!(cur.ult_nsu, 2);
    assert_eq!(f.urls().len(), 2);
}

#[tokio::test]
async fn o_cursor_vai_e_volta_pelo_json_entre_as_chamadas() {
    let (c, _) = cliente(vec![
        lote(vec![nota(1), nota(4)]),
        nenhum_e2220(),
        nenhum_e2220(),
        nenhum_e2220(),
    ]);
    let mut cur = CursorAdn::novo();
    c.sincronizar(&mut cur, 10).await;
    let guardado = cur.para_json();
    assert_eq!(CursorAdn::de_json(&guardado).unwrap(), cur);
}
