// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que tem efeito fiscal passa por UM lugar so': `Estado::efeito`. HTTP e MCP chamam ele; a confirmacao de um
//! pedido aguardando ([`Estado::confirmar`]) chama o MESMO executor ([`Estado::executar_acao`]): nao existe segundo
//! caminho de emissao.
//!
//! O fluxo de `Estado::efeito`: valida os argumentos; monta a previa (conferencia sem rede) quando o perfil e'
//! `preparar` ou quando ha limite a conferir; confere os limites; grava no registro a INTENCAO (se nao gravar, nada
//! acontece); com o perfil `preparar` guarda o pedido aguardando e devolve a previa, com `emitir` executa; grava o
//! desfecho.
//!
//! Argumentos de cada acao (o que fica no pedido aguardando): o corpo do pedido HTTP (cancelamento, evento,
//! inutilizacao, manifestacao...); na emissao da NFS-e, o pedido ja com o cadastro aplicado; na da NF-e e da NFC-e,
//! `{"pedido": ..., "estrito": bool}`; nas retomadas, `{}`.

use chrono::Utc;
use rustnf::nfse::Dps;
use rustnf_app::aguardando::{Aguardando, Armazem, Novo, Origem, Reserva};
use rustnf_app::cadastros::mascarar;
use rustnf_app::limites::centavos_do_texto as centavos;
use rustnf_app::limites::{self, Consumo};
use rustnf_app::trilha::{Desfecho, Linha, Trilha};
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

use super::nfce::separar_modo;
use super::nfe::{PedidoCancelar, PedidoCorrigir, PedidoInutilizar, Saida};
use super::nfe_recebidas::{PedidoBaixar, PedidoManifestar};
use super::Estado;
use crate::acesso::{Classe, Contexto};
use crate::erro::Erro;
use crate::nucleo::{self, PedidoCancelamento, PedidoEvento};

/// Cada coisa com efeito fiscal que o programa faz. O nome e' o da ferramenta MCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    /// `emitir_nfse`.
    EmitirNfse,
    /// `cancelar_nfse`.
    CancelarNfse,
    /// `registrar_evento`.
    RegistrarEvento,
    /// `emitir_nfe`.
    EmitirNfe,
    /// `registrar_epec`.
    EpecNfe,
    /// `cancelar_nfe`.
    CancelarNfe,
    /// `corrigir_nfe`.
    CorrigirNfe,
    /// `inutilizar_nfe`.
    InutilizarNfe,
    /// `retomar_pendentes_nfe`.
    RetomarNfe,
    /// `manifestar_recebida`.
    ManifestarRecebida,
    /// `emitir_nfce`.
    EmitirNfce,
    /// `cancelar_nfce`.
    CancelarNfce,
    /// `retomar_pendentes_nfce`.
    RetomarNfce,
    /// `baixar_recebida` com `ciencia: true`: registra a ciencia da operacao (evento fiscal 210210) e baixa. Sem a
    /// ciencia o baixar e' so' leitura e nao passa por aqui; por isso esta acao nao e' uma ferramenta propria.
    BaixarComCiencia,
}

impl Acao {
    /// Todas.
    pub const TODAS: [Self; 14] = [
        Self::EmitirNfse,
        Self::CancelarNfse,
        Self::RegistrarEvento,
        Self::EmitirNfe,
        Self::EpecNfe,
        Self::CancelarNfe,
        Self::CorrigirNfe,
        Self::InutilizarNfe,
        Self::RetomarNfe,
        Self::ManifestarRecebida,
        Self::EmitirNfce,
        Self::CancelarNfce,
        Self::RetomarNfce,
        Self::BaixarComCiencia,
    ];

