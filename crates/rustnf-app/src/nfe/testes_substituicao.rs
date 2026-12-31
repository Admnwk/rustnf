// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O EPEC no lugar de uma NF-e que ficou sem resposta: a recusa antes da rede, o vinculo na pasta, a retomada que so'
//! consulta a substituida, a inutilizacao do numero que a SEFAZ nao tem e o cancelamento da que ela autorizou.

use chrono::Duration;
use rustnf::chave_dfe::{montar, Montar};
use serde_json::{json, Value};

use super::testes_comuns::*;
use super::{
    cancelar, emitir, epec, epec_substituindo, erro_da_retomada, inutilizar, pendentes_json,
    retomar, separar_substitui, Contexto, DuasNotas,
};
use crate::disco::falha::{self, Defeito};
use crate::notas::nfe::{NotasNfe, Registro, Situacao};

const NAO_CONSTA: &str = "Rejeicao: NF-e nao consta na base de dados da SEFAZ";
const NPROT_EPEC: &str = "891260000000001";
const JUST_INU: &str = "Numero da nota sem resposta substituida pelo EPEC";

fn depois(c: &Cenario, segundos: i64) -> Contexto<'_, Gravador> {
    c.ctx().com_agora(agora() + Duration::seconds(segundos))
}

fn pedido_epec() -> Value {
    let mut p = pedido();
    p["x_just"] = json!("Falha na comunicacao com a SEFAZ de origem");
    p
}

fn envios_da(c: &Cenario, chave: &str) -> usize {
    c.gravador
        .corpos()
        .iter()
        .filter(|b| b.contains("<enviNFe") && b.contains(&format!("Id=\"NFe{chave}\"")))
        .count()
}

/// A nota 1 enviada sem resposta (pendente) e, no lugar dela, o EPEC (a nota 2) que a substitui.
async fn com_substituida(rotulo: &str) -> (Cenario, String, String) {
    let c = Cenario::novo(rotulo, vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(pendente.situacao, Some(Situacao::Pendente));
    c.roteiro(vec![(
        EVT,
        evento(
            "136",
            "Evento registrado, mas nao vinculado a NF-e",
            NPROT_EPEC,
        ),
    )]);
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente.chave))
        .await
        .unwrap();
    assert_eq!(r.registrado.situacao, Some(Situacao::Epec));
    (c, pendente.chave, r.registrado.chave)
}

fn chave_de(emitente: &str, numero: u64) -> String {
    montar(&Montar {
        cuf: 35,
        aamm: "2610",
        emitente,
        modelo: 55,
        serie: 1,
        numero,
        tp_emis: 1,
        codigo: Some(12_345_670),
    })
    .unwrap()
}

/// Poe na pasta uma NF-e pendente `numero` do emitente e do ambiente dados.
fn pendente_de(notas: &NotasNfe, emitente: &str, ambiente: &str, numero: u64) -> String {
    let chave = chave_de(emitente, numero);
    let r = Registro {
        chave: chave.clone(),
        serie: "1".into(),
        numero: numero.to_string(),
        emissao: "2026-10-03T09:00:00-03:00".into(),
        ambiente: ambiente.into(),
        ..Registro::default()
    };
    notas.guardar_pendente(&r, "<NFe/>").unwrap();
    chave
}

#[tokio::test]
async fn epec_substituindo_numera_de_novo_liga_as_duas_notas_e_so_quem_nao_tem_resposta_se_substitui(
) {
    let (c, pendente, epec) = com_substituida("nfe-subst-liga").await;
    let (p, e) = (
        c.notas.registro(&pendente).unwrap(),
        c.notas.registro(&epec).unwrap(),
    );
    // numero NOVO (o proximo livre), como manda o Manual de Contingencia; a pendente segue pendente, com o vinculo
    assert_eq!((p.numero.as_str(), e.numero.as_str()), ("1", "2"));
    assert_eq!(
        (p.situacao, e.situacao),
        (Situacao::Pendente, Situacao::Epec)
    );
    assert_eq!(
        (p.substituida_por.as_str(), p.substitui.as_str()),
        (epec.as_str(), "")
    );
    assert_eq!(
        (e.substitui.as_str(), e.substituida_por.as_str()),
        (pendente.as_str(), "")
    );
    assert_eq!(p.a_fazer(), "consultar");
    assert_eq!(e.a_fazer(), "");

    // a mesma nota nao e' substituida duas vezes, e a ja substituida nao vai a rede de novo
    let antes = c.gravador.servicos().len();
    let erro = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains("ja foi substituida"), "{erro}");
    assert_eq!(c.gravador.servicos().len(), antes);
    assert_eq!(c.notas.listar().unwrap().len(), 2);
}

#[tokio::test]
async fn epec_com_substitui_invalido_recusa_em_palavras_antes_da_rede_e_sem_gastar_numero() {
    let c = Cenario::novo("nfe-subst-invalida", vec![(AUT, tempo()), (CON, tempo())]);
    let ok = emitir(&c.ctx(), pedido(), true).await.unwrap();
    let falta = chave_de("11222333000181", 90);
    let outro_ambiente = pendente_de(&c.notas, "11222333000181", "producao", 92);
    let (antes_rede, antes_notas) = (c.gravador.servicos().len(), c.notas.listar().unwrap().len());
    let proximo = c.notas.proximo_numero(HOM, "1").unwrap();

    for (chave, trecho) in [
        (falta.as_str(), "nao e' de uma NF-e"),
        ("123", "nao e' de uma NF-e"),
        (
            outro_ambiente.as_str(),
            "e' de producao e a configuracao esta em homologacao",
        ),
    ] {
        let erro = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(chave))
            .await
            .unwrap_err();
        assert_eq!(erro.codigo_saida(), 3, "{chave}: {erro}");
        assert!(erro.to_string().contains(trecho), "{chave}: {erro}");
    }
    // a configuracao de outro emitente (CPF): a nota pendente do CNPJ que emitiu aqui nao e' dele
    let mut outra = c.config.clone();
    outra.emitente.cnpj = String::new();
    outra.emitente.cpf = "52998224725".into();
    let ctx = Contexto::novo(&c.cliente, &c.certificado, &outra, Some(&c.notas)).com_agora(agora());
    let erro = epec_substituindo(&ctx, pedido_epec(), true, Some(&ok.chave))
        .await
        .unwrap_err();
    assert!(erro.to_string().contains("outro emitente"), "{erro}");
    // a nota que NAO esta pendente (autorizada) tambem nao se substitui
    c.notas
        .concluir(&ok.chave, Situacao::Autorizada, None, NPROT, "100")
        .unwrap();
    let erro = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&ok.chave))
        .await
        .unwrap_err();
    assert!(
        erro.to_string().contains("so' se substitui NF-e pendente"),
        "{erro}"
    );

    // nada foi a rede, nada foi gravado e nenhum numero foi gasto
    assert_eq!(c.gravador.servicos().len(), antes_rede);
    assert_eq!(c.notas.listar().unwrap().len(), antes_notas);
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), proximo);
}

#[tokio::test]
async fn epec_recusado_nao_deixa_vinculo_e_o_substitui_do_pedido_sai_do_pedido() {
    let c = Cenario::novo("nfe-subst-recusado", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap();
    c.roteiro(vec![(
        EVT,
        evento("228", "Rejeicao: Data de emissao muito atrasada", ""),
    )]);
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente.chave))
        .await
        .unwrap();
    assert_eq!(r.registrado.situacao, None);
    assert_eq!(r.substitui, "");
    assert!(r.para_json().get("substitui").is_none());
    let p = c.notas.registro(&pendente.chave).unwrap();
    assert_eq!(p.substituida_por, "");
    assert_eq!(c.notas.listar().unwrap().len(), 1);

    // a pendente segue como era: a retomada a trataria como qualquer outra (consultaria e reenviaria)
    let mut pedido = json!({"substitui": pendente.chave, "x": 1});
    assert_eq!(
        separar_substitui(&mut pedido).unwrap().as_deref(),
        Some(pendente.chave.as_str())
    );
    assert_eq!(pedido, json!({"x": 1}));
    assert_eq!(separar_substitui(&mut pedido).unwrap(), None);
    assert!(separar_substitui(&mut json!({"substitui": 7})).is_err());
    assert!(separar_substitui(&mut json!({"substitui": ""})).is_err());
}

#[tokio::test]
async fn sem_substitui_o_epec_e_o_de_sempre() {
    let c = Cenario::novo(
        "nfe-subst-sem",
        vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))],
    );
    let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    assert_eq!(r.situacao, Some(Situacao::Epec));
    let reg = c.notas.registro(&r.chave).unwrap();
    assert_eq!(
        (reg.substitui.as_str(), reg.substituida_por.as_str()),
        ("", "")
    );
    assert!(!serde_json::to_string(&reg).unwrap().contains("substitui"));
}

