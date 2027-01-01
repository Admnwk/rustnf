// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! API HTTP (`rustnf serve`): rotas JSON, MCP em `POST /mcp`, teto de corpo, tempo limite, validacao de `Origin`,
//! sem CORS. As rotas de emissao so' existem quando o servidor sobe com emissao e token.

mod aguardando;
pub mod auth;
mod cadastros;
mod classes;
mod efeito;
pub mod emissores;
mod emitidas;
pub mod nfce;
pub mod nfe;
pub mod nfe_recebidas;
pub mod openapi;
pub mod recebidas;
mod rotas;
mod rotas_nfce;
mod rotas_nfe;
mod stripe;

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
use rustnf::assinatura::cert_a1::Certificado;
use rustnf::reforma::aliquotas::Publicadas;
use rustnf_app::atualizacao::{self, Pedido as PedidoAtualizacao};
use rustnf_app::cadastros::referencias::{self, Usados};
use rustnf_app::cadastros::{Cliente, Produto, Servico};
use rustnf_app::config::Emitente;
use rustnf_app::eventos;
use rustnf_app::limites::Limites;
use rustnf_app::notas::{EmTeste, Notas};
use rustnf_app::pedido;
use serde_json::{json, Value};

pub use aguardando::resumo as resumo_do_pedido;
pub use auth::Token;
pub use efeito::Efeito;
pub use emissores::{roteador_dos_emissores, Emissores};
pub use nfce::ServidorNfce;
pub use nfe::ServidorNfe;
pub use rustnf_app::agente::{corpo_do_pedido, Acao};
pub use stripe::{PonteStripe, SOLICITANTE as SOLICITANTE_STRIPE};

use crate::acesso::{solicitante_dos, Classe, Contexto, Perfil, Tokens};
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

/// Emissor e tokens: so' existem juntos.
pub struct Emissao {
    /// Fala com a Sefin Nacional.
    pub emissor: Arc<dyn Emissor>,
    /// Os tokens das rotas de emissao, um por perfil.
    pub tokens: Tokens,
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
    /// Os `[limites]` da configuracao: valem em todo `Efeito` de emissao que chega por HTTP e MCP e na confirmacao.
    pub limites: Limites,
    /// Por quantas horas um pedido aguardando vale (`[agente].validade_horas`).
    pub validade_horas: u32,
    /// A ponte do Stripe (`[stripe]`): presente, o servidor atende `POST /webhooks/stripe`.
    pub stripe: Option<PonteStripe>,
    /// O certificado A1 que assina, para dizer de quem e' e ate' quando vale (`GET /certificado`).
    pub certificado: Option<Certificado>,
    /// Que modelos estao em teste: decide se a nota de homologacao entra nos totais e no pacote do mes.
    pub em_teste: EmTeste,
    /// O apelido, quando o servidor atende varios emissores ([`emissores`]): as rotas ficam em `/emissores/{apelido}` e
    /// TODAS pedem o token deste emissor.
    pub apelido: Option<String>,
    /// Uma emissao por vez: o numero da DPS so' avanca quando a nota e' autorizada, entao duas emissoes
    /// simultaneas pegariam o mesmo numero.
    fila: tokio::sync::Mutex<()>,
    /// A vez de quem atualiza situacoes: sao consultas (podem levar horas), e na fila de cima seguravam as emissoes.
    fila_das_situacoes: tokio::sync::Mutex<()>,
    /// Uma vaga por requisicao que ainda corre (inclusive depois do tempo limite, ver [`limite_de_tempo`]): o servidor
    /// so' para quando elas terminam ([`Estado::fim_das_requisicoes`]).
    em_voo: Arc<tokio::sync::Semaphore>,
}

/// Vagas de [`Estado::em_voo`]: bem acima de qualquer numero de requisicoes simultaneas de verdade.
const EM_VOO_MAXIMO: u32 = 1 << 20;

/// Espera as requisicoes que ainda correm terminarem (ou o `limite`): o que o servidor chama depois de parar de aceitar
/// conexoes. Devolve `false` se o limite venceu com alguma ainda no ar.
pub struct FimDasRequisicoes(Arc<tokio::sync::Semaphore>);

