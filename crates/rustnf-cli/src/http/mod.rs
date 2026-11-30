// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! API HTTP (`rustnf serve`): rotas JSON, MCP em `POST /mcp`, teto de corpo, tempo limite, validacao de `Origin`,
//! sem CORS. As rotas de emissao so' existem quando o servidor sobe com emissao e token.

pub mod auth;
mod cadastros;
pub mod nfce;
pub mod nfe;
pub mod nfe_recebidas;
pub mod recebidas;
mod rotas;
mod rotas_nfce;
mod rotas_nfe;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{CONTENT_TYPE, ORIGIN};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use rustnf::reforma::aliquotas::Publicadas;
use rustnf_app::atualizacao::{self, Pedido as PedidoAtualizacao};
use rustnf_app::cadastros::referencias::{self, Usados};
use rustnf_app::cadastros::{Cliente, Servico};
use rustnf_app::config::Emitente;
use rustnf_app::eventos;
use rustnf_app::notas::Notas;
use rustnf_app::pedido;
use serde_json::{json, Value};

pub use auth::Token;
pub use nfce::ServidorNfce;
pub use nfe::ServidorNfe;

use crate::emissao::Emissor;
use crate::erro::Erro;
use crate::nucleo::{PedidoCancelamento, PedidoEvento};

/// Ajustes do servidor.
#[derive(Debug, Clone)]
pub struct Config {
    /// Teto do corpo da requisicao, em bytes.
    pub limite_corpo: usize,
    /// Tempo limite de cada requisicao.
    pub tempo_limite: Duration,
    /// Origens extras aceitas no cabecalho `Origin`, alem de `localhost`, `127.0.0.1` e `[::1]`.
    pub origens_permitidas: Vec<String>,
    /// Folga do relogio, em segundos, para o `dhEmi` quando o pedido nao traz.
    pub folga_relogio: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            limite_corpo: 1024 * 1024,
            tempo_limite: Duration::from_secs(60),
            origens_permitidas: Vec::new(),
            folga_relogio: 60,
        }
    }
}

/// Emissor e token: so' existem juntos.
pub struct Emissao {
    /// Fala com a Sefin Nacional.
    pub emissor: Arc<dyn Emissor>,
    /// Token das rotas de emissao.
    pub token: Token,
}

/// O que as rotas compartilham.
pub struct Estado {
    /// Ajustes.
    pub config: Config,
    /// Presente so' com `--permitir-emissao`.
    pub emissao: Option<Emissao>,
    /// As `[[aliquotas]]` da configuracao: valem na previa quando o pedido nao traz `publicadas`.
    pub aliquotas: Publicadas,
    /// O `[emitente]` da configuracao: completa o pedido da DPS so' nos campos que ele nao traz.
    pub emitente: Emitente,
    /// A pasta de notas da configuracao: numera a DPS, guarda a nota autorizada e marca a cancelada.
    pub notas: Option<Notas>,
    /// A NF-e (modelo 55): as rotas de `/nfe/` e as ferramentas `*_nfe` do MCP.
    pub nfe: ServidorNfe,
    /// A NFC-e (modelo 65): as rotas de `/nfce/` e as ferramentas `*_nfce` do MCP.
    pub nfce: ServidorNfce,
    /// Uma emissao por vez: o numero da DPS so' avanca quando a nota e' autorizada, entao duas emissoes
    /// simultaneas pegariam o mesmo numero.
    fila: tokio::sync::Mutex<()>,
}

impl Estado {
    fn novo(config: Config, emissao: Option<Emissao>) -> Self {
        Self {
            config,
            emissao,
            aliquotas: Publicadas::new(),
            emitente: Emitente::default(),
            notas: None,
            nfe: ServidorNfe::sem_emissao(
                rustnf_app::config::Config::default(),
                None,
                "o servidor nao foi iniciado com a configuracao da NF-e ([nfe] e [notas] no arquivo de configuracao)",
            ),
            nfce: ServidorNfce::sem_emissao(
                &rustnf_app::config::Config::default(),
                None,
                "o servidor nao foi iniciado com a configuracao da NFC-e ([nfe] e [notas] no arquivo de configuracao)",
            ),
            fila: tokio::sync::Mutex::new(()),
        }
    }

