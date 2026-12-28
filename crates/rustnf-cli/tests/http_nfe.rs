// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas `/nfe/` em memoria, sobre o transporte de teste da SEFAZ e uma pasta temporaria: um teste por rota e desfecho,
//! os 404 sem `--permitir-emissao`, os 401 sem o Bearer, o campo desconhecido recusado sem envio, duas emissoes
//! paralelas com numeros diferentes e a NF-e sem `[nfe]`. Nenhum teste chama a SEFAZ.

mod comum;

use axum::http::StatusCode;
use comum::nfe_respostas::*;
use comum::*;
use serde_json::{json, Value};

const OK: &str = "Autorizado o uso da NF-e";
const REGISTRADO: &str = "Evento registrado e vinculado a NF-e";

fn get(rota: &str, token: bool) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    let cab: Vec<(&str, &str)> = if token {
        vec![("authorization", auth.as_str())]
    } else {
        vec![]
    };
    requisicao("GET", rota, &cab, vec![])
}

fn post_vazio(rota: &str) -> axum::http::Request<axum::body::Body> {
    let auth = format!("Bearer {TOKEN}");
    requisicao("POST", rota, &[("authorization", auth.as_str())], vec![])
}

async fn emitir_uma(app: &axum::Router) -> Value {
    let (st, _, corpo) = enviar(app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    v
}

#[tokio::test]
async fn health_diz_se_a_nfe_esta_pronta() {
    let p = Pasta::nova();
    let (st, _, corpo) = enviar(&app_nfe_leitura(&p), get("/health", false)).await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&corpo);
    assert_eq!(
        (v["status"].as_str(), v["emissao"].as_bool()),
        (Some("ok"), Some(false))
    );
    assert_eq!(v["nfe"], false);
    let (app, _, _) = app_nfe(&p, vec![]);
    let (_, _, corpo) = enviar(&app, get("/health", false)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(
        (v["emissao"].as_bool(), v["nfe"].as_bool()),
        (Some(true), Some(true))
    );
    let (_, _, corpo) = enviar(&app_nfe_sem_configuracao(), get("/health", false)).await;
    assert_eq!(json_do_corpo(&corpo)["nfe"], false);
}

#[tokio::test]
async fn conferir_diz_ok_ou_recusa_com_o_campo() {
    let p = Pasta::nova();
    let app = app_nfe_leitura(&p);
    let (st, _, corpo) = enviar(&app, post_json("/nfe/conferir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["ok"].as_bool(), v["numero"].as_u64()),
        (Some(true), Some(1))
    );
    assert_eq!(v["chave"].as_str().unwrap().len(), 44);
    assert!(v["avisos"].is_array());

    let mut ruim = pedido_nfe();
    ruim["itens"][0]["ncm"] = json!("1");
    let (st, _, corpo) = enviar(&app, post_json("/nfe/conferir", &ruim)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["ok"], false);
    assert_eq!(v["erro"]["codigo"], "recusa");
    assert!(
        v["erro"]["mensagem"].as_str().unwrap().contains("NCM"),
        "{v}"
    );
}

#[tokio::test]
async fn campo_desconhecido_recusa_por_padrao_e_o_estrito_falso_o_ignora() {
    let p = Pasta::nova();
    let app = app_nfe_leitura(&p);
    let mut errado = pedido_nfe();
    errado["natop"] = json!("VENDA");
    let (st, _, corpo) = enviar(&app, post_json("/nfe/conferir", &errado)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"]["campo"], "natop");
    let (st, _, corpo) = enviar(&app, post_json("/nfe/conferir?estrito=false", &errado)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["campos_desconhecidos"], json!(["natop"]));
    let (st, _, _) = enviar(&app, post_json("/nfe/conferir?estrito=talvez", &errado)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn montar_devolve_o_xml_sem_assinatura() {
    let p = Pasta::nova();
    let (st, _, corpo) = enviar(
        &app_nfe_leitura(&p),
        post_json("/nfe/montar", &pedido_nfe()),
    )
    .await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    let xml = v["xml"].as_str().unwrap();
    assert!(xml.contains("<NFe") && !xml.contains("<Signature"), "{xml}");
    assert_eq!(v["assinada"], false);
    assert_eq!(v["chave"].as_str().unwrap().len(), 44);
    // montar nao gasta numero nem grava nota
    let notas = rustnf_app::notas::nfe::NotasNfe::abrir(p.caminho("notas")).unwrap();
    assert!(notas.listar().unwrap().is_empty());
}

#[tokio::test]
async fn emitir_autorizada_guarda_a_nota_e_o_danfe_sai_do_xml_guardado() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK, NPROT))]);
    let v = emitir_uma(&app).await;
    assert_eq!(
        (v["status"].as_str(), v["situacao"].as_str()),
        (Some("autorizada"), Some("autorizada"))
    );
    assert_eq!(v["protocolo"], NPROT);
    assert_eq!(gravador.restantes(), 0);
    let lista = notas.listar().unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].chave, v["chave"].as_str().unwrap());

    let xml = notas.ler_xml(&lista[0].chave).unwrap();
    let req = requisicao("POST", "/nfe/danfe?canhoto=false", &[], xml.into_bytes());
    let (st, cab, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cab["content-type"], "application/pdf");
    assert!(corpo.starts_with(b"%PDF"), "nao e' um PDF");
    assert!(!cab.contains_key("x-rustnf-aviso"));
    // o DANFE com os precos sem os tributos que o vNFTot soma
    let casos: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../rustnf/tests/casos/danfe.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let sem_tributos = casos["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == "rtc_valores_comerciais")
        .unwrap()["xml"]
        .as_str()
        .unwrap()
        .replacen("<indTot>1</indTot>", "<indTot>0</indTot>", 1);
    let req = requisicao("POST", "/nfe/danfe", &[], sem_tributos.into_bytes());
    let (st, cab, corpo) = enviar(&app, req).await;
    assert_eq!(st, StatusCode::OK);
    assert!(corpo.starts_with(b"%PDF"), "nao e' um PDF");
    let aviso = cab["x-rustnf-aviso"].to_str().unwrap();
    assert!(aviso.contains("NT 2026.010"), "{aviso}");
}

