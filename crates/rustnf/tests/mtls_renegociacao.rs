// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cliente HTTPS com o A1 contra um servidor TLS de verdade, que faz o que o IIS da Sefin Nacional e de algumas
//! SEFAZ faz: TLS 1.2 SEM pedir o certificado no handshake; le o pedido HTTP; ai RENEGOCIA pedindo o certificado do
//! cliente; so' entao responde. E' o que uma troca de versao do OpenSSL embutido pode quebrar sem nenhum outro teste
//! acusar.
//!
//! O servidor e' o `openssl s_server`: o teste espera o pedido ecoado, digita `R` (renegocia pedindo o certificado),
//! espera o `read certificate verify` do `-state` (so' existe quando o cliente mandou o certificado E provou a chave)
//! e digita a resposta HTTP. O programa vem de `RUSTNF_OPENSSL` ou, fora do Windows, do PATH (o `openssl.exe` nativo
//! do Windows trava com a entrada em pipe; o do Git, em `usr/bin`, serve). Sem ele o teste avisa e PULA;
//! `RUSTNF_EXIGIR_OPENSSL=1`, como na CI, transforma o pulo em falha.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use chrono::Utc;
use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::x509::extension::{
    BasicConstraints, ExtendedKeyUsage, KeyUsage, SubjectAlternativeName,
};
use openssl::x509::{X509Builder, X509Name, X509NameBuilder, X509};
use rustnf::assinatura::cert_a1::{self, Certificado};

const PRAZO: Duration = Duration::from_secs(20);

fn chave() -> PKey<Private> {
    PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap()
}

fn nome(cn: &str) -> X509Name {
    let mut n = X509NameBuilder::new().unwrap();
    n.append_entry_by_text("CN", cn).unwrap();
    n.build()
}

/// Certificado de dois dias, ainda sem extensao e sem assinatura.
fn rascunho(serie: u32, titular: &str, emissor: &str, chave: &PKey<Private>) -> X509Builder {
    let mut b = X509Builder::new().unwrap();
    b.set_version(2).unwrap();
    let serie = BigNum::from_u32(serie).unwrap().to_asn1_integer().unwrap();
    b.set_serial_number(&serie).unwrap();
    b.set_subject_name(&nome(titular)).unwrap();
    b.set_issuer_name(&nome(emissor)).unwrap();
    b.set_pubkey(chave).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap())
        .unwrap();
    b
}

/// CA de teste e o certificado do servidor para 127.0.0.1.
fn ca_e_servidor() -> (X509, X509, PKey<Private>) {
    let (chave_ca, chave_srv) = (chave(), chave());
    let mut b = rascunho(1, "CA de teste", "CA de teste", &chave_ca);
    b.append_extension(BasicConstraints::new().critical().ca().build().unwrap())
        .unwrap();
    b.append_extension(KeyUsage::new().critical().key_cert_sign().build().unwrap())
        .unwrap();
    b.sign(&chave_ca, MessageDigest::sha256()).unwrap();
    let ca = b.build();

    let mut b = rascunho(2, "127.0.0.1", "CA de teste", &chave_srv);
    b.append_extension(ExtendedKeyUsage::new().server_auth().build().unwrap())
        .unwrap();
    let san = SubjectAlternativeName::new()
        .ip("127.0.0.1")
        .build(&b.x509v3_context(Some(&ca), None))
        .unwrap();
    b.append_extension(san).unwrap();
    b.sign(&chave_ca, MessageDigest::sha256()).unwrap();
    (ca, b.build(), chave_srv)
}

fn a1() -> Certificado {
    let pfx = cert_a1::gerar_teste(
        "11222333000181",
        "OFICINA TESTE",
        "teste",
        365,
        true,
        false,
        Utc::now(),
    )
    .unwrap();
    cert_a1::carregar(&pfx, "teste").unwrap()
}

fn programa() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTNF_OPENSSL").map(PathBuf::from) {
        assert!(p.is_file(), "RUSTNF_OPENSSL nao aponta para um arquivo");
        return Some(p);
    }
    if cfg!(windows) {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("openssl"))
        .find(|p| p.is_file())
}

