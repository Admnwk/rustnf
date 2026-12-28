// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cliente HTTPS com certificado de cliente (mTLS) da Sefin Nacional (`nfse::sefin`) e da SEFAZ (`nfe::sefaz`).
//!
//! TLS pelo OpenSSL compilado dentro do binario (sem DLL, nada instalado), nao pelo rustls: os servidores IIS da Sefin
//! Nacional e de algumas SEFAZ so' pedem o certificado do cliente DEPOIS do pedido HTTP, por renegociacao TLS 1.2, e o
//! rustls nao renegocia (`rustls` manual, "TLS vulnerabilities": "rustls does not support renegotiation in TLSv1.2").
//! O TLS 1.3 vale sempre que o servidor aceitar; o minimo e' o 1.2.
//!
//! A chave do A1 fica so' na memoria do processo: nao vai para arquivo nem para o repositorio de chaves do sistema.
//! Confianca no servidor: as raizes da Mozilla (`webpki-root-certs`) mais as que o chamador passa (ICP-Brasil para a
//! SEFAZ) e a CA extra (servidor de teste local). Proxy: `HTTPS_PROXY` (ou `ALL_PROXY`) com tunel CONNECT e usuario e senha
//! opcionais na URL, e `NO_PROXY`. Uma conexao por pedido, sem redirecionamento (a credencial nao segue redirect).

use std::time::Duration;

use base64::Engine as _;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use openssl::pkey::PKey;
use openssl::ssl::{SslConnector, SslMethod, SslVersion};
use openssl::x509::store::X509StoreBuilder;
use openssl::x509::{X509VerifyResult, X509};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::assinatura::cert_a1::Certificado;

/// Tamanho maximo de uma resposta: um retorno de consulta com eventos passa de 1 MB, nunca de 16.
pub(crate) const LIMITE_RESPOSTA: usize = 16 * 1024 * 1024;

/// Tempo para abrir a conexao TCP (com o servidor ou com o proxy).
const TEMPO_CONEXAO: Duration = Duration::from_secs(10);

/// Dica que acompanha a falha de TLS: o que mais derruba mTLS em rede de empresa.
const DICA_INSPECAO: &str =
    "se a rede tem proxy ou antivirus que abre o HTTPS (inspecao SSL), ponha os enderecos \
                             fiscais na excecao";

/// Falha sem resposta HTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FalhaRede {
    /// Tempo esgotado.
    Tempo,
    /// Certificado recusado ou servidor nao confiavel.
    Tls(String),
    /// Conexao que nao abriu ou caiu.
    Rede(String),
}

impl std::fmt::Display for FalhaRede {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FalhaRede::Tempo => f.write_str("tempo esgotado"),
            FalhaRede::Tls(d) => write!(f, "TLS: {d}"),
            FalhaRede::Rede(d) => write!(f, "rede: {d}"),
        }
    }
}

/// O cliente mTLS: o A1 como identidade, as raizes de confianca e o proxy do ambiente.
pub(crate) struct ClienteMtls {
    conector: SslConnector,
    timeout: Duration,
    agente: String,
    proxy: Option<Proxy>,
    sem_proxy: Vec<String>,
}

/// Raizes em PEM (varios certificados) para [`ClienteMtls::novo`].
///
/// # Errors
///
/// Texto para a tela quando o PEM nao le ou nao traz nenhum certificado.
pub(crate) fn raizes_pem(pem: &[u8]) -> Result<Vec<X509>, String> {
    let v = X509::stack_from_pem(&crate::assinatura::pem::remontar_bytes(pem))
        .map_err(|_| "CA extra ilegivel".to_string())?;
    if v.is_empty() {
        return Err("CA extra ilegivel".to_string());
    }
    Ok(v)
}