#[tokio::test]
async fn danfe_de_xml_que_nao_e_nfe_e_400() {
    let p = Pasta::nova();
    let req = requisicao("POST", "/nfe/danfe", &[], b"<a/>".to_vec());
    let (st, _, corpo) = enviar(&app_nfe_leitura(&p), req).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "entrada_invalida");
}

#[tokio::test]
async fn emitir_rejeitada_e_422_com_o_cstat_e_o_numero_continua_livre() {
    let p = Pasta::nova();
    let (app, _, notas) = app_nfe(
        &p,
        vec![(
            "NFeAutorizacao4",
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        )],
    );
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["status"], "rejeitada");
    assert_eq!(v["cstat"], "225");
    assert_eq!(v["erro"]["codigo"], "recusa");
    let msg = v["erro"]["mensagem"].as_str().unwrap();
    assert!(
        msg.contains("225") && msg.contains("continua livre"),
        "{msg}"
    );
    assert!(notas.listar().unwrap().is_empty());
}

#[tokio::test]
async fn emitir_sem_resposta_e_502_a_nota_fica_pendente_e_o_retomar_a_fecha() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", perdida()),
            ("NFeConsultaProtocolo4", perdida()),
        ],
    );
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{v}");
    assert_eq!(v["situacao"], "pendente");
    assert_eq!(v["erro"]["codigo"], "sefin");
    let chave = v["chave"].as_str().unwrap().to_string();

    // a lista dos pendentes tem a chave, sem rede
    let (st, _, corpo) = enviar(&app, get("/nfe/pendentes", true)).await;
    let lista = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{lista}");
    assert_eq!(lista["notas"][0]["chave"], chave.as_str());

    // a SEFAZ responde: a MESMA chave fica autorizada, uma nota so'
    gravador.empilhar("NFeConsultaProtocolo4", consulta("100", OK, NPROT));
    // a retomada so' consulta nota com mais de 1 segundo
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let (st, _, corpo) = enviar(&app, post_vazio("/nfe/pendentes/retomar")).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["notas"][0]["chave"], chave.as_str());
    assert_eq!(v["notas"][0]["situacao"], "autorizada");
    assert_eq!(notas.listar().unwrap().len(), 1);
}

