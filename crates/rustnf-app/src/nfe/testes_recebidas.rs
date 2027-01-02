// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A sincronizacao dos documentos recebidos com transporte de teste: varios lotes ate o 137, queda no meio de um lote (nunca
//! pula NSU), o bloqueio 656 e a espera, a manifestacao e o download por chave.

use rustnf::nfe::sefaz::evento::TipoManifestacao;

use super::testes_comuns::*;
use super::testes_dfe::*;
use super::{baixar, danfe_da_recebida, fila, listar, manifestar, sincronizar, FiltroRecebidas};
use crate::disco::falha::{self, Defeito};
use crate::erro::Erro;
use crate::notas::nfe::SituacaoRecebida;

fn pasta_recebidas(c: &Cenario) -> std::path::PathBuf {
    c.notas.pasta().join("recebidas")
}

/// Cenario com tres NF-e: o `procNFe` de cada uma e a chave.
fn notas_de_teste(c: &Cenario) -> Vec<(String, String)> {
    (1..=3).map(|n| proc_nfe(&c.config, n)).collect()
}

fn base() -> Cenario {
    Cenario::novo("recebidas", vec![])
}

#[tokio::test]
async fn sincroniza_varios_lotes_ate_o_137_gravando_antes_de_andar_o_cursor() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![
        (
            DIST,
            lote(
                2,
                5,
                &[doc_resumo(1, &notas[0].1), doc_completa(2, &notas[1].0)],
            ),
        ),
        (
            DIST,
            lote(
                4,
                5,
                &[
                    doc_resumo(3, &notas[2].1),
                    doc_zip(
                        4,
                        "resEvento_v1.01.xsd",
                        &res_evento(&notas[0].1, "110111", 1),
                    ),
                ],
            ),
        ),
        (DIST, nada(4)),
    ]);
    // o terceiro pedido e' o 137: a espera ainda nao esta no cursor, entao o laco chama de novo
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert!(r.erro().is_none(), "{:?}", r.erro());
    assert_eq!(r.resultado.lotes, 3);
    assert_eq!(c.gravador.restantes(), 0);
    assert_eq!(r.contagem.total(), 4);
    assert_eq!(
        (r.contagem.resumos, r.contagem.notas, r.contagem.eventos),
        (2, 1, 1)
    );
    assert!(r.frase.contains("a fila esta em dia"), "{}", r.frase);
    assert!(r.frase.contains("10:00"), "{}", r.frase);
    assert_eq!(r.para_json()["status"], "em_dia");
    assert_eq!(r.para_json()["cursor"]["ult_nsu"], "000000000000004");

    // a pasta: arquivos pela chave, indice e cursor
    let mes = pasta_recebidas(&c).join("2026").join("10");
    assert!(mes.join(format!("{}-resNFe.xml", notas[0].1)).is_file());
    assert!(mes.join(format!("{}-procNFe.xml", notas[1].1)).is_file());
    assert!(mes
        .join(format!("{}-110111-1-resEvento.xml", notas[0].1))
        .is_file());
    let todas = listar(&c.notas, &FiltroRecebidas::default()).unwrap();
    assert_eq!(todas.len(), 3);
    let por_chave = |ch: &str| todas.iter().find(|x| x.chave == ch).unwrap();
    // a primeira foi cancelada pelo emitente (o evento chegou), a segunda veio completa, a terceira so' em resumo
    assert_eq!(por_chave(&notas[0].1).situacao, SituacaoRecebida::Cancelada);
    assert_eq!(por_chave(&notas[1].1).situacao, SituacaoRecebida::Completa);
    assert_eq!(por_chave(&notas[1].1).valor, "31.80");
    assert_eq!(por_chave(&notas[2].1).situacao, SituacaoRecebida::Resumo);
    let cursor = c
        .notas
        .recebidas()
        .unwrap()
        .cursor("homologacao", "11222333000181")
        .unwrap();
    assert_eq!(cursor.ult_nsu.valor(), 4);
    assert!(cursor.espera.is_some());
}

#[tokio::test]
async fn a_chamada_antes_da_hora_diz_quando_tentar_sem_ir_a_rede() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(DIST, lote(1, 1, &[doc_resumo(1, &notas[0].1)]))]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "em_dia");
    // nada no roteiro: se a segunda chamada fosse a rede, o transporte de teste derrubaria o teste
    let de_novo = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(de_novo.para_json()["status"], "aguarde");
    assert!(de_novo.erro().is_none(), "esperar nao e' falha");
    assert!(de_novo.frase.contains("10:00"), "{}", de_novo.frase);
    assert_eq!(c.gravador.servicos().len(), 1);
}

#[tokio::test]
async fn o_656_grava_o_bloqueio_e_a_proxima_chamada_diz_a_hora_sem_ir_a_rede() {
    let c = base();
    c.roteiro(vec![(DIST, bloqueio(0))]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "consumo_indevido");
    assert_eq!(r.para_json()["cstat"], "656");
    assert!(matches!(r.erro(), Some(Erro::Recusa { .. })));
    assert_eq!(r.erro().unwrap().codigo_saida(), 3);
    let texto =
        std::fs::read_to_string(pasta_recebidas(&c).join("cursor-homologacao-11222333000181.json"))
            .unwrap();
    assert!(texto.contains("consumo_indevido"), "{texto}");

    let de_novo = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(de_novo.para_json()["status"], "aguarde");
    assert!(de_novo.frase.contains("10:00"), "{}", de_novo.frase);
    assert_eq!(
        c.gravador.servicos().len(),
        1,
        "o bloqueio nao chama de novo"
    );
}

