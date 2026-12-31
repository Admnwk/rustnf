// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A secao Stripe das Configuracoes na janela de teste: o modo e os campos gravam no arquivo, os dois segredos so' no
//! cofre (em memoria), a chave secreta e' recusada sem aparecer, e o "Testar" mostra o que o Stripe (de teste) disse.
//! Nenhum teste toca o cofre do sistema nem a rede.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{px, AppContext as _, Entity, Point, TestAppContext, WindowHandle};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::ErroApi;

use super::raiz::{Raiz, Secao, Tela};
use super::testes_nota::abrir_janela;
use super::testes_notas::esperar_ate;
use crate::modelo::certificado::Gravidade;
use crate::modelo::stripe_config::{EstadoSegredo, ModoPonte};
use crate::servicos::{Conexao, FuturoConexao, FuturoStripe, PingStripe, Preparo, Servicos};
use crate::testes_comuns::PastaTemporaria;

const CNPJ: &str = "11222333000181";
const WEBHOOK: &str = concat!("whsec_", "SegredoDaJanela0123456789");
const CHAVE: &str = concat!("rk_test_", "ChaveDaJanela0123456789");

/// O Stripe de teste: a resposta do "Testar" e a chave que chegou.
#[derive(Clone, Default)]
struct StripeDeTeste {
    resposta: Arc<Mutex<Option<ErroApi>>>,
    chaves: Arc<Mutex<Vec<String>>>,
}

impl PingStripe for StripeDeTeste {
    fn testar(&self, chave: Segredo, _versao: Option<String>) -> FuturoStripe {
        self.chaves.lock().unwrap().push(chave.expor().to_string());
        let r = *self.resposta.lock().unwrap();
        Box::pin(async move { r.map_or(Ok(()), Err) })
    }
}

struct SemConexao;

impl Conexao for SemConexao {
    fn testar(&self, _preparo: Preparo) -> FuturoConexao {
        Box::pin(async { (false, String::new()) })
    }
}

struct Cenario {
    _pasta: PastaTemporaria,
    arquivo: PathBuf,
    cofre: Arc<CofreEmMemoria>,
    stripe: StripeDeTeste,
    janela: WindowHandle<gpui_kit::base::Root>,
    raiz: Entity<Raiz>,
}

fn arquivo(pasta: &PastaTemporaria, producao: bool) -> PathBuf {
    let caminho = pasta.caminho().join("rustnf.toml");
    let mut c = Config::default();
    c.emitente.cnpj = CNPJ.into();
    c.emitente.nome = "OFICINA TESTE".into();
    c.notas.pasta = pasta.caminho().join("notas").to_string_lossy().into_owned();
    if producao {
        c.sefin.ambiente = "producao".into();
    }
    c.salvar(&caminho).unwrap();
    caminho
}

fn cenario(cx: &mut TestAppContext, cofre_desligado: bool, producao: bool) -> Cenario {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-stripe");
    let arquivo = arquivo(&pasta, producao);
    let cofre = Arc::new(CofreEmMemoria::novo());
    let cofre_dyn: Arc<dyn Cofre> = cofre.clone();
    let stripe = StripeDeTeste::default();
    let servicos = Arc::new(
        Servicos::com(
            Some(arquivo.clone()),
            Arc::new(|_| None),
            cofre_dyn,
            cofre_desligado,
            Arc::new(SemConexao),
            Arc::new(chrono::Utc::now),
        )
        .com_stripe(Arc::new(stripe.clone())),
    );
    let (janela, raiz) = abrir_janela(cx, servicos, 1120., 1500.);
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.ir_para(Tela::Configuracoes, cx);
            r.secao = Secao::Stripe;
        })
    });
    cx.run_until_parked();
    Cenario {
        _pasta: pasta,
        arquivo,
        cofre,
        stripe,
        janela,
        raiz,
    }
}

/// Rola a pagina das Configuracoes ate o elemento ficar a 200 px do topo (a secao Stripe e' mais alta que a janela).
fn trazer_para_a_vista(cx: &mut TestAppContext, c: &Cenario, id: &'static str) {
    let y = cx
        .update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().origin.y
        })
        .unwrap();
    cx.update(|cx| {
        c.raiz.update(cx, |r, _| {
            let atual = r.rolagem.offset();
            r.rolagem
                .set_offset(Point::new(atual.x, atual.y - y + px(200.)));
        })
    });
    cx.run_until_parked();
}