    /// O nome (o da ferramenta MCP).
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::EmitirNfse => "emitir_nfse",
            Self::CancelarNfse => "cancelar_nfse",
            Self::RegistrarEvento => "registrar_evento",
            Self::EmitirNfe => "emitir_nfe",
            Self::EpecNfe => "registrar_epec",
            Self::CancelarNfe => "cancelar_nfe",
            Self::CorrigirNfe => "corrigir_nfe",
            Self::InutilizarNfe => "inutilizar_nfe",
            Self::RetomarNfe => "retomar_pendentes_nfe",
            Self::ManifestarRecebida => "manifestar_recebida",
            Self::EmitirNfce => "emitir_nfce",
            Self::CancelarNfce => "cancelar_nfce",
            Self::RetomarNfce => "retomar_pendentes_nfce",
            Self::BaixarComCiencia => "baixar_recebida_com_ciencia",
        }
    }

    /// A acao de nome `nome`.
    #[must_use]
    pub fn de_nome(nome: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|a| a.nome() == nome)
    }

    /// Cria um documento (conta nos limites)?
    #[must_use]
    pub fn emite_documento(self) -> bool {
        matches!(
            self,
            Self::EmitirNfse | Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce
        )
    }

    fn com_pedido(self) -> bool {
        matches!(self, Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce)
    }

    /// Confere o formato dos argumentos (o que o executor leria), sem executar.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com o motivo.
    pub fn validar(self, args: &Value) -> Result<(), Erro> {
        fn tipado<T: DeserializeOwned>(args: &Value) -> Result<(), Erro> {
            serde_json::from_value::<T>(args.clone())
                .map(|_| ())
                .map_err(Erro::from)
        }
        match self {
            Self::EmitirNfse => {
                if args.is_object() {
                    Ok(())
                } else {
                    Err(Erro::Entrada("o pedido tem de ser um objeto JSON".into()))
                }
            }
            Self::CancelarNfse => tipado::<PedidoCancelamento>(args),
            Self::RegistrarEvento => tipado::<PedidoEvento>(args),
            Self::CancelarNfe | Self::CancelarNfce => tipado::<PedidoCancelar>(args),
            Self::CorrigirNfe => tipado::<PedidoCorrigir>(args),
            Self::InutilizarNfe => tipado::<PedidoInutilizar>(args),
            Self::ManifestarRecebida => tipado::<PedidoManifestar>(args),
            Self::BaixarComCiencia => tipado::<PedidoBaixar>(args),
            Self::EmitirNfe | Self::EpecNfe | Self::EmitirNfce => {
                if args.get("pedido").is_some_and(Value::is_object) {
                    Ok(())
                } else {
                    Err(Erro::Entrada("o pedido tem de ser um objeto JSON".into()))
                }
            }
            Self::RetomarNfe | Self::RetomarNfce => Ok(()),
        }
    }
}

/// O que a previa devolve: o que se mostra e o valor para os limites.
#[derive(Debug)]
pub(crate) struct Previa {
    /// A previa, em palavras de quem nao e' contador.
    pub corpo: Value,
    /// O valor da nota em centavos, quando e' um documento novo.
    pub valor: Option<i128>,
    /// O ambiente em texto.
    pub ambiente: String,
}

/// O que `Estado::efeito` devolve.
#[derive(Debug)]
pub struct Efeito {
    /// O resultado (o da execucao, ou a previa do pedido aguardando).
    pub saida: Saida,
    /// Virou pedido aguardando (nada foi executado)?
    pub aguardando: bool,
}

const FRASE: &str = "aguardando a confirmacao de uma pessoa";

fn ambiente_em_palavras(producao: bool) -> String {
    if producao {
        "producao: vale de verdade".into()
    } else {
        "producao restrita: teste".into()
    }
}

fn texto<'a>(v: &'a Value, caminho: &[&str]) -> &'a str {
    caminho
        .iter()
        .try_fold(v, |acc, k| acc.get(k))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn pessoa(nome: &str, documento: &str) -> Value {
    json!({"nome": nome, "documento": mascarar(documento)})
}

fn tipado<T: DeserializeOwned>(a: Value) -> Result<T, Erro> {
    Ok(serde_json::from_value(a)?)
}