impl FimDasRequisicoes {
    /// Espera ate' `limite`.
    pub async fn esperar(self, limite: std::time::Duration) -> bool {
        matches!(
            tokio::time::timeout(limite, self.0.acquire_many(EM_VOO_MAXIMO)).await,
            Ok(Ok(_))
        )
    }

    /// Quantas requisicoes ainda correm agora.
    #[must_use]
    pub fn no_ar(&self) -> usize {
        (EM_VOO_MAXIMO as usize).saturating_sub(self.0.available_permits())
    }
}

impl Estado {
    /// O que o servidor espera ao parar: as requisicoes que seguem depois da resposta (uma emissao que passou do tempo
    /// limite) terminam antes do processo sair.
    #[must_use]
    pub fn fim_das_requisicoes(&self) -> FimDasRequisicoes {
        FimDasRequisicoes(Arc::clone(&self.em_voo))
    }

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
            limites: Limites::default(),
            validade_horas: rustnf_app::config::VALIDADE_PADRAO_HORAS,
            stripe: None,
            certificado: None,
            em_teste: EmTeste::da_config(&rustnf_app::config::Config::default()),
            apelido: None,
            fila: tokio::sync::Mutex::new(()),
            fila_das_situacoes: tokio::sync::Mutex::new(()),
            em_voo: Arc::new(tokio::sync::Semaphore::new(EM_VOO_MAXIMO as usize)),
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
        Self::novo(
            config,
            Some(Emissao {
                emissor,
                tokens: Tokens::so_emitir(token),
            }),
        )
    }

    /// Com os tokens dos tres perfis no lugar do token unico.
    #[must_use]
    pub fn com_tokens(mut self, tokens: Tokens) -> Self {
        if let Some(em) = self.emissao.as_mut() {
            em.tokens = tokens;
        }
        self
    }

    /// Com os limites e a validade dos pedidos aguardando da configuracao.
    #[must_use]
    pub fn com_agente(mut self, limites: Limites, validade_horas: u32) -> Self {
        self.limites = limites;
        self.validade_horas = validade_horas;
        self
    }

    /// Com a ponte do Stripe: o aviso do webhook vira pedido da NFS-e (so' com emissao e pasta de notas).
    #[must_use]
    pub fn com_stripe(mut self, ponte: PonteStripe) -> Self {
        self.stripe = Some(ponte);
        self
    }

    /// Com o certificado A1 que assina.
    #[must_use]
    pub fn com_certificado(mut self, certificado: Certificado) -> Self {
        self.certificado = Some(certificado);
        self
    }

    /// Com o que a configuracao diz do ambiente de cada modelo.
    #[must_use]
    pub fn com_em_teste(mut self, em_teste: EmTeste) -> Self {
        self.em_teste = em_teste;
        self
    }

    /// Um dos varios emissores do servidor, com este apelido.
    #[must_use]
    pub fn com_apelido(mut self, apelido: String) -> Self {
        self.apelido = Some(apelido);
        self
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

    /// O perfil do Bearer da requisicao, se ele confere com algum token do servidor.
    pub(crate) fn perfil(&self, cabecalhos: &axum::http::HeaderMap) -> Option<Perfil> {
        self.emissao
            .as_ref()
            .and_then(|em| em.tokens.perfil_dos(cabecalhos))
    }

    /// O Bearer da requisicao confere com algum token do servidor (de qualquer perfil)?
    pub(crate) fn autenticado(&self, cabecalhos: &axum::http::HeaderMap) -> bool {
        self.perfil(cabecalhos).is_some()
    }

    /// Quem pede por HTTP: o perfil do token e o solicitante declarado.
    pub(crate) fn contexto(&self, cabecalhos: &axum::http::HeaderMap) -> Contexto {
        let mut ctx = Contexto::http(self.perfil(cabecalhos), solicitante_dos(cabecalhos));
        // o cabecalho que nao e' texto ASCII vira uma chave que a conferencia recusa (nunca e' ignorado em silencio)
        ctx.idempotencia = cabecalhos.get("idempotency-key").map(|v| {
            v.to_str()
                .map_or_else(|_| "\u{fffd}".to_string(), str::to_string)
        });
        ctx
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
                "cliente e produto por referencia so' funcionam com o servidor iniciado com emissao e o token: os cadastros tem dados de pessoas".into(),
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
        let _vez = vez(&self.fila).await?;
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
        let _vez = vez(&self.fila).await?;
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
        let _vez = vez(&self.fila_das_situacoes).await?;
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
    roteador_de(Arc::new(estado))
}

fn roteador_de(estado: Arc<Estado>) -> Router {
    let mut r = Router::new()
        .route("/health", get(rotas::health))
        .route("/openapi.json", get(openapi::mostrar))
        .route("/calcular", post(rotas::calcular))
        .route("/dps/conferir", post(rotas::dps_conferir))
        .route("/dps/montar", post(rotas::dps_montar))
        .route("/danfse", post(rotas::danfse))
        .route("/mcp", post(rotas::mcp))
        .route("/nfe/conferir", post(rotas_nfe::conferir))
        .route("/nfe/montar", post(rotas_nfe::montar))
        .route("/nfe/danfe", post(rotas_nfe::danfe))
        .route("/nfe/ncm", get(rotas_nfe::ncm))
        .route("/nfe/explicar/{cstat}", get(rotas_nfe::explicar))
        .route("/nfce/danfce", post(rotas_nfce::danfce));
    if estado.emissao.is_some() {
        r = r
            .route("/nfe/emitir", post(rotas_nfe::emitir))
            .route("/nfe/epec", post(rotas_nfe::epec))
            .route("/nfe/cancelar", post(rotas_nfe::cancelar))
            .route("/nfe/corrigir", post(rotas_nfe::corrigir))
            .route("/nfe/entrega/comprovar", post(rotas_nfe::entrega_comprovar))
            .route("/nfe/entrega/insucesso", post(rotas_nfe::entrega_insucesso))
            .route("/nfe/entrega/cancelar", post(rotas_nfe::entrega_cancelar))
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
            .route("/produtos", get(cadastros::listar::<Produto>))
            .route("/produtos/importar", post(cadastros::importar::<Produto>))
            .route(
                "/produtos/{codigo}",
                get(cadastros::mostrar::<Produto>)
                    .put(cadastros::gravar::<Produto>)
                    .delete(cadastros::apagar::<Produto>),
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
            .route("/notas", get(emitidas::listar))
            .route("/notas/totais", get(emitidas::totais))
            .route("/notas/pacote", get(emitidas::pacote))
            .route("/notas/numeros", get(emitidas::numeros))
            .route("/notas/atualizar", post(rotas::atualizar))
            .route("/certificado", get(emitidas::certificado))
            .route("/aguardando", get(aguardando::listar))
            .route("/aguardando/{id}", get(aguardando::mostrar))
            .route("/aguardando/{id}/confirmar", post(aguardando::confirmar))
            .route("/aguardando/{id}/recusar", post(aguardando::recusar))
            .route("/trilha", get(aguardando::trilha));
        if estado.stripe.is_some() {
            r = r
                .route("/webhooks/stripe", post(stripe::aviso))
                .route("/stripe/pendencias", get(stripe::listar));
        }
    }
    r.fallback(rotas::nao_encontrado)
        .layer(middleware::from_fn_with_state(estado.clone(), portao))
        .layer(middleware::from_fn_with_state(
            estado.clone(),
            limite_de_tempo,
        ))
        .layer(middleware::from_fn(padronizar_erro))
        .layer(middleware::from_fn_with_state(
            estado.clone(),
            validar_origem,
        ))
        .layer(middleware::from_fn_with_state(estado.clone(), registrar))
        .with_state(estado)
}

/// O nome da acao de cadastro que a rota faz, para o registro.
fn acao_de_cadastro(metodo: &axum::http::Method, padrao: &str) -> &'static str {
    let [importar, apagar, gravar] = if padrao.starts_with("/clientes") {
        ["importar_clientes", "apagar_cliente", "gravar_cliente"]
    } else if padrao.starts_with("/produtos") {
        ["importar_produtos", "apagar_produto", "gravar_produto"]
    } else {
        ["importar_servicos", "apagar_servico", "gravar_servico"]
    };
    match (metodo.as_str(), padrao.ends_with("/importar")) {
        ("POST", true) => importar,
        ("DELETE", _) => apagar,
        _ => gravar,
    }
}

/// O portao de acesso: cada rota tem uma classe ([`classes`]) e cada token um perfil. Token ausente ou errado e' 401;
/// perfil que nao alcanca a classe e' 403 (e vai ao registro); gravar cadastro vai ao registro. As rotas `Livre` e o MCP
/// (que decide ferramenta por ferramenta) passam sem token. Rota fora da tabela vale como `Decisao` (so' `emitir`).
async fn portao(State(e): State<Arc<Estado>>, req: Request, next: Next) -> Response {
    if e.emissao.is_none() {
        return next.run(req).await;
    }
    // rota que nao esta na tabela de classes (esquecida, ou metodo que a tabela nao conhece) e' tratada como a MAIS
    // restrita: so' o token de emitir passa, e sem token e' 401. Nunca fica aberta por omissao.
    let classe = classes::classe_da_rota(req.method(), req.uri().path()).unwrap_or(Classe::Decisao);
    if classe == Classe::Livre {
        return next.run(req).await;
    }
    let Some(perfil) = e.perfil(req.headers()) else {
        return crate::erro::ErroHttp(Erro::NaoAutorizado).into_response();
    };
    let ctx = e.contexto(req.headers());
    let padrao = classes::padrao_da_rota(req.method(), req.uri().path()).unwrap_or("");
    if !perfil.alcanca(classe) {
        let linha = rustnf_app::trilha::Linha::pedido(
            chrono::Utc::now(),
            ctx.face,
            perfil.texto(),
            &ctx.solicitante,
            &format!("{} {padrao}", req.method()),
        );
        rustnf_app::trilha::avisar_se_nao_gravou(e.registrar(&linha));
        rustnf_app::trilha::avisar_se_nao_gravou(e.registrar(&linha.desfecho(
            chrono::Utc::now(),
            rustnf_app::trilha::Desfecho::Recusado,
            Some("perfil"),
        )));
        return crate::erro::ErroHttp(perfil.recusa(classe)).into_response();
    }
    if classe != Classe::Cadastro {
        return next.run(req).await;
    }
    let mut linha = rustnf_app::trilha::Linha::pedido(
        chrono::Utc::now(),
        ctx.face,
        perfil.texto(),
        &ctx.solicitante,
        acao_de_cadastro(req.method(), padrao),
    );
    if let Some(alvo) = req
        .uri()
        .path()
        .rsplit('/')
        .next()
        .filter(|a| *a != "importar")
    {
        linha = linha.com_alvo(alvo);
    }
    if e.registrar(&linha).is_err() {
        return crate::erro::ErroHttp(Erro::Interno).into_response();
    }
    let resposta = next.run(req).await;
    let (d, c) = match resposta.status().as_u16() {
        200..=299 => (rustnf_app::trilha::Desfecho::Ok, None),
        400..=499 => (rustnf_app::trilha::Desfecho::Recusado, Some("recusa")),
        _ => (rustnf_app::trilha::Desfecho::Erro, Some("erro")),
    };
    rustnf_app::trilha::avisar_se_nao_gravou(e.registrar(&linha.desfecho(
        chrono::Utc::now(),
        d,
        c,
    )));
    resposta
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
        } else if caminho.starts_with("/produtos/") {
            "/produtos/{codigo}"
        } else {
            "/servicos/{codigo}"
        }
    } else if caminho.starts_with("/dps/") && !matches!(caminho, "/dps/conferir" | "/dps/montar") {
        "/dps/{id}"
    } else {
        caminho
    }
}