fn digitar(cx: &mut TestAppContext, c: &Cenario, id: &'static str, texto: &str) {
    trazer_para_a_vista(cx, c, id);
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.press("ctrl-a", cx);
        window.input(texto, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn clicar(cx: &mut TestAppContext, c: &Cenario, id: &'static str) {
    trazer_para_a_vista(cx, c, id);
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn estado(
    cx: &mut TestAppContext,
    c: &Cenario,
    q: rustnf_app::stripe::cofre::Qual,
) -> EstadoSegredo {
    cx.update(|cx| c.raiz.read(cx).segredos_stripe.de(q))
}

fn esperar_livre(cx: &mut TestAppContext, c: &Cenario) {
    let raiz = c.raiz.clone();
    esperar_ate(cx, "a secao Stripe livre", move |cx| {
        cx.update(|cx| !raiz.read(cx).ocupado.stripe)
    });
}

/// Ha na tela a faixa do estado comum e a de cada segredo?
fn faixas_do_estado(cx: &mut TestAppContext, c: &Cenario) -> (bool, bool) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        (
            window.try_find("stripe-estado-comum").is_some(),
            window.try_find("stripe-estado-webhook").is_some()
                && window.try_find("stripe-estado-chave").is_some(),
        )
    })
    .unwrap()
}

fn no_cofre(c: &Cenario, item: &str) -> Option<String> {
    c.cofre
        .ler(&format!("{item}:{CNPJ}"))
        .unwrap()
        .map(|s| s.expor().to_string())
}

fn texto_do_arquivo(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[gpui_kit::test]
fn o_modo_vai_ao_arquivo_e_os_segredos_so_ao_cofre(cx: &mut TestAppContext) {
    use rustnf_app::stripe::cofre::Qual;
    let c = cenario(cx, false, false);
    assert_eq!(estado(cx, &c, Qual::Webhook), EstadoSegredo::NaoGuardado);
    assert_eq!(estado(cx, &c, Qual::Chave), EstadoSegredo::NaoGuardado);
    // cada segredo diz o seu estado
    assert_eq!(faixas_do_estado(cx, &c), (false, true));
    // o modo e o servico padrao gravam pelo Salvar
    clicar(cx, &c, "stripe-modo-1");
    assert_eq!(
        cx.update(|cx| c.raiz.read(cx).form_stripe.dados.modo),
        ModoPonte::Aguardar
    );
    digitar(cx, &c, "stripe-servico-padrao", "consultoria");
    digitar(cx, &c, "stripe-campo-documento", "cpf_cnpj!");
    assert_eq!(
        cx.update(|cx| c.raiz.read(cx).form_stripe.dados.campo_documento.clone()),
        "cpfcnpj"
    );
    clicar(cx, &c, "salvar");
    let arquivo = c.arquivo.clone();
    esperar_ate(cx, "o arquivo gravado", move |_| {
        texto_do_arquivo(&arquivo).contains("aguardar")
    });
    let toml = texto_do_arquivo(&c.arquivo);
    let salvo = Config::de_texto(&toml).unwrap();
    assert_eq!(salvo.stripe.modo, "aguardar");
    assert_eq!(salvo.stripe.servico_padrao, "consultoria");
    // o padrao do campo do documento nao vai ao arquivo
    assert_eq!(salvo.stripe.campo_documento, "");
    // depois de salvar nada fica pendente
    let raiz = c.raiz.clone();
    esperar_ate(cx, "salvo sem alteracao pendente", move |cx| {
        cx.update(|cx| !raiz.read(cx).alterado())
    });
    // os dois segredos
    digitar(cx, &c, "stripe-webhook", WEBHOOK);
    clicar(cx, &c, "stripe-guardar-webhook");
    esperar_livre(cx, &c);
    digitar(cx, &c, "stripe-chave", CHAVE);
    clicar(cx, &c, "stripe-guardar-chave");
    esperar_livre(cx, &c);
    let raiz = c.raiz.clone();
    esperar_ate(cx, "os dois guardados", move |cx| {
        cx.update(|cx| {
            let r = raiz.read(cx);
            r.segredos_stripe.de(Qual::Webhook) == EstadoSegredo::Guardado
                && r.segredos_stripe.de(Qual::Chave) == EstadoSegredo::Guardado
        })
    });
    assert_eq!(no_cofre(&c, "stripe-webhook").as_deref(), Some(WEBHOOK));
    assert_eq!(no_cofre(&c, "stripe-chave").as_deref(), Some(CHAVE));
    let toml = texto_do_arquivo(&c.arquivo);
    assert!(!toml.contains(WEBHOOK) && !toml.contains(CHAVE), "{toml}");
    // os campos de senha ficam vazios
    let vazio = cx.update(|cx| {
        let r = c.raiz.read(cx);
        [Qual::Webhook, Qual::Chave]
            .iter()
            .all(|q| r.entradas_stripe.segredo(*q).read(cx).value().is_empty())
    });
    assert!(vazio);
    // apagar um nao apaga o outro
    clicar(cx, &c, "stripe-apagar-webhook");
    assert!(
        no_cofre(&c, "stripe-webhook").is_some(),
        "apagou sem perguntar"
    );
    clicar(cx, &c, "ok");
    esperar_livre(cx, &c);
    let raiz = c.raiz.clone();
    esperar_ate(cx, "o webhook apagado", move |cx| {
        cx.update(|cx| {
            raiz.read(cx).segredos_stripe.de(Qual::Webhook) == EstadoSegredo::NaoGuardado
        })
    });
    assert!(no_cofre(&c, "stripe-webhook").is_none());
    assert!(no_cofre(&c, "stripe-chave").is_some());
}

#[gpui_kit::test]
fn a_chave_secreta_e_recusada_sem_aparecer(cx: &mut TestAppContext) {
    let c = cenario(cx, false, false);
    let secreta = concat!("sk_live_", "ChaveSecretaDaJanela0123");
    digitar(cx, &c, "stripe-chave", secreta);
    clicar(cx, &c, "stripe-guardar-chave");
    esperar_livre(cx, &c);
    let (g, t) = cx.update(|cx| c.raiz.read(cx).resultado_stripe.clone().unwrap());
    assert_eq!(g, Gravidade::Erro);
    assert!(t.contains("RESTRITA") || t.contains("restrita"), "{t}");
    assert!(!t.contains("ChaveSecreta"), "{t}");
    assert!(no_cofre(&c, "stripe-chave").is_none());
    let vazio = cx.update(|cx| {
        c.raiz
            .read(cx)
            .entradas_stripe
            .segredo(rustnf_app::stripe::cofre::Qual::Chave)
            .read(cx)
            .value()
            .is_empty()
    });
    assert!(vazio, "o campo de senha se esvazia mesmo na recusa");
}

#[gpui_kit::test]
fn testar_mostra_o_que_o_stripe_disse(cx: &mut TestAppContext) {
    // a NFS-e em producao com a chave de teste: aceita, com o aviso
    let c = cenario(cx, false, true);
    c.cofre
        .guardar(
            &format!("stripe-chave:{CNPJ}"),
            &Segredo::novo(CHAVE.into()),
        )
        .unwrap();
    // o estado e' relido ao abrir a secao de novo
    cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            let e = r.servicos.efetiva(&r.salvo);
            r.atualizar_segredos_stripe(e, cx);
        })
    });
    cx.run_until_parked();
    clicar(cx, &c, "stripe-testar");
    esperar_livre(cx, &c);
    let (g, t) = cx.update(|cx| c.raiz.read(cx).resultado_stripe.clone().unwrap());
    assert_eq!(g, Gravidade::Aviso, "{t}");
    assert!(t.contains("modo de teste"), "{t}");
    assert_eq!(c.stripe.chaves.lock().unwrap().as_slice(), [CHAVE]);
    // a chave recusada
    *c.stripe.resposta.lock().unwrap() = Some(ErroApi::Recusada(401));
    clicar(cx, &c, "stripe-testar");
    esperar_livre(cx, &c);
    let (g, t) = cx.update(|cx| c.raiz.read(cx).resultado_stripe.clone().unwrap());
    assert_eq!(g, Gravidade::Erro);
    assert!(t.contains("recusou"), "{t}");
    // o Stripe fora
    *c.stripe.resposta.lock().unwrap() = Some(ErroApi::Indisponivel);
    clicar(cx, &c, "stripe-testar");
    esperar_livre(cx, &c);
    let (g, _) = cx.update(|cx| c.raiz.read(cx).resultado_stripe.clone().unwrap());
    assert_eq!(g, Gravidade::Erro);
}