#[tokio::test]
async fn retomada_da_substituida_autorizada_so_consulta_guarda_o_nfeproc_e_manda_cancelar() {
    let (c, pendente, epec) = com_substituida("nfe-subst-aut").await;
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado o uso da NF-e", NPROT)),
        (
            AUT,
            envio("100", "Autorizado o uso da NF-e", "135260000000002"),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(feitos.len(), 2);

    let f = &feitos[0];
    assert_eq!(
        (f.chave.as_str(), f.acao, f.status),
        (pendente.as_str(), "consultou", "autorizada")
    );
    assert_eq!(f.situacao, Some(Situacao::Autorizada));
    assert_eq!(
        (f.a_fazer(), f.substituida_por()),
        ("cancelar", epec.as_str())
    );
    let aviso = f.aviso.as_deref().unwrap();
    assert!(
        aviso.contains("a venda ja esta na NF-e 2") && aviso.contains("cancele esta nota"),
        "{aviso}"
    );
    let j = f.para_json();
    assert_eq!(
        (j["a_fazer"].as_str(), j["substituida_por"].as_str()),
        (Some("cancelar"), Some(epec.as_str()))
    );

    // a nota autorizada fica certa na pasta: nfeProc com o protocolo, e a copia assinada de antes sai
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!(
        (p.situacao, p.protocolo.as_str()),
        (Situacao::Autorizada, NPROT)
    );
    assert_eq!(
        p.a_fazer(),
        "cancelar",
        "a nota segue autorizada ate ser cancelada"
    );
    assert!(c.notas.ler_xml(&pendente).unwrap().contains("<nfeProc"));
    assert_eq!(c.notas.ler_assinada(&pendente).unwrap(), None);

    // so' o EPEC foi transmitido: a substituida foi enviada UMA vez, na emissao
    assert_eq!(c.gravador.servicos(), vec![AUT, CON, EVT, CON, AUT]);
    assert_eq!(
        envios_da(&c, &pendente),
        1,
        "a substituida nunca e' reenviada"
    );
    assert_eq!(envios_da(&c, &epec), 1);
    assert_eq!(feitos[1].acao, "transmitiu");
    assert!(erro_da_retomada(&feitos).is_none());

    // a norma manda cancelar a autorizada: o caminho de sempre serve
    c.roteiro(vec![(
        EVT,
        evento(
            "135",
            "Evento registrado e vinculado a NF-e",
            "135260000000077",
        ),
    )]);
    let r = cancelar(
        &c.ctx(),
        &pendente,
        "Venda ja registrada na NF-e do EPEC",
        None,
    )
    .await
    .unwrap();
    assert!(r.erro().is_none());
    assert_eq!(r.situacao, Some(Situacao::Cancelada));
}

#[tokio::test]
async fn retomada_da_substituida_que_a_sefaz_nao_tem_nao_reenvia_e_manda_inutilizar() {
    let (c, pendente, epec) = com_substituida("nfe-subst-217").await;
    // so' a consulta do 217 e o envio do EPEC: se a substituida fosse reenviada, o roteiro nao bateria
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            AUT,
            envio("100", "Autorizado o uso da NF-e", "135260000000002"),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let f = &feitos[0];
    assert_eq!(
        (f.chave.as_str(), f.acao, f.status),
        (pendente.as_str(), "consultou", "nao_recebida")
    );
    assert_eq!(f.situacao, Some(Situacao::Pendente));
    assert_eq!(f.a_fazer(), "inutilizar");
    let aviso = f.aviso.as_deref().unwrap();
    assert!(
        aviso.contains("a SEFAZ nao tem esta nota: inutilize o numero 1"),
        "{aviso}"
    );
    assert_eq!(c.gravador.servicos(), vec![AUT, CON, EVT, CON, AUT]);
    assert_eq!(
        envios_da(&c, &pendente),
        1,
        "a substituida nunca e' reenviada"
    );
    assert_eq!(envios_da(&c, &epec), 1);

    // o 217 fica no indice, e e' ele que libera a inutilizacao; esperar a inutilizacao nao e' "tente de novo"
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!((p.cstat.as_str(), p.tentativas), ("217", 1));
    assert_eq!(p.a_fazer(), "inutilizar");
    assert!(erro_da_retomada(&feitos).is_none());
    let lista = pendentes_json(&c.notas.a_resolver().unwrap()).unwrap();
    assert_eq!(lista[0]["a_fazer"], "inutilizar");
    assert_eq!(lista[0]["substituida_por"], epec.as_str());
}

/// A substituicao nao esta em nenhum XML. Com o indice apagado, a lista refeita dos arquivos ainda sabe dela, e
/// a retomada nao reenvia a nota cuja venda ja' tem o EPEC.
#[tokio::test]
async fn a_lista_refeita_sem_o_indice_ainda_sabe_da_substituicao() {
    let (c, pendente, epec) = com_substituida("nfe-subst-sem-indice").await;
    let raiz = c.notas.pasta().to_path_buf();
    std::fs::remove_file(raiz.join("indice.json")).unwrap();
    assert!(!raiz.join("indice.anterior.json").exists());
    c.notas.reindexar().unwrap();
    let (p, e) = (
        c.notas.registro(&pendente).unwrap(),
        c.notas.registro(&epec).unwrap(),
    );
    assert_eq!(
        (p.substituida_por.as_str(), e.substitui.as_str()),
        (epec.as_str(), pendente.as_str())
    );
}

/// O EPEC que nao chegou a ser guardado (a lista falhou, e o XML dele saiu) nao substitui a nota quando a lista se refaz.
#[tokio::test]
async fn a_lista_refeita_nao_da_por_substituida_a_nota_sem_o_epec() {
    let (c, pendente, epec) = com_substituida("nfe-subst-sem-epec").await;
    let raiz = c.notas.pasta().to_path_buf();
    let mut saiu = 0;
    for ano in std::fs::read_dir(&raiz).unwrap().flatten() {
        let Ok(meses) = std::fs::read_dir(ano.path()) else {
            continue;
        };
        for mes in meses.flatten().filter(|m| m.path().is_dir()) {
            for a in std::fs::read_dir(mes.path()).unwrap().flatten() {
                if a.file_name().to_string_lossy().contains(epec.as_str()) {
                    std::fs::remove_file(a.path()).unwrap();
                    saiu += 1;
                }
            }
        }
    }
    assert!(saiu > 0);
    std::fs::remove_file(raiz.join("indice.json")).unwrap();
    c.notas.reindexar().unwrap();
    assert_eq!(c.notas.registro(&pendente).unwrap().substituida_por, "");
}

/// 50 dias depois da venda: em SP o pedido de inutilizacao ja nao se aplica (11/11/2026).
const SEM_INUTILIZACAO: i64 = 50 * 86_400;

/// Em SP nao ha' o que pedir a SEFAZ: a nota que ela nao tem nao manda inutilizar, nem fica presa na lista.
#[tokio::test]
async fn onde_nao_se_inutiliza_mais_a_substituida_sai_da_pasta_no_segundo_217() {
    let (c, pendente, epec) = com_substituida("nfe-subst-sp").await;
    let assinada = c.notas.ler_assinada(&pendente).unwrap().unwrap();
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            AUT,
            envio("100", "Autorizado o uso da NF-e", "135260000000002"),
        ),
    ]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO)).await.unwrap();
    let f = feitos.iter().find(|f| f.chave == pendente).unwrap();
    assert_eq!(
        (f.status, f.situacao, f.a_fazer()),
        ("nao_recebida", Some(Situacao::Pendente), "consultar")
    );
    let aviso = f.aviso.as_deref().unwrap();
    assert!(
        aviso.contains("1 hora") && !aviso.contains("inutilize"),
        "{aviso}"
    );
    assert!(f.espera_a_confirmacao());
    assert!(erro_da_retomada(&feitos).is_none(), "a SEFAZ respondeu");
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!(p.a_fazer(), "consultar");
    assert!(!p.inutilizavel_por_substituicao());

    // antes da hora a espera nao recomeca, e a consulta sem resposta nao a desfaz
    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO + 3000)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
    c.roteiro(vec![(CON, tempo())]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO + 3300)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao),
        ("sem_resposta", Some(Situacao::Pendente))
    );

    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO + 3605)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao, feitos[0].a_fazer()),
        ("numero_pulado", None, "")
    );
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(
        aviso.contains("o numero 1 fica pulado")
            && aviso.contains("XML guardado")
            && !aviso.contains("inutilize"),
        "{aviso}"
    );
    assert!(!feitos[0].venda_sem_nota());
    assert!(erro_da_retomada(&feitos).is_none(), "nada mais a resolver");
    assert_eq!(
        envios_da(&c, &pendente),
        1,
        "a substituida nunca e' reenviada"
    );

    // so' a do EPEC fica; o numero 1 nao volta a sair, e o XML assinado se guarda
    let notas = c.notas.listar().unwrap();
    assert_eq!(notas.len(), 1);
    assert_eq!(
        (notas[0].chave.as_str(), notas[0].situacao),
        (epec.as_str(), Situacao::Autorizada)
    );
    assert!(c.notas.a_resolver().unwrap().is_empty());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 3);
    assert_eq!(c.notas.pulados(HOM, "1").unwrap(), [1]);
    let guardada = c
        .notas
        .pasta()
        .join("puladas")
        .join(format!("{pendente}-NFe.xml"));
    assert_eq!(std::fs::read_to_string(guardada).unwrap(), assinada);
}

/// Sem a resposta do EPEC, a venda ainda pode voltar para a nota substituida: ela nao sai.
#[tokio::test]
async fn onde_nao_se_inutiliza_mais_a_substituida_espera_a_resposta_do_epec() {
    let c = Cenario::novo(
        "nfe-subst-sp-epec",
        vec![
            (AUT, tempo()),
            (CON, tempo()),
            (EVT, tempo()),
            (CON, tempo()),
        ],
    );
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    for s in [SEM_INUTILIZACAO, SEM_INUTILIZACAO + 7200] {
        // a consulta do EPEC sem resposta, e a da substituida
        c.roteiro(vec![(CON, tempo()), (CON, consulta("217", NAO_CONSTA, ""))]);
        let feitos = retomar(&depois(&c, s)).await.unwrap();
        let f = feitos.iter().find(|f| f.chave == pendente).unwrap();
        assert_eq!(
            (f.situacao, f.a_fazer()),
            (Some(Situacao::Pendente), "consultar")
        );
        assert!(f.aviso.as_deref().unwrap().contains("sem resposta"));
        assert!(!f.espera_a_confirmacao());
    }
    assert!(c.notas.registro(&pendente).is_ok());
}

/// O 217 de antes nao vale para a hora de espera depois que a nota voltou a ser reenviada e foi trocada de novo.
#[tokio::test]
async fn trocar_a_nota_por_outro_epec_recomeca_a_hora_de_espera() {
    let c = Cenario::novo(
        "nfe-subst-sp-de-novo",
        vec![
            (AUT, tempo()),
            (CON, tempo()),
            (EVT, tempo()),
            (CON, tempo()),
        ],
    );
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    let da_pasta = || c.notas.registro(&pendente).unwrap();
    c.notas.anotar_nao_consta(&pendente, 1000).unwrap();
    assert_eq!(da_pasta().nao_consta_desde, Some(1000));
    // o EPEC que sai da pasta solta a nota
    c.notas.descartar_pendente(&r.registrado.chave).unwrap();
    let p = da_pasta();
    assert_eq!((p.substituida_por.as_str(), p.nao_consta_desde), ("", None));
    // e o EPEC novo, no lugar de uma que ja tinha um 217 anotado, tambem recomeca
    c.notas.anotar_nao_consta(&pendente, 1000).unwrap();
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    let p = da_pasta();
    assert!(!p.substituida_por.is_empty());
    assert_eq!(p.nao_consta_desde, None);
}

/// Cancelada ou denegada a nota do EPEC, a venda nao esta' em nota nenhuma: a linha nao pode dizer que esta'. Sem a NF-e
/// assinada, nada diz que o XML foi guardado.
#[tokio::test]
async fn numero_pulado_com_o_epec_sem_valor_diz_que_a_venda_ficou_sem_nota() {
    let (c, pendente, epec) = com_substituida("nfe-subst-sp-sem-nota").await;
    let nao_tem = || (CON, consulta("217", NAO_CONSTA, ""));
    c.roteiro(vec![
        nao_tem(),
        (AUT, envio("302", "Uso Denegado", "135260000000002")),
    ]);
    retomar(&depois(&c, SEM_INUTILIZACAO)).await.unwrap();
    assert_eq!(
        c.notas.registro(&epec).unwrap().situacao,
        Situacao::Denegada
    );
    let mes = c.notas.pasta().join("2026").join("10");
    std::fs::remove_file(mes.join(format!("{pendente}-NFe.xml"))).unwrap();
    c.roteiro(vec![nao_tem()]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO + 3605)).await.unwrap();
    assert_eq!(feitos[0].status, "numero_pulado");
    assert!(feitos[0].venda_sem_nota());
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(
        aviso.contains("a venda ficou sem nota") && !aviso.contains("XML guardado"),
        "{aviso}"
    );
}

/// A NF-e do EPEC com o numero inutilizado nunca sera autorizada: sem a original na SEFAZ, a venda ficou sem nota, na UF que
/// inutiliza e na que nao inutiliza mais.
#[tokio::test]
async fn sem_a_original_e_com_o_epec_inutilizado_a_venda_ficou_sem_nota() {
    for (inicio, depois_de, status) in [
        (5, 900, "nao_recebida"),
        (SEM_INUTILIZACAO, SEM_INUTILIZACAO + 3605, "numero_pulado"),
    ] {
        let (c, pendente, _) = com_substituida(&format!("nfe-subst-epec-206-{status}")).await;
        let roteiro = || {
            vec![
                (CON, consulta("217", NAO_CONSTA, "")),
                (AUT, envio("206", "Rejeicao: NF-e inutilizada", "")),
            ]
        };
        c.roteiro(roteiro());
        retomar(&depois(&c, inicio)).await.unwrap();
        c.roteiro(roteiro());
        let feitos = retomar(&depois(&c, depois_de)).await.unwrap();
        let f = feitos.iter().find(|f| f.chave == pendente).unwrap();
        assert_eq!(f.status, status);
        let aviso = f.aviso.as_deref().unwrap();
        assert!(f.venda_sem_nota() && aviso.contains("contador"), "{aviso}");
        // a chave de idempotencia da original segue com a nota do EPEC, na pasta ou depois de a original sair dela
        assert!(super::segura_a_chave(&c.notas, &pendente, None, &c.config).unwrap());
    }
}

