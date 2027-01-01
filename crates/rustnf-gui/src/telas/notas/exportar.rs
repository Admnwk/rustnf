// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As acoes da tela Notas que mexem com a pasta de notas no sistema de arquivos: "Exportar a lista" (copia os XML e
//! grava o CSV na pasta que a pessoa escolher) e "Abrir a pasta". Tudo o que grava roda fora da linha da tela.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, PathPromptOptions, Window};

use super::TelaNotas;
use crate::modelo::ambiente::Ambiente;
use crate::modelo::certificado::Gravidade;
use rustnf_app::notas::plural;

use crate::modelo::lista::contagem_de_notas;
use crate::servicos::{Destino, NotasExportadas};

impl TelaNotas {
    /// "Exportar a lista": pergunta a pasta de destino e grava nela o que esta na lista.
    pub(super) fn exportar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.exportando || self.lista.quantas() == 0 {
            return;
        }
        // a lista que a pessoa viu ao clicar (antes era lida depois do seletor de pasta, e a recarga da lista no meio
        // mudava o que saia)
        let registros = self.lista.registros_visiveis();
        let recebe = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Exportar para esta pasta".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(caminhos))) = recebe.await {
                if let Some(destino) = caminhos.into_iter().next() {
                    this.update(cx, |this, cx| this.exportar_estes(destino, registros, cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    /// Grava em `destino`, fora da linha da tela, o XML de cada nota da lista e a lista em CSV (`notas.csv`); depois
    /// abre a pasta. Nada sai da pasta de notas.
    fn exportar_estes(
        &mut self,
        destino: PathBuf,
        registros: Vec<rustnf_app::notas::Registro>,
        cx: &mut Context<Self>,
    ) {
        if self.exportando || registros.is_empty() {
            return;
        }
        self.exportando = true;
        self.exportacao = None;
        cx.notify();
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        let pasta = destino.clone();
        cx.spawn(async move |this, cx| {
            let quantas = registros.len();
            let em_producao = Ambiente::de_config(&config.sefin.ambiente) == Ambiente::Producao;
            let r = cx
                .background_spawn(async move { servicos.exportar_notas(&config, &registros, &pasta) })
                .await;
            this.update(cx, |this, cx| {
                this.exportando = false;
                let nome = destino
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                this.exportacao = Some(match r {
                    Ok(NotasExportadas {
                        feito,
                        de_teste: teste,
                        sem_ambiente,
                        lista,
                    }) if feito.sem_xml.is_empty() => {
                        if this.servicos.abridor().pedir(Destino::Abrir, &destino) {
                            cx.open_with_system(&destino);
                        }
                        (
                            if sem_ambiente > 0 {
                                Gravidade::Aviso
                            } else {
                                Gravidade::Ok
                            },
                            format!(
                                "{} para a pasta {nome}: os XML e a lista {lista}.{}{}",
                                exportadas(quantas - if em_producao { teste } else { 0 }),
                                as_de_teste(teste, em_producao),
                                as_sem_ambiente(sem_ambiente)
                            ),
                        )
                    }
                    Ok(NotasExportadas {
                        feito,
                        de_teste: teste,
                        sem_ambiente,
                        lista,
                    }) => {
                        let sem = feito.sem_xml.len();
                        (
                            Gravidade::Aviso,
                            format!(
                                "{} para a pasta {nome}, mas {} sem o XML na pasta de notas: {} na lista {lista}, sem o arquivo.{}{}",
                                exportadas(quantas - if em_producao { teste } else { 0 }),
                                contagem_de_notas(sem, sem),
                                plural(sem, "ela está", "elas estão"),
                                as_de_teste(teste, em_producao),
                                as_sem_ambiente(sem_ambiente),
                            ),
                        )
                    }
                    Err(e) => (Gravidade::Erro, e.texto()),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Abrir a pasta": pede ao sistema que abra a pasta de notas inteira no gerenciador de arquivos.
    pub(super) fn abrir_a_pasta(&mut self, cx: &mut Context<Self>) {
        let pasta = PathBuf::from(self.config.notas.pasta.trim());
        if pasta.as_os_str().is_empty() {
            return;
        }
        if self.servicos.abridor().pedir(Destino::Abrir, &pasta) {
            cx.open_with_system(&pasta);
        }
    }
}

/// O que dizer das notas de teste da lista: fora da exportacao em producao; em teste, o aviso de que elas nao valem.
fn as_de_teste(n: usize, em_producao: bool) -> String {
    match (n, em_producao) {
        (0, _) => String::new(),
        (n, true) => format!(
            " {} de teste, sem valor fiscal, {} de fora.",
            contagem_de_notas(n, n),
            plural(n, "ficou", "ficaram")
        ),
        (n, false) => format!(
            " Atenção: {} de teste, sem valor fiscal.",
            contagem_de_notas(n, n)
        ),
    }
}

/// O que dizer das notas que foram como de producao sem se saber se sao.
fn as_sem_ambiente(n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    format!(
        " Atenção: {} com um XML que não se lê ou não diz o ambiente, e {} ser de teste: confira antes de mandar ao contador.",
        contagem_de_notas(n, n),
        plural(n, "pode", "podem")
    )
}

/// `1 nota exportada`, `2 notas exportadas`.
fn exportadas(n: usize) -> String {
    format!(
        "{} {}",
        contagem_de_notas(n, n),
        plural(n, "exportada", "exportadas")
    )
}
