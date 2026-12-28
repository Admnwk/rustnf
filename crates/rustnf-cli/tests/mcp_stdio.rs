// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf mcp` por processo de verdade: o binario, o `stdin` e o `stdout` por pipe, como um cliente de desktop o abre.
//!
//! Nenhum teste chama a Sefin Nacional: todo processo sobe com `HTTPS_PROXY` apontando para um proxy de teste local que so'
//! anota o que lhe chega e responde 502, e os que tem certificado usam um `.pfx` gerado na hora.

mod comum;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use comum::*;
use rustnf_app::cadastros::{Cadastros, Cliente, Modo, Servico};
use rustnf_cli::acesso::{Classe, Perfil};
use serde_json::{json, Value};

const LEGADA: &str = "2025-11-25";
const MODERNA: &str = "2026-07-28";
const ESPERA: Duration = Duration::from_secs(90);

/// Um proxy que anota a primeira linha de cada conexao e responde 502: o que sairia para a rede cai aqui.
struct ProxyDeTeste {
    endereco: String,
    pedidos: Arc<Mutex<Vec<String>>>,
}

fn proxy_de_teste() -> ProxyDeTeste {
    let escuta = TcpListener::bind("127.0.0.1:0").unwrap();
    let endereco = escuta.local_addr().unwrap().to_string();
    let pedidos = Arc::new(Mutex::new(Vec::new()));
    let anota = Arc::clone(&pedidos);
    std::thread::spawn(move || {
        for conexao in escuta.incoming().flatten() {
            let _ = conexao.set_read_timeout(Some(Duration::from_secs(5)));
            let mut leitor = BufReader::new(&conexao);
            let mut linha = String::new();
            let _ = leitor.read_line(&mut linha);
            anota.lock().unwrap().push(linha.trim().to_string());
            let _ = (&conexao).write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
        }
    });
    ProxyDeTeste { endereco, pedidos }
}

impl ProxyDeTeste {
    fn pedidos(&self) -> Vec<String> {
        self.pedidos.lock().unwrap().clone()
    }
}

/// O processo `rustnf mcp` aberto, com as duas pontas do pipe.
struct Processo {
    filho: Child,
    entrada: Option<ChildStdin>,
    linhas: Receiver<String>,
    leitor: Option<JoinHandle<()>>,
    erro: Option<JoinHandle<()>>,
    texto_erro: Arc<Mutex<String>>,
}

