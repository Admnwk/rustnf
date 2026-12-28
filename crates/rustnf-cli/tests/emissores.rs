// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf serve --emissores`: cada emissor com a sua numeracao, o seu token e o seu defeito. As rotas rodam em memoria; a
//! pasta dos emissores, no binario de verdade, com um servidor local no lugar da Sefin Nacional.

mod comum;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{header, HeaderMap, StatusCode};
use axum::Router;
use chrono::Utc;
use comum::*;
use rustnf::assinatura::cert_a1;
use rustnf_app::notas::Notas;
use rustnf_cli::acesso::Tokens;
use rustnf_cli::http::{
    roteador, roteador_dos_emissores, Config, Emissores, Estado, ServidorNfce, ServidorNfe, Token,
};
use serde_json::{json, Value};

const JOAO: &str = "token-do-joao-com-bem-mais-de-trinta-e-dois-caracteres";
const MARIA: &str = "token-da-maria-com-bem-mais-de-trinta-e-dois-caracteres";
const ADMIN: &str = "token-de-administracao-com-mais-de-trinta-e-dois-caracteres";

fn token(t: &str) -> Token {
    Token::novo(t.into()).unwrap()
}

fn estado(pasta: &Path, t: &str, gravador: Gravador) -> Estado {
    Estado::com_emissao(Config::default(), emissor_de_teste(gravador), token(t))
        .com_emitente(config_de_exemplo().emitente)
        .com_certificado(a1())
        .com_notas(Some(Notas::abrir(pasta).unwrap()))
}

fn app(p: &Pasta, joao: Gravador, maria: Gravador) -> Router {
    let mut e = Emissores::novo(Some(token(ADMIN)), Vec::new());
    e.pronto("joao", estado(&p.caminho("joao"), JOAO, joao));
    e.pronto("maria", estado(&p.caminho("maria"), MARIA, maria));
    e.fora_do_ar("quebrado", "certificado: arquivo nao encontrado".into());
    roteador_dos_emissores(e)
}

/// O transporte que autoriza `n` notas, na ordem, com uma demora que faz as emissoes se cruzarem.
fn autoriza(n: u64) -> Gravador {
    let roteiro = (1..=n)
        .map(|i| ("POST", "/nfse".to_string(), autorizada_completa(i).1))
        .collect();
    Gravador::novo(roteiro).com_atraso(Duration::from_millis(20))
}

/// Os `nDPS` enviados, na ordem.
fn numeros(g: &Gravador) -> Vec<String> {
    let enviados = g
        .corpos
        .lock()
        .unwrap()
        .iter()
        .filter(|c| !c.is_empty())
        .count();
    (0..enviados)
        .map(|i| {
            let xml = dps_enviada(g, i);
            let depois = xml.split("<nDPS>").nth(1).unwrap();
            depois.split('<').next().unwrap().to_string()
        })
        .collect()
}

async fn pedir(
    app: &Router,
    metodo: &str,
    rota: &str,
    t: Option<&str>,
    corpo: &str,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let auth = t.map(|t| format!("Bearer {t}"));
    let mut cab = vec![("content-type", "application/json")];
    if let Some(a) = auth.as_deref() {
        cab.push(("authorization", a));
    }
    enviar(
        app,
        requisicao(metodo, rota, &cab, corpo.as_bytes().to_vec()),
    )
    .await
}

#[tokio::test]
async fn dois_emissores_ao_mesmo_tempo_numeram_cada_um_a_sua_pasta() {
    let p = Pasta::nova();
    let (joao, maria) = (autoriza(3), autoriza(3));
    let app = app(&p, joao.clone(), maria.clone());
    let pedido = pedido_sem_emitente().to_string();
    let emitir = |apelido: &'static str, t: &'static str| {
        let (app, pedido) = (app.clone(), pedido.clone());
        tokio::spawn(async move {
            let rota = format!("/emissores/{apelido}/emitir");
            pedir(&app, "POST", &rota, Some(t), &pedido).await
        })
    };
    let mut no_ar = Vec::new();
    for _ in 0..3 {
        no_ar.push(emitir("joao", JOAO));
        no_ar.push(emitir("maria", MARIA));
    }
    for tarefa in no_ar {
        let (st, _, c) = tarefa.await.unwrap();
        assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&c));
    }
    for (g, apelido, t) in [(&joao, "joao", JOAO), (&maria, "maria", MARIA)] {
        assert_eq!(numeros(g), ["1", "2", "3"], "{apelido}");
        let rota = format!("/emissores/{apelido}/notas?modelo=nfse");
        let (st, _, c) = pedir(&app, "GET", &rota, Some(t), "").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(json_do_corpo(&c)["total"], 3, "{apelido}");
    }
}

