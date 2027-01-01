// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que tem efeito fiscal passa por UM lugar so': `Estado::efeito`. HTTP e MCP chamam ele; a confirmacao de um
//! pedido aguardando ([`Estado::confirmar`]) chama o MESMO executor (`rustnf_app::agente::executar`): nao existe
//! segundo caminho de emissao. O catalogo de acoes, a previa, os limites, a confirmacao e a recusa moram em
//! `rustnf_app::agente`, onde a janela os usa tambem; aqui ficam o que depende de HTTP e MCP (o perfil do token) e a
//! ligacao do [`Estado`] ao [`Motor`].
//!
//! O fluxo de `Estado::efeito`: valida os argumentos; monta a previa (conferencia sem rede) quando o perfil e'
//! `preparar` ou quando ha limite a conferir; confere os limites; grava no registro a INTENCAO (se nao gravar, nada
//! acontece); com o perfil `preparar` guarda o pedido aguardando e devolve a previa, com `emitir` executa; grava o
//! desfecho.
//!
//! Argumentos de cada acao (o que fica no pedido aguardando): o corpo do pedido HTTP (cancelamento, evento,
//! inutilizacao, manifestacao...); na emissao da NFS-e, o pedido ja com o cadastro aplicado; na da NF-e e da NFC-e,
//! `{"pedido": ..., "estrito": bool}`; nas retomadas, `{}`.

use std::path::Path;

use chrono::Utc;
use rustnf_app::agente::{
    self, anotar_limites, codigo_do_erro, conferir_limites, corpo_do_pedido, executar, guardar,
    previa_do_pedido, registrar_desfecho, reservar_limite, Acao, Documento, Fontes, Motor,
    PedidoBaixar, PedidoCancelar, PedidoCorrigir, PedidoEntrega, PedidoInutilizar,
    PedidoManifestar, Previa, Saida,
};
use rustnf_app::aguardando::Aguardando;
use rustnf_app::idempotencia::Idempotencia;
use rustnf_app::limites::{self, Limites};
use rustnf_app::nfce::Modo;
use rustnf_app::trilha::{Desfecho, Linha};
use serde_json::Value;

use super::Estado;
use crate::acesso::{Classe, Contexto};
use crate::erro::Erro;
use crate::nucleo::{PedidoCancelamento, PedidoEvento};

/// O que `Estado::efeito` devolve.
#[derive(Debug)]
pub struct Efeito {
    /// O resultado (o da execucao, ou a previa do pedido aguardando).
    pub saida: Saida,
    /// Virou pedido aguardando (nada foi executado)?
    pub aguardando: bool,
}

impl Estado {
    /// A pasta de notas do servidor: onde moram os pedidos aguardando e o registro.
    pub(crate) fn raiz(&self) -> Option<&Path> {
        self.notas.as_ref().map(rustnf_app::notas::Notas::pasta)
    }

    /// Grava uma linha no registro. Sem pasta de notas nao ha registro (nada a gravar).
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se nao der para gravar: quem chama NAO executa a acao.
    pub(crate) fn registrar(&self, linha: &Linha) -> Result<(), Erro> {
        agente::registrar(self, linha)
    }

    /// A previa do pedido, sem rede e sem gastar numero.
    ///
    /// # Errors
    ///
    /// A recusa da conferencia, como na emissao direta.
    pub(crate) fn previa(&self, acao: Acao, args: &Value) -> Result<Previa, Erro> {
        previa_do_pedido(self, acao, args)
    }

    /// A NF-e ou a NFC-e da `chave` ainda esta na pasta, e segura a chave de idempotencia? A de teste nao segura a da producao.
    fn nota_na_pasta(&self, acao: Acao, args: &Value, chave: &str) -> Result<bool, Erro> {
        let (config, notas) = if acao == Acao::EmitirNfce {
            (&self.nfce.config, self.nfce.notas.as_ref())
        } else {
            (&self.nfe.config, self.nfe.notas.as_ref())
        };
        notas.map_or(Ok(false), |n| {
            rustnf_app::nfe::segura_a_chave(n, chave, args["pedido"].get("tp_amb"), config)
        })
    }

