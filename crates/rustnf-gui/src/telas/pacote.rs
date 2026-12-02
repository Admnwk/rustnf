// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Pacote do mês para o contador": o diálogo que escolhe o mês (os três últimos fechados ou outro), mostra o que vai
//! entrar ANTES de gravar e grava o `.zip` onde a pessoa mandar. Ler a pasta e gravar rodam fora da linha da tela. O
//! mesmo diálogo serve às telas das NFS-e, das NF-e e das NFC-e: o pacote leva os três modelos do mês.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window,
};
use rustnf_app::config::Config;
use rustnf_app::notas::SelecaoDoMes;

use super::pecas::faixa;
use crate::modelo::certificado::Gravidade;
use crate::modelo::pacote::{
    frase_da_data, frase_do_resumo, ler_outro_mes, linhas_da_previa, meses_fechados,
    nome_do_arquivo, rotulo_do_mes, MESES_OFERECIDOS,
};
use crate::servicos::{Destino, ErroTela, Servicos};

/// O que a leitura do mês escolhido deu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Previa {
    /// Lendo a pasta de notas.
    Lendo,
    /// Leu: o que entraria no pacote.
    Pronta(Box<SelecaoDoMes>),
    /// Nao deu para ler: a frase diz por que.
    Falha(String),
}

/// Onde o diálogo está.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fase {
    /// A pessoa escolhe o mês.
    Escolhendo,
    /// Gravando o `.zip`.
    Gravando,
    /// Terminou (ou falhou): a frase, e a pasta onde o arquivo ficou.
    Fim(Gravidade, String, Option<PathBuf>),
}

/// O diálogo do pacote do mês.
pub(super) struct PacoteDoMes {
    servicos: Arc<Servicos>,
    config: Config,
    /// Os meses fechados que o diálogo oferece em botões, do mais recente para o mais antigo.
    pub(super) meses: Vec<String>,
    /// O mês escolhido (`AAAA-MM`).
    pub(super) mes: Option<String>,
    /// "Outro mês" está escolhido: a pessoa digita mês e ano.
    pub(super) outro: bool,
    entrada: Entity<InputState>,
    pub(super) previa: Previa,
    pub(super) fase: Fase,
    versao: u64,
    _sub: Subscription,
}