#[tokio::test]
async fn sem_o_token_do_emissor_a_resposta_e_a_do_apelido_que_nao_existe() {
    let p = Pasta::nova();
    let (joao, maria) = (Gravador::default(), Gravador::default());
    let app = app(&p, joao.clone(), maria.clone());
    let rotas = [
        ("GET", ""),
        ("GET", "/"),
        ("GET", "/health"),
        ("GET", "/openapi.json"),
        ("GET", "/certificado"),
        ("GET", "/notas?modelo=nfse"),
        ("GET", "/rota-que-nao-ha"),
        // metodo errado: nem o 405 pode aparecer
        ("GET", "/emitir"),
        ("DELETE", "/health"),
        ("HEAD", "/health"),
        ("OPTIONS", "/emitir"),
        ("POST", "/emitir"),
        ("POST", "/calcular"),
        ("POST", "/mcp"),
        ("POST", "/webhooks/stripe"),
    ];
    for (metodo, rota) in rotas {
        let nao_existe = pedir(
            &app,
            metodo,
            &format!("/emissores/ninguem{rota}"),
            None,
            "{}",
        )
        .await;
        assert_eq!(nao_existe.0, StatusCode::NOT_FOUND, "{metodo} {rota}");
        // sem token, com o de outro emissor, com o de administracao; e o emissor que ficou fora do ar
        for (apelido, t) in [
            ("maria", None),
            ("maria", Some(JOAO)),
            ("maria", Some(ADMIN)),
            ("quebrado", None),
            ("quebrado", Some(ADMIN)),
        ] {
            let r = pedir(
                &app,
                metodo,
                &format!("/emissores/{apelido}{rota}"),
                t,
                "{}",
            )
            .await;
            assert_eq!(r, nao_existe, "{metodo} {apelido}{rota}");
        }
    }
    // a pagina de fora do computador tambem nao descobre: o 403 do Origin so' vem depois do token
    let de_fora = [("origin", "https://exemplo.com.br")];
    let pedido = |rota: &str| requisicao("GET", rota, &de_fora, vec![]);
    let nao_existe = enviar(&app, pedido("/emissores/ninguem/health")).await;
    assert_eq!(
        enviar(&app, pedido("/emissores/maria/health")).await,
        nao_existe
    );
    assert!(joao.chamadas().is_empty() && maria.chamadas().is_empty());
}

#[tokio::test]
async fn com_o_token_as_rotas_o_mcp_e_o_contrato_sao_os_do_emissor() {
    let p = Pasta::nova();
    let app = app(&p, Gravador::default(), Gravador::default());
    let (st, _, c) = pedir(&app, "GET", "/emissores/joao/health", Some(JOAO), "").await;
    assert_eq!(
        (st, &json_do_corpo(&c)["emissao"]),
        (StatusCode::OK, &json!(true))
    );

    let iniciar = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let auth = format!("Bearer {JOAO}");
    let cab = [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2025-11-25"),
        ("authorization", auth.as_str()),
    ];
    let mcp = requisicao(
        "POST",
        "/emissores/joao/mcp",
        &cab,
        iniciar.to_string().into_bytes(),
    );
    let (st, _, c) = enviar(&app, mcp).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&c));
    assert!(json_do_corpo(&c)["result"]["tools"].is_array());

    let (_, _, c) = pedir(&app, "GET", "/emissores/joao/openapi.json", Some(JOAO), "").await;
    let doc = json_do_corpo(&c);
    assert_eq!(doc["servers"][0]["url"], "/emissores/joao");
    assert_eq!(
        doc["paths"]["/calcular"]["post"]["security"],
        json!([{"bearer": []}])
    );

    // na raiz, sem token: o molde, sem nenhum apelido
    let (st, _, c) = pedir(&app, "GET", "/openapi.json", None, "").await;
    assert_eq!(st, StatusCode::OK);
    let texto = String::from_utf8(c).unwrap();
    assert!(texto.contains("/emissores/{apelido}"));
    assert!(!texto.contains("joao") && !texto.contains("maria"));
    let (st, _, c) = pedir(&app, "GET", "/health", None, "").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!String::from_utf8(c).unwrap().contains("joao"));
}

