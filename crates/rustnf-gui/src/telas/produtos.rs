// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tela Produtos: o cadastro que a Nova NF-e e o Caixa usam (lista, busca, editar, apagar). E' o cadastro COMUM da
//! aplicacao, o mesmo de `rustnf produtos`, da API e do assistente (`servicos::produtos`). Os produtos novos entram
//! sozinhos quando uma NF-e e' autorizada; aqui a pessoa corrige o que precisar (NCM, valor, origem) e apaga o que nao
//! vende mais. O detalhe fiscal que ela fixou numa nota aparece e pode ser limpo, mas nao e' editado aqui (isso se faz na
//! nota). O que a tela nao mostra (GTIN, beneficio fiscal) fica como a linha de comando gravou.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::form::v_form;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window,
};
use rustnf::reforma::calendario::inicio_cobranca;
use rustnf_app::config::Config;

use super::buscar_codigo::{BuscarCodigo, Catalogo, EventoBusca};
use super::nfe_nova::hoje_em_brasilia;
use super::pecas::{cabecalho, campo, cartao, estado_vazio, faixa, Negrito as _, LARGURA_FORM};
use super::seletivo::Bloco;
use crate::modelo::certificado::Gravidade;
use crate::modelo::class_trib_busca::ajuda_do_class_trib;
use crate::modelo::mascara::dinheiro_para_decimal;
use crate::modelo::ncm_busca::ajuda_do_ncm;
use crate::modelo::nfe_campos::{formatar_ncm, CampoItem};
use crate::modelo::nfe_fiscal::Origem;
use crate::modelo::nfe_ibscbs::leva_o_grupo;
use crate::modelo::nfe_nova::{ContextoNfe, ItemNfe};
use crate::modelo::nfe_produtos::{Cadastro, Lido, Produto};
use crate::modelo::nfe_seletivo::dia_do_cadastro;
use crate::servicos::{ErroTela, Servicos};
use crate::telas::digitacao::{entrar_no_dinheiro, reescrever, sair_do_dinheiro};

/// O que o preco do cadastro quer dizer para quem leva o IBS e a CBS na nota.
fn preco_com_ibs_cbs() -> SharedString {
    format!(
        "No Caixa, já com a CBS e o IBS. Na Nova NF-e, eles somam a partir de {}.",
        inicio_cobranca().format("%d/%m/%Y")
    )
    .into()
}

/// Os campos de texto da edicao de um produto.
const CAMPOS: [CampoItem; 10] = [
    CampoItem::Codigo,
    CampoItem::Descricao,
    CampoItem::Unidade,
    CampoItem::Valor,
    CampoItem::Ncm,
    CampoItem::Cest,
    CampoItem::ClassTrib,
    CampoItem::SeletivoTeor,
    CampoItem::SeletivoAliquota,
    CampoItem::SeletivoLitros,
];

/// O que se esta editando.
#[derive(Debug, Clone, PartialEq)]
enum Edicao {
    /// Nada.
    Nenhuma,
    /// Um produto novo.
    Novo,
    /// O produto da posicao (na lista inteira).
    Existente(usize),
}

/// A tela.
pub(super) struct TelaProdutos {
    servicos: Arc<Servicos>,
    config: Config,
    pronta: bool,
    cadastro: Cadastro,
    aviso: Option<String>,
    /// O aviso da troca de empresa: reler a lista nao o apaga, abrir um produto sim.
    aviso_da_troca: Option<String>,
    carregado: bool,
    busca: Entity<InputState>,
    edicao: Edicao,
    /// O produto como estava ao abrir a edicao: a lista pode mudar por baixo (uma nota autorizada, a linha de comando).
    original: Option<Produto>,
    /// Quantos formularios ja' se abriram: diz se o de agora ainda e' o que um Guardar em andamento enviou.
    abertura: u64,
    /// O produto em edicao, como item (os campos de texto o preenchem).
    buffer: ItemNfe,
    entradas: BTreeMap<CampoItem, Entity<InputState>>,
    erro: Option<String>,
    salvando: bool,
    /// O que esta' gravando agora: o formulario igual a ele nao se perde quando a empresa muda.
    no_ar: Option<ItemNfe>,
    /// Mostra todas as situacoes do Imposto Seletivo.
    situacoes: bool,
    /// O dialogo "Buscar NCM".
    pub(super) buscar_ncm: Entity<BuscarCodigo>,
    /// O dialogo "Buscar classificacao" (do IBS/CBS).
    pub(super) buscar_class_trib: Entity<BuscarCodigo>,
    _subs: Vec<Subscription>,
}