impl Processo {
    fn iniciar(args: &[&str], env: &[(&str, &str)], proxy: &ProxyDeTeste, vazia: &Path) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
        isolar(&mut cmd, vazia);
        let url = format!("http://{}", proxy.endereco);
        cmd.args(args)
            .env("HTTPS_PROXY", &url)
            .env("HTTP_PROXY", &url)
            .env("ALL_PROXY", &url)
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut filho = cmd.spawn().unwrap();
        let saida = filho.stdout.take().unwrap();
        let (tx, linhas) = channel();
        let leitor = std::thread::spawn(move || {
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                if tx.send(linha).is_err() {
                    break;
                }
            }
        });
        let mut stderr = filho.stderr.take().unwrap();
        let texto_erro = Arc::new(Mutex::new(String::new()));
        let acumula = Arc::clone(&texto_erro);
        let erro = std::thread::spawn(move || {
            let mut bloco = [0_u8; 4096];
            while let Ok(n) = stderr.read(&mut bloco) {
                if n == 0 {
                    break;
                }
                acumula
                    .lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&bloco[..n]));
            }
        });
        Self {
            entrada: filho.stdin.take(),
            filho,
            linhas,
            leitor: Some(leitor),
            erro: Some(erro),
            texto_erro,
        }
    }

    fn enviar_texto(&mut self, texto: &str) {
        let entrada = self.entrada.as_mut().unwrap();
        entrada.write_all(texto.as_bytes()).unwrap();
        entrada.write_all(b"\n").unwrap();
        entrada.flush().unwrap();
    }

    fn enviar(&mut self, mensagem: &Value) {
        self.enviar_texto(&mensagem.to_string());
    }

    fn receber_linha(&self) -> String {
        self.linhas.recv_timeout(ESPERA).unwrap_or_else(|e| {
            panic!(
                "o processo nao respondeu a tempo ({e}); stderr: {}",
                self.texto_erro.lock().unwrap()
            )
        })
    }

    fn receber(&self) -> Value {
        let linha = self.receber_linha();
        serde_json::from_str(&linha)
            .unwrap_or_else(|e| panic!("linha que nao e' JSON ({e}): {linha}"))
    }

    /// Pedido e resposta, na ordem.
    fn pedir(&mut self, mensagem: &Value) -> Value {
        self.enviar(mensagem);
        self.receber()
    }

    /// Fecha o `stdin` como um cliente que vai embora e espera o fim: codigo de saida, o que sobrou no `stdout` e o
    /// `stderr`.
    fn fechar(mut self) -> (Option<i32>, Vec<String>, String) {
        drop(self.entrada.take());
        let limite = Instant::now() + ESPERA;
        let status = loop {
            if let Some(s) = self.filho.try_wait().unwrap() {
                break s.code();
            }
            assert!(
                Instant::now() < limite,
                "o processo nao saiu com o fim do stdin"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        if let Some(l) = self.leitor.take() {
            l.join().unwrap();
        }
        let sobra: Vec<String> = self.linhas.try_iter().collect();
        self.erro.take().unwrap().join().unwrap();
        let erro = self.texto_erro.lock().unwrap().clone();
        (status, sobra, erro)
    }
}

impl Drop for Processo {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

fn mensagem(id: u64, metodo: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": metodo, "params": params})
}

fn inicializar() -> Value {
    mensagem(
        1,
        "initialize",
        json!({"protocolVersion": LEGADA, "capabilities": {},
               "clientInfo": {"name": "ClienteStdio", "version": "1.2"}}),
    )
}

fn iniciado() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
}

fn chamada(id: u64, nome: &str, argumentos: Value) -> Value {
    mensagem(
        id,
        "tools/call",
        json!({"name": nome, "arguments": argumentos}),
    )
}

/// Mensagem da revisao 2026-07-28: versao, capacidades e cliente no `_meta`, nada de cabecalho.
fn moderna(id: u64, metodo: &str, mut params: Value, cliente: &str) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": MODERNA,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": cliente, "version": "9.0"},
    });
    mensagem(id, metodo, params)
}