#[tokio::test]
async fn so_a_administracao_lista_os_emissores_e_o_motivo_do_que_ficou_fora() {
    let p = Pasta::nova();
    let app = app(&p, Gravador::default(), Gravador::default());
    for t in [None, Some(JOAO), Some(MARIA)] {
        let (st, _, _) = pedir(&app, "GET", "/emissores", t, "").await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let (st, _, c) = pedir(&app, "GET", "/emissores", Some(ADMIN), "").await;
    assert_eq!(st, StatusCode::OK);
    let v = json_do_corpo(&c);
    let resumo: Vec<_> = v["emissores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["apelido"].as_str().unwrap(),
                e["situacao"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        resumo,
        [
            ("joao", "pronto"),
            ("maria", "pronto"),
            ("quebrado", "fora_do_ar")
        ]
    );
    assert_eq!(v["emissores"][0]["certificado"]["situacao"], "valido");
    assert!(v["emissores"][2]["motivo"]
        .as_str()
        .unwrap()
        .contains("certificado"));

    // sem o token de administracao configurado, a rota nao existe
    let mut e = Emissores::novo(None, Vec::new());
    e.pronto("joao", estado(&p.caminho("so"), JOAO, Gravador::default()));
    let (st, _, _) = pedir(
        &roteador_dos_emissores(e),
        "GET",
        "/emissores",
        Some(JOAO),
        "",
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn o_pedido_em_nome_de_outra_empresa_ou_ambiente_e_recusado_sem_gastar_numero() {
    let p = Pasta::nova();
    let joao = autoriza(1);
    let nfe = nfe_respostas::config_nfe(&p);
    let nfce = nfce_respostas::config_nfce(&p, false);
    let mut e = Emissores::novo(None, Vec::new());
    e.pronto(
        "joao",
        estado(&p.caminho("joao"), JOAO, joao.clone())
            .com_nfe(ServidorNfe::sem_emissao(
                nfe,
                None,
                "sem a SEFAZ neste teste",
            ))
            .com_nfce(ServidorNfce::sem_emissao(
                &nfce,
                None,
                "sem a SEFAZ neste teste",
            )),
    );
    let app = roteador_dos_emissores(e);
    let emitir = |rota: &'static str, pedido: Value| {
        let app = app.clone();
        async move {
            let rota = format!("/emissores/joao{rota}");
            let (st, _, c) = pedir(&app, "POST", &rota, Some(JOAO), &pedido.to_string()).await;
            (st, json_do_corpo(&c))
        }
    };
    let filial = cnpj(RAIZ_DO_JOAO);
    // a NFS-e: pelo prestador, e por quem emite quando nao e' ele
    let mut da_filial = pedido_sem_emitente();
    da_filial["prestador"]["documento"] = json!(filial);
    let mut do_tomador = pedido_sem_emitente();
    do_tomador["emitente"] = json!(2);
    do_tomador["tomador"] = json!({"documento": filial, "nome": "OUTRA"});
    // a NF-e e a NFC-e: pelo emitente e pelo ambiente
    let nota = |campo: &str, v: Value| {
        let mut n = nfe_respostas::pedido_nfe();
        if campo == "documento" {
            n["emit"] = json!({"documento": v});
        } else {
            n["tp_amb"] = v;
        }
        n
    };
    for (rota, pedido, campo) in [
        ("/emitir", da_filial, "prestador.documento"),
        ("/emitir", do_tomador, "tomador.documento"),
        (
            "/nfe/emitir",
            nota("documento", json!(filial)),
            "emit.documento",
        ),
        (
            "/nfe/epec",
            nota("documento", json!(filial)),
            "emit.documento",
        ),
        (
            "/nfce/emitir",
            nota("documento", json!(filial)),
            "emit.documento",
        ),
        ("/nfe/emitir", nota("tp_amb", json!(1)), "tp_amb"),
        ("/nfe/emitir", nota("tp_amb", json!("1")), "tp_amb"),
        ("/nfce/emitir", nota("tp_amb", json!(1)), "tp_amb"),
    ] {
        let (st, v) = emitir(rota, pedido).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{rota} {campo}: {v}");
        assert_eq!(v["erro"]["campo"], campo, "{rota}: {v}");
    }
    // o proprio ambiente, dito no pedido, passa por esta conferencia
    let (_, v) = emitir("/nfe/emitir", nota("tp_amb", json!(2))).await;
    assert_ne!(v["erro"]["campo"], "tp_amb", "{v}");
    assert!(joao.chamadas().is_empty(), "nada saiu");

    // o proprio CNPJ, ate' com a pontuacao, emite; e sai com o numero 1: as recusas nao gastaram nenhum
    let mut proprio = pedido_sem_emitente();
    proprio["prestador"]["documento"] = json!("11.222.333/0001-81");
    let (st, v) = emitir("/emitir", proprio).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(numeros(&joao), ["1"]);
}

#[tokio::test]
async fn o_pedido_guardado_antes_em_nome_de_outra_empresa_nao_se_confirma() {
    let p = Pasta::nova();
    let g = autoriza(2);
    let pasta = p.caminho("joao");
    let preparar = "token-de-preparar-com-bem-mais-de-trinta-e-dois-caracteres";
    // o servidor de um emissor so', que aceita o pedido da filial, guarda os dois
    let antes = roteador(
        estado(&pasta, JOAO, g.clone())
            .com_tokens(Tokens::com(token(JOAO), Some(token(preparar)), None).unwrap()),
    );
    let mut ids = Vec::new();
    for documento in [cnpj(RAIZ_DO_JOAO), CNPJ_JOAO.to_string()] {
        let mut pedido = pedido_sem_emitente();
        pedido["prestador"]["documento"] = json!(documento);
        let (st, _, c) = pedir(
            &antes,
            "POST",
            "/emitir",
            Some(preparar),
            &pedido.to_string(),
        )
        .await;
        let v = json_do_corpo(&c);
        assert_eq!(st, StatusCode::ACCEPTED, "{v}");
        ids.push(v["id"].as_str().unwrap().to_string());
    }
    drop(antes);

    // a mesma pasta, agora num servidor com varios emissores
    let mut e = Emissores::novo(None, Vec::new());
    e.pronto("joao", estado(&pasta, JOAO, g.clone()));
    let app = roteador_dos_emissores(e);
    let confirmar = |id: &str| format!("/emissores/joao/aguardando/{id}/confirmar");
    let (st, _, c) = pedir(&app, "POST", &confirmar(&ids[0]), Some(JOAO), "").await;
    let v = json_do_corpo(&c);
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"]["campo"], "prestador.documento", "{v}");
    assert!(g.chamadas().is_empty(), "nada saiu");
    // o do proprio emissor se confirma, com o numero 1
    let (st, _, c) = pedir(&app, "POST", &confirmar(&ids[1]), Some(JOAO), "").await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&c));
    assert_eq!(numeros(&g), ["1"]);
}

// ---------------------------------------------------------------- a pasta dos emissores, no binario

const CNPJ_JOAO: &str = "11222333000181";
/// Outro estabelecimento da mesma empresa de `CNPJ_JOAO`: a raiz e' a mesma.
const RAIZ_DO_JOAO: &str = "112223330002";
const RAIZ_DA_MARIA: &str = "223334440001";

/// O CNPJ de 12 digitos com os dois verificadores.
fn cnpj(doze: &str) -> String {
    let mut d: Vec<u32> = doze.bytes().map(|b| u32::from(b - b'0')).collect();
    for _ in 0..2 {
        let pesos = (2..=9).cycle();
        let soma: u32 = d.iter().rev().zip(pesos).map(|(a, p)| a * p).sum();
        d.push(match soma % 11 {
            0 | 1 => 0,
            r => 11 - r,
        });
    }
    d.iter().map(ToString::to_string).collect()
}

/// Cria a subpasta de um emissor; os caminhos do arquivo sao relativos a ela.
fn emissor(p: &Pasta, apelido: &str, documento: &str, certificado: &[u8], extra: &str) {
    let base = p.caminho("emissores").join(apelido);
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("a1.pfx"), certificado).unwrap();
    let toml = format!(
        "[emitente]\ncnpj = \"{documento}\"\nmunicipio = \"3550308\"\nserie = \"1\"\n\
         [sefin]\nambiente = \"restrita\"\npfx = \"a1.pfx\"\n{extra}"
    );
    std::fs::write(base.join("rustnf.toml"), toml).unwrap();
}

