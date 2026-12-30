// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emitente sem inscricao estadual (contribuinte exclusivo do IBS/CBS, NT 2026.007 v1.11): a NF-e 55 dele so' a SVRS
//! autoriza (C17-11, rejeicao 166) e os eventos dele vao a SVRS (1P10-40, rejeicao 188), salvo a serie 890-919. Status,
//! consulta e inutilizacao, que a NT nao cita, vao a SVRS, onde a nota esta.
//! O do Rio Grande do Sul usa a SEFAZ-RS (nota do item 2 da v1.12), e so' a recusa por endereco errado o leva a SVRS.

mod nfe_sefaz_comum;

use chrono::{TimeZone, Utc};
use nfe_sefaz_comum::eventos::*;
use nfe_sefaz_comum::*;
use rustnf::nfe::sefaz::evento::{Manifestacao, TipoManifestacao};
use rustnf::nfe::sefaz::{
    tabela, ClienteSefaz, Config, Desfecho, PedidoInutilizar, Servico, SituacaoServico,
};
use rustnf::nfe::vigencias::Ambiente::Homologacao;
use serde_json::{json, Value};

const JUST: &str = "Cancelamento por erro no pedido";

fn url_svrs(s: Servico) -> String {
    let u = tabela::url_do_autorizador("SVRS", Homologacao, s).unwrap();
    assert!(u.contains("svrs.rs.gov.br"), "{u}");
    u
}

/// O pedido do emitente ficticio de SP sem IE: o produto sem ICMS e com o grupo IBSCBS.
fn pedido_sem_ie(numero: i64, serie: i64) -> Value {
    let mut p = pedido(numero, 2);
    p["serie"] = json!(serie);
    p["emit"]["ie"] = Value::Null;
    p["emit"]["crt"] = json!(3);
    let it = p["itens"][0].as_object_mut().unwrap();
    it.remove("icms");
    it.insert(
        "ibscbs".into(),
        json!({"cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2026-10-03"}),
    );
    p
}

fn nfe_sem_ie(numero: i64) -> (String, String) {
    nfe_de(&pedido_sem_ie(numero, 1))
}

/// Cliente de SP (ou da UF dada) com o relogio em 03/10/2026, com ou sem `sem_ie`.
fn cliente_de(uf: &str, sem_ie: bool, f: Gravador) -> ClienteSefaz<Gravador> {
    let mut cfg = Config::novo(uf, Homologacao);
    cfg.sem_ie = sem_ie;
    ClienteSefaz::com_transporte(cfg, f)
        .unwrap()
        .com_relogio(|| Utc.with_ymd_and_hms(2026, 10, 3, 12, 0, 0).unwrap())
        .com_dormir(|_| Box::pin(async {}))
}

#[tokio::test]
async fn nota_sem_ie_vai_a_svrs_e_e_autorizada() {
    let (xml, chave) = nfe_sem_ie(70);
    assert!(!xml.contains("<IE>"), "{xml}");
    let f = Gravador::novo(vec![(AUT, ok(AUT, &ret_envi_sinc(&prot_ok(&chave))))]);
    let c = cliente_de("SP", true, f.clone());
    let r = c.autorizar(&xml).await.unwrap();
    assert!(r.autorizada(), "{r:?}");
    assert_eq!(f.chamadas()[0].url, url_svrs(Servico::Autorizacao));
}

#[tokio::test]
async fn nota_sem_ie_num_cliente_comum_e_recusada_antes_da_rede() {
    let (xml, _) = nfe_sem_ie(71);
    let f = Gravador::novo(vec![]);
    let c = cliente_de("SP", false, f.clone());
    let e = c.autorizar(&xml).await.unwrap_err();
    assert_eq!(e.campo, "IE", "{e}");
    assert!(
        e.mensagem.contains("SVRS") && e.mensagem.contains("166"),
        "{e}"
    );
    assert!(f.chamadas().is_empty());
}

#[tokio::test]
async fn nota_com_ie_num_cliente_sem_ie_e_recusada_antes_da_rede() {
    let (xml, _) = nfe(72, 2);
    let f = Gravador::novo(vec![]);
    let c = cliente_de("SP", true, f.clone());
    let e = c.autorizar(&xml).await.unwrap_err();
    assert_eq!(e.campo, "IE", "{e}");
    assert!(f.chamadas().is_empty());
}

