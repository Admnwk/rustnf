// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O envio do caixa: abrir o certificado, emitir fora da tela e tratar o desfecho. Nada sai sem o botao; em producao, nem com
//! ele sem a marcacao. Sem clique duplo: com o envio em curso o botao nao faz nada. A venda que a SEFAZ nao responde ANTES do
//! envio sai em contingencia off-line sozinha (`Modo::OfflineSeNecessario`); a que foi enviada e ficou sem resposta fica
//! pendente e se retoma, nunca vira uma segunda NFC-e para o mesmo cupom (`rustnf_app::nfce::emitir`).

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Window};
use rustnf_app::erro::Erro;
use rustnf_app::nfce::Modo;
use rustnf_app::segredo::Segredo;

use super::{Etapa, EventoCaixa, Fase, TelaCaixa};
use crate::fora;
use crate::modelo::nfce_caixa::PendenciaCaixa;
use crate::modelo::nfce_desfecho::DesfechoCaixa;
use crate::modelo::nfe_ibscbs::sem_o_cadastro;
use crate::modelo::nfe_produtos::Lido;
use crate::servicos::{emitir_nfce, ErroTela, IdentidadeDoCupom};
use crate::telas::senha::{classificar, Credencial, DialogoSenha, EventoSenha};

/// O cupom que nao se guardou antes do envio.
pub(super) const SEM_RASCUNHO: &str = "Não foi possível guardar o cupom na pasta de notas antes de enviar: confira a pasta de notas nas Configurações. Nada foi enviado.";