fn certificado(documento: &str) -> Vec<u8> {
    cert_a1::gerar_teste(
        documento,
        "EMPRESA TESTE",
        "teste",
        365,
        true,
        false,
        Utc::now(),
    )
    .unwrap()
}

const NOTAS: &str = "[notas]\npasta = \"notas\"\n";

fn token_de(apelido: &str) -> String {
    format!("token-{apelido}-{}", "x".repeat(32))
}

/// O `serve --emissores`, sem as variaveis da maquina e com a senha e o token de cada apelido.
fn serve(p: &Pasta, apelidos: &[&str]) -> Command {
    let vazia = p.caminho("vazia");
    std::fs::create_dir_all(&vazia).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &vazia);
    cmd.args(["serve", "--porta", "0", "--permitir-emissao", "--emissores"])
        .arg(p.caminho("emissores"))
        // se um endereco oficial fosse usado, iria a um proxy que nao existe
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for a in apelidos {
        let nome = a.to_uppercase().replace('-', "_");
        cmd.env(format!("RUSTNF_EMISSOR_{nome}_SENHA"), "teste")
            .env(format!("RUSTNF_EMISSOR_{nome}_TOKEN"), token_de(a));
    }
    cmd
}

struct Servidor {
    processo: Child,
    endereco: String,
    /// O stderr ate' a linha do endereco.
    subida: String,
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.processo.kill();
        let _ = self.processo.wait();
    }
}

