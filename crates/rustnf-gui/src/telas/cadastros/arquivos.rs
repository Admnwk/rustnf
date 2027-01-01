// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importar e exportar os cadastros (CSV e JSON, os mesmos da linha de comando). O dialogo de arquivo e' o do sistema
//! (`App::prompt_for_paths` e `App::prompt_for_new_path`, o mesmo que a janela ja usa para o certificado); o caminho tambem
//! pode ser colado. Importar mostra ANTES o que vai entrar, oferece "substituir os que ja existem" (desligado de inicio) e,
//! se alguma linha for recusada, lista cada uma: nada e' gravado pela metade (tudo ou nada e' da aplicacao).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, WindowExt as _,
};
use gpui_kit::{
    div, px, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, PathPromptOptions, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window,
};
use rustnf_app::cadastros::{Cliente, Formato, Servico};

use super::{Aba, TelaCadastros};
use crate::modelo::cadastro_form::erro_geral;
use crate::modelo::cadastro_linhas::{clientes, importacao_em_palavras, servicos};
use crate::modelo::certificado::Gravidade;
use crate::servicos::PrevisaoDoArquivo;
use crate::telas::pecas::{cartao, faixa, Negrito as _};

/// O que se sabe de um arquivo de importacao: o que a aplicacao diria dele, ou por que nao serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::telas) enum Conferido {
    /// A aplicacao leu e conferiu o arquivo.
    Previsto {
        /// O texto, o formato e o que a importacao faria.
        previsao: PrevisaoDoArquivo,
        /// A previsao e' de clientes (senao, de servicos).
        de_clientes: bool,
    },
    /// O arquivo nao serve: a frase diz por que.
    Recusado(String),
}

/// O cartao de importar e exportar.
pub(in crate::telas) struct EstadoDeArquivos {
    aberto: bool,
    caminho: Entity<InputState>,
    /// "Substituir os cadastros que ja existem": desligado de inicio.
    pub(in crate::telas) substituir: bool,
    conferindo: bool,
    /// Conta as conferencias: so' vale a resposta da ultima, e mudar o arquivo, a opcao, a aba ou a pasta a invalida.
    vez: u64,
    pub(in crate::telas) conferido: Option<Conferido>,
    /// O que o ultimo importar ou exportar fez, em palavras.
    pub(in crate::telas) resultado: Option<String>,
}

impl EstadoDeArquivos {
    pub(in crate::telas) fn new(
        window: &mut Window,
        cx: &mut Context<TelaCadastros>,
        subs: &mut Vec<Subscription>,
    ) -> Self {
        let caminho = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Cole aqui o caminho do arquivo (.csv ou .json)")
        });
        subs.push(
            cx.subscribe_in(&caminho, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    // a conferencia e' de outro arquivo: Importar gravaria o anterior com este no campo
                    this.arquivos.esquecer_a_conferencia();
                    cx.notify();
                }
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.conferir_arquivo(window, cx);
                }
            }),
        );
        Self {
            aberto: false,
            caminho,
            substituir: false,
            conferindo: false,
            vez: 0,
            conferido: None,
            resultado: None,
        }
    }

    /// O cartao esta aberto.
    pub(in crate::telas) fn aberto(&self) -> bool {
        self.aberto
    }

    /// Fecha o cartao e esquece o que ele sabia.
    pub(in crate::telas) fn fechar(&mut self) {
        self.aberto = false;
        self.esquecer_a_conferencia();
        self.resultado = None;
        self.substituir = false;
    }

    /// O que foi conferido (ou esta' sendo) ja' nao vale: outro arquivo, outra opcao, outra aba ou outra pasta.
    pub(in crate::telas) fn esquecer_a_conferencia(&mut self) {
        self.vez += 1;
        self.conferindo = false;
        self.conferido = None;
    }

    /// A importacao pode ser feita: o arquivo foi conferido, nenhuma linha foi recusada e ha o que importar.
    pub(in crate::telas) fn pode_importar(&self) -> bool {
        matches!(
            &self.conferido,
            Some(Conferido::Previsto { previsao, .. })
                if previsao.previsao.recusadas.is_empty()
                    && previsao.previsao.importacao.criados + previsao.previsao.importacao.substituidos > 0
        )
    }
}

