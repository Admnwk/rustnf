// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O evento que a SEFAZ registrou e cuja resposta se perdeu: a consulta da nota o traz para a pasta, e a carta de correcao e
//! o comprovante seguintes nao ficam presos na rejeicao 573.

use super::testes_comuns::*;
use super::{
    cancelar_entrega, comprovar_entrega, consultar, corrigir, emitir, entregas_valendo,
    DadosComprovante,
};
use crate::notas::nfe::Situacao;
use chrono::DateTime;
use rustnf::nfe::sefaz::evento::TipoEntrega;

const NPROT_EVT: &str = "135260000000077";
const NPROT_PERDIDO: &str = "135260000000055";
const PERDIDA: &str = "Corrigir o nome da transportadora";
const NOVA: &str = "Corrigir o complemento do endereco";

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

fn duplicado() -> Resp {
    evento("573", "Rejeicao: Duplicidade de Evento", "")
}

/// A consulta que mostra a carta 1, de um envio cuja resposta se perdeu.
fn com_a_carta() -> Resp {
    consulta_com(vec![("110110", 1, "135", carta(PERDIDA))])
}

fn carta(texto: &str) -> String {
    format!("<descEvento>Carta de Correcao</descEvento><xCorrecao>{texto}</xCorrecao>")
}

fn sequencias(c: &Cenario) -> Vec<String> {
    c.falso
        .corpos()
        .iter()
        .filter(|b| b.contains("<nSeqEvento>"))
        .map(|b| entre(b, "<nSeqEvento>", "</nSeqEvento>").to_string())
        .collect()
}

fn guardados(c: &Cenario, chave: &str) -> Vec<(String, u32, String)> {
    let r = c.notas.registro(chave).unwrap();
    r.eventos
        .into_iter()
        .map(|e| (e.tipo, e.sequencia, e.protocolo))
        .collect()
}

fn arquivo(c: &Cenario, chave: &str, evento: &str) -> std::path::PathBuf {
    c.pasta
        .caminho()
        .join("notas/nfe/2026/10")
        .join(format!("{chave}-{evento}-procEventoNFe.xml"))
}

/// A carta 1 foi registrada e a resposta se perdeu. A carta com outro texto repetia a sequencia 1 e caia na 573 para sempre.
#[tokio::test]
async fn a_carta_perdida_vai_para_a_pasta_e_a_seguinte_sai_com_a_sequencia_2() {
    for (rotulo, primeira) in [
        ("nfe-perdida-573", duplicado()),
        // a nova tambem ficou sem resposta, e a consulta mostra a antiga no lugar
        ("nfe-perdida-tempo", tempo()),
    ] {
        let (c, chave) = com_nota(
            rotulo,
            vec![(EVT, primeira), (CON, com_a_carta()), (EVT, reg())],
        )
        .await;
        let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
        let j = r.para_json();
        assert_eq!(j["status"], "rejeitado", "{rotulo}: {j}");
        let frase = j["frase"].as_str().unwrap();
        assert!(
            frase.contains(PERDIDA) && frase.contains("NAO foi registrada"),
            "{rotulo}: {frase}"
        );
        assert_eq!(r.erro().unwrap().codigo_saida(), 3);
        assert_eq!(
            guardados(&c, &chave),
            [("110110".to_string(), 1, NPROT_PERDIDO.to_string())]
        );
        let xml = std::fs::read_to_string(arquivo(&c, &chave, "110110-1")).unwrap();
        assert!(xml.starts_with("<?xml") && xml.contains(PERDIDA), "{xml}");
        // o mesmo pedido, de novo: agora a pasta sabe da primeira
        let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
        assert!(r.erro().is_none() && r.guardado, "{rotulo}");
        assert_eq!(sequencias(&c), ["1", "2"], "{rotulo}");
    }
}

/// A SEFAZ diz 573 e a consulta nao mostra a carta: a sequencia esta usada, e a carta nova (que substitui) sai com a seguinte.
#[tokio::test]
async fn a_carta_que_a_consulta_nao_mostra_nao_prende_a_nova() {
    let autorizada = || consulta("100", "Autorizado o uso da NF-e", NPROT);
    let (c, chave) = com_nota(
        "nfe-perdida-escondida",
        vec![(EVT, duplicado()), (CON, autorizada()), (EVT, reg())],
    )
    .await;
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    let j = r.para_json();
    assert_eq!(j["sequencia"], 2);
    assert!(
        j["aviso"].as_str().unwrap().contains("sequencia 1"),
        "quem pediu fica sabendo da outra: {j}"
    );
    assert_eq!(sequencias(&c), ["1", "2"]);
    assert_eq!(guardados(&c, &chave).len(), 1);

    // a sequencia que a pessoa escolheu nao se troca
    c.roteiro(vec![(EVT, duplicado()), (CON, autorizada())]);
    let r = corrigir(&c.ctx(), &chave, NOVA, Some(7)).await.unwrap();
    assert_eq!(r.para_json()["status"], "sem_resposta");
    assert_eq!(c.falso.restantes(), 0);
}

/// Sem a consulta nao se sabe o que a SEFAZ tem: nada avanca nem se guarda.
#[tokio::test]
async fn a_573_sem_consulta_que_responda_nao_avanca_a_sequencia() {
    for (rotulo, resposta) in [
        ("nfe-perdida-sem-consulta", tempo()),
        (
            "nfe-perdida-656",
            consulta("656", "Rejeicao: Consumo Indevido", ""),
        ),
    ] {
        let (c, chave) = com_nota(rotulo, vec![(EVT, duplicado()), (CON, resposta)]).await;
        let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
        assert_eq!(r.para_json()["status"], "sem_resposta", "{rotulo}");
        assert_eq!(sequencias(&c), ["1"], "{rotulo}");
        assert!(guardados(&c, &chave).is_empty());
    }
}