fn objeto_de(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn codigo_do_erro(e: &Erro) -> (Desfecho, &'static str) {
    match e {
        Erro::Recusa { campo, .. } if campo == "limites" => (Desfecho::Recusado, "limite"),
        Erro::Recusa { .. } | Erro::Entrada(_) | Erro::Uso(_) => (Desfecho::Recusado, "recusa"),
        Erro::SemPermissao(_) | Erro::NaoAutorizado => (Desfecho::Recusado, "perfil"),
        outro => (Desfecho::Erro, outro.codigo()),
    }
}

impl Estado {
    /// A pasta de notas do servidor: onde moram os pedidos aguardando e o registro.
    pub(crate) fn raiz(&self) -> Option<&std::path::Path> {
        self.notas.as_ref().map(rustnf_app::notas::Notas::pasta)
    }

    fn armazem(&self) -> Result<Armazem, Erro> {
        self.raiz().map(Armazem::abrir).ok_or_else(|| {
            Erro::Uso("preparar precisa da pasta de notas para guardar os pedidos".into())
        })
    }

    /// Grava uma linha no registro. Sem pasta de notas nao ha registro (nada a gravar).
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se nao der para gravar: quem chama NAO executa a acao.
    pub(crate) fn registrar(&self, linha: &Linha) -> Result<(), Erro> {
        match self.raiz() {
            Some(raiz) => Trilha::abrir(raiz).registrar(linha),
            None => Ok(()),
        }
    }

    /// Como [`Estado::registrar`], para o desfecho (que nao desfaz nada se falhar).
    fn registrar_desfecho(&self, linha: &Linha) {
        if self.registrar(linha).is_err() {
            eprintln!("rustnf: nao foi possivel gravar o desfecho no registro (trilha)");
        }
    }

    fn linha(&self, ctx: &Contexto, acao: &str) -> Linha {
        Linha::pedido(
            Utc::now(),
            ctx.face,
            ctx.perfil_texto(),
            &ctx.solicitante,
            acao,
        )
    }

    /// O limite confere? `valor` em centavos.
    fn conferir_limites(&self, valor: Option<i128>) -> Result<(), Erro> {
        let (Some(valor), Some(raiz)) = (valor, self.raiz()) else {
            return Ok(());
        };
        if !self.limites.ativo() {
            return Ok(());
        }
        let ja = limites::consumo_do_dia(raiz, &limites::hoje())?;
        self.limites.conferir(valor, ja)
    }

    /// Acrescenta a previa o que os limites dizem desta nota (so' com limite configurado).
    fn anotar_limites(&self, previa: &mut Previa) {
        let (Some(valor), Some(raiz)) = (previa.valor, self.raiz()) else {
            return;
        };
        if !self.limites.ativo() {
            return;
        }
        let ja: Consumo = limites::consumo_do_dia(raiz, &limites::hoje()).unwrap_or_default();
        previa.corpo["limites"] = json!({
            "ja_saiu_hoje": format!("R$ {}", limites::reais(ja.centavos)),
            "notas_hoje": ja.notas,
            "depois_desta_nota": format!("R$ {}", limites::reais(ja.centavos + valor)),
            "esta_nota_cabe": true,
        });
    }

    /// A previa do pedido, sem rede e sem gastar numero.
    ///
    /// # Errors
    ///
    /// A recusa da conferencia, como na emissao direta.
    pub(crate) fn previa(&self, acao: Acao, args: &Value) -> Result<Previa, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        match acao {
            Acao::EmitirNfse => self.previa_nfse(args, em.emissor.ambiente()),
            Acao::EmitirNfe | Acao::EpecNfe => {
                let pedido = args["pedido"].clone();
                let estrito = args["estrito"].as_bool().unwrap_or(true);
                let s = self.nfe.conferir(pedido.clone(), estrito);
                let producao = self
                    .nfe
                    .config
                    .nfe
                    .ambiente
                    .eq_ignore_ascii_case("producao");
                previa_da_nfe(acao, &s, &pedido, producao)
            }
            Acao::EmitirNfce => {
                let (mut pedido, _modo) = separar_modo(args["pedido"].clone())?;
                if let Some(o) = pedido.as_object_mut() {
                    o.entry("modelo").or_insert(json!(65));
                }
                let estrito = args["estrito"].as_bool().unwrap_or(true);
                let s = self.nfce.conferir(pedido.clone(), estrito);
                let producao = self
                    .nfce
                    .config
                    .nfe
                    .ambiente
                    .eq_ignore_ascii_case("producao");
                previa_da_nfe(acao, &s, &pedido, producao)
            }
            Acao::CancelarNfse | Acao::CancelarNfe | Acao::CancelarNfce => Ok(self.previa_simples(
                acao,
                "cancelamento",
                args,
                &["chave", "motivo", "justificativa"],
            )),
            Acao::RegistrarEvento => Ok(self.previa_simples(
                acao,
                "evento do contribuinte",
                args,
                &["chave", "tipo", "motivo", "justificativa"],
            )),
            Acao::CorrigirNfe => Ok(self.previa_simples(
                acao,
                "carta de correcao da NF-e",
                args,
                &["chave", "texto"],
            )),
            Acao::InutilizarNfe => Ok(self.previa_simples(
                acao,
                "inutilizacao de numeracao da NF-e",
                args,
                &["serie", "inicio", "fim", "justificativa"],
            )),
            Acao::ManifestarRecebida => Ok(self.previa_simples(
                acao,
                "manifestacao do destinatario",
                args,
                &["chave", "tipo", "justificativa"],
            )),
            Acao::BaixarComCiencia => Ok(self.previa_simples(
                acao,
                "ciencia da operacao (evento 210210) e baixa da NF-e recebida",
                args,
                &["chave", "ciencia"],
            )),
            Acao::RetomarNfe => Ok(Previa {
                corpo: json!({
                    "documento": "retomada das NF-e pendentes",
                    "pendentes": self.nfe.pendentes().unwrap_or(Value::Null),
                    "aviso": "reenvia a SEFAZ as notas que ficaram sem resposta",
                }),
                valor: None,
                ambiente: ambiente_em_palavras(
                    self.nfe
                        .config
                        .nfe
                        .ambiente
                        .eq_ignore_ascii_case("producao"),
                ),
            }),
            Acao::RetomarNfce => Ok(Previa {
                corpo: json!({
                    "documento": "retomada das NFC-e pendentes",
                    "pendentes": self.nfce.pendentes().unwrap_or(Value::Null),
                    "aviso": "reenvia a SEFAZ as notas que ficaram sem resposta",
                }),
                valor: None,
                ambiente: ambiente_em_palavras(
                    self.nfce
                        .config
                        .nfe
                        .ambiente
                        .eq_ignore_ascii_case("producao"),
                ),
            }),
        }
    }

    fn previa_simples(&self, acao: Acao, o_que: &str, args: &Value, campos: &[&str]) -> Previa {
        let producao = match acao {
            Acao::CancelarNfe
            | Acao::CorrigirNfe
            | Acao::InutilizarNfe
            | Acao::ManifestarRecebida
            | Acao::BaixarComCiencia => self
                .nfe
                .config
                .nfe
                .ambiente
                .eq_ignore_ascii_case("producao"),
            Acao::CancelarNfce => self
                .nfce
                .config
                .nfe
                .ambiente
                .eq_ignore_ascii_case("producao"),
            _ => self
                .emissao
                .as_ref()
                .is_some_and(|e| e.emissor.ambiente() == 1),
        };
        let mut corpo = Map::new();
        corpo.insert("documento".into(), json!(o_que));
        for c in campos {
            if let Some(v) = args.get(c) {
                corpo.insert((*c).into(), v.clone());
            }
        }
        Previa {
            corpo: Value::Object(corpo),
            valor: None,
            ambiente: ambiente_em_palavras(producao),
        }
    }

    fn previa_nfse(&self, args: &Value, ambiente: u8) -> Result<Previa, Erro> {
        let mut pedido = args.clone();
        rustnf_app::config::aplicar_emitente(&mut pedido, &self.emitente);
        let sem_numero = pedido
            .get("numero")
            .is_none_or(|n| n.is_null() || n.as_str().is_some_and(|s| s.trim().is_empty()));
        if sem_numero {
            // so' para a conferencia; o numero verdadeiro sai na confirmacao
            let serie = match pedido.get("serie") {
                Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
                Some(Value::Number(n)) => n.to_string(),
                _ => "1".to_string(),
            };
            let n = self
                .notas
                .as_ref()
                .and_then(|n| n.proximo_numero(&serie).ok())
                .unwrap_or(1);
            pedido["numero"] = json!(n);
        }
        let mut dps: Dps = serde_json::from_value(pedido)?;
        nucleo::preparar_emissao(&mut dps, ambiente, self.config.folga_relogio);
        nucleo::conferir_dps(&dps)?;
        let municipal = &dps.valores.municipal;
        let mut iss = json!({
            "tributacao": municipal.tributacao,
            "retencao": municipal.retencao,
        });
        if let Some(a) = &municipal.aliquota {
            iss["aliquota_percentual"] = json!(a.as_str());
        }
        let mut tributos = json!({"iss": iss});
        if let Some(i) = &dps.ibscbs {
            tributos["ibs_cbs"] =
                json!({"cst": i.cst, "classificacao": i.cclass_trib, "operacao": i.cind_op});
        }
        let servico = &dps.servico;
        let mut valores = json!({"servico": dps.valores.servico.as_str()});
        if let Some(d) = &dps.valores.desconto_incondicionado {
            valores["desconto_incondicionado"] = json!(d.as_str());
        }
        if let Some(d) = &dps.valores.desconto_condicionado {
            valores["desconto_condicionado"] = json!(d.as_str());
        }
        let corpo = json!({
            "documento": "NFS-e (nota fiscal de servico)",
            "emitente": pessoa(&dps.prestador.pessoa.nome, &dps.prestador.pessoa.documento),
            "cliente": dps.tomador.as_ref().map_or(Value::Null, |t| pessoa(&t.nome, &t.documento)),
            "servico": {
                "descricao": servico.descricao,
                "codigo_tributacao_nacional": servico.ctribnac.as_str(),
            },
            "valores": valores,
            "valor_total": dps.valores.servico.as_str(),
            "tributos": tributos,
        });
        Ok(Previa {
            valor: centavos(dps.valores.servico.as_str()),
            corpo,
            ambiente: ambiente_em_palavras(ambiente == 1),
        })
    }

    /// Executa a acao. E' o UNICO caminho: a emissao direta (perfil `emitir`) e a confirmacao chamam este.
    ///
    /// # Errors
    ///
    /// Os da acao.
    pub(crate) async fn executar_acao(&self, acao: Acao, args: Value) -> Result<Saida, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        let sem_erro = |corpo: Value| Saida { corpo, erro: None };
        let (pedido, estrito) = if acao.com_pedido() {
            (
                args["pedido"].clone(),
                args["estrito"].as_bool().unwrap_or(true),
            )
        } else {
            (Value::Null, true)
        };
        match acao {
            Acao::EmitirNfse => Ok(sem_erro(self.emitir(em, args).await?)),
            Acao::CancelarNfse => {
                let p: PedidoCancelamento = tipado(args)?;
                Ok(sem_erro(self.cancelar(em, &p).await?))
            }
            Acao::RegistrarEvento => {
                let p: PedidoEvento = tipado(args)?;
                Ok(sem_erro(self.registrar_evento(em, &p).await?))
            }
            Acao::EmitirNfe => self.nfe.emitir(pedido, estrito, false).await,
            Acao::EpecNfe => self.nfe.emitir(pedido, estrito, true).await,
            Acao::CancelarNfe => self.nfe.cancelar(&tipado::<PedidoCancelar>(args)?).await,
            Acao::CorrigirNfe => self.nfe.corrigir(&tipado::<PedidoCorrigir>(args)?).await,
            Acao::InutilizarNfe => {
                self.nfe
                    .inutilizar(&tipado::<PedidoInutilizar>(args)?)
                    .await
            }
            Acao::RetomarNfe => self.nfe.retomar().await,
            Acao::ManifestarRecebida => {
                self.nfe
                    .manifestar_recebida(&tipado::<PedidoManifestar>(args)?)
                    .await
            }
            Acao::EmitirNfce => {
                let (pedido, modo) = separar_modo(pedido)?;
                self.nfce.emitir(pedido, estrito, modo).await
            }
            Acao::BaixarComCiencia => {
                self.nfe
                    .baixar_recebida(&tipado::<PedidoBaixar>(args)?)
                    .await
            }
            Acao::CancelarNfce => self.nfce.cancelar(&tipado::<PedidoCancelar>(args)?).await,
            Acao::RetomarNfce => self.nfce.retomar().await,
        }
    }

    /// A porta de TODO efeito fiscal que chega por HTTP ou MCP.
    ///
    /// # Errors
    ///
    /// A recusa da conferencia, a do limite, a de gravar o registro (nada acontece) e os da execucao.
    pub(crate) async fn efeito(
        &self,
        ctx: &Contexto,
        acao: Acao,
        args: Value,
    ) -> Result<Efeito, Erro> {
        acao.validar(&args)?;
        // o token de leitura nunca faz efeito, nem por uma rota ou ferramenta que e' de leitura quando a flag esta
        // desligada (`baixar_recebida` com `ciencia`)
        if let Some(p) = ctx.perfil.filter(|p| !p.alcanca(Classe::Efeito)) {
            let linha = self.linha(ctx, acao.nome());
            self.registrar(&linha)?;
            self.registrar_desfecho(&linha.desfecho(
                Utc::now(),
                Desfecho::Recusado,
                Some("perfil"),
            ));
            return Err(p.recusa(Classe::Efeito));
        }
        let prepara = ctx.prepara();
        let quer_limite = acao.emite_documento() && self.limites.ativo();
        let mut previa = if prepara || quer_limite {
            Some(self.previa(acao, &args)?)
        } else {
            None
        };
        let mut linha = self.linha(ctx, acao.nome());
        if let Some(chave) = args.get("chave").and_then(Value::as_str) {
            linha = linha.com_alvo(chave);
        }
        if let Some(valor) = previa.as_ref().and_then(|p| p.valor) {
            linha = linha.com_valor(limites::reais(valor));
        }
        if quer_limite {
            if let Err(e) = self.conferir_limites(previa.as_ref().and_then(|p| p.valor)) {
                self.registrar(&linha)?;
                self.registrar_desfecho(&linha.desfecho(
                    Utc::now(),
                    Desfecho::Recusado,
                    Some("limite"),
                ));
                return Err(e);
            }
        }
        if let Some(p) = previa.as_mut() {
            self.anotar_limites(p);
        }
        // a intencao vai ao registro ANTES: sem registro, sem efeito
        self.registrar(&linha)?;
        let r = if prepara {
            let previa = previa.ok_or(Erro::Interno)?;
            self.guardar_aguardando(ctx, acao, args, previa)
                .map(|(a, corpo)| {
                    (
                        Efeito {
                            saida: Saida { corpo, erro: None },
                            aguardando: true,
                        },
                        Some(a.id),
                    )
                })
        } else {
            self.executar_acao(acao, args).await.map(|saida| {
                (
                    Efeito {
                        saida,
                        aguardando: false,
                    },
                    None,
                )
            })
        };
        let (desfecho, codigo, alvo) = match &r {
            Ok((e, id)) => match &e.saida.erro {
                None => (Desfecho::Ok, None, id.clone()),
                Some(erro) => {
                    let (d, c) = codigo_do_erro(erro);
                    (d, Some(c), None)
                }
            },
            Err(erro) => {
                let (d, c) = codigo_do_erro(erro);
                (d, Some(c), None)
            }
        };
        let mut fim = linha.desfecho(Utc::now(), desfecho, codigo);
        if let Some(id) = alvo {
            fim = fim.com_alvo(id);
        }
        self.registrar_desfecho(&fim);
        r.map(|(e, _)| e)
    }

    fn guardar_aguardando(
        &self,
        ctx: &Contexto,
        acao: Acao,
        args: Value,
        previa: Previa,
    ) -> Result<(Aguardando, Value), Erro> {
        let a = self.armazem()?.criar(
            Novo {
                acao: acao.nome().into(),
                argumentos: args,
                ambiente: previa.ambiente,
                previa: previa.corpo,
                pediu: Origem {
                    face: ctx.face.texto().into(),
                    perfil: ctx.perfil_texto().into(),
                    solicitante: ctx.solicitante.nome.clone(),
                },
            },
            self.validade_horas,
            Utc::now(),
        )?;
        let corpo = corpo_do_pedido(&a);
        Ok((a, corpo))
    }

    /// Os pedidos aguardando, do mais novo ao mais antigo (os vencidos viram `expirado` e vao ao registro).
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas.
    pub(crate) fn listar_aguardando(&self, ctx: &Contexto) -> Result<Vec<Aguardando>, Erro> {
        let (todos, expirados) = self.armazem()?.listar(Utc::now())?;
        self.registrar_expirados(ctx, &expirados);
        Ok(todos)
    }

    /// Um pedido aguardando.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] sem o pedido.
    pub(crate) fn mostrar_aguardando(&self, ctx: &Contexto, id: &str) -> Result<Aguardando, Erro> {
        let (a, acabou) = self.armazem()?.ler(id, Utc::now())?;
        if acabou {
            self.registrar_expirados(ctx, std::slice::from_ref(&a));
        }
        Ok(a)
    }

    fn registrar_expirados(&self, ctx: &Contexto, expirados: &[Aguardando]) {
        for a in expirados {
            let l = self.linha(ctx, "expirar_aguardando").com_alvo(&a.id);
            self.registrar_desfecho(&l.desfecho(Utc::now(), Desfecho::Ok, Some("expirado")));
        }
    }

    /// Recusa um pedido aguardando (a pessoa decidiu que nao).
    ///
    /// # Errors
    ///
    /// Em palavras: ja decidido, expirado, sem pedido.
    pub(crate) fn recusar_aguardando(
        &self,
        ctx: &Contexto,
        id: &str,
        motivo: &str,
    ) -> Result<Aguardando, Erro> {
        let linha = self.linha(ctx, "recusar_aguardando").com_alvo(id);
        self.registrar(&linha)?;
        let r = self
            .armazem()?
            .recusar(id, motivo, &ctx.solicitante.nome, Utc::now());
        let (d, c) = match &r {
            Ok(_) => (Desfecho::Ok, None),
            Err(e) => {
                let (d, c) = codigo_do_erro(e);
                (d, Some(c))
            }
        };
        self.registrar_desfecho(&linha.desfecho(Utc::now(), d, c));
        r
    }

    /// A pessoa confirma o pedido: confere os limites de novo (outras notas podem ter saido), grava `executando`
    /// ANTES de chamar a rede e executa o que ficou guardado pelo mesmo caminho da emissao direta, uma vez so'.
    ///
    /// # Errors
    ///
    /// Em palavras: expirado, recusado, ja confirmado, em andamento, limite; ou o erro da execucao.
    pub async fn confirmar(&self, ctx: &Contexto, id: &str) -> Result<(Aguardando, Saida), Erro> {
        let z = self.armazem()?;
        let (a, acabou) = z.ler(id, Utc::now())?;
        if acabou {
            self.registrar_expirados(ctx, std::slice::from_ref(&a));
        }
        let acao = Acao::de_nome(&a.acao).ok_or(Erro::Interno)?;
        let mut linha = self.linha(ctx, "confirmar_aguardando").com_alvo(id);
        if acao.emite_documento() && self.limites.ativo() && !a.estado.encerrado() {
            let valor = self.previa(acao, &a.argumentos)?.valor;
            if let Some(v) = valor {
                linha = linha.com_valor(limites::reais(v));
            }
            if let Err(e) = self.conferir_limites(valor) {
                if !ctx.acima_do_limite {
                    self.registrar(&linha)?;
                    self.registrar_desfecho(&linha.desfecho(
                        Utc::now(),
                        Desfecho::Recusado,
                        Some("limite"),
                    ));
                    return Err(e);
                }
                // a pessoa decidiu passar por cima: fica no registro
                let por_cima = self.linha(ctx, "acima_do_limite").com_alvo(id);
                self.registrar(&por_cima)?;
            }
        }
        self.registrar(&linha)?;
        let r = self.confirmar_reservado(&z, ctx, id, acao).await;
        let (d, c) = match &r {
            Ok((_, s)) => s.erro.as_ref().map_or((Desfecho::Ok, None), |e| {
                let (d, c) = codigo_do_erro(e);
                (d, Some(c))
            }),
            Err(e) => {
                let (d, c) = codigo_do_erro(e);
                (d, Some(c))
            }
        };
        self.registrar_desfecho(&linha.desfecho(Utc::now(), d, c));
        r
    }

    async fn confirmar_reservado(
        &self,
        z: &Armazem,
        ctx: &Contexto,
        id: &str,
        acao: Acao,
    ) -> Result<(Aguardando, Saida), Erro> {
        // so' a emissao da NFS-e se repete sem risco: a Sefin devolve a nota que ja existe para o mesmo numero de DPS
        let reserva = z.reservar(
            id,
            &ctx.solicitante.nome,
            acao == Acao::EmitirNfse,
            Utc::now(),
        )?;
        let (Reserva::Nova(a) | Reserva::Repetida(a)) = reserva;
        match self.executar_acao(acao, a.argumentos.clone()).await {
            Ok(saida) => match &saida.erro {
                None => {
                    let documento = ["chave", "numero", "numero_nfse"]
                        .iter()
                        .find_map(|k| saida.corpo.get(k).and_then(Value::as_str))
                        .map(str::to_string);
                    let a = z.concluir(id, saida.corpo.clone(), documento)?;
                    Ok((a, saida))
                }
                Some(e) => {
                    let a = z.falhar(id, &e.mensagem())?;
                    Ok((a, saida))
                }
            },
            Err(e) => {
                z.falhar(id, &e.mensagem())?;
                Err(e)
            }
        }
    }
}