#[tokio::test]
async fn consultar_atualiza_a_pasta_e_chave_ruim_e_422() {
    let p = Pasta::nova();
    let (app, _, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", perdida()),
            ("NFeConsultaProtocolo4", perdida()),
            ("NFeConsultaProtocolo4", consulta("100", OK, NPROT)),
        ],
    );
    let (_, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let chave = json_do_corpo(&corpo)["chave"].as_str().unwrap().to_string();
    let (st, _, corpo) = enviar(&app, get(&format!("/nfe/{chave}"), true)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["status"].as_str(), v["cstat"].as_str()),
        (Some("autorizada"), Some("100"))
    );
    assert_eq!(
        notas.registro(&chave).unwrap().situacao.texto(),
        "autorizada"
    );

    let (st, _, corpo) = enviar(&app, get("/nfe/123", true)).await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
}

#[tokio::test]
async fn cancelar_corrigir_e_inutilizar_registram_e_guardam() {
    let p = Pasta::nova();
    let evt = |n: &'static str| ("NFeRecepcaoEvento4", evento("135", REGISTRADO, n));
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", envio("100", OK, NPROT)),
            evt("135260000000050"),
            evt("135260000000051"),
            ("NFeInutilizacao4", inutilizacao("135260000000300")),
        ],
    );
    let chave = emitir_uma(&app).await["chave"]
        .as_str()
        .unwrap()
        .to_string();

    let corpo = json!({"chave": chave, "texto": "Corrigir o complemento do endereco"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/corrigir", &corpo)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["status"].as_str(),
            v["tipo"].as_str(),
            v["sequencia"].as_u64()
        ),
        (Some("registrado"), Some("110110"), Some(1))
    );

    let corpo = json!({"chave": chave, "justificativa": "Cancelamento por erro de digitacao"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/cancelar", &corpo)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["situacao"], "cancelada");
    assert_eq!(
        notas.registro(&chave).unwrap().situacao.texto(),
        "cancelada"
    );

    let corpo =
        json!({"inicio": 2, "fim": 3, "justificativa": "Numeros pulados por falha do sistema"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/inutilizar", &corpo)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(notas.inutilizacoes().unwrap().len(), 1);
    assert_eq!(gravador.restantes(), 0);
}

#[tokio::test]
async fn justificativa_curta_e_422_sem_rede_e_campo_desconhecido_e_400() {
    let p = Pasta::nova();
    let (app, gravador, _) = app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK, NPROT))]);
    let chave = emitir_uma(&app).await["chave"]
        .as_str()
        .unwrap()
        .to_string();
    let corpo = json!({"chave": chave, "justificativa": "curta"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/cancelar", &corpo)).await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&resp)
    );
    let corpo =
        json!({"chave": chave, "justificativa": "Cancelamento por erro de digitacao", "extra": 1});
    let (st, _, _) = enviar(&app, post_json_token("/nfe/cancelar", &corpo)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(gravador.restantes(), 0, "nada foi enviado");
}

#[tokio::test]
async fn status_e_epec() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeStatusServico4", status("107", "Servico em Operacao")),
            (
                "NFeStatusServico4",
                status("108", "Servico Paralisado Momentaneamente"),
            ),
            (
                "NFeRecepcaoEvento4",
                evento("136", REGISTRADO, "135260000000070"),
            ),
        ],
    );
    let (st, _, corpo) = enviar(&app, get("/nfe/status", true)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["status"].as_str(), v["uf"].as_str(), v["svc"].as_bool()),
        (Some("em_operacao"), Some("SP"), Some(false))
    );
    let (st, _, corpo) = enviar(&app, get("/nfe/status", true)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{v}");
    assert_eq!(v["status"], "paralisado");
    let (st, _, _) = enviar(&app, get("/nfe/status?svc=sim", true)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let mut epec = pedido_nfe();
    epec["x_just"] = json!("Sem acesso a SEFAZ por queda do link de internet");
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/epec", &epec)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["situacao"], "epec");
    assert_eq!(notas.listar().unwrap().len(), 1);
    assert_eq!(gravador.restantes(), 0);
}

#[tokio::test]
async fn epec_com_substitui_liga_a_nota_sem_resposta_e_a_retomada_so_a_consulta() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", perdida()),
            ("NFeConsultaProtocolo4", perdida()),
        ],
    );
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{v}");
    let pendente = v["chave"].as_str().unwrap().to_string();

    let mut epec = pedido_nfe();
    epec["x_just"] = json!("Sem acesso a SEFAZ por queda do link de internet");
    // chave que nao serve: 422 com o campo, antes de qualquer envio
    epec["substitui"] = json!("123");
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/epec", &epec)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"]["campo"], "substitui");
    assert_eq!(gravador.restantes(), 0, "nada foi enviado");
    // o campo so' existe no EPEC: na emissao normal o leiaute o recusa
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &epec)).await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        json_do_corpo(&corpo)
    );

    // a substituicao vale: o EPEC sai com o numero 2, ligado a nota sem resposta
    gravador.empilhar(
        "NFeRecepcaoEvento4",
        evento("136", REGISTRADO, "135260000000070"),
    );
    epec["substitui"] = json!(pendente);
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/epec", &epec)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["situacao"].as_str(), v["substitui"].as_str()),
        (Some("epec"), Some(pendente.as_str()))
    );
    let chave_epec = v["chave"].as_str().unwrap().to_string();

    let (_, _, corpo) = enviar(&app, get("/nfe/pendentes", true)).await;
    let lista = json_do_corpo(&corpo);
    let da_pendente = lista["notas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["chave"] == pendente.as_str())
        .unwrap();
    assert_eq!(
        (
            da_pendente["substituida_por"].as_str(),
            da_pendente["a_fazer"].as_str()
        ),
        (Some(chave_epec.as_str()), Some("consultar"))
    );

    // a SEFAZ nao tem a nota sem resposta: a retomada so' a consulta (nenhum reenvio). Em SP nao se inutiliza mais: ela
    // espera a segunda consulta, e isso nao e' falha do pedido
    gravador.empilhar(
        "NFeConsultaProtocolo4",
        consulta(
            "217",
            "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
            "",
        ),
    );
    gravador.empilhar("NFeAutorizacao4", envio("100", OK, NPROT));
    // a retomada so' consulta nota com mais de 1 segundo
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let (st, _, corpo) = enviar(&app, post_vazio("/nfe/pendentes/retomar")).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::OK, "{v}");
    let da_pendente = v["notas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["chave"] == pendente.as_str())
        .unwrap();
    assert_eq!(
        (
            da_pendente["acao"].as_str(),
            da_pendente["a_fazer"].as_str(),
            da_pendente["substituida_por"].as_str()
        ),
        (
            Some("consultou"),
            Some("consultar"),
            Some(chave_epec.as_str())
        )
    );
    assert!(
        da_pendente["aviso"]
            .as_str()
            .unwrap()
            .contains("daqui a 1 hora"),
        "{da_pendente}"
    );
    assert_eq!(gravador.restantes(), 0, "so' a consulta e o envio do EPEC");
    // o 217 so' marca o inicio da hora de espera: anotado no `cstat`, ele liberaria uma inutilizacao que SP nao recebe
    let r = notas.registro(&pendente).unwrap();
    assert!(r.nao_consta_desde.is_some());
    assert!(!r.inutilizavel_por_substituicao());
}

