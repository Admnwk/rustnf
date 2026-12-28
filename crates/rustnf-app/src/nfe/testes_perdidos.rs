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
    c.gravador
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
            frase.contains(PERDIDA) && frase.contains("NAO foi registrado"),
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
    assert_eq!(c.gravador.restantes(), 0);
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
    let j = r.para_json();
    assert_eq!(j["status"], "sem_resposta");
    assert!(
        j["frase"]
            .as_str()
            .unwrap()
            .contains("informando a sequencia"),
        "{j}"
    );
    assert_eq!(sequencias(&c), ["1", "2", "3", "4", "5"]);
}

/// A sequencia escolhida por quem pede, ja usada por uma carta que a pasta conhece: nao se fala em envio anterior perdido.
#[tokio::test]
async fn a_carta_que_a_pasta_ja_tinha_nao_e_dada_por_achada() {
    let (c, chave) = com_nota(
        "nfe-perdida-conhecida",
        vec![(EVT, reg()), (EVT, duplicado()), (CON, com_a_carta())],
    )
    .await;
    corrigir(&c.ctx(), &chave, PERDIDA, None).await.unwrap();
    let r = corrigir(&c.ctx(), &chave, NOVA, Some(1)).await.unwrap();
    assert!(r.anterior.is_none());
    let j = r.para_json();
    assert!(
        j["frase"].as_str().unwrap().contains("sequencia seguinte"),
        "{j}"
    );
}

/// A consulta mostra a carta sem o texto: pode ser a de agora, e ninguem afirma o contrario. A pasta passa a conta-la.
#[tokio::test]
async fn a_carta_sem_conteudo_na_consulta_segue_sem_resposta() {
    let vazia = consulta_com(vec![("110110", 1, "135", String::new())]);
    let (c, chave) = com_nota(
        "nfe-perdida-vazia",
        vec![(EVT, duplicado()), (CON, vazia), (EVT, reg())],
    )
    .await;
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    let j = r.para_json();
    assert_eq!(j["status"], "sem_resposta");
    assert!(j["frase"].as_str().unwrap().contains("PODE ser"), "{j}");
    corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    assert_eq!(sequencias(&c), ["1", "2"]);
}

/// Um evento fora do leiaute na resposta nao esconde os outros.
#[tokio::test]
async fn o_evento_ilegivel_da_consulta_nao_esconde_a_carta() {
    let (c, chave) = com_nota("nfe-perdida-ilegivel", vec![]).await;
    let quebrado = "<procEventoNFe versao=\"1.00\"><evento/></procEventoNFe>";
    let carta_1 = proc_na_consulta(&chave, "110110", 1, "135", &carta(PERDIDA));
    let miolo = format!(
        "{}{quebrado}{carta_1}",
        prot(&chave, "100", "Autorizado o uso da NF-e", NPROT)
    );
    let ret = ret_sit(&chave, "100", "Autorizado o uso da NF-e", &miolo);
    c.roteiro(vec![(EVT, duplicado()), (CON, ok(CON, &ret))]);
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    assert!(r.resultado.frase.contains(PERDIDA), "{}", r.resultado.frase);
    assert_eq!(sequencias(&c), ["1"], "a sequencia nao avanca");
    assert_eq!(guardados(&c, &chave).len(), 1);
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
        frase.contains("nao guardou tudo") && !frase.contains("agora esta na pasta"),
        "{frase}"
    );
    assert!(guardados(&c, &chave).is_empty());
}

/// A consulta que a pasta nao grava: a resposta da SEFAZ chega a quem pediu, com o aviso.
#[tokio::test]
async fn a_consulta_com_a_pasta_que_nao_grava_ainda_responde() {
    let (c, chave) = com_nota("nfe-perdida-consulta-disco", vec![(CON, com_a_carta())]).await;
    std::fs::create_dir_all(arquivo(&c, &chave, "110110-1")).unwrap();
    let v = consultar(&c.ctx(), &chave).await.unwrap();
    assert_eq!(v.situacao, Some(Situacao::Autorizada));
    assert!(v.evento_sem_pasta && v.eventos_guardados.is_empty());
    assert_eq!(v.ultima_carta, 1, "a carta que nao coube na pasta");
    let j = v.para_json();
    assert!(j["aviso"].as_str().unwrap().contains("nao guardou"), "{j}");
}