impl ClienteMtls {
    /// O cliente com o A1, as raizes da Mozilla, mais `raizes` e mais a CA extra (`ca_pem`; so' espaco = nenhuma).
    ///
    /// # Errors
    ///
    /// Texto para a tela quando o certificado nao serve para TLS ou a CA extra nao le.
    pub(crate) fn novo(
        cert: &Certificado,
        ca_pem: Option<&[u8]>,
        raizes: &[X509],
        timeout: Duration,
        agente: &str,
    ) -> Result<Self, String> {
        let nao_serve = |_| "certificado A1 nao serve para TLS".to_string();
        let mut b = SslConnector::builder(SslMethod::tls_client()).map_err(nao_serve)?;
        b.set_min_proto_version(Some(SslVersion::TLS1_2))
            .map_err(nao_serve)?;
        let chave = cert.chave_pkcs8_pem();
        let chave = PKey::private_key_from_pem(chave.as_bytes()).map_err(nao_serve)?;
        let cadeia = X509::stack_from_pem(cert.pem_certificados().as_bytes()).map_err(nao_serve)?;
        let mut cadeia = cadeia.into_iter();
        let titular = cadeia
            .next()
            .ok_or_else(|| "certificado A1 nao serve para TLS".to_string())?;
        b.set_certificate(&titular).map_err(nao_serve)?;
        for c in cadeia {
            b.add_extra_chain_cert(c).map_err(nao_serve)?;
        }
        b.set_private_key(&chave).map_err(nao_serve)?;
        b.check_private_key().map_err(nao_serve)?;

        let ilegivel = |_| "raizes de confianca ilegiveis".to_string();
        let mut loja = X509StoreBuilder::new().map_err(ilegivel)?;
        for der in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
            // raiz que o OpenSSL nao le fica de fora: as outras continuam valendo
            if let Ok(c) = X509::from_der(der.as_ref()) {
                let _ = loja.add_cert(c);
            }
        }
        for c in raizes {
            loja.add_cert(c.clone()).map_err(ilegivel)?;
        }
        if let Some(ca) = ca_pem.filter(|ca| !ca.trim_ascii().is_empty()) {
            for c in raizes_pem(ca)? {
                loja.add_cert(c).map_err(ilegivel)?;
            }
        }
        b.set_cert_store(loja.build());