/// O `openssl s_server` no ar; o processo e a pasta temporaria somem no Drop.
struct Servidor {
    filho: Child,
    entrada: ChildStdin,
    linhas: Receiver<String>,
    pasta: PathBuf,
    porta: u16,
    ca_pem: Vec<u8>,
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
        let _ = std::fs::remove_dir_all(&self.pasta);
    }
}

impl Servidor {
    /// `None` = sem o programa `openssl` nesta maquina (o teste pula).
    fn subir(cert: &Certificado, opcoes: &[&str]) -> Option<Servidor> {
        static SERIE: AtomicU32 = AtomicU32::new(0);
        let Some(programa) = programa() else {
            assert!(
                std::env::var("RUSTNF_EXIGIR_OPENSSL").as_deref() != Ok("1"),
                "RUSTNF_EXIGIR_OPENSSL=1 e nao achei o openssl"
            );
            eprintln!("PULADO: sem o programa openssl (RUSTNF_OPENSSL ou PATH)");
            return None;
        };
        let (ca, srv, chave) = ca_e_servidor();
        let pasta = std::env::temp_dir().join(format!(
            "rustnf_mtls_{}_{}",
            std::process::id(),
            SERIE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&pasta).unwrap();
        let gravar = |arquivo: &str, conteudo: &[u8]| {
            let p = pasta.join(arquivo);
            std::fs::write(&p, conteudo).unwrap();
            p
        };
        let p_srv = gravar("srv.pem", &srv.to_pem().unwrap());
        let p_chave = gravar("srv.key", &chave.private_key_to_pem_pkcs8().unwrap());
        let p_a1 = gravar("a1.pem", cert.pem_certificados().as_bytes());
        let porta = porta_livre();
        let arg = |p: &Path| p.to_string_lossy().into_owned();
        let mut filho = Command::new(programa)
            .args(["s_server", "-state", "-crlf"])
            .args(opcoes)
            .args(["-accept", &format!("127.0.0.1:{porta}")])
            .args(["-cert", &arg(&p_srv), "-key", &arg(&p_chave)])
            .args(["-CAfile", &arg(&p_a1)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, linhas) = std::sync::mpsc::channel();
        ler_linhas(filho.stdout.take().unwrap(), tx.clone());
        ler_linhas(filho.stderr.take().unwrap(), tx);
        let entrada = filho.stdin.take().unwrap();
        let s = Servidor {
            filho,
            entrada,
            linhas,
            pasta,
            porta,
            ca_pem: ca.to_pem().unwrap(),
        };
        assert!(s.esperar("ACCEPT"), "o s_server nao subiu");
        Some(s)
    }

    /// O servidor do roteiro do IIS. `-no_resumption_on_reneg`: a renegociacao completa; a abreviada retoma a sessao e
    /// nao pede o certificado.
    fn iis(cert: &Certificado) -> Option<Servidor> {
        Servidor::subir(cert, &["-tls1_2", "-no_resumption_on_reneg"])
    }

    fn url(&self, caminho: &str) -> String {
        format!("https://127.0.0.1:{}{caminho}", self.porta)
    }

    /// Consome a saida do servidor ate' uma linha com `texto`.
    fn esperar(&self, texto: &str) -> bool {
        let ate = Instant::now() + PRAZO / 2;
        while let Some(falta) = ate.checked_duration_since(Instant::now()) {
            match self.linhas.recv_timeout(falta) {
                Ok(l) if l.contains(texto) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    fn digitar(&mut self, texto: &str) {
        self.entrada.write_all(texto.as_bytes()).unwrap();
        self.entrada.flush().unwrap();
    }

    /// Pedido lido, renegocia pedindo o certificado, responde. `true` = o cliente mandou o A1 e provou a chave.
    fn renegociar_e_responder(&mut self) -> bool {
        // a linha do pedido ecoada; as do `-state` nao tem "HTTP/1.1"
        if !self.esperar(" HTTP/1.1") {
            return false;
        }
        self.digitar("R\n");
        let mandou = self.esperar("read certificate verify");
        self.digitar("HTTP/1.1 200 OK\nContent-Length: 11\nConnection: close\n\nrenegociado");
        mandou
    }
}

fn porta_livre() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn ler_linhas(r: impl Read + Send + 'static, tx: Sender<String>) {
    std::thread::spawn(move || {
        for l in BufReader::new(r).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
}

/// O pedido do cliente enquanto o servidor faz o roteiro do IIS: (resposta, o A1 chegou?).
async fn na_renegociacao<R: Send + 'static>(
    mut s: Servidor,
    pedido: impl std::future::Future<Output = R> + Send + 'static,
) -> (R, bool) {
    let pedido = tokio::spawn(pedido);
    let roteiro = tokio::task::spawn_blocking(move || (s.renegociar_e_responder(), s));
    let (mandou, s) = roteiro.await.unwrap();
    let r = pedido.await.unwrap();
    drop(s);
    (r, mandou)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sefin_pede_o_certificado_depois_do_get_e_recebe_o_a1() {
    use rustnf::nfse::sefin::{Transporte, TransporteHttps};
    let a1 = a1();
    let Some(s) = Servidor::iis(&a1) else { return };
    let t = TransporteHttps::novo(&a1, Some(&s.ca_pem), PRAZO, "rustnf-teste").unwrap();
    let url = s.url("/SefinNacional/nfse/123");
    let pedido = async move { t.enviar("GET", &url, None, "application/json").await };
    let (r, mandou) = na_renegociacao(s, pedido).await;
    assert_eq!(r, Ok((200, b"renegociado".to_vec())));
    assert!(mandou, "o servidor nao recebeu o A1 na renegociacao");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sefaz_pede_o_certificado_depois_do_post_e_recebe_o_a1() {
    use rustnf::nfe::sefaz::{Transporte, TransporteHttps};
    let a1 = a1();
    let Some(s) = Servidor::iis(&a1) else { return };
    let t = TransporteHttps::novo(&a1, Some(&s.ca_pem), PRAZO).unwrap();
    let url = s.url("/ws/NFeStatusServico4.asmx");
    let pedido = async move {
        t.enviar(&url, b"<soap/>".to_vec(), "application/soap+xml")
            .await
    };
    let (r, mandou) = na_renegociacao(s, pedido).await;
    assert_eq!(r, Ok((200, b"renegociado".to_vec())));
    assert!(mandou, "o servidor nao recebeu o A1 na renegociacao");
}

#[tokio::test]
async fn servidor_fora_das_raizes_e_recusado_com_a_causa() {
    use rustnf::nfse::sefin::{FalhaRede, Transporte, TransporteHttps};
    let a1 = a1();
    let Some(s) = Servidor::iis(&a1) else { return };
    let t = TransporteHttps::novo(&a1, None, PRAZO, "rustnf-teste").unwrap();
    match t.enviar("GET", &s.url("/"), None, "*/*").await {
        Err(FalhaRede::Tls(m)) => assert!(m.contains("servidor nao confiavel"), "{m}"),
        r => panic!("{r:?}"),
    }
}

/// No TLS 1.3 a recusa do certificado chega depois do handshake, como alerta: a frase sai do texto do OpenSSL.
#[tokio::test]
async fn certificado_recusado_no_tls_1_3_diz_que_foi_o_certificado() {
    use rustnf::nfse::sefin::{FalhaRede, Transporte, TransporteHttps};
    let (a1, outro) = (a1(), a1());
    let opcoes = ["-tls1_3", "-Verify", "1", "-verify_return_error"];
    // o servidor so' confia no `outro`
    let Some(s) = Servidor::subir(&outro, &opcoes) else {
        return;
    };
    let t = TransporteHttps::novo(&a1, Some(&s.ca_pem), PRAZO, "rustnf-teste").unwrap();
    match t.enviar("GET", &s.url("/"), None, "*/*").await {
        Err(FalhaRede::Tls(m)) => assert!(
            m.contains("nao aceitou o certificado do cliente") && m.contains("alert"),
            "{m}"
        ),
        r => panic!("{r:?}"),
    }
}