fn imagem() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(b"assinatura do recebedor")
}

#[tokio::test]
async fn entrega_comprova_cancela_e_registra_insucesso_pela_pasta() {
    let p = Pasta::nova();
    let evt = |n: &'static str| ("NFeRecepcaoEvento4", evento("135", REGISTRADO, n));
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", envio("100", OK, NPROT)),
            evt("135260000000060"),
            evt("135260000000061"),
            evt("135260000000062"),
        ],
    );
    let chave = emitir_uma(&app).await["chave"]
        .as_str()
        .unwrap()
        .to_string();
    let comprovar = json!({
        "chave": chave, "imagem_base64": imagem(), "documento": "123456789",
        "nome": "Maria da Conceicao", "latitude": -23.55052, "longitude": -46.633308,
        "entregue_em": "2026-10-03T08:30:00-03:00"
    });
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/entrega/comprovar", &comprovar)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["status"].as_str(),
            v["tipo"].as_str(),
            v["sequencia"].as_u64()
        ),
        (Some("registrado"), Some("110130"), Some(1))
    );
    assert!(!v.to_string().contains(&imagem()), "a imagem voltou: {v}");

    // sem rede: o segundo comprovante, a NF-e com a entrega valendo (826), a imagem ruim, um ponto pela metade e o
    // insucesso "outro" sem justificativa
    let restantes = gravador.restantes();
    let mut errados = vec![
        ("/nfe/entrega/comprovar", comprovar.clone()),
        (
            "/nfe/cancelar",
            json!({"chave": chave, "justificativa": "Cancelamento por erro de digitacao"}),
        ),
        (
            "/nfe/entrega/insucesso",
            json!({"chave": chave, "imagem_base64": imagem(), "motivo": "outro", "tentativa_em": "2026-10-03T08:30:00-03:00"}),
        ),
    ];
    let mut ruim = comprovar.clone();
    ruim["imagem_base64"] = json!("nao e base64!");
    errados.push(("/nfe/entrega/comprovar", ruim));
    let mut vazia = comprovar.clone();
    vazia["imagem_base64"] = json!("");
    errados.push(("/nfe/entrega/comprovar", vazia));
    let mut metade = comprovar.clone();
    metade.as_object_mut().unwrap().remove("longitude");
    errados.push(("/nfe/entrega/comprovar", metade));
    let mut data = comprovar.clone();
    data["entregue_em"] = json!("03/10/2026");
    errados.push(("/nfe/entrega/comprovar", data));
    for (rota, corpo) in errados {
        let (st, _, resp) = enviar(&app, post_json_token(rota, &corpo)).await;
        assert!(
            st.is_client_error(),
            "{rota} {st}: {}",
            String::from_utf8_lossy(&resp)
        );
    }
    assert_eq!(gravador.restantes(), restantes, "algum erro foi a SEFAZ");

    let corpo = json!({"chave": chave, "tipo": "comprovante"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/entrega/cancelar", &corpo)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["tipo"], "110131");

    let corpo = json!({"chave": chave, "imagem_base64": imagem(), "motivo": "recusa", "tentativa": 2, "tentativa_em": "2026-10-03T08:30:00-03:00"});
    let (st, _, resp) = enviar(&app, post_json_token("/nfe/entrega/insucesso", &corpo)).await;
    let v = json_do_corpo(&resp);
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["tipo"], "110192");
    let r = notas.registro(&chave).unwrap();
    let tipos: Vec<_> = r.eventos.iter().map(|e| e.tipo.as_str()).collect();
    for t in ["110130", "110131", "110192"] {
        assert!(tipos.contains(&t), "{t} fora da pasta: {tipos:?}");
    }
    assert_eq!(gravador.restantes(), 0);
}

