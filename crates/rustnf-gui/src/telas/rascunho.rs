// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que os rascunhos da Nova nota, da Nova NF-e e do Caixa tem em comum: uma gravacao por vez, so' a mais nova vale, e a tela nunca
//! espera a pasta (que pode ser da rede, e estar pendurada) sem prazo.

use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{h_flex, v_flex, Sizable as _, WindowExt as _};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, Window,
};
use rustnf_app::config::Config;

use super::pecas::faixa;
use crate::modelo::certificado::Gravidade;
use crate::servicos::ha_arquivo;

/// Quanto a tela espera a pasta ao fechar a janela ou trocar de empresa.
pub(super) const PRAZO: Duration = Duration::from_secs(3);

/// Quanto a venda espera o cupom ir a' pasta antes do envio: sem ele gravado nada se envia, e a pasta lenta nao pode parar o caixa.
pub(super) const PRAZO_DA_VENDA: Duration = Duration::from_secs(20);

/// A pasta ja' tem um rascunho que a pessoa nao viu: o da tela nao passa por cima dele sem ela mandar.
pub(super) const PASTA_OCUPADA: &str = "O rascunho NÃO está sendo guardado: a pasta de notas já tem outro, ou uma versão diferente deste, ou não responde. Escolha com qual ficar: o outro se perde.";

/// Emitir com a [`PASTA_OCUPADA`]: a venda que sai grava o rascunho dela, e o outro se perderia sem a pessoa escolher.
pub(super) const ESCOLHA_ANTES: &str = "A pasta de notas já tem outro rascunho, uma versão diferente deste ou um que não pôde ser lido, e emitir esta venda passaria por cima dele. Escolha com qual ficar e emita de novo. Nada foi enviado.";

/// O que aconteceu com o rascunho na pasta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fez {
    /// Gravou, ou tirou.
    Sim,
    /// A pasta tem o que a pessoa ainda nao viu, e nada se fez.
    Ocupada,
    /// A pasta nao deixou, ou nao respondeu a tempo.
    Nao,
}

impl Fez {
    fn se(deu: bool) -> Self {
        if deu {
            Self::Sim
        } else {
            Self::Nao
        }
    }
}

/// De quem e' o rascunho que a tela grava ou tira da pasta.
#[derive(Debug, Clone, Default)]
pub(super) struct Alvo {
    /// A identidade da venda (ou da nota) da tela.
    pub(super) minha: String,
    /// Ela ja' virou nota: o rascunho dela sai da pasta com qualquer conteudo.
    pub(super) vendida: bool,
    /// A pessoa ainda nao viu o que a pasta tem: o que nao for desta tela nao se toca.
    pub(super) so_se_faltar: bool,
    /// O que a pessoa ja' viu dele.
    pub(super) ultimo: Ultimo,
}

/// O que a pessoa ja' viu do rascunho, como vai ao disco. As copias sao o mesmo: quem grava o le na sua vez, depois de a gravacao
/// anterior terminar, e nao toma o rascunho da propria tela pelo de outra janela.
#[derive(Debug, Clone, Default)]
pub(super) struct Ultimo(Arc<Mutex<Vistos>>);

#[derive(Debug, Default)]
struct Vistos {
    /// O que a tela gravou, ou leu, por ultimo.
    gravado: Option<Vec<u8>>,
    /// O que estava na tela quando a pessoa a limpou.
    descartado: Option<Vec<u8>>,
}

impl Ultimo {
    pub(super) fn guardou(&self, bytes: Vec<u8>) {
        self.vistos().gravado = Some(bytes);
    }

    /// A pessoa mandou embora o que esta' na tela: na pasta, o mesmo conteudo vai junto.
    pub(super) fn descartou(&self, bytes: Vec<u8>) {
        self.vistos().descartado = Some(bytes);
    }

    fn e(&self, bytes: &[u8]) -> bool {
        let vistos = self.vistos();
        vistos.gravado.as_deref() == Some(bytes) || vistos.descartado.as_deref() == Some(bytes)
    }