impl PacoteDoMes {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entrada = cx.new(|cx| InputState::new(window, cx).placeholder("mm/aaaa"));
        let sub = cx.subscribe_in(
            &entrada,
            window,
            |this, entrada, evento: &InputEvent, _, cx| {
                if matches!(evento, InputEvent::Change) && this.outro {
                    let texto = entrada.read(cx).value().to_string();
                    this.digitou(&texto, cx);
                }
            },
        );
        Self {
            servicos,
            config: Config::default(),
            meses: Vec::new(),
            mes: None,
            outro: false,
            entrada,
            previa: Previa::Lendo,
            fase: Fase::Escolhendo,
            versao: 0,
            _sub: sub,
        }
    }

    pub(super) fn definir_config(&mut self, config: Config) {
        self.config = config;
    }

    /// Há pasta de notas: sem ela o pacote não tem de onde sair.
    pub(super) fn tem_pasta(&self) -> bool {
        !self.config.notas.pasta.trim().is_empty()
    }

    /// O mês escolhido não tem nota nenhuma (ou ainda não foi lido).
    pub(super) fn pode_salvar(&self) -> bool {
        matches!(&self.previa, Previa::Pronta(s) if !s.vazia()) && self.fase == Fase::Escolhendo
    }

    /// Abre o diálogo com o último mês fechado escolhido.
    pub(super) fn abrir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tem_pasta() {
            return;
        }
        let hoje = self.servicos.contexto_da_nota(&self.config).hoje_iso;
        self.meses = meses_fechados(&hoje, MESES_OFERECIDOS);
        self.outro = false;
        self.fase = Fase::Escolhendo;
        self.entrada.update(cx, |e, cx| e.set_value("", window, cx));
        self.escolher(self.meses.first().cloned(), cx);
        let ent = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let c = ent.read(cx);
            let ocupado = c.fase == Fase::Gravando;
            let fim = matches!(c.fase, Fase::Fim(..));
            let pode = c.pode_salvar();
            let corpo = c.corpo(&ent, cx);
            let e_salvar = ent.clone();
            dialog
                .title("Pacote do mês para o contador")
                .w(px(600.))
                .keyboard(!ocupado)
                .overlay_closable(false)
                .close_button(!ocupado)
                .child(corpo)
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("pacote-fechar")
                                .label(if fim { "Fechar" } else { "Cancelar" })
                                .outline()
                                .disabled(ocupado)
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .when(!fim, |f| {
                            f.child(
                                Button::new("pacote-salvar")
                                    .label("Salvar...")
                                    .primary()
                                    .loading(ocupado)
                                    .disabled(!pode)
                                    .on_click(move |_, window, cx| {
                                        e_salvar.update(cx, |c, cx| c.salvar(window, cx));
                                    }),
                            )
                        }),
                )
        });
    }

    /// Escolhe o mês `mes` e lê o que entraria nele.
    pub(super) fn escolher(&mut self, mes: Option<String>, cx: &mut Context<Self>) {
        self.mes.clone_from(&mes);
        self.versao += 1;
        let Some(mes) = mes else {
            self.previa = Previa::Falha("Informe o mês e o ano, por exemplo 11/2026.".into());
            cx.notify();
            return;
        };
        self.previa = Previa::Lendo;
        cx.notify();
        let versao = self.versao;
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(async move { servicos.pacote_do_mes(&config, &mes) })
                .await;
            this.update(cx, |this, cx| {
                if this.versao != versao {
                    return;
                }
                this.previa = match r {
                    Ok(sel) => Previa::Pronta(Box::new(sel)),
                    Err(e) => Previa::Falha(e.texto()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A pessoa digitou o "outro mês".
    fn digitou(&mut self, texto: &str, cx: &mut Context<Self>) {
        match ler_outro_mes(texto) {
            Some(mes) => self.escolher(Some(mes), cx),
            None => {
                self.versao += 1;
                self.mes = None;
                self.previa = Previa::Falha(if texto.trim().is_empty() {
                    "Digite o mês e o ano, por exemplo 11/2026.".into()
                } else {
                    "Esse mês não vale. Digite o mês e o ano, por exemplo 11/2026.".into()
                });
                cx.notify();
            }
        }
    }

    /// Os botões de mês foram mexidos: `i` e' o botão marcado (o último e' "Outro mês").
    fn marcou(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.fase != Fase::Escolhendo {
            return;
        }
        if let Some(mes) = self.meses.get(i).cloned() {
            self.outro = false;
            self.escolher(Some(mes), cx);
        } else {
            self.outro = true;
            let texto = self.entrada.read(cx).value().to_string();
            self.digitou(&texto, cx);
            self.entrada.focus_handle(cx).focus(window, cx);
        }
    }

    /// "Salvar...": pergunta onde gravar o `.zip` (com o nome sugerido) e grava.
    pub(super) fn salvar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(mes), true) = (self.mes.clone(), self.pode_salvar()) else {
            return;
        };
        let pasta = PathBuf::from(self.config.notas.pasta.trim());
        let recebe = cx.prompt_for_new_path(&pasta, Some(&nome_do_arquivo(&mes)));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(destino))) = recebe.await {
                this.update(cx, |this, cx| this.gravar_em(destino, cx)).ok();
            }
        })
        .detach();
    }

    /// Grava o `.zip` do mês escolhido em `destino`, fora da linha da tela.
    pub(super) fn gravar_em(&mut self, destino: PathBuf, cx: &mut Context<Self>) {
        let Previa::Pronta(selecao) = self.previa.clone() else {
            return;
        };
        if !self.pode_salvar() {
            return;
        }
        self.fase = Fase::Gravando;
        cx.notify();
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_spawn(
                    async move { servicos.gravar_pacote(&config, &selecao, &destino) },
                )
                .await;
            this.update(cx, |this, cx| {
                this.fase = match r {
                    Ok(Some(resumo)) => Fase::Fim(
                        Gravidade::Ok,
                        frase_do_resumo(&resumo),
                        resumo.caminho.parent().map(std::path::Path::to_path_buf),
                    ),
                    Ok(None) => Fase::Fim(
                        Gravidade::Aviso,
                        "Não há nota nesse mês: nenhum arquivo foi criado.".into(),
                        None,
                    ),
                    Err(e @ ErroTela::GravacaoDoArquivo) => Fase::Fim(
                        Gravidade::Erro,
                        format!("{} O pacote não foi gravado.", e.texto()),
                        None,
                    ),
                    Err(e) => Fase::Fim(Gravidade::Erro, e.texto(), None),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Abrir a pasta": pede ao sistema que abra a pasta onde o `.zip` ficou.
    fn abrir_a_pasta(&mut self, cx: &mut Context<Self>) {
        if let Fase::Fim(_, _, Some(pasta)) = &self.fase {
            if self.servicos.abridor().pedir(Destino::Abrir, pasta) {
                cx.open_with_system(pasta);
            }
        }
    }

    /// O corpo do diálogo, refeito a cada desenho a partir do estado.
    fn corpo(&self, ent: &Entity<Self>, cx: &App) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        if let Fase::Fim(gravidade, frase, pasta) = &self.fase {
            let e = ent.clone();
            return v_flex()
                .id("pacote-fim")
                .gap_3()
                .child(faixa(*gravidade, frase.clone(), cx))
                .when(pasta.is_some(), |d| {
                    d.child(
                        h_flex().child(
                            Button::new("pacote-abrir-pasta")
                                .label("Abrir a pasta")
                                .outline()
                                .small()
                                .on_click(move |_, _, cx| {
                                    e.update(cx, |c, cx| c.abrir_a_pasta(cx));
                                }),
                        ),
                    )
                })
                .into_any_element();
        }
        let ocupado = self.fase == Fase::Gravando;
        let marcado = if self.outro {
            self.meses.len()
        } else {
            self.mes
                .as_ref()
                .and_then(|m| self.meses.iter().position(|x| x == m))
                .unwrap_or(usize::MAX)
        };
        let e = ent.clone();
        let rotulos: Vec<String> = self
            .meses
            .iter()
            .map(|m| rotulo_do_mes(m))
            .chain(std::iter::once("Outro mês".to_string()))
            .collect();
        let meses = ToggleGroup::new("pacote-meses")
            .segmented()
            .single()
            .children(rotulos.into_iter().enumerate().map(|(i, r)| {
                Toggle::new(SharedString::from(format!("pacote-mes-{i}")))
                    .label(r)
                    .checked(i == marcado)
            }))
            .on_click(move |estados: &Vec<bool>, window, cx| {
                if let Some(i) = estados.iter().position(|marcou| *marcou) {
                    e.update(cx, |c, cx| c.marcou(i, window, cx));
                }
            });
        let previa: AnyElement = match &self.previa {
            Previa::Lendo => div()
                .id("pacote-previa")
                .text_sm()
                .text_color(muted)
                .child("Lendo a pasta de notas...")
                .into_any_element(),
            Previa::Falha(t) => div()
                .id("pacote-previa")
                .text_sm()
                .text_color(muted)
                .child(t.clone())
                .into_any_element(),
            Previa::Pronta(sel) => v_flex()
                .id("pacote-previa")
                .gap_1()
                .text_sm()
                .children(linhas_da_previa(sel).into_iter().map(|l| div().child(l)))
                .into_any_element(),
        };
        v_flex()
            .id("pacote-corpo")
            .gap_3()
            .child(
                div().text_sm().child(
                    "Um arquivo .zip com os XML, os eventos e a lista das notas de um mês, para mandar ao contador. Escolha o mês:",
                ),
            )
            .child(meses)
            .when(self.outro, |d| {
                d.child(
                    div()
                        .w(px(160.))
                        .child(Input::new(&self.entrada).id("pacote-outro-mes").disabled(ocupado)),
                )
            })
            .child(
                div()
                    .id("pacote-data")
                    .text_xs()
                    .text_color(muted)
                    .child(frase_da_data(rustnf_app::notas::Por::Competencia)),
            )
            .child(previa)
            .into_any_element()
    }
}