#[tokio::test]
async fn sem_permitir_emissao_as_rotas_de_efeito_fiscal_nem_existem() {
    let p = Pasta::nova();
    let app = app_nfe_leitura(&p);
    for (metodo, rota) in [
        ("POST", "/nfe/emitir"),
        ("POST", "/nfe/epec"),
        ("POST", "/nfe/cancelar"),
        ("POST", "/nfe/corrigir"),
        ("POST", "/nfe/entrega/comprovar"),
        ("POST", "/nfe/entrega/insucesso"),
        ("POST", "/nfe/entrega/cancelar"),
        ("POST", "/nfe/inutilizar"),
        ("GET", "/nfe/status"),
        ("GET", "/nfe/pendentes"),
        ("POST", "/nfe/pendentes/retomar"),
        ("GET", "/nfe/35260111222333000181550010000000011234567890"),
    ] {
        let auth = format!("Bearer {TOKEN}");
        let req = requisicao(metodo, rota, &[("authorization", auth.as_str())], vec![]);
        let (st, _, corpo) = enviar(&app, req).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{metodo} {rota}");
        assert_eq!(json_do_corpo(&corpo)["erro"]["codigo"], "nao_encontrada");
    }
}

#[tokio::test]
async fn sem_o_bearer_ou_com_bearer_errado_e_401_e_nada_e_enviado() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK, NPROT))]);
    for (metodo, rota) in [
        ("POST", "/nfe/emitir"),
        ("POST", "/nfe/epec"),
        ("POST", "/nfe/cancelar"),
        ("POST", "/nfe/corrigir"),
        ("POST", "/nfe/entrega/comprovar"),
        ("POST", "/nfe/entrega/insucesso"),
        ("POST", "/nfe/entrega/cancelar"),
        ("POST", "/nfe/inutilizar"),
        ("GET", "/nfe/status"),
        ("GET", "/nfe/pendentes"),
        ("POST", "/nfe/pendentes/retomar"),
        ("GET", "/nfe/35260111222333000181550010000000011234567890"),
    ] {
        for cab in [vec![], vec![("authorization", "Bearer errado")]] {
            let corpo = pedido_nfe().to_string().into_bytes();
            let (st, h, _) = enviar(&app, requisicao(metodo, rota, &cab, corpo)).await;
            assert_eq!(st, StatusCode::UNAUTHORIZED, "{metodo} {rota}");
            assert_eq!(h["www-authenticate"], "Bearer");
        }
    }
    assert_eq!(gravador.restantes(), 1, "nada foi enviado");
    assert!(notas.listar().unwrap().is_empty());
}