    /// Servidor sem emissao: so' calculo, conferencia, montagem, DANFSe e MCP de leitura.
    #[must_use]
    pub fn somente_leitura(config: Config) -> Self {
        Self::novo(config, None)
    }

    /// Servidor com emissao, consulta e cancelamento, protegidos pelo token.
    #[must_use]
    pub fn com_emissao(config: Config, emissor: Arc<dyn Emissor>, token: Token) -> Self {
        Self::novo(config, Some(Emissao { emissor, token }))
    }

    /// Com as aliquotas publicadas da configuracao.
    #[must_use]
    pub fn com_aliquotas(mut self, aliquotas: Publicadas) -> Self {
        self.aliquotas = aliquotas;
        self
    }

    /// Com o emitente da configuracao.
    #[must_use]
    pub fn com_emitente(mut self, emitente: Emitente) -> Self {
        self.emitente = emitente;
        self
    }

    /// Com a pasta de notas da configuracao (`None` = nao guardar).
    #[must_use]
    pub fn com_notas(mut self, notas: Option<Notas>) -> Self {
        self.notas = notas;
        self
    }

    /// Com a NF-e do servidor (configuracao, pasta de notas e, com emissao, o cliente da SEFAZ).
    #[must_use]
    pub fn com_nfe(mut self, nfe: ServidorNfe) -> Self {
        self.nfe = nfe;
        self
    }

    /// Com a NFC-e do servidor (configuracao, pasta `nfce/`, o QR Code e, com emissao, o cliente da SEFAZ).
    #[must_use]
    pub fn com_nfce(mut self, nfce: ServidorNfce) -> Self {
        self.nfce = nfce;
        self
    }

    /// A pasta de notas do servidor, onde moram os cadastros.
    pub(crate) fn pasta_dos_cadastros(&self) -> Option<&std::path::Path> {
        self.notas.as_ref().map(Notas::pasta)
    }

    /// Resolve `cliente` e `servico` do pedido da NFS-e pelos cadastros da pasta de notas do servidor.
    ///
    /// # Errors
    ///
    /// Como [`referencias::resolver_nfse`].
    pub(crate) fn resolver_cadastros(&self, pedido: &mut Value) -> Result<Usados, Erro> {
        referencias::resolver_nfse(pedido, self.pasta_dos_cadastros(), &self.emitente)
    }

    /// Como [`Estado::resolver_cadastros`] para quem so' confere ou monta a DPS (que nao envia nada): o cadastro
    /// tem dados de pessoas, entao o pedido que o usa so' passa com a emissao ligada e o Bearer, como as rotas de
    /// emissao; o pedido sem referencia segue aberto como sempre foi. `autenticado` diz se o Bearer conferiu.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoAutorizado`] sem o token; [`Erro::Entrada`] com o servidor sem emissao; os de
    /// [`referencias::resolver_para_conferir`].
    pub(crate) fn referencias_para_conferir_com(
        &self,
        autenticado: bool,
        pedido: &mut Value,
    ) -> Result<Usados, Erro> {
        if !referencias::tem_referencia(pedido) {
            return Ok(Usados::default());
        }
        if self.emissao.is_none() {
            return Err(Erro::Entrada(
                "cliente e servico por referencia so' funcionam com o servidor iniciado com emissao e o token: os cadastros tem dados de pessoas".into(),
            ));
        }
        if !autenticado {
            return Err(Erro::NaoAutorizado);
        }
        referencias::resolver_para_conferir(pedido, self.pasta_dos_cadastros(), &self.emitente)
    }

    /// [`Estado::referencias_para_conferir_com`] com o Bearer lido dos cabecalhos da requisicao.
    ///
    /// # Errors
    ///
    /// Os de [`Estado::referencias_para_conferir_com`].
    pub(crate) fn referencias_para_conferir(
        &self,
        cabecalhos: &axum::http::HeaderMap,
        pedido: &mut Value,
    ) -> Result<Usados, Erro> {
        self.referencias_para_conferir_com(self.autenticado(cabecalhos), pedido)
    }