async fn registrar(State(e): State<Arc<Estado>>, req: Request, next: Next) -> Response {
    let metodo = req.method().clone();
    let rota = rota_para_log(req.uri().path());
    // a rota digitada errada pode levar um CPF, um apelido ou uma chave no caminho
    let rota = if rota == req.uri().path() && !classes::conhecida(rota) {
        "(rota desconhecida)"
    } else {
        rota
    };
    let caminho = match &e.apelido {
        Some(a) => format!("/emissores/{a}{rota}"),
        None => rota.to_string(),
    };
    let resposta = next.run(req).await;
    eprintln!("{metodo} {caminho} {}", resposta.status().as_u16());
    resposta
}

tokio::task_local! {
    /// O fim do prazo da requisicao HTTP em curso (ver [`limite_de_tempo`]).
    static PRAZO: tokio::time::Instant;
}

/// A vez na fila de quem fala com a Receita, mas so' ate' o prazo da requisicao: quem passou do prazo ainda esperando ja'
/// recebeu o 504 e nao pode emitir depois (o cliente que repete o pedido emitiria duas notas). Fora do HTTP (MCP por
/// stdio) nao ha prazo.
pub(crate) async fn vez(
    fila: &tokio::sync::Mutex<()>,
) -> Result<tokio::sync::MutexGuard<'_, ()>, Erro> {
    match PRAZO.try_with(|p| *p) {
        Ok(prazo) => tokio::time::timeout_at(prazo, fila.lock())
            .await
            .map_err(|_| {
                Erro::Entrada(
                    "a requisicao passou do tempo limite esperando a vez: nada foi enviado".into(),
                )
            }),
        Err(_) => Ok(fila.lock().await),
    }
}