#[tokio::test]
async fn queda_no_meio_de_um_lote_nunca_pula_nsu() {
    let c = base();
    let notas = notas_de_teste(&c);
    let lote_dois = || {
        lote(
            4,
            4,
            &[doc_resumo(3, &notas[2].1), doc_resumo(4, &notas[0].1)],
        )
    };
    c.roteiro(vec![
        (
            DIST,
            lote(
                2,
                4,
                &[doc_resumo(1, &notas[0].1), doc_completa(2, &notas[1].0)],
            ),
        ),
        (DIST, lote_dois()),
    ]);
    // o arquivo do primeiro documento do segundo lote nao pode ser gravado (ha uma pasta no lugar dele)
    let mes = pasta_recebidas(&c).join("2026").join("10");
    std::fs::create_dir_all(mes.join(format!("{}-resNFe.xml", notas[2].1))).unwrap();
    let e = sincronizar(&c.ctx(), None).await.unwrap_err();
    assert!(matches!(e, Erro::Entrada(_)), "{e:?}");

    // o cursor ficou no fim do primeiro lote, que estava gravado
    let pasta = c.notas.recebidas().unwrap();
    assert_eq!(
        pasta
            .cursor("homologacao", "11222333000181")
            .unwrap()
            .ult_nsu
            .valor(),
        2
    );
    assert_eq!(pasta.listar().unwrap().len(), 2);

    // a causa some: a proxima chamada pede a partir do NSU 2, grava o mesmo lote e completa, sem repetir nem pular
    std::fs::remove_dir_all(mes.join(format!("{}-resNFe.xml", notas[2].1))).unwrap();
    c.roteiro(vec![(DIST, lote_dois())]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert!(r.erro().is_none());
    assert!(
        c.gravador
            .corpos()
            .last()
            .unwrap()
            .contains("<ultNSU>000000000000002</ultNSU>"),
        "o pedido recomeca de onde o cursor parou"
    );
    assert_eq!(
        pasta
            .cursor("homologacao", "11222333000181")
            .unwrap()
            .ult_nsu
            .valor(),
        4
    );
    assert_eq!(
        pasta.listar().unwrap().len(),
        3,
        "uma linha por NF-e, sem duplicar"
    );
}

#[tokio::test]
async fn documento_que_nao_abre_e_guardado_e_relido_na_vez_seguinte() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(
        DIST,
        lote(
            2,
            2,
            &[
                doc_resumo(1, &notas[0].1),
                doc_zip_bruto(2, "procNFe_v4.00.xsd", "bm9wZQ=="),
            ],
        ),
    )]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.contagem.ilegiveis, 1);
    assert_eq!(r.para_json()["cursor"]["ilegiveis"][0], "000000000000002");
    assert!(pasta_recebidas(&c)
        .join("outros")
        .join("000000000000002-ilegivel.b64")
        .is_file());

    // a vez seguinte (ainda dentro da espera): o consNSU do 2 traz a nota completa
    c.roteiro(vec![(DIST, lote(2, 2, &[doc_completa(2, &notas[1].0)]))]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "aguarde");
    assert_eq!(r.relidos, 1);
    assert!(r.para_json()["cursor"]["ilegiveis"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(c
        .gravador
        .corpos()
        .last()
        .unwrap()
        .contains("<consNSU><NSU>000000000000002</NSU></consNSU>"));
    assert_eq!(
        c.notas
            .recebidas()
            .unwrap()
            .registro(&notas[1].1)
            .unwrap()
            .situacao,
        SituacaoRecebida::Completa
    );
}

/// O documento que o Ambiente Nacional nao tem mais nao para a releitura dos outros, e continua dito: ninguem o leu.
#[tokio::test]
async fn o_ilegivel_que_nao_se_acha_mais_nao_para_os_outros_nem_some() {
    let c = base();
    let notas = notas_de_teste(&c);
    let ruim = |n| doc_zip_bruto(n, "procNFe_v4.00.xsd", "bm9wZQ==");
    c.roteiro(vec![(DIST, lote(2, 2, &[ruim(1), ruim(2)]))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    c.roteiro(vec![
        (
            DIST,
            envelope(&ret_dist("137", "Nenhum documento localizado", 2, 2, &[])),
        ),
        (DIST, lote(2, 2, &[doc_completa(2, &notas[1].0)])),
    ]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.relidos, 1);
    assert_eq!(
        r.para_json()["cursor"]["ilegiveis"],
        serde_json::json!(["000000000000001"])
    );
}

/// O cursor ja passou pela faixa que o Ambiente Nacional nao guarda mais: a falha de depois ainda a diz.
#[tokio::test]
async fn a_faixa_perdida_se_diz_mesmo_que_a_releitura_falhe() {
    let mut ditas = 0;
    for n in 1..400 {
        let c = base();
        let notas = notas_de_teste(&c);
        let ruim = doc_zip_bruto(2, "procNFe_v4.00.xsd", "bm9wZQ==");
        c.roteiro(vec![(
            DIST,
            lote(2, 900, &[doc_resumo(1, &notas[0].1), ruim]),
        )]);
        sincronizar(&c.ctx(), Some(1)).await.unwrap();
        // do 2 para o 900, e a releitura do 2 bate no limite de consultas
        c.roteiro(vec![
            (DIST, lote(900, 900, &[doc_resumo(900, &notas[1].1)])),
            (DIST, bloqueio(0)),
        ]);
        falha::ligar(Defeito::SoLeitura, n);
        let r = sincronizar(&c.ctx(), None).await;
        let falhou = falha::desligar().is_some();
        if c.gravador.restantes() == 0 {
            let texto = match r {
                Ok(r) => r.para_json().to_string(),
                Err(e) => {
                    ditas += 1;
                    e.mensagem()
                }
            };
            assert!(texto.contains("000000000000003"), "{n}: {texto}");
        }
        if !falhou {
            break;
        }
    }
    assert!(ditas > 0);
}

/// A busca do documento que faltava falha: a fila em dia, e a espera de depois, ainda dizem que falta um.
#[tokio::test]
async fn o_que_falta_no_meio_da_fila_se_diz_ate_chegar() {
    let c = base();
    let notas = notas_de_teste(&c);
    let recusa = || envelope(&ret_dist("999", "Rejeicao: Erro nao catalogado", 0, 0, &[]));
    c.roteiro(vec![
        (DIST, lote(1, 9, &[doc_resumo(1, &notas[0].1)])),
        (DIST, lote(3, 3, &[doc_resumo(3, &notas[2].1)])),
        (DIST, recusa()),
    ]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "em_dia");
    assert!(r.frase.contains("Ainda falta"), "{}", r.frase);
    // e por que a busca dele parou
    assert!(r.frase.contains("Erro nao catalogado"), "{}", r.frase);
    // na espera a fila nao anda, mas o que falta ja se busca
    c.roteiro(vec![(DIST, recusa())]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "aguarde");
    assert!(r.frase.contains("Ainda falta"), "{}", r.frase);
    // sem resposta, o motivo nao diz "nada foi gravado": o lote desta busca pode ter sido
    c.roteiro(vec![(DIST, tempo())]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert!(r.frase.contains("nao respondeu"), "{}", r.frase);
    assert!(!r.frase.contains("nada foi gravado"), "{}", r.frase);
    // o bloqueio na releitura de outro nao apaga o motivo deste
    let dois = base();
    let ruim = doc_zip_bruto(1, "procNFe_v4.00.xsd", "bm9wZQ==");
    dois.roteiro(vec![(DIST, lote(1, 9, &[ruim]))]);
    sincronizar(&dois.ctx(), Some(1)).await.unwrap();
    dois.roteiro(vec![
        (DIST, lote(3, 3, &[doc_resumo(3, &notas[2].1)])),
        (DIST, recusa()),
        (DIST, bloqueio(0)),
    ]);
    let r = sincronizar(&dois.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "consumo_indevido");
    assert!(r.frase.contains("Erro nao catalogado"), "{}", r.frase);
    // no bloqueio nada sai: o que falta se diz sem motivo proprio
    let bloqueada = base();
    bloqueada.roteiro(vec![
        (DIST, lote(1, 9, &[doc_resumo(1, &notas[0].1)])),
        (DIST, lote(3, 3, &[doc_resumo(3, &notas[2].1)])),
        (DIST, bloqueio(0)),
    ]);
    sincronizar(&bloqueada.ctx(), None).await.unwrap();
    let r = sincronizar(&bloqueada.ctx(), None).await.unwrap();
    assert_eq!(r.para_json()["status"], "aguarde");
    assert!(r.frase.contains("Ainda falta"), "{}", r.frase);
    assert!(!r.frase.contains("parou nele"), "{}", r.frase);
    c.roteiro(vec![(DIST, lote(2, 3, &[doc_resumo(2, &notas[1].1)]))]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(r.contagem.total(), 1);
    assert!(!r.frase.contains("Ainda falta"), "{}", r.frase);
}

/// A hora que so' a frase sabe nunca vem antes da espera: os segundos vao para o minuto seguinte.
#[test]
fn a_hora_que_a_pasta_nao_guardou_vai_para_o_minuto_seguinte() {
    for (ate, dita) in [
        ("2026-10-03T13:00:59Z", "10:01"),
        ("2026-10-03T13:00:01Z", "10:01"),
        ("2026-10-03T13:00:00Z", "10:00"),
    ] {
        let e = super::recebidas::sem_guardar_a_espera(
            crate::notas::ErroNotas::Gravacao,
            Some(ate.parse().unwrap()),
        );
        assert!(e.mensagem().contains(dita), "{ate}: {}", e.mensagem());
    }
}

/// A rede que cai na releitura segue falha de rede (saida 4), mesmo com a faixa perdida na frase.
#[tokio::test]
async fn a_rede_que_cai_depois_da_faixa_perdida_segue_erro_de_rede() {
    let e = super::recebidas::com_as_faixas(
        &Erro::Rede("sem resposta".into()),
        &[rustnf::nfe::sefaz::dfe::FaixaNsu {
            inicio: rustnf::nfe::sefaz::dfe::Nsu::ler("3").unwrap(),
            fim: rustnf::nfe::sefaz::dfe::Nsu::ler("899").unwrap(),
        }],
    );
    assert_eq!(e.codigo_saida(), 4, "{e:?}");
    assert!(e.mensagem().contains("000000000000003"), "{e:?}");
}

/// A falha ao gravar o NSU que faltava so' manda guardar a hora de cabeca se a pasta nao a tem.
#[tokio::test]
async fn a_falha_na_lacuna_nao_diz_que_a_hora_ja_gravada_se_perdeu() {
    let (mut com_a_hora, mut sem_a_hora) = (0, 0);
    for n in 1..400 {
        let c = base();
        let notas = notas_de_teste(&c);
        c.roteiro(vec![(DIST, lote(1, 9, &[doc_resumo(1, &notas[0].1)]))]);
        sincronizar(&c.ctx(), Some(1)).await.unwrap();
        // o lote pula o 2 e poe a fila em dia; o 2 vem depois, sozinho
        c.roteiro(vec![
            (DIST, lote(3, 3, &[doc_resumo(3, &notas[2].1)])),
            (DIST, lote(2, 3, &[doc_resumo(2, &notas[1].1)])),
        ]);
        falha::ligar(Defeito::SoLeitura, n);
        let r = sincronizar(&c.ctx(), None).await;
        let falhou = falha::desligar().is_some();
        if let Err(e) = &r {
            let cursor = (c.notas.recebidas().unwrap())
                .cursor("homologacao", "11222333000181")
                .unwrap();
            let diz = e.mensagem().contains("nao guardou a hora");
            if cursor.espera.is_some() {
                assert!(!diz, "{n}: {}", e.mensagem());
                com_a_hora += 1;
            }
            sem_a_hora += usize::from(diz);
        }
        if !falhou {
            break;
        }
    }
    assert!(
        com_a_hora > 0 && sem_a_hora > 0,
        "{com_a_hora} {sem_a_hora}"
    );
}

#[tokio::test]
async fn manifesta_ciencia_e_confirmacao_pela_pasta() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(DIST, lote(1, 1, &[doc_resumo(1, &notas[0].1)]))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let chave = &notas[0].1;

    c.roteiro(vec![(
        EVT,
        evento(
            "135",
            "Evento registrado e vinculado a NF-e",
            "135260000000099",
        ),
    )]);
    let m = manifestar(&c.ctx(), chave, TipoManifestacao::Ciencia, None)
        .await
        .unwrap();
    assert!(m.erro().is_none(), "{:?}", m.erro());
    assert!(m.guardado);
    assert_eq!(m.situacao, Some(SituacaoRecebida::Ciencia));
    assert_eq!(m.para_json()["tipo"], "210210");
    let mes = pasta_recebidas(&c).join("2026").join("10");
    assert!(mes
        .join(format!("{chave}-210210-1-procEventoNFe.xml"))
        .is_file());
    assert!(c
        .gravador
        .corpos()
        .last()
        .unwrap()
        .contains("<tpEvento>210210</tpEvento>"));

    c.roteiro(vec![(
        EVT,
        evento(
            "135",
            "Evento registrado e vinculado a NF-e",
            "135260000000100",
        ),
    )]);
    let m = manifestar(&c.ctx(), chave, TipoManifestacao::Confirmacao, None)
        .await
        .unwrap();
    assert_eq!(m.situacao, Some(SituacaoRecebida::Confirmada));

    // a pasta sabe da confirmacao: ciencia depois dela (655) e a mesma confirmacao (573) nem saem da maquina
    c.roteiro(vec![]);
    for tipo in [TipoManifestacao::Ciencia, TipoManifestacao::Confirmacao] {
        let e = manifestar(&c.ctx(), chave, tipo, None).await.unwrap_err();
        assert!(matches!(e, Erro::Recusa { .. }), "{e:?}");
    }
    // nao realizada pede justificativa
    let e = manifestar(&c.ctx(), chave, TipoManifestacao::NaoRealizada, None)
        .await
        .unwrap_err();
    assert!(e.mensagem().contains("xJust"), "{}", e.mensagem());
    assert_eq!(
        c.notas
            .recebidas()
            .unwrap()
            .registro(chave)
            .unwrap()
            .eventos
            .len(),
        2
    );
}

#[tokio::test]
async fn a_recusa_do_ambiente_nacional_nao_guarda_nada_e_vira_codigo_de_saida() {
    let c = base();
    let (_, chave) = proc_nfe(&c.config, 9);
    c.roteiro(vec![(
        EVT,
        evento("596", "Rejeicao: prazo de manifestacao vencido", ""),
    )]);
    let m = manifestar(&c.ctx(), &chave, TipoManifestacao::Ciencia, None)
        .await
        .unwrap();
    assert!(!m.guardado);
    assert_eq!(m.para_json()["status"], "rejeitado");
    assert_eq!(m.erro().unwrap().codigo_saida(), 3);
    assert!(c.notas.recebidas().unwrap().listar().unwrap().is_empty());
}

#[tokio::test]
async fn baixar_sem_ciencia_diz_que_veio_so_o_resumo_e_com_ciencia_traz_a_nota() {
    let c = base();
    let (proc, chave) = proc_nfe(&c.config, 1);
    c.roteiro(vec![(DIST, lote(1, 1, &[doc_resumo(1, &chave)]))]);
    let b = baixar(&c.ctx(), &chave, false).await.unwrap();
    assert!(!b.completa);
    assert!(b.frase.contains("--ciencia"), "{}", b.frase);
    assert_eq!(b.erro().unwrap().codigo_saida(), 3);
    assert!(
        c.gravador.corpos()[0].contains(&format!("<consChNFe><chNFe>{chave}</chNFe></consChNFe>"))
    );

    // com a ciencia: consulta, registra a ciencia (evento fiscal) e consulta de novo
    c.roteiro(vec![
        (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
        (
            EVT,
            evento(
                "135",
                "Evento registrado e vinculado a NF-e",
                "135260000000099",
            ),
        ),
        (DIST, lote(2, 2, &[doc_completa(2, &proc)])),
    ]);
    let b = baixar(&c.ctx(), &chave, true).await.unwrap();
    assert!(b.completa, "{}", b.frase);
    assert!(b.erro().is_none(), "{:?}", b.erro());
    assert_eq!(b.situacao, Some(SituacaoRecebida::Ciencia));
    assert_eq!(b.para_json()["ciencia"]["tipo"], "210210");
    assert_eq!(c.gravador.servicos(), [DIST, DIST, EVT, DIST]);
    let xml = c.notas.recebidas().unwrap().ler_xml(&chave).unwrap();
    assert!(
        xml.contains("<nfeProc"),
        "a nota completa vale mais que o resumo"
    );
}

/// A pasta que falha em qualquer ponto da baixa com ciencia: a ciencia registrada se diz, e a falha da pasta nao vira recusa da nota.
#[tokio::test]
async fn a_pasta_que_falha_na_baixa_nao_esconde_a_ciencia_nem_vira_recusa() {
    use crate::disco::falha::{desligar, ligar, Defeito};
    let (mut avisou, mut nao_leu) = (0, 0);
    for n in 1..200 {
        let c = base();
        let (proc, chave) = proc_nfe(&c.config, 1);
        c.roteiro(vec![
            (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
            (
                EVT,
                evento(
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    "135260000000099",
                ),
            ),
            (DIST, lote(2, 2, &[doc_completa(2, &proc)])),
        ]);
        ligar(Defeito::Preso, n);
        let r = baixar(&c.ctx(), &chave, true).await;
        let Some((_, onde)) = desligar() else {
            break;
        };
        let registrou = c.gravador.servicos().iter().any(|s| *s == EVT);
        match r {
            Ok(b) if registrou && !b.completa => {
                let dita = b.ciencia.as_ref().is_some_and(|m| m.resultado.registrado());
                assert!(
                    dita && b.frase.contains("ciencia foi registrada"),
                    "{n} {onde}: {}",
                    b.frase
                );
                assert!(
                    !matches!(b.erro(), Some(Erro::Recusa { .. })),
                    "{n} {onde}: {:?}",
                    b.erro()
                );
                avisou += 1;
                nao_leu += u32::from(b.nao_leu.is_some());
                assert_eq!(b.para_json()["pasta_nao_lida"] == true, b.nao_leu.is_some());
            }
            Ok(_) => {}
            Err(e) => assert!(!registrou, "{n} {onde}: {e}"),
        }
    }
    assert!(avisou > 0 && nao_leu > 0);
}

/// A ciencia entrou na SEFAZ e a pasta nao a gravou, ou a consulta de depois nao teve resposta: o resultado diz que ela esta
/// registrada. Antes virava erro, e a tela dizia que nada tinha saido.
#[tokio::test]
async fn a_ciencia_registrada_nao_se_esconde_na_falha_de_depois() {
    let registrada = || {
        (
            EVT,
            evento(
                "135",
                "Evento registrado e vinculado a NF-e",
                "135260000000099",
            ),
        )
    };
    let c = base();
    let (proc, chave) = proc_nfe(&c.config, 1);
    // a segunda consulta fica sem resposta
    c.roteiro(vec![
        (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
        registrada(),
        (DIST, tempo()),
    ]);
    let b = baixar(&c.ctx(), &chave, true).await.unwrap();
    assert!(!b.completa);
    assert!(b.ciencia.as_ref().is_some_and(|m| m.guardado));
    assert_eq!(b.situacao, Some(SituacaoRecebida::Ciencia));
    assert!(
        b.frase.starts_with("A ciencia foi registrada.") && b.frase.contains("nao respondeu"),
        "{}",
        b.frase
    );

    // a nota completa veio e a pasta nao a gravou (o destino dela e' uma PASTA): a frase e o JSON dizem as duas coisas
    let c = base();
    let mes = pasta_recebidas(&c).join("2026").join("10");
    std::fs::create_dir_all(mes.join(format!("{chave}-procNFe.xml"))).unwrap();
    c.roteiro(vec![
        (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
        registrada(),
        (DIST, lote(2, 2, &[doc_completa(2, &proc)])),
    ]);
    let b = baixar(&c.ctx(), &chave, true).await.unwrap();
    assert!(b.ciencia.as_ref().is_some_and(|m| m.guardado));
    let j = b.para_json();
    for texto in [&j["frase"], &j["aviso"]] {
        let texto = texto.as_str().unwrap();
        assert!(
            texto.contains("a ciencia foi registrada, mas a busca da nota completa falhou"),
            "{texto}"
        );
    }

    // a falha da pasta segue como falha da pasta (saida 2), e nao como recusa da nota (3)
    assert_eq!(b.erro().unwrap().codigo_saida(), 2);

    // e qualquer outro erro da segunda consulta tambem leva a frase inteira
    let mut b = b;
    for e in [
        Erro::recusa("chNFe", "x"),
        Erro::Uso("x".into()),
        Erro::NaoEncontrada("x".into()),
        Erro::Rede("x".into()),
    ] {
        b.falha = Some(e.clone());
        let erro = b.erro().unwrap();
        assert_eq!(erro.codigo_saida(), e.codigo_saida());
        assert!(
            erro.mensagem().contains("a ciencia foi registrada"),
            "{erro:?}"
        );
    }

    // a pasta nao grava a ciencia E a segunda consulta esbarra no 656: o aviso e a hora aparecem os dois
    let c = base();
    let mes = pasta_recebidas(&c).join("2026").join("10");
    std::fs::create_dir_all(mes.join(format!("{chave}-210210-1-procEventoNFe.xml"))).unwrap();
    c.roteiro(vec![
        (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
        registrada(),
        (DIST, bloqueio(1)),
    ]);
    let b = baixar(&c.ctx(), &chave, true).await.unwrap();
    assert!(b.ciencia.as_ref().is_some_and(|m| !m.guardado));
    let j = b.para_json();
    let frase = j["frase"].as_str().unwrap();
    assert!(
        frase.contains("MESMA manifestacao") && frase.contains("10:00"),
        "{frase}"
    );
    assert_eq!(b.erro().unwrap().codigo_saida(), 3);

    // a pasta nao grava a ciencia e a segunda consulta so' traz o resumo: diz quando a nota completa chega
    let c = base();
    let mes = pasta_recebidas(&c).join("2026").join("10");
    std::fs::create_dir_all(mes.join(format!("{chave}-210210-1-procEventoNFe.xml"))).unwrap();
    c.roteiro(vec![
        (DIST, lote(1, 1, &[doc_resumo(1, &chave)])),
        registrada(),
        (DIST, lote(2, 2, &[doc_resumo(2, &chave)])),
    ]);
    let b = baixar(&c.ctx(), &chave, true).await.unwrap();
    assert!(
        b.frase.contains("proxima sincronizacao") && b.frase.contains("MESMA manifestacao"),
        "{}",
        b.frase
    );

    // o destino do evento e' uma PASTA: a gravacao falha
    let c = base();
    c.roteiro(vec![(DIST, lote(1, 1, &[doc_resumo(1, &chave)]))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let mes = pasta_recebidas(&c).join("2026").join("10");
    std::fs::create_dir_all(mes.join(format!("{chave}-210210-1-procEventoNFe.xml"))).unwrap();
    c.roteiro(vec![registrada()]);
    let m = manifestar(&c.ctx(), &chave, TipoManifestacao::Ciencia, None)
        .await
        .unwrap();
    assert!(m.erro().is_none() && !m.guardado);
    let j = m.para_json();
    assert_eq!(j["status"], "registrado");
    let aviso = j["aviso"].as_str().unwrap();
    assert!(
        aviso.contains("MESMA manifestacao")
            && aviso.contains("Motivo: nao foi possivel gravar na pasta de notas"),
        "{aviso}"
    );
}

#[tokio::test]
async fn listar_filtra_por_situacao_e_busca_sem_usar_a_rede() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(
        DIST,
        lote(
            2,
            2,
            &[doc_resumo(1, &notas[0].1), doc_completa(2, &notas[1].0)],
        ),
    )]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let so = |situacao, busca: &str| {
        listar(
            &c.notas,
            &FiltroRecebidas {
                situacao,
                busca: busca.to_string(),
            },
        )
        .unwrap()
    };
    assert_eq!(so(None, "").len(), 2);
    assert_eq!(so(Some(SituacaoRecebida::Completa), "").len(), 1);
    assert_eq!(
        so(None, "loja de teste").len(),
        2,
        "o nome casa sem acento nem caixa"
    );
    assert_eq!(so(None, &notas[0].1).len(), 1);
    // o `Id` copiado do XML
    assert_eq!(so(None, &format!("NFe{}", notas[0].1)).len(), 1);
    assert_eq!(so(None, &format!("chave {}", notas[0].1)).len(), 1);
    assert_eq!(so(None, "nao existe").len(), 0);
    assert_eq!(c.gravador.servicos().len(), 1);
}

/// A chave do fornecedor de CNPJ alfanumerico tem letras no meio: so' com os digitos dela, a busca nao acha a nota.
#[tokio::test]
async fn a_busca_acha_a_recebida_pela_chave_com_letras() {
    let c = base();
    let mut fornecedor = c.config.clone();
    fornecedor.emitente.cnpj = "12ABC34501DE35".into();
    let (xml, chave) = proc_nfe(&fornecedor, 1);
    assert!(chave.contains("12ABC34501DE35"), "{chave}");
    let outra = proc_nfe(&c.config, 2);
    c.roteiro(vec![(
        DIST,
        lote(2, 2, &[doc_completa(1, &xml), doc_completa(2, &outra.0)]),
    )]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let em_grupos = rustnf::chave_dfe::formatar(&chave).to_lowercase();
    for busca in [
        chave.as_str(),
        &em_grupos,
        &format!("NFe{chave}"),
        &chave[..24],
        "12.ABC.345/01DE-35",
    ] {
        let achadas = listar(
            &c.notas,
            &FiltroRecebidas {
                situacao: None,
                busca: busca.to_string(),
            },
        )
        .unwrap();
        let chaves: Vec<&str> = achadas.iter().map(|r| r.chave.as_str()).collect();
        assert_eq!(chaves, [chave.as_str()], "{busca}");
    }
}

#[tokio::test]
async fn sem_cnpj_ou_sem_pasta_a_mensagem_diz_o_que_configurar() {
    let c = base();
    let mut sem_cnpj = c.config.clone();
    sem_cnpj.emitente.cnpj.clear();
    let ctx = crate::nfe::Contexto::novo(&c.cliente, &c.certificado, &sem_cnpj, Some(&c.notas));
    let e = sincronizar(&ctx, None).await.unwrap_err();
    assert!(e.mensagem().contains("[emitente].cnpj"), "{}", e.mensagem());
    let sem_pasta = crate::nfe::Contexto::novo(&c.cliente, &c.certificado, &c.config, None);
    assert!(matches!(
        sincronizar(&sem_pasta, None).await,
        Err(Erro::Uso(_))
    ));
    assert!(matches!(
        sincronizar(&c.ctx(), Some(0)).await,
        Err(Erro::Uso(_))
    ));
}

#[tokio::test]
async fn evento_completo_de_terceiro_e_guardado_ao_lado_da_nota() {
    let c = base();
    let notas = notas_de_teste(&c);
    let chave = &notas[1].1;
    c.roteiro(vec![(
        DIST,
        lote(
            2,
            2,
            &[
                doc_completa(1, &notas[1].0),
                doc_zip(
                    2,
                    "procEventoNFe_v1.00.xsd",
                    &proc_evento(chave, "110110", 1),
                ),
            ],
        ),
    )]);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!((r.contagem.notas, r.contagem.eventos), (1, 1));
    let mes = pasta_recebidas(&c).join("2026").join("10");
    assert!(mes
        .join(format!("{chave}-110110-1-procEventoNFe.xml"))
        .is_file());
    let linha = c.notas.recebidas().unwrap().registro(chave).unwrap();
    assert_eq!(linha.eventos.len(), 1);
    assert_eq!(
        linha.situacao,
        SituacaoRecebida::Completa,
        "carta de correcao nao muda a situacao"
    );
}

#[tokio::test]
async fn a_fila_diz_a_ultima_busca_e_a_espera_so_enquanto_vale() {
    let c = base();
    let antes = fila(&c.notas, &c.config, agora()).unwrap();
    assert!(
        antes.ultima_busca.is_none(),
        "quem nunca buscou nao tem ultima busca"
    );
    assert!(antes.espera.is_none());
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(DIST, lote(1, 1, &[doc_resumo(1, &notas[0].1)]))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let f = fila(&c.notas, &c.config, agora()).unwrap();
    assert!(f.ultima_busca.is_some());
    let ate = f.espera.expect("a fila em dia manda esperar").ate;
    // a espera some quando o instante passa
    let depois = fila(&c.notas, &c.config, ate + chrono::Duration::seconds(1)).unwrap();
    assert!(depois.espera.is_none());
    assert_eq!(depois.ilegiveis, 0);
}

#[tokio::test]
async fn o_danfe_da_recebida_so_sai_da_nota_completa_e_fica_ao_lado_dela() {
    let c = base();
    let notas = notas_de_teste(&c);
    c.roteiro(vec![(
        DIST,
        lote(
            2,
            2,
            &[doc_resumo(1, &notas[0].1), doc_completa(2, &notas[1].0)],
        ),
    )]);
    sincronizar(&c.ctx(), None).await.unwrap();
    // o resumo nao e' uma nota: sem DANFE
    let e = danfe_da_recebida(&c.notas, &c.config, &notas[0].1).unwrap_err();
    assert!(matches!(e, Erro::Recusa { .. }), "{e:?}");
    let pasta = c.notas.recebidas().unwrap();
    assert!(pasta.guardar_danfe(&notas[0].1, b"%PDF").is_err());
    // a completa gera o PDF e o guarda ao lado do procNFe
    let pdf = danfe_da_recebida(&c.notas, &c.config, &notas[1].1)
        .unwrap()
        .bytes;
    assert!(pdf.starts_with(b"%PDF"));
    let onde = pasta.guardar_danfe(&notas[1].1, &pdf).unwrap();
    assert_eq!(
        onde,
        pasta
            .caminho_do_proc(&notas[1].1)
            .unwrap()
            .with_extension("pdf")
    );
    assert_eq!(std::fs::read(&onde).unwrap(), pdf);
    // fora da pasta
    let outra = "1".repeat(44);
    assert!(danfe_da_recebida(&c.notas, &c.config, &outra).is_err());
}

/// Dez ilegiveis que o Ambiente Nacional nao tem mais nao tiram a vez do 11o, e na terceira resposta deixam de ser pedidos.
#[tokio::test]
async fn os_que_nao_existem_mais_perdem_a_vez_e_deixam_de_ser_pedidos() {
    let c = base();
    let notas = notas_de_teste(&c);
    let ruins: Vec<_> = (1..=11)
        .map(|n| doc_zip_bruto(n, "procNFe_v4.00.xsd", "bm9wZQ=="))
        .collect();
    c.roteiro(vec![(DIST, lote(11, 11, &ruins))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    let nao_ha = || {
        let motivo = "Nenhum documento localizado";
        (DIST, envelope(&ret_dist("137", motivo, 11, 11, &[])))
    };
    // os dez primeiros nao existem mais
    c.roteiro((0..10).map(|_| nao_ha()).collect());
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!((r.relidos, c.gravador.restantes()), (0, 0));
    // agora o 11o e' o primeiro da vez
    let mut vez = vec![(DIST, lote(11, 11, &[doc_completa(11, &notas[1].0)]))];
    vez.extend((0..9).map(|_| nao_ha()));
    c.roteiro(vez);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!((r.relidos, c.gravador.restantes()), (1, 0));
    // o que falta perguntar ate' a terceira vez de cada um: 30 respostas, 19 ja' dadas
    c.roteiro((0..11).map(|_| nao_ha()).collect());
    for _ in 0..3 {
        sincronizar(&c.ctx(), None).await.unwrap();
    }
    assert_eq!(c.gravador.restantes(), 0);
    let cursor = sincronizar(&c.ctx(), None).await.unwrap().para_json()["cursor"].clone();
    assert_eq!(cursor["ilegiveis"], serde_json::json!([]));
    assert_eq!(cursor["ilegiveis_sem_volta"].as_array().unwrap().len(), 10);
    // e a fila continua dizendo que ha' documento que nunca se leu
    let fila = fila(&c.notas, &c.config, chrono::Utc::now()).unwrap();
    assert_eq!(fila.ilegiveis, 10);
}

/// A espera gravada com o relogio adiantado nao prende a busca, e nao se mostra a quem le o cursor.
#[test]
fn a_espera_que_a_busca_ignora_nao_sai_no_cursor() {
    use rustnf::nfe::sefaz::dfe::{Cursor, Espera, MotivoEspera};
    let c = base();
    let agora = chrono::Utc::now();
    for (horas, sai) in [(24 * 31, false), (1, true), (-5, true)] {
        let mut cursor = Cursor::novo();
        cursor.espera = Some(Espera {
            ate: agora + chrono::Duration::hours(horas),
            motivo: MotivoEspera::FilaEmDia,
        });
        let arquivo = pasta_recebidas(&c).join("cursor-homologacao-11222333000181.json");
        std::fs::create_dir_all(pasta_recebidas(&c)).unwrap();
        std::fs::write(arquivo, cursor.para_json()).unwrap();
        let v = super::recebidas::cursor(&c.notas, &c.config).unwrap();
        assert_eq!(v["espera_ate"].is_string(), sai, "{horas} h: {v}");
    }
}

/// O ilegivel que volta ilegivel, e o que a SEFAZ recusa, perdem a vez: os outros tambem se pedem. Nenhum deles sai da fila.
#[tokio::test]
async fn os_que_nao_abrem_de_novo_nao_seguram_os_outros() {
    let c = base();
    let notas = notas_de_teste(&c);
    let ruim = |n| doc_zip_bruto(n, "procNFe_v4.00.xsd", "bm9wZQ==");
    let ruins: Vec<_> = (1..=11).map(ruim).collect();
    c.roteiro(vec![(DIST, lote(11, 11, &ruins))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    // o primeiro e' recusado, e o resto fica para a proxima vez
    let recusa = ret_dist("999", "Erro nao catalogado", 11, 11, &[]);
    c.roteiro(vec![(DIST, envelope(&recusa))]);
    sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!(c.gravador.restantes(), 0);
    // do 2 em diante: nove voltam ilegiveis, e o 11 abre
    let mut vez: Vec<_> = (2..=10).map(|n| (DIST, lote(11, 11, &[ruim(n)]))).collect();
    vez.push((DIST, lote(11, 11, &[doc_completa(11, &notas[1].0)])));
    c.roteiro(vez);
    let r = sincronizar(&c.ctx(), None).await.unwrap();
    assert_eq!((r.relidos, c.gravador.restantes()), (1, 0));
    let fila = fila(&c.notas, &c.config, chrono::Utc::now()).unwrap();
    assert_eq!(fila.ilegiveis, 10, "os outros seguem na fila");
}
