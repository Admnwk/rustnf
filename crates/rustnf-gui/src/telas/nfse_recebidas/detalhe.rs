// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O detalhe de uma NFS-e recebida. E' o MESMO detalhe da NFS-e emitida (as secoes de tomador, servico, valores e emissao e o
//! cartao da chave sao os de `detalhe_blocos` e `nfe::detalhe`), com o que e' das recebidas: o papel da empresa na nota, a
//! situacao, o intermediario, os eventos que o Ambiente Nacional entregou e o DANFSe (com a marca de cancelada ou de
//! substituida). So' LE: nenhuma acao envia coisa alguma. O PDF e a leitura do disco rodam fora da linha da tela.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, ClipboardItem, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, Styled as _,
};
use rustnf_app::notas::recebidas::{Papel, SituacaoRecebida};

use super::TelaNfseRecebidas;
use crate::modelo::certificado::Gravidade;
use crate::modelo::detalhe::LeituraDoXml;
use crate::modelo::nfse_recebidas::{
    papel_em_palavras, papel_gravidade, papel_por_extenso, situacao_em_palavras,
    situacao_gravidade, LinhaNfseRecebida,
};
use crate::servicos::{Destino, NfseRecebidaDaPasta};
use crate::telas::detalhe_blocos::{secoes, selo_do_ambiente};
use crate::telas::lista_recebidas::nota_de_rodape;
use crate::telas::nfe::detalhe::{botao_de_copiar_a_chave, cartao_da_chave, pedir_ao_sistema};
use crate::telas::pecas::{
    cartao, cor_da, faixa, linha_de_resumo, selo_de, titulo_do_bloco, Negrito as _,
};

/// O que o detalhe mostra.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Conteudo {
    /// Nenhuma nota escolhida.
    Vazio,
    /// Lendo a nota.
    Carregando,
    /// Nao deu para ler: a frase.
    Falha(String),
    /// Leu.
    Lida(Box<NfseRecebidaDaPasta>),
}

/// O DANFSe da nota escolhida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EstadoDoDanfse {
    /// Nada pedido.
    Parado,
    /// Gerando o PDF.
    Gerando,
    /// Nao deu para gerar (a frase esta em `erro`).
    Falhou,
}

fn sem(t: &str) -> String {
    if t.is_empty() {
        "-".to_string()
    } else {
        t.to_string()
    }
}

