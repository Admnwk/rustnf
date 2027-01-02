// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O formulario do cliente: abrir (novo ou editar), digitar com a mascara, conferir ao sair do campo, buscar o endereco pelo
//! CEP, guardar e apagar. Quem recusa um campo e' o cadastro da aplicacao (`Conjunto::gravar`): o erro dele aparece ao lado
//! do campo que ele nomeia, e o que nao e' de campo aparece no topo do formulario.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::form::{v_form, Field};
use gpui_kit::component::input::Input;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window,
};
use rustnf_app::cadastros::{Cliente, Modo};

use super::{Aba, Edicao, TelaCadastros};
use crate::modelo::cadastro_form::{apelido_sugerido, erro_do_cliente, CampoCliente, FormCliente};
use crate::modelo::certificado::Gravidade;
use crate::modelo::mascara::{rotulo_do_municipio, RotuloMunicipio};
use crate::servicos::ErroDoCadastro;
use crate::telas::pecas::{campo, cartao, faixa, grupo, Negrito as _};

/// Os motivos de nao ter NIF que o cadastro aceita.
const MOTIVOS_SEM_NIF: [(u8, &str); 3] =
    [(0, "Não informado"), (1, "Dispensado"), (2, "Não exigido")];

/// A escolha do indicador da inscricao estadual, em palavras (`None`: o programa decide).
const INDICADORES: [(Option<u8>, &str); 4] = [
    (None, "Automático"),
    (Some(1), "Contribuinte do ICMS"),
    (Some(2), "Isento"),
    (Some(9), "Não contribuinte"),
];

impl TelaCadastros {
    // ------------------------------------------------------------------------------------------ abrir e fechar