#[tokio::test]
async fn status_consulta_e_cancelamento_do_emitente_sem_ie_vao_a_svrs() {
    let (_, chave) = nfe_sem_ie(73);
    let f = Gravador::novo(vec![
        (STA, ok(STA, &ret_status("107", "Servico em Operacao", ""))),
        (
            CON,
            ok(
                CON,
                &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
            ),
        ),
        (
            EVT,
            ok(
                EVT,
                &ret_lote(
                    &chave,
                    "110111",
                    1,
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    NPROT_EVT,
                ),
            ),
        ),
    ]);
    let c = cliente_de("SP", true, f.clone());
    c.status().await.unwrap();
    c.consultar(&chave, None).await.unwrap();
    c.cancelar(&certificado(), &chave, NPROT, JUST)
        .await
        .unwrap();
    let urls: Vec<String> = f.chamadas().into_iter().map(|c| c.url).collect();
    assert_eq!(
        urls,
        vec![
            url_svrs(Servico::StatusServico),
            url_svrs(Servico::ConsultaProtocolo),
            url_svrs(Servico::RecepcaoEvento),
        ]
    );
    // o emitente sem IE nao tem SVC (C17-11 vale em toda autorizadora)
    assert_eq!(c.status_svc().await.unwrap_err().campo, "tpEmis");
}

/// NT 2026.007 v1.11, 1P10-40 (rejeicao 188): a carta de correcao e' evento de autoria do emitente e vai a SVRS
/// como o cancelamento; a da serie avulsa (890-919) e a do emitente com IE ficam na UF.
#[tokio::test]
async fn carta_de_correcao_do_emitente_sem_ie_vai_a_svrs_e_a_da_serie_avulsa_fica_na_uf() {
    let resposta = |chave: &str| {
        (
            EVT,
            ok(
                EVT,
                &ret_lote(
                    chave,
                    "110110",
                    1,
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    NPROT_EVT,
                ),
            ),
        )
    };
    let texto = "Corrigir o numero do pedido para 1234";
    let (_, chave) = nfe_sem_ie(75);
    let (_, avulsa) = nfe_de(&pedido_sem_ie(76, 890));
    let (_, com_ie) = nfe(77, 2);
    let f = Gravador::novo(vec![resposta(&chave), resposta(&avulsa)]);
    let c = cliente_de("SP", true, f.clone());
    let r = c.corrigir(&certificado(), &chave, texto, 1).await.unwrap();
    assert!(r.registrado(), "{r:?}");
    c.corrigir(&certificado(), &avulsa, texto, 1).await.unwrap();
    let f2 = Gravador::novo(vec![resposta(&com_ie)]);
    cliente_de("SP", false, f2.clone())
        .corrigir(&certificado(), &com_ie, texto, 1)
        .await
        .unwrap();
    let uf = tabela::url("SP", Homologacao, Servico::RecepcaoEvento).unwrap();
    let urls: Vec<String> = f.chamadas().into_iter().map(|c| c.url).collect();
    assert_eq!(urls, vec![url_svrs(Servico::RecepcaoEvento), uf.clone()]);
    assert_eq!(f2.chamadas()[0].url, uf);
}

#[tokio::test]
async fn serie_avulsa_890_a_919_fica_na_uf() {
    let (_, chave) = nfe_de(&pedido_sem_ie(74, 890));
    assert_eq!(&chave[22..25], "890");
    let f = Gravador::novo(vec![(
        CON,
        ok(
            CON,
            &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
        ),
    )]);
    let c = cliente_de("SP", true, f.clone());
    c.consultar(&chave, None).await.unwrap();
    assert_eq!(
        f.chamadas()[0].url,
        tabela::url("SP", Homologacao, Servico::ConsultaProtocolo).unwrap()
    );
}

#[tokio::test]
async fn inutilizacao_do_emitente_sem_ie_vai_a_svrs() {
    let f = Gravador::novo(vec![(
        INU,
        ok(
            INU,
            &ret_inut(
                "102",
                "Inutilizacao de numero homologado",
                1,
                10,
                25,
                "135260000000501",
            ),
        ),
    )]);
    let c = cliente_de("MG", true, f.clone());
    let faixa = PedidoInutilizar {
        cnpj: "11222333000181",
        serie: 1,
        inicio: 10,
        fim: 25,
        justificativa: "Numeracao pulada por falha no sistema",
        ano: None,
    };
    c.inutilizar(&certificado(), &faixa).await.unwrap();
    assert_eq!(f.chamadas()[0].url, url_svrs(Servico::Inutilizacao));
}

