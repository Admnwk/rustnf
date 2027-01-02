// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a `Raiz` sabe da NF-e: a escolha "NFS-e | NF-e" da tela Notas (lembrada de uma vez para outra), os campos da
//! secao NF-e das Configuracoes (que gravam pela mesma via da NFS-e: `Servicos::salvar`, num arquivo so'), o "Testar
//! conexao com a SEFAZ" e a conta de "o que mudou" que junta o formulario da NFS-e com o da NF-e.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::button::{Toggle, ToggleGroup};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, Entity, IntoElement, ScrollHandle, SharedString, Window};
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;

use super::nfe::TelaNfe;
use super::nfe_dialogo::DialogoNfe;
use super::nfe_nova::{EventoNovaNfe, ModeloRecebido, NovaNfe};
use super::produtos::TelaProdutos;
use super::raiz::{Raiz, Secao, Tela};
use crate::fora;
use crate::modelo::ambiente::Ambiente;
use crate::modelo::nfe_config::{ambiente_da_nfe, CampoNfe, ResultadoSefaz};
use crate::modelo::nfe_lista::EscolhaDeNotas;
use crate::modelo::nfe_modelo::ModeloNfe;
use crate::modelo::passos::configuracao_completa;
use crate::servicos::{testar_sefaz, Documento, ErroTela, Servicos};

/// Os campos de texto da secao NF-e.
pub(super) struct EntradasNfe {
    pub(super) por_campo: BTreeMap<CampoNfe, Entity<InputState>>,
}

fn dica(c: CampoNfe) -> &'static str {
    match c {
        CampoNfe::Uf => "SP",
        CampoNfe::Ie => "Só dígitos",
        CampoNfe::RegularDesde => "Vazio: não optou",
        CampoNfe::Serie => "1",
        CampoNfe::Fantasia => "Nome da loja (opcional)",
        CampoNfe::Logradouro => "Rua, avenida...",
        CampoNfe::Numero => "S/N se não tem",
        CampoNfe::Complemento => "Opcional",
        CampoNfe::Bairro => "Bairro",
        CampoNfe::CodMunicipio => "Vazio: o do Emitente",
        CampoNfe::Municipio => "Nome do município",
        CampoNfe::Cep => "00000-000",
        CampoNfe::Fone => "(11) 3333-4444",
        CampoNfe::MotivoContingencia => "Por que está emitindo em contingência",
        CampoNfe::Tempo => "60",
        CampoNfe::Tentativas => "5",
        CampoNfe::Intervalo => "3",
    }
}

impl Raiz {
    /// Os campos da secao NF-e, ainda vazios.
    pub(super) fn criar_entradas_nfe(window: &mut Window, cx: &mut Context<Self>) -> EntradasNfe {
        let por_campo = CampoNfe::TODOS
            .into_iter()
            .map(|c| {
                (
                    c,
                    cx.new(|cx| InputState::new(window, cx).placeholder(dica(c))),
                )
            })
            .collect();
        EntradasNfe { por_campo }
    }

    /// O campo de texto da secao NF-e.
    pub(super) fn entrada_nfe(&self, c: CampoNfe) -> Option<&Entity<InputState>> {
        self.entradas_nfe.por_campo.get(&c)
    }

    /// A lista de NF-e da tela Notas e o dialogo dela.
    pub(super) fn criar_lista_nfe(
        servicos: &Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<DialogoNfe>, Entity<TelaNfe>) {
        let s = Arc::clone(servicos);
        let dialogo = cx.new(|cx| DialogoNfe::new(s, Documento::Nfe, window, cx));
        let (s, d) = (Arc::clone(servicos), dialogo.clone());
        let lista = cx.new(|cx| TelaNfe::new(s, d, Documento::Nfe, window, cx));
        (dialogo, lista)
    }

    /// As telas da emissao da NF-e: a Nova NF-e (assistente) e o cadastro de produtos.
    pub(super) fn criar_telas_nfe(
        servicos: &Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<NovaNfe>, Entity<TelaProdutos>) {
        let (a, b) = (Arc::clone(servicos), Arc::clone(servicos));
        (
            cx.new(|cx| NovaNfe::new(a, window, cx)),
            cx.new(|cx| TelaProdutos::new(b, window, cx)),
        )
    }