/// A SEFAZ que so' responde 573 nao leva a carta a gastar as 20 sequencias em chamadas.
#[tokio::test]
async fn a_573_que_se_repete_para_depois_de_cinco_tentativas() {
    let mut roteiro = Vec::new();
    for _ in 0..5 {
        roteiro.push((EVT, duplicado()));
        roteiro.push((CON, consulta("100", "Autorizado o uso da NF-e", NPROT)));
    }
    let (c, chave) = com_nota("nfe-perdida-repete", roteiro).await;
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    assert_eq!(r.para_json()["status"], "sem_resposta");
    assert_eq!(sequencias(&c), ["1", "2", "3", "4", "5"]);
}

/// A pasta que nao grava: a mensagem diz a verdade, e nao que a carta foi guardada.
#[tokio::test]
async fn a_carta_perdida_que_a_pasta_nao_grava_e_dita_assim() {
    let (c, chave) = com_nota(
        "nfe-perdida-disco",
        vec![(EVT, duplicado()), (CON, com_a_carta())],
    )
    .await;
    // uma pasta no lugar do arquivo: a gravacao falha
    std::fs::create_dir_all(arquivo(&c, &chave, "110110-1")).unwrap();
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    let j = r.para_json();
    assert_eq!(j["status"], "rejeitado");
    let frase = j["frase"].as_str().unwrap();
    assert!(
        frase.contains("nao pode ser atualizada") && !frase.contains("agora esta na pasta"),
        "{frase}"
    );
    assert!(guardados(&c, &chave).is_empty());
}

/// O comprovante repetido leva outra hora de geracao do hash: a SEFAZ responde 573, e ele e' o mesmo que ja esta la.
#[tokio::test]
async fn o_comprovante_perdido_vai_para_a_pasta_e_pode_ser_cancelado() {
    let det = "<descEvento>Comprovante de Entrega da NF-e</descEvento><xNome>Outra pessoa</xNome>";
    let (c, chave) = com_nota(
        "nfe-perdida-entrega",
        vec![
            (EVT, duplicado()),
            (
                CON,
                consulta_com(vec![("110130", 1, "135", det.to_string())]),
            ),
            (EVT, reg()),
        ],
    )
    .await;
    let dados = DadosComprovante {
        entregue_em: DateTime::parse_from_rfc3339("2026-10-03T08:30:00-03:00").unwrap(),
        documento_recebedor: "123456789",
        nome_recebedor: "Maria da Conceicao",
        imagem: b"assinatura do recebedor",
        posicao: None,
    };
    let r = comprovar_entrega(&c.ctx(), &chave, &dados, None)
        .await
        .unwrap();
    let j = r.para_json();
    assert_eq!(j["status"], "rejeitado");
    assert!(
        j["frase"].as_str().unwrap().contains("cancele-o antes"),
        "{j}"
    );
    assert_eq!(
        entregas_valendo(&c.notas.registro(&chave).unwrap()),
        [TipoEntrega::Comprovante]
    );
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    assert!(c
        .falso
        .corpos()
        .last()
        .unwrap()
        .contains(&format!("<nProtEvento>{NPROT_PERDIDO}</nProtEvento>")));
}

/// Consultar a nota traz os eventos que faltam, so' os registrados, e nao troca o que a pasta ja tem.
#[tokio::test]
async fn a_consulta_guarda_os_eventos_que_faltam_na_pasta() {
    let (c, chave) = com_nota(
        "nfe-perdida-consulta",
        vec![
            (EVT, reg()),
            (
                CON,
                consulta_com(vec![
                    ("110110", 1, "135", carta(PERDIDA)),
                    ("110110", 2, "135", carta(PERDIDA)),
                    // sem vinculo com a nota, recusado, e o de um conhecimento de transporte: nenhum e' da pasta
                    ("110110", 3, "136", carta(PERDIDA)),
                    ("110130", 1, "494", String::new()),
                    ("610600", 1, "135", String::new()),
                ]),
            ),
        ],
    )
    .await;
    corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    let v = consultar(&c.ctx(), &chave).await.unwrap();
    assert_eq!(v.situacao, Some(Situacao::Autorizada));
    assert_eq!(
        guardados(&c, &chave),
        [
            ("110110".to_string(), 1, NPROT_EVT.to_string()),
            ("110110".to_string(), 2, NPROT_PERDIDO.to_string())
        ]
    );
    assert_eq!(v.para_json()["eventos_guardados"][0]["sequencia"], 2);
    let primeira = std::fs::read_to_string(arquivo(&c, &chave, "110110-1")).unwrap();
    assert!(primeira.contains(NOVA), "a que a pasta tinha fica");

    // o cancelamento feito em outro programa: a nota fica cancelada e o XML dele tambem vem
    c.roteiro(vec![(
        CON,
        consulta_com(vec![(
            "110111",
            1,
            "135",
            "<descEvento>Cancelamento</descEvento>".to_string(),
        )]),
    )]);
    let v = consultar(&c.ctx(), &chave).await.unwrap();
    assert_eq!(v.situacao, Some(Situacao::Cancelada));
    assert!(arquivo(&c, &chave, "110111-1").is_file());
}