        let (proxy, sem_proxy) = proxy_do_ambiente(&|n| std::env::var(n).ok())?;
        Ok(ClienteMtls {
            conector: b.build(),
            timeout,
            agente: agente.to_string(),
            proxy,
            sem_proxy,
        })
    }

    /// Um pedido: `metodo` (GET ou POST) em `url` (so' https), com `cabecalhos` e `corpo`. Devolve o status e o corpo
    /// da resposta, ate' `LIMITE_RESPOSTA`. `Err` so' quando nao houve resposta HTTP.
    pub(crate) async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        cabecalhos: &[(&str, &str)],
        corpo: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        match tokio::time::timeout(
            self.timeout,
            self.enviar_sem_prazo(metodo, url, cabecalhos, corpo),
        )
        .await
        {
            Ok(r) => r,
            Err(_) => Err(FalhaRede::Tempo),
        }
    }

    async fn enviar_sem_prazo(
        &self,
        metodo: &str,
        url: &str,
        cabecalhos: &[(&str, &str)],
        corpo: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        let invalido = || FalhaRede::Rede("endereco invalido".into());
        let uri: hyper::Uri = url.parse().map_err(|_| invalido())?;
        let host = uri
            .host()
            .ok_or_else(invalido)?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let porta = uri.port_u16().unwrap_or(443);
        let autoridade = uri.authority().ok_or_else(invalido)?.as_str().to_string();
        let caminho = uri.path_and_query().map_or("/", |p| p.as_str()).to_string();
        let pedido = Pedido {
            metodo,
            caminho,
            autoridade,
            cabecalhos,
            corpo,
        };
        match uri.scheme_str() {
            Some("https") => {}
            // so' para um servidor na propria maquina, sem TLS e sem certificado (o mesmo limite do endereco base)
            Some("http") if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") => {
                return self.trocar(conectar(&host, porta).await?, pedido).await;
            }
            _ => {
                return Err(FalhaRede::Rede(
                    "so' https (http so' para 127.0.0.1 ou localhost)".into(),
                ))
            }
        }

        let tcp = match self
            .proxy
            .as_ref()
            .filter(|_| !sem_proxy(&self.sem_proxy, &host))
        {
            Some(p) => tunel(p, &host, porta).await?,
            None => conectar(&host, porta).await?,
        };

        let ssl = self
            .conector
            .configure()
            .and_then(|c| c.into_ssl(&host))
            .map_err(|_| FalhaRede::Tls("nao foi possivel preparar o TLS".into()))?;
        let mut tls = tokio_openssl::SslStream::new(ssl, tcp)
            .map_err(|_| FalhaRede::Tls("nao foi possivel preparar o TLS".into()))?;
        if std::pin::Pin::new(&mut tls).connect().await.is_err() {
            let v = tls.ssl().verify_result();
            return Err(FalhaRede::Tls(if v == X509VerifyResult::OK {
                format!("o servidor recusou a conexao segura; {DICA_INSPECAO}")
            } else {
                format!(
                    "servidor nao confiavel ({}); {DICA_INSPECAO}",
                    v.error_string()
                )
            }));
        }

        self.trocar(tls, pedido).await
    }

    /// O pedido HTTP/1.1 sobre a conexao aberta (com ou sem TLS) e a resposta, ate' `LIMITE_RESPOSTA`.
    async fn trocar<S>(&self, fluxo: S, p: Pedido<'_>) -> Result<(u16, Vec<u8>), FalhaRede>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let invalido = || FalhaRede::Rede("endereco invalido".into());
        let (mut envio, conexao) = hyper::client::conn::http1::handshake(TokioIo::new(fluxo))
            .await
            .map_err(|_| FalhaRede::Rede("falha de transporte".into()))?;
        let conduzir = tokio::spawn(async move {
            let _ = conexao.await;
        });
        let mut pedido = hyper::Request::builder()
            .method(p.metodo)
            .uri(p.caminho)
            .header(hyper::header::HOST, p.autoridade)
            .header(hyper::header::USER_AGENT, &self.agente)
            .header(hyper::header::CONNECTION, "close");
        for (n, v) in p.cabecalhos {
            pedido = pedido.header(*n, *v);
        }
        let pedido = pedido
            .body(Full::new(Bytes::from(p.corpo.unwrap_or_default())))
            .map_err(|_| invalido())?;
        let resultado = async {
            let mut resp = envio.send_request(pedido).await.map_err(|e| {
                // no TLS 1.3 a recusa do certificado do cliente chega depois do handshake, como alerta na leitura
                if let Some(alerta) = alerta_tls(&e) {
                    return FalhaRede::Tls(format!(
                        "o servidor nao aceitou o certificado do cliente ({alerta})"
                    ));
                }
                FalhaRede::Rede(if e.is_incomplete_message() || e.is_canceled() {
                    // o caso do certificado recusado na renegociacao, e o do proxy que corta a conexao
                    format!("o servidor fechou a conexao sem responder (certificado nao aceito?); {DICA_INSPECAO}")
                } else {
                    "falha de transporte".into()
                })
            })?;
            let st = resp.status().as_u16();
            let mut b = Vec::new();
            while let Some(parte) = resp.body_mut().frame().await {
                let parte = parte.map_err(|_| FalhaRede::Rede("corpo interrompido".into()))?;
                if let Ok(dados) = parte.into_data() {
                    if b.len() + dados.len() > LIMITE_RESPOSTA {
                        return Err(FalhaRede::Rede("resposta grande demais".into()));
                    }
                    b.extend_from_slice(&dados);
                }
            }
            Ok((st, b))
        }
        .await;
        conduzir.abort();
        resultado
    }
}

/// O que vai na linha e nos cabecalhos do pedido.
struct Pedido<'a> {
    metodo: &'a str,
    caminho: String,
    autoridade: String,
    cabecalhos: &'a [(&'a str, &'a str)],
    corpo: Option<Vec<u8>>,
}

/// O alerta TLS que o servidor mandou, quando a falha do pedido e' um (por exemplo, "tlsv1 alert unknown ca").
fn alerta_tls(e: &(dyn std::error::Error + 'static)) -> Option<String> {
    let mut atual = Some(e);
    while let Some(x) = atual {
        if let Some(s) = x.downcast_ref::<openssl::ssl::Error>() {
            let motivo = s
                .ssl_error()
                .and_then(|p| p.errors().iter().find_map(|r| r.reason()))
                .unwrap_or("");
            if motivo.contains("alert") {
                return Some(motivo.to_string());
            }
        }
        // o `source()` do `io::Error` pula o erro guardado dentro dele: desce pelo `get_ref()`
        atual = match x
            .downcast_ref::<std::io::Error>()
            .and_then(|io| io.get_ref())
        {
            Some(dentro) => Some(dentro as &(dyn std::error::Error + 'static)),
            None => x.source(),
        };
    }
    None
}

async fn conectar(host: &str, porta: u16) -> Result<TcpStream, FalhaRede> {
    match tokio::time::timeout(TEMPO_CONEXAO, TcpStream::connect((host, porta))).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(_)) => Err(FalhaRede::Rede("sem conexao".into())),
        Err(_) => Err(FalhaRede::Tempo),
    }
}

/// Proxy HTTP do ambiente (tunel CONNECT). O `Debug` nao mostra a credencial.
#[derive(Clone, PartialEq, Eq)]
struct Proxy {
    host: String,
    porta: u16,
    /// `Proxy-Authorization` pronto (Basic), quando a URL traz usuario.
    autorizacao: Option<String>,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proxy")
            .field("host", &self.host)
            .field("porta", &self.porta)
            .field("autorizacao", &self.autorizacao.as_ref().map(|_| "***"))
            .finish()
    }
}