    /// Entrega a configuracao que vale a Nova NF-e e ao cadastro de produtos.
    pub(super) fn entregar_config_nova_nfe(
        &mut self,
        efetiva: &Config,
        pronta: bool,
        completa: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let e = efetiva.clone();
        self.produtos
            .update(cx, |p, cx| p.definir_config(e, completa, cx));
        let e = efetiva.clone();
        self.nova_nfe
            .update(cx, |n, cx| n.definir_config(e, pronta, window, cx));
    }

    /// O que a tela Produtos e a Nova nota fazem ao abrir: leem o cadastro de novo.
    pub(super) fn ao_abrir_tela_nfe(&mut self, tela: Tela, cx: &mut Context<Self>) {
        if tela == Tela::Produtos {
            self.produtos.update(cx, |p, cx| p.recarregar(cx));
        }
        if tela == Tela::NovaNota {
            self.nova_nfe.update(cx, |n, cx| n.reler_o_cadastro(cx));
        }
    }

    /// A rolagem da Nova nota aberta: a do assistente da NF-e ou a da NFS-e, pela escolha lembrada.
    pub(super) fn rolagem_da_nova_nota(&self, cx: &gpui_kit::App) -> ScrollHandle {
        match self.escolha_notas.da_emissao() {
            EscolhaDeNotas::Nfe => self.nova_nfe.read(cx).rolagem.clone(),
            EscolhaDeNotas::Nfce => self.caixa.read(cx).rolagem.clone(),
            _ => self.nova.read(cx).rolagem.clone(),
        }
    }

    /// Redesenha a Nova nota aberta (depois de rolar pelo teclado).
    pub(super) fn notificar_nova_nota(&mut self, cx: &mut Context<Self>) {
        match self.escolha_notas.da_emissao() {
            EscolhaDeNotas::Nfe => self.nova_nfe.update(cx, |_, cx| cx.notify()),
            EscolhaDeNotas::Nfce => self.caixa.update(cx, |_, cx| cx.notify()),
            _ => self.nova.update(cx, |_, cx| cx.notify()),
        }
    }

