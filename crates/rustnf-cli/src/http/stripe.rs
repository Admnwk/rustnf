// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O aviso do Stripe (`POST /webhooks/stripe`) e as vendas que ficaram para a pessoa (`GET /stripe/pendencias`).
//!
//! A rota do aviso nao tem token: quem prova que o aviso e' do Stripe e' a assinatura do corpo cru
//! (`rustnf_app::stripe::assinatura`). A venda paga vira o pedido da NFS-e e passa pelo MESMO caminho de todo efeito
//! fiscal ([`Estado::efeito`]): com `[stripe] modo = "aguardar"` vira pedido aguardando a confirmacao de uma pessoa, com
//! `"emitir"` emite na hora, dentro dos `[limites]`; a chave de idempotencia da sessao garante uma nota so' por venda,
//! mesmo com o aviso repetido. O que falta para a nota vira pendencia na pasta de notas, com os motivos.
//!
//! A resposta ao Stripe: 2xx quando o aviso foi tratado (nota, pedido aguardando, pendencia ou nada a fazer); 400 para a
//! assinatura ou o evento que nao valem; 5xx quando tentar de novo resolve (o Stripe repete o aviso por ate' 3 dias): o
//! Stripe ou a Sefin sem responder, a pasta de notas ocupada, ou a chave do Stripe recusada (que a pessoa corrige).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use chrono::Utc;
use rustnf_app::agente::Acao;
use rustnf_app::config::ModoStripe;
use rustnf_app::notas::ErroNotas;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::Sessoes;
use rustnf_app::stripe::evento::{self, Acao as AcaoDoEvento};
use rustnf_app::stripe::nfse::{self, Decisao, Regras};
use rustnf_app::stripe::{assinatura, pendencias};
use rustnf_app::trilha::{Desfecho, Face, Solicitante};
use serde_json::{json, Value};

use super::rotas::ler_corpo;
use super::{resposta_json, Estado};
use crate::acesso::{Contexto, Perfil};
use crate::erro::{Erro, ErroHttp};

type Resposta = Result<Response, ErroHttp>;

/// O nome de quem pede, no registro e nos pedidos aguardando.
pub const SOLICITANTE: &str = "stripe";

/// A ponte ligada no servidor.
pub struct PonteStripe {
    /// O segredo do endpoint do webhook (`whsec_...`).
    pub segredo: Segredo,
    /// De onde vem a sessao com os itens (a API do Stripe, com a chave restrita).
    pub sessoes: Arc<dyn Sessoes>,
    /// Como a sessao vira pedido.
    pub regras: Regras,
    /// Aguardar a confirmacao ou emitir na hora.
    pub modo: ModoStripe,
}

fn ok(corpo: &Value) -> Resposta {
    Ok(resposta_json(StatusCode::OK, corpo))
}

fn recusa(status: StatusCode, codigo: &str, mensagem: &str) -> Resposta {
    Ok(resposta_json(
        status,
        &json!({"erro": {"codigo": codigo, "mensagem": mensagem}}),
    ))
}

impl Estado {
    /// Grava a pendencia da venda e a linha no registro. Sem pasta de notas o servidor nao liga a ponte.
    fn pendencia(
        &self,
        perfil: Perfil,
        chave: &str,
        sessao: Option<&Value>,
        motivos: Vec<String>,
    ) -> Result<(), Erro> {
        let raiz = self.raiz().ok_or(Erro::Interno)?;
        let p = pendencias::Pendencia {
            chave: chave.to_string(),
            quando: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            valor: sessao.and_then(nfse::reais),
            motivos,
        };
        pendencias::gravar(raiz, &p).map_err(|_| Erro::Interno)?;
        let linha = rustnf_app::trilha::Linha::pedido(
            Utc::now(),
            Face::Http,
            perfil.texto(),
            &Solicitante::declarado(SOLICITANTE),
            "pendencia_stripe",
        )
        .com_alvo(chave);
        let linha = match p.valor.as_deref() {
            Some(v) => linha.com_valor(v.to_string()),
            None => linha,
        };
        self.registrar(&linha)?;
        rustnf_app::agente::registrar_desfecho(
            self,
            &linha.desfecho(Utc::now(), Desfecho::Recusado, Some("pendencia")),
        );
        Ok(())
    }
}