fn nomes(resposta: &Value) -> Vec<String> {
    let mut v: Vec<String> = resposta["result"]["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("sem tools: {resposta}"))
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    v.sort();
    v
}

fn nomes_esperados(perfil: Option<Perfil>) -> Vec<String> {
    let mut v: Vec<String> = rustnf_cli::mcp::listar(perfil)
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    v.sort();
    v
}

fn calculo() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("exemplos/calculo.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// O ambiente de um processo com emissao: pasta de notas com cadastros, configuracao e certificado de teste.
struct Ensaio {
    pasta: Pasta,
    config: String,
    pfx: String,
    notas: PathBuf,
}

fn ensaio(com_pasta_de_notas: bool) -> Ensaio {
    let pasta = Pasta::nova();
    let notas = pasta.caminho("notas");
    let mut texto = std::fs::read_to_string(exemplo()).unwrap();
    if com_pasta_de_notas {
        texto = texto.replace(
            "pasta = \"notas\"",
            &format!("pasta = '{}'", notas.display()),
        );
        let cad = Cadastros::abrir(&notas).unwrap();
        cad.clientes()
            .gravar(
                serde_json::from_value::<Cliente>(json!({
                    "apelido": "cliente-teste", "documento": "52998224725", "nome": "Cliente Teste",
                    "inscricao_municipal": "998877", "email": "cliente@exemplo.com.br"
                }))
                .unwrap(),
                Modo::Criar,
            )
            .unwrap();
        cad.servicos()
            .gravar(
                serde_json::from_value::<Servico>(json!({
                    "codigo": "revisao", "descricao": "Revisao", "ctribnac": "140101", "valor": "150,00"
                }))
                .unwrap(),
                Modo::Criar,
            )
            .unwrap();
    } else {
        texto = texto.replace("pasta = \"notas\"", "pasta = \"\"");
    }
    let config = pasta.escrever("rustnf.toml", texto.as_bytes());
    let pfx = pfx_de_teste(&pasta);
    Ensaio {
        pasta,
        config,
        pfx,
        notas,
    }
}

impl Ensaio {
    /// `rustnf mcp --permitir-emissao` com o certificado de teste e o ambiente de restrita.
    fn args<'a>(&'a self, extra: &[&'a str]) -> Vec<&'a str> {
        let mut a = vec![
            "--config",
            &self.config,
            "mcp",
            "--permitir-emissao",
            "--pfx",
            &self.pfx,
            "--senha-env",
            "SENHA_TESTE",
            "--ambiente",
            "restrita",
        ];
        a.extend_from_slice(extra);
        a
    }

    fn subir(&self, extra: &[&str], proxy: &ProxyDeTeste) -> Processo {
        Processo::iniciar(
            &self.args(extra),
            &[("SENHA_TESTE", "teste")],
            proxy,
            &self.pasta.caminho("vazia"),
        )
    }

    fn pedidos_aguardando(&self) -> usize {
        std::fs::read_dir(self.notas.join("aguardando"))
            .map(|d| d.flatten().count())
            .unwrap_or(0)
    }

    fn trilha(&self) -> Vec<Value> {
        let mut todas = Vec::new();
        if let Ok(d) = std::fs::read_dir(self.notas.join("trilha")) {
            for e in d.flatten() {
                for l in std::fs::read_to_string(e.path()).unwrap().lines() {
                    todas.push(serde_json::from_str(l).unwrap());
                }
            }
        }
        todas
    }
}

fn livre(proxy: &ProxyDeTeste) -> (Pasta, Processo) {
    let pasta = Pasta::nova();
    let config = pasta.escrever("rustnf.toml", b"");
    let p = Processo::iniciar(
        &["--config", &config, "mcp"],
        &[],
        proxy,
        &pasta.caminho("vazia"),
    );
    (pasta, p)
}

fn pedido_por_referencia() -> Value {
    json!({
        "cliente": "cliente-teste",
        "servico": "revisao",
        "valores": {"total": {"percentual_sn": "4.50"}},
        "emissao": "2026-10-02T10:00:00",
        "competencia": "2026-10-01"
    })
}

// ------------------------------------------------------------------------------------------- ciclo e transporte

#[test]
fn ciclo_completo_sem_emissao_so_com_ferramentas_livres_e_o_fim_do_stdin_sai_0() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    let r = p.pedir(&inicializar());
    assert_eq!(r["result"]["protocolVersion"], LEGADA, "{r}");
    assert_eq!(r["result"]["serverInfo"]["name"], "rustnf");
    // notificacao: nenhuma resposta; o proximo pedido e' que responde
    p.enviar(&iniciado());
    let r = p.pedir(&mensagem(2, "tools/list", json!({})));
    assert_eq!(r["id"], 2);
    assert_eq!(nomes(&r), nomes_esperados(None));
    let r = p.pedir(&chamada(3, "calcular_cbs_ibs", calculo()));
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = p.pedir(&chamada(4, "conferir_dps", dps_valida()));
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = p.pedir(&mensagem(5, "ping", json!({})));
    assert_eq!(r["result"], json!({}));
    // sem emissao a ferramenta de efeito nao existe
    let r = p.pedir(&chamada(6, "emitir_nfse", dps_valida()));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    let (codigo, sobra, erro) = p.fechar();
    assert_eq!(codigo, Some(0), "{erro}");
    assert!(
        sobra.is_empty(),
        "o servidor falou depois do fim: {sobra:?}"
    );
    assert!(erro.contains("rustnf: MCP por stdio"), "{erro}");
    assert!(proxy.pedidos().is_empty());
}

#[test]
fn revisao_moderna_sem_cabecalho_e_sem_initialize() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    let r = p.pedir(&moderna(1, "server/discover", json!({}), "Moderno"));
    assert_eq!(
        r["result"]["supportedVersions"],
        json!([MODERNA, LEGADA]),
        "{r}"
    );
    assert_eq!(r["result"]["resultType"], "complete");
    let r = p.pedir(&moderna(2, "tools/list", json!({}), "Moderno"));
    assert_eq!(nomes(&r), nomes_esperados(None));
    let r = p.pedir(&moderna(
        3,
        "tools/call",
        json!({"name": "calcular_cbs_ibs", "arguments": calculo()}),
        "Moderno",
    ));
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(r["result"]["resultType"], "complete");
    // versao desconhecida: o erro da especificacao, com as aceitas
    let mut ruim = moderna(4, "tools/list", json!({}), "Moderno");
    ruim["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("1900-01-01");
    let r = p.pedir(&ruim);
    assert_eq!(r["error"]["code"], -32022, "{r}");
    assert_eq!(r["error"]["data"]["supported"], json!([MODERNA, LEGADA]));
    // moderna sem _meta de versao e sem initialize: erro que explica as duas saidas
    let r = p.pedir(&mensagem(5, "tools/list", json!({})));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    let texto = r["error"]["message"].as_str().unwrap();
    assert!(
        texto.contains("initialize") && texto.contains("_meta"),
        "{texto}"
    );
    // `ping` da revisao anterior vale antes do initialize
    assert_eq!(
        p.pedir(&mensagem(6, "ping", json!({})))["result"],
        json!({})
    );
    let (codigo, _, erro) = p.fechar();
    assert_eq!(codigo, Some(0), "{erro}");
}

#[test]
fn mensagem_torta_vira_erro_json_rpc_e_a_leitura_segue() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    p.pedir(&inicializar());
    p.enviar_texto("{isto nao e' json");
    assert_eq!(p.receber()["error"]["code"], -32700);
    // lote nao existe desde a revisao 2025-06-18
    p.enviar_texto(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    assert_eq!(p.receber()["error"]["code"], -32600);
    p.enviar_texto(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#);
    assert_eq!(p.receber()["error"]["code"], -32600);
    p.enviar_texto(r#"{"jsonrpc":"2.0","id":{"x":1},"method":"ping"}"#);
    assert_eq!(p.receber()["error"]["code"], -32600);
    // linha vazia nao e' mensagem: nao responde
    p.enviar_texto("");
    p.enviar_texto("   ");
    let r = p.pedir(&mensagem(9, "ping", json!({})));
    assert_eq!(r["id"], 9);
    assert_eq!(r["result"], json!({}));
    // metodo que nao existe
    let r = p.pedir(&mensagem(10, "recursos/listar", json!({})));
    assert_eq!(r["error"]["code"], -32601, "{r}");
    // a ultima linha sem `\n` vale
    p.entrada
        .as_mut()
        .unwrap()
        .write_all(mensagem(11, "ping", json!({})).to_string().as_bytes())
        .unwrap();
    let (codigo, sobra, erro) = p.fechar();
    assert_eq!(codigo, Some(0), "{erro}");
    assert_eq!(sobra.len(), 1, "{sobra:?}");
    assert!(sobra[0].contains("\"id\":11"), "{sobra:?}");
}

#[test]
fn linha_maior_que_o_limite_e_recusada_e_a_proxima_passa() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    let grande = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"params\":{{\"x\":\"{}\"}}}}",
        "a".repeat(rustnf_cli::mcp::LIMITE_LINHA)
    );
    p.enviar_texto(&grande);
    let r = p.receber();
    assert_eq!(r["error"]["code"], -32600, "{r}");
    assert!(r["error"]["message"].as_str().unwrap().contains("maior"));
    let r = p.pedir(&mensagem(2, "ping", json!({})));
    assert_eq!(r["id"], 2);
    assert_eq!(p.fechar().0, Some(0));
}

#[test]
fn o_stdout_so_tem_json_rpc_e_o_log_vai_para_o_stderr() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    for entrada in [
        inicializar(),
        iniciado(),
        mensagem(2, "tools/list", json!({})),
        chamada(3, "calcular_cbs_ibs", calculo()),
        chamada(4, "conferir_dps", json!({"nada": "que preste"})),
        chamada(5, "ferramenta_que_nao_existe", json!({})),
    ] {
        p.enviar(&entrada);
    }
    p.enviar_texto("lixo no meio do fluxo");
    p.enviar(&mensagem(6, "ping", json!({})));
    let (codigo, sobra, erro) = p.fechar();
    assert_eq!(codigo, Some(0), "{erro}");
    assert_eq!(sobra.len(), 7, "{sobra:?}");
    for linha in &sobra {
        let v: Value = serde_json::from_str(linha)
            .unwrap_or_else(|e| panic!("o stdout tem texto que nao e' JSON ({e}): {linha}"));
        assert_eq!(v["jsonrpc"], "2.0", "{linha}");
        assert!(
            v.get("result").is_some() || v.get("error").is_some(),
            "{linha}"
        );
        assert!(!linha.contains('\n'));
    }
    assert!(
        erro.contains("rustnf: MCP por stdio"),
        "o log nao foi para o stderr: {erro}"
    );
}

#[test]
fn texto_com_quebra_de_linha_sai_escapado_numa_linha_so() {
    let proxy = proxy_de_teste();
    let (_pasta, mut p) = livre(&proxy);
    let r = p.pedir(&chamada(1, "montar_dps", json!({"descricao": "a\nb"})));
    // o que vier, e' UMA linha de JSON valida (o `receber` leu uma linha inteira)
    assert!(r.get("result").is_some() || r.get("error").is_some(), "{r}");
    assert_eq!(p.fechar().0, Some(0));
}

// ------------------------------------------------------------------------------------------------------ opcoes

#[test]
fn opcoes_que_o_stdio_nao_tem_sao_recusadas_com_a_explicacao() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    let vazia = e.pasta.caminho("vazia");
    let sobe = |args: &[&str], env: &[(&str, &str)]| {
        let p = Processo::iniciar(args, env, &proxy, &vazia);
        p.fechar()
    };
    // --token-env: o stdio nao tem token
    let (codigo, _, erro) = sobe(
        &e.args(&["--token-env", "QUALQUER"]),
        &[("SENHA_TESTE", "teste"), ("QUALQUER", &"t".repeat(40))],
    );
    assert_eq!(codigo, Some(2), "{erro}");
    assert!(
        erro.contains("--perfil") && erro.contains("nao usa token"),
        "{erro}"
    );
    // --perfil sem emissao
    let (codigo, _, erro) = sobe(&["--config", &e.config, "mcp", "--perfil", "emitir"], &[]);
    assert_eq!(codigo, Some(2), "{erro}");
    assert!(erro.contains("--permitir-emissao"), "{erro}");
    // a senha nao pode vir do stdin: ele e' do protocolo
    let (codigo, _, erro) = sobe(
        &[
            "--config",
            &e.config,
            "mcp",
            "--permitir-emissao",
            "--pfx",
            &e.pfx,
            "--senha-stdin",
            "--ambiente",
            "restrita",
        ],
        &[],
    );
    assert_eq!(codigo, Some(2), "{erro}");
    assert!(erro.contains("--senha-env"), "{erro}");
    // perfil que nao existe
    let (codigo, _, _) = sobe(
        &e.args(&["--perfil", "administrador"]),
        &[("SENHA_TESTE", "teste")],
    );
    assert_eq!(codigo, Some(2));
}