/// Outra janela resolveu a nota enquanto a SEFAZ respondia: a pasta nao a tira.
#[tokio::test]
async fn so_a_pendente_substituida_se_encerra() {
    let (c, pendente, epec) = com_substituida("nfe-subst-encerra").await;
    assert!(c.notas.encerrar_a_substituida(&epec).is_err());
    // sem onde guardar o XML assinado, a nota fica
    let puladas = c.notas.pasta().join("puladas");
    std::fs::write(&puladas, "").unwrap();
    assert!(c.notas.encerrar_a_substituida(&pendente).is_err());
    assert!(c.notas.ler_assinada(&pendente).unwrap().is_some());
    std::fs::remove_file(puladas).unwrap();
    c.notas.marcar_epec(&pendente).unwrap();
    assert!(c.notas.encerrar_a_substituida(&pendente).is_err());
    assert_eq!(c.notas.listar().unwrap().len(), 2);
}

#[tokio::test]
async fn a_consulta_seguinte_sem_217_desfaz_a_permissao_de_inutilizar() {
    let (c, pendente, _) = com_substituida("nfe-subst-desfaz").await;
    // o EPEC sem resposta de novo: o envio e a consulta de recuperacao dele
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (AUT, tempo()),
        (CON, tempo()),
    ]);
    retomar(&depois(&c, 5)).await.unwrap();
    assert!(c
        .notas
        .registro(&pendente)
        .unwrap()
        .inutilizavel_por_substituicao());
    c.roteiro(vec![(CON, tempo()), (AUT, tempo()), (CON, tempo())]);
    let feitos = retomar(&depois(&c, 10)).await.unwrap();
    assert_eq!(feitos[0].status, "sem_resposta");
    let p = c.notas.registro(&pendente).unwrap();
    assert!(
        !p.inutilizavel_por_substituicao(),
        "sem resposta nao prova que a SEFAZ nao a tem"
    );
    assert_eq!(p.cstat, "");
}

#[tokio::test]
async fn consulta_recusada_da_substituida_nao_a_tira_da_pasta_e_desfaz_a_permissao_de_inutilizar() {
    let (c, pendente, epec) = com_substituida("nfe-subst-656").await;
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (AUT, tempo()),
        (CON, tempo()),
    ]);
    retomar(&depois(&c, 5)).await.unwrap();
    assert!(c
        .notas
        .registro(&pendente)
        .unwrap()
        .inutilizavel_por_substituicao());
    c.roteiro(vec![
        (
            CON,
            consulta(
                "656",
                "Rejeicao: Consumo indevido pelo aplicativo da empresa",
                "",
            ),
        ),
        (AUT, tempo()),
        (CON, tempo()),
    ]);
    let feitos = retomar(&depois(&c, 10)).await.unwrap();
    let f = feitos.iter().find(|f| f.chave == pendente).unwrap();
    assert_eq!(
        (f.acao, f.status, f.situacao, f.a_fazer()),
        (
            "consultou",
            "consulta_recusada",
            Some(Situacao::Pendente),
            ""
        )
    );
    assert!(f.aviso.as_deref().unwrap().contains("656"), "{:?}", f.aviso);
    // a nota, o vinculo e a assinada ficam; o 217 de antes nao vale mais (a SEFAZ nao respondeu desta vez)
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!(p.situacao, Situacao::Pendente);
    assert_eq!(p.substituida_por, epec);
    assert_eq!((p.cstat.as_str(), p.tentativas), ("", 2));
    assert!(!p.inutilizavel_por_substituicao());
    assert!(c.notas.ler_assinada(&pendente).unwrap().is_some());
    assert_eq!(
        envios_da(&c, &pendente),
        1,
        "a substituida nunca e' reenviada"
    );
    assert!(erro_da_retomada(&feitos).is_some());
}

#[tokio::test]
async fn inutilizar_recusa_a_pendente_comum_e_a_substituida_que_ainda_nao_se_sabe_se_a_sefaz_tem() {
    let (c, pendente, epec) = com_substituida("nfe-subst-recusa-inu").await;
    let comum = pendente_de(&c.notas, "11222333000181", "homologacao", 10);
    let antes = c.gravador.servicos().len();

    // substituida, mas a retomada ainda nao confirmou o 217
    let erro = inutilizar(&c.ctx(), None, 1, 1, JUST_INU)
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains(&pendente), "{erro}");
    // pendente comum, ainda que a SEFAZ tenha dito 217: ela nao foi substituida e pode ter sido autorizada
    c.notas.anotar_consulta(&comum, "217").unwrap();
    let erro = inutilizar(&c.ctx(), None, 10, 10, JUST_INU)
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains(&comum), "{erro}");
    // a faixa que mistura a liberada com notas que nao se inutilizam tambem nao vai
    c.notas.anotar_consulta(&pendente, "217").unwrap();
    let erro = inutilizar(&c.ctx(), None, 1, 10, JUST_INU)
        .await
        .unwrap_err();
    assert!(erro.to_string().contains(&epec), "{erro}");
    assert_eq!(c.gravador.servicos().len(), antes, "nenhuma foi a rede");
    assert_eq!(c.notas.listar().unwrap().len(), 3);
}

#[tokio::test]
async fn inutilizar_o_numero_da_substituida_que_a_sefaz_nao_tem_tira_a_nota_da_pasta_e_guarda_o_xml(
) {
    let (c, pendente, epec) = com_substituida("nfe-subst-inu").await;
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            AUT,
            envio("100", "Autorizado o uso da NF-e", "135260000000002"),
        ),
    ]);
    retomar(&depois(&c, 5)).await.unwrap();
    let assinada = c.notas.ler_assinada(&pendente).unwrap().unwrap();

    c.roteiro(vec![(
        INU,
        inutilizacao(
            "102",
            "Inutilizacao de numero homologado",
            "135260000000300",
        ),
    )]);
    let r = inutilizar(&c.ctx(), None, 1, 1, JUST_INU).await.unwrap();
    assert!(r.erro().is_none());
    assert!(r.guardada);
    assert_eq!(r.substituidas, vec![pendente.clone()]);
    assert_eq!(r.para_json()["substituidas"], json!([pendente]));

    // o numero 1 e' agora o da faixa inutilizada; a nota saiu da pasta e nada pendente sobrou
    let faixas = c.notas.inutilizacoes().unwrap();
    assert_eq!((faixas[0].inicio, faixas[0].fim), (1, 1));
    assert!(c.notas.registro(&pendente).is_err());
    assert!(c.notas.a_resolver().unwrap().is_empty());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 3);
    // o EPEC, autorizado na retomada, segue la com o vinculo para a historia
    let e = c.notas.registro(&epec).unwrap();
    assert_eq!(
        (e.situacao, e.substitui.as_str()),
        (Situacao::Autorizada, pendente.as_str())
    );

    // o XML assinado NAO foi apagado: fica ao lado da faixa, e o original do mes sai
    let base = c.pasta.caminho().join("notas/nfe");
    let guardado = base.join(format!("inutilizacao/2026/1-1-{pendente}-NFe.xml"));
    assert_eq!(std::fs::read_to_string(guardado).unwrap(), assinada);
    assert!(!base.join(format!("2026/10/{pendente}-NFe.xml")).exists());
    // refazer o indice nao ressuscita a nota
    c.notas.reindexar().unwrap();
    let chaves: Vec<String> = c
        .notas
        .listar()
        .unwrap()
        .into_iter()
        .map(|n| n.chave)
        .collect();
    assert_eq!(chaves, vec![epec]);
}

#[tokio::test]
async fn o_indice_antigo_le_igual_e_o_vinculo_sobrevive_ao_indice_refeito() {
    // o indice gravado pela versao anterior, sem os campos novos
    let c = Cenario::novo("nfe-subst-indice", vec![]);
    let antigo = r#"{"versao":1,"notas":[{"chave":"35261011222333000181550010000000011234567012","serie":"1","numero":"1","emissao":"2026-10-03T09:00:00-03:00","valor":"31.80","ambiente":"homologacao","situacao":"pendente","protocolo":"","cstat":"","destinatario_documento":"52998224725","destinatario_nome":"CLIENTE TESTE","protocolo_epec":"","desde":1790000000,"tentativas":2,"ultima":1790000100,"eventos":[]}],"inutilizacoes":[]}"#;
    std::fs::write(c.notas.pasta().join("indice.json"), antigo).unwrap();
    let lista = c.notas.listar().unwrap();
    assert_eq!(lista.len(), 1);
    let r = &lista[0];
    assert_eq!((r.situacao, r.tentativas), (Situacao::Pendente, 2));
    assert_eq!(
        (
            r.substituida_por.as_str(),
            r.substitui.as_str(),
            r.a_fazer()
        ),
        ("", "", "")
    );
    assert!(!r.inutilizavel_por_substituicao());
    // e uma nota comum grava igual a de antes: sem as chaves novas
    let texto = serde_json::to_string(r).unwrap();
    assert!(
        !texto.contains("substituida_por") && !texto.contains("\"substitui\""),
        "{texto}"
    );

    // o vinculo vive so' no indice: refazer o indice dos arquivos nao pode solta-lo (a retomada reenviaria a nota)
    let (c, pendente, epec) = com_substituida("nfe-subst-reindexa").await;
    c.notas.anotar_consulta(&pendente, "217").unwrap();
    c.notas.reindexar().unwrap();
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!(
        (p.substituida_por.as_str(), p.cstat.as_str()),
        (epec.as_str(), "217")
    );
    assert_eq!(c.notas.registro(&epec).unwrap().substitui, pendente);
}