/// O que se mandou guardar, para o fim da gravacao saber se o formulario ainda e' o mesmo.
pub(super) struct Enviado {
    edicao: Edicao,
    buffer: ItemNfe,
    abertura: u64,
    /// O codigo do produto antes da edicao (`None` = produto novo).
    codigo_de_antes: Option<String>,
    descricao: String,
}

/// Dois avisos num so': o que veio primeiro nao se perde.
fn juntos(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    }
}

impl TelaProdutos {
    pub(super) fn new(
        servicos: Arc<Servicos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let busca =
            cx.new(|cx| InputState::new(window, cx).placeholder("Buscar por nome, código ou NCM"));
        let mut subs = vec![
            cx.subscribe_in(&busca, window, |_, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut entradas = BTreeMap::new();
        for c in CAMPOS {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(c.dica()));
            subs.push(cx.subscribe_in(
                &e,
                window,
                move |this, entrada, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => {
                        let texto = entrada.read(cx).value().to_string();
                        let normal = c.definir(&mut this.buffer, &texto);
                        if normal != texto {
                            reescrever(entrada, &normal, window, cx);
                        }
                        this.erro = None;
                        cx.notify();
                    }
                    InputEvent::Focus if c.e_dinheiro() => {
                        entrar_no_dinheiro(entrada, window, cx);
                    }
                    InputEvent::Blur if c.e_dinheiro() => {
                        let texto = sair_do_dinheiro(entrada, window, cx);
                        c.definir(&mut this.buffer, &texto);
                    }
                    _ => {}
                },
            ));
            entradas.insert(c, e);
        }
        let buscar_ncm = cx.new(|cx| BuscarCodigo::new(Catalogo::Ncm, window, cx));
        let buscar_class_trib = cx.new(|cx| BuscarCodigo::new(Catalogo::ClassTrib, window, cx));
        for (dialogo, campo) in [
            (&buscar_ncm, CampoItem::Ncm),
            (&buscar_class_trib, CampoItem::ClassTrib),
        ] {
            subs.push(cx.subscribe_in(
                dialogo,
                window,
                move |this, _, ev: &EventoBusca, window, cx| match ev {
                    EventoBusca::Escolheu(codigo) => {
                        this.escolheu_codigo(campo, codigo, window, cx)
                    }
                },
            ));
        }
        Self {
            servicos,
            config: Config::default(),
            pronta: false,
            cadastro: Cadastro::default(),
            aviso: None,
            aviso_da_troca: None,
            carregado: false,
            busca,
            edicao: Edicao::Nenhuma,
            original: None,
            abertura: 0,
            buffer: ItemNfe::default(),
            entradas,
            erro: None,
            salvando: false,
            no_ar: None,
            situacoes: false,
            buscar_ncm,
            buscar_class_trib,
            _subs: subs,
        }
    }

    /// O erro que a tela mostra no formulario (os testes conferem).
    #[cfg(test)]
    pub(super) fn erro_atual(&self) -> Option<&str> {
        self.erro.as_deref()
    }

    /// O aviso da leitura da lista.
    #[cfg(test)]
    pub(super) fn aviso_atual(&self) -> Option<&str> {
        self.aviso.as_deref()
    }

    /// A lista em outra ordem, como depois de uma nota autorizada incluir um produto com a edicao aberta.
    #[cfg(test)]
    pub(super) fn inverter_a_lista(&mut self) {
        self.cadastro.produtos.reverse();
    }

    /// Quantos produtos o cadastro tem (os testes esperam por isso).
    #[cfg(test)]
    pub(super) fn total(&self) -> usize {
        self.cadastro.produtos.len()
    }