    /// O Bearer da requisicao confere com o token do servidor?
    pub(crate) fn autenticado(&self, cabecalhos: &axum::http::HeaderMap) -> bool {
        self.emissao
            .as_ref()
            .is_some_and(|em| auth::bearer(cabecalhos).is_some_and(|t| em.token.confere(t)))
    }

    /// Resolve `cliente` do pedido da NF-e (`modelo` 55) ou da NFC-e (65) pelos cadastros da pasta de notas. Como a
    /// conferencia da DPS, so' passa com a emissao ligada e o Bearer: o cadastro tem dados de pessoas.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoAutorizado`] sem o token; [`Erro::Entrada`] com o servidor sem emissao; os de
    /// [`referencias::resolver_nfe`].
    pub(crate) fn cliente_da_nfe(
        &self,
        autenticado: bool,
        pedido: &mut Value,
        modelo: u8,
    ) -> Result<Usados, Erro> {
        if !referencias::tem_referencia_nfe(pedido) {
            return Ok(Usados::default());
        }
        if self.emissao.is_none() {
            return Err(Erro::Entrada(
                "cliente por referencia so' funciona com o servidor iniciado com emissao e o token: os cadastros tem dados de pessoas".into(),
            ));
        }
        if !autenticado {
            return Err(Erro::NaoAutorizado);
        }
        let config = if modelo == 65 {
            &self.nfce.config
        } else {
            &self.nfe.config
        };
        referencias::resolver_nfe(pedido, referencias::pasta_de(config), modelo)
    }

    /// Emite o `pedido` como a linha de comando: completa com o emitente, numera pela pasta de notas e guarda a
    /// nota autorizada.
    ///
    /// # Errors
    ///
    /// Como [`pedido::emitir_pedido`].
    pub(crate) async fn emitir(&self, em: &Emissao, pedido: Value) -> Result<Value, Erro> {
        let _vez = self.fila.lock().await;
        pedido::emitir_pedido(
            em.emissor.as_ref(),
            pedido,
            &self.emitente,
            self.config.folga_relogio,
            self.notas.as_ref(),
        )
        .await
    }

    /// Registra um evento que o contribuinte pede. Uma operacao com a Sefin por vez, como a emissao: o pedido de
    /// analise fiscal muda a pasta de notas.
    ///
    /// # Errors
    ///
    /// Como [`eventos::registrar_evento_pedido`].
    pub(crate) async fn registrar_evento(
        &self,
        em: &Emissao,
        p: &PedidoEvento,
    ) -> Result<Value, Erro> {
        let _vez = self.fila.lock().await;
        eventos::registrar_evento_pedido(
            em.emissor.as_ref(),
            &p.tipo,
            &p.chave,
            &p.motivo,
            &p.justificativa,
            self.notas.as_ref(),
        )
        .await
    }

    /// Confere na Sefin a situacao das notas da pasta. Uma operacao com a Sefin por vez, como a emissao, e uma
    /// consulta por vez dentro dela. Pode passar do tempo limite da requisicao: o que foi conferido ate la ja esta
    /// gravado, e um filtro (periodo, situacao) divide o trabalho.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o servidor nao tem pasta de notas; os de [`atualizacao::atualizar_pedido`].
    pub(crate) async fn atualizar(
        &self,
        em: &Emissao,
        p: &PedidoAtualizacao,
    ) -> Result<Value, Erro> {
        let notas = self.notas.as_ref().ok_or_else(|| {
            Erro::Entrada(
                "o servidor nao tem pasta de notas: configure [notas].pasta ou RUSTNF_NOTAS_PASTA"
                    .into(),
            )
        })?;
        let _vez = self.fila.lock().await;
        let relatorio = atualizacao::atualizar_pedido(em.emissor.as_ref(), notas, p).await?;
        Ok(relatorio.para_json())
    }