/// O cancelamento da entrega vale para o evento do `nProtEvento`, ainda que outro programa o tenha numerado de outro jeito.
#[tokio::test]
async fn o_cancelamento_de_entrega_segue_o_protocolo_e_nao_a_sequencia() {
    let cancela =
        |p: &str| format!("<descEvento>Cancelamento</descEvento><nProtEvento>{p}</nProtEvento>");
    let (c, chave) = com_nota("nfe-perdida-protocolo", vec![]).await;
    let ev = |tipo: &str, seq: u32, nprot: &str, det: &str| {
        proc_na_consulta(&chave, tipo, seq, "135", det).replace(NPROT_PERDIDO, nprot)
    };
    let miolo = [
        prot(&chave, "100", "Autorizado o uso da NF-e", NPROT),
        ev("110130", 1, "135260000000061", "<xNome>A</xNome>"),
        ev("110130", 2, "135260000000062", "<xNome>B</xNome>"),
        ev("110131", 1, "135260000000063", &cancela("135260000000062")),
    ]
    .concat();
    let ret = ret_sit(&chave, "100", "Autorizado o uso da NF-e", &miolo);
    c.roteiro(vec![(CON, ok(CON, &ret))]);
    consultar(&c.ctx(), &chave).await.unwrap();
    let valem: Vec<(String, u32)> = guardados(&c, &chave)
        .into_iter()
        .map(|(t, s, _)| (t, s))
        .collect();
    assert_eq!(
        valem,
        [
            ("110130".to_string(), 1),
            ("110130".to_string(), 2),
            ("110131".to_string(), 2)
        ],
        "o cancelado e' o 2"
    );
    assert_eq!(
        entregas_valendo(&c.notas.registro(&chave).unwrap()),
        [TipoEntrega::Comprovante]
    );
}

/// O cancelamento que nao diz de quem e', ou e' de um evento que ninguem conhece, nao cancela o comprovante da pasta.
#[tokio::test]
async fn o_cancelamento_de_evento_desconhecido_nao_cancela_o_da_pasta() {
    let (c, chave) = com_nota(
        "nfe-perdida-desconhecido",
        vec![
            (EVT, reg()),
            (
                CON,
                consulta_com(vec![(
                    "110131",
                    1,
                    "135",
                    "<nProtEvento>135260000000099</nProtEvento>".into(),
                )]),
            ),
        ],
    )
    .await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    let v = consultar(&c.ctx(), &chave).await.unwrap();
    assert!(v.evento_sem_pasta, "a consulta avisa do que nao guardou");
    assert_eq!(
        entregas_valendo(&c.notas.registro(&chave).unwrap()),
        [TipoEntrega::Comprovante]
    );
}

/// A sequencia do cancelamento esta usada pelo cancelamento de OUTRO comprovante: o deste nao existe, e nao se diz que existe.
/// Ele sai com a seguinte, e a pasta sabe qual comprovante deixou de valer.
#[tokio::test]
async fn o_cancelamento_de_outro_comprovante_nao_passa_por_este() {
    let (c, chave) = com_nota("nfe-perdida-outro", vec![(EVT, reg())]).await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    let outro = proc_na_consulta(&chave, "110130", 2, "135", "<xNome>B</xNome>");
    let cancela = proc_na_consulta(
        &chave,
        "110131",
        1,
        "135",
        &format!("<nProtEvento>{NPROT_PERDIDO}</nProtEvento>"),
    );
    let miolo = [
        prot(&chave, "100", "Autorizado o uso da NF-e", NPROT),
        outro,
        cancela,
    ]
    .concat();
    let ret = ret_sit(&chave, "100", "Autorizado o uso da NF-e", &miolo);
    c.roteiro(vec![(EVT, duplicado()), (CON, ok(CON, &ret)), (EVT, reg())]);
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    assert_eq!(sequencias(&c), ["1", "1", "2"]);
    assert!(entregas_valendo(&c.notas.registro(&chave).unwrap()).is_empty());
    let ficou = guardados(&c, &chave);
    assert_eq!(
        ficou.last().unwrap(),
        &("110131".to_string(), 1, NPROT_EVT.to_string()),
        "anotado pela sequencia do comprovante cancelado"
    );
    // o que a primeira resposta mostrou tambem veio: o comprovante 2 e o cancelamento dele
    assert_eq!(ficou.len(), 4, "{ficou:?}");
}

