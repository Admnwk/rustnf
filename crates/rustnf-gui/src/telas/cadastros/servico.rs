// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O formulario do servico: o mesmo jeito do cliente, com a busca do codigo na Lista Nacional e a sugestao de NBS, `cIndOp`
//! e `cClassTrib` que a Nova nota ja tem (so' preenche campo vazio, nunca escolhe calada). Guardar e' `Conjunto::gravar`: a
//! conferencia e' do cadastro da aplicacao.

use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::form::{v_form, Field};
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use rustnf_app::cadastros::{Modo, Servico};

use super::{Aba, Edicao, TelaCadastros};
use crate::modelo::cadastro_form::{erro_do_servico, CampoServico, FormServico};
use crate::modelo::cadastro_sugestao::sugerir_do_formulario;
use crate::modelo::certificado::Gravidade;
use crate::modelo::nota::CampoNota;
use crate::modelo::sugestao::{descricao_do_nbs, descricao_do_servico, EstadoDoItem};
use crate::servicos::ErroDoCadastro;
use crate::telas::pecas::{campo, cartao, faixa, grupo, Negrito as _};

impl TelaCadastros {
    // ------------------------------------------------------------------------------------------ abrir

    /// "Serviço novo": formulario vazio.
    pub(in crate::telas) fn novo_servico(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.novo_servico(window, cx);
            });
            return;
        }
        self.abrir_servico(Edicao::NovoServico, FormServico::novo(), window, cx);
    }

    /// Abre o formulario do servico novo ja preenchido (o "Guardar como servico" da nota); nada e' gravado ate Guardar.
    pub(in crate::telas) fn novo_servico_com(
        &mut self,
        form: FormServico,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.novo_servico_com(form.clone(), window, cx);
            });
            return;
        }
        if self.aba != Aba::Servicos {
            self.escolher_aba(Aba::Servicos, window, cx);
        }
        self.abrir_servico(Edicao::NovoServico, form, window, cx);
        self.recarregar(cx);
    }

    /// Abre o servico de codigo `codigo` para editar.
    pub(in crate::telas) fn editar_servico(
        &mut self,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pedido = codigo.to_owned();
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.editar_servico(&pedido, window, cx);
            });
            return;
        }
        let Some(s) = self
            .servicos_achados
            .iter()
            .find(|s| s.codigo == codigo)
            .cloned()
        else {
            return;
        };
        self.abrir_servico(
            Edicao::EditarServico(s.codigo.clone()),
            FormServico::do_servico(&s),
            window,
            cx,
        );
        self.servico_aberto = Some(s);
    }

    fn abrir_servico(
        &mut self,
        edicao: Edicao,
        form: FormServico,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edicao = edicao;
        self.abertura += 1;
        self.form_servico = form;
        self.servico_aberto = None;
        self.erros_servico.clear();
        self.erro_geral = None;
        self.aviso = None;
        self.resultados_da_lista.clear();
        self.arquivos.fechar();
        self.busca_da_lista
            .update(cx, |e, cx| e.set_value("", window, cx));
        for c in CampoServico::TODOS {
            let texto = self.form_servico.texto(c);
            self.por_no_campo_do_servico(c, &texto, window, cx);
        }
        self.sugestao = sugerir_do_formulario(&self.form_servico);
        cx.notify();
    }

    fn por_no_campo_do_servico(
        &self,
        c: CampoServico,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if c == CampoServico::Descricao {
            let texto = texto.to_string();
            self.descricao_do_servico
                .update(cx, |e, cx| e.set_value(texto, window, cx));
        } else if let Some(e) = self.entradas_servico.get(&c) {
            crate::telas::digitacao::reescrever(e, texto, window, cx);
        }
    }

    // ------------------------------------------------------------------------------------------ digitar

    pub(in crate::telas) fn ao_digitar_servico(
        &mut self,
        c: CampoServico,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.edicao.e_de_servico() {
            return;
        }
        let normal = self.form_servico.definir(c, texto);
        if normal != texto {
            self.por_no_campo_do_servico(c, &normal, window, cx);
        }
        self.erros_servico.remove(&c);
        self.erro_geral = None;
        if matches!(
            c,
            CampoServico::Ctribnac
                | CampoServico::Nbs
                | CampoServico::CindOp
                | CampoServico::ClassTrib
        ) {
            self.sugestao = sugerir_do_formulario(&self.form_servico);
        }
        cx.notify();
    }

    /// Ao sair do campo, o cadastro confere SO' aquele campo.
    pub(in crate::telas) fn ao_sair_do_servico(&mut self, c: CampoServico, cx: &mut Context<Self>) {
        if !self.edicao.e_de_servico() {
            return;
        }
        match self.form_servico.conferir_campo(c) {
            Some(m) => {
                self.erros_servico.insert(c, m);
            }
            None => {
                self.erros_servico.remove(&c);
            }
        }
        cx.notify();
    }

    /// Escolhe um servico da Lista Nacional: poe o codigo no campo.
    fn escolher_da_lista(&mut self, codigo: &str, window: &mut Window, cx: &mut Context<Self>) {
        let normal = self.form_servico.definir(CampoServico::Ctribnac, codigo);
        self.por_no_campo_do_servico(CampoServico::Ctribnac, &normal, window, cx);
        self.busca_da_lista
            .update(cx, |e, cx| e.set_value("", window, cx));
        self.resultados_da_lista.clear();
        self.erros_servico.remove(&CampoServico::Ctribnac);
        self.sugestao = sugerir_do_formulario(&self.form_servico);
        cx.notify();
    }

    /// Escolhe um dos NBS que o anexo traz para o servico.
    fn escolher_nbs(&mut self, nbs: &str, window: &mut Window, cx: &mut Context<Self>) {
        let normal = self.form_servico.definir(CampoServico::Nbs, nbs);
        self.por_no_campo_do_servico(CampoServico::Nbs, &normal, window, cx);
        self.erros_servico.remove(&CampoServico::Nbs);
        self.sugestao = sugerir_do_formulario(&self.form_servico);
        cx.notify();
    }

    /// "Usar a sugestao": preenche so' os campos vazios.
    pub(in crate::telas) fn aceitar_sugestao(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let feitos = self.sugestao.aceitar(&mut self.form_servico);
        for c in feitos {
            let texto = self.form_servico.texto(c);
            self.por_no_campo_do_servico(c, &texto, window, cx);
            self.erros_servico.remove(&c);
        }
        self.sugestao = sugerir_do_formulario(&self.form_servico);
        cx.notify();
    }

    // ------------------------------------------------------------------------------------------ guardar e apagar

    /// Guarda o servico: `Criar` no novo, `Trocar` no que se edita.
    pub(in crate::telas) fn guardar_servico(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.salvando || !self.edicao.e_de_servico() {
            return;
        }
        let modo = if self.edicao.e_novo() {
            Modo::Criar
        } else {
            Modo::Trocar
        };
        let servico = self.form_servico.para_servico();
        let quem = format!("O serviço '{}'", servico.codigo.trim());
        let enviado = (self.edicao.clone(), self.form_servico.clone());
        let abertura = self.abertura;
        self.salvando = true;
        self.no_ar = Some((self.form_cliente.clone(), self.form_servico.clone()));
        self.erros_servico.clear();
        self.erro_geral = None;
        let aberto = self.servico_aberto.clone();
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let pasta = config.clone();
            let r = cx
                .background_spawn(async move {
                    match (modo, aberto) {
                        (Modo::Trocar, Some(antes)) => {
                            servicos.trocar_cadastro(&config, servico, &antes)
                        }
                        _ => servicos.gravar_cadastro(&config, servico, modo),
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.salvando = false;
                this.no_ar = None;
                // a pessoa abriu outro (ou seguiu digitando) enquanto este gravava: o formulario de agora fica
                let o_mesmo = enviado == (this.edicao.clone(), this.form_servico.clone());
                let noutra = crate::servicos::outra_pasta(&this.config, &pasta);
                match r {
                    Err(e) if !o_mesmo && noutra => {
                        this.avisar_da_outra_pasta(&quem, Some(e.texto()));
                    }
                    Err(e) if !o_mesmo => window.push_notification(
                        Notification::warning(e.texto()).title("Não foi guardado"),
                        cx,
                    ),
                    Ok(s) => {
                        if o_mesmo {
                            this.edicao = Edicao::Nenhuma;
                        } else if !noutra
                            && this.abertura == abertura
                            && this.edicao != Edicao::Nenhuma
                        {
                            // a pessoa seguiu digitando no mesmo: o proximo Guardar troca o que acabou de ser gravado (noutra pasta ele
                            // nao esta', e o formulario segue como estava)
                            this.edicao = Edicao::EditarServico(s.codigo.clone());
                            this.servico_aberto = Some(s.clone());
                        }
                        if noutra {
                            // junto do da troca de empresa, que fala do que se digitou depois do Guardar
                            this.avisar_da_outra_pasta(&quem, None);
                        } else {
                            this.aviso = None;
                            window.push_notification(
                                Notification::success(format!(
                                    "O serviço '{}' foi guardado. O assistente já pode usá-lo pelo código.",
                                    s.codigo
                                ))
                                .title("Serviço guardado"),
                                cx,
                            );
                        }
                        this.recarregar(cx);
                    }
                    Err(ErroDoCadastro::Recusa(m)) => {
                        let e = erro_do_servico(&m);
                        match e.campo {
                            Some(campo) => {
                                this.erros_servico.insert(campo, e.texto);
                            }
                            None => {
                                this.erro_geral = Some(e.texto);
                                this.recarregar(cx);
                            }
                        }
                    }
                    Err(outro) => {
                        this.erro_geral = Some(outro.texto());
                        // mudado ou apagado por outro programa: a lista le de novo
                        this.recarregar(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Pergunta antes de apagar: o codigo e a descricao, e o que muda para o assistente.
    pub(in crate::telas) fn pedir_para_apagar_servico(
        &mut self,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self
            .servicos_achados
            .iter()
            .find(|s| s.codigo == codigo)
            .cloned()
        else {
            return;
        };
        let tela = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, s) = (tela.clone(), s.clone());
            alerta
                .title(format!("Apagar o serviço \"{}\" ({})?", s.codigo, s.descricao))
                .description("O assistente de IA deixa de achar este serviço pelo código. As notas já emitidas não mudam.")
                .confirm()
                .ok_text("Apagar")
                .cancel_text("Manter")
                .on_ok(move |_, window, cx| {
                    let codigo = s.codigo.clone();
                    tela.update(cx, |t, cx| t.apagar_servico(&codigo, window, cx));
                    true
                })
        });
    }

    /// Apaga pelo codigo exato.
    pub(in crate::telas) fn apagar_servico(
        &mut self,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let codigo = codigo.to_string();
        let abertura = self.abertura;
        let pasta = self.config.clone();
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        cx.spawn_in(window, async move |this, cx| {
            let c = codigo.clone();
            let r = cx
                .background_spawn(async move { servicos.apagar_cadastro::<Servico>(&config, &c) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let noutra = crate::servicos::outra_pasta(&this.config, &pasta);
                // noutra pasta o mesmo nome pode ser de outro cadastro: so' se fecha o formulario que ja' estava aberto
                if r.is_ok()
                    && this.edicao == Edicao::EditarServico(codigo.clone())
                    && (!noutra || this.abertura == abertura)
                {
                    this.edicao = Edicao::Nenhuma;
                }
                match r {
                    Ok(_) if noutra => this.avisar(format!(
                        "O serviço '{codigo}' foi apagado do cadastro da pasta de notas de antes."
                    )),
                    Ok(_) => {
                        window.push_notification(
                            Notification::success(format!("O serviço '{codigo}' foi apagado."))
                                .title("Serviço apagado"),
                            cx,
                        );
                    }
                    Err(e) => {
                        let motivo = match e {
                            ErroDoCadastro::Recusa(m) => erro_do_servico(&m).texto,
                            outro => outro.texto(),
                        };
                        if noutra {
                            this.avisar(format!("O serviço '{codigo}' não foi apagado do cadastro da pasta de notas de antes. {motivo}"));
                        } else {
                            window.push_notification(
                                Notification::warning(motivo).title("Não foi possível apagar"),
                                cx,
                            );
                        }
                    }
                }
                this.recarregar(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------------ desenho

    fn campo_do_servico(
        &self,
        c: CampoServico,
        obrigatorio: bool,
        ajuda: Option<SharedString>,
        desligado: bool,
    ) -> Field {
        let controle = match self.entradas_servico.get(&c) {
            Some(e) => Input::new(e)
                .id(SharedString::from(format!("servico-{c:?}")))
                .disabled(desligado)
                .into_any_element(),
            None => div().into_any_element(),
        };
        campo(
            c.rotulo(),
            obrigatorio,
            ajuda,
            self.erros_servico.get(&c).cloned(),
            controle,
        )
    }

    /// Os resultados da busca na Lista Nacional.
    fn lista_nacional(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.resultados_da_lista.is_empty() {
            return None;
        }
        let tema = cx.theme();
        let (borda, muted, hover) = (tema.border, tema.muted_foreground, tema.accent);
        let mut lista = v_flex()
            .id("servico-resultados-da-lista")
            .max_h(px(260.))
            .overflow_y_scroll()
            .rounded_md()
            .border_1()
            .border_color(borda);
        for (i, s) in self.resultados_da_lista.iter().enumerate() {
            let codigo = s.codigo.clone();
            lista = lista.child(
                h_flex()
                    .id(SharedString::from(format!("servico-da-lista-{i}")))
                    .gap_3()
                    .items_start()
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .hover(move |st| st.bg(hover))
                    .child(
                        div()
                            .w(px(64.))
                            .flex_shrink_0()
                            .text_sm()
                            .font_semibold()
                            .child(s.mascarado.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(muted)
                            .child(s.descricao.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.escolher_da_lista(&codigo, window, cx);
                    })),
            );
        }
        Some(lista.into_any_element())
    }

    /// A sugestao de NBS, cIndOp e cClassTrib, com o que "Usar a sugestao" faria.
    fn cartao_da_sugestao_do_servico(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tema = cx.theme();
        let (borda, muted, hover) = (tema.border, tema.muted_foreground, tema.accent);
        let (sucesso, atencao) = (tema.success, tema.warning);
        let s = &self.sugestao;
        if s.sugestao.proposta.is_none() && s.sugestao.nbs.is_empty() && s.sugestao.aviso.is_none()
        {
            return None;
        }
        let mut caixa = v_flex()
            .id("servico-sugestao")
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(borda)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::Info).small().text_color(muted))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("Sugestão pela correlação (Anexo VIII)"),
                    ),
            );
        for item in s.itens() {
            let (nota, cor) = match item.estado {
                EstadoDoItem::Preencher => ("vai preencher", sucesso),
                EstadoDoItem::Igual => ("já preenchido", muted),
                EstadoDoItem::Diferente => ("você digitou outro valor: fica o seu", atencao),
            };
            caixa = caixa.child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .text_sm()
                    .child(div().w(px(110.)).flex_shrink_0().text_color(muted).child(
                        match item.campo {
                            CampoNota::Nbs => "NBS",
                            CampoNota::CindOp => "cIndOp",
                            _ => "cClassTrib",
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_semibold().child(item.valor.clone()))
                            .when(!item.descricao.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(item.descricao.clone()),
                                )
                            }),
                    )
                    .child(div().text_xs().text_color(cor).child(nota)),
            );
        }
        if let Some(p) = &s.sugestao.proposta {
            for aviso in &p.avisos {
                caixa = caixa.child(faixa(Gravidade::Aviso, aviso.clone(), cx));
            }
            caixa = caixa.child(
                h_flex().child(
                    Button::new("servico-usar-sugestao")
                        .label("Usar a sugestão")
                        .icon(IconName::Check)
                        .outline()
                        .small()
                        .disabled(!s.ha_o_que_preencher())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.aceitar_sugestao(window, cx);
                        })),
                ),
            );
        } else if let Some(aviso) = &s.sugestao.aviso {
            caixa = caixa.child(div().text_sm().text_color(muted).child(aviso.clone()));
        }
        if !s.sugestao.nbs.is_empty() {
            let mut lista = v_flex()
                .id("servico-opcoes-de-nbs")
                .max_h(px(180.))
                .overflow_y_scroll()
                .rounded_md()
                .border_1()
                .border_color(borda);
            for (i, n) in s.sugestao.nbs.iter().enumerate() {
                let codigo = n.codigo.clone();
                lista = lista.child(
                    h_flex()
                        .id(SharedString::from(format!("servico-nbs-{i}")))
                        .gap_3()
                        .items_start()
                        .px_3()
                        .py_1p5()
                        .cursor_pointer()
                        .hover(move |st| st.bg(hover))
                        .child(
                            div()
                                .w(px(96.))
                                .flex_shrink_0()
                                .text_sm()
                                .font_semibold()
                                .child(n.mascarado.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(muted)
                                .child(n.descricao.clone()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.escolher_nbs(&codigo, window, cx);
                        })),
                );
            }
            caixa = caixa
                .child(
                    div()
                        .text_sm()
                        .child("Escolha o NBS do serviço (clique em uma linha):"),
                )
                .child(lista);
        }
        Some(caixa.into_any_element())
    }

    pub(in crate::telas) fn formulario_do_servico(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let novo = self.edicao.e_novo();
        let codigo_ajuda = if novo {
            "É com ele que você (ou o assistente) pede a nota: \"consulta\". Maiúsculas e acentos não contam."
        } else {
            "O código não muda depois de guardado: é com ele que o assistente acha o serviço. Para outro código, guarde um serviço novo."
        };
        let ctribnac_ajuda =
            match descricao_do_servico(&self.form_servico.texto(CampoServico::Ctribnac)) {
                Some(d) => SharedString::from(d.to_string()),
                None => SharedString::from("Busque acima ou digite os 6 dígitos."),
            };
        let nbs_ajuda = match descricao_do_nbs(&self.form_servico.texto(CampoServico::Nbs)) {
            Some(d) => SharedString::from(d),
            None => SharedString::from("9 dígitos. A sugestão abaixo ajuda a escolher."),
        };
        let tamanho = self
            .form_servico
            .texto(CampoServico::Descricao)
            .chars()
            .count();
        let descricao = campo(
            CampoServico::Descricao.rotulo(),
            true,
            Some(SharedString::from(format!("{tamanho} de 2000 caracteres."))),
            self.erros_servico.get(&CampoServico::Descricao).cloned(),
            div()
                .id("servico-Descricao")
                .child(Textarea::new(&self.descricao_do_servico)),
        );
        let mut c = cartao(cx)
            .id("servico-em-edicao")
            .child(div().font_semibold().child(if novo {
                "Serviço novo"
            } else {
                "Editar o serviço"
            }))
            .child(grupo("O serviço", None, cx))
            .child(
                v_form().columns(2).child(
                    self.campo_do_servico(
                        CampoServico::Codigo,
                        true,
                        Some(codigo_ajuda.into()),
                        !novo,
                    )
                    .col_span(2),
                ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        Input::new(&self.busca_da_lista)
                            .id("servico-busca-da-lista")
                            .prefix(Icon::new(IconName::Search).small()),
                    )
                    .children(self.lista_nacional(cx)),
            )
            .child(
                v_form()
                    .columns(2)
                    .child(
                        self.campo_do_servico(
                            CampoServico::Ctribnac,
                            true,
                            Some(ctribnac_ajuda),
                            false,
                        )
                        .col_span(2),
                    )
                    .child(descricao.col_span(2))
                    .child(
                        self.campo_do_servico(CampoServico::Nbs, false, Some(nbs_ajuda), false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_servico(CampoServico::CtribMun, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_servico(CampoServico::CindOp, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_servico(CampoServico::ClassTrib, false, None, false)
                            .col_span(1),
                    ),
            )
            .children(self.cartao_da_sugestao_do_servico(cx))
            .child(grupo("Valores", None, cx))
            .child(
                v_form()
                    .columns(2)
                    .child(
                        self.campo_do_servico(
                            CampoServico::Aliquota,
                            false,
                            Some("Só quando o seu regime leva a alíquota na nota (MEI nunca; ME/EPP só com ISS retido pelo tomador). Vazio: não informar.".into()),
                            false,
                        )
                        .col_span(1),
                    )
                    .child(
                        self.campo_do_servico(
                            CampoServico::Valor,
                            false,
                            Some("Entra na nota só se o valor estiver vazio.".into()),
                            false,
                        )
                        .col_span(1),
                    ),
            );
        if let Some(e) = self.erro_geral.clone() {
            c = c.child(faixa(Gravidade::Erro, e, cx).id("cadastro-erro"));
        }
        c.child(self.botoes_do_formulario("servico", cx))
            .into_any_element()
    }

    /// O texto de um campo do formulario do servico.
    #[cfg(test)]
    pub(in crate::telas) fn texto_do_servico(&self, c: CampoServico) -> String {
        self.form_servico.texto(c)
    }

    /// O erro que a tela mostra ao lado de um campo do servico.
    #[cfg(test)]
    pub(in crate::telas) fn erro_do_campo_servico(&self, c: CampoServico) -> Option<String> {
        self.erros_servico.get(&c).cloned()
    }

    /// Poe um texto no campo do servico como se a pessoa o tivesse digitado.
    #[cfg(test)]
    pub(in crate::telas) fn digitar_servico(
        &mut self,
        c: CampoServico,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.por_no_campo_do_servico(c, texto, window, cx);
        self.ao_digitar_servico(c, texto, window, cx);
    }
}