/// O erro da emissao que o aviso repetido pelo Stripe resolve: a rede, a falha interna e o conflito da chave de
/// idempotencia (outro aviso da mesma venda em andamento: a repeticao acha o resultado gravado e tira a pendencia; com a
/// chave ja usada com outro pedido, a pendencia fica para a pessoa), e a pasta de notas ocupada ou sem gravar por um instante.
fn passa_sozinho(e: &Erro) -> bool {
    matches!(e, Erro::Rede(_) | Erro::Interno | Erro::Conflito(_)) || ErroNotas::passa_sozinho(e)
}

const JA_RESOLVIDA: &str = "a venda ja foi resolvida a mao";

/// A pessoa marcou "Ja resolvi" nesta venda. A pasta que nao responde e' erro (o Stripe repete), nunca "nao".
fn ja_resolvida(e: &Estado, chave: &str) -> Result<bool, Erro> {
    let raiz = e.raiz().ok_or(Erro::Interno)?;
    pendencias::resolvida(raiz, chave).map_err(|_| Erro::Interno)
}

/// `POST /webhooks/stripe`.
pub(super) async fn aviso(
    State(e): State<Arc<Estado>>,
    cabecalhos: HeaderMap,
    corpo: Body,
) -> Resposta {
    let Some(ponte) = e.stripe.as_ref() else {
        return Err(ErroHttp(Erro::NaoEncontrada("rota inexistente".into())));
    };
    let bytes = ler_corpo(&cabecalhos, corpo, e.config.limite_corpo).await?;
    let Some(cabecalho) = cabecalhos
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
    else {
        return recusa(
            StatusCode::BAD_REQUEST,
            "assinatura_invalida",
            "sem o cabecalho Stripe-Signature",
        );
    };
    if let Err(erro) =
        assinatura::conferir(&bytes, cabecalho, &ponte.segredo, Utc::now().timestamp())
    {
        return recusa(
            StatusCode::BAD_REQUEST,
            "assinatura_invalida",
            &erro.to_string(),
        );
    }
    let aviso = match evento::ler(&bytes) {
        Ok(a) => a,
        Err(erro) => {
            return recusa(
                StatusCode::BAD_REQUEST,
                "evento_invalido",
                &erro.to_string(),
            )
        }
    };
    let id = match aviso.acao {
        AcaoDoEvento::Ignorar(motivo) => return ok(&json!({"ok": true, "ignorado": motivo})),
        AcaoDoEvento::BuscarSessao(id) => id,
    };
    let perfil = match ponte.modo {
        ModoStripe::Aguardar => Perfil::Preparar,
        ModoStripe::Emitir => Perfil::Emitir,
    };
    let chave = format!("{}{id}", nfse::PREFIXO_CHAVE);
    // daqui ate' a resposta a venda e' deste aviso: o "Ja resolvi" da pessoa e o aviso repetido esperam, e a pendencia
    // que ele grava nao volta a' lista depois de resolvida
    let raiz = e.raiz().ok_or(Erro::Interno)?;
    let Some(_venda) = pendencias::VendaNoAr::tomar(raiz, &chave).map_err(|_| Erro::Interno)?
    else {
        return recusa(
            StatusCode::SERVICE_UNAVAILABLE,
            "tente_de_novo",
            "esta venda esta sendo resolvida agora",
        );
    };
    if ja_resolvida(&e, &chave)? {
        return ok(&json!({"ok": true, "ignorado": JA_RESOLVIDA}));
    }
    let sessao = match ponte.sessoes.sessao(&id).await {
        Ok(s) => s,
        Err(erro) => {
            e.pendencia(perfil, &chave, None, vec![erro.to_string()])?;
            return if erro.repetir() {
                recusa(StatusCode::SERVICE_UNAVAILABLE, "stripe", &erro.to_string())
            } else {
                ok(&json!({"ok": true, "pendencia": chave}))
            };
        }
    };
    let (chave, mut pedido) = match nfse::pedido(&sessao, &ponte.regras) {
        Decisao::Ignorar { motivo } => return ok(&json!({"ok": true, "ignorado": motivo})),
        Decisao::Faltou { chave, motivos } => {
            e.pendencia(perfil, &chave, Some(&sessao), motivos)?;
            return ok(&json!({"ok": true, "pendencia": chave}));
        }
        Decisao::Emitir { chave, pedido } => (chave, pedido),
    };
    if let Err(erro) = e.resolver_cadastros(&mut pedido) {
        return falhou(&e, perfil, &chave, &sessao, &erro);
    }
    let mut ctx = Contexto::http(Some(perfil), Solicitante::declarado(SOLICITANTE));
    ctx.idempotencia = Some(chave.clone());
    let erro = match e.efeito(&ctx, Acao::EmitirNfse, pedido).await {
        Ok(efeito) => match efeito.saida.erro {
            None => {
                if let Some(raiz) = e.raiz() {
                    if let Some(id) = efeito.saida.corpo["id"]
                        .as_str()
                        .filter(|_| efeito.aguardando)
                    {
                        // sem a anotacao, o pedido vencido levaria a venda junto: o Stripe repete ate' gravar (a chave ja'
                        // e' deste pedido, e a repeticao nao cria outro)
                        pendencias::esperar(raiz, &chave, id, nfse::reais(&sessao))
                            .map_err(|_| Erro::Interno)?;
                    }
                    if !efeito.aguardando {
                        // a nota saiu: o pedido que esta venda teve antes nao a devolve como nao confirmada
                        pendencias::esquecer_espera(raiz, &chave).map_err(|_| Erro::Interno)?;
                    }
                    // CALADO-OK: a pendencia antiga que nao saiu continua na lista; a nota (ou o pedido aguardando) ja existe
                    let _ = pendencias::apagar(raiz, &chave);
                }
                let campo = if efeito.aguardando {
                    "aguardando"
                } else {
                    "emitida"
                };
                return ok(&json!({"ok": true, campo: efeito.saida.corpo}));
            }
            Some(erro) => erro,
        },
        Err(erro) => erro,
    };
    falhou(&e, perfil, &chave, &sessao, &erro)
}