    /// Liga os campos da secao NF-e e a tela NF-e (chamar uma vez, depois de criar a janela).
    pub(super) fn ligar_nfe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pares: Vec<(CampoNfe, Entity<InputState>)> = self
            .entradas_nfe
            .por_campo
            .iter()
            .map(|(c, e)| (*c, e.clone()))
            .collect();
        for (campo, e) in pares {
            let s = cx.subscribe_in(
                &e,
                window,
                move |this, entrada, evento: &InputEvent, window, cx| {
                    if matches!(evento, InputEvent::Change) {
                        let texto = entrada.read(cx).value().to_string();
                        let normal = this.form_nfe.definir(campo, &texto);
                        if normal != texto {
                            super::digitacao::reescrever(entrada, &normal, window, cx);
                        }
                        this.resultado_sefaz = None;
                        cx.notify();
                    }
                },
            );
            self.fixas.push(s);
        }
        let s = cx.subscribe_in(
            &self.nfe.clone(),
            window,
            |this, _, evento: &super::nfe::EventoNfe, window, cx| match evento {
                super::nfe::EventoNfe::IrParaConfiguracoes => {
                    this.tela = Tela::Configuracoes;
                    this.secao = Secao::Nfe;
                    cx.notify();
                }
                super::nfe::EventoNfe::UsarComoModelo(chave) => {
                    this.usar_nfe_como_modelo(chave.clone(), window, cx);
                }
                super::nfe::EventoNfe::Corrigir(chave) => {
                    this.corrigir_nfe_em_epec(chave.clone(), window, cx);
                }
            },
        );
        self.fixas.push(s);
        let s = cx.subscribe_in(
            &self.nova_nfe.clone(),
            window,
            |this, _, evento: &EventoNovaNfe, window, cx| {
                match evento {
                    EventoNovaNfe::Cadastro(p) => this.pedido_de_cadastro(p.clone(), window, cx),
                    EventoNovaNfe::NotaMudou => this.nfe.update(cx, |n, cx| n.recarregar(cx)),
                    EventoNovaNfe::IrParaConfiguracoes => {
                        this.tela = Tela::Configuracoes;
                        this.secao = Secao::Nfe;
                    }
                    EventoNovaNfe::IrParaNotas => {
                        this.nfe.update(cx, |n, cx| n.mostrar_a_lista(cx));
                        this.escolher_notas(EscolhaDeNotas::Nfe, cx);
                        this.ir_para(Tela::Notas, cx);
                    }
                }
                cx.notify();
            },
        );
        self.fixas.push(s);
    }

    /// Poe nos campos da tela o texto do formulario da NF-e (sem disparar `Change` de volta).
    pub(super) fn sincronizar_nfe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for c in CampoNfe::TODOS {
            let texto = self.form_nfe.dados.texto(c).to_string();
            if let Some(e) = self.entrada_nfe(c) {
                e.update(cx, |estado, cx| estado.set_value(texto, window, cx));
            }
        }
        self.resultado_sefaz = None;
    }

    // ---------------------------------------------------------------- o que mudou, junto

    /// A configuracao que o formulario inteiro representa: a da NFS-e mais a secao NF-e.
    pub(super) fn config_para_gravar(&self) -> Config {
        let mut c = self.formulario.para_config();
        self.form_nfe.aplicar(&mut c);
        self.form_nfce.aplicar(&mut c);
        self.form_stripe.aplicar(&mut c);
        c
    }

    /// Mudou alguma coisa (na NFS-e ou na NF-e) desde que foi carregado ou gravado.
    pub(super) fn alterado(&self) -> bool {
        self.formulario.alterado()
            || self.form_nfe.alterado()
            || self.form_nfce.alterado()
            || self.form_stripe.alterado()
    }

    /// Ha' um documento a caminho da Receita: fechar agora perde a resposta.
    fn envio_no_ar(&self, cx: &gpui_kit::App) -> bool {
        matches!(self.nova.read(cx).fase, super::nota::Fase::Enviando { .. })
            || matches!(
                self.nova_nfe.read(cx).fase,
                super::nfe_nova::Fase::Enviando(_)
            )
            || matches!(self.caixa.read(cx).fase, super::caixa::Fase::Enviando(_))
            || matches!(
                self.pedidos.read(cx).fase,
                super::pedidos::Fase::Trabalhando { .. }
            )
            || matches!(
                self.cancelamento.read(cx).fase,
                super::cancelar::Fase::Trabalhando(_)
            )
            || self.recebidas.dialogo.read(cx).envia_agora()
            || [&self.dialogo_nfe, &self.dialogo_nfce]
                .iter()
                .any(|d| matches!(d.read(cx).fase, super::nfe_dialogo::Fase::Trabalhando(_)))
    }

    /// O que foi digitado no ultimo instante ainda nao foi ao rascunho (ele espera a pessoa parar), e o que ja' saiu como nota pode ainda
    /// estar la'. O que ja' foi nao se grava de novo: passaria por cima do rascunho de outra janela, ou do que a pasta nova ja' tinha.
    fn guardar_os_rascunhos(&mut self, cx: &mut Context<Self>) -> RascunhosQueFaltam {
        use crate::servicos::tem_empresa;
        let mut faltam = RascunhosQueFaltam::default();
        let mut conta = |tela: &'static str, sem_emitente: bool, so_apagar: bool, ocupada: bool| {
            let lista = if so_apagar {
                &mut faltam.antigos
            } else if sem_emitente {
                &mut faltam.sem_emitente
            } else if ocupada {
                &mut faltam.ocupados
            } else {
                &mut faltam.perdidos
            };
            lista.push(tela);
        };
        self.nova.update(cx, |n, _| {
            if n.rascunho_por_gravar() && !n.guardar_o_rascunho_agora() {
                let (so_apagar, ocupada) = (n.so_falta_apagar(), n.pasta_ocupada());
                conta("Nova nota", !tem_empresa(&n.config), so_apagar, ocupada);
            }
        });
        self.nova_nfe.update(cx, |n, _| {
            if n.rascunho_por_gravar() && !n.guardar_o_rascunho_agora() {
                let (so_apagar, ocupada) = (n.so_falta_apagar(), n.pasta_ocupada());
                conta("Nova NF-e", !tem_empresa(&n.config), so_apagar, ocupada);
            }
        });
        self.caixa.update(cx, |k, _| {
            if k.rascunho_por_gravar() && !k.gravar_rascunho_agora(super::rascunho::PRAZO) {
                // o Caixa grava mesmo sem emitente: se falhou, foi a pasta
                conta("Caixa", false, k.cupom.vazio(), k.pasta_ocupada());
            }
        });
        faltam
    }

    /// Fechar a janela: com um envio no ar, ou com algo que se perde (a configuracao alterada e nao salva, um cadastro aberto, um
    /// rascunho que nao gravou), pergunta antes. `true` = pode fechar agora.
    pub(super) fn pode_fechar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let rascunhos = self.guardar_os_rascunhos(cx).texto();
        let cadastro =
            self.cadastros.read(cx).tem_o_que_perder() || self.produtos.read(cx).tem_o_que_perder();
        let config = self.alterado();
        let (titulo, mut texto, ok, cancelar) = if self.envio_no_ar(cx) {
            (
                "Espere a resposta da Receita",
                texto_do_fechar_com_envio(config, cadastro),
                "Fechar mesmo assim",
                "Esperar",
            )
        } else {
            let (titulo, texto) = match (config, cadastro) {
                (false, false) if rascunhos.is_empty() => return true,
                (false, false) => ("Fechar com o rascunho por resolver?", ""),
                (true, false) => (
                    "Fechar sem salvar as Configurações?",
                    "O que você mudou em Configurações ainda não foi salvo e será perdido.",
                ),
                (false, true) => (
                    "Fechar sem guardar o cadastro?",
                    "O cliente, serviço ou produto que você está preenchendo ainda não foi guardado e será perdido.",
                ),
                (true, true) => (
                    "Fechar sem salvar?",
                    "O que você mudou em Configurações e o cadastro que está preenchendo ainda não foram salvos e serão perdidos.",
                ),
            };
            (titulo, texto.to_string(), "Fechar sem salvar", "Voltar")
        };
        for frase in rascunhos {
            if !texto.is_empty() {
                texto.push(' ');
            }
            texto.push_str(&frase);
        }
        window.open_alert_dialog(cx, move |alerta, _, _| {
            alerta
                .title(titulo)
                .description(texto.clone())
                .confirm()
                .ok_text(ok)
                .cancel_text(cancelar)
                .on_ok(|_, window, _| {
                    window.remove_window();
                    true
                })
        });
        false
    }

    /// Por que o arquivo nao pode ser gravado agora, ou `None`.
    pub(super) fn motivo_sem_salvar(&self) -> Option<String> {
        if !self.alterado() {
            return Some("Nenhuma alteração para salvar.".into());
        }
        if let Some(m) = self.form_nfe.motivo_sem_salvar(&self.config_para_gravar()) {
            return Some(m);
        }
        if let Some(m) = self.form_nfce.motivo_sem_salvar(&self.config_para_gravar()) {
            return Some(m);
        }
        if let Some(m) = self
            .form_stripe
            .motivo_sem_salvar(&self.config_para_gravar())
        {
            return Some(m);
        }
        if self.formulario.alterado() {
            return self.formulario.motivo_sem_salvar();
        }
        None
    }

    // ---------------------------------------------------------------- a escolha NFS-e | NF-e

    /// Le a escolha lembrada da pasta de notas, fora da tela.
    pub(super) fn carregar_escolha(&mut self, efetiva: Config, cx: &mut Context<Self>) {
        let servicos = Arc::clone(&self.servicos);
        cx.spawn(async move |this, cx| {
            let escolha = cx
                .background_spawn(async move { servicos.ler_escolha_de_notas(&efetiva) })
                .await;
            this.update(cx, |this, cx| {
                this.escolha_notas = escolha;
                match escolha {
                    EscolhaDeNotas::Nfe => this.nfe.update(cx, |n, cx| n.recarregar(cx)),
                    EscolhaDeNotas::Nfce => this.nfce.update(cx, |n, cx| n.recarregar(cx)),
                    EscolhaDeNotas::Recebidas => this.recarregar_recebidas(cx),
                    EscolhaDeNotas::NfseRecebidas => this.recarregar_nfse_recebidas(cx),
                    EscolhaDeNotas::Nfse => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A pessoa escolheu NFS-e ou NF-e: troca a lista e lembra a escolha.
    pub(super) fn escolher_notas(&mut self, escolha: EscolhaDeNotas, cx: &mut Context<Self>) {
        if self.escolha_notas == escolha {
            return;
        }
        self.escolha_notas = escolha;
        let (servicos, efetiva) = (
            Arc::clone(&self.servicos),
            self.servicos.efetiva(&self.salvo),
        );
        cx.background_spawn(async move { servicos.gravar_escolha_de_notas(&efetiva, escolha) })
            .detach();
        match escolha {
            EscolhaDeNotas::Nfe => self.nfe.update(cx, |n, cx| n.recarregar(cx)),
            EscolhaDeNotas::Nfce => self.nfce.update(cx, |n, cx| n.recarregar(cx)),
            EscolhaDeNotas::Recebidas => self.recarregar_recebidas(cx),
            EscolhaDeNotas::NfseRecebidas => self.recarregar_nfse_recebidas(cx),
            EscolhaDeNotas::Nfse => self.notas.update(cx, |n, cx| n.recarregar(cx)),
        }
        cx.notify();
    }

    /// O seletor "NFS-e | NF-e | NFC-e | Recebidas" do alto da tela Notas. Na Nova nota (`de_emissao`) so' ha o que se
    /// emite: as recebidas nao se emitem.
    pub(super) fn seletor_de_notas(
        &self,
        de_emissao: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let opcoes: &'static [EscolhaDeNotas] = if de_emissao {
            &EscolhaDeNotas::DE_EMISSAO
        } else {
            &EscolhaDeNotas::TODAS
        };
        let atual = if de_emissao {
            self.escolha_notas.da_emissao()
        } else {
            self.escolha_notas
        };
        ToggleGroup::new("notas-documento")
            .segmented()
            .single()
            .children(opcoes.iter().enumerate().map(|(i, e)| {
                Toggle::new(SharedString::from(format!("notas-documento-{i}")))
                    .label(e.rotulo_do_seletor())
                    .checked(atual == *e)
            }))
            .on_click(cx.listener(move |this, estados: &Vec<bool>, _, cx| {
                if let Some(e) = estados.iter().position(|e| *e).and_then(|i| opcoes.get(i)) {
                    this.escolher_notas(*e, cx);
                }
            }))
    }

    /// A tela Notas ou a de nota nova esta mostrando a NF-e.
    pub(super) fn mostrando_a_nfe(&self) -> bool {
        // as recebidas tem o ambiente da NF-e (`[nfe].ambiente`): a distribuicao e a resposta usam esse
        match self.escolha_notas {
            EscolhaDeNotas::Nfe => matches!(self.tela, Tela::Notas | Tela::NovaNota),
            EscolhaDeNotas::Recebidas => self.tela == Tela::Notas,
            _ => false,
        }
    }

    /// "Usar como modelo" na NF-e: le a nota guardada fora da tela e leva os dados para a Nova NF-e. Com algo digitado,
    /// pergunta antes de substituir; com nota sem resposta ou envio em curso, nao substitui.
    pub(super) fn usar_nfe_como_modelo(
        &mut self,
        chave: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.levar_para_a_nova_nfe(chave, false, window, cx);
    }

    /// "Corrigir e transmitir": o mesmo caminho, com a nota em EPEC que a SEFAZ recusou.
    pub(super) fn corrigir_nfe_em_epec(
        &mut self,
        chave: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.levar_para_a_nova_nfe(chave, true, window, cx);
    }

    fn levar_para_a_nova_nfe(
        &mut self,
        chave: String,
        corrige: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let servicos = Arc::clone(&self.servicos);
        let efetiva = self.servicos.efetiva(&self.salvo);
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    if corrige {
                        servicos.correcao_da_nfe(&efetiva, &chave)
                    } else {
                        servicos.modelo_da_nfe(&efetiva, &chave)
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| match r {
                Ok(m) => this.aplicar_modelo_nfe(m, window, cx),
                Err(e) => window.push_notification(
                    Notification::warning(e.texto()).title(if corrige {
                        "Não foi possível abrir a correção"
                    } else {
                        "Não foi possível usar como modelo"
                    }),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn aplicar_modelo_nfe(&mut self, m: ModeloNfe, window: &mut Window, cx: &mut Context<Self>) {
        let resposta = self
            .nova_nfe
            .update(cx, |n, cx| n.receber_modelo(m, window, cx));
        match resposta {
            ModeloRecebido::Aplicado => {
                self.escolher_notas(EscolhaDeNotas::Nfe, cx);
                self.ir_para(Tela::NovaNota, cx);
            }
            ModeloRecebido::Recusado(texto) => window.push_notification(
                Notification::warning(texto).title("Não foi possível usar como modelo"),
                cx,
            ),
            ModeloRecebido::PedirConfirmacao(modelo) => {
                let raiz = cx.entity();
                window.open_alert_dialog(cx, move |alerta, _, _| {
                    let (raiz, modelo) = (raiz.clone(), modelo.clone());
                    alerta
                        .title("Substituir o que você preencheu?")
                        .description(
                            "A Nova NF-e tem dados preenchidos. Usar a nota escolhida como modelo apaga o que está no assistente e o rascunho salvo.",
                        )
                        .confirm()
                        .ok_text("Substituir")
                        .cancel_text("Manter o assistente")
                        .on_ok(move |_, window, cx| {
                            let modelo = (*modelo).clone();
                            raiz.update(cx, |r, cx| {
                                r.nova_nfe.update(cx, |n, cx| n.usar_modelo(modelo, true, window, cx));
                                r.escolher_notas(EscolhaDeNotas::Nfe, cx);
                                r.ir_para(Tela::NovaNota, cx);
                            });
                            true
                        })
                });
            }
        }
    }

    /// O ambiente da NF-e em vigor (arquivo com as variaveis por cima).
    pub(super) fn ambiente_da_nfe_em_vigor(&self) -> Ambiente {
        ambiente_da_nfe(&self.servicos.efetiva(&self.salvo).nfe)
    }

    /// A NF-e pode ser usada: a configuracao comum completa mais a UF.
    pub(super) fn nfe_pronta(&self, efetiva: &Config) -> bool {
        configuracao_completa(&self.salvo) && !efetiva.nfe.uf.trim().is_empty()
    }

    // ---------------------------------------------------------------- testar conexao

    /// "Testar conexao com a SEFAZ": so' pergunta se o servico esta no ar, com o certificado, no ambiente da NF-e.
    pub(super) fn testar_sefaz(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ocupado.sefaz || self.ocupado.senha {
            return;
        }
        let config = self.config_para_gravar();
        let senha = self.senha_digitada(cx);
        let servicos = Arc::clone(&self.servicos);
        let fabrica = servicos.fabrica_nfe();
        let testado = Testado::novo(&config, self.senha_digitada(cx));
        self.ocupado.sefaz = true;
        self.resultado_sefaz = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let preparo = cx
                .background_spawn(async move {
                    servicos
                        .preparar_nfe(&config, senha.as_ref())
                        .map(|p| (p, config))
                })
                .await;
            let resultado = match preparo {
                Ok((p, config)) => match fora::rede(testar_sefaz(fabrica, p, config)) {
                    Some(tarefa) => tarefa.await.unwrap_or(ResultadoSefaz::SemResposta),
                    None => ResultadoSefaz::Recusado {
                        texto: "Não foi possível preparar a chamada de rede.".into(),
                    },
                },
                Err(e) => ResultadoSefaz::Recusado {
                    texto: texto_do_erro(&e),
                },
            };
            this.update_in(cx, |this, window, cx| {
                this.ocupado.sefaz = false;
                // mudou o ambiente, o certificado ou a senha durante o teste: o resultado seria lido como o do novo
                let agora = Testado::novo(&this.config_para_gravar(), this.senha_digitada(cx));
                if testado.vale_para(&agora) {
                    this.resultado_sefaz = Some(resultado);
                } else {
                    avisar_que_mudou(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// O que muda o resultado de um "Testar": o certificado, a senha digitada, quem emite e o ambiente. Outro campo editado durante o
/// teste nao o invalida.
pub(super) struct Testado {
    config: [String; 6],
    senha: Option<Segredo>,
}

impl Testado {
    pub(super) fn novo(c: &Config, senha: Option<Segredo>) -> Self {
        Self {
            config: [
                c.sefin.pfx.clone(),
                c.sefin.ambiente.clone(),
                c.emitente.cnpj.clone(),
                c.emitente.cpf.clone(),
                c.nfe.ambiente.clone(),
                c.nfe.uf.clone(),
            ],
            senha,
        }
    }

    /// O que esta' na tela agora ainda e' o que se testou.
    pub(super) fn vale_para(&self, agora: &Self) -> bool {
        self.config == agora.config
            && self.senha.as_ref().map(Segredo::expor) == agora.senha.as_ref().map(Segredo::expor)
    }
}

/// O teste terminou, mas a pessoa mudou o certificado, a senha ou o ambiente enquanto ele corria.
pub(super) fn avisar_que_mudou(window: &mut Window, cx: &mut Context<Raiz>) {
    window.push_notification(
        Notification::info(
            "O certificado, a senha, o emitente ou o ambiente mudou durante a conferência, e o resultado era do que estava antes. Confira de novo.",
        )
        .title("Confira de novo"),
        cx,
    );
}

/// A frase de um erro de certificado ou senha, com o aviso de onde se resolve (o certificado e' o da NFS-e).
fn texto_do_erro(e: &ErroTela) -> String {
    match e {
        ErroTela::SemSenha => {
            "Falta a senha do certificado: digite-a ou guarde-a no cofre, na seção Sefin Nacional (o certificado é o mesmo da NFS-e).".into()
        }
        outro => outro.texto(),
    }
}

/// As telas cujo rascunho a pasta de notas nao aceitou ao fechar a janela.
#[derive(Default)]
pub(super) struct RascunhosQueFaltam {
    /// O que esta' na tela nao foi gravado: fechando, se perde.
    pub(super) perdidos: Vec<&'static str>,
    /// Como `perdidos`, e a pasta ja' tem outro rascunho (ou nao se sabe): o da tela nao passou por cima.
    pub(super) ocupados: Vec<&'static str>,
    /// Como `perdidos`, mas a configuracao ainda nao diz quem emite: nao ha' pasta de quem guardar.
    pub(super) sem_emitente: Vec<&'static str>,
    /// A tela esta' vazia, ou a nota ja' saiu, e o rascunho de antes continua na pasta: reaberta a janela, ele volta.
    pub(super) antigos: Vec<&'static str>,
}

impl RascunhosQueFaltam {
    /// O aviso, em frases; nenhuma = nada falta.
    pub(super) fn texto(&self) -> Vec<String> {
        let mut frases = Vec::new();
        if !self.perdidos.is_empty() {
            frases.push(format!(
                "A pasta de notas não deixou guardar o rascunho ({}): o que está preenchido ali será perdido. Veja se a pasta abre e se há espaço no disco, e feche de novo.",
                self.perdidos.join(", ")
            ));
        }
        if !self.sem_emitente.is_empty() {
            frases.push(format!(
                "Falta o CNPJ ou o CPF de quem emite nas Configurações, e sem ele o rascunho não é guardado ({}): o que está preenchido ali será perdido.",
                self.sem_emitente.join(", ")
            ));
        }
        if !self.ocupados.is_empty() {
            frases.push(format!(
                "A pasta de notas já tem outro rascunho, ou não grava ({}): o que está na tela não foi guardado e será perdido. Para ficar com ele, volte e escolha \"Ficar com o da tela\".",
                self.ocupados.join(", ")
            ));
        }
        if !self.antigos.is_empty() {
            frases.push(format!(
                "A pasta de notas não deixou apagar o rascunho antigo ({}): ele aparece de novo quando a janela reabrir. Não o emita outra vez se a nota dele já saiu.",
                self.antigos.join(", ")
            ));
        }
        frases
    }
}

/// O aviso de fechar com um envio no ar, com o que mais se perde.
pub(super) fn texto_do_fechar_com_envio(config: bool, cadastro: bool) -> String {
    let perde = match (config, cadastro) {
        (false, false) => "",
        (true, false) => " O que você mudou em Configurações também se perde.",
        (false, true) => {
            " O cliente, serviço ou produto que você está preenchendo também se perde."
        }
        (true, true) => {
            " O que você mudou em Configurações e o cadastro que está preenchendo também se perdem."
        }
    };
    format!("Um envio está em andamento. Se a janela fechar agora, a nota pode sair sem você ver o resultado.{perde} O envio termina sozinho, com ou sem resposta, em poucos minutos.")
}