/// O tempo limite responde a quem pediu, mas NAO interrompe o que ja' comecou: a requisicao corre numa tarefa propria
/// e termina mesmo depois da resposta. A que ainda esperava a vez na fila desiste no mesmo prazo ([`vez`]). Cortar uma emissao no meio deixava a nota pendente com o numero gasto e a
/// SEFAZ talvez ja' tendo autorizado; quem repetia o pedido emitia outra nota com o numero seguinte.
async fn limite_de_tempo(State(e): State<Arc<Estado>>, req: Request, next: Next) -> Response {
    let prazo = tokio::time::Instant::now() + e.config.tempo_limite;
    // a vaga vai com a tarefa: o servidor que para espera ela terminar (sem vaga, so' acima de EM_VOO_MAXIMO, corre igual)
    let vaga = Arc::clone(&e.em_voo).try_acquire_owned().ok();
    let tarefa = tokio::spawn(async move {
        let _vaga = vaga;
        PRAZO.scope(prazo, next.run(req)).await
    });
    match tokio::time::timeout_at(prazo, tarefa).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => resposta_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            &json!({"erro": {"codigo": "erro_interno", "mensagem": "falha interna do programa"}}),
        ),
        Err(_) => resposta_json(
            StatusCode::GATEWAY_TIMEOUT,
            &json!({"erro": {"codigo": "tempo_esgotado", "mensagem": "a requisicao passou do tempo limite, mas o que ja tinha comecado continua ate o fim; uma emissao pode ter saido: confira as notas (lista ou retomada das pendentes) antes de pedir de novo"}}),
        ),
    }
}