/// A empresa emitiu sem IE e depois tirou a inscricao: a nota antiga mora na SVRS, e a consulta que leva o XML dela vai la'.
#[tokio::test]
async fn a_consulta_da_nota_sem_ie_vai_a_svrs_mesmo_com_a_ie_na_configuracao() {
    let (xml, chave) = nfe_sem_ie(77);
    let f = Gravador::novo(vec![(
        CON,
        ok(
            CON,
            &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
        ),
    )]);
    let c = cliente_de("SP", false, f.clone());
    c.consultar(&chave, Some(&xml)).await.unwrap();
    assert_eq!(f.chamadas()[0].url, url_svrs(Servico::ConsultaProtocolo));
}

const CON_NADA: &str = "Rejeicao: NF-e nao consta na base de dados da SEFAZ";
const UF_ERRADA: &str = "Rejeicao: UF informada no campo cUF nao e atendida pelo Web Service";

fn url_rs(s: Servico) -> String {
    let u = tabela::url("RS", Homologacao, s).unwrap();
    assert!(u.contains("sefazrs.rs.gov.br"), "{u}");
    u
}

fn urls(f: &Gravador) -> Vec<String> {
    f.chamadas().into_iter().map(|c| c.url).collect()
}

/// O pedido sem IE de um emitente de Porto Alegre.
fn pedido_do_rs(numero: i64) -> Value {
    let mut p = pedido_sem_ie(numero, 1);
    p["emit"]["endereco"]["uf"] = json!("RS");
    p["emit"]["endereco"]["cod_municipio"] = json!("4314902");
    p["emit"]["endereco"]["municipio"] = json!("Porto Alegre");
    p
}

fn nfe_do_rs(numero: i64) -> (String, String) {
    let (xml, chave) = nfe_de(&pedido_do_rs(numero));
    assert!(chave.starts_with("43"), "{chave}");
    (xml, chave)
}

fn autorizada(chave: &str) -> Resp {
    ok(AUT, &ret_envi_sinc(&prot_ok(chave)))
}

fn rejeitada(cstat: &str) -> Resp {
    ok(AUT, &ret_envi(cstat, UF_ERRADA, ""))
}

/// Medido na homologacao em 30/12/2026: a SEFAZ-RS autoriza e cancela; a SVRS recusa a UF (410).
#[tokio::test]
async fn o_emitente_gaucho_sem_ie_usa_a_sefaz_rs() {
    let (xml, chave) = nfe_do_rs(80);
    let evento = ret_lote(&chave, "110111", 1, "135", "Evento registrado", NPROT_EVT);
    let f = Gravador::novo(vec![
        (STA, ok(STA, &ret_status("107", "Servico em Operacao", ""))),
        (AUT, autorizada(&chave)),
        (EVT, ok(EVT, &evento)),
    ]);
    let c = cliente_de("RS", true, f.clone());
    c.status().await.unwrap();
    assert!(c.autorizar(&xml).await.unwrap().autorizada());
    c.cancelar(&certificado(), &chave, NPROT, JUST)
        .await
        .unwrap();
    assert_eq!(
        urls(&f),
        [
            Servico::StatusServico,
            Servico::Autorizacao,
            Servico::RecepcaoEvento
        ]
        .map(url_rs)
    );
}

/// A regra C17-11 ainda diz SVRS: se a SEFAZ-RS a aplicar, a mesma nota vai uma vez a SVRS.
#[tokio::test]
async fn a_recusa_por_endereco_errado_leva_a_nota_do_rs_a_svrs() {
    for cstat in ["166", "410"] {
        let (xml, chave) = nfe_do_rs(81);
        let f = Gravador::novo(vec![(AUT, rejeitada(cstat)), (AUT, autorizada(&chave))]);
        let r = cliente_de("RS", true, f.clone())
            .autorizar(&xml)
            .await
            .unwrap();
        assert!(r.autorizada(), "{cstat}: {r:?}");
        assert_eq!(
            urls(&f),
            [url_rs(Servico::Autorizacao), url_svrs(Servico::Autorizacao)]
        );
    }
}