fn subir(mut cmd: Command) -> Servidor {
    // ja' na estrutura que o encerra: o teste que falha na subida nao deixa o processo solto
    let mut s = Servidor {
        processo: cmd.spawn().unwrap(),
        endereco: String::new(),
        subida: String::new(),
    };
    let mut linhas = BufReader::new(s.processo.stderr.take().unwrap());
    while s.endereco.is_empty() {
        let mut linha = String::new();
        let lidos = linhas.read_line(&mut linha).unwrap();
        assert!(lidos > 0, "o servidor nao subiu: {}", s.subida);
        s.subida.push_str(&linha);
        if let Some(resto) = linha.strip_prefix("rustnf: escutando em http://") {
            s.endereco = resto.split_whitespace().next().unwrap().to_string();
        }
    }
    // o resto do stderr tem de ser lido, ou o servidor para na escrita
    std::thread::spawn(move || std::io::copy(&mut linhas, &mut std::io::sink()));
    s
}

/// O servidor que nao sobe: o codigo de saida e o stderr.
fn recusa(mut cmd: Command) -> (Option<i32>, String) {
    let s = cmd.output().unwrap();
    (
        s.status.code(),
        String::from_utf8_lossy(&s.stderr).into_owned(),
    )
}

impl Servidor {
    fn pedir(&self, metodo: &str, rota: &str, t: &str, corpo: &str) -> (u16, Value) {
        let mut s = TcpStream::connect(&self.endereco).unwrap();
        write!(
            s,
            "{metodo} {rota} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {t}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
            self.endereco,
            corpo.len()
        )
        .unwrap();
        let mut r = String::new();
        s.read_to_string(&mut r).unwrap();
        let corpo = r.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            r.split(' ').nth(1).unwrap().parse().unwrap(),
            serde_json::from_str(corpo).unwrap_or(Value::Null),
        )
    }

    /// `(situacao, motivo)` de cada emissor.
    fn situacoes(&self) -> std::collections::BTreeMap<String, (String, String)> {
        let (st, v) = self.pedir("GET", "/emissores", ADMIN, "");
        assert_eq!(st, 200, "{v}");
        let texto = |v: &Value| v.as_str().unwrap_or("").to_string();
        v["emissores"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    texto(&e["apelido"]),
                    (texto(&e["situacao"]), texto(&e["motivo"])),
                )
            })
            .collect()
    }
}