    /// Cancela a nota e, registrado o cancelamento, marca-a na pasta de notas.
    ///
    /// # Errors
    ///
    /// Como [`pedido::cancelar_pedido`].
    pub(crate) async fn cancelar(
        &self,
        em: &Emissao,
        p: &PedidoCancelamento,
    ) -> Result<Value, Erro> {
        pedido::cancelar_pedido(
            em.emissor.as_ref(),
            &p.chave,
            &p.motivo,
            &p.justificativa,
            self.notas.as_ref(),
        )
        .await
    }
}

/// Resposta JSON.
pub(crate) fn resposta_json(status: StatusCode, corpo: &Value) -> Response {
    (
        status,
        [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
        corpo.to_string(),
    )
        .into_response()
}

/// O roteador completo. Serve em memoria nos testes (`tower::ServiceExt::oneshot`) e, em producao, por
/// [`servir`](crate::cli::servir).
pub fn roteador(estado: Estado) -> Router {
    let estado = Arc::new(estado);
    let mut r = Router::new()
        .route("/health", get(rotas::health))
        .route("/calcular", post(rotas::calcular))
        .route("/dps/conferir", post(rotas::dps_conferir))
        .route("/dps/montar", post(rotas::dps_montar))
        .route("/danfse", post(rotas::danfse))
        .route("/mcp", post(rotas::mcp))
        .route("/nfe/conferir", post(rotas_nfe::conferir))
        .route("/nfe/montar", post(rotas_nfe::montar))
        .route("/nfe/danfe", post(rotas_nfe::danfe))
        .route("/nfce/danfce", post(rotas_nfce::danfce));
    if estado.emissao.is_some() {
        r = r
            .route("/nfe/emitir", post(rotas_nfe::emitir))
            .route("/nfe/epec", post(rotas_nfe::epec))
            .route("/nfe/cancelar", post(rotas_nfe::cancelar))
            .route("/nfe/corrigir", post(rotas_nfe::corrigir))
            .route("/nfe/inutilizar", post(rotas_nfe::inutilizar))
            .route("/nfe/status", get(rotas_nfe::status))
            .route("/nfe/pendentes", get(rotas_nfe::pendentes))
            .route("/nfe/pendentes/retomar", post(rotas_nfe::retomar))
            .route("/nfe/recebidas", get(rotas_nfe::recebidas_listar))
            .route("/nfe/recebidas/cursor", get(rotas_nfe::recebidas_cursor))
            .route(
                "/nfe/recebidas/sincronizar",
                post(rotas_nfe::recebidas_sincronizar),
            )
            .route("/nfe/recebidas/baixar", post(rotas_nfe::recebidas_baixar))
            .route(
                "/nfe/recebidas/manifestar",
                post(rotas_nfe::recebidas_manifestar),
            )
            .route("/nfe/{chave}", get(rotas_nfe::consultar))
            .route("/recebidas", get(recebidas::listar))
            .route("/recebidas/cursor", get(recebidas::cursor))
            .route("/recebidas/sincronizar", post(recebidas::sincronizar))
            .route("/recebidas/{chave}", get(recebidas::mostrar))
            .route("/nfce/emitir", post(rotas_nfce::emitir))
            .route("/nfce/cancelar", post(rotas_nfce::cancelar))
            .route("/nfce/status", get(rotas_nfce::status))
            .route("/nfce/pendentes", get(rotas_nfce::pendentes))
            .route("/nfce/pendentes/retomar", post(rotas_nfce::retomar))
            .route("/nfce/{chave}", get(rotas_nfce::consultar))
            .route("/clientes", get(cadastros::listar::<Cliente>))
            .route("/clientes/importar", post(cadastros::importar::<Cliente>))
            .route(
                "/clientes/{apelido}",
                get(cadastros::mostrar::<Cliente>)
                    .put(cadastros::gravar::<Cliente>)
                    .delete(cadastros::apagar::<Cliente>),
            )
            .route("/servicos", get(cadastros::listar::<Servico>))
            .route("/servicos/importar", post(cadastros::importar::<Servico>))
            .route(
                "/servicos/{codigo}",
                get(cadastros::mostrar::<Servico>)
                    .put(cadastros::gravar::<Servico>)
                    .delete(cadastros::apagar::<Servico>),
            )
            .route("/emitir", post(rotas::emitir))
            .route("/cancelar", post(rotas::cancelar))
            .route("/nfse/{chave}", get(rotas::consultar))
            .route("/dps/{id}", get(rotas::consultar_dps))
            .route(
                "/nfse/{chave}/eventos/{tipo}/{sequencia}",
                get(rotas::consultar_evento),
            )
            .route("/eventos", post(rotas::registrar_evento))
            .route("/notas/atualizar", post(rotas::atualizar));
    }
    r.fallback(rotas::nao_encontrado)
        .layer(middleware::from_fn_with_state(
            estado.clone(),
            limite_de_tempo,
        ))
        .layer(middleware::from_fn(padronizar_erro))
        .layer(middleware::from_fn_with_state(
            estado.clone(),
            validar_origem,
        ))
        .layer(middleware::from_fn(registrar))
        .with_state(estado)
}

/// Nome da rota para o registro: a chave de acesso e o Id da DPS nunca vao para o log.
fn rota_para_log(caminho: &str) -> &str {
    if caminho.starts_with("/nfse/") {
        "/nfse/{chave}"
    } else if rotas_nfe::e_consulta_de_nota(caminho) {
        "/nfe/{chave}"
    } else if recebidas::e_consulta_de_nota(caminho) {
        "/recebidas/{chave}"
    } else if rotas_nfce::e_consulta_de_nota(caminho) {
        "/nfce/{chave}"
    } else if cadastros::e_cadastro_nominal(caminho) {
        if caminho.starts_with("/clientes/") {
            "/clientes/{apelido}"
        } else {
            "/servicos/{codigo}"
        }
    } else if caminho.starts_with("/dps/") && !matches!(caminho, "/dps/conferir" | "/dps/montar") {
        "/dps/{id}"
    } else {
        caminho
    }
}

async fn registrar(req: Request, next: Next) -> Response {
    let metodo = req.method().clone();
    let caminho = rota_para_log(req.uri().path()).to_string();
    let resposta = next.run(req).await;
    eprintln!("{metodo} {caminho} {}", resposta.status().as_u16());
    resposta
}

async fn limite_de_tempo(State(e): State<Arc<Estado>>, req: Request, next: Next) -> Response {
    match tokio::time::timeout(e.config.tempo_limite, next.run(req)).await {
        Ok(r) => r,
        Err(_) => resposta_json(
            StatusCode::GATEWAY_TIMEOUT,
            &json!({"erro": {"codigo": "tempo_esgotado", "mensagem": "a requisicao passou do tempo limite"}}),
        ),
    }
}

/// Erro sem corpo JSON (404 de rota, 405 de metodo, 415 e afins do axum) vira o envelope unico.
async fn padronizar_erro(req: Request, next: Next) -> Response {
    let r = next.run(req).await;
    let status = r.status();
    if !(status.is_client_error() || status.is_server_error())
        || r.headers().contains_key(CONTENT_TYPE)
    {
        return r;
    }
    let (codigo, mensagem) = match status.as_u16() {
        404 => ("nao_encontrada", "rota inexistente"),
        405 => ("metodo_nao_permitido", "metodo nao permitido nesta rota"),
        408 | 504 => ("tempo_esgotado", "a requisicao passou do tempo limite"),
        413 => ("corpo_grande", "corpo maior que o limite"),
        415 => ("tipo_nao_suportado", "tipo de conteudo nao suportado"),
        400..=499 => ("requisicao_invalida", "requisicao invalida"),
        _ => ("erro_interno", "falha interna do programa"),
    };
    let (mut partes, _) = r.into_parts();
    partes.headers.remove(axum::http::header::CONTENT_LENGTH);
    let mut nova = resposta_json(
        status,
        &json!({"erro": {"codigo": codigo, "mensagem": mensagem}}),
    );
    for (nome, valor) in &partes.headers {
        nova.headers_mut().append(nome.clone(), valor.clone());
    }
    nova
}

fn computador_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

/// `Origin` aceito: so' o proprio computador, mais as origens configuradas.
fn origem_permitida(origem: &str, extras: &[String]) -> bool {
    if extras.iter().any(|e| e.eq_ignore_ascii_case(origem)) {
        return true;
    }
    let Some(resto) = origem
        .strip_prefix("http://")
        .or_else(|| origem.strip_prefix("https://"))
    else {
        return false;
    };
    let autoridade = resto.split('/').next().unwrap_or("");
    let host = if autoridade.starts_with('[') {
        autoridade.split_inclusive(']').next().unwrap_or("")
    } else {
        autoridade.split(':').next().unwrap_or("")
    };
    computador_local(&host.to_ascii_lowercase())
}

/// Defesa contra DNS rebinding (MCP, transporte Streamable HTTP): `Origin` presente e invalido = 403.
async fn validar_origem(State(e): State<Arc<Estado>>, req: Request<Body>, next: Next) -> Response {
    if let Some(origem) = req.headers().get(ORIGIN) {
        let ok = origem
            .to_str()
            .is_ok_and(|o| origem_permitida(o, &e.config.origens_permitidas));
        if !ok {
            return if req.uri().path() == "/mcp" {
                resposta_json(
                    StatusCode::FORBIDDEN,
                    &json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Origin nao permitida"}}),
                )
            } else {
                resposta_json(
                    StatusCode::FORBIDDEN,
                    &json!({"erro": {"codigo": "origem_invalida", "mensagem": "Origin nao permitida"}}),
                )
            };
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn origem_local_passa_e_o_resto_nao() {
        let nenhuma: Vec<String> = Vec::new();
        assert!(origem_permitida("http://localhost:3000", &nenhuma));
        assert!(origem_permitida("http://127.0.0.1", &nenhuma));
        assert!(origem_permitida("https://[::1]:8443", &nenhuma));
        assert!(!origem_permitida("http://exemplo.com.br", &nenhuma));
        assert!(!origem_permitida(
            "http://localhost.exemplo.com.br",
            &nenhuma
        ));
        assert!(!origem_permitida("null", &nenhuma));
        assert!(!origem_permitida("file://localhost", &nenhuma));
        assert!(origem_permitida(
            "https://app.exemplo.com.br",
            &["https://app.exemplo.com.br".to_string()]
        ));
    }

    #[test]
    fn rota_de_nota_nao_vai_com_a_chave_para_o_log() {
        assert_eq!(rota_para_log("/nfse/123"), "/nfse/{chave}");
        assert_eq!(rota_para_log("/nfse/123/eventos/101103/1"), "/nfse/{chave}");
        assert_eq!(rota_para_log("/dps/DPS123"), "/dps/{id}");
        assert_eq!(rota_para_log("/dps/conferir"), "/dps/conferir");
        assert_eq!(rota_para_log("/health"), "/health");
        assert_eq!(
            rota_para_log("/clientes/Maria%20Silva"),
            "/clientes/{apelido}"
        );
        assert_eq!(rota_para_log("/servicos/consulta"), "/servicos/{codigo}");
        assert_eq!(rota_para_log("/clientes/importar"), "/clientes/importar");
        assert_eq!(rota_para_log("/clientes"), "/clientes");
        assert_eq!(
            rota_para_log("/nfe/35260111222333000181550010000000011234567890"),
            "/nfe/{chave}"
        );
        assert_eq!(
            rota_para_log("/nfce/35260111222333000181650010000000011234567890"),
            "/nfce/{chave}"
        );
        assert_eq!(rota_para_log("/nfce/status"), "/nfce/status");
        assert_eq!(
            rota_para_log("/recebidas/35503082211222333000181000000000004226100000000010"),
            "/recebidas/{chave}"
        );
        assert_eq!(rota_para_log("/recebidas/cursor"), "/recebidas/cursor");
        assert_eq!(rota_para_log("/recebidas"), "/recebidas");
        assert_eq!(rota_para_log("/nfe/status"), "/nfe/status");
        assert_eq!(
            rota_para_log("/nfe/pendentes/retomar"),
            "/nfe/pendentes/retomar"
        );
    }
}