    #[cfg(test)]
    pub(super) fn aviso_na_tela(&self) -> Option<String> {
        self.avisos()
    }

    /// O que a tela avisa: o da troca de empresa e o da leitura da lista.
    fn avisos(&self) -> Option<String> {
        juntos(self.aviso_da_troca.clone(), self.aviso.clone())
    }

    /// A janela entrega a configuracao (a efetiva).
    pub(super) fn definir_config(&mut self, config: Config, pronta: bool, cx: &mut Context<Self>) {
        let mudou = crate::servicos::outra_pasta(&self.config, &config);
        // o produto aberto e' do cadastro da outra empresa: guardado agora, entraria no desta
        let fechou = crate::servicos::outra_empresa(&self.config, &config)
            && self.carregado
            && self.edicao != Edicao::Nenhuma;
        if fechou {
            self.edicao = Edicao::Nenhuma;
            self.original = None;
            self.erro = None;
            // o que ja' estava gravando termina no cadastro dele, e `salvou` diz como
            if self.no_ar.as_ref() != Some(&self.buffer) {
                self.aviso_da_troca = Some("A pasta de notas mudou: o produto que estava aberto era do cadastro da outra pasta e não foi guardado.".into());
            }
        }
        self.config = config;
        self.pronta = pronta;
        self.carregado &= !mudou;
        if mudou {
            // a lista era da outra pasta: se a leitura desta falhar, nao fica a de la'
            self.cadastro = Cadastro::default();
        }
        if pronta && !self.carregado {
            self.recarregar(cx);
        }
        cx.notify();
    }

    /// Ha' um produto aberto com o que a pessoa digitou e ainda nao guardou.
    pub(super) fn tem_o_que_perder(&self) -> bool {
        self.edicao != Edicao::Nenhuma
            && self.buffer
                != (self.original.as_ref()).map_or_else(ItemNfe::default, Produto::para_item)
    }

    /// Fica com o que foi lido de `pasta`. A leitura que falhou nao esvazia a lista (o aviso diz o que houve), e a que comecou
    /// antes de a pasta mudar nao entra na lista da outra. O aviso da troca de pasta nao e' dela: fica ate' a pessoa abrir um produto.
    fn receber(&mut self, lido: Lido, pasta: &Config) {
        if crate::servicos::outra_pasta(&self.config, pasta) {
            return;
        }
        self.aviso = lido.aviso;
        if lido.lida {
            self.cadastro = lido.cadastro;
        }
    }

    /// Le o cadastro de novo, fora da tela (a Nova NF-e pode ter guardado produtos).
    pub(super) fn recarregar(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        self.carregado = true;
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let (lido, config) = cx
                .background_spawn(async move { (servicos.ler_produtos(&config), config) })
                .await;
            this.update(cx, |this, cx| {
                this.receber(lido, &config);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Poe na lista o produto como foi gravado, no lugar do de codigo `antes` (o que se editou) ou no fim.
    fn por_na_lista(&mut self, p: Produto, antes: Option<&str>) {
        let lista = &mut self.cadastro.produtos;
        match lista.iter().position(|q| Some(q.codigo.as_str()) == antes) {
            Some(i) => lista[i] = p,
            None => lista.push(p),
        }
    }

    /// Abre outro produto (ou um novo). Com um aberto e mexido, pergunta antes: o que foi digitado nele se perderia.
    fn pedir_edicao(&mut self, edicao: Edicao, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tem_o_que_perder() {
            self.abrir_edicao(edicao, window, cx);
            return;
        }
        let tela = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, edicao) = (tela.clone(), edicao.clone());
            alerta
                .title("Trocar de produto sem guardar?")
                .description(
                    "O que você digitou no produto aberto ainda não foi guardado e será perdido.",
                )
                .confirm()
                .ok_text("Trocar sem guardar")
                .cancel_text("Voltar ao produto")
                .on_ok(move |_, window, cx| {
                    let edicao = edicao.clone();
                    tela.update(cx, |t, cx| t.abrir_edicao(edicao, window, cx));
                    true
                })
        });
    }