/// As duas recusam o endereco: vale a primeira recusa, e nao ha terceira tentativa.
#[tokio::test]
async fn as_duas_recusam_o_endereco_e_fica_a_primeira_recusa() {
    let (xml, _) = nfe_do_rs(82);
    let f = Gravador::novo(vec![(AUT, rejeitada("166")), (AUT, rejeitada("410"))]);
    let r = cliente_de("RS", true, f.clone())
        .autorizar(&xml)
        .await
        .unwrap();
    assert!(
        matches!(&r.desfecho, Desfecho::Rejeitada { cstat, .. } if cstat == "166"),
        "{r:?}"
    );
    assert_eq!(f.chamadas().len(), 2);
}

/// Outra recusa nao troca de endereco, e a falta de resposta tambem nao: a nota pode ter sido autorizada onde foi.
#[tokio::test]
async fn sem_resposta_ou_com_outra_recusa_a_nota_do_rs_nao_troca_de_endereco() {
    let (xml, chave) = nfe_do_rs(83);
    let f = Gravador::novo(vec![(AUT, rejeitada("225"))]);
    cliente_de("RS", true, f.clone())
        .autorizar(&xml)
        .await
        .unwrap();
    assert_eq!(urls(&f), [url_rs(Servico::Autorizacao)]);

    let nada = || (CON, ok(CON, &ret_sit(&chave, "217", CON_NADA, "")));
    let f = Gravador::novo(vec![(AUT, tempo()), nada(), nada()]);
    let r = cliente_de("RS", true, f.clone())
        .autorizar(&xml)
        .await
        .unwrap();
    assert_eq!(r.desfecho, Desfecho::NaoRecebida);
    assert_eq!(
        urls(&f),
        [
            url_rs(Servico::Autorizacao),
            url_rs(Servico::ConsultaProtocolo),
            url_svrs(Servico::ConsultaProtocolo)
        ]
    );
}

/// A nota que foi a SVRS e ficou sem resposta se procura na SVRS, e nao na SEFAZ-RS, que diria que ela nao chegou.
#[tokio::test]
async fn a_resposta_perdida_na_svrs_se_procura_na_svrs() {
    let (xml, chave) = nfe_do_rs(84);
    let achou = ok(
        CON,
        &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
    );
    let f = Gravador::novo(vec![(AUT, rejeitada("166")), (AUT, tempo()), (CON, achou)]);
    let r = cliente_de("RS", true, f.clone())
        .autorizar(&xml)
        .await
        .unwrap();
    assert!(r.autorizada() && r.recuperada, "{r:?}");
    assert_eq!(urls(&f)[2], url_svrs(Servico::ConsultaProtocolo));
}

/// "Nao chegou" so' quando nenhuma das duas tem a nota do RS.
#[tokio::test]
async fn a_nota_do_rs_que_a_sefaz_rs_nao_tem_se_procura_na_svrs() {
    let (_, chave) = nfe_do_rs(85);
    let nada = || (CON, ok(CON, &ret_sit(&chave, "217", CON_NADA, "")));
    let achou = ok(
        CON,
        &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
    );
    let recusa = ok(CON, &ret_sit(&chave, "410", UF_ERRADA, ""));
    for (segunda, quer) in [
        ((CON, achou), "autorizada"),
        ((CON, recusa), "nao chegou"),
        (nada(), "nao chegou"),
        ((CON, tempo()), "sem resposta"),
    ] {
        let f = Gravador::novo(vec![nada(), segunda]);
        let r = cliente_de("RS", true, f.clone())
            .consultar(&chave, None)
            .await
            .unwrap();
        let viu = match r.desfecho {
            Desfecho::Autorizada { .. } => "autorizada",
            Desfecho::NaoRecebida => "nao chegou",
            Desfecho::SemResposta => "sem resposta",
            _ => "outra",
        };
        assert_eq!(viu, quer);
        assert_eq!(
            urls(&f),
            [
                url_rs(Servico::ConsultaProtocolo),
                url_svrs(Servico::ConsultaProtocolo)
            ]
        );
    }
}