#[tokio::test]
async fn emitir_com_campo_desconhecido_recusa_antes_de_qualquer_envio() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(&p, vec![("NFeAutorizacao4", envio("100", OK, NPROT))]);
    let mut errado = pedido_nfe();
    errado["natop"] = json!("VENDA");
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &errado)).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"]["campo"], "natop");
    assert_eq!(gravador.restantes(), 1, "nada foi enviado");
    assert!(notas.listar().unwrap().is_empty());
    assert_eq!(
        notas
            .proximo_numero(rustnf::nfe::vigencias::Ambiente::Homologacao, "1")
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn duas_emissoes_ao_mesmo_tempo_na_mesma_serie_nao_gastam_o_mesmo_numero() {
    let p = Pasta::nova();
    let (app, gravador, notas) = app_nfe(
        &p,
        vec![
            ("NFeAutorizacao4", envio("100", OK, NPROT)),
            ("NFeAutorizacao4", envio("100", OK, "135260000000002")),
        ],
    );
    let (a, b) = tokio::join!(
        enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())),
        enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())),
    );
    for (st, _, corpo) in [&a, &b] {
        assert_eq!(*st, StatusCode::OK, "{}", String::from_utf8_lossy(corpo));
    }
    let (va, vb) = (json_do_corpo(&a.2), json_do_corpo(&b.2));
    let mut numeros = [
        va["numero"].as_u64().unwrap(),
        vb["numero"].as_u64().unwrap(),
    ];
    numeros.sort_unstable();
    assert_eq!(numeros, [1, 2]);
    assert_ne!(va["chave"], vb["chave"]);
    assert_eq!(notas.listar().unwrap().len(), 2);
    assert_eq!(gravador.restantes(), 0);
}

#[tokio::test]
async fn nfe_sem_configuracao_diz_o_que_configurar_e_a_leitura_segue_no_ar() {
    let app = app_nfe_sem_configuracao();
    let (st, _, corpo) = enviar(&app, post_json_token("/nfe/emitir", &pedido_nfe())).await;
    let v = json_do_corpo(&corpo);
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(v["erro"]["codigo"], "uso");
    let msg = v["erro"]["mensagem"].as_str().unwrap();
    assert!(msg.contains("[nfe]") && msg.contains("[notas]"), "{msg}");
    let (st, _, corpo) = enviar(&app, get("/nfe/status", true)).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    let (st, _, corpo) = enviar(&app, get("/nfe/pendentes", true)).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    // a leitura (sem rede) nao cai: diz em palavras o que falta
    let (st, _, corpo) = enviar(&app, post_json("/nfe/conferir", &pedido_nfe())).await;
    assert_ne!(
        st,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        String::from_utf8_lossy(&corpo)
    );
    assert!(json_do_corpo(&corpo)["erro"]["mensagem"].is_string());
}