    /// "Cliente novo": formulario vazio.
    pub(in crate::telas) fn novo_cliente(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.novo_cliente(window, cx);
            });
            return;
        }
        self.abrir_cliente(Edicao::NovoCliente, FormCliente::novo(), window, cx);
    }

    /// Abre o formulario do cliente novo ja preenchido (o "Guardar como cliente" da nota): nada e' gravado ate a pessoa
    /// clicar em Guardar.
    pub(in crate::telas) fn novo_cliente_com(
        &mut self,
        form: FormCliente,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.novo_cliente_com(form.clone(), window, cx);
            });
            return;
        }
        if self.aba != Aba::Clientes {
            self.escolher_aba(Aba::Clientes, window, cx);
        }
        self.abrir_cliente(Edicao::NovoCliente, form, window, cx);
        self.recarregar(cx);
    }

    /// Abre o cliente de apelido `apelido` para editar.
    pub(in crate::telas) fn editar_cliente(
        &mut self,
        apelido: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pedido = apelido.to_owned();
        if self.tem_o_que_perder() {
            self.perguntar_antes_de_sair(window, cx, move |t, window, cx| {
                t.editar_cliente(&pedido, window, cx);
            });
            return;
        }
        let Some(c) = self.clientes.iter().find(|c| c.apelido == apelido).cloned() else {
            return;
        };
        self.abrir_cliente(
            Edicao::EditarCliente(c.apelido.clone()),
            FormCliente::do_cliente(&c),
            window,
            cx,
        );
        self.cliente_aberto = Some(c);
    }

    fn abrir_cliente(
        &mut self,
        edicao: Edicao,
        form: FormCliente,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edicao = edicao;
        self.abertura += 1;
        self.form_cliente = form;
        self.cliente_aberto = None;
        self.erros_cliente.clear();
        self.erro_geral = None;
        self.aviso_cep = None;
        self.aviso = None;
        self.apelido_manual = false;
        self.arquivos.fechar();
        for c in CampoCliente::TODOS {
            let texto = self.form_cliente.texto(c);
            if let Some(e) = self.entradas_cliente.get(&c) {
                e.update(cx, |e, cx| e.set_value(texto, window, cx));
            }
        }
        cx.notify();
    }

    /// Fecha o formulario e le a lista de novo (a pessoa volta e a encontra em dia).
    pub(in crate::telas) fn fechar_edicao(&mut self, cx: &mut Context<Self>) {
        self.edicao = Edicao::Nenhuma;
        self.erros_cliente.clear();
        self.erros_servico.clear();
        self.erro_geral = None;
        self.recarregar(cx);
        cx.notify();
    }

    fn por_no_campo_do_cliente(
        &self,
        c: CampoCliente,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = self.entradas_cliente.get(&c) {
            crate::telas::digitacao::reescrever(e, texto, window, cx);
        }
    }

    // ------------------------------------------------------------------------------------------ digitar

    pub(in crate::telas) fn ao_digitar_cliente(
        &mut self,
        c: CampoCliente,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.edicao.e_de_cliente() {
            return;
        }
        let normal = self.form_cliente.definir(c, texto);
        if normal != texto {
            self.por_no_campo_do_cliente(c, &normal, window, cx);
        }
        self.erros_cliente.remove(&c);
        self.erro_geral = None;
        match c {
            // o que a pessoa escreve no apelido vale; apagar tudo devolve a sugestao do nome
            CampoCliente::Apelido => self.apelido_manual = !normal.trim().is_empty(),
            CampoCliente::Nome if self.edicao.e_novo() && !self.apelido_manual => {
                let sugerido = apelido_sugerido(&normal);
                self.form_cliente.definir(CampoCliente::Apelido, &sugerido);
                self.por_no_campo_do_cliente(CampoCliente::Apelido, &sugerido, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Ao sair do campo, o cadastro confere SO' aquele campo: o digito do CPF/CNPJ, o e-mail, a inscricao...
    pub(in crate::telas) fn ao_sair_do_cliente(&mut self, c: CampoCliente, cx: &mut Context<Self>) {
        if !self.edicao.e_de_cliente() {
            return;
        }
        // o municipio muda a UF: a inscricao volta a ser conferida pela regra da nova UF
        let campos: &[CampoCliente] = if c == CampoCliente::Municipio {
            &[CampoCliente::Municipio, CampoCliente::InscricaoEstadual]
        } else {
            &[c]
        };
        for &c in campos {
            match self.form_cliente.conferir_campo(c) {
                Some(m) => {
                    self.erros_cliente.insert(c, m);
                }
                None => {
                    self.erros_cliente.remove(&c);
                }
            }
        }
        cx.notify();
    }

    fn alternar_exterior(&mut self, valor: bool, cx: &mut Context<Self>) {
        if self.form_cliente.exterior == valor {
            return;
        }
        self.form_cliente.exterior = valor;
        self.erros_cliente.clear();
        self.erro_geral = None;
        cx.notify();
    }

    // ------------------------------------------------------------------------------------------ CEP

    /// "Buscar endereco pelo CEP": so' no clique (o CEP sai da maquina). Preenche logradouro, bairro e municipio que
    /// vierem; o que nao vier fica como estava.
    fn buscar_cep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buscando_cep {
            return;
        }
        let cep = match rustnf_app::cep::cep_limpo(&self.form_cliente.texto(CampoCliente::Cep)) {
            Ok(c) => c,
            Err(_) => {
                self.aviso_cep = Some("Digite o CEP com 8 dígitos para buscar o endereço.".into());
                cx.notify();
                return;
            }
        };
        let busca = self.servicos.busca_cep();
        let abertura = self.abertura;
        self.buscando_cep = true;
        self.aviso_cep = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = match crate::fora::rede(busca.buscar(cep.clone())) {
                Some(tarefa) => tarefa
                    .await
                    .unwrap_or(Err(rustnf_app::cep::ErroCep::Indisponivel)),
                None => Err(rustnf_app::cep::ErroCep::Indisponivel),
            };
            this.update_in(cx, |this, window, cx| {
                this.buscando_cep = false;
                // a pessoa trocou o CEP (outro cliente, nota nova) enquanto a busca voltava: a resposta nao e' mais desta tela
                let agora = this.form_cliente.texto(CampoCliente::Cep);
                if this.abertura != abertura
                    || !this.edicao.e_de_cliente()
                    || rustnf_app::cep::cep_limpo(&agora).ok() != Some(cep)
                {
                    cx.notify();
                    return;
                }
                match r {
                    Ok(e) => {
                        for (c, valor) in [
                            (CampoCliente::Logradouro, e.logradouro.as_str()),
                            (CampoCliente::Bairro, e.bairro.as_str()),
                            (CampoCliente::Municipio, e.municipio.as_str()),
                        ] {
                            if !valor.is_empty() {
                                let normal = this.form_cliente.definir(c, valor);
                                this.por_no_campo_do_cliente(c, &normal, window, cx);
                                this.erros_cliente.remove(&c);
                            }
                        }
                    }
                    Err(rustnf_app::cep::ErroCep::NaoEncontrado) => {
                        this.aviso_cep = Some(
                            "CEP não encontrado. Confira os dígitos ou preencha o endereço à mão."
                                .into(),
                        );
                    }
                    Err(_) => {
                        this.aviso_cep = Some(
                            "A busca do CEP não respondeu agora. Preencha o endereço à mão.".into(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------------ guardar

    /// Guarda o cliente: `Criar` no novo, `Trocar` no que se edita. A conferencia e' a do cadastro.
    pub(in crate::telas) fn guardar_cliente(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.salvando || !self.edicao.e_de_cliente() {
            return;
        }
        let modo = if self.edicao.e_novo() {
            Modo::Criar
        } else {
            Modo::Trocar
        };
        let cliente = self.form_cliente.para_cliente();
        let quem = format!("O cliente '{}'", cliente.apelido.trim());
        let enviado = (self.edicao.clone(), self.form_cliente.clone());
        let abertura = self.abertura;
        self.salvando = true;
        self.no_ar = Some((self.form_cliente.clone(), self.form_servico.clone()));
        self.erros_cliente.clear();
        self.erro_geral = None;
        let aberto = self.cliente_aberto.clone();
        let (servicos, config) = (std::sync::Arc::clone(&self.servicos), self.config.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let pasta = config.clone();
            let r = cx
                .background_spawn(async move {
                    match (modo, aberto) {
                        (Modo::Trocar, Some(antes)) => {
                            servicos.trocar_cadastro(&config, cliente, &antes)
                        }
                        _ => servicos.gravar_cadastro(&config, cliente, modo),
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.salvando = false;
                this.no_ar = None;
                // a pessoa abriu outro (ou seguiu digitando) enquanto este gravava: o formulario de agora fica
                let o_mesmo = enviado == (this.edicao.clone(), this.form_cliente.clone());
                let noutra = crate::servicos::outra_pasta(&this.config, &pasta);
                match r {
                    Err(e) if !o_mesmo && noutra => {
                        this.avisar_da_outra_pasta(&quem, Some(e.texto()));
                    }
                    Err(e) if !o_mesmo => window.push_notification(
                        Notification::warning(e.texto()).title("Não foi guardado"),
                        cx,
                    ),
                    Ok(c) => {
                        if o_mesmo {
                            this.edicao = Edicao::Nenhuma;
                        } else if !noutra
                            && this.abertura == abertura
                            && this.edicao != Edicao::Nenhuma
                        {
                            // a pessoa seguiu digitando no mesmo: o proximo Guardar troca o que acabou de ser gravado (noutra pasta ele
                            // nao esta', e o formulario segue como estava)
                            this.edicao = Edicao::EditarCliente(c.apelido.clone());
                            this.cliente_aberto = Some(c.clone());
                        }
                        if noutra {
                            // junto do da troca de empresa, que fala do que se digitou depois do Guardar
                            this.avisar_da_outra_pasta(&quem, None);
                        } else {
                            this.aviso = None;
                            window.push_notification(
                                Notification::success(format!(
                                    "O cliente '{}' foi guardado. O assistente já pode usá-lo pelo apelido.",
                                    c.apelido
                                ))
                                .title("Cliente guardado"),
                                cx,
                            );
                        }
                        this.recarregar(cx);
                    }
                    Err(ErroDoCadastro::Recusa(m)) => {
                        let e = erro_do_cliente(&m);
                        match e.campo {
                            Some(campo) => {
                                this.erros_cliente.insert(campo, e.texto);
                            }
                            None => {
                                this.erro_geral = Some(e.texto);
                                // o cadastro mudou por fora: a lista le de novo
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

    // ------------------------------------------------------------------------------------------ apagar

    /// Pergunta antes de apagar: o apelido e o nome, e o que muda para o assistente.
    pub(in crate::telas) fn pedir_para_apagar_cliente(
        &mut self,
        apelido: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self.clientes.iter().find(|c| c.apelido == apelido).cloned() else {
            return;
        };
        let tela = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, c) = (tela.clone(), c.clone());
            alerta
                .title(format!("Apagar o cliente \"{}\" ({})?", c.apelido, c.nome))
                .description("O assistente de IA deixa de achar este cliente pelo apelido. As notas já emitidas não mudam.")
                .confirm()
                .ok_text("Apagar")
                .cancel_text("Manter")
                .on_ok(move |_, window, cx| {
                    let apelido = c.apelido.clone();
                    tela.update(cx, |t, cx| t.apagar_cliente(&apelido, window, cx));
                    true
                })
        });
    }

    /// Apaga pelo apelido exato (a aplicacao nunca apaga por aproximacao).
    pub(in crate::telas) fn apagar_cliente(
        &mut self,
        apelido: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let apelido = apelido.to_string();
        let abertura = self.abertura;
        let pasta = self.config.clone();
        let (servicos, config) = (std::sync::Arc::clone(&self.servicos), self.config.clone());
        cx.spawn_in(window, async move |this, cx| {
            let a = apelido.clone();
            let r = cx
                .background_spawn(async move { servicos.apagar_cadastro::<Cliente>(&config, &a) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let noutra = crate::servicos::outra_pasta(&this.config, &pasta);
                // noutra pasta o mesmo nome pode ser de outro cadastro: so' se fecha o formulario que ja' estava aberto
                if r.is_ok()
                    && this.edicao == Edicao::EditarCliente(apelido.clone())
                    && (!noutra || this.abertura == abertura)
                {
                    this.edicao = Edicao::Nenhuma;
                }
                match r {
                    Ok(_) if noutra => this.avisar(format!(
                        "O cliente '{apelido}' foi apagado do cadastro da pasta de notas de antes."
                    )),
                    Ok(_) => {
                        window.push_notification(
                            Notification::success(format!("O cliente '{apelido}' foi apagado."))
                                .title("Cliente apagado"),
                            cx,
                        );
                    }
                    Err(e) => {
                        let motivo = match e {
                            ErroDoCadastro::Recusa(m) => erro_do_cliente(&m).texto,
                            outro => outro.texto(),
                        };
                        if noutra {
                            this.avisar(format!("O cliente '{apelido}' não foi apagado do cadastro da pasta de notas de antes. {motivo}"));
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

    /// Um campo do formulario do cliente: rotulo, entrada e, embaixo, o erro do cadastro ou a ajuda.
    fn campo_do_cliente(
        &self,
        c: CampoCliente,
        obrigatorio: bool,
        ajuda: Option<SharedString>,
        desligado: bool,
    ) -> Field {
        let controle = match self.entradas_cliente.get(&c) {
            Some(e) => Input::new(e)
                .id(SharedString::from(format!("cliente-{c:?}")))
                .disabled(desligado)
                .into_any_element(),
            None => div().into_any_element(),
        };
        campo(
            c.rotulo(),
            obrigatorio,
            ajuda,
            self.erros_cliente.get(&c).cloned(),
            controle,
        )
    }

    /// As escolhas pequenas (indicador da inscricao, motivo de nao ter NIF): botoes, o escolhido em destaque.
    fn escolhas<T: Copy + PartialEq + 'static>(
        &self,
        prefixo: &'static str,
        opcoes: &[(T, &'static str)],
        atual: T,
        ao_escolher: impl Fn(&mut Self, T, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap_2()
            .flex_wrap()
            .children(opcoes.iter().enumerate().map(|(i, (valor, rotulo))| {
                let (valor, ao) = (*valor, ao_escolher.clone());
                Button::new(SharedString::from(format!("{prefixo}-{i}")))
                    .label(*rotulo)
                    .small()
                    .when(atual == valor, |b| b.primary())
                    .when(atual != valor, |b| b.outline())
                    .on_click(cx.listener(move |this, _, _, cx| ao(this, valor, cx)))
            }))
            .into_any_element()
    }

    /// O formulario aberto: o do cliente ou o do servico.
    pub(in crate::telas) fn formulario(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.edicao.e_de_servico() {
            self.formulario_do_servico(window, cx)
        } else {
            self.formulario_do_cliente(cx)
        }
    }

    fn formulario_do_cliente(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let novo = self.edicao.e_novo();
        let exterior = self.form_cliente.exterior;
        let municipio_ajuda =
            match rotulo_do_municipio(&self.form_cliente.texto(CampoCliente::Municipio)) {
                RotuloMunicipio::Vazio => Some(SharedString::from("Código IBGE de 7 dígitos.")),
                outro => outro.texto().map(SharedString::from),
            };
        let ajuda_do_documento = match self
            .form_cliente
            .texto(CampoCliente::Documento)
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .count()
        {
            11 => SharedString::from("CPF"),
            14 => SharedString::from("CNPJ"),
            _ => SharedString::from("Só os números; a máscara aparece sozinha."),
        };
        let apelido_ajuda = if novo {
            "É com ele que você (ou o assistente) pede a nota: \"padaria\". Maiúsculas e acentos não contam."
        } else {
            "O apelido não muda depois de guardado: é com ele que o assistente acha o cliente. Para outro apelido, guarde um cliente novo."
        };
        let indicador = self.form_cliente.indicador_ie;
        let sem_nif = self.form_cliente.sem_nif;
        let mut c = cartao(cx)
            .id("cliente-em-edicao")
            .child(div().font_semibold().child(if novo {
                "Cliente novo"
            } else {
                "Editar o cliente"
            }))
            .child(
                Switch::new("cliente-exterior")
                    .checked(exterior)
                    .label("Cliente do exterior")
                    .on_click(cx.listener(|this, marcado: &bool, _, cx| {
                        this.alternar_exterior(*marcado, cx);
                    })),
            )
            .child(grupo("Identificação", None, cx));
        let mut ident = v_form()
            .columns(2)
            .child(
                self.campo_do_cliente(
                    CampoCliente::Apelido,
                    true,
                    Some(apelido_ajuda.into()),
                    !novo,
                )
                .col_span(2),
            )
            .child(
                self.campo_do_cliente(CampoCliente::Nome, true, None, false)
                    .col_span(2),
            );
        if exterior {
            ident = ident
                .child(
                    self.campo_do_cliente(
                        CampoCliente::Nif,
                        false,
                        Some("Sem NIF, escolha abaixo o motivo.".into()),
                        false,
                    )
                    .col_span(2),
                )
                .child(
                    campo(
                        "Motivo de não ter NIF",
                        false,
                        None,
                        None,
                        self.escolhas(
                            "cliente-sem-nif",
                            &MOTIVOS_SEM_NIF.map(|(n, r)| (Some(n), r)),
                            sem_nif,
                            |this, valor, cx| {
                                // clicar no que ja esta escolhido desfaz a escolha
                                this.form_cliente.sem_nif = if this.form_cliente.sem_nif == valor {
                                    None
                                } else {
                                    valor
                                };
                                this.erros_cliente.clear();
                                cx.notify();
                            },
                            cx,
                        ),
                    )
                    .col_span(2),
                );
        } else {
            ident = ident
                .child(
                    self.campo_do_cliente(
                        CampoCliente::Documento,
                        true,
                        Some(ajuda_do_documento),
                        false,
                    )
                    .col_span(1),
                )
                .child(
                    self.campo_do_cliente(CampoCliente::InscricaoMunicipal, false, None, false)
                        .col_span(1),
                )
                .child(
                    self.campo_do_cliente(
                        CampoCliente::InscricaoEstadual,
                        false,
                        Some("Para a NF-e. Só os números, ou ISENTO.".into()),
                        false,
                    )
                    .col_span(1),
                )
                .child(
                    campo(
                        "Contribuinte do ICMS",
                        false,
                        Some("Automático: o programa decide pela inscrição estadual.".into()),
                        None,
                        self.escolhas(
                            "cliente-indicador",
                            &INDICADORES,
                            indicador,
                            |this, valor, cx| {
                                this.form_cliente.indicador_ie = valor;
                                this.erros_cliente.remove(&CampoCliente::InscricaoEstadual);
                                cx.notify();
                            },
                            cx,
                        ),
                    )
                    .col_span(1),
                );
        }
        c = c.child(ident).child(grupo("Contato", None, cx)).child(
            v_form()
                .columns(2)
                .child(
                    self.campo_do_cliente(CampoCliente::Email, false, None, false)
                        .col_span(1),
                )
                .child(
                    self.campo_do_cliente(CampoCliente::Telefone, false, None, false)
                        .col_span(1),
                ),
        );
        c = c.child(grupo(
            "Endereço",
            Some("Opcional, mas completo se informado."),
            cx,
        ));
        if exterior {
            c = c.child(
                v_form()
                    .columns(2)
                    .child(
                        self.campo_do_cliente(CampoCliente::Pais, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::CodPostal, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Cidade, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Estado, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Logradouro, false, None, false)
                            .col_span(2),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Numero, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Complemento, false, None, false)
                            .col_span(1),
                    )
                    .child(
                        self.campo_do_cliente(CampoCliente::Bairro, false, None, false)
                            .col_span(2),
                    ),
            );
        } else {
            c = c
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Button::new("cliente-buscar-cep")
                                .label("Buscar endereço pelo CEP")
                                .icon(IconName::Search)
                                .outline()
                                .small()
                                .loading(self.buscando_cep)
                                .disabled(self.buscando_cep)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.buscar_cep(window, cx);
                                })),
                        )
                        .child(div().flex_1().min_w_0().text_xs().text_color(muted).child(
                            match &self.aviso_cep {
                                Some(a) => a.clone(),
                                None => "O CEP é enviado ao ViaCEP (ou à BrasilAPI) só quando você clica.".to_string(),
                            },
                        )),
                )
                .child(
                    v_form()
                        .columns(2)
                        .child(self.campo_do_cliente(CampoCliente::Cep, false, None, false).col_span(1))
                        .child(self.campo_do_cliente(CampoCliente::Municipio, false, municipio_ajuda, false).col_span(1))
                        .child(self.campo_do_cliente(CampoCliente::Logradouro, false, None, false).col_span(2))
                        .child(self.campo_do_cliente(CampoCliente::Numero, false, None, false).col_span(1))
                        .child(self.campo_do_cliente(CampoCliente::Complemento, false, None, false).col_span(1))
                        .child(self.campo_do_cliente(CampoCliente::Bairro, false, None, false).col_span(2)),
                );
        }
        if let Some(e) = self.erro_geral.clone() {
            c = c.child(faixa(Gravidade::Erro, e, cx).id("cadastro-erro"));
        }
        c.child(self.botoes_do_formulario("cliente", cx))
            .into_any_element()
    }

    /// Guardar e Cancelar, dos dois formularios.
    pub(in crate::telas) fn botoes_do_formulario(
        &self,
        prefixo: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let de_cliente = prefixo == "cliente";
        h_flex()
            .gap_2()
            .child(
                Button::new(SharedString::from(format!("{prefixo}-guardar")))
                    .label(if self.salvando {
                        "Guardando..."
                    } else {
                        "Guardar"
                    })
                    .primary()
                    .disabled(self.salvando)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if de_cliente {
                            this.guardar_cliente(window, cx);
                        } else {
                            this.guardar_servico(window, cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("{prefixo}-cancelar")))
                    .label("Cancelar")
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| this.fechar_edicao(cx))),
            )
            .into_any_element()
    }

    /// O formulario do cliente visto de fora (os testes conferem o que a pessoa digitou).
    #[cfg(test)]
    pub(in crate::telas) fn texto_do_cliente(&self, c: CampoCliente) -> String {
        self.form_cliente.texto(c)
    }

    /// O erro que a tela mostra ao lado de um campo do cliente.
    #[cfg(test)]
    pub(in crate::telas) fn erro_do_campo_cliente(&self, c: CampoCliente) -> Option<String> {
        self.erros_cliente.get(&c).cloned()
    }

    /// A pessoa sai do campo.
    #[cfg(test)]
    pub(in crate::telas) fn sair_do_campo_cliente(
        &mut self,
        c: CampoCliente,
        cx: &mut Context<Self>,
    ) {
        self.ao_sair_do_cliente(c, cx);
    }
}