/// O corpo e' o texto puro com que o axum recusa a chamada (o endereco que nao se decodifica, por exemplo)?
fn texto_do_axum(r: &Response) -> bool {
    r.headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_none_or(|v| v.starts_with("text/plain"))
}

/// Erro sem corpo JSON (404 de rota, 405 de metodo, 415 e afins do axum) vira o envelope unico.
async fn padronizar_erro(req: Request, next: Next) -> Response {
    let r = next.run(req).await;
    let status = r.status();
    if !(status.is_client_error() || status.is_server_error()) || !texto_do_axum(&r) {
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
    partes.headers.remove(CONTENT_TYPE);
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
    match recusa_da_origem(&req, &e.config.origens_permitidas) {
        Some(recusa) => recusa,
        None => next.run(req).await,
    }
}

/// O 403 do `Origin` que nao e' do proprio computador nem de `extras`; `None` se passa ou se nao veio.
fn recusa_da_origem(req: &Request<Body>, extras: &[String]) -> Option<Response> {
    let origem = req.headers().get(ORIGIN)?;
    if origem.to_str().is_ok_and(|o| origem_permitida(o, extras)) {
        return None;
    }
    let corpo = if req.uri().path() == "/mcp" {
        json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Origin nao permitida"}})
    } else {
        json!({"erro": {"codigo": "origem_invalida", "mensagem": "Origin nao permitida"}})
    };
    Some(resposta_json(StatusCode::FORBIDDEN, &corpo))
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
        assert_eq!(rota_para_log("/nfe/ncm"), "/nfe/ncm");
        assert_eq!(rota_para_log("/nfe/explicar"), "/nfe/explicar");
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