    fn abrir_edicao(&mut self, edicao: Edicao, window: &mut Window, cx: &mut Context<Self>) {
        self.original = match &edicao {
            Edicao::Existente(i) => self.cadastro.produtos.get(*i).cloned(),
            _ => None,
        };
        self.buffer = (self.original.as_ref()).map_or_else(ItemNfe::default, Produto::para_item);
        self.edicao = edicao;
        self.abertura += 1;
        self.situacoes = false;
        self.erro = None;
        self.aviso_da_troca = None;
        for c in CAMPOS {
            let texto = c.texto(&self.buffer);
            if let Some(e) = self.entradas.get(&c) {
                e.update(cx, |e, cx| e.set_value(texto, window, cx));
            }
        }
        cx.notify();
    }

    fn salvar(&mut self, cx: &mut Context<Self>) {
        if self.salvando {
            return;
        }
        let produto = Produto::do_item(&self.buffer);
        if produto.descricao.is_empty() {
            self.erro = Some("Falta dizer o que é o produto.".into());
            cx.notify();
            return;
        }
        if !produto.completo() {
            self.erro = Some(
                "O NCM precisa de 8 dígitos. Não sabe? Clique em \"Buscar NCM\" e escreva o que é o produto.".into(),
            );
            cx.notify();
            return;
        }
        // o preco que nao se le ia para o cadastro em branco; o de mais de 2 casas, que a tela nao edita, fica como estava
        let mexeu = self.original.as_ref().map(|o| &o.valor) != Some(&produto.valor);
        if mexeu
            && !produto.valor.trim().is_empty()
            && dinheiro_para_decimal(&produto.valor).is_none()
        {
            self.erro = Some("O valor não serve. Digite em reais e centavos (ex.: 12,50).".into());
            cx.notify();
            return;
        }
        let anterior = self.original.clone();
        let enviado = self.o_que_vai();
        self.salvando = true;
        self.no_ar = Some(self.buffer.clone());
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let (r, lido, config) = cx
                .background_spawn(async move {
                    let r = servicos.salvar_produto(&config, &produto, anterior.as_ref());
                    // a lista se rele tambem na recusa: quem cancela e abre de novo ve o que mudou
                    (r, servicos.ler_produtos(&config), config)
                })
                .await;
            this.update(cx, |this, cx| {
                this.salvou(&enviado, r, lido, &config);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O formulario como esta', para [`Self::salvou`] comparar.
    pub(super) fn o_que_vai(&self) -> Enviado {
        Enviado {
            edicao: self.edicao.clone(),
            buffer: self.buffer.clone(),
            abertura: self.abertura,
            codigo_de_antes: self.original.as_ref().map(|o| o.codigo.clone()),
            descricao: self.buffer.descricao.trim().to_string(),
        }
    }

    /// A gravacao terminou (`r`), e a lista se releu (`lido`) da pasta de `config`.
    pub(super) fn salvou(
        &mut self,
        enviado: &Enviado,
        r: Result<Produto, ErroTela>,
        lido: Lido,
        config: &Config,
    ) {
        self.salvando = false;
        self.no_ar = None;
        let releu = lido.lida;
        let daqui = !crate::servicos::outra_pasta(&self.config, config);
        self.receber(lido, config);
        if let (Ok(p), true, false) = (&r, daqui, releu) {
            // gravou, e a lista nao se releu: o produto entra nela como ficou no cadastro
            self.por_na_lista(p.clone(), enviado.codigo_de_antes.as_deref());
        }
        // a pessoa abriu outro (ou seguiu digitando) enquanto este gravava: o formulario de agora fica
        let o_mesmo = enviado.edicao == self.edicao && enviado.buffer == self.buffer;
        let o_aberto = self.abertura == enviado.abertura && self.edicao != Edicao::Nenhuma;
        if !daqui {
            // a lista na tela e' de outra pasta e nao mostra o que houve: o aviso fica (o erro do formulario aberto vai nele)
            let texto = match &r {
                Ok(p) => Some(format!(
                    "O produto \"{}\" foi guardado no cadastro da pasta de notas de antes, como estava ao clicar em Guardar.",
                    p.descricao
                )),
                Err(_) if o_mesmo || o_aberto => None,
                Err(e) => Some(format!(
                    "O produto \"{}\" não foi guardado no cadastro da pasta de notas de antes. {}",
                    enviado.descricao,
                    e.texto()
                )),
            };
            self.aviso_da_troca = juntos(self.aviso_da_troca.take(), texto);
        }
        match r {
            Ok(_) if o_mesmo => self.edicao = Edicao::Nenhuma,
            Ok(gravado) if o_aberto && daqui => {
                // seguiu digitando no mesmo: o proximo Guardar troca o que acabou de ser gravado, achado pelo codigo (outro
                // produto pode ter a mesma descricao)
                let i = (self.cadastro.produtos.iter()).position(|p| p.codigo == gravado.codigo);
                if let Some(i) = i {
                    self.original = Some(self.cadastro.produtos[i].clone());
                    self.edicao = Edicao::Existente(i);
                } else {
                    // outro programa o apagou logo depois: o que se digitou fica, e Guardar o cria de novo
                    self.original = None;
                    self.edicao = Edicao::Novo;
                }
            }
            Ok(_) => {}
            Err(e) if o_mesmo || o_aberto => self.erro = Some(e.texto()),
            Err(_) if !daqui => {}
            // o erro e' do produto de antes, e nao do que esta' na tela
            Err(e) => {
                let texto = format!(
                    "O produto \"{}\" não foi guardado. {}",
                    enviado.descricao,
                    e.texto()
                );
                self.aviso = juntos(Some(texto), self.aviso.take());
            }
        }
    }

    fn pedir_para_apagar(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.cadastro.produtos.get(i).cloned() else {
            return;
        };
        let tela = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let (tela, p) = (tela.clone(), p.clone());
            alerta
                .title(format!("Apagar \"{}\" do cadastro?", p.descricao))
                .description("As notas já emitidas não mudam. O produto deixa de aparecer na busca da Nova NF-e e do Caixa, e o assistente de IA deixa de achá-lo pelo código.")
                .confirm()
                .ok_text("Apagar")
                .cancel_text("Manter")
                .on_ok(move |_, window, cx| {
                    let p = p.clone();
                    tela.update(cx, |t, cx| t.apagar(p, window, cx));
                    true
                })
        });
    }

    pub(super) fn apagar(&mut self, p: Produto, window: &mut Window, cx: &mut Context<Self>) {
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let (apagado, pasta) = (p.clone(), config.clone());
        let aberto = self.o_que_vai();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_spawn(async move {
                    servicos.apagar_produto(&config, &p)?;
                    let lido = servicos.ler_produtos(&config);
                    Ok::<_, crate::servicos::ErroTela>((lido, config))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                match r {
                    Ok((lido, config)) => this.apagou(&aberto, &apagado, lido, &config),
                    Err(e) if crate::servicos::outra_pasta(&this.config, &pasta) => {
                        let texto = format!(
                            "O produto \"{}\" não foi apagado do cadastro da pasta de notas de antes. {}",
                            apagado.descricao,
                            e.texto()
                        );
                        this.aviso_da_troca = juntos(this.aviso_da_troca.take(), Some(texto));
                    }
                    Err(e) => window.push_notification(
                        Notification::warning(e.texto()).title("Não foi possível apagar"),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// O produto `p` saiu do cadastro, e a lista se releu (`lido`) da pasta de `config`. `aberto` e' o formulario como estava
    /// ao mandar apagar.
    pub(super) fn apagou(&mut self, aberto: &Enviado, p: &Produto, lido: Lido, config: &Config) {
        let daqui = !crate::servicos::outra_pasta(&self.config, config);
        let releu = lido.lida;
        self.receber(lido, config);
        if daqui && !releu {
            self.cadastro.produtos.retain(|q| q.codigo != p.codigo);
        }
        if !daqui {
            // a lista de agora pode ter o mesmo produto, e sem o aviso pareceria que ele nao saiu
            let texto = format!(
                "O produto \"{}\" foi apagado do cadastro da pasta de notas de antes.",
                p.descricao
            );
            self.aviso_da_troca = juntos(self.aviso_da_troca.take(), Some(texto));
        }
        // so' fecha o formulario do produto que saiu: o de outro (ou um novo) segue com o que foi digitado. Noutra pasta o mesmo
        // codigo pode ser de outro produto, e so' vale o formulario que ja' estava aberto
        let o_que_saiu = (self.original.as_ref()).is_some_and(|o| o.codigo == p.codigo);
        if o_que_saiu && (daqui || self.abertura == aberto.abertura) {
            self.edicao = Edicao::Nenhuma;
            self.original = None;
        }
    }

    /// Abre o dialogo "Buscar NCM", ja buscando pela descricao do produto em edicao.
    fn abrir_busca_ncm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edicao == Edicao::Nenhuma {
            return;
        }
        let termo = self.buffer.descricao.clone();
        let hoje = hoje_em_brasilia(self.servicos.agora());
        let (ncm, pasta) = (self.servicos.tabela_ncm(), self.config.notas.pasta.clone());
        self.buscar_ncm.update(cx, |b, cx| {
            b.permitir_atualizar(ncm, pasta);
            b.abrir(&termo, hoje, window, cx);
        });
    }

    /// Abre o dialogo "Buscar classificacao" pelo codigo do campo (vazio, so' a busca) e com a sugestao do NCM.
    fn abrir_busca_class_trib(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edicao == Edicao::Nenhuma {
            return;
        }
        let (termo, ncm) = (self.buffer.class_trib.clone(), self.buffer.ncm.clone());
        let hoje = hoje_em_brasilia(self.servicos.agora());
        self.buscar_class_trib.update(cx, |b, cx| {
            b.sugerir_pelo_ncm(&ncm);
            b.abrir(&termo, hoje, window, cx);
        });
    }

    /// A pessoa clicou num codigo do dialogo do `campo`: vai para o produto em edicao.
    fn escolheu_codigo(
        &mut self,
        campo: CampoItem,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.edicao == Edicao::Nenhuma {
            return;
        }
        let normal = campo.definir(&mut self.buffer, codigo);
        if let Some(e) = self.entradas.get(&campo) {
            e.update(cx, |e, cx| e.set_value(normal, window, cx));
        }
        self.erro = None;
        cx.notify();
    }

    fn limpar_o_fixado(&mut self, cx: &mut Context<Self>) {
        self.buffer.icms = None;
        self.buffer.aliquota_icms.clear();
        self.buffer.cfop = None;
        self.buffer.icms_codigo = None;
        self.buffer.pis_cst = None;
        cx.notify();
    }

    fn formulario(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let campo_de = |c: CampoItem, s: &Self| -> AnyElement {
            match s.entradas.get(&c) {
                Some(e) => Input::new(e)
                    .id(SharedString::from(format!("produto-{c:?}")))
                    .into_any_element(),
                None => div().into_any_element(),
            }
        };
        let muted = cx.theme().muted_foreground;
        let hoje = hoje_em_brasilia(self.servicos.agora());
        let origem = self.buffer.origem;
        let fixado = self.buffer.icms.is_some()
            || self.buffer.cfop.is_some()
            || self.buffer.icms_codigo.is_some()
            || self.buffer.pis_cst.is_some();
        // a classificacao que o cadastro ja' tem aparece em qualquer regime: escondida, ninguem a corrigiria
        let ibscbs = leva_o_grupo(&ContextoNfe::de_config(&self.config, hoje, 0));
        let com_class_trib = ibscbs || !self.buffer.class_trib.is_empty();
        // o preco de combustivel (5,899): a tela o mostra e o guarda como esta', mas so' edita reais e centavos
        let preco = self.buffer.valor.trim();
        let mais_casas = !preco.is_empty()
            && self.original.as_ref().is_some_and(|o| o.valor == preco)
            && dinheiro_para_decimal(preco).is_none();
        let ajuda_do_preco: Option<SharedString> = if mais_casas {
            Some("Este preço tem mais de 2 casas e fica como está. Se você o mudar aqui, digite em reais e centavos.".into())
        } else {
            ibscbs.then(preco_com_ibs_cbs)
        };
        let titulo = if self.edicao == Edicao::Novo {
            "Produto novo"
        } else {
            "Editar o produto"
        };
        let mut c = cartao(cx)
            .id("produto-em-edicao")
            .child(div().font_semibold().child(titulo))
            .child(
                v_form()
                    .columns(3)
                    .child(
                        campo(
                            "O que é",
                            true,
                            None,
                            None,
                            campo_de(CampoItem::Descricao, self),
                        )
                        .col_span(2),
                    )
                    .child(
                        campo(
                            "Código",
                            false,
                            Some("Chave do produto no cadastro, a mesma que o assistente usa. Vazio: a descrição faz as vezes dele.".into()),
                            None,
                            campo_de(CampoItem::Codigo, self),
                        )
                        .col_span(1),
                    )
                    .child(
                        campo(
                            "Unidade",
                            true,
                            None,
                            None,
                            campo_de(CampoItem::Unidade, self),
                        )
                        .col_span(1),
                    )
                    .child(
                        campo(
                            "Valor de cada (R$)",
                            false,
                            ajuda_do_preco,
                            None,
                            campo_de(CampoItem::Valor, self),
                        )
                        .col_span(1),
                    )
                    .child(
                        campo(
                            "NCM",
                            true,
                            Some(ajuda_do_ncm(&self.buffer.ncm, hoje).into()),
                            None,
                            campo_de(CampoItem::Ncm, self),
                        )
                        .col_span(2),
                    )
                    .child(
                        campo("CEST", false, None, None, campo_de(CampoItem::Cest, self))
                            .col_span(1),
                    ),
            )
            .child(
                h_flex().child(
                    Button::new("produto-buscar-ncm")
                        .label("Buscar NCM")
                        .icon(IconName::Search)
                        .outline()
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| this.abrir_busca_ncm(window, cx))),
                ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(Origem::TODAS.iter().map(|o| {
                        let o = *o;
                        Button::new(SharedString::from(format!("produto-origem-{}", o.rotulo())))
                            .label(o.rotulo())
                            .small()
                            .when(origem == o, |b| b.primary())
                            .when(origem != o, |b| b.outline())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.buffer.origem = o;
                                cx.notify();
                            }))
                    })),
            );
        if com_class_trib {
            c = c
                .child(v_form().columns(1).child(campo(
                    "Classificação do IBS/CBS (cClassTrib)",
                    false,
                    Some(ajuda_do_class_trib(&self.buffer.class_trib, hoje).into()),
                    None,
                    campo_de(CampoItem::ClassTrib, self),
                )))
                .child(
                    h_flex().child(
                        Button::new("produto-buscar-ctrib")
                            .label("Buscar classificação")
                            .icon(IconName::Search)
                            .outline()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.abrir_busca_class_trib(window, cx)
                            })),
                    ),
                );
        }
        let tela = cx.entity();
        let seletivo = Bloco {
            id: "produto-seletivo".into(),
            item: &self.buffer,
            dia: dia_do_cadastro(hoje),
            todas: self.situacoes,
            venda: false,
            travado: self.salvando,
            conta: None,
            escolher: Rc::new(move |e, cx| {
                tela.update(cx, |this, cx| {
                    e.aplicar(&mut this.buffer);
                    cx.notify();
                });
            }),
        }
        .desenhar(|c| campo_de(c, self), cx);
        let tem_seletivo = seletivo.is_some();
        c = c.children(seletivo).when(tem_seletivo, |c| {
            c.child(
                h_flex().child(
                    Button::new("produto-seletivo-todas")
                        .label(if self.situacoes {
                            "Mostrar só as situações comuns"
                        } else {
                            "Ver todas as situações do Imposto Seletivo"
                        })
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.situacoes = !this.situacoes;
                            cx.notify();
                        })),
                ),
            )
        });
        if fixado {
            c = c.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(muted).child(
                        "Este produto guarda um detalhe fiscal fixado numa nota (ICMS, CFOP ou CST). Ele vale em toda nota nova.",
                    ))
                    .child(
                        Button::new("produto-limpar-fixado")
                            .label("Limpar o detalhe fixado")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.limpar_o_fixado(cx))),
                    ),
            );
        }
        if let Some(e) = self.erro.clone() {
            c = c.child(faixa(Gravidade::Erro, e, cx).id("produto-erro"));
        }
        c.child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("produto-salvar")
                        .label(if self.salvando {
                            "Guardando..."
                        } else {
                            "Guardar"
                        })
                        .primary()
                        .disabled(self.salvando)
                        .on_click(cx.listener(|this, _, _, cx| this.salvar(cx))),
                )
                .child(
                    Button::new("produto-cancelar")
                        .label("Cancelar")
                        .outline()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.abrir_edicao(Edicao::Nenhuma, window, cx);
                        })),
                ),
        )
        .into_any_element()
    }
}