/// O evento que a SEFAZ-RS recusa por endereco errado (188), ou porque nao tem a nota (494), vai uma vez a SVRS.
#[tokio::test]
async fn o_evento_do_rs_recusado_pelo_endereco_vai_a_svrs() {
    let (_, chave) = nfe_do_rs(86);
    let volta = |cs: &str| {
        (
            EVT,
            ok(EVT, &ret_lote(&chave, "110111", 1, cs, "x", NPROT_EVT)),
        )
    };
    for cstat in ["188", "494"] {
        let f = Gravador::novo(vec![volta(cstat), volta("135")]);
        let c = cliente_de("RS", true, f.clone());
        let r = c
            .cancelar(&certificado(), &chave, NPROT, JUST)
            .await
            .unwrap();
        assert!(r.registrado(), "{cstat}: {r:?}");
        assert_eq!(
            urls(&f),
            [
                url_rs(Servico::RecepcaoEvento),
                url_svrs(Servico::RecepcaoEvento)
            ]
        );
    }
    let f = Gravador::novo(vec![volta("501")]);
    cliente_de("RS", true, f.clone())
        .cancelar(&certificado(), &chave, NPROT, JUST)
        .await
        .unwrap();
    assert_eq!(f.chamadas().len(), 1);
}

/// O cancelamento e a carta so' levam a chave: a nota lembrada pelo XML decide, nos dois sentidos.
#[tokio::test]
async fn o_evento_segue_a_ie_da_nota_lembrada() {
    let (sem, chave_sem) = nfe_sem_ie(87);
    let (com, chave_com) = nfe(88, 2);
    let uf = tabela::url("SP", Homologacao, Servico::RecepcaoEvento).unwrap();
    for (na_config, xml, chave, quer) in [
        (false, &sem, &chave_sem, url_svrs(Servico::RecepcaoEvento)),
        (true, &com, &chave_com, uf),
    ] {
        let volta = |tp: &str| (EVT, ok(EVT, &ret_lote(chave, tp, 1, "135", "x", NPROT_EVT)));
        let f = Gravador::novo(vec![volta("110111"), volta("110110")]);
        let c = cliente_de("SP", na_config, f.clone());
        c.lembrar_a_nota(chave, xml);
        c.cancelar(&certificado(), chave, NPROT, JUST)
            .await
            .unwrap();
        c.corrigir(&certificado(), chave, "Corrigir o numero do pedido", 1)
            .await
            .unwrap();
        assert_eq!(urls(&f), [quer.clone(), quer]);
    }
}

/// O endereco oficial trocado e' o do autorizador do emitente: o comprovante de entrega segue no Ambiente Nacional. O servidor de
/// teste recebe tudo, para nada do teste sair para o governo.
#[tokio::test]
async fn a_troca_do_endereco_de_eventos_nao_desvia_o_ambiente_nacional() {
    let an = tabela::url_do_autorizador("AN", Homologacao, Servico::RecepcaoEvento).unwrap();
    let oficial = url_rs(Servico::RecepcaoEvento);
    let teste = "http://127.0.0.1:4050/eventos".to_string();
    for (troca, quer) in [(oficial.clone(), an), (teste.clone(), teste)] {
        let (_, chave) = nfe(89, 2);
        let mut cfg = Config::novo("SP", Homologacao);
        cfg.urls.insert(Servico::RecepcaoEvento, troca.clone());
        let volta = |tp: &str| {
            (
                EVT,
                ok(EVT, &ret_lote(&chave, tp, 1, "135", "x", NPROT_EVT)),
            )
        };
        let f = Gravador::novo(vec![volta("210210"), volta("110111")]);
        let c = ClienteSefaz::com_transporte(cfg, f.clone())
            .unwrap()
            .com_relogio(|| Utc.with_ymd_and_hms(2026, 10, 3, 12, 0, 0).unwrap());
        let ciencia = Manifestacao {
            documento: "11222333000181",
            chave: &chave,
            tipo: TipoManifestacao::Ciencia,
            justificativa: None,
            situacao_nfe: None,
            anterior: None,
            uf_autor: "SP",
            ambiente: Homologacao,
            quando: Utc
                .with_ymd_and_hms(2026, 10, 3, 12, 0, 0)
                .unwrap()
                .fixed_offset(),
        };
        c.manifestar(&certificado(), &ciencia).await.unwrap();
        c.cancelar(&certificado(), &chave, NPROT, JUST)
            .await
            .unwrap();
        assert_eq!(urls(&f)[0], quer);
        assert_eq!(urls(&f)[1], troca);
    }
}