impl TelaNfseRecebidas {
    /// Le a nota `chave` fora da tela e a mostra.
    pub(super) fn ler_o_detalhe(&mut self, chave: &str, cx: &mut Context<Self>) {
        self.versao_do_detalhe += 1;
        let versao = self.versao_do_detalhe;
        self.detalhe = Conteudo::Carregando;
        self.erro = None;
        self.danfse = EstadoDoDanfse::Parado;
        self.chave_copiada = false;
        let (servicos, config, chave) = (
            Arc::clone(&self.servicos),
            self.config.clone(),
            chave.to_string(),
        );
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.ler_nfse_recebida(&config, &chave) })
                .await;
            this.update(cx, |this, cx| {
                // a pessoa escolheu outra nota enquanto esta era lida
                if this.versao_do_detalhe != versao {
                    return;
                }
                this.detalhe = match r {
                    Ok(n) => Conteudo::Lida(Box::new(n)),
                    Err(e) => Conteudo::Falha(e.texto()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Le de novo a nota aberta (a lista foi atualizada).
    pub(super) fn reler_o_detalhe(&mut self, cx: &mut Context<Self>) {
        if let Some(chave) = self.escolhida.clone() {
            let (danfse, copiada) = (self.danfse, self.chave_copiada);
            self.ler_o_detalhe(&chave, cx);
            self.danfse = danfse;
            self.chave_copiada = copiada;
        }
    }

    fn copiar_chave(&mut self, cx: &mut Context<Self>) {
        if let Conteudo::Lida(n) = &self.detalhe {
            cx.write_to_clipboard(ClipboardItem::new_string(n.registro.chave.clone()));
            self.chave_copiada = true;
            cx.notify();
        }
    }

    pub(super) fn abrir_o_danfse(&mut self, cx: &mut Context<Self>) {
        let Conteudo::Lida(n) = &self.detalhe else {
            return;
        };
        if self.danfse == EstadoDoDanfse::Gerando {
            return;
        }
        let chave = n.registro.chave.clone();
        self.danfse = EstadoDoDanfse::Gerando;
        self.erro = None;
        cx.notify();
        let da_nota = Some(chave.clone());
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.danfse_da_nfse_recebida(&config, &chave) })
                .await;
            this.update(cx, |this, cx| {
                // pela nota, nao pela leitura: "Atualizar" rele a mesma e deixava o botao girando
                if this.escolhida != da_nota {
                    return;
                }
                match r {
                    Ok(caminho) => {
                        this.danfse = EstadoDoDanfse::Parado;
                        pedir_ao_sistema(&this.servicos, Destino::Abrir, &caminho, cx);
                    }
                    Err(e) => {
                        this.danfse = EstadoDoDanfse::Falhou;
                        this.erro = Some(e.texto());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn mostrar_na_pasta(&mut self, cx: &mut Context<Self>) {
        let Conteudo::Lida(n) = &self.detalhe else {
            return;
        };
        let chave = n.registro.chave.clone();
        self.erro = None;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(
                    async move { servicos.caminho_do_xml_nfse_recebida(&config, &chave) },
                )
                .await;
            this.update(cx, |this, cx| {
                match r {
                    Ok(c) => pedir_ao_sistema(&this.servicos, Destino::Mostrar, &c, cx),
                    Err(e) => this.erro = Some(e.texto()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// As acoes da nota: so' o que le (abrir o DANFSe e ver o XML na pasta). Sem o XML na pasta nao ha o que abrir.
    fn acoes(&mut self, n: &NfseRecebidaDaPasta, cx: &mut Context<Self>) -> AnyElement {
        let gerando = self.danfse == EstadoDoDanfse::Gerando;
        let tem_xml = !matches!(n.leitura, LeituraDoXml::Ausente);
        h_flex()
            .id("nfse-recebidas-acoes-da-nota")
            .gap_2()
            .flex_wrap()
            .when(tem_xml, |d| {
                d.child(
                    Button::new("nfse-recebidas-abrir-danfse")
                        .label(if self.danfse == EstadoDoDanfse::Falhou {
                            "Tentar de novo o DANFSe"
                        } else {
                            "Abrir o DANFSe"
                        })
                        .icon(IconName::FileText)
                        .primary()
                        .loading(gerando)
                        .disabled(gerando)
                        .on_click(cx.listener(|this, _, _, cx| this.abrir_o_danfse(cx))),
                )
                .child(
                    Button::new("nfse-recebidas-mostrar-na-pasta")
                        .label("Mostrar na pasta")
                        .icon(IconName::FolderOpen)
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| this.mostrar_na_pasta(cx))),
                )
            })
            .into_any_element()
    }

    /// O que a nota pede da empresa, em uma frase (e a cor dela): a situacao primeiro, depois o papel.
    fn aviso_da_nota(
        l: &LinhaNfseRecebida,
        emitida_pelo_programa: bool,
    ) -> Option<(Gravidade, String)> {
        match (l.situacao, l.papel) {
            (SituacaoRecebida::Cancelada, _) => Some((
                Gravidade::Erro,
                "Esta nota foi cancelada: ela deixou de valer. O DANFSe sai com a marca de nota cancelada.".into(),
            )),
            (SituacaoRecebida::Substituida, _) => Some((
                Gravidade::Aviso,
                "Esta nota foi substituída por outra nota: a que vale agora é a nova. O DANFSe sai com a marca de nota substituída.".into(),
            )),
            (_, Papel::Emitente) if emitida_pelo_programa => Some((
                Gravidade::Neutro,
                "Esta nota foi emitida por este programa e também está na pasta de notas emitidas.".into(),
            )),
            (_, Papel::Emitente) => Some((
                Gravidade::Aviso,
                "Esta nota foi emitida em nome da sua empresa por outro sistema e não está na pasta de notas emitidas deste programa. Se não foi a sua empresa que a pediu, procure quem emite as suas notas.".into(),
            )),
            (_, Papel::Outro) => Some((Gravidade::Erro, papel_por_extenso(Papel::Outro).into())),
            _ => None,
        }
    }

    /// O que o indice traz, quando o XML nao esta legivel na pasta.
    fn cartao_do_resumo(n: &NfseRecebidaDaPasta, l: &LinhaNfseRecebida, cx: &App) -> AnyElement {
        let r = &n.registro;
        let parte = |nome: &str, doc: &str| {
            // CPF mascarado, como em toda tela (LGPD); o CNPJ segue inteiro. O XML guardado tem o documento completo
            let doc = if doc.is_empty() {
                String::new()
            } else {
                crate::modelo::mascara::documento_para_resumo(doc)
            };
            match (nome.trim().is_empty(), doc.is_empty()) {
                (true, true) => "-".to_string(),
                (false, true) => nome.trim().to_string(),
                (true, false) => doc,
                (false, false) => format!("{} ({doc})", nome.trim()),
            }
        };
        cartao(cx)
            .id("nfse-recebidas-detalhe-resumo")
            .child(titulo_do_bloco("O que o índice traz", cx))
            .child(linha_de_resumo(
                "Prestador",
                parte(&r.emitente_nome, &r.emitente),
                cx,
            ))
            .child(linha_de_resumo(
                "Tomador",
                parte(&r.tomador_nome, &r.tomador),
                cx,
            ))
            .child(linha_de_resumo("Emitida em", sem(&l.data), cx))
            .child(linha_de_resumo("Competência", sem(&l.competencia), cx))
            .child(linha_de_resumo(
                "Valor do serviço",
                format!("R$ {}", l.valor),
                cx,
            ))
            .into_any_element()
    }

    /// O intermediario e os eventos que o Ambiente Nacional entregou, em palavras.
    fn cartao_do_que_mais_ha(n: &NfseRecebidaDaPasta, cx: &App) -> Option<AnyElement> {
        let r = &n.registro;
        if r.intermediario.trim().is_empty() && r.eventos.is_empty() {
            return None;
        }
        let mut c = cartao(cx).id("nfse-recebidas-detalhe-eventos");
        if !r.intermediario.trim().is_empty() {
            c = c
                .child(titulo_do_bloco("Intermediário", cx))
                .child(linha_de_resumo(
                    "Documento",
                    crate::modelo::mascara::documento_para_resumo(&r.intermediario),
                    cx,
                ));
        }
        if !r.eventos.is_empty() {
            c = c.child(titulo_do_bloco("O que aconteceu com a nota", cx));
            for e in &r.eventos {
                let nome = if e.descricao().is_empty() {
                    format!("Evento {}", e.codigo)
                } else {
                    e.descricao().to_string()
                };
                c = c.child(
                    div()
                        .text_sm()
                        .child(format!("{nome} (nº {} do Ambiente Nacional)", e.nsu)),
                );
            }
        }
        Some(c.into_any_element())
    }

    fn corpo_da_nota(&mut self, n: &NfseRecebidaDaPasta, cx: &mut Context<Self>) -> AnyElement {
        let l = LinhaNfseRecebida::do_registro(&n.registro);
        let (ambiente, detalhe) = match &n.leitura {
            LeituraDoXml::Lida(d) => (d.ambiente, Some(d.as_ref().clone())),
            _ => (None, None),
        };
        let aviso_de_xml = match &n.leitura {
            LeituraDoXml::Ilegivel => Some(
                "O arquivo XML desta nota está na pasta, mas não é uma NFS-e legível. Os dados abaixo são os do índice.",
            ),
            LeituraDoXml::Ausente => Some(
                "O arquivo XML desta nota não está na pasta de notas: sem ele não há DANFSe. Os dados abaixo são os do índice. Busque de novo ou restaure o arquivo.",
            ),
            LeituraDoXml::Lida(_) => None,
        };
        let aviso = Self::aviso_da_nota(&l, n.emitida_pelo_programa);
        let botao_chave = botao_de_copiar_a_chave(self.chave_copiada)
            .on_click(cx.listener(|this, _, _, cx| this.copiar_chave(cx)));
        let chave_em_grupos = crate::modelo::chave::em_grupos(&n.registro.chave);
        let numero = if l.numero.is_empty() {
            "NFS-e".to_string()
        } else {
            format!("NFS-e {}", l.numero)
        };
        let mut coluna = v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xl().font_semibold().child(numero))
                    .child(
                        selo_de(
                            situacao_em_palavras(l.situacao),
                            cor_da(situacao_gravidade(l.situacao), cx),
                        )
                        .id("nfse-recebidas-selo-da-situacao"),
                    )
                    .child(
                        selo_de(
                            papel_em_palavras(l.papel),
                            cor_da(papel_gravidade(l.papel), cx),
                        )
                        .id("nfse-recebidas-selo-do-papel"),
                    )
                    .children(selo_do_ambiente(ambiente)),
            )
            .children(aviso.map(|(g, t)| faixa(g, t, cx).id("nfse-recebidas-aviso-da-nota")))
            .children(
                aviso_de_xml
                    .map(|t| faixa(Gravidade::Aviso, t, cx).id("nfse-recebidas-aviso-do-xml")),
            )
            .child(self.acoes(n, cx))
            .children(
                self.erro
                    .clone()
                    .map(|e| faixa(Gravidade::Erro, e, cx).id("nfse-recebidas-erro-do-detalhe")),
            )
            .child(cartao_da_chave(&chave_em_grupos, botao_chave, cx));
        match &detalhe {
            Some(d) => {
                for s in secoes(d, cx) {
                    coluna = coluna.child(s);
                }
            }
            None => coluna = coluna.child(Self::cartao_do_resumo(n, &l, cx)),
        }
        coluna
            .children(Self::cartao_do_que_mais_ha(n, cx))
            .child(nota_de_rodape(
                "Os dados vêm do XML que o Ambiente Nacional entregou. O DANFSe é gerado por este programa a partir dele. Esta tela só lê: nada é enviado.",
                cx,
            ))
            .into_any_element()
    }

    /// O corpo do painel do detalhe.
    pub(super) fn corpo_do_detalhe(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let corpo: AnyElement = match self.detalhe.clone() {
            Conteudo::Vazio => div()
                .id("nfse-recebidas-detalhe-vazio")
                .p_8()
                .text_sm()
                .text_color(muted)
                .child("Escolha uma nota para ver o detalhe.")
                .into_any_element(),
            Conteudo::Carregando => h_flex()
                .id("nfse-recebidas-detalhe-carregando")
                .p_8()
                .gap_2()
                .text_sm()
                .text_color(muted)
                .child(Icon::new(IconName::LoaderCircle))
                .child("Lendo a nota...")
                .into_any_element(),
            Conteudo::Falha(t) => faixa(Gravidade::Erro, t, cx)
                .id("nfse-recebidas-detalhe-falhou")
                .into_any_element(),
            Conteudo::Lida(n) => self.corpo_da_nota(&n, cx),
        };
        v_flex()
            .id("nfse-recebidas-detalhe-da-nota")
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .gap_4()
            .child(corpo)
            .into_any_element()
    }
}