    fn vistos(&self) -> MutexGuard<'_, Vistos> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// O rascunho que a pasta tem.
pub(super) struct Dela {
    /// De que venda (ou nota) ele e'.
    pub(super) identidade: String,
    /// Como ele vai ao disco.
    pub(super) bytes: Vec<u8>,
}

/// O que ha' em `arquivo`, visto da venda da tela.
enum NaPasta {
    /// Nada, ou a pessoa ja' sabe o que ha'.
    Livre,
    /// O que esta tela gravou, leu ou descartou por ultimo. `desta` = ainda e' o da venda dela.
    Visto { desta: bool },
    /// O desta venda, com outro conteudo.
    Desta(Vec<u8>),
    /// O de outra venda.
    DeOutra,
    /// Ha' alguma coisa, e nao se le agora.
    NaoSeLe,
}

impl Alvo {
    fn na_pasta(
        &self,
        config: &Config,
        arquivo: &str,
        dela: impl FnOnce() -> Option<Dela>,
    ) -> NaPasta {
        if !self.so_se_faltar || !ha_arquivo(config, arquivo) {
            return NaPasta::Livre;
        }
        let Some(d) = dela() else {
            return NaPasta::NaoSeLe;
        };
        let desta = !d.identidade.is_empty() && d.identidade == self.minha;
        if self.ultimo.e(&d.bytes) {
            NaPasta::Visto { desta }
        } else if desta {
            NaPasta::Desta(d.bytes)
        } else {
            NaPasta::DeOutra
        }
    }

    /// Grava `novo`, se nao for por cima do que a pessoa nao viu. `dela` = o que a pasta tem (`None` = nao se le).
    pub(super) fn gravar(
        &self,
        config: &Config,
        arquivo: &str,
        novo: Vec<u8>,
        dela: impl FnOnce() -> Option<Dela>,
        grava: impl FnOnce() -> bool,
    ) -> Fez {
        let pode = match self.na_pasta(config, arquivo, dela) {
            // a pasta que so' mudou de lugar traz o que esta tela gravou um instante antes; outro conteudo e' de outra janela
            NaPasta::Livre | NaPasta::Visto { .. } => true,
            NaPasta::Desta(la) => la == novo,
            NaPasta::DeOutra | NaPasta::NaoSeLe => false,
        };
        if !pode {
            return Fez::Ocupada;
        }
        let fez = Fez::se(grava());
        if fez == Fez::Sim {
            self.ultimo.guardou(novo);
        }
        fez
    }

    /// Tira da pasta o rascunho desta venda. A que virou nota sai com qualquer conteudo; a descartada, so' como a pessoa a viu. O que
    /// e' de outra fica. `Nao` = ele pode continuar la'.
    pub(super) fn tirar(
        &self,
        config: &Config,
        arquivo: &str,
        dela: impl FnOnce() -> Option<Dela>,
        apaga: impl FnOnce() -> bool,
    ) -> Fez {
        match self.na_pasta(config, arquivo, dela) {
            NaPasta::Livre | NaPasta::Visto { desta: true } => Fez::se(apaga()),
            NaPasta::Desta(_) if self.vendida => Fez::se(apaga()),
            NaPasta::Desta(_) | NaPasta::Visto { desta: false } | NaPasta::DeOutra => Fez::Sim,
            // sem identidade, esta tela nunca gravou nada: o que esta' la' nao e' dela
            NaPasta::NaoSeLe => Fez::se(self.minha.is_empty()),
        }
    }

    /// O rascunho lido da pasta entra na tela vazia? O da venda que acabou de sair dela pode ainda estar la', e nao volta; a versao dele
    /// que a pessoa nao viu, sim.
    pub(super) fn volta(&self, lido: &Dela) -> bool {
        lido.identidade.is_empty()
            || lido.identidade != self.minha
            || !(self.vendida || self.ultimo.e(&lido.bytes))
    }
}

/// O aviso de [`PASTA_OCUPADA`], com as duas saidas. `prefixo` distingue os ids de cada tela.
pub(super) fn aviso_da_pasta_ocupada<T: 'static>(
    prefixo: &str,
    ficar: fn(&mut T, &mut Context<T>),
    abrir: fn(&mut T, &mut Window, &mut Context<T>),
    cx: &mut Context<T>,
) -> AnyElement {
    let id = |fim: &str| SharedString::from(format!("{prefixo}-rascunho-{fim}"));
    v_flex()
        .id(id("ocupado"))
        .test_support()
        .gap_2()
        .child(faixa(Gravidade::Aviso, PASTA_OCUPADA, cx))
        .child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new(id("ficar"))
                        .label("Ficar com o da tela")
                        .primary()
                        .small()
                        .on_click(cx.listener(move |t, _, _, cx| ficar(t, cx))),
                )
                .child(
                    Button::new(id("abrir"))
                        .label("Abrir o da pasta")
                        .outline()
                        .small()
                        .on_click(cx.listener(move |t, _, window, cx| abrir(t, window, cx))),
                ),
        )
        .into_any_element()
}