#[test]
fn preparar_sem_pasta_de_notas_recusa_subir() {
    let proxy = proxy_de_teste();
    let e = ensaio(false);
    // padrao (preparar) e preparar explicito: a mesma recusa do servidor
    for extra in [&[][..], &["--perfil", "preparar"][..]] {
        let p = e.subir(extra, &proxy);
        let (codigo, _, erro) = p.fechar();
        assert_eq!(codigo, Some(2), "{erro}");
        assert!(
            erro.contains("preparar precisa da pasta de notas"),
            "{erro}"
        );
    }
    // leitura nao guarda nada: sobe sem pasta
    let mut p = e.subir(&["--perfil", "leitura"], &proxy);
    p.pedir(&inicializar());
    let r = p.pedir(&mensagem(1, "tools/list", json!({})));
    assert!(r.get("result").is_some(), "{r}");
    assert_eq!(p.fechar().0, Some(0));
}

// ------------------------------------------------------------------------------------------------------ perfis

#[test]
fn preparar_e_o_padrao_cria_o_pedido_aguardando_e_nao_chama_o_emissor() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    let mut p = e.subir(&[], &proxy);
    let r = p.pedir(&inicializar());
    let instrucoes = r["result"]["instructions"].as_str().unwrap();
    assert!(instrucoes.contains("PREPARA"), "{instrucoes}");
    p.enviar(&iniciado());
    let r = p.pedir(&mensagem(2, "tools/list", json!({})));
    assert_eq!(nomes(&r), nomes_esperados(Some(Perfil::Preparar)));
    assert!(nomes(&r).contains(&"emitir_nfse".to_string()));
    // leitura com a pasta de ensaio
    let r = p.pedir(&chamada(3, "listar_clientes", json!({})));
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(r["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("cliente-teste"));
    // o efeito vira pedido aguardando
    let r = p.pedir(&chamada(4, "emitir_nfse", pedido_por_referencia()));
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(
        r["result"]["structuredContent"]["estado"], "aguardando",
        "{r}"
    );
    assert_eq!(e.pedidos_aguardando(), 1);
    // nenhuma ferramenta confirma: a pessoa o faz pelo programa
    let r = p.pedir(&chamada(5, "confirmar_aguardando", json!({"id": "x"})));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    let (codigo, _, erro) = p.fechar();
    assert_eq!(codigo, Some(0), "{erro}");
    assert!(
        proxy.pedidos().is_empty(),
        "saiu trafego: {:?}",
        proxy.pedidos()
    );
}

#[test]
fn o_perfil_emitir_so_vale_quando_a_pessoa_o_escreve() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    // explicito: o agente emite direto (o proxy de teste recusa o envio, e o pedido NAO vira aguardando)
    let mut p = e.subir(&["--perfil", "emitir"], &proxy);
    let r = p.pedir(&inicializar());
    assert!(
        r["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("emite direto"),
        "{r}"
    );
    let r = p.pedir(&mensagem(2, "tools/list", json!({})));
    assert_eq!(nomes(&r), nomes_esperados(Some(Perfil::Emitir)));
    let r = p.pedir(&chamada(3, "emitir_nfse", pedido_por_referencia()));
    assert_ne!(
        r["result"]["structuredContent"]["estado"], "aguardando",
        "{r}"
    );
    assert_eq!(e.pedidos_aguardando(), 0);
    assert_eq!(p.fechar().0, Some(0));
    let pedidos = proxy.pedidos();
    // o emissor tenta mais de uma vez; tudo foi so' ao proxy de teste, que nunca repassa
    assert!(
        !pedidos.is_empty(),
        "o envio deveria ter ido ao proxy de teste"
    );
    assert!(
        pedidos.iter().all(|p| p.starts_with("CONNECT sefin.")),
        "{pedidos:?}"
    );
}

#[test]
fn leitura_nao_grava_cadastro_nem_emite() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    let mut p = e.subir(&["--perfil", "leitura"], &proxy);
    p.pedir(&inicializar());
    let r = p.pedir(&mensagem(1, "tools/list", json!({})));
    assert_eq!(nomes(&r), nomes_esperados(Some(Perfil::Leitura)));
    for (i, (nome, args)) in [
        ("emitir_nfse", pedido_por_referencia()),
        (
            "gravar_cliente",
            json!({"apelido": "x", "documento": "11222333000181", "nome": "X"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let r = p.pedir(&chamada(10 + i as u64, nome, args));
        assert_eq!(r["result"]["isError"], true, "{r}");
        assert!(
            r["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("so' le"),
            "{r}"
        );
    }
    assert_eq!(e.pedidos_aguardando(), 0);
    assert_eq!(p.fechar().0, Some(0));
    assert!(proxy.pedidos().is_empty());
    // a recusa por perfil ficou na trilha, com o transporte
    let t = e.trilha();
    assert!(
        t.iter().any(|l| l["acao"] == "emitir_nfse"
            && l["resultado"] == "recusado"
            && l["codigo"] == "perfil"
            && l["transporte"] == "stdio"
            && l["perfil"] == "leitura"),
        "{t:?}"
    );
}

#[test]
fn nenhuma_ferramenta_de_decisao_aparece_no_stdio_em_perfil_algum() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    for perfil in ["leitura", "preparar", "emitir"] {
        let mut p = e.subir(&["--perfil", perfil], &proxy);
        // tanto na revisao anterior quanto na moderna
        p.pedir(&inicializar());
        let anterior = p.pedir(&mensagem(1, "tools/list", json!({})));
        let moderna = p.pedir(&moderna(2, "tools/list", json!({}), "Decisor"));
        assert_eq!(nomes(&anterior), nomes(&moderna), "{perfil}");
        let listadas = nomes(&moderna);
        assert!(!listadas.is_empty(), "{perfil}");
        for nome in &listadas {
            let f = rustnf_cli::mcp::buscar(nome).unwrap();
            assert_ne!(f.classe, Classe::Decisao, "{perfil}: {nome}");
            for proibido in ["confirmar", "recusar", "trilha"] {
                assert!(!nome.contains(proibido), "{perfil}: {nome}");
            }
        }
        for nome in [
            "confirmar_aguardando",
            "recusar_aguardando",
            "ler_trilha",
            "trilha",
        ] {
            let r = p.pedir(&chamada(3, nome, json!({"id": "x"})));
            assert_eq!(r["error"]["code"], -32602, "{perfil} {nome}: {r}");
        }
        assert_eq!(p.fechar().0, Some(0));
    }
}

// ------------------------------------------------------------------------------------------------------ trilha

#[test]
fn a_trilha_guarda_o_transporte_e_o_solicitante_do_initialize() {
    let proxy = proxy_de_teste();
    let e = ensaio(true);
    let mut p = e.subir(&[], &proxy);
    p.pedir(&inicializar());
    p.enviar(&iniciado());
    // gravar cadastro vai a trilha (pedido e resultado); o cliente e' o do initialize
    let r = p.pedir(&chamada(
        2,
        "gravar_cliente",
        json!({"apelido": "novo", "documento": "11222333000181", "nome": "Empresa Ficticia"}),
    ));
    assert_eq!(r["result"]["isError"], false, "{r}");
    // o `_meta` da propria mensagem, quando vem, vale mais que o initialize
    let r = p.pedir(&moderna(
        3,
        "tools/call",
        json!({"name": "gravar_cliente", "arguments":
            {"apelido": "outro", "documento": "52998224725", "nome": "Pessoa Ficticia"}}),
        "OutroCliente",
    ));
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(p.fechar().0, Some(0));
    let t = e.trilha();
    let do_initialize = |l: &&Value| l["acao"] == "gravar_cliente" && l["alvo"] == "novo";
    let primeira: Vec<&Value> = t.iter().filter(do_initialize).collect();
    assert_eq!(primeira.len(), 2, "{t:?}");
    for l in primeira {
        assert_eq!(l["face"], "mcp");
        assert_eq!(l["transporte"], "stdio");
        assert_eq!(l["perfil"], "preparar");
        assert_eq!(l["solicitante"]["nome"], "ClienteStdio 1.2");
        assert_eq!(l["solicitante"]["declarado"], true);
    }
    let segunda: Vec<&Value> = t.iter().filter(|l| l["alvo"] == "outro").collect();
    assert_eq!(segunda.len(), 2, "{t:?}");
    assert!(segunda
        .iter()
        .all(|l| l["solicitante"]["nome"] == "OutroCliente 9.0" && l["transporte"] == "stdio"));
}