/// O corpo de um pedido aguardando: a previa e o que a pessoa e o agente precisam saber.
#[must_use]
pub fn corpo_do_pedido(a: &Aguardando) -> Value {
    let mut v = objeto_de(&a.previa);
    v.insert("estado".into(), json!(a.estado.texto()));
    let aguardando = a.estado == rustnf_app::aguardando::Estado::Aguardando;
    v.insert(
        "mensagem".into(),
        json!(if aguardando { FRASE } else { a.estado.texto() }),
    );
    v.insert("id".into(), json!(a.id));
    v.insert("acao".into(), json!(a.acao));
    v.insert("ambiente".into(), json!(a.ambiente));
    v.insert("criado_em".into(), json!(a.criado_em));
    v.insert("valido_ate".into(), json!(a.valido_ate));
    v.insert(
        "pediu".into(),
        json!({
            "face": a.pediu.face,
            "perfil": a.pediu.perfil,
            "solicitante_declarado": a.pediu.solicitante,
        }),
    );
    for (k, valor) in [
        ("motivo", &a.motivo),
        ("decidido_por", &a.decidido_por),
        ("decidido_em", &a.decidido_em),
        ("erro", &a.erro),
        ("documento", &a.documento),
    ] {
        if let Some(t) = valor {
            v.insert(k.into(), json!(t));
        }
    }
    if let Some(r) = &a.resultado {
        v.insert("resultado".into(), r.clone());
    }
    Value::Object(v)
}