/// Medido em 30/12/2026: a SVRS nao diz o status para o emitente de outra UF, e isso nao e' servico parado.
#[tokio::test]
async fn o_status_410_da_svrs_diz_que_a_nota_se_envia() {
    let f = Gravador::novo(vec![(STA, ok(STA, &ret_status("410", UF_ERRADA, "")))]);
    let s = cliente_de("SP", true, f).status().await.unwrap();
    assert_eq!(s.situacao, SituacaoServico::NaoInformado);
    assert!(s.pode_enviar() && !s.em_operacao());
    assert!(s.frase.contains("nao impede o envio"), "{}", s.frase);
}

/// A SEFAZ-RS que diz, na consulta, que a nota nao e' dela tambem manda procurar na SVRS.
#[tokio::test]
async fn a_consulta_do_rs_recusada_pelo_endereco_segue_na_svrs() {
    let (_, chave) = nfe_do_rs(90);
    for cstat in ["166", "410"] {
        let recusa = ok(CON, &ret_sit(&chave, cstat, UF_ERRADA, ""));
        let achou = ok(
            CON,
            &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
        );
        let f = Gravador::novo(vec![(CON, recusa), (CON, achou)]);
        let c = cliente_de("RS", true, f.clone());
        assert!(c.consultar(&chave, None).await.unwrap().autorizada());
    }
}

/// O evento sem resposta de uma nota do RS que mora na SVRS: a SEFAZ-RS nao a tem (217), e isso nao diz que o evento nao entrou.
#[tokio::test]
async fn o_evento_sem_resposta_do_rs_se_procura_tambem_na_svrs() {
    let (_, chave) = nfe_do_rs(91);
    let nada = ok(CON, &ret_sit(&chave, "217", CON_NADA, ""));
    let miolo = format!(
        "{}{}",
        prot_ok(&chave),
        proc_na_consulta(&chave, "110111", 1, "135", NPROT_EVT)
    );
    let achou = ok(
        CON,
        &ret_sit(&chave, "101", "Cancelamento de NF-e homologado", &miolo),
    );
    let f = Gravador::novo(vec![(EVT, tempo()), (CON, nada), (CON, achou)]);
    let r = cliente_de("RS", true, f.clone())
        .cancelar(&certificado(), &chave, NPROT, JUST)
        .await
        .unwrap();
    assert!(r.registrado() && r.recuperado, "{r:?}");
}

/// Com o endereco oficial da SVRS na configuracao, a nota de outra UF se consulta na UF dela.
#[tokio::test]
async fn o_endereco_oficial_trocado_nao_leva_a_nota_do_fornecedor() {
    let (_, chave) = nfe(92, 2);
    let mut cfg = Config::novo("MG", Homologacao);
    cfg.sem_ie = true;
    cfg.urls.insert(
        Servico::ConsultaProtocolo,
        url_svrs(Servico::ConsultaProtocolo),
    );
    let f = Gravador::novo(vec![(
        CON,
        ok(
            CON,
            &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave)),
        ),
    )]);
    let c = ClienteSefaz::com_transporte(cfg, f.clone()).unwrap();
    c.lembrar_a_ie(&chave, false);
    c.consultar(&chave, None).await.unwrap();
    assert_eq!(
        urls(&f),
        [tabela::url("SP", Homologacao, Servico::ConsultaProtocolo).unwrap()]
    );
}

/// O numero ja usado (539) por uma nota que mora na SVRS: a situacao dela se busca nos dois enderecos.
#[tokio::test]
async fn o_numero_ja_usado_no_rs_acha_a_outra_nota_na_svrs() {
    let (xml, chave) = nfe_do_rs(93);
    let mut p = pedido_do_rs(93);
    p["codigo"] = json!(11223344);
    let (_, outra) = nfe_de(&p);
    assert_ne!(chave, outra);
    let motivo = format!("Rejeicao: Duplicidade de NF-e [chNFe: {outra}]");
    let f = Gravador::novo(vec![
        (
            AUT,
            ok(AUT, &ret_envi_sinc(&prot(&chave, "539", &motivo, ""))),
        ),
        (CON, ok(CON, &ret_sit(&outra, "217", CON_NADA, ""))),
        (
            CON,
            ok(
                CON,
                &ret_sit(&outra, "100", "Autorizado o uso da NF-e", &prot_ok(&outra)),
            ),
        ),
    ]);
    let r = cliente_de("RS", true, f).autorizar(&xml).await.unwrap();
    assert!(
        matches!(&r.desfecho, Desfecho::NumeroJaUsado { situacao_existente: Some(s), .. } if s == "100"),
        "{r:?}"
    );
}