#[gpui_kit::test]
fn sem_cofre_a_tela_explica_e_nao_guarda(cx: &mut TestAppContext) {
    use rustnf_app::stripe::cofre::Qual;
    let c = cenario(cx, true, false);
    assert_eq!(estado(cx, &c, Qual::Webhook), EstadoSegredo::SemCofre);
    // o cofre desligado vale para os dois: a frase aparece uma vez so'
    assert_eq!(faixas_do_estado(cx, &c), (true, false));
    clicar(cx, &c, "stripe-guardar-webhook");
    assert!(
        cx.update(|cx| c.raiz.read(cx).resultado_stripe.is_none()),
        "o botao esta desligado"
    );
    assert!(no_cofre(&c, "stripe-webhook").is_none());
}

#[gpui_kit::test]
fn com_o_emitente_mudado_sem_salvar_os_segredos_esperam(cx: &mut TestAppContext) {
    use crate::modelo::campo::Campo;
    use rustnf_app::stripe::cofre::Qual;
    let c = cenario(cx, false, false);
    // outro CNPJ no formulario, sem salvar
    cx.update(|cx| {
        c.raiz.update(cx, |r, _| {
            r.formulario.definir(Campo::Documento, "99888777000166");
        })
    });
    cx.run_until_parked();
    digitar(cx, &c, "stripe-webhook", WEBHOOK);
    clicar(cx, &c, "stripe-guardar-webhook");
    let (g, t) = cx.update(|cx| c.raiz.read(cx).resultado_stripe.clone().unwrap());
    assert_eq!(g, Gravidade::Erro);
    assert!(t.contains("salve as configurações"), "{t}");
    assert!(no_cofre(&c, "stripe-webhook").is_none());
    assert!(c
        .cofre
        .ler("stripe-webhook:99888777000166")
        .unwrap()
        .is_none());
    assert_eq!(estado(cx, &c, Qual::Webhook), EstadoSegredo::NaoGuardado);
}