/// A venda que nao virou nota nem pedido: a pendencia com o motivo e, se o aviso repetido resolve, 503 para o Stripe
/// repetir; senao 200 (repetir nao muda nada, a pendencia fica para a pessoa).
fn falhou(e: &Estado, perfil: Perfil, chave: &str, sessao: &Value, erro: &Erro) -> Resposta {
    e.pendencia(perfil, chave, Some(sessao), vec![erro.to_string()])?;
    if passa_sozinho(erro) {
        recusa(
            StatusCode::SERVICE_UNAVAILABLE,
            "tente_de_novo",
            &erro.to_string(),
        )
    } else {
        ok(&json!({"ok": true, "pendencia": chave}))
    }
}

/// `GET /stripe/pendencias`.
pub(super) async fn listar(State(e): State<Arc<Estado>>) -> Resposta {
    let raiz = e.raiz().ok_or(Erro::Interno)?;
    let lista = pendencias::listar(raiz).map_err(|_| Erro::Interno)?;
    ok(&json!({"pendencias": lista}))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A pasta ocupada no instante do aviso respondia 200: o Stripe nao repetia, e a venda virava trabalho manual.
    #[test]
    fn a_pasta_ocupada_pede_o_aviso_de_novo_e_o_dado_errado_nao() {
        for e in [
            ErroNotas::Bloqueada,
            ErroNotas::Leitura,
            ErroNotas::Gravacao,
        ] {
            assert!(passa_sozinho(&Erro::from(e)), "{e}");
        }
        for e in [ErroNotas::SerieInvalida, ErroNotas::Corrompido] {
            assert!(!passa_sozinho(&Erro::from(e)), "{e}");
        }
        assert!(!passa_sozinho(&Erro::Entrada("valor: invalido".into())));
    }
}
