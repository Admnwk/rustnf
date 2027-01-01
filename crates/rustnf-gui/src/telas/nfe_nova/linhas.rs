// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os produtos da Nova NF-e (as linhas de campos de texto, acrescentar, tirar, o cadastro) e o rascunho que sobrevive a
//! fechar a janela.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Window};
use rustnf_app::config::Config;

use super::{EstadoDoRascunho, Fase, LinhaItem, NovaNfe, ESPERA_DO_RASCUNHO};
use crate::modelo::nfe_campos::CampoItem;
use crate::modelo::nfe_nova::ItemNfe;
use crate::modelo::nfe_produtos::Produto;
use crate::modelo::nfe_rascunho::{codificar, Rascunho, ARQUIVO};
use crate::servicos::Servicos;
use crate::telas::buscar_codigo::BuscarCodigo;
use crate::telas::digitacao::{entrar_no_dinheiro, reescrever, sair_do_dinheiro};
use crate::telas::rascunho::{agora, na_vez, Alvo, Dela, Fez, PRAZO};

/// Poe a venda no rascunho da pasta, sem passar por cima do de outra que o `alvo` protege. `true` = a pasta tem o que esta' na tela.
fn gravar_na_pasta(servicos: &Servicos, config: &Config, rascunho: &Rascunho, alvo: &Alvo) -> Fez {
    let novo = codificar(rascunho);
    let dela = || na_pasta(servicos, config);
    alvo.gravar(config, ARQUIVO, novo, dela, || {
        servicos.gravar_rascunho_nfe(config, rascunho).is_ok()
    })
}

/// O rascunho que a pasta tem. `None` = nao se le.
fn na_pasta(servicos: &Servicos, config: &Config) -> Option<Dela> {
    servicos.ler_rascunho_nfe(config).map(|r| dela(&r))
}

pub(super) fn dela(r: &Rascunho) -> Dela {
    Dela {
        bytes: codificar(r),
        identidade: r.dados.venda.clone(),
    }
}

/// Tira o rascunho do `alvo` da pasta.
fn tirar_da_pasta(servicos: &Servicos, config: &Config, alvo: &Alvo) -> Fez {
    alvo.tirar(
        config,
        ARQUIVO,
        || na_pasta(servicos, config),
        || servicos.apagar_rascunho_nfe(config).is_ok(),
    )
}

impl NovaNfe {
    // ---------------------------------------------------------------- itens

    fn novo_id(&mut self) -> u64 {
        self.proximo_id += 1;
        self.proximo_id
    }