/// O vinculo ja' esta' na pasta quando o EPEC vai a rede: o programa que fecha no meio nao deixa duas notas soltas da mesma
/// venda (a retomada reenviaria a pendente e transmitiria o EPEC).
#[tokio::test]
async fn o_vinculo_e_gravado_antes_de_o_epec_ir_a_rede() {
    let c = Cenario::novo("nfe-subst-antes", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let (raiz, chave) = (c.pasta.caminho().join("notas"), pendente.clone());
    c.roteiro(vec![
        (
            EVT,
            Resp::Din(Box::new(move |corpo| {
                let na_pasta = NotasNfe::abrir(&raiz).unwrap().registro(&chave).unwrap();
                let epec = entre(corpo, "<chNFe>", "</chNFe>");
                assert_eq!(na_pasta.substituida_por, epec);
                tempo()
            })),
        ),
        (CON, tempo()),
    ]);
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    assert_eq!(r.registrado.situacao, Some(Situacao::Pendente));
    assert_eq!(r.substitui, pendente);
    assert_eq!(c.gravador.restantes(), 0);
}

/// O EPEC sem resposta (a nota 1) de que a SEFAZ nao sabe nada: a retomada registra o EPEC de novo, o da MESMA NF-e, e so'
/// entao a transmite.
#[tokio::test]
async fn epec_que_a_sefaz_nao_tem_se_registra_de_novo_antes_de_transmitir() {
    let c = Cenario::novo("nfe-epec-de-novo", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let assinada = c.notas.ler_assinada(&chave).unwrap().unwrap();

    // a recusa que nao prova que o EPEC nao existe (a de lote, a de antes da numeracao, a do outro EPEC do numero): a nota fica
    let recusas = [
        lote_recusado("281", "Rejeicao: Certificado Transmissor Data Validade"),
        evento("656", "Rejeicao: Consumo Indevido", ""),
        evento("142", "Rejeicao: Ambiente de EPEC bloqueado", ""),
        evento("485", "Rejeicao: Duplicidade de numeracao do EPEC", ""),
        evento("230", "Rejeicao: IE do emitente nao cadastrada", ""),
        evento("228", "Rejeicao: Data de Emissao muito atrasada", ""),
    ];
    for (i, resposta) in (0_i64..).zip(recusas) {
        // a do momento (656) nao diz nada da nota: e' como a falta de resposta
        let (status, saida) = if i == 1 {
            ("sem_resposta", 4)
        } else {
            ("rejeitada", 3)
        };
        c.roteiro(vec![
            (CON, consulta("217", NAO_CONSTA, "")),
            (EVT, resposta),
        ]);
        let feitos = retomar(&depois(&c, 5 * (i + 1))).await.unwrap();
        assert_eq!(
            (feitos[0].acao, feitos[0].status, feitos[0].situacao),
            ("registrou", status, Some(Situacao::Pendente))
        );
        let erro = erro_da_retomada(&feitos).unwrap();
        assert_eq!(erro.codigo_saida(), saida);
        assert!(erro.to_string().contains("nao emita outra"), "{erro}");
        assert_eq!(c.notas.ler_assinada(&chave).unwrap().unwrap(), assinada);
    }

    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("136", "Evento registrado", NPROT_EPEC)),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 60)).await.unwrap();
    assert_eq!(
        (feitos.len(), feitos[0].acao, feitos[0].situacao),
        (1, "transmitiu", Some(Situacao::Autorizada))
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1, "nao nasceu outra nota");
}

/// O EPEC que nao chegou se registra ate' um dia depois da emissao; passado o prazo, a nota nao fica presa na pasta.
#[tokio::test]
async fn epec_que_nao_chegou_em_um_dia_libera_a_nota() {
    let c = Cenario::novo("nfe-epec-vencido", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    // sem resposta nao prova nada, mesmo depois do prazo
    c.roteiro(vec![(CON, tempo())]);
    let feitos = retomar(&depois(&c, 90_000)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
    // nem um 217 so', e a consulta sem resposta no meio nao recomeca a espera: o relogio daqui pode estar adiantado, e a UF pode ter acabado de voltar. Retomar antes da hora nao a adia
    for s in [90_010, 92_000] {
        c.roteiro(vec![(CON, tempo())]);
        retomar(&depois(&c, s - 5)).await.unwrap();
        c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
        let feitos = retomar(&depois(&c, s)).await.unwrap();
        assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
        assert!(feitos[0].aviso.as_deref().unwrap().contains("1 hora"));
    }
    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    let feitos = retomar(&depois(&c, 93_615)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao),
        ("epec_vencido", None)
    );
    let erro = erro_da_retomada(&feitos).unwrap();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(!erro.to_string().contains("recusada"), "{erro}");
    assert!(c.notas.registro(&chave).is_err());
    // em outubro SP ainda recebia a inutilizacao
    assert_eq!(feitos[0].a_fazer(), "inutilizar");
    assert!(erro.to_string().contains("inutilize o numero"), "{erro}");
    // o numero nao se reaproveita: e' o pulado, que se inutiliza
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
    assert_eq!(c.notas.pulados(HOM, "1").unwrap(), [1]);
}

/// O mesmo em SP depois de 11/11/2026: a nota sai da pasta, e nada manda inutilizar o numero.
#[tokio::test]
async fn epec_vencido_onde_nao_se_inutiliza_mais_nao_manda_inutilizar() {
    let c = Cenario::novo("nfe-epec-vencido-sp", vec![(EVT, tempo()), (CON, tempo())]);
    epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    retomar(&depois(&c, SEM_INUTILIZACAO)).await.unwrap();
    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    let feitos = retomar(&depois(&c, SEM_INUTILIZACAO + 3605)).await.unwrap();
    assert_eq!(
        (feitos[0].status, feitos[0].situacao, feitos[0].a_fazer()),
        ("epec_vencido", None, "")
    );
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(aviso.contains("o numero 1 fica pulado"), "{aviso}");
    let erro = erro_da_retomada(&feitos).unwrap().to_string();
    assert!(
        !aviso.contains("inutilize") && !erro.contains("inutilize"),
        "{aviso} | {erro}"
    );
    assert_eq!(c.notas.pulados(HOM, "1").unwrap(), [1]);
}

/// O 573 prova que o Ambiente Nacional tem o EPEC, ainda que a UF nao saiba dele nem um dia depois: a nota nao se descarta.
#[tokio::test]
async fn epec_ja_registrado_que_a_uf_nao_conhece_nunca_se_descarta() {
    let c = Cenario::novo("nfe-epec-573", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let sem_epec = || {
        (
            AUT,
            envio("468", "Rejeicao: NF-e com Tipo Emissao = 4, sem EPEC", ""),
        )
    };
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("573", "Rejeicao: Duplicidade de Evento", "")),
        (CON, consulta("217", NAO_CONSTA, "")),
        sem_epec(),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(feitos.last().unwrap().situacao, Some(Situacao::Epec));
    c.roteiro(vec![sem_epec()]);
    let feitos = retomar(&depois(&c, 90_000)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Epec));
    assert_eq!(c.notas.registro(&chave).unwrap().situacao, Situacao::Epec);
}

/// A recusa do lote inteiro: o Ambiente Nacional nem olhou o evento.
fn lote_recusado(cstat: &str, motivo: &str) -> Resp {
    ok(
        EVT,
        &format!(
            "<retEnvEvento versao=\"1.00\" xmlns=\"{NS}\"><idLote>1</idLote><tpAmb>2</tpAmb>\
             <verAplic>SP_EVENTOS_PL_100</verAplic><cOrgao>35</cOrgao><cStat>{cstat}</cStat>\
             <xMotivo>{motivo}</xMotivo></retEnvEvento>"
        ),
    )
}

/// O numero que a SEFAZ diz ja estar usado nao volta a ser o proximo livre: a emissao seguinte cairia nele de novo.
#[tokio::test]
async fn epec_com_o_numero_ja_usado_gasta_o_numero() {
    for (cstat, proximo) in [("485", 2), ("661", 2), ("662", 2), ("233", 1)] {
        let c = Cenario::novo(
            "nfe-epec-numero",
            vec![(EVT, evento(cstat, "Rejeicao", ""))],
        );
        let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
        assert_eq!(r.situacao, None);
        assert_eq!(
            c.notas.proximo_numero(HOM, "1").unwrap(),
            proximo,
            "{cstat}"
        );
    }
}

/// Enquanto o EPEC toma o lugar da pendente, a retomada nao comeca, e vice-versa: ela reenviaria a pendente.
#[tokio::test]
async fn a_retomada_e_a_troca_por_epec_nao_correm_juntas() {
    let c = Cenario::novo("nfe-subst-vez", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let vez = c.notas.vez_de_enviar().unwrap();
    let antes = c.gravador.servicos().len();
    let erro = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap_err();
    assert!(matches!(erro, crate::erro::Erro::Conflito(_)), "{erro}");
    let erro = retomar(&depois(&c, 5)).await.unwrap_err();
    assert!(erro.to_string().contains("trocada por EPEC"), "{erro}");
    assert_eq!(c.gravador.servicos().len(), antes, "nada foi a rede");
    assert_eq!(c.notas.listar().unwrap().len(), 1);
    drop(vez);

    let raiz = c.pasta.caminho().join("notas");
    c.roteiro(vec![
        (
            EVT,
            Resp::Din(Box::new(move |_| {
                assert!(NotasNfe::abrir(&raiz).unwrap().vez_de_enviar().is_err());
                tempo()
            })),
        ),
        (CON, tempo()),
    ]);
    epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    c.notas.vez_de_enviar().unwrap();
}

/// O EPEC que nao monta (a data de dois dias atras) nem vai a rede, e nao deixa a original presa a ele.
#[tokio::test]
async fn epec_que_nao_monta_nao_prende_a_substituida() {
    let c = Cenario::novo("nfe-subst-nao-monta", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let antes = c.gravador.servicos().len();
    let mut p = pedido_epec();
    p["emissao"] = json!((agora() - Duration::days(2)).to_rfc3339());
    let erro = epec_substituindo(&c.ctx(), p, true, Some(&pendente))
        .await
        .unwrap_err();
    assert!(erro.to_string().contains("228"), "{erro}");
    assert_eq!(c.gravador.servicos().len(), antes);
    assert_eq!(c.notas.listar().unwrap().len(), 1);
    assert_eq!(c.notas.registro(&pendente).unwrap().substituida_por, "");
}

/// Duas janelas mandam o mesmo EPEC: a retomada avisa na pasta antes de ir a rede, e a recusa do pedido da emissao (656) nao
/// tira da pasta a nota de que a outra ja cuida.
#[tokio::test]
async fn a_recusa_nao_descarta_a_nota_que_outra_janela_ja_retoma() {
    let c = Cenario::novo("nfe-epec-duas-janelas", vec![]);
    let raiz = c.pasta.caminho().join("notas");
    let recusa = || evento("656", "Rejeicao: Consumo Indevido", "");
    let outra = raiz.clone();
    c.roteiro(vec![(
        EVT,
        Resp::Din(Box::new(move |corpo| {
            let notas = NotasNfe::abrir(&outra).unwrap();
            let chave = entre(corpo, "<chNFe>", "</chNFe>");
            notas.marcar_tentativa(chave, agora().timestamp()).unwrap();
            recusa()
        })),
    )]);
    let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    // nem recusa, nem numero livre: quem chamou manda retomar, e nao emite outra
    assert_eq!(r.situacao, Some(Situacao::Pendente));
    assert_eq!(r.para_json()["status"], "sem_resposta");
    assert!(matches!(r.erro(), Some(crate::erro::Erro::Rede(_))));
    let frase = r.para_json()["frase"].to_string();
    assert!(frase.contains("(656)"), "{frase}");
    assert!(c.notas.ler_assinada(&r.chave).unwrap().is_some());

    let chave = r.chave.clone();
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            EVT,
            Resp::Din(Box::new(move |_| {
                let notas = NotasNfe::abrir(&raiz).unwrap();
                assert_eq!(notas.registro(&chave).unwrap().tentativas, 2);
                recusa()
            })),
        ),
    ]);
    retomar(&depois(&c, 5)).await.unwrap();
    c.notas.descartar_pendente(&r.chave).unwrap();

    // a outra janela ja tem o EPEC registrado: vale a situacao dela
    let outra = c.pasta.caminho().join("notas");
    c.roteiro(vec![(
        EVT,
        Resp::Din(Box::new(move |corpo| {
            let notas = NotasNfe::abrir(&outra).unwrap();
            notas
                .marcar_epec(entre(corpo, "<chNFe>", "</chNFe>"))
                .unwrap();
            recusa()
        })),
    )]);
    let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    assert_eq!(r.situacao, Some(Situacao::Epec));
    assert_eq!(r.para_json()["status"], "sem_resposta");

    // sem outra janela, a recusa solta o numero, como sempre
    c.roteiro(vec![(EVT, recusa())]);
    let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    assert_eq!(r.situacao, None);
    assert_eq!(c.notas.listar().unwrap().len(), 1, "so' a que esta em EPEC");
}

