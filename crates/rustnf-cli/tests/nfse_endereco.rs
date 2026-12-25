// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[sefin.urls]` de ponta a ponta: o binario de verdade fala com um servidor local no lugar da Sefin Nacional e do ADN.
//! Nada sai do computador: se a configuracao fosse ignorada, o endereco oficial iria a um proxy que nao existe.

mod comum;

use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::Router;
use comum::*;
use serde_json::json;

/// Os caminhos pedidos ao servidor local.
type Pedidos = Arc<Mutex<Vec<String>>>;

/// Um servidor que recusa tudo com um erro de regra da Sefin e anota o que lhe pediram. Devolve a base.
async fn servidor_local(pedidos: Pedidos) -> String {
    let app = Router::new().fallback(move |r: Request| {
        let pedidos = pedidos.clone();
        async move {
            pedidos
                .lock()
                .unwrap()
                .push(format!("{} {}", r.method(), r.uri().path()));
            (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, "application/json")],
                json!({"erros": [{"Codigo": "E9999", "Descricao": "recusa do servidor local"}]})
                    .to_string(),
            )
        }
    });
    let escuta = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", escuta.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(escuta, app).await.unwrap() });
    base
}

/// O codigo de saida e o que o programa escreveu.
fn rodar(pasta: &Pasta, config: &str, args: &[&str]) -> (i32, String) {
    let vazia = pasta.caminho("vazia");
    std::fs::create_dir_all(&vazia).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &vazia);
    let s = cmd
        .args(args)
        .args(["--config", config, "--senha-env", "SENHA_DE_TESTE"])
        .env("SENHA_DE_TESTE", "teste")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let texto = [s.stdout, s.stderr].concat();
    // sem codigo = morto pelo sistema
    (
        s.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&texto).into_owned(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn o_binario_emite_e_busca_as_recebidas_no_endereco_da_configuracao() {
    let pedidos = Pedidos::default();
    let base = servidor_local(pedidos.clone()).await;
    let pasta = Pasta::nova();
    let pfx = pfx_de_teste(&pasta);
    let config = pasta.escrever(
        "rustnf.toml",
        toml_com_pfx(
            &pfx,
            &format!(
                "[sefin.urls]\nsefin = \"{base}/SefinNacional\"\nadn = \"{base}/contribuintes\"\n\
                 [notas]\npasta = '{}'\n",
                pasta.caminho("notas").display()
            ),
        )
        .as_bytes(),
    );
    let pedido = pasta.escrever("pedido.json", dps_valida().to_string().as_bytes());

    // a emissao inteira roda no binario: sem otimizacao ela nao cabia na pilha do fio principal do Windows
    let (codigo, texto) = rodar(&pasta, &config, &["emitir", &pedido]);
    assert_eq!(codigo, 3, "{texto}");
    assert!(texto.contains("E9999"), "{texto}");
    rodar(&pasta, &config, &["recebidas", "sincronizar"]);
    // em producao nada vai a um endereco que nao e' do governo
    let antes = pedidos.lock().unwrap().len();
    for comando in [
        &["sefin", "testar"][..],
        &["emitir", &pedido],
        &["recebidas", "sincronizar"],
    ] {
        let (codigo, texto) = rodar(
            &pasta,
            &config,
            &[comando, &["--ambiente", "producao"]].concat(),
        );
        assert_eq!(codigo, 2, "{texto}");
        assert!(
            texto.contains("[sefin.urls]") && texto.contains("Nada foi enviado"),
            "{texto}"
        );
    }
    assert_eq!(pedidos.lock().unwrap().len(), antes, "nada saiu");

    let pedidos = pedidos.lock().unwrap().clone();
    assert_eq!(pedidos[0], "POST /SefinNacional/nfse", "{pedidos:?}");
    assert!(
        pedidos
            .iter()
            .any(|p| p.starts_with("GET /contribuintes/DFe/")),
        "{pedidos:?}"
    );
}