#[tokio::test]
async fn ncm_e_explicar_respondem_sem_token_e_sem_rede() {
    let p = Pasta::nova();
    let (com_emissao, gravador, _) = app_nfe(&p, vec![]);
    for app in [app_nfe_leitura(&p), com_emissao] {
        let (st, _, corpo) = enviar(
            &app,
            get(
                "/nfe/ncm?texto=camiseta+algod%C3%A3o&data=2026-12-20",
                false,
            ),
        )
        .await;
        let v = json_do_corpo(&corpo);
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(v["busca"], "camiseta algodão");
        assert_eq!(v["tabela"]["vigente_em"], "2026-12-20");
        let achados = v["ncm"].as_array().unwrap();
        assert!(achados.iter().any(|n| n["ncm"] == "61091000"), "{v}");

        let (st, _, corpo) = enviar(
            &app,
            get("/nfe/ncm?texto=2203.00.00&data=2026-12-20", false),
        )
        .await;
        let v = json_do_corpo(&corpo);
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(
            (
                v["ncm"].as_str(),
                v["situacao"].as_str(),
                v["aceito"].as_bool()
            ),
            (Some("22030000"), Some("ok"), Some(true))
        );
        // a cerveja a LC 214 nao cita; o cafe, no Anexo I, item 8, com a 200003 sugerida
        assert_eq!(v["lc214"], json!([]));
        let (_, _, corpo) = enviar(
            &app,
            get("/nfe/ncm?texto=0901.21.00&data=2026-12-20", false),
        )
        .await;
        let v = json_do_corpo(&corpo);
        assert_eq!(
            (
                v["lc214"][0]["anexo"].as_str(),
                v["lc214"][0]["item"].as_str(),
                v["lc214"][0]["cclass_trib"][0]["codigo"].as_str()
            ),
            (Some("I"), Some("8"), Some("200003")),
            "{v}"
        );
        assert!(v["lc214"][0]["texto"]
            .as_str()
            .is_some_and(|t| t.starts_with("Café da posição 09.01")));

        // 2 algarismos: o capitulo (genero), conferido como codigo, nao a busca pelo comeco
        let (_, _, corpo) = enviar(&app, get("/nfe/ncm?texto=22&data=2026-12-20", false)).await;
        let v = json_do_corpo(&corpo);
        assert_eq!(
            (v["ncm"].as_str(), v["situacao"].as_str()),
            (Some("22"), Some("genero")),
            "{v}"
        );

        let (_, _, corpo) = enviar(&app, get("/nfe/ncm?texto=camiseta&limite=2", false)).await;
        let v = json_do_corpo(&corpo);
        assert_eq!(
            (v["cortada"].as_bool(), v["ncm"].as_array().map(Vec::len)),
            (Some(true), Some(2))
        );

        let (st, _, corpo) = enviar(
            &app,
            get(
                "/nfe/explicar/0539?motivo=Rejeicao%3A+Duplicidade+%5BnItem%3A+2%5D",
                false,
            ),
        )
        .await;
        let v = json_do_corpo(&corpo);
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(
            (v["cstat"].as_str(), v["item"].as_u64(), v["passo"].as_str()),
            (Some("539"), Some(2), Some("consultar"))
        );
    }
    assert_eq!(gravador.restantes(), 0, "nada foi enviado");
}

#[tokio::test]
async fn ncm_e_explicar_recusam_o_pedido_ruim_com_o_campo() {
    let p = Pasta::nova();
    let app = app_nfe_leitura(&p);
    for (rota, campo) in [
        ("/nfe/ncm", "texto"),
        ("/nfe/ncm?texto=+", "texto"),
        ("/nfe/ncm?texto=cerveja&data=31-12-2026", "data"),
        ("/nfe/ncm?texto=cerveja&limite=0", "limite"),
        ("/nfe/ncm?texto=cerveja&limite=501", "limite"),
        ("/nfe/ncm?texto=cerveja&limite=dois", "limite"),
        ("/nfe/explicar/abc", "cstat"),
    ] {
        let (st, _, corpo) = enviar(&app, get(rota, false)).await;
        let texto = String::from_utf8_lossy(&corpo);
        assert_eq!(st, StatusCode::BAD_REQUEST, "{rota}: {texto}");
        assert!(texto.contains(campo), "{rota}: {texto}");
    }
}

/// O endereco que nao se decodifica e' recusado pelo proprio roteador, em texto puro: a resposta sai no envelope `erro`, como
/// todas as outras.
#[tokio::test]
async fn o_endereco_ilegivel_responde_no_envelope_de_erro() {
    let p = Pasta::nova();
    let app = app_nfe_leitura(&p);
    let (st, _, corpo) = enviar(&app, get("/nfe/explicar/%ff", false)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let v = json_do_corpo(&corpo);
    assert_eq!(v["erro"]["codigo"], "requisicao_invalida", "{v}");
}