/// O mesmo na emissao comum: a retomada de outra janela ja reenviou a nota, e a recusa do momento (656) do primeiro envio nao
/// a tira da pasta. Sem outra janela, tira.
#[tokio::test]
async fn a_recusa_da_emissao_nao_descarta_a_nota_que_outra_janela_ja_retoma() {
    let c = Cenario::novo("nfe-duas-janelas", vec![]);
    for outra_janela in [true, false] {
        let raiz = c.pasta.caminho().join("notas");
        c.roteiro(vec![(
            AUT,
            Resp::Din(Box::new(move |_| {
                let notas = NotasNfe::abrir(&raiz).unwrap();
                let chave = notas.a_resolver().unwrap()[0].chave.clone();
                if outra_janela {
                    notas.marcar_tentativa(&chave, agora().timestamp()).unwrap();
                }
                envio("656", "Rejeicao: Consumo Indevido", "")
            })),
        )]);
        let r = emitir(&c.ctx(), pedido(), true).await.unwrap();
        if outra_janela {
            assert_eq!(r.situacao, Some(Situacao::Pendente));
            assert_eq!(r.para_json()["status"], "sem_resposta");
            assert!(r.frase().contains("outra janela"), "{}", r.frase());
            c.notas.descartar_pendente(&r.chave).unwrap();
        } else {
            assert_eq!(
                (r.situacao, r.para_json()["status"].as_str()),
                (None, Some("rejeitada"))
            );
        }
        assert!(c.notas.listar().unwrap().is_empty());
    }
}

/// O contrario: o reenvio da retomada volta com 656 (ou 999) enquanto o primeiro envio espera, e ele sai autorizado. A nota
/// esta' na pasta para guardar o resultado.
#[tokio::test]
async fn a_recusa_do_momento_na_retomada_nao_descarta_a_nota_cujo_envio_esta_em_andamento() {
    for cstat in ["656", "999"] {
        let c = Cenario::novo("nfe-reenvio-recusado", vec![(AUT, tempo()), (CON, tempo())]);
        let chave = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
        c.roteiro(vec![
            (CON, consulta("217", NAO_CONSTA, "")),
            (AUT, envio(cstat, "Rejeicao: recusa do momento", "")),
        ]);
        let feitos = retomar(&depois(&c, 5)).await.unwrap();
        assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
        let aviso = feitos[0].aviso.as_deref().unwrap();
        assert!(
            aviso.contains(cstat) && !aviso.contains("recusada"),
            "{aviso}"
        );
        assert_eq!(erro_da_retomada(&feitos).unwrap().codigo_saida(), 4);
        assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
        c.roteiro(vec![(CON, consulta("100", "Autorizado", NPROT))]);
        retomar(&depois(&c, 10)).await.unwrap();
        assert_eq!(
            c.notas.registro(&chave).unwrap().situacao,
            Situacao::Autorizada
        );
    }
}

/// A UF ainda nao recebeu o EPEC que o Ambiente Nacional acabou de registrar (468): e' caso de esperar, e nao de corrigir.
#[tokio::test]
async fn epec_que_a_uf_ainda_nao_recebeu_pede_so_espera() {
    let c = Cenario::novo("nfe-epec-468", vec![(EVT, tempo()), (CON, tempo())]);
    epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("136", "Evento registrado", NPROT_EPEC)),
        (AUT, envio("468", "Rejeicao: NF-e com EPEC inexistente", "")),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Epec));
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(aviso.contains("(468)"), "{aviso}");
    assert_eq!(erro_da_retomada(&feitos).unwrap().codigo_saida(), 4);
}

/// O EPEC que ficou no lugar da nota foi cancelado (ou denegado): a original autorizada e' a unica da venda, e nada manda
/// cancela-la, venha a autorizacao antes ou depois.
#[tokio::test]
async fn a_autorizada_cujo_epec_nao_vale_mais_nao_se_manda_cancelar() {
    for sem_valor in [Situacao::Cancelada, Situacao::Denegada] {
        for autorizada_antes in [true, false] {
            let c = Cenario::novo("nfe-epec-cancelado", vec![(AUT, tempo()), (CON, tempo())]);
            let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
            c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
            let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
                .await
                .unwrap()
                .registrado
                .chave;
            let autorizar = || {
                c.notas
                    .concluir(&original, Situacao::Autorizada, None, NPROT, "100")
            };
            let anular = || {
                c.notas
                    .concluir(&novo, sem_valor, None, NPROT, "101")
                    .unwrap()
            };
            if autorizada_antes {
                assert_eq!(autorizar().unwrap().a_fazer(), "cancelar");
                anular();
            } else {
                anular();
                // pendente, ela segue presa: solta, a retomada a reenviaria
                assert!(!c
                    .notas
                    .registro(&original)
                    .unwrap()
                    .substituida_por
                    .is_empty());
                c.roteiro(vec![(CON, consulta("100", "Autorizado", NPROT))]);
                let feitos = retomar(&depois(&c, 5)).await.unwrap();
                assert_eq!(feitos[0].a_fazer(), "", "{:?}", feitos[0].aviso);
            }
            let r = c.notas.registro(&original).unwrap();
            assert_eq!((r.situacao, r.a_fazer()), (Situacao::Autorizada, ""));
        }
    }
}

/// Quem cancela a NF-e do EPEC porque a venda se desfez ouve que a original pode valer, autorizada ou ainda sem resposta.
#[tokio::test]
async fn cancelar_o_epec_avisa_que_a_original_pode_valer() {
    for situacao in [Situacao::Autorizada, Situacao::Pendente, Situacao::Denegada] {
        let (c, original, novo) = com_a_original_trocada("nfe-cancela-epec").await;
        let concluir = |k: &str, s| c.notas.concluir(k, s, None, NPROT, "100").unwrap();
        concluir(&novo, Situacao::Autorizada);
        if situacao != Situacao::Pendente {
            concluir(&original, situacao);
        }
        c.roteiro(vec![(EVT, evento("135", "Evento registrado", NPROT))]);
        let r = super::cancelar(&c.ctx(), &novo, "Venda desfeita pelo cliente", None)
            .await
            .unwrap();
        assert_eq!((r.guardado, r.situacao), (true, Some(Situacao::Cancelada)));
        assert_eq!(
            r.duas_notas,
            (situacao != Situacao::Denegada).then_some(DuasNotas::OriginalPodeValer)
        );
    }
}

/// O EPEC no lugar da nota esta sem resposta, e a nota aparece autorizada: cancelada agora, a venda ficaria sem nota se o EPEC
/// for recusado. Registrado o EPEC, ai sim ela se cancela; recusado, ela e' a unica.
#[tokio::test]
async fn com_o_epec_sem_resposta_a_original_nao_se_manda_cancelar() {
    for registrado in [true, false] {
        let c = Cenario::novo("nfe-epec-mudo", vec![(AUT, tempo()), (CON, tempo())]);
        let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
        c.roteiro(vec![(EVT, tempo()), (CON, tempo())]);
        let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
            .await
            .unwrap()
            .registrado
            .chave;
        let r = c
            .notas
            .concluir(&original, Situacao::Autorizada, None, NPROT, "100")
            .unwrap();
        assert_eq!(r.a_fazer(), "consultar");
        let da_pasta = || c.notas.registro(&original).unwrap();
        assert_eq!(da_pasta().a_fazer(), "consultar");
        if registrado {
            c.notas.marcar_epec(&novo).unwrap();
            assert_eq!(da_pasta().a_fazer(), "cancelar");
        } else {
            c.notas.descartar_pendente(&novo).unwrap();
            assert_eq!(da_pasta().a_fazer(), "");
        }
    }
}

/// A original ja estava autorizada, e a NF-e do EPEC sai denegada numa retomada de depois: a linha dela lembra da original.
#[tokio::test]
async fn o_epec_denegado_depois_avisa_que_a_original_pode_valer() {
    let (c, original, novo) = com_a_original_trocada("nfe-epec-denegado-depois").await;
    c.notas
        .concluir(&original, Situacao::Autorizada, None, NPROT, "100")
        .unwrap();
    c.roteiro(vec![(
        AUT,
        envio("302", "Uso Denegado: Irregularidade fiscal", NPROT),
    )]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!((feitos.len(), feitos[0].chave.as_str()), (1, novo.as_str()));
    let j = feitos[0].para_json();
    assert!(j["aviso"].as_str().unwrap().contains("pode valer"), "{j}");
}

/// A original saiu autorizada com o EPEC ainda sem resposta, e o EPEC se resolve numa retomada de depois: a linha dele, a unica
/// desta retomada, manda cancelar a original. A consulta da original diz o mesmo, e antes disso manda esperar.
#[tokio::test]
async fn o_epec_que_sai_depois_da_original_manda_cancela_la() {
    let c = Cenario::novo("nfe-epec-depois", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, tempo()), (CON, tempo())]);
    let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap()
        .registrado
        .chave;
    let autorizada = || consulta("100", "Autorizado", NPROT);
    c.roteiro(vec![(CON, autorizada())]);
    let r = super::consultar(&c.ctx(), &original).await.unwrap();
    assert_eq!(
        (r.situacao, r.aviso),
        (Some(Situacao::Autorizada), Some(DuasNotas::EspereOEpec))
    );
    c.roteiro(vec![(CON, autorizada())]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!((feitos.len(), feitos[0].chave.as_str()), (1, novo.as_str()));
    assert_eq!(feitos[0].duas_notas, Some(DuasNotas::CanceleAOriginal));
    let j = feitos[0].para_json();
    assert!(j["aviso"].as_str().unwrap().contains("cancele-a"), "{j}");
    for (chave, diz) in [
        (&original, DuasNotas::CanceleEsta),
        (&novo, DuasNotas::CanceleAOriginal),
    ] {
        c.roteiro(vec![(CON, autorizada())]);
        let r = super::consultar(&c.ctx(), chave).await.unwrap();
        assert_eq!(r.aviso, Some(diz));
    }
    // cancelada a original, a venda tem uma nota so'
    c.roteiro(vec![(EVT, evento("135", "Evento registrado", NPROT))]);
    let r = super::cancelar(&c.ctx(), &original, "Venda ja esta em outra nota", None)
        .await
        .unwrap();
    assert_eq!((r.guardado, r.duas_notas), (true, None));
    c.roteiro(vec![(CON, autorizada())]);
    let r = super::consultar(&c.ctx(), &novo).await.unwrap();
    assert_eq!(r.aviso, None);
}

