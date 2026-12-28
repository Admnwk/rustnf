// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Emitente sem inscricao estadual (contribuinte exclusivo do IBS/CBS, NT 2026.007 v1.11): a NF-e 55 dele so' a SVRS
//! autoriza (C17-11, rejeicao 166) e os eventos dele vao a SVRS (1P10-40, rejeicao 188), salvo a serie 890-919. Status,
//! consulta e inutilizacao, que a NT nao cita, vao a SVRS, onde a nota esta.

mod nfe_sefaz_comum;

use chrono::{TimeZone, Utc};
use nfe_sefaz_comum::eventos::*;
use nfe_sefaz_comum::*;
use rustnf::nfe::sefaz::{tabela, ClienteSefaz, Config, PedidoInutilizar, Servico};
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