/// Um atalho para uma pasta que nao existe mais.
fn atalho_quebrado(atalho: &Path) {
    let alvo = atalho.with_extension("alvo");
    std::fs::create_dir_all(&alvo).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&alvo, atalho).unwrap();
    // a juncao do Windows, ao contrario do atalho simbolico, nao pede permissao especial
    #[cfg(windows)]
    assert!(Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([atalho, &alvo])
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success());
    std::fs::remove_dir(&alvo).unwrap();
}

#[test]
fn o_emissor_com_defeito_fica_fora_do_ar_com_o_motivo_e_os_outros_sobem() {
    let p = Pasta::nova();
    let do_joao = certificado(CNPJ_JOAO);
    let maria = cnpj(RAIZ_DA_MARIA);
    let outro = |n: u32| cnpj(&format!("3334445500{n:02}"));
    emissor(&p, "joao", CNPJ_JOAO, &do_joao, NOTAS);
    // outro estabelecimento da mesma empresa assina com o mesmo certificado
    emissor(&p, "filial", &cnpj(RAIZ_DO_JOAO), &do_joao, NOTAS);
    // a mesma empresa em teste e em producao nao disputa numero
    emissor(&p, "joao-producao", CNPJ_JOAO, &do_joao, NOTAS);
    let toml = p.caminho("emissores").join("joao-producao/rustnf.toml");
    let texto = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(&toml, texto.replace("restrita", "producao")).unwrap();

    emissor(&p, "titular", &maria, &do_joao, NOTAS);
    emissor(&p, "campo", &outro(1), &do_joao, "[nada]\n");
    emissor(&p, "sem-pasta", &outro(2), &do_joao, "");
    emissor(&p, "sem-senha", &outro(3), &do_joao, NOTAS);
    emissor(&p, "sem-token", &outro(4), &do_joao, NOTAS);
    emissor(&p, "Maiuscula", &outro(5), &do_joao, NOTAS);
    emissor(
        &p,
        "com-stripe",
        &outro(6),
        &do_joao,
        &format!("{NOTAS}[stripe]\nmodo = \"aguardar\"\n"),
    );
    let junto = "[notas]\npasta = \"../notas-juntas\"\n";
    emissor(&p, "pasta-a", &outro(7), &do_joao, junto);
    emissor(
        &p,
        "pasta-b",
        &outro(8),
        &do_joao,
        "[notas]\npasta = \"../notas-juntas/dentro\"\n",
    );
    emissor(&p, "cnpj-a", &outro(9), &do_joao, NOTAS);
    emissor(&p, "cnpj-b", &outro(9), &do_joao, NOTAS);
    emissor(&p, "token-a", &outro(10), &do_joao, NOTAS);
    emissor(&p, "token-b", &outro(11), &do_joao, NOTAS);
    emissor(&p, "token-c", &outro(12), &do_joao, NOTAS);
    let filial = p.caminho("emissores").join("filial/rustnf.toml");
    let texto = std::fs::read_to_string(&filial).unwrap();
    std::fs::write(&filial, format!("{texto}[servidor]\nporta = 9000\n")).unwrap();
    std::fs::create_dir_all(p.caminho("emissores").join("lost+found")).unwrap();
    atalho_quebrado(&p.caminho("emissores").join("sumiu"));

    let com_segredo = [
        "joao",
        "filial",
        "joao-producao",
        "titular",
        "campo",
        "sem-pasta",
        "com-stripe",
        "pasta-a",
        "pasta-b",
        "cnpj-a",
        "cnpj-b",
        "token-a",
        "token-b",
    ];
    let mut cmd = serve(&p, &com_segredo);
    cmd.args(["--token-admin-env", "TOKEN_ADMIN"])
        .env("TOKEN_ADMIN", ADMIN)
        .env("RUSTNF_EMISSOR_SEM_SENHA_TOKEN", token_de("sem-senha"))
        .env("RUSTNF_EMISSOR_SEM_TOKEN_SENHA", "teste")
        .env("RUSTNF_EMISSOR_TOKEN_B_TOKEN_LEITURA", token_de("token-a"))
        .env("RUSTNF_EMISSOR_TOKEN_C_SENHA", "teste")
        .env("RUSTNF_EMISSOR_TOKEN_C_TOKEN", token_de("campo"));
    let s = subir(cmd);
    let situacoes = s.situacoes();
    let esperado = [
        ("joao", ""),
        ("filial", ""),
        ("joao-producao", ""),
        ("titular", "outro documento"),
        ("campo", "nada"),
        ("sem-pasta", "[notas].pasta"),
        ("sem-senha", "RUSTNF_EMISSOR_SEM_SENHA_SENHA"),
        ("sem-token", "RUSTNF_EMISSOR_SEM_TOKEN_TOKEN"),
        ("Maiuscula", "minusculas"),
        ("com-stripe", "[stripe]"),
        ("pasta-a", "pasta-b a mesma pasta"),
        ("pasta-b", "pasta-a a mesma pasta"),
        ("cnpj-a", "cnpj-b o mesmo CNPJ"),
        ("cnpj-b", "cnpj-a o mesmo CNPJ"),
        ("token-a", "RUSTNF_EMISSOR_TOKEN_B_*"),
        ("token-b", "RUSTNF_EMISSOR_TOKEN_A_*"),
        // o do `campo`, que nem sobe
        ("token-c", "RUSTNF_EMISSOR_CAMPO_*"),
        ("sumiu", "abrir a subpasta"),
    ];
    assert_eq!(situacoes.len(), esperado.len(), "{situacoes:?}");
    for (apelido, trecho) in esperado {
        let (situacao, motivo) = &situacoes[apelido];
        let quer = if trecho.is_empty() {
            "pronto"
        } else {
            "fora_do_ar"
        };
        assert_eq!(situacao, quer, "{apelido}: {motivo}");
        assert!(motivo.contains(trecho), "{apelido}: {motivo}");
        // o motivo nao leva caminho da maquina nem segredo
        assert!(
            !motivo.contains(&*p.0.to_string_lossy()) && !motivo.contains("xxxx"),
            "{motivo}"
        );
        assert!(
            trecho.is_empty()
                || s.subida
                    .contains(&format!("emissor {apelido} ficou FORA DO AR"))
        );
        let (st, _) = s.pedir(
            "GET",
            &format!("/emissores/{apelido}/health"),
            &token_de(apelido),
            "",
        );
        assert_eq!(st, if trecho.is_empty() { 200 } else { 404 }, "{apelido}");
    }
    assert!(s.subida.contains("lost+found"), "{}", s.subida);
    assert!(s.subida.contains("porta do emissor filial"), "{}", s.subida);
    assert!(
        s.subida.contains("prontos: 3, fora do ar: 15"),
        "{}",
        s.subida
    );
}