fn previa_da_nfe(acao: Acao, s: &Saida, pedido: &Value, producao: bool) -> Result<Previa, Erro> {
    if let Some(e) = &s.erro {
        return Err(e.clone());
    }
    let nome = if acao == Acao::EmitirNfce {
        "NFC-e (nota ao consumidor)"
    } else if acao == Acao::EpecNfe {
        "NF-e em contingencia EPEC"
    } else {
        "NF-e (modelo 55)"
    };
    let itens: Vec<Value> = pedido["itens"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|i| {
                    json!({
                        "descricao": texto(i, &["descricao"]),
                        "quantidade": i.get("quantidade").cloned().unwrap_or(Value::Null),
                        "valor_unitario": i.get("valor_unitario").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let total = texto(&s.corpo, &["totais", "vNF"]);
    let corpo = json!({
        "documento": nome,
        "emitente": pessoa(texto(pedido, &["emit", "nome"]), texto(pedido, &["emit", "documento"])),
        "cliente": if pedido.get("dest").is_some_and(Value::is_object) {
            pessoa(texto(pedido, &["dest", "nome"]), texto(pedido, &["dest", "documento"]))
        } else {
            Value::Null
        },
        "itens": itens,
        "valor_total": total,
        "tributos": s.corpo.get("totais").cloned().unwrap_or(Value::Null),
        "avisos": s.corpo.get("avisos").cloned().unwrap_or_else(|| json!([])),
    });
    Ok(Previa {
        corpo,
        valor: centavos(total),
        ambiente: ambiente_em_palavras(producao),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_sao_unicos_e_voltam_pelo_nome() {
        let mut vistos = std::collections::BTreeSet::new();
        for a in Acao::TODAS {
            assert!(vistos.insert(a.nome()), "{}", a.nome());
            assert_eq!(Acao::de_nome(a.nome()), Some(a));
        }
    }

    #[test]
    fn so_a_emissao_conta_nos_limites() {
        let contam: Vec<_> = Acao::TODAS
            .into_iter()
            .filter(|a| a.emite_documento())
            .map(Acao::nome)
            .collect();
        assert_eq!(
            contam,
            ["emitir_nfse", "emitir_nfe", "registrar_epec", "emitir_nfce"]
        );
    }

    #[test]
    fn argumento_que_nao_serve_e_recusado_antes_de_tudo() {
        assert!(Acao::CancelarNfse.validar(&json!({"chave": "x"})).is_err());
        assert!(Acao::EmitirNfe.validar(&json!({"pedido": 3})).is_err());
        assert!(Acao::EmitirNfse.validar(&json!([1])).is_err());
        assert!(Acao::RetomarNfe.validar(&json!({})).is_ok());
    }
}