impl TelaCadastros {
    /// Abre ou fecha o cartao de importar e exportar.
    pub(in crate::telas) fn alternar_arquivos(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.arquivos.aberto {
            self.arquivos.fechar();
        } else if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, |t, window, cx| {
                t.alternar_arquivos(window, cx);
            });
            return;
        } else {
            self.edicao = super::Edicao::Nenhuma;
            self.arquivos.fechar();
            self.arquivos.aberto = true;
            self.arquivos
                .caminho
                .update(cx, |e, cx| e.set_value("", window, cx));
        }
        cx.notify();
    }

    fn de_clientes(&self) -> bool {
        self.aba == Aba::Clientes
    }

    /// O dialogo de arquivo do sistema: a pessoa escolhe o que importar.
    pub(in crate::telas) fn escolher_arquivo(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let recebe = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Escolher o arquivo".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(caminhos))) = recebe.await {
                if let Some(caminho) = caminhos.into_iter().next() {
                    this.update_in(cx, |this, window, cx| {
                        let texto = caminho.to_string_lossy().into_owned();
                        this.arquivos
                            .caminho
                            .update(cx, |e, cx| e.set_value(texto, window, cx));
                        this.conferir_arquivo(window, cx);
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    /// Le o arquivo do campo e mostra o que a importacao faria, sem gravar nada.
    pub(in crate::telas) fn conferir_arquivo(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // a de antes, pronta ou no ar, era de outro pedido: ate' esta responder nao ha' o que importar
        self.arquivos.esquecer_a_conferencia();
        let vez = self.arquivos.vez;
        let texto = self
            .arquivos
            .caminho
            .read(cx)
            .value()
            .trim()
            .trim_matches('"')
            .to_string();
        self.arquivos.resultado = None;
        if texto.is_empty() {
            self.arquivos.conferido = Some(Conferido::Recusado(
                "Escolha o arquivo, ou cole o caminho dele no campo.".into(),
            ));
            cx.notify();
            return;
        }
        self.arquivos.conferindo = true;
        let caminho = PathBuf::from(texto);
        let no_campo = self.arquivos.caminho.read(cx).value().to_string();
        let (substituir, de_clientes) = (self.arquivos.substituir, self.de_clientes());
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    if de_clientes {
                        servicos.prever_importacao::<Cliente>(&config, &caminho, substituir)
                    } else {
                        servicos.prever_importacao::<Servico>(&config, &caminho, substituir)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.arquivos.vez != vez {
                    return;
                }
                this.arquivos.conferindo = false;
                if this.arquivos.caminho.read(cx).value().as_ref() != no_campo.as_str() {
                    // o caminho mudou enquanto o arquivo era lido
                    cx.notify();
                    return;
                }
                this.arquivos.conferido = Some(match r {
                    Ok(previsao) => Conferido::Previsto {
                        previsao,
                        de_clientes,
                    },
                    Err(e) => Conferido::Recusado(e.texto()),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Liga ou desliga "substituir os que ja existem" e confere de novo o que ja estava conferido.
    fn alternar_substituir(&mut self, valor: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.arquivos.substituir = valor;
        if self.arquivos.conferido.is_some() || self.arquivos.conferindo {
            self.conferir_arquivo(window, cx);
        }
        cx.notify();
    }

    /// Importa o que foi conferido: o MESMO texto, tudo ou nada.
    pub(in crate::telas) fn importar_agora(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Conferido::Previsto {
            previsao,
            de_clientes,
        }) = self.arquivos.conferido.clone()
        else {
            return;
        };
        if !self.arquivos.pode_importar() || self.salvando {
            return;
        }
        self.salvando = true;
        let substituir = self.arquivos.substituir;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let pasta = config.clone();
            let r = cx
                .background_spawn(async move {
                    if de_clientes {
                        servicos.importar_cadastro::<Cliente>(
                            &config,
                            &previsao.texto,
                            previsao.formato,
                            substituir,
                        )
                    } else {
                        servicos.importar_cadastro::<Servico>(
                            &config,
                            &previsao.texto,
                            previsao.formato,
                            substituir,
                        )
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.salvando = false;
                if crate::servicos::outra_pasta(&this.config, &pasta) {
                    // a tela ja' e' de outra pasta: o que a importacao fez nao e' dela
                    let aviso = match r {
                        Ok(feito) => Notification::success(format!(
                            "{}, no cadastro da pasta de notas de antes.",
                            importacao_em_palavras(feito, de_clientes)
                        ))
                        .title("Importação concluída"),
                        Err(e) => Notification::warning(e.texto())
                            .title("Nada foi importado na pasta de notas de antes"),
                    };
                    window.push_notification(aviso.autohide(false), cx);
                    cx.notify();
                    return;
                }
                match r {
                    Ok(feito) => {
                        let frase = importacao_em_palavras(feito, de_clientes);
                        this.arquivos.conferido = None;
                        this.arquivos.resultado = Some(format!("Importado: {frase}."));
                        window.push_notification(
                            Notification::success(frase).title("Importação concluída"),
                            cx,
                        );
                        this.recarregar(cx);
                    }
                    Err(e) => {
                        // a pasta mudou desde a conferencia: nada foi gravado, e a pessoa confere de novo
                        this.arquivos.conferido = Some(Conferido::Recusado(e.texto()));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O dialogo de "salvar como" do sistema, e a exportacao para o caminho escolhido.
    fn escolher_destino(&mut self, formato: Formato, window: &mut Window, cx: &mut Context<Self>) {
        let dia = self.servicos.agora().format("%Y-%m-%d").to_string();
        let extensao = if formato == Formato::Csv {
            "csv"
        } else {
            "json"
        };
        let nome = if self.de_clientes() {
            format!("clientes-{dia}.{extensao}")
        } else {
            format!("servicos-{dia}.{extensao}")
        };
        let pasta = PathBuf::from(self.config.notas.pasta.trim());
        let recebe = cx.prompt_for_new_path(&pasta, Some(&nome));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(caminho))) = recebe.await {
                this.update_in(cx, |this, _, cx| this.exportar_para(caminho, formato, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Exporta todos os cadastros da aba para o arquivo e diz o que gravou (o nome do arquivo, quantos).
    pub(in crate::telas) fn exportar_para(
        &mut self,
        caminho: PathBuf,
        formato: Formato,
        cx: &mut Context<Self>,
    ) {
        let de_clientes = self.de_clientes();
        let (servicos_, config) = (Arc::clone(&self.servicos), self.config.clone());
        let nome = caminho
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.arquivos.resultado = None;
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    if de_clientes {
                        servicos_.exportar_cadastro::<Cliente>(&config, formato, &caminho)
                    } else {
                        servicos_.exportar_cadastro::<Servico>(&config, formato, &caminho)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.arquivos.resultado = Some(match r {
                    Ok(n) => format!(
                        "Exportei {} para {nome}.",
                        if de_clientes {
                            clientes(n)
                        } else {
                            servicos(n)
                        }
                    ),
                    Err(e) => e.texto(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------------ desenho

    /// O cartao de importar e exportar.
    pub(in crate::telas) fn cartao_de_arquivos(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let de_clientes = self.de_clientes();
        let o_que = if de_clientes { "clientes" } else { "serviços" };
        let mut c = cartao(cx)
            .id("cadastros-arquivos")
            .child(div().font_semibold().child(format!("Importar ou exportar {o_que}")))
            .child(div().text_sm().text_color(muted).child(
                "O arquivo é CSV (planilha, separado por ponto e vírgula) ou JSON, o mesmo da linha de comando. Importar é tudo ou nada: se uma linha for recusada, nada entra.",
            ))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.arquivos.caminho).id("cadastros-caminho")),
                    )
                    .child(
                        Button::new("cadastros-escolher-arquivo")
                            .label("Escolher o arquivo...")
                            .icon(IconName::FolderOpen)
                            .outline()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.escolher_arquivo(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cadastros-conferir-arquivo")
                            .label("Conferir")
                            .outline()
                            .loading(self.arquivos.conferindo)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.conferir_arquivo(window, cx);
                            })),
                    ),
            )
            .child(
                Switch::new("cadastros-substituir")
                    .checked(self.arquivos.substituir)
                    .label("Substituir os cadastros que já existem")
                    .on_click(cx.listener(|this, marcado: &bool, window, cx| {
                        this.alternar_substituir(*marcado, window, cx);
                    })),
            )
            .child(div().text_xs().text_color(muted).child(
                "Desligado: se algum apelido (ou código) do arquivo já existe, nada é importado.",
            ));
        match self.arquivos.conferido.clone() {
            None => {}
            Some(Conferido::Recusado(t)) => {
                c = c.child(faixa(Gravidade::Erro, t, cx).id("cadastros-arquivo-recusado"));
            }
            Some(Conferido::Previsto {
                previsao,
                de_clientes,
            }) => {
                if previsao.previsao.recusadas.is_empty() {
                    c = c.child(
                        faixa(
                            Gravidade::Ok,
                            format!(
                                "Vão entrar: {}.",
                                importacao_em_palavras(previsao.previsao.importacao, de_clientes)
                            ),
                            cx,
                        )
                        .id("cadastros-arquivo-previsto"),
                    );
                } else {
                    let n = previsao.previsao.recusadas.len();
                    let mut linhas = v_flex()
                        .id("cadastros-linhas-recusadas")
                        .test_support()
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border);
                    for l in &previsao.previsao.recusadas {
                        linhas = linhas.child(div().text_sm().child(erro_geral(l)));
                    }
                    c = c
                        .child(
                            faixa(
                                Gravidade::Erro,
                                format!(
                                    "Nada será importado: {} {}.",
                                    n,
                                    if n == 1 {
                                        "linha foi recusada"
                                    } else {
                                        "linhas foram recusadas"
                                    }
                                ),
                                cx,
                            )
                            .id("cadastros-arquivo-recusas"),
                        )
                        .child(linhas);
                }
            }
        }
        if let Some(r) = self.arquivos.resultado.clone() {
            c = c.child(faixa(Gravidade::Ok, r, cx).id("cadastros-arquivo-resultado"));
        }
        let pode = self.arquivos.pode_importar();
        c.child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("cadastros-importar-agora")
                        .label("Importar")
                        .icon(IconName::Check)
                        .primary()
                        .disabled(!pode || self.salvando)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.importar_agora(window, cx);
                        })),
                )
                .child(
                    Button::new("cadastros-exportar-csv")
                        .label("Exportar em CSV")
                        .outline()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.escolher_destino(Formato::Csv, window, cx);
                        })),
                )
                .child(
                    Button::new("cadastros-exportar-json")
                        .label("Exportar em JSON")
                        .outline()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.escolher_destino(Formato::Json, window, cx);
                        })),
                )
                .child(
                    Button::new("cadastros-fechar-arquivos")
                        .label("Fechar")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.alternar_arquivos(window, cx);
                        })),
                ),
        )
        .child(div().text_xs().text_color(muted).child(
            "O arquivo exportado leva os documentos inteiros (CPF e CNPJ): guarde-o em lugar seguro.",
        ))
        .into_any_element()
    }

    /// Digita o caminho do arquivo no campo (os testes).
    #[cfg(test)]
    pub(in crate::telas) fn digitar_caminho(
        &mut self,
        caminho: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let texto = caminho.to_string();
        self.arquivos
            .caminho
            .update(cx, |e, cx| e.set_value(texto, window, cx));
    }
}