/// A SEFAZ denega a NF-e do EPEC e a pasta nao grava a resposta: a original e' a unica nota da venda, e a linha so' pode dizer
/// que nao gravou.
#[tokio::test]
async fn a_resposta_que_a_pasta_nao_gravou_nao_manda_cancelar_a_original() {
    let (c, original, novo) = com_a_original_trocada("nfe-denegada-sem-gravar").await;
    c.roteiro(vec![(CON, consulta("100", "Autorizado", NPROT))]);
    super::consultar(&c.ctx(), &original).await.unwrap();
    // uma pasta no lugar do arquivo que a resposta gravaria
    let no_lugar = c.notas.caminho_do_proc(&novo).unwrap();
    std::fs::create_dir_all(no_lugar.join("x")).unwrap();
    c.roteiro(vec![(AUT, envio("302", "Uso Denegado", NPROT))]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let do_epec = feitos.iter().find(|f| f.chave == novo).unwrap();
    assert_eq!((do_epec.acao, do_epec.duas_notas), ("transmitiu", None));
    let aviso = do_epec.aviso_inteiro().unwrap();
    assert!(
        aviso.contains("nao gravou") && !aviso.contains("cancele"),
        "{aviso}"
    );
}

/// A SEFAZ recusa a NF-e do EPEC e a pasta nao anota a recusa: a linha da original, autorizada na mesma retomada, manda retomar
/// antes de corrigir, porque a correcao ainda nao e' aceita.
#[tokio::test]
async fn a_recusa_que_a_pasta_nao_gravou_nao_manda_corrigir_pela_linha_da_original() {
    let mut vistas = 0;
    for n in 1..200 {
        let (c, original, novo) = com_a_original_trocada("nfe-recusa-sem-gravar").await;
        c.roteiro(vec![
            (CON, consulta("100", "Autorizado", NPROT)),
            (AUT, envio("611", "Rejeicao: GTIN invalido", "")),
        ]);
        falha::ligar(Defeito::SoLeitura, n);
        let feitos = retomar(&depois(&c, 5)).await;
        if falha::desligar().is_none() {
            break;
        }
        let Ok(feitos) = feitos else { continue };
        let de = |k: &str| feitos.iter().find(|f| f.chave == k);
        let (Some(da_original), Some(do_epec)) = (de(&original), de(&novo)) else {
            continue;
        };
        if do_epec.recusa_sem_gravar() && da_original.situacao == Some(Situacao::Autorizada) {
            let aviso = da_original.aviso_inteiro().unwrap();
            assert!(aviso.contains("retome de novo antes"), "{n}: {aviso}");
            let do_lote = erro_da_retomada(&feitos).unwrap().mensagem();
            assert!(
                do_lote.contains("retome de novo e so' entao"),
                "{n}: {do_lote}"
            );
            // com outra nota do lote ainda sem resposta, as duas coisas se dizem
            let mut muda = do_epec.clone();
            (muda.status, muda.resultado) = ("sem_resposta", Value::Null);
            let do_lote = erro_da_retomada(&[do_epec.clone(), muda]).unwrap();
            assert_eq!(do_lote.codigo_saida(), 4);
            let do_lote = do_lote.mensagem();
            assert!(
                do_lote.contains("retome de novo e so' entao"),
                "{n}: {do_lote}"
            );
            vistas += 1;
        }
    }
    assert!(vistas > 0);
}

/// A original ja estava autorizada antes, e a pasta nao anota a recusa da NF-e do EPEC: a linha, a unica desta retomada, lembra da
/// original e manda retomar.
#[tokio::test]
async fn a_recusa_que_a_pasta_nao_gravou_ainda_diz_da_original() {
    let mut vistas = 0;
    for n in 1..200 {
        let (c, original, novo) = com_a_original_trocada("nfe-recusa-sem-original").await;
        c.notas
            .concluir(&original, Situacao::Autorizada, None, NPROT, "100")
            .unwrap();
        c.roteiro(vec![(AUT, envio("611", "Rejeicao: GTIN invalido", ""))]);
        falha::ligar(Defeito::SoLeitura, n);
        let feitos = retomar(&depois(&c, 5)).await;
        if falha::desligar().is_none() {
            break;
        }
        let Ok(feitos) = feitos else { continue };
        let Some(f) = (feitos.iter()).find(|f| f.chave == novo && f.recusa_sem_gravar()) else {
            continue;
        };
        assert_eq!(f.duas_notas, Some(DuasNotas::RetomeEstaAntes), "{n}");
        vistas += 1;
    }
    assert!(vistas > 0);
}

/// As duas saem autorizadas na mesma retomada: a linha da original ja manda cancela-la, e a do EPEC nao repete.
#[tokio::test]
async fn as_duas_na_mesma_retomada_mandam_cancelar_uma_vez_so() {
    let (c, original, novo) = com_a_original_trocada("nfe-duas-juntas").await;
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let de = |k: &str| feitos.iter().find(|f| f.chave == k).unwrap();
    assert_eq!(de(&novo).situacao, Some(Situacao::Autorizada));
    assert_eq!(
        (de(&original).a_fazer(), de(&novo).duas_notas),
        ("cancelar", None)
    );
}

/// O cancelamento da NF-e do EPEC que chega por consulta avisa igual.
#[tokio::test]
async fn a_consulta_que_acha_o_epec_cancelado_avisa_da_original() {
    let (c, original, novo) = com_a_original_trocada("nfe-consulta-epec").await;
    for k in [&original, &novo] {
        c.notas
            .concluir(k, Situacao::Autorizada, None, NPROT, "100")
            .unwrap();
    }
    c.roteiro(vec![(
        CON,
        consulta("101", "Cancelamento homologado", NPROT),
    )]);
    let r = super::consultar(&c.ctx(), &novo).await.unwrap();
    assert_eq!(r.situacao, Some(Situacao::Cancelada));
    let j = r.para_json();
    assert!(j["aviso"].as_str().unwrap().contains("pode valer"), "{j}");
}

/// Na mesma retomada a NF-e do EPEC e' denegada e a original aparece autorizada: a original e' a unica da venda.
#[tokio::test]
async fn o_epec_denegado_na_mesma_retomada_nao_manda_cancelar_a_original() {
    let (c, original, _) = com_a_original_trocada("nfe-epec-denegado").await;
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (
            AUT,
            envio("302", "Uso Denegado: Irregularidade fiscal", NPROT),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(c.gravador.restantes(), 0);
    let da_original = feitos.iter().find(|f| f.chave == original).unwrap();
    assert_eq!(da_original.situacao, Some(Situacao::Autorizada));
    assert_eq!(da_original.a_fazer(), "", "{:?}", da_original.aviso);
    let aviso = da_original.aviso.as_deref().unwrap();
    assert!(aviso.contains("nao vale mais"), "{aviso}");
}

/// A nota sem resposta que um EPEC registrado trocou: o cenario, a chave dela e a do EPEC.
async fn com_a_original_trocada(nome: &str) -> (Cenario, String, String) {
    let c = Cenario::novo(nome, vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap()
        .registrado
        .chave;
    (c, original, novo)
}

/// Outra janela trocou a nota por um EPEC e a retomada a autorizou, tudo antes de o primeiro envio voltar com 656: a resposta
/// manda cancela-la.
#[tokio::test]
async fn a_recusa_da_nota_que_outra_janela_trocou_e_autorizou_manda_cancelar() {
    let c = Cenario::novo("nfe-trocada-e-autorizada", vec![]);
    let raiz = c.pasta.caminho().join("notas");
    c.roteiro(vec![(
        AUT,
        Resp::Din(Box::new(move |_| {
            let notas = NotasNfe::abrir(&raiz).unwrap();
            let mut epec = notas.a_resolver().unwrap()[0].clone();
            epec.substitui = std::mem::replace(&mut epec.chave, chave_de("11222333000181", 2));
            epec.numero = "2".into();
            notas.guardar_pendente(&epec, "<NFe/>").unwrap();
            notas
                .concluir(&epec.substitui, Situacao::Autorizada, None, NPROT, "100")
                .unwrap();
            envio("656", "Rejeicao: Consumo Indevido", "")
        })),
    )]);
    let r = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(r.situacao, Some(Situacao::Autorizada));
    let j = r.para_json();
    let aviso = j["avisos"].as_array().unwrap().last().unwrap();
    assert_eq!(aviso["codigo"], "venda_ja_em_epec", "{j}");
}

/// A pasta que nao grava a tentativa nao reenvia, e o aviso diz isso. Que falta o XML, so' se ele falta mesmo.
#[tokio::test]
async fn sem_gravar_a_tentativa_a_nota_comum_nao_se_reenvia() {
    for falta_o_xml in [false, true] {
        let c = Cenario::novo("nfe-sem-marca", vec![(AUT, tempo()), (CON, tempo())]);
        let chave = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
        if falta_o_xml {
            let mes = c.pasta.caminho().join("notas/nfe/2026/10");
            for f in std::fs::read_dir(mes).unwrap() {
                let f = f.unwrap().path();
                if f.to_string_lossy().contains(&chave) {
                    std::fs::remove_file(f).unwrap();
                }
            }
        }
        c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
        let trava = crate::notas::trava::segurar(c.notas.pasta());
        let feitos = retomar(&depois(&c, 5)).await.unwrap();
        drop(trava);
        assert_eq!(c.gravador.restantes(), 0);
        let aviso = feitos[0].aviso.as_deref().unwrap();
        assert!(aviso.contains("nao gravou"), "{aviso}");
        assert_eq!(aviso.contains("NF-e assinada"), falta_o_xml, "{aviso}");
    }
}

/// O motivo da espera (468) nao esconde que a pasta nao guardou o evento do EPEC, nem que o protocolo dele se perdeu.
#[tokio::test]
async fn os_avisos_da_nota_em_epec_se_somam() {
    let c = Cenario::novo("nfe-avisos-juntos", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    // um diretorio no lugar do arquivo do evento
    let mes = c.pasta.caminho().join("notas/nfe/2026/10");
    std::fs::create_dir_all(mes.join(format!("{chave}-110140-1-procEventoNFe.xml"))).unwrap();
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("136", "Evento registrado", NPROT_EPEC)),
        (AUT, envio("468", "Rejeicao: NF-e com EPEC inexistente", "")),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let aviso = feitos[0].aviso.as_deref().unwrap();
    for parte in [
        "(468)",
        super::eventos::AVISO_EVENTO_SEM_PASTA,
        "protocolo do EPEC se perdeu",
    ] {
        assert!(aviso.contains(parte), "falta {parte:?} em {aviso}");
    }
}

/// A retomada da nota comum tambem avisa na pasta antes de ir a rede.
#[tokio::test]
async fn a_retomada_anota_a_tentativa_antes_da_rede() {
    let c = Cenario::novo("nfe-tentativa-antes", vec![(AUT, tempo()), (CON, tempo())]);
    let chave = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let (raiz, k) = (c.pasta.caminho().join("notas"), chave.clone());
    c.roteiro(vec![(
        CON,
        Resp::Din(Box::new(move |_| {
            let notas = NotasNfe::abrir(&raiz).unwrap();
            assert_eq!(notas.registro(&k).unwrap().tentativas, 1);
            tempo()
        })),
    )]);
    retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(c.notas.registro(&chave).unwrap().tentativas, 1);
}

/// Outra janela trocou a nota por um EPEC enquanto o primeiro envio esperava: a recusa dele nao diz que a venda nao saiu, e a
/// autorizacao manda cancelar a nota.
#[tokio::test]
async fn a_nota_que_outra_janela_trocou_por_epec_enquanto_o_envio_esperava() {
    for autorizada in [false, true] {
        let c = Cenario::novo("nfe-trocada-em-voo", vec![]);
        let raiz = c.pasta.caminho().join("notas");
        c.roteiro(vec![(
            AUT,
            Resp::Din(Box::new(move |_| {
                let notas = NotasNfe::abrir(&raiz).unwrap();
                let mut epec = notas.a_resolver().unwrap()[0].clone();
                epec.substitui = std::mem::replace(&mut epec.chave, chave_de("11222333000181", 2));
                epec.numero = "2".into();
                notas.guardar_pendente(&epec, "<NFe/>").unwrap();
                if autorizada {
                    envio("100", "Autorizado o uso da NF-e", NPROT)
                } else {
                    envio("656", "Rejeicao: Consumo Indevido", "")
                }
            })),
        )]);
        let r = emitir(&c.ctx(), pedido(), true).await.unwrap();
        let j = r.para_json();
        if autorizada {
            assert_eq!(r.situacao, Some(Situacao::Autorizada));
            let aviso = j["avisos"].as_array().unwrap().last().unwrap();
            assert_eq!(aviso["codigo"], "venda_ja_em_epec");
        } else {
            assert_eq!(r.situacao, Some(Situacao::Pendente));
            assert_eq!(j["status"], "sem_resposta");
            let frase = j["frase"].as_str().unwrap();
            assert!(
                frase.contains("(656)") && frase.contains("no EPEC de chave"),
                "{frase}"
            );
        }
        assert_eq!(c.notas.listar().unwrap().len(), 2);
    }
}

/// Sem a tentativa anotada, o EPEC nao se registra de novo: a emissao em outra janela poderia descartar a nota dele.
#[tokio::test]
async fn sem_gravar_a_tentativa_o_epec_nao_se_registra_de_novo() {
    let c = Cenario::novo("nfe-epec-sem-marca", vec![(EVT, tempo()), (CON, tempo())]);
    epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    c.roteiro(vec![(CON, consulta("217", NAO_CONSTA, ""))]);
    // outro processo segurando a pasta: toda gravacao falha
    let trava = crate::notas::trava::segurar(c.notas.pasta());
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    drop(trava);
    assert_eq!(c.gravador.restantes(), 0);
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(aviso.contains("nao gravou"), "{aviso}");
}

/// Entre a leitura da lista e a marca, a emissao em outra janela recebeu a recusa e tirou a nota da pasta: ela nao se reenvia.
#[tokio::test]
async fn a_nota_que_saiu_da_pasta_no_meio_nao_se_reenvia() {
    let c = Cenario::novo("nfe-saiu-no-meio", vec![(AUT, tempo()), (CON, tempo())]);
    let primeira = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let (raiz, envios) = (c.pasta.caminho().join("notas"), envios_da(&c, &primeira));
    // a leitura da assinada e' o ultimo passo antes da marca: a pasta muda ali
    super::retomada::ANTES_DA_MARCA.with(|f| {
        *f.borrow_mut() = Some(Box::new({
            let chave = primeira.clone();
            move || {
                let notas = NotasNfe::abrir(&raiz).unwrap();
                notas.descartar_pendente(&chave).unwrap();
            }
        }));
    });
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!((feitos.len(), feitos[0].situacao), (1, None));
    assert_eq!(envios_da(&c, &primeira), envios);
    assert_eq!(c.gravador.restantes(), 0);
}

/// O EPEC registrado de novo que a pasta nao guarda: a autorizacao que vem em seguida nao esconde o aviso.
#[tokio::test]
async fn o_epec_que_a_pasta_nao_guardou_avisa_mesmo_com_a_nota_autorizada() {
    let c = Cenario::novo("nfe-epec-sem-pasta", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    // um diretorio no lugar do arquivo do evento
    let mes = c.pasta.caminho().join("notas/nfe/2026/10");
    std::fs::create_dir_all(mes.join(format!("{chave}-110140-1-procEventoNFe.xml"))).unwrap();
    let antes = std::fs::read_dir(&mes).unwrap().count();
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("136", "Evento registrado", NPROT_EPEC)),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Autorizada));
    assert_eq!(
        feitos[0].aviso,
        Some(format!(
            "{}. Motivo: nao foi possivel gravar na pasta de notas. Anote o protocolo do EPEC: {NPROT_EPEC}",
            super::eventos::AVISO_EVENTO_SEM_PASTA
        )),
        "{antes} arquivos no mes"
    );
}

/// O Ambiente Nacional registrou o EPEC e a pasta deixou de se ler: nem o evento nem a situacao se gravam, e a linha diz que o
/// EPEC existe.
#[tokio::test]
async fn o_epec_registrado_com_a_pasta_ilegivel_nao_segue_como_estava() {
    let c = Cenario::novo(
        "nfe-epec-pasta-ilegivel",
        vec![(EVT, tempo()), (CON, tempo())],
    );
    epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    let indice = c.pasta.caminho().join("notas/nfe/indice.json");
    assert!(indice.is_file());
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            EVT,
            Resp::Din(Box::new(move |_| {
                std::fs::write(&indice, "x").unwrap();
                evento("136", "Evento registrado", NPROT_EPEC)
            })),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let aviso = feitos[0].aviso.as_deref().unwrap();
    for parte in [
        "o EPEC esta registrado",
        "ilegivel",
        "NAO foi transmitida",
        "retome de novo",
    ] {
        assert!(aviso.contains(parte), "{aviso}");
    }
    assert!(!aviso.contains("NAO repita"), "{aviso}");
    assert!(aviso.contains(NPROT_EPEC), "{aviso}");
    assert_eq!(feitos[0].resultado["protocolo"], NPROT_EPEC);
    assert_eq!(feitos[0].situacao, Some(Situacao::Pendente));
    // o Ambiente Nacional respondeu: nao e' nota sem resultado
    let erro = erro_da_retomada(&feitos).unwrap().to_string();
    assert!(
        erro.contains("EPEC registrado") && !erro.contains("sem resultado"),
        "{erro}"
    );
}

/// O Ambiente Nacional recusou o EPEC, e a pasta deixou de se ler: a nota segue nela, e nada diz que o numero esta livre.
#[tokio::test]
async fn o_epec_recusado_com_a_pasta_ilegivel_segue_pendente() {
    for cstat in ["228", "661"] {
        let c = Cenario::novo(&format!("nfe-epec-recusa-ilegivel-{cstat}"), vec![]);
        let indice = c.pasta.caminho().join("notas/nfe/indice.json");
        c.roteiro(vec![(
            EVT,
            Resp::Din(Box::new(move |_| {
                std::fs::write(&indice, "x").unwrap();
                evento(cstat, "Rejeicao: recusado", "")
            })),
        )]);
        let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
        assert_eq!(r.situacao, Some(Situacao::Pendente), "{cstat}");
        assert!(
            r.resultado.frase.contains("retome os pendentes"),
            "{}",
            r.resultado.frase
        );
    }
}

/// Outra janela tirou a nota da pasta enquanto o EPEC se registrava: nao se manda retomar o que nao esta na lista.
#[tokio::test]
async fn o_epec_registrado_da_nota_que_saiu_da_pasta_nao_manda_retomar() {
    let c = Cenario::novo("nfe-epec-nota-sumiu", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let (raiz, da_nota) = (c.pasta.caminho().join("notas"), chave.clone());
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            EVT,
            Resp::Din(Box::new(move |_| {
                let outra = crate::notas::nfe::NotasNfe::abrir(&raiz).unwrap();
                outra.descartar_pendente(&da_nota).unwrap();
                evento("136", "Evento registrado", NPROT_EPEC)
            })),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert_eq!(
        (feitos[0].situacao, feitos[0].status),
        (None, "epec_sem_nota")
    );
    assert_eq!(feitos[0].resultado["protocolo"], NPROT_EPEC);
    assert!(
        aviso.contains("saiu da pasta") && !aviso.contains("retome"),
        "{aviso}"
    );
    // a linha de comando, a API e o MCP nao dao isto como sucesso, nem quando outra nota segue sem resultado
    assert!(erro_da_retomada(&feitos).is_some());
    let mut lote = vec![feitos[0].clone(), feitos[0].clone()];
    lote[1].situacao = Some(Situacao::Pendente);
    lote[1].status = "sem_resposta";
    lote.push(feitos[0].clone());
    lote[2].status = "rejeitada";
    let erro = erro_da_retomada(&lote).unwrap().to_string();
    for parte in ["sem resultado", "EPEC registrado", "1 nota foi recusada"] {
        assert!(erro.contains(parte), "{erro}");
    }
}

/// O 206 (numero inutilizado) recusa a nota, e o numero nao volta a ser o proximo livre: a emissao seguinte cairia nele de novo.
#[tokio::test]
async fn o_numero_inutilizado_nao_volta_a_ser_o_proximo() {
    for (cstat, proximo) in [("206", 2), ("778", 1)] {
        let c = Cenario::novo("nfe-206", vec![(AUT, tempo()), (CON, tempo())]);
        emitir(&c.ctx(), pedido(), true).await.unwrap();
        c.roteiro(vec![
            (CON, consulta("217", NAO_CONSTA, "")),
            (AUT, envio(cstat, "Rejeicao", "")),
        ]);
        let feitos = retomar(&depois(&c, 5)).await.unwrap();
        assert_eq!(
            (feitos[0].status, feitos[0].situacao),
            ("rejeitada", None),
            "{cstat}"
        );
        assert_eq!(feitos[0].numero_inutilizado(), cstat == "206");
        assert_eq!(
            c.notas.proximo_numero(HOM, "1").unwrap(),
            proximo,
            "{cstat}"
        );
    }
}

/// O mesmo com a UF ja' sabendo do EPEC (124): a nota que saiu da pasta no meio nao tem o numero livre.
#[tokio::test]
async fn o_124_da_nota_que_saiu_da_pasta_diz_que_o_epec_existe() {
    let c = Cenario::novo("nfe-124-nota-sumiu", vec![(EVT, tempo()), (CON, tempo())]);
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let (raiz, da_nota) = (c.pasta.caminho().join("notas"), chave.clone());
    c.roteiro(vec![(
        CON,
        Resp::Din(Box::new(move |_| {
            let outra = crate::notas::nfe::NotasNfe::abrir(&raiz).unwrap();
            outra.descartar_pendente(&da_nota).unwrap();
            consulta("124", "Autorizado o EPEC", "")
        })),
    )]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(
        (feitos[0].situacao, feitos[0].status),
        (None, "epec_sem_nota")
    );
    assert!(erro_da_retomada(&feitos).is_some());
}

/// O 124 com a pasta que deixou de se ler: a SEFAZ respondeu que o EPEC existe, e nao e' nota sem resultado.
#[tokio::test]
async fn o_124_com_a_pasta_ilegivel_diz_que_o_epec_existe() {
    let c = Cenario::novo("nfe-124-ilegivel", vec![(EVT, tempo()), (CON, tempo())]);
    epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    let indice = c.pasta.caminho().join("notas/nfe/indice.json");
    assert!(indice.is_file());
    c.roteiro(vec![(
        CON,
        Resp::Din(Box::new(move |_| {
            std::fs::write(&indice, "x").unwrap();
            consulta("124", "Autorizado o EPEC", "")
        })),
    )]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(feitos[0].status, "epec_sem_marca");
    let erro = erro_da_retomada(&feitos).unwrap().to_string();
    assert!(!erro.contains("sem resultado"), "{erro}");
}

/// O primeiro EPEC, com a nota tirada da pasta durante o envio: o JSON avisa, com o protocolo.
#[tokio::test]
async fn o_epec_da_nota_que_sumiu_no_envio_avisa_no_json() {
    let c = Cenario::novo("nfe-epec-sumiu-no-envio", Vec::new());
    let raiz = c.pasta.caminho().join("notas");
    c.roteiro(vec![(
        EVT,
        Resp::Din(Box::new(move |_| {
            let outra = crate::notas::nfe::NotasNfe::abrir(&raiz).unwrap();
            for r in outra.listar().unwrap() {
                outra.descartar_pendente(&r.chave).unwrap();
            }
            evento("136", "Evento registrado", NPROT_EPEC)
        })),
    )]);
    let r = epec(&c.ctx(), pedido_epec(), true).await.unwrap();
    assert!(r.aviso.as_ref().unwrap().sem_a_nota());
    let v = r.para_json();
    assert_eq!(v["protocolo"], NPROT_EPEC);
    assert!(
        v["aviso"].as_str().unwrap().contains("saiu da pasta"),
        "{v}"
    );
}

/// O EPEC se registrou, a pasta nao o guardou, e a transmissao tambem nao se gravou: os dois avisos aparecem.
#[tokio::test]
async fn a_falha_da_transmissao_nao_esconde_o_epec_que_a_pasta_nao_guardou() {
    let c = Cenario::novo(
        "nfe-epec-e-nota-sem-pasta",
        vec![(EVT, tempo()), (CON, tempo())],
    );
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let mes = c.pasta.caminho().join("notas/nfe/2026/10");
    for nome in ["110140-1-procEventoNFe", "procNFe"] {
        std::fs::create_dir_all(mes.join(format!("{chave}-{nome}.xml"))).unwrap();
    }
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (EVT, evento("136", "Evento registrado", NPROT_EPEC)),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let aviso = feitos[0].aviso.as_deref().unwrap();
    assert!(aviso.contains("nao gravou o resultado"), "{aviso}");
    assert!(
        aviso.contains(super::eventos::AVISO_EVENTO_SEM_PASTA) && aviso.contains("Motivo: "),
        "{aviso}"
    );
    assert!(aviso.contains(NPROT_EPEC), "{aviso}");
}

/// O vinculo novo apaga o 217 de uma consulta antiga: entre um EPEC e outro a nota foi reenviada, e pode ter saido.
#[tokio::test]
async fn o_217_de_antes_nao_vale_para_o_epec_novo() {
    let (c, pendente, epec) = com_substituida("nfe-subst-217-velho").await;
    c.notas.anotar_consulta(&pendente, "217").unwrap();
    let mut outro = c.notas.registro(&epec).unwrap();
    outro.chave = chave_de("11222333000181", 3);
    outro.numero = "3".into();
    // com o primeiro EPEC valendo, um segundo nao toma o lugar, e nada dele fica na pasta
    assert_eq!(
        c.notas.guardar_pendente(&outro, "<NFe/>"),
        Err(crate::notas::ErroNotas::NumeroNfeOcupado)
    );
    assert!(c.notas.registro(&outro.chave).is_err());

    let (c, pendente, epec) = {
        let c = Cenario::novo("nfe-subst-217-novo", vec![(AUT, tempo()), (CON, tempo())]);
        let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
        c.roteiro(vec![(EVT, tempo()), (CON, tempo())]);
        let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
            .await
            .unwrap();
        (c, pendente, r.registrado.chave)
    };
    c.notas.anotar_consulta(&pendente, "217").unwrap();
    c.notas.descartar_pendente(&epec).unwrap();
    c.roteiro(vec![(EVT, tempo()), (CON, tempo())]);
    epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    assert_eq!(c.notas.registro(&pendente).unwrap().a_fazer(), "consultar");
}

/// A substituida que some da pasta no meio (outra janela) nao derruba a retomada das outras.
#[tokio::test]
async fn a_substituida_que_some_no_meio_nao_interrompe_a_retomada() {
    let (c, pendente, epec) = com_substituida("nfe-subst-some").await;
    c.roteiro(vec![(AUT, tempo()), (CON, tempo())]);
    let comum = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let (raiz, chave) = (c.pasta.caminho().join("notas"), pendente.clone());
    c.roteiro(vec![
        (
            CON,
            Resp::Din(Box::new(move |_| {
                let notas = NotasNfe::abrir(&raiz).unwrap();
                notas.descartar_pendente(&chave).unwrap();
                tempo()
            })),
        ),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let de = |chave: &str| feitos.iter().find(|f| f.chave == chave).unwrap();
    assert_eq!(de(&comum).status, "sem_resposta");
    assert_eq!(de(&pendente).situacao, None);
    assert!(de(&pendente).aviso.is_some());
    assert_eq!(de(&epec).situacao, Some(Situacao::Autorizada));
}

/// O EPEC recusado na retomada sai da pasta e solta a nota que ele substituia: ela volta a ser uma pendente comum.
#[tokio::test]
async fn epec_recusado_na_retomada_solta_a_substituida() {
    let c = Cenario::novo("nfe-epec-solta", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, tempo()), (CON, tempo())]);
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente))
        .await
        .unwrap();
    let epec = r.registrado.chave;
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (
            EVT,
            evento("233", "Rejeicao: IE do destinatario nao cadastrada", ""),
        ),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!(
        (
            feitos[0].chave.as_str(),
            feitos[0].situacao,
            feitos[0].status
        ),
        (epec.as_str(), None, "rejeitada")
    );
    assert_eq!(
        (
            feitos[1].chave.as_str(),
            feitos[1].acao,
            feitos[1].a_fazer()
        ),
        (pendente.as_str(), "nada", "")
    );
    assert!(c.notas.registro(&epec).is_err());
    assert_eq!(c.notas.registro(&pendente).unwrap().substituida_por, "");

    // e a retomada seguinte a reenvia, como a qualquer pendente
    c.roteiro(vec![
        (CON, consulta("217", NAO_CONSTA, "")),
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
    ]);
    let feitos = retomar(&depois(&c, 10)).await.unwrap();
    assert_eq!(
        (feitos[0].acao, feitos[0].situacao),
        ("reenviou", Some(Situacao::Autorizada))
    );
}

/// A SEFAZ de producao diz 217 da nota de teste (e vice-versa): a nota do outro ambiente nao se consulta, e o 217 dela nao
/// libera a inutilizacao.
#[tokio::test]
async fn a_nota_do_outro_ambiente_nao_vai_a_rede() {
    let (c, pendente, epec) = com_substituida("nfe-subst-ambiente").await;
    let mut config = c.config.clone();
    config.nfe.ambiente = "producao".into();
    let gravador = Gravador::novo(vec![]);
    let cliente = cliente(&config, gravador.clone());
    let ctx = Contexto::novo(&cliente, &c.certificado, &config, Some(&c.notas))
        .com_agora(agora() + Duration::seconds(5));
    let feitos = retomar(&ctx).await.unwrap();
    assert!(gravador.servicos().is_empty());
    let mut chaves: Vec<&str> = feitos.iter().map(|f| f.chave.as_str()).collect();
    chaves.sort_unstable();
    assert_eq!(chaves, [pendente.as_str(), epec.as_str()]);
    for f in &feitos {
        assert_eq!((f.acao, f.status), ("nada", "outro_ambiente"));
        let aviso = f.aviso.as_deref().unwrap();
        assert!(aviso.contains("volte ao ambiente dela"), "{aviso}");
    }
    // esperar a volta ao ambiente dela nao e' "sem resultado, tente de novo"
    assert!(erro_da_retomada(&feitos).is_none());
    let p = c.notas.registro(&pendente).unwrap();
    assert_eq!((p.cstat.as_str(), p.a_fazer()), ("", "consultar"));
}

/// O `inutNFe` da biblioteca e' do modelo 55: com a pasta da NFC-e, o numero queimado seria o de uma NF-e.
#[tokio::test]
async fn a_pasta_da_nfce_nao_inutiliza() {
    let c = Cenario::novo("nfce-nao-inutiliza", vec![]);
    let notas = NotasNfe::abrir_nfce(c.pasta.caminho().join("notas")).unwrap();
    let ctx =
        Contexto::novo(&c.cliente, &c.certificado, &c.config, Some(&notas)).com_agora(agora());
    let erro = inutilizar(&ctx, None, 1, 1, JUST_INU).await.unwrap_err();
    assert_eq!(erro.codigo_saida(), 2);
    assert!(erro.to_string().contains("modelo 55"), "{erro}");
}

/// A substituida que a SEFAZ diz ter so' o EPEC (dado de versao anterior: um EPEC trocado por outro) nao se transmite: seria a
/// segunda nota da venda.
#[tokio::test]
async fn substituida_com_epec_na_sefaz_nao_e_transmitida() {
    let (c, pendente, epec) = com_substituida("nfe-subst-124").await;
    // o 124 fica gravado: a UF que depois diz nao ter a nota (217) nao libera o numero, porque o EPEC existe
    for (quando, resposta, autoriza) in [
        (5, consulta("124", "Autorizado o EPEC", ""), true),
        (3600, consulta("217", NAO_CONSTA, ""), false),
        (5400, consulta("124", "Autorizado o EPEC", ""), false),
    ] {
        let mut r = vec![(CON, resposta)];
        if autoriza {
            r.push((
                AUT,
                envio("100", "Autorizado o uso da NF-e", "135260000000002"),
            ));
        }
        c.roteiro(r);
        let feitos = retomar(&depois(&c, quando)).await.unwrap();
        let dela = feitos.iter().find(|f| f.chave == pendente).unwrap();
        assert_eq!(
            (dela.acao, dela.situacao, dela.a_fazer()),
            ("consultou", Some(Situacao::Epec), "falar_com_o_contador")
        );
        let aviso = dela.aviso.as_deref().unwrap();
        assert!(aviso.contains("so' uma das duas"), "{aviso}");
        assert_eq!(dela.para_json()["substituida_por"], epec.as_str());
        assert!(erro_da_retomada(&feitos).is_none(), "repetir nao resolve");
        let linha = c.notas.registro(&pendente).unwrap();
        assert_eq!(linha.a_fazer(), "falar_com_o_contador");
        assert!(!linha.inutilizavel_por_substituicao());
    }
    // autorizada mais tarde, se cancela
    c.roteiro(vec![(
        CON,
        consulta("100", "Autorizado o uso da NF-e", NPROT),
    )]);
    let feitos = retomar(&depois(&c, 7200)).await.unwrap();
    assert_eq!(
        (feitos.len(), feitos[0].a_fazer(), feitos[0].situacao),
        (1, "cancelar", Some(Situacao::Autorizada))
    );
    let dela = c
        .gravador
        .corpos()
        .into_iter()
        .filter(|b| b.contains("<enviNFe") && b.contains(&pendente))
        .count();
    assert_eq!(dela, 1, "so' o primeiro envio, o que ficou sem resposta");
}

/// O servico parado nao recusa o EPEC: a nota dele fica pendente e ligada a de antes, e quem a mostra manda retomar.
#[tokio::test]
async fn epec_com_o_servico_parado_fica_pendente_e_ligado_a_nota_de_antes() {
    let c = Cenario::novo("nfe-subst-parado", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap();
    // o lote inteiro volta com o 108, sem retEvento
    let parado = format!(
        "<retEnvEvento versao=\"1.00\" xmlns=\"{NS}\"><idLote>1</idLote><tpAmb>2</tpAmb><verAplic>AN</verAplic>\
         <cOrgao>91</cOrgao><cStat>108</cStat><xMotivo>Servico Paralisado Momentaneamente</xMotivo></retEnvEvento>"
    );
    c.roteiro(vec![(EVT, ok(EVT, &parado))]);
    let r = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&pendente.chave))
        .await
        .unwrap();
    assert_eq!(r.registrado.situacao, Some(Situacao::Pendente));
    let p = c.notas.registro(&pendente.chave).unwrap();
    assert_eq!(p.substituida_por, r.registrado.chave);
    assert_eq!(c.notas.listar().unwrap().len(), 2);
}