/// A 1 e' do cancelamento de outro, e a 2 ja e' a deste: nada mais se envia, e a frase diz que ele vale. A sequencia absurda e'
/// recusada, nunca um estouro.
#[tokio::test]
async fn o_cancelamento_deste_ao_lado_do_de_outro_se_reconhece() {
    let (c, chave) = com_nota("nfe-perdida-ao-lado", vec![(EVT, reg())]).await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    for pasta in [&chave, "35261011222333000181550010000009001123456780"] {
        let r = cancelar_entrega(
            &c.ctx(),
            pasta,
            TipoEntrega::Comprovante,
            Some(NPROT_EVT),
            Some(u32::MAX),
        )
        .await;
        assert!(r.is_err(), "{r:?}");
    }
    c.roteiro(vec![
        (EVT, duplicado()),
        (
            CON,
            consulta_com(vec![
                (
                    "110131",
                    1,
                    "135",
                    "<nProtEvento>135260000000099</nProtEvento>".into(),
                ),
                (
                    "110131",
                    2,
                    "135",
                    format!("<nProtEvento>{NPROT_EVT}</nProtEvento>"),
                ),
            ]),
        ),
    ]);
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert!(
        r.resultado.frase.contains("nao ha o que pedir de novo"),
        "{}",
        r.resultado.frase
    );
    assert_eq!(sequencias(&c), ["1", "1"]);
    assert!(entregas_valendo(&c.notas.registro(&chave).unwrap()).is_empty());
}

/// O mesmo sem a pasta de notas, com o protocolo e a sequencia que a pessoa informou: a frase nao manda pedir de novo.
#[tokio::test]
async fn o_cancelamento_ja_feito_se_reconhece_sem_a_pasta() {
    let (c, chave) = com_nota("nfe-perdida-sem-pasta", vec![]).await;
    let de = |p: &str| format!("<nProtEvento>{p}</nProtEvento>");
    let outro_programa = format!("{}<verAplic>outro</verAplic>", de(NPROT_EVT));
    for (registrados, sequencia) in [
        // a 1 e' do cancelamento de outro evento, e a 2 e' a deste
        (
            vec![
                ("110131", 1, "135", de("135260000000099")),
                ("110131", 2, "135", de(NPROT_EVT)),
            ],
            2,
        ),
        // outro programa cancelou este mesmo evento, com esta mesma sequencia
        (vec![("110131", 1, "135", outro_programa)], 1),
    ] {
        c.roteiro(vec![(EVT, duplicado()), (CON, consulta_com(registrados))]);
        let ctx = super::Contexto {
            notas: None,
            ..c.ctx()
        };
        let r = cancelar_entrega(
            &ctx,
            &chave,
            TipoEntrega::Comprovante,
            Some(NPROT_EVT),
            Some(1),
        )
        .await
        .unwrap();
        let frase = &r.resultado.frase;
        assert!(
            frase.contains(&format!("com a sequencia {sequencia}"))
                && frase.contains("nao ha o que pedir de novo"),
            "{frase}"
        );
        assert!(!frase.contains("sequencia seguinte"), "{frase}");
    }
}

/// As sequencias todas de cancelamentos de outros eventos: cinco tentativas, e a frase nao manda a uma que nao existe.
#[tokio::test]
async fn o_cancelamento_de_entrega_para_depois_de_cinco_tentativas() {
    let (c, chave) = com_nota("nfe-perdida-cancela-limite", vec![(EVT, reg())]).await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    let alheio = "<nProtEvento>135260000000099</nProtEvento>";
    let mut roteiro = Vec::new();
    for seq in 1..=5 {
        roteiro.push((EVT, duplicado()));
        roteiro.push((
            CON,
            consulta_com(vec![("110131", seq, "135", alheio.into())]),
        ));
    }
    c.roteiro(roteiro);
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert_eq!(c.gravador.restantes(), 0);
    assert!(
        r.resultado.frase.contains("ate a 5") && r.resultado.frase.contains("informando"),
        "{}",
        r.resultado.frase
    );
    let mut ultima = r.resultado;
    ultima.seq = 20;
    super::perdidos::cancelamento_no_limite(&mut ultima);
    assert!(!ultima.frase.contains("informando"), "{}", ultima.frase);
    super::perdidos::no_limite(&mut ultima);
    assert!(!ultima.frase.contains("informando"), "{}", ultima.frase);
}

/// O cancelamento que a pasta ja tem, devolvido sem dizer o que cancela, nao vira aviso.
#[tokio::test]
async fn o_cancelamento_ja_guardado_nao_vira_aviso() {
    let (c, chave) = com_nota(
        "nfe-perdida-ja-guardado",
        vec![
            (EVT, reg()),
            (
                EVT,
                evento("135", "Evento registrado e vinculado a NF-e", NPROT_PERDIDO),
            ),
            (CON, consulta_com(vec![("110131", 1, "135", String::new())])),
        ],
    )
    .await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, None)
        .await
        .unwrap();
    assert!(!consultar(&c.ctx(), &chave).await.unwrap().evento_sem_pasta);
}