/// Um servidor local que recusa tudo e anota os caminhos pedidos.
async fn servidor_local(pedidos: Arc<Mutex<Vec<String>>>) -> String {
    let app = Router::new().fallback(move |r: axum::extract::Request| {
        let pedidos = pedidos.clone();
        async move {
            pedidos.lock().unwrap().push(r.uri().path().to_string());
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cada_emissor_usa_a_configuracao_e_a_pasta_da_subpasta_dele() {
    let pedidos = Arc::new(Mutex::new(Vec::new()));
    let base = servidor_local(pedidos.clone()).await;
    let p = Pasta::nova();
    let maria = cnpj(RAIZ_DA_MARIA);
    for (apelido, documento) in [("joao", CNPJ_JOAO), ("maria", maria.as_str())] {
        let extra = format!("[sefin.urls]\nsefin = \"{base}/{apelido}\"\n{NOTAS}");
        emissor(&p, apelido, documento, &certificado(documento), &extra);
    }
    let s = subir(serve(&p, &["joao", "maria"]));
    let mut pedido = pedido_sem_emitente();
    // tudo do prestador, menos o documento: esse e' o do emissor
    pedido["prestador"] = dps_valida()["prestador"].clone();
    pedido["prestador"]
        .as_object_mut()
        .unwrap()
        .remove("documento");
    for apelido in ["maria", "joao"] {
        let rota = format!("/emissores/{apelido}/emitir");
        let (st, v) = s.pedir("POST", &rota, &token_de(apelido), &pedido.to_string());
        assert!(v.to_string().contains("E9999"), "{apelido}: {st} {v}");
        assert!(p.caminho("emissores").join(apelido).join("notas").is_dir());
        let mut vistos = pedidos.lock().unwrap();
        assert!(!vistos.is_empty());
        assert!(
            vistos
                .iter()
                .all(|c| c.starts_with(&format!("/{apelido}/"))),
            "{vistos:?}"
        );
        vistos.clear();
    }
}

#[test]
fn o_que_misturaria_os_emissores_nao_deixa_o_servidor_subir() {
    let p = Pasta::nova();
    let do_joao = certificado(CNPJ_JOAO);
    emissor(&p, "joao", CNPJ_JOAO, &do_joao, NOTAS);
    // as variaveis que passariam por cima do arquivo de todos
    for nome in [
        "RUSTNF_NOTAS_PASTA",
        "RUSTNF_PFX",
        "RUSTNF_SERIE",
        "RUSTNF_AMBIENTE",
        "RUSTNF_CONFIG",
    ] {
        let mut cmd = serve(&p, &["joao"]);
        cmd.env(nome, "1");
        let (codigo, erro) = recusa(cmd);
        assert_eq!(codigo, Some(2), "{nome}: {erro}");
        assert!(erro.contains(nome), "{erro}");
    }
    // e as opcoes de um emissor so'
    for opcao in [
        &["--token-env", "T"][..],
        &["--ambiente", "producao"],
        &["--config", "x.toml"],
    ] {
        let mut cmd = serve(&p, &["joao"]);
        cmd.args(opcao);
        let (codigo, erro) = recusa(cmd);
        assert_eq!(codigo, Some(2), "{opcao:?}: {erro}");
        assert!(erro.contains(opcao[0]), "{erro}");
    }
    // sem a senha, nenhum sobe
    let (codigo, erro) = recusa(serve(&p, &[]));
    assert_eq!(codigo, Some(2), "{erro}");
    assert!(erro.contains("nenhum emissor pronto"), "{erro}");
    // o inicio da cobranca e' do processo inteiro
    let maria = cnpj(RAIZ_DA_MARIA);
    let reforma = format!("{NOTAS}[reforma]\ninicio_cobranca = \"2027-01-01\"\n");
    emissor(&p, "maria", &maria, &certificado(&maria), &reforma);
    let (codigo, erro) = recusa(serve(&p, &["joao", "maria"]));
    assert_eq!(codigo, Some(2), "{erro}");
    assert!(erro.contains("inicio_cobranca"), "{erro}");
    let mut cmd = serve(&p, &["joao", "maria"]);
    cmd.env("RUSTNF_INICIO_COBRANCA", "2027-02-01");
    assert!(subir(cmd).subida.contains("prontos: 2, fora do ar: 0"));
}

#[test]
fn o_servidor_de_um_emissor_avisa_do_certificado_de_outro_documento() {
    let p = Pasta::nova();
    let pfx = pfx_de_teste(&p);
    let maria = cnpj(RAIZ_DA_MARIA);
    let config = p.escrever(
        "rustnf.toml",
        toml_com_pfx(&pfx, &format!("[emitente]\ncnpj = \"{maria}\"\n")).as_bytes(),
    );
    let vazia = p.caminho("vazia");
    std::fs::create_dir_all(&vazia).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &vazia);
    cmd.args([
        "serve",
        "--porta",
        "0",
        "--permitir-emissao",
        "--senha-env",
        "S",
        "--token-env",
        "T",
    ])
    .args(["--config", &config])
    .env("S", "teste")
    .env("T", TOKEN)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    let s = subir(cmd);
    assert!(
        s.subida.contains("AVISO") && s.subida.contains("outro documento"),
        "{}",
        s.subida
    );
}