impl TelaCaixa {
    /// Emitir (o botao e o Ctrl+Enter): confere de novo que pode, abre o certificado e envia.
    pub(super) fn emitir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // em "Fechar o caixa" o cupom esta' escondido: o atalho emitiria sem ninguem ver
        if self.vista == super::Vista::Venda && self.pode_emitir() {
            self.executar(None, window, cx);
        }
    }

    fn executar(&mut self, digitada: Option<Segredo>, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.fase, Fase::Vendendo) {
            return;
        }
        // o clique nao fica mudo: a primeira pendencia vai para a linha de erro do caixa
        if let Err(motivo) = self.pedido_do_cupom() {
            self.erro = Some(motivo);
            cx.notify();
            return;
        }
        // a venda ganha a identidade e o rascunho vai ao disco COM ela antes de qualquer envio: se o programa cair no meio,
        // o cupom reaberto e' a mesma venda, e o novo envio e' recusado nomeando a nota que ja saiu
        let venda = self.cupom.venda().to_string();
        let corrige = self.cupom.corrige.as_ref().map(|c| c.chave.clone());
        if let Err(motivo) = self.gravar_antes_do_envio() {
            self.erro = Some(motivo);
            cx.notify();
            return;
        }
        self.fase = Fase::Enviando(Etapa::Certificado);
        self.erro = None;
        self.desfecho = None;
        self.chave_copiada = false;
        window.refresh();
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let fabrica = servicos.fabrica_nfe();
        let config = self.config.clone();
        // a pasta pode mudar com a venda no ar, e a nota fica na de agora
        self.config_do_desfecho = config.clone();
        let digitou = digitada.is_some();
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let preparado = cx
                .background_spawn(async move {
                    let preparo = s2
                        .preparar_nfe(&c2, digitada.as_ref())
                        .map_err(Falha::Certificado)?;
                    // o QR Code (e o CSC, na versao 2) so' se le do cofre depois de o certificado abrir
                    let qr = s2.opcoes_qr_nfce(&c2).map_err(Falha::Qr)?;
                    Ok((preparo, qr, s2.ler_produtos(&c2)))
                })
                .await;
            let (preparo, qr, lido) = match preparado {
                Ok(tres) => tres,
                Err(Falha::Certificado(e)) => {
                    match classificar(Err(e), digitou) {
                        Credencial::PedirSenha(erro) => {
                            this.update_in(cx, |this, window, cx| {
                                this.fase = Fase::Vendendo;
                                this.pedir_senha(erro, window, cx);
                            })
                            .ok();
                        }
                        Credencial::Falhou(texto) => {
                            this.update_in(cx, |this, window, cx| {
                                this.terminou(DesfechoCaixa::do_erro(&Erro::Uso(texto)), window, cx);
                            })
                            .ok();
                        }
                        Credencial::Pronta(_) => {}
                    }
                    return;
                }
                Err(Falha::Qr(e)) => {
                    this.update_in(cx, |this, window, cx| {
                        this.terminou(DesfechoCaixa::do_erro(&Erro::Uso(e.texto())), window, cx);
                    })
                    .ok();
                    return;
                }
            };
            let pedido = this.update_in(cx, |this, window, cx| {
                let pedido = this.pedido_de_agora(lido);
                match &pedido {
                    Ok(_) => this.fase = Fase::Enviando(Etapa::Enviando),
                    Err(motivo) => {
                        this.fase = Fase::Vendendo;
                        this.erro = Some(motivo.clone());
                    }
                }
                window.refresh();
                cx.notify();
                pedido
            });
            // a janela fechou, ou o motivo ja' esta' na linha de erro do caixa: nada saiu
            let Ok(Ok(pedido)) = pedido else {
                return;
            };
            let trabalho = emitir_nfce(
                fabrica,
                preparo,
                config,
                qr,
                pedido,
                Modo::OfflineSeNecessario,
                IdentidadeDoCupom {
                    venda: Some(venda),
                    corrige,
                },
            );
            let d = match fora::rede(trabalho) {
                Some(tarefa) => tarefa.await.unwrap_or_else(|_| DesfechoCaixa::Recusada {
                    pendencias: vec![PendenciaCaixa {
                        mensagem: "A chamada à SEFAZ foi interrompida.".into(),
                        como_resolver: "Confira a lista de Notas antes de vender de novo: a nota pode ter ficado pendente.".into(),
                    }],
                }),
                None => DesfechoCaixa::Recusada {
                    pendencias: vec![PendenciaCaixa {
                        mensagem: "Não foi possível preparar a chamada de rede.".into(),
                        como_resolver: "Tente de novo: nada saiu da sua máquina.".into(),
                    }],
                },
            };
            this.update_in(cx, |this, window, cx| this.terminou(d, window, cx))
                .ok();
        })
        .detach();
    }

    /// O pedido do cupom com o dia de AGORA, ou a primeira pendencia: o Caixa aberto de um dia para o outro guardava o de quando
    /// abriu, e as aliquotas do IBS e da CBS sao as do dia.
    fn pedido_do_cupom(&mut self) -> Result<serde_json::Value, String> {
        self.contexto.hoje = self.servicos.hoje_na_uf(&self.config);
        self.cupom.pedido(&self.contexto).map_err(|pendencias| {
            pendencias.first().map_or_else(
                || "Faltam dados no cupom: confira os itens e o pagamento.".to_string(),
                |p| format!("{} {}", p.mensagem, p.como_resolver),
            )
        })
    }

    /// O pedido com a classificacao do IBS/CBS que o cadastro tem na hora do envio (`lido`), que a linha de comando, a API ou o
    /// MCP podem ter mudado com o Caixa aberto. O preco da etiqueta e o total sao os mesmos.
    pub(in crate::telas) fn pedido_de_agora(
        &mut self,
        lido: Lido,
    ) -> Result<serde_json::Value, String> {
        (self.cadastro).receber(lido, &mut self.aviso_cadastro, &mut self.leitura_ruim);
        if self.leitura_ruim {
            if let Some((_, m, como)) = sem_o_cadastro(&self.cupom.itens, &self.contexto) {
                return Err(format!("{m} {como}"));
            }
        }
        if (self.cadastro).seguir(&mut self.cupom.itens, &self.contexto) {
            self.gravar_antes_do_envio()?;
        }
        self.pedido_do_cupom()
    }

    /// Trata como a venda terminou: a venda feita (cupom, off-line, pendente) deixa o caixa pronto para a proxima; a recusada
    /// e a rejeitada deixam o cupom como estava para a correcao.
    fn terminou(&mut self, d: DesfechoCaixa, window: &mut Window, cx: &mut Context<Self>) {
        self.fase = Fase::Vendendo;
        let d = if self.cupom.corrige.is_some() {
            d.da_correcao()
        } else {
            d
        };
        if d.encerra_a_venda() {
            // a nota esta na pasta com o cupom dentro: o cupom do caixa nao pode virar uma segunda nota
            self.vendida.clone_from(&self.cupom.venda);
            self.limpar(window, cx);
            self.recarregar_pendentes(cx);
            self.atualizar_o_contexto(cx);
            cx.emit(EventoCaixa::NotaMudou);
        } else if self
            .cupom
            .corrige
            .as_ref()
            .is_some_and(|c| !self.servicos.ainda_se_corrige(&self.config, &c.chave))
        {
            // outra janela resolveu a nota: este cupom nao tem mais o que corrigir, e nao pode virar uma venda nova
            self.vendida.clone_from(&self.cupom.venda);
            self.limpar(window, cx);
            self.recarregar_pendentes(cx);
        }
        self.desfecho = Some(d);
        window.refresh();
        cx.notify();
    }

    // ---------------------------------------------------------------- senha

    fn pedir_senha(&mut self, erro: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        self.sub_senha = Some(cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| {
                this.sub_senha = None;
                this.senha_pedida = None;
                if matches!(evento, EventoSenha::Usada) {
                    let senha = dialogo.update(cx, |d, _| d.tomar());
                    this.executar(senha, window, cx);
                }
                // fechada sem a senha: a troca de empresa que esperava vale agora
                cx.notify();
            },
        ));
        self.senha_pedida = Some(dialogo.clone());
        DialogoSenha::abrir(&dialogo, window, cx);
    }
}

/// Por que nao se chegou ao envio.
enum Falha {
    /// O certificado ou a senha.
    Certificado(ErroTela),
    /// O QR Code (CSC).
    Qr(ErroTela),
}
