// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os eventos de entrega pela pasta de notas: a sequencia, o evento valendo, o protocolo do cancelamento e a nota que
//! nao se cancela com entrega registrada (826).

use super::testes_comuns::*;
use super::{
    cancelar, cancelar_entrega, comprovar_entrega, consultar, corrigir, emitir, entregas_valendo,
    registrar_insucesso,
};
use super::{DadosComprovante, DadosInsucesso};
use crate::erro::Erro;
use crate::notas::nfe::Situacao;
use chrono::DateTime;
use rustnf::nfe::sefaz::evento::{hash_entrega, MotivoInsucesso, TipoEntrega};

const NPROT_EVT: &str = "135260000000077";
const IMAGEM: &[u8] = b"assinatura do recebedor";

async fn com_nota(rotulo: &str, depois: Vec<(&'static str, Resp)>) -> (Cenario, String) {
    let c = Cenario::novo(
        rotulo,
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    c.roteiro(depois);
    (c, e.chave)
}

fn reg() -> Resp {
    evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT)
}

fn dados() -> DadosComprovante<'static> {
    DadosComprovante {
        entregue_em: DateTime::parse_from_rfc3339("2026-10-03T08:30:00-03:00").unwrap(),
        documento_recebedor: "123456789",
        nome_recebedor: "Maria da Conceicao",
        imagem: IMAGEM,
        posicao: None,
    }
}

fn dados_insucesso() -> DadosInsucesso<'static> {
    DadosInsucesso {
        tentativa_em: DateTime::parse_from_rfc3339("2026-10-03T08:30:00-03:00").unwrap(),
        tentativa: Some(1),
        motivo: MotivoInsucesso::RecusaDoRecebedor,
        justificativa: None,
        imagem: IMAGEM,
        posicao: None,
    }
}

fn campo(e: &Erro) -> &str {
    match e {
        Erro::Recusa { campo, .. } => campo,
        _ => "",
    }
}

#[tokio::test]
async fn comprovante_guarda_o_evento_com_o_hash_da_imagem_e_nao_muda_a_situacao() {
    let (c, chave) = com_nota("nfe-entrega", vec![(EVT, reg())]).await;
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    assert!(r.guardado);
    assert_eq!(r.situacao, Some(Situacao::Autorizada));
    let j = r.para_json();
    assert_eq!(
        (
            j["tipo"].as_str(),
            j["sequencia"].as_u64(),
            j["protocolo"].as_str()
        ),
        (Some("110130"), Some(1), Some(NPROT_EVT))
    );
    let corpo = c.gravador.corpos().last().unwrap().clone();
    assert!(corpo.contains("<cOrgao>91</cOrgao>"));
    assert!(corpo.contains(&format!(
        "<hashComprovante>{}</hashComprovante>",
        hash_entrega(&chave, IMAGEM)
    )));
    assert!(corpo.contains("<verAplic>rustnf "));
    let reg = c.notas.registro(&chave).unwrap();
    assert!(reg
        .eventos
        .iter()
        .any(|e| e.tipo == "110130" && e.sequencia == 1));
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    assert!(dir
        .join(format!("{chave}-110130-1-procEventoNFe.xml"))
        .is_file());
}

#[tokio::test]
async fn segundo_comprovante_so_depois_de_cancelar_e_a_sequencia_sobe() {
    let (c, chave) = com_nota(
        "nfe-entrega-seq",
        vec![(EVT, reg()), (EVT, reg()), (EVT, reg())],
    )
    .await;
    let valendo = |c: &Cenario| entregas_valendo(&c.notas.registro(&chave).unwrap());
    assert!(valendo(&c).is_empty());
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert_eq!(valendo(&c), [TipoEntrega::Comprovante]);
    // o segundo, com o primeiro valendo: recusado antes da rede (825)
    let antes = c.gravador.corpos().len();
    let e = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap_err();
    assert!(e.mensagem().contains("825"), "{e:?}");
    assert_eq!(c.gravador.corpos().len(), antes);
    // o cancelamento usa a sequencia e o protocolo do comprovante guardado
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert!(r.erro().is_none());
    let corpo = c.gravador.corpos().last().unwrap().clone();
    assert!(corpo.contains("<tpEvento>110131</tpEvento><nSeqEvento>1</nSeqEvento>"));
    assert!(corpo.contains(&format!("<nProtEvento>{NPROT_EVT}</nProtEvento>")));
    assert!(valendo(&c).is_empty(), "cancelado nao vale");
    // agora o segundo sai com a sequencia 2
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert_eq!(r.para_json()["sequencia"], 2);
    assert_eq!(valendo(&c), [TipoEntrega::Comprovante]);
    // e nao ha o que cancelar de insucesso
    let e = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Insucesso, None, None)
        .await
        .unwrap_err();
    assert_eq!(campo(&e), "tpEvento");
}

#[tokio::test]
async fn insucesso_vai_a_svrs_e_a_nota_com_entrega_nao_se_cancela_antes_de_cancelar_o_evento() {
    let (c, chave) = com_nota(
        "nfe-insucesso",
        vec![(EVT, reg()), (EVT, reg()), (EVT, reg())],
    )
    .await;
    let r = registrar_insucesso(&c.ctx(), &chave, &dados_insucesso(), None)
        .await
        .unwrap();
    assert!(r.erro().is_none());
    let corpo = c.gravador.corpos().last().unwrap().clone();
    assert!(corpo.contains("<cOrgao>92</cOrgao>"));
    assert!(corpo.contains("<tpMotivo>2</tpMotivo>"));
    // cancelar a NF-e com o insucesso valendo: recusado antes da rede (826)
    let antes = c.gravador.corpos().len();
    let e = cancelar(&c.ctx(), &chave, "Cancelamento por erro no pedido", None)
        .await
        .unwrap_err();
    assert!(
        e.mensagem().contains("826") && e.mensagem().contains("insucesso"),
        "{e:?}"
    );
    assert_eq!(c.gravador.corpos().len(), antes);
    cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Insucesso, None, None)
        .await
        .unwrap();
    assert!(c
        .gravador
        .corpos()
        .last()
        .unwrap()
        .contains("<tpEvento>110193</tpEvento>"));
    let r = cancelar(&c.ctx(), &chave, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    assert_eq!(r.situacao, Some(Situacao::Cancelada));
}