/// `HTTPS_PROXY`/`https_proxy`, senao `ALL_PROXY`/`all_proxy`; e a lista do `NO_PROXY`/`no_proxy`.
fn proxy_do_ambiente(
    var: &dyn Fn(&str) -> Option<String>,
) -> Result<(Option<Proxy>, Vec<String>), String> {
    let primeiro = |nomes: &[&str]| {
        nomes.iter().find_map(|n| {
            var(n)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
    };
    let proxy = match primeiro(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]) {
        Some(u) => Some(ler_proxy(&u)?),
        None => None,
    };
    let sem = primeiro(&["NO_PROXY", "no_proxy"])
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok((proxy, sem))
}

/// `http://usuario:senha@host:porta`, `http://host:porta` ou `host:porta` (sem porta = 80). Proxy `https://` nao.
fn ler_proxy(url: &str) -> Result<Proxy, String> {
    let ruim = || "proxy invalido em HTTPS_PROXY (use http://host:porta)".to_string();
    let resto =
        match url.split_once("://") {
            Some((esquema, r)) if esquema.eq_ignore_ascii_case("http") => r,
            Some(_) => return Err(
                "proxy invalido em HTTPS_PROXY: so' proxy http:// (o TLS vai por dentro do tunel)"
                    .into(),
            ),
            None => url,
        };
    let resto = resto.split('/').next().unwrap_or("");
    let (credencial, endereco) = match resto.rsplit_once('@') {
        Some((c, e)) => (Some(c), e),
        None => (None, resto),
    };
    // `[::1]:3128` (IPv6 entre colchetes) ou `host:porta`
    let (host, porta) = match endereco.strip_prefix('[') {
        Some(r) => {
            let (h, depois) = r.split_once(']').ok_or_else(ruim)?;
            match depois.strip_prefix(':') {
                Some(p) => (h, p.parse::<u16>().map_err(|_| ruim())?),
                None if depois.is_empty() => (h, 80),
                None => return Err(ruim()),
            }
        }
        None => match endereco.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().map_err(|_| ruim())?),
            None => (endereco, 80),
        },
    };
    if host.is_empty() {
        return Err(ruim());
    }
    let autorizacao = credencial.map(|c| {
        let (u, s) = c.split_once(':').unwrap_or((c, ""));
        let par = format!("{}:{}", decodificar(u), decodificar(s));
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(par)
        )
    });
    Ok(Proxy {
        host: host.to_string(),
        porta,
        autorizacao,
    })
}

/// `%XX` da URL do proxy (usuario e senha com `@`, `:`...).
fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(x) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                v.push(x);
                i += 3;
                continue;
            }
        }
        v.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// O host esta no `NO_PROXY`? `*` = todos; `exemplo.gov.br` vale para ele e para os subdominios.
fn sem_proxy(lista: &[String], host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    lista
        .iter()
        .any(|e| e == "*" || h == *e || h.ends_with(&format!(".{e}")))
}