impl Render for TelaProdutos {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.pronta {
            return estado_vazio(
                IconName::Settings,
                "Falta configurar a NF-e",
                "O cadastro de produtos mora na pasta das notas: complete a configuração (emitente, certificado e pasta das notas) primeiro.",
                Vec::new(),
                cx,
            )
            .into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let termo = self.busca.read(cx).value().to_string();
        let todos = self.cadastro.produtos.clone();
        let achados = self.cadastro.indices(&termo, usize::MAX);
        let mut coluna = v_flex().gap_4().child(cabecalho(
            "Produtos",
            "O que a loja vende, com NCM e origem, para a próxima nota não pedir tudo de novo. Os produtos novos entram aqui quando a nota é autorizada. É o mesmo cadastro da linha de comando e do assistente de IA.",
            cx,
        ));
        if let Some(a) = self.avisos() {
            coluna = coluna.child(faixa(Gravidade::Aviso, a, cx).id("produtos-aviso"));
        }
        coluna = coluna.child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.busca).id("produtos-busca")),
                )
                .child(
                    Button::new("produtos-novo")
                        .label("Produto novo")
                        .icon(IconName::Plus)
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pedir_edicao(Edicao::Novo, window, cx);
                        })),
                ),
        );
        if self.edicao != Edicao::Nenhuma {
            coluna = coluna.child(self.formulario(cx));
        }
        if todos.is_empty() {
            coluna = coluna.child(
                faixa(
                    Gravidade::Neutro,
                    "O cadastro está vazio. Use Produto novo, ou emita uma NF-e: os produtos dela entram aqui sozinhos.",
                    cx,
                )
                .id("produtos-vazio"),
            );
        } else if achados.is_empty() {
            coluna = coluna.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Nenhum produto combina com a busca."),
            );
        } else {
            let mut lista = v_flex().gap_2().id("produtos-lista");
            for i in achados {
                let p = &todos[i];
                let resumo = format!(
                    "{}NCM {} · {} · {}",
                    if p.codigo.is_empty() {
                        String::new()
                    } else {
                        format!("Cód. {} · ", p.codigo)
                    },
                    formatar_ncm(&p.ncm),
                    if p.valor.is_empty() {
                        "sem valor".to_string()
                    } else {
                        format!("R$ {}", p.valor)
                    },
                    p.origem.rotulo(),
                );
                lista = lista.child(
                    h_flex()
                        .id(SharedString::from(format!("produto-linha-{i}")))
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(div().text_sm().font_semibold().child(p.descricao.clone()))
                                .child(div().text_xs().text_color(muted).child(resumo))
                                .when(!p.fixado.vazio(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("Detalhe fiscal fixado"),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new(SharedString::from(format!("produto-editar-{i}")))
                                        .label("Editar")
                                        .outline()
                                        .small()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.pedir_edicao(Edicao::Existente(i), window, cx);
                                        })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("produto-apagar-{i}")))
                                        .label("Apagar")
                                        .icon(IconName::Delete)
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.pedir_para_apagar(i, window, cx);
                                        })),
                                ),
                        ),
                );
            }
            coluna = coluna.child(lista);
        }
        div()
            .id("tela-produtos")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(LARGURA_FORM))
                    .mx_auto()
                    .px_6()
                    .py_6()
                    .child(coluna),
            )
            .into_any_element()
    }
}