    /// O documento que esta chamada manda de novo, com o nome da conta do dia (`None` = e' outro, e gasta o limite).
    fn o_que_se_repete(
        &self,
        idem: &Idempotencia,
        acao: Acao,
        args: &Value,
        previa: &Previa,
    ) -> Result<Option<String>, Erro> {
        if acao == Acao::EmitirNfse {
            let Some(serie) = previa.corpo["serie"].as_str() else {
                return Ok(None);
            };
            let numero = rustnf_app::pedido::numero_do_pedido(args);
            return idem.dps_que_se_repete(serie, numero, self.fontes()?.ambiente_nfse);
        }
        // a nota que segura a chave nao sai de novo: a emissao responde qual e' ela, e nao o limite
        match idem.anterior().and_then(|a| a.chave.clone()) {
            Some(chave) if self.nota_na_pasta(acao, args, &chave)? => Ok(Some(chave)),
            _ => Ok(None),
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
        self.recusar_o_de_outro_emissor(acao, &args)?;
        let quem = ctx.quem();
        // o token de leitura nunca faz efeito, nem por uma rota ou ferramenta que e' de leitura quando a flag esta
        // desligada (`baixar_recebida` com `ciencia`)
        if let Some(p) = ctx.perfil.filter(|p| !p.alcanca(Classe::Efeito)) {
            let linha = quem.linha(acao.nome());
            self.registrar(&linha)?;
            registrar_desfecho(
                self,
                &linha.desfecho(Utc::now(), Desfecho::Recusado, Some("perfil")),
            );
            return Err(p.recusa(Classe::Efeito));
        }
        let prepara = ctx.prepara();
        // a chave de idempotencia: tomada antes de qualquer previa, limite ou registro, e segura ate' o fim
        let idem = match ctx.idempotencia.as_deref() {
            Some(k) => {
                let corpo = if acao.com_pedido() {
                    &args["pedido"]
                } else {
                    &args
                };
                Some(Idempotencia::tomar(self.raiz(), k, acao.nome(), corpo)?)
            }
            None => None,
        };
        // a repeticao de um pedido que virou aguardando devolve o MESMO pedido aguardando (a pessoa confirma um so')
        if let Some(id) = idem
            .as_ref()
            .and_then(Idempotencia::anterior)
            .and_then(|a| a.aguardando.clone())
            .filter(|_| prepara)
        {
            let a = agente::mostrar(self, &quem, &id)?;
            return Ok(Efeito {
                saida: Saida {
                    corpo: corpo_do_pedido(&a),
                    erro: None,
                },
                aguardando: true,
            });
        }
        if let Some(i) = &idem {
            if prepara {
                i.conferir_para_preparar(|chave| self.nota_na_pasta(acao, &args, chave))?;
            } else {
                i.conferir_para_emitir()?;
            }
        }
        let quer_limite = acao.emite_documento() && self.limites.ativo();
        let mut previa = if prepara || quer_limite {
            Some(self.previa(acao, &args)?)
        } else {
            None
        };
        let mut linha = quem.linha(acao.nome());
        if let Some(chave) = args.get("chave").and_then(Value::as_str) {
            linha = linha.com_alvo(chave);
        }
        if let Some(valor) = previa.as_ref().and_then(|p| p.valor) {
            linha = linha.com_valor(limites::reais(valor));
        }
        // quem emite agora reserva no limite do dia no mesmo passo da conferencia (entre processos), ate' o fim da
        // emissao; quem so' prepara confere (a confirmacao reserva depois)
        let mut _reserva = None;
        if quer_limite {
            let valor = previa.as_ref().and_then(|p| p.valor);
            let conferido = if prepara {
                conferir_limites(self, valor)
            } else {
                let repete = match (&idem, &previa) {
                    (Some(i), Some(p)) => self.o_que_se_repete(i, acao, &args, p)?,
                    _ => None,
                };
                reservar_limite(self, valor, false, repete.as_deref()).map(|r| _reserva = r)
            };
            if let Err(e) = conferido {
                self.registrar(&linha)?;
                registrar_desfecho(
                    self,
                    &linha.desfecho(Utc::now(), Desfecho::Recusado, Some("limite")),
                );
                return Err(e);
            }
        }
        if let Some(p) = previa.as_mut() {
            anotar_limites(self, p);
        }
        // a intencao vai ao registro ANTES: sem registro, sem efeito
        self.registrar(&linha)?;
        let r = if prepara {
            let previa = previa.ok_or(Erro::Interno)?;
            // o pedido ja' nasce com a chave que o criou: confirmado, a DPS dele nao toma o numero sem resposta de outra
            let criar = async { guardar(self, &quem, acao, args, previa) };
            let guardado = match &idem {
                Some(i) => i.valer_durante(criar).await,
                None => criar.await,
            };
            guardado.and_then(|(a, corpo)| {
                if let Some(i) = &idem {
                    if let Err(e) = i.anotar_aguardando(&a.id) {
                        // sem a chave anotada, a repeticao criaria outro pedido igual: este sai da fila
                        rustnf_app::aguardando::Armazem::abrir(self.raiz().ok_or(Erro::Interno)?)
                            .recusar(
                            &a.id,
                            "a chave de idempotência não gravou; quem pediu repete",
                            "rustnf",
                            Utc::now(),
                        )?;
                        return Err(e);
                    }
                }
                Ok((
                    Efeito {
                        saida: Saida { corpo, erro: None },
                        aguardando: true,
                    },
                    Some(a.id),
                ))
            })
        } else {
            // no heap: com e sem chave o futuro entraria duas vezes neste (o MCP por stdio roda na pilha do `main`)
            let execucao = Box::pin(executar(self, acao, args));
            let execucao = Box::pin(async {
                match &_reserva {
                    Some(r) => r.valer_durante(execucao).await,
                    None => execucao.await,
                }
            });
            let feito = match &idem {
                Some(i) => i.valer_durante(execucao).await,
                None => execucao.await,
            };
            feito.map(|saida| {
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
        let mut r = r.map(|(e, _)| e);
        if !registrar_desfecho(self, &fim) {
            if let Ok(e) = r.as_mut() {
                if e.saida.corpo.is_object() {
                    e.saida.corpo["aviso_registro"] = serde_json::json!(agente::AVISO_DESFECHO);
                }
            }
        }
        r
    }

    /// Os pedidos aguardando, do mais novo ao mais antigo (os vencidos viram `expirado` e vao ao registro).
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] sem pasta de notas.
    pub(crate) fn listar_aguardando(&self, ctx: &Contexto) -> Result<Vec<Aguardando>, Erro> {
        agente::listar(self, &ctx.quem())
    }

    /// Um pedido aguardando.
    ///
    /// # Errors
    ///
    /// [`Erro::NaoEncontrada`] sem o pedido.
    pub(crate) fn mostrar_aguardando(&self, ctx: &Contexto, id: &str) -> Result<Aguardando, Erro> {
        agente::mostrar(self, &ctx.quem(), id)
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
        agente::recusar(self, &ctx.quem(), id, motivo)
    }

    /// A pessoa confirma o pedido: confere os limites de novo (outras notas podem ter saido), grava `executando`
    /// ANTES de chamar a rede e executa o que ficou guardado pelo mesmo caminho da emissao direta, uma vez so'.
    ///
    /// # Errors
    ///
    /// Em palavras: expirado, recusado, ja confirmado, em andamento, limite; ou o erro da execucao.
    pub async fn confirmar(&self, ctx: &Contexto, id: &str) -> Result<(Aguardando, Saida), Erro> {
        if self.apelido.is_some() {
            // o pedido pode ter sido guardado por um servidor de um emissor so', ou antes de trocar o ambiente no arquivo
            let a = self.mostrar_aguardando(ctx, id)?;
            let acao = Acao::de_nome(&a.acao).ok_or(Erro::Interno)?;
            self.recusar_o_de_outro_emissor(acao, &a.argumentos)?;
        }
        agente::confirmar(self, &ctx.quem(), id).await
    }
}

impl Motor for Estado {
    fn raiz(&self) -> Option<&Path> {
        Estado::raiz(self)
    }

    fn limites(&self) -> &Limites {
        &self.limites
    }

    fn validade_horas(&self) -> u32 {
        self.validade_horas
    }

    fn pronto(&self) -> Result<(), Erro> {
        self.emissao.as_ref().map(|_| ()).ok_or(Erro::Interno)
    }

    fn fontes(&self) -> Result<Fontes<'_>, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        Ok(Fontes {
            emitente: &self.emitente,
            notas: self.notas.as_ref(),
            folga_relogio: self.config.folga_relogio,
            ambiente_nfse: em.emissor.ambiente(),
            nfe: Documento {
                config: &self.nfe.config,
                notas: self.nfe.notas.as_ref(),
            },
            nfce: Documento {
                config: &self.nfce.config,
                notas: self.nfce.notas.as_ref(),
            },
        })
    }