/// "Abrir o da pasta" sem conseguir ler: o que esta' na tela fica.
pub(super) fn avisar_que_nao_abriu(window: &mut Window, cx: &mut App) {
    window.push_notification(
        Notification::warning("Não foi possível ler o rascunho que está na pasta de notas. O que está na tela continua como estava.")
            .title("O rascunho da pasta não abriu"),
        cx,
    );
}

/// "Abrir o da pasta" com a tela mudada enquanto ele era lido: o que esta' na tela fica.
pub(super) fn avisar_que_a_tela_mudou(window: &mut Window, cx: &mut App) {
    window.push_notification(
        Notification::warning("O que está na tela mudou enquanto o rascunho da pasta de notas era lido, e ficou como está. Para trocar pelo da pasta, clique de novo em \"Abrir o da pasta\".")
            .title("O rascunho da pasta não abriu"),
        cx,
    );
}

/// Faz `f` (gravar ou apagar o rascunho) se `versao` ainda for a mais nova. `None` = ja' houve uma mais nova, e nada se fez.
pub(super) fn na_vez(gravado: &Mutex<u64>, versao: u64, f: impl FnOnce() -> Fez) -> Option<Fez> {
    let mut ultima = gravado.lock().unwrap_or_else(PoisonError::into_inner);
    if versao < *ultima {
        return None;
    }
    *ultima = versao;
    Some(f())
}

/// Como [`na_vez`], esperando o resultado por ate' `prazo`. `Nao` = nao fez, ou nao se sabe: a pasta nao respondeu a tempo. A
/// gravacao que passou do prazo segue sozinha, e a mais nova que vier depois ganha dela.
pub(super) fn agora(
    gravado: &Arc<Mutex<u64>>,
    versao: u64,
    prazo: Duration,
    f: impl FnOnce() -> Fez + Send + 'static,
) -> Fez {
    let gravado = Arc::clone(gravado);
    let (diz, ouve) = mpsc::channel();
    let tarefa = std::thread::Builder::new()
        .name("rascunho".into())
        .spawn(move || {
            // CALADO-OK: quem esperava desistiu no prazo e ja' avisou a pessoa
            let _ = diz.send(na_vez(&gravado, versao, f).unwrap_or(Fez::Nao));
        });
    if tarefa.is_err() {
        return Fez::Nao;
    }
    // CALADO-OK: sem resposta no prazo conta como nao gravado, e a tela avisa que o rascunho NAO esta' guardado
    ouve.recv_timeout(prazo).unwrap_or(Fez::Nao)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Instant;

    #[test]
    fn so_a_mais_nova_vale() {
        let gravado = Arc::new(Mutex::new(5));
        assert_eq!(na_vez(&gravado, 4, || panic!("passou a atrasada")), None);
        assert_eq!(na_vez(&gravado, 5, || Fez::Sim), Some(Fez::Sim));
        assert_eq!(agora(&gravado, 6, PRAZO, || Fez::Sim), Fez::Sim);
        assert_eq!(agora(&gravado, 7, PRAZO, || Fez::Nao), Fez::Nao);
        assert_eq!(
            agora(&gravado, 6, PRAZO, || Fez::Sim),
            Fez::Nao,
            "a atrasada"
        );
        assert_eq!(*gravado.lock().unwrap(), 7);
    }

    /// A pasta pendurada: a tela volta no prazo, e a gravacao atrasada nao passa por cima da que veio depois.
    #[test]
    fn a_pasta_pendurada_nao_prende_a_tela() {
        let gravado = Arc::new(Mutex::new(0));
        let presa = gravado.lock().unwrap();
        let antes = Instant::now();
        let fez = Arc::new(Mutex::new(Vec::new()));
        for versao in [1, 2] {
            let fez = Arc::clone(&fez);
            let curto = Duration::from_millis(50);
            let gravou = agora(&gravado, versao, curto, move || {
                fez.lock().unwrap().push(versao);
                Fez::Sim
            });
            assert_eq!(gravou, Fez::Nao);
        }
        assert!(antes.elapsed() < Duration::from_secs(10));
        drop(presa);
        while fez.lock().unwrap().last() != Some(&2) {
            assert!(antes.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(fez.lock().unwrap().last(), Some(&2));
    }
}