/// A SEFAZ-RS diz que a consulta nao e' dela e a SVRS diz que a nota nao consta: a nota nao chegou, e se reenvia.
#[tokio::test]
async fn a_nota_do_rs_que_so_a_svrs_diz_nao_constar_nao_chegou() {
    let (_, chave) = nfe_do_rs(94);
    let f = Gravador::novo(vec![
        (CON, ok(CON, &ret_sit(&chave, "410", UF_ERRADA, ""))),
        (CON, ok(CON, &ret_sit(&chave, "217", CON_NADA, ""))),
    ]);
    let r = cliente_de("RS", true, f)
        .consultar(&chave, None)
        .await
        .unwrap();
    assert_eq!(r.desfecho, Desfecho::NaoRecebida);
}

/// A inutilizacao segue a mesma regra do envio.
#[tokio::test]
async fn a_inutilizacao_do_rs_recusada_pelo_endereco_vai_a_svrs() {
    let volta = |cs: &str| {
        (
            INU,
            ok(INU, &ret_inut(cs, "x", 1, 10, 25, "143260000000501")),
        )
    };
    let faixa = PedidoInutilizar {
        cnpj: "11222333000181",
        serie: 1,
        inicio: 10,
        fim: 25,
        justificativa: "Numeracao pulada por falha no sistema",
        ano: None,
    };
    for (respostas, quer) in [
        (vec![volta("102")], vec![url_rs(Servico::Inutilizacao)]),
        (vec![volta("241")], vec![url_rs(Servico::Inutilizacao)]),
        (
            vec![volta("410"), volta("102")],
            vec![
                url_rs(Servico::Inutilizacao),
                url_svrs(Servico::Inutilizacao),
            ],
        ),
    ] {
        let f = Gravador::novo(respostas);
        let c = cliente_de("RS", true, f.clone());
        c.inutilizar(&certificado(), &faixa).await.unwrap();
        assert_eq!(urls(&f), quer);
    }
}

/// O recibo que a SVRS deu a nota do RS se consulta nela quando a SEFAZ-RS nao o conhece.
#[tokio::test]
async fn o_recibo_da_svrs_se_consulta_na_svrs() {
    const RECIBO: &str = "431000000000001";
    let (xml, chave) = nfe_do_rs(95);
    let nada = || (CON, ok(CON, &ret_sit(&chave, "217", CON_NADA, "")));
    let recibo = |cs: &str, miolo: &str| (RET, ok(RET, &ret_reci(RECIBO, cs, "x", miolo)));
    let f = Gravador::novo(vec![
        recibo("106", ""),
        nada(),
        nada(),
        recibo("104", &prot_ok(&chave)),
    ]);
    let c = cliente_de("RS", true, f.clone());
    assert!(c.retorno(RECIBO, &xml).await.unwrap().autorizada());
    assert_eq!(urls(&f)[0], url_rs(Servico::RetAutorizacao));
    assert_eq!(urls(&f)[3], url_svrs(Servico::RetAutorizacao));
}

/// O resumo da nota recebida tambem diz se o emitente tem IE; o XML que nao se le nao muda nada.
#[tokio::test]
async fn o_resumo_da_recebida_diz_se_o_emitente_tem_ie() {
    let (_, chave) = nfe(96, 2);
    let resumo = |ie: &str| {
        format!("<resNFe xmlns=\"{NS}\"><chNFe>{chave}</chNFe><xNome>F</xNome>{ie}</resNFe>")
    };
    for (na_config, xml, leu, quer) in [
        (false, resumo(""), true, "svrs.rs.gov.br"),
        (
            true,
            resumo("<IE>000180374400</IE>"),
            true,
            "fazenda.sp.gov.br",
        ),
        (true, "<x/>".to_string(), false, "svrs.rs.gov.br"),
    ] {
        let achou = ret_sit(&chave, "100", "Autorizado o uso da NF-e", &prot_ok(&chave));
        let f = Gravador::novo(vec![(CON, ok(CON, &achou))]);
        let c = cliente_de("SP", na_config, f.clone());
        assert_eq!(c.lembrar_a_nota(&chave, &xml), leu);
        c.consultar(&chave, None).await.unwrap();
        assert!(urls(&f)[0].contains(quer), "{xml}: {:?}", urls(&f));
    }
}