    async fn emitir_nfse(&self, pedido: Value) -> Result<Value, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        self.emitir(em, pedido).await
    }

    async fn cancelar_nfse(&self, p: &PedidoCancelamento) -> Result<Value, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        self.cancelar(em, p).await
    }

    async fn evento_nfse(&self, p: &PedidoEvento) -> Result<Value, Erro> {
        let em = self.emissao.as_ref().ok_or(Erro::Interno)?;
        self.registrar_evento(em, p).await
    }

    async fn emitir_nfe(&self, pedido: Value, estrito: bool, epec: bool) -> Result<Saida, Erro> {
        self.nfe.emitir(pedido, estrito, epec).await
    }

    async fn cancelar_nfe(&self, p: &PedidoCancelar) -> Result<Saida, Erro> {
        self.nfe.cancelar(p).await
    }

    async fn corrigir_nfe(&self, p: &PedidoCorrigir) -> Result<Saida, Erro> {
        self.nfe.corrigir(p).await
    }

    async fn inutilizar_nfe(&self, p: &PedidoInutilizar) -> Result<Saida, Erro> {
        self.nfe.inutilizar(p).await
    }

    async fn retomar_nfe(&self) -> Result<Saida, Erro> {
        self.nfe.retomar().await
    }

    async fn manifestar_recebida(&self, p: &PedidoManifestar) -> Result<Saida, Erro> {
        self.nfe.manifestar_recebida(p).await
    }

    async fn baixar_recebida(&self, p: &PedidoBaixar) -> Result<Saida, Erro> {
        self.nfe.baixar_recebida(p).await
    }

    async fn entrega_nfe(&self, p: &PedidoEntrega) -> Result<Saida, Erro> {
        self.nfe.entrega(p).await
    }

    async fn emitir_nfce(&self, pedido: Value, estrito: bool, modo: Modo) -> Result<Saida, Erro> {
        self.nfce.emitir(pedido, estrito, modo).await
    }

    async fn cancelar_nfce(&self, p: &PedidoCancelar) -> Result<Saida, Erro> {
        self.nfce.cancelar(p).await
    }

    async fn retomar_nfce(&self) -> Result<Saida, Erro> {
        self.nfce.retomar().await
    }
}