    /// Cria a linha de tela de um item (os campos de texto com o que o item ja tem).
    fn nova_linha(
        &mut self,
        item: &ItemNfe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinhaItem {
        let id = self.novo_id();
        let mut entradas = BTreeMap::new();
        let mut subs = Vec::new();
        for campo in CampoItem::TODOS {
            let texto = campo.texto(item);
            let e = cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(campo.dica());
                if !texto.is_empty() {
                    s.set_value(texto, window, cx);
                }
                s
            });
            subs.push(cx.subscribe_in(
                &e,
                window,
                move |this, entrada, evento: &InputEvent, window, cx| match evento {
                    InputEvent::Change => {
                        let texto = entrada.read(cx).value().to_string();
                        this.ao_digitar_item(id, campo, &texto, window, cx);
                    }
                    InputEvent::Focus if campo.e_dinheiro() => {
                        entrar_no_dinheiro(entrada, window, cx);
                    }
                    InputEvent::Blur if campo.e_dinheiro() && !this.travado() => {
                        let texto = sair_do_dinheiro(entrada, window, cx);
                        let i = this.linhas.iter().position(|l| l.id == id);
                        if let Some(item) = i.and_then(|i| this.dados.itens.get_mut(i)) {
                            campo.definir(item, &texto);
                        }
                    }
                    _ => {}
                },
            ));
            entradas.insert(campo, e);
        }
        LinhaItem {
            id,
            entradas,
            detalhes: false,
            _subs: subs,
        }
    }

    /// Refaz as linhas da tela a partir dos itens dos dados.
    pub(super) fn reconstruir_linhas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.linhas.clear();
        let itens = self.dados.itens.clone();
        for item in &itens {
            let linha = self.nova_linha(item, window, cx);
            self.linhas.push(linha);
        }
    }

    /// Poe o texto no campo do produto `i` e devolve como ele fica. Trocado o codigo ou o NCM, a classificacao do IBS/CBS que
    /// veio com ele sai ([`crate::modelo::nfe_produtos::Cadastro::definir_na_nota`]).
    fn definir_no_item(
        &mut self,
        i: usize,
        campo: CampoItem,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let item = self.dados.itens.get_mut(i)?;
        let (normal, saiu) = self.cadastro.definir_na_nota(item, campo, texto);
        if saiu {
            let e = (self.linhas.get(i)).and_then(|l| l.entradas.get(&CampoItem::ClassTrib));
            if let Some(e) = e {
                e.update(cx, |e, cx| e.set_value("", window, cx));
            }
        }
        Some(normal)
    }

    fn ao_digitar_item(
        &mut self,
        id: u64,
        campo: CampoItem,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let Some(i) = self.linhas.iter().position(|l| l.id == id) else {
            return;
        };
        let Some(normal) = self.definir_no_item(i, campo, texto, window, cx) else {
            return;
        };
        if normal != texto {
            if let Some(e) = self.linhas[i].entradas.get(&campo).cloned() {
                reescrever(&e, &normal, window, cx);
            }
        }
        self.mudou(cx);
    }

    /// Acrescenta um produto: o do cadastro, ou um em branco (produto novo).
    pub(super) fn adicionar_item(
        &mut self,
        item: ItemNfe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let linha = self.nova_linha(&item, window, cx);
        self.dados.itens.push(item);
        self.linhas.push(linha);
        self.busca.update(cx, |e, cx| e.set_value("", window, cx));
        self.mudou(cx);
    }

    /// Acrescenta o produto do cadastro (quantidade 1).
    pub(super) fn adicionar_do_cadastro(
        &mut self,
        produto: &Produto,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut item = produto.para_item();
        // o regime e a origem do produto valem; o ICMS fixado so' vale se existe no regime de hoje
        if let Some(i) = item.icms {
            if i.codigo(self.ctx.crt).is_none() {
                item.icms = None;
            }
        }
        self.adicionar_item(item, window, cx);
    }

    /// Tira o produto da posicao `i`.
    pub(super) fn remover_item(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.travado() || i >= self.dados.itens.len() {
            return;
        }
        self.dados.itens.remove(i);
        self.linhas.remove(i);
        self.mudou(cx);
    }

    /// O dialogo de busca do `campo` (NCM ou classificacao) e o produto (id da linha) para quem ele foi aberto.
    fn busca_do_campo(
        &mut self,
        campo: CampoItem,
    ) -> Option<(Entity<BuscarCodigo>, &mut Option<u64>)> {
        match campo {
            CampoItem::Ncm => Some((self.buscar_ncm.clone(), &mut self.ncm_da_linha)),
            CampoItem::ClassTrib => Some((
                self.buscar_class_trib.clone(),
                &mut self.class_trib_da_linha,
            )),
            _ => None,
        }
    }

    /// Abre o dialogo de busca do `campo` para o produto da posicao `i`: o NCM ja buscando pela descricao do produto, a
    /// classificacao pelo codigo digitado (vazio, so' a busca).
    pub(super) fn abrir_busca(
        &mut self,
        campo: CampoItem,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.travado() {
            return;
        }
        let (Some(id), Some(item)) = (self.linhas.get(i).map(|l| l.id), self.dados.itens.get(i))
        else {
            return;
        };
        let ncm = item.ncm.clone();
        let termo = if campo == CampoItem::Ncm {
            item.descricao.clone()
        } else {
            campo.texto(item)
        };
        let hoje = self.ctx.hoje;
        let (tabela, pasta) = (self.servicos.tabela_ncm(), self.config.notas.pasta.clone());
        let Some((dialogo, da_linha)) = self.busca_do_campo(campo) else {
            return;
        };
        *da_linha = Some(id);
        dialogo.update(cx, |b, cx| {
            b.permitir_atualizar(tabela, pasta);
            b.sugerir_pelo_ncm(&ncm);
            b.abrir(&termo, hoje, window, cx);
        });
    }

    /// A pessoa clicou num codigo do dialogo do `campo`: vai para o produto que o abriu (se ainda esta na nota).
    pub(super) fn escolheu_codigo(
        &mut self,
        campo: CampoItem,
        codigo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.busca_do_campo(campo).and_then(|(_, l)| l.take()) else {
            return;
        };
        if self.travado() {
            return;
        }
        let Some(i) = self.linhas.iter().position(|l| l.id == id) else {
            return;
        };
        let Some(normal) = self.definir_no_item(i, campo, codigo, window, cx) else {
            return;
        };
        if let Some(e) = self.linhas[i].entradas.get(&campo).cloned() {
            e.update(cx, |e, cx| e.set_value(normal, window, cx));
        }
        self.mudou(cx);
    }

    /// Abre ou fecha os detalhes fiscais do produto.
    pub(super) fn alternar_detalhes(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(l) = self.linhas.get_mut(i) {
            l.detalhes = !l.detalhes;
            cx.notify();
        }
    }

    // ---------------------------------------------------------------- rascunho

    pub(super) fn agendar_rascunho(&mut self, cx: &mut Context<Self>) {
        self.versao += 1;
        let vazio = self.dados.vazio();
        self.por_apagar = vazio.then(|| self.alvo());
        self.rascunho = if vazio {
            EstadoDoRascunho::Nenhum
        } else {
            EstadoDoRascunho::Alterado
        };
        let versao = self.versao;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ESPERA_DO_RASCUNHO).await;
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.gravar_rascunho(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Grava (ou apaga, se o assistente voltou a ficar vazio) o rascunho, fora da tela.
    pub(super) fn gravar_rascunho(&mut self, cx: &mut Context<Self>) {
        if matches!(self.fase, Fase::Editando) {
            self.gravar_o_rascunho(cx);
        }
    }

    /// Como [`Self::gravar_rascunho`], em qualquer fase.
    pub(super) fn gravar_o_rascunho(&mut self, cx: &mut Context<Self>) {
        if !self.pronta {
            return;
        }
        let vazio = self.dados.vazio();
        // a identidade vai ao disco com o primeiro rascunho: duas janelas com o mesmo rascunho sao a mesma venda
        if !vazio {
            self.dados.identidade();
        } else if !self.dados.venda.is_empty() {
            self.saiu = std::mem::take(&mut self.dados.venda);
        }
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let rascunho = Rascunho {
            dados: self.dados.clone(),
            passo: self.passo,
            enviada: self.ja_enviada,
        };
        let versao = self.versao;
        let alvo = self.alvo();
        self.por_apagar = vazio.then(|| self.alvo());
        let gravado = Arc::clone(&self.rascunho_gravado);
        cx.spawn(async move |this, cx| {
            let fez = cx
                .background_spawn(async move {
                    // uma gravacao por vez, e so' se esta for a mais nova (a ordem das tarefas nao e' garantida)
                    na_vez(&gravado, versao, || {
                        if vazio {
                            return tirar_da_pasta(&servicos, &config, &alvo);
                        }
                        gravar_na_pasta(&servicos, &config, &rascunho, &alvo)
                    })
                })
                .await;
            let ok = matches!(fez, None | Some(Fez::Sim));
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.ocupada = fez == Some(Fez::Ocupada);
                    this.nao_saiu_da_pasta = vazio && !ok;
                    this.por_apagar = (vazio && !ok).then(|| this.alvo());
                    if !vazio {
                        this.so_se_faltar &= !ok;
                    } else if this.so_se_faltar {
                        // esvaziado a' mao: o de outra venda, que a pasta tem, continua la', e a tela o mostra
                        this.abrir_o_outro = true;
                    }
                    this.rascunho = match (vazio, ok) {
                        (true, _) => EstadoDoRascunho::Nenhum,
                        (false, true) => EstadoDoRascunho::Salvo,
                        (false, false) => EstadoDoRascunho::Falhou,
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Grava (ou apaga, se e' o que falta) AGORA o rascunho na pasta em vigor (ela vai mudar, ou a janela vai fechar), como a gravacao
    /// mais nova: nenhuma tarefa atrasada passa por cima. `false` = o que esta' digitado nao foi gravado em lugar nenhum, ou o
    /// rascunho de antes continua na pasta.
    pub(in crate::telas) fn guardar_o_rascunho_agora(&mut self) -> bool {
        self.versao += 1;
        let apaga = self.por_apagar.clone();
        if apaga.is_none() && self.dados.vazio() {
            return true;
        }
        // com a configuracao pela metade a pasta ainda e' a da empresa
        if !crate::servicos::tem_empresa(&self.config) {
            return apaga.is_some();
        }
        if apaga.is_none() {
            self.dados.identidade();
        }
        let rascunho = Rascunho {
            dados: self.dados.clone(),
            passo: self.passo,
            enviada: self.ja_enviada,
        };
        let (servicos, config) = (Arc::clone(&self.servicos), self.config.clone());
        let (alvo, sai) = (self.alvo(), apaga.clone());
        let fez = agora(
            &self.rascunho_gravado,
            self.versao,
            PRAZO,
            move || match sai {
                Some(de) => tirar_da_pasta(&servicos, &config, &de),
                None => gravar_na_pasta(&servicos, &config, &rascunho, &alvo),
            },
        );
        self.ocupada = fez == Fez::Ocupada;
        let fez = fez == Fez::Sim;
        if apaga.is_some() {
            self.por_apagar = apaga.filter(|_| !fez);
        } else if fez {
            self.so_se_faltar = false;
            self.rascunho = EstadoDoRascunho::Salvo;
        } else {
            self.rascunho = EstadoDoRascunho::Falhou;
        }
        fez
    }

    /// O rascunho da pasta ainda nao tem o que esta' na tela, ou ja' nao devia estar la'.
    pub(in crate::telas) fn rascunho_por_gravar(&self) -> bool {
        self.por_apagar.is_some()
            || (matches!(self.fase, Fase::Editando)
                && matches!(
                    self.rascunho,
                    EstadoDoRascunho::Alterado | EstadoDoRascunho::Falhou
                ))
    }

    /// O que a pasta tem e' outro rascunho (ou nao se sabe), e o da tela nao passou por cima dele.
    pub(in crate::telas) fn pasta_ocupada(&self) -> bool {
        self.ocupada
    }

    /// O que falta na pasta e' so' tirar o rascunho de antes: nada do que esta' na tela se perde.
    pub(in crate::telas) fn so_falta_apagar(&self) -> bool {
        self.por_apagar.is_some()
    }

    /// A nota esta feita: o rascunho nao serve mais. Ate' ele sair da pasta, fechar a janela tenta de novo.
    pub(super) fn apagar_rascunho(&mut self, cx: &mut Context<Self>) {
        self.vendida = self.alvo().minha;
        self.apagar_o_rascunho(self.alvo(), cx);
    }

    /// O rascunho da venda da tela; vazia, o da que acabou de sair dela.
    pub(super) fn alvo(&self) -> Alvo {
        let minha = if self.dados.venda.is_empty() {
            &self.saiu
        } else {
            &self.dados.venda
        };
        Alvo {
            minha: minha.clone(),
            vendida: !minha.is_empty() && *minha == self.vendida,
            so_se_faltar: self.so_se_faltar,
            ultimo: self.ultimo.clone(),
        }
    }

    /// Tira o rascunho de `de` da pasta, fora da tela.
    pub(super) fn apagar_o_rascunho(&mut self, de: Alvo, cx: &mut Context<Self>) {
        self.versao += 1;
        self.rascunho = EstadoDoRascunho::Nenhum;
        self.por_apagar = Some(de.clone());
        let alvo = de.clone();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let (versao, gravado) = (self.versao, Arc::clone(&self.rascunho_gravado));
        let tarefa = cx.background_executor().spawn(async move {
            na_vez(&gravado, versao, || {
                tirar_da_pasta(&servicos, &config, &alvo)
            })
        });
        cx.spawn(async move |this, cx| {
            let fez = matches!(tarefa.await, None | Some(Fez::Sim));
            this.update(cx, |this, cx| {
                if this.versao == versao {
                    this.por_apagar = (!fez).then_some(de);
                    this.nao_saiu_da_pasta = !fez;
                    cx.notify();
                }
            })
            // CALADO-OK: a janela fechou; quem a fechou ja' tentou de novo
            .ok();
        })
        .detach();
    }
}