/// Abre o tunel CONNECT pelo proxy ate' `host:porta`.
async fn tunel(p: &Proxy, host: &str, porta: u16) -> Result<TcpStream, FalhaRede> {
    let mut s = conectar(&p.host, p.porta)
        .await
        .map_err(|_| FalhaRede::Rede("sem conexao com o proxy de HTTPS_PROXY".into()))?;
    let alvo = if host.contains(':') {
        format!("[{host}]:{porta}")
    } else {
        format!("{host}:{porta}")
    };
    let mut pedido = format!("CONNECT {alvo} HTTP/1.1\r\nHost: {alvo}\r\n");
    if let Some(a) = &p.autorizacao {
        pedido.push_str(&format!("Proxy-Authorization: {a}\r\n"));
    }
    pedido.push_str("\r\n");
    let caiu = |_| FalhaRede::Rede("o proxy fechou a conexao".into());
    s.write_all(pedido.as_bytes()).await.map_err(caiu)?;
    let mut lido = Vec::new();
    let mut pedaco = [0u8; 512];
    while !lido.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut pedaco).await.map_err(caiu)?;
        if n == 0 || lido.len() > 16 * 1024 {
            return Err(FalhaRede::Rede("o proxy fechou a conexao".into()));
        }
        lido.extend_from_slice(&pedaco[..n]);
    }
    let codigo = std::str::from_utf8(&lido)
        .ok()
        .and_then(|t| t.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    match codigo {
        200..=299 => Ok(s),
        407 => Err(FalhaRede::Rede(
            "o proxy pede usuario e senha (HTTPS_PROXY=http://usuario:senha@host:porta; NTLM/Kerberos nao)".into(),
        )),
        c => Err(FalhaRede::Rede(format!("o proxy recusou o tunel (HTTP {c})"))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    /// P3 (varredura de 15/12): o `Debug` do proxy nao mostra a credencial.
    #[test]
    fn debug_do_proxy_sem_credencial() {
        let p = Proxy {
            host: "proxy".into(),
            porta: 3128,
            autorizacao: Some("Basic dXN1YXJpbzpzZW5oYQ==".into()),
        };
        let texto = format!("{p:?}");
        assert!(!texto.contains("dXN1"), "{texto}");
        assert!(texto.contains("***"), "{texto}");
    }

    fn amb(pares: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |n| {
            pares
                .iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn sem_variavel_nao_ha_proxy() {
        assert_eq!(proxy_do_ambiente(&amb(&[])).unwrap(), (None, vec![]));
    }

    #[test]
    fn proxy_com_usuario_senha_e_porta() {
        let (p, _) =
            proxy_do_ambiente(&amb(&[("HTTPS_PROXY", "http://ana:s%40nha@10.0.0.1:3128")]))
                .unwrap();
        let p = p.unwrap();
        assert_eq!((p.host.as_str(), p.porta), ("10.0.0.1", 3128));
        let esperado = base64::engine::general_purpose::STANDARD.encode("ana:s@nha");
        assert_eq!(p.autorizacao.unwrap(), format!("Basic {esperado}"));
    }

    #[test]
    fn proxy_sem_esquema_e_sem_porta() {
        let p = ler_proxy("proxy.empresa").unwrap();
        assert_eq!(
            (p.host.as_str(), p.porta, p.autorizacao),
            ("proxy.empresa", 80, None)
        );
        assert_eq!(ler_proxy("proxy:8080/").unwrap().porta, 8080);
    }

    #[test]
    fn proxy_https_e_porta_ruim_sao_recusados() {
        assert!(ler_proxy("https://proxy:443").is_err());
        assert!(ler_proxy("http://proxy:porta").is_err());
        assert!(ler_proxy(":8080").is_err());
    }

    #[test]
    fn all_proxy_vale_sem_https_proxy_e_https_proxy_ganha() {
        let (p, _) = proxy_do_ambiente(&amb(&[("ALL_PROXY", "http://a:1")])).unwrap();
        assert_eq!(p.unwrap().host, "a");
        let (p, _) = proxy_do_ambiente(&amb(&[
            ("ALL_PROXY", "http://a:1"),
            ("HTTPS_PROXY", "http://b:2"),
        ]))
        .unwrap();
        assert_eq!(p.unwrap().host, "b");
    }

    #[test]
    fn no_proxy_casa_o_dominio_e_os_subdominios() {
        let (_, l) = proxy_do_ambiente(&amb(&[("NO_PROXY", " .gov.br, localhost ,")])).unwrap();
        assert!(sem_proxy(&l, "sefin.nfse.gov.br"));
        assert!(sem_proxy(&l, "LOCALHOST"));
        assert!(!sem_proxy(&l, "gov.br.exemplo.com"));
        assert!(sem_proxy(&["*".into()], "qualquer"));
    }

    #[test]
    fn decodifica_o_percentual_e_deixa_o_resto() {
        assert_eq!(decodificar("a%3Ab%40c"), "a:b@c");
        assert_eq!(decodificar("100%"), "100%");
        assert_eq!(decodificar("%zz"), "%zz");
    }
}