/// O cancelamento deste comprovante ja existe, com outra sequencia: ele vai para a pasta e nao ha o que pedir de novo.
#[tokio::test]
async fn o_cancelamento_ja_feito_com_outra_sequencia_se_reconhece() {
    let (c, chave) = com_nota("nfe-perdida-ja-cancelado", vec![(EVT, reg())]).await;
    comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    let feito = format!("<nProtEvento>{NPROT_EVT}</nProtEvento><verAplic>outro</verAplic>");
    c.roteiro(vec![
        (EVT, duplicado()),
        (CON, consulta_com(vec![("110131", 3, "135", feito)])),
    ]);
    let r = cancelar_entrega(&c.ctx(), &chave, TipoEntrega::Comprovante, None, Some(3))
        .await
        .unwrap();
    assert!(
        r.resultado.frase.contains("nao ha o que pedir de novo"),
        "{}",
        r.resultado.frase
    );
    assert!(entregas_valendo(&c.notas.registro(&chave).unwrap()).is_empty());
}

/// O comprovante entrou na pasta e o cancelamento dele nao: a frase diz da pasta e nao manda cancelar o que ja nao vale.
#[tokio::test]
async fn o_cancelamento_que_a_pasta_nao_grava_aparece_na_frase() {
    let (c, chave) = com_nota(
        "nfe-perdida-meia",
        vec![
            (EVT, duplicado()),
            (
                CON,
                consulta_com(vec![
                    ("110130", 1, "135", "<xNome>Outra pessoa</xNome>".into()),
                    (
                        "110131",
                        1,
                        "135",
                        format!("<nProtEvento>{NPROT_PERDIDO}</nProtEvento>"),
                    ),
                ]),
            ),
        ],
    )
    .await;
    std::fs::create_dir_all(arquivo(&c, &chave, "110131-1")).unwrap();
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    let frase = &r.resultado.frase;
    assert!(
        frase.contains("nao guardou tudo")
            && frase.contains("ja foi cancelado")
            && !frase.contains("cancele-o antes"),
        "{frase}"
    );
}

/// Sem resposta, e um evento da nota que nao se leu: ele pode ser o de agora, e nao se diz "nao registrado".
#[tokio::test]
async fn o_evento_ilegivel_deixa_o_envio_sem_resposta() {
    let (c, chave) = com_nota("nfe-perdida-ilegivel-tempo", vec![]).await;
    let miolo = format!(
        "{}<procEventoNFe versao=\"1.00\"><evento/></procEventoNFe>",
        prot(&chave, "100", "Autorizado o uso da NF-e", NPROT)
    );
    let ret = ret_sit(&chave, "100", "Autorizado o uso da NF-e", &miolo);
    c.roteiro(vec![(EVT, tempo()), (CON, ok(CON, &ret))]);
    let r = corrigir(&c.ctx(), &chave, NOVA, None).await.unwrap();
    assert_eq!(r.para_json()["status"], "sem_resposta");
}

/// O comprovante achado ja estava cancelado: nao se manda cancelar de novo, e o proximo sai.
#[tokio::test]
async fn o_comprovante_perdido_e_ja_cancelado_libera_o_proximo() {
    let (c, chave) = com_nota(
        "nfe-perdida-cancelado",
        vec![
            (EVT, duplicado()),
            (
                CON,
                consulta_com(vec![
                    ("110130", 1, "135", "<xNome>Outra pessoa</xNome>".into()),
                    (
                        "110131",
                        1,
                        "135",
                        format!("<nProtEvento>{NPROT_PERDIDO}</nProtEvento>"),
                    ),
                ]),
            ),
            (EVT, reg()),
        ],
    )
    .await;
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert!(
        r.resultado.frase.contains("ja foi cancelado"),
        "{}",
        r.resultado.frase
    );
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    assert_eq!(sequencias(&c), ["1", "2"]);
}

fn dados() -> DadosComprovante<'static> {
    DadosComprovante {
        entregue_em: DateTime::parse_from_rfc3339("2026-10-03T08:30:00-03:00").unwrap(),
        documento_recebedor: "123456789",
        nome_recebedor: "Maria da Conceicao",
        imagem: b"assinatura do recebedor",
        posicao: None,
    }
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
    let r = comprovar_entrega(&c.ctx(), &chave, &dados(), None)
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
        .gravador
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