#[tokio::test]
async fn evento_rejeitado_nao_guarda_e_a_sequencia_fica_livre() {
    let (c, chave) = com_nota(
        "nfe-entrega-rej",
        vec![
            (
                EVT,
                evento(
                    "821",
                    "Rejeicao: Data-Hora de Entrega superior a data de emissao do evento",
                    "",
                ),
            ),
            (EVT, reg()),
        ],
    )
    .await;
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert!(r.erro().is_some() && !r.guardado);
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert_eq!(r.para_json()["sequencia"], 1);
}

#[tokio::test]
async fn fora_da_pasta_exige_sequencia_e_o_cancelamento_exige_protocolo_e_sequencia() {
    let (c, _) = com_nota("nfe-entrega-fora", vec![(EVT, reg())]).await;
    let chave = "35261011222333000181550010000099991123456785";
    let e = comprovar_entrega(&c.ctx(), chave, &dados(), None)
        .await
        .unwrap_err();
    assert!(matches!(e, Erro::Uso(_)), "{e:?}");
    let e = cancelar_entrega(
        &c.ctx(),
        chave,
        TipoEntrega::Comprovante,
        Some(NPROT_EVT),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(e, Erro::Uso(_)), "{e:?}");
    let e = registrar_insucesso(&c.ctx(), chave, &dados_insucesso(), Some(21))
        .await
        .unwrap_err();
    assert_eq!(campo(&e), "nSeqEvento");
}

#[tokio::test]
async fn imagem_vazia_e_recusada_antes_da_rede() {
    let (c, chave) = com_nota("nfe-entrega-vazia", vec![]).await;
    let d = DadosComprovante {
        imagem: b"",
        ..dados()
    };
    let e = comprovar_entrega(&c.ctx(), &chave, &d, None)
        .await
        .unwrap_err();
    assert_eq!(campo(&e), "imagem");
    let d = DadosInsucesso {
        imagem: b"",
        ..dados_insucesso()
    };
    let e = registrar_insucesso(&c.ctx(), &chave, &d, None)
        .await
        .unwrap_err();
    assert_eq!(campo(&e), "imagem");
    assert_eq!(c.gravador.corpos().len(), 1, "so' a emissao foi a rede");
}

#[tokio::test]
async fn com_outro_envio_de_entrega_no_ar_o_evento_e_o_cancelamento_da_nota_esperam_a_vez() {
    let (c, chave) = com_nota("nfe-entrega-vez", vec![(EVT, reg())]).await;
    {
        let ctx = c.ctx();
        let _outro = ctx.notas.unwrap().vez_da_entrega().unwrap();
        let e = comprovar_entrega(&ctx, &chave, &dados(), None)
            .await
            .unwrap_err();
        assert!(e.mensagem().contains("evento de entrega"), "{e:?}");
        let e = cancelar_entrega(&ctx, &chave, TipoEntrega::Comprovante, None, None)
            .await
            .unwrap_err();
        assert!(e.mensagem().contains("evento de entrega"), "{e:?}");
        let e = cancelar(&ctx, &chave, "Cancelamento por erro no pedido", None)
            .await
            .unwrap_err();
        assert!(e.mensagem().contains("evento de entrega"), "{e:?}");
        assert_eq!(c.gravador.corpos().len(), 1, "nada foi a rede");
    }
    // a vez solta: o comprovante sai
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert!(r.erro().is_none());
}

/// A pasta e' a mesma nos dois ambientes: com a configuracao no outro, nada da nota vai a SEFAZ (que responderia que ela nao
/// existe e mandaria reenvia-la), e a pasta nao muda.
#[tokio::test]
async fn a_nota_do_outro_ambiente_nao_se_consulta_nem_leva_evento() {
    let (mut c, chave) = com_nota("nfe-outro-ambiente", vec![]).await;
    c.config.nfe.ambiente = "producao".into();
    c.cliente = cliente(&c.config, c.gravador.clone());
    let antes = c.gravador.corpos().len();
    let ctx = c.ctx();
    let recusas = [
        cancelar(&ctx, &chave, "Cancelamento por erro no pedido", None)
            .await
            .map(drop),
        corrigir(&ctx, &chave, "Endereco de entrega: numero 20", None)
            .await
            .map(drop),
        consultar(&ctx, &chave).await.map(drop),
        comprovar_entrega(&ctx, &chave, &dados(), None)
            .await
            .map(drop),
        registrar_insucesso(&ctx, &chave, &dados_insucesso(), None)
            .await
            .map(drop),
        cancelar_entrega(&ctx, &chave, TipoEntrega::Comprovante, None, None)
            .await
            .map(drop),
    ];
    for (i, r) in recusas.into_iter().enumerate() {
        let e = r.unwrap_err();
        assert!(
            e.mensagem().contains("e' de homologacao")
                && e.mensagem().contains("volte ao ambiente dela"),
            "{i}: {e:?}"
        );
    }
    assert_eq!(c.gravador.corpos().len(), antes, "nada foi a rede");
    assert_eq!(
        c.notas.registro(&chave).unwrap().situacao,
        Situacao::Autorizada
    );
}
