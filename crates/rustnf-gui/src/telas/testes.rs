// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela, no ambiente de teste do GPUI: abrem a janela de verdade (sem renderizador de imagem), clicam e
//! digitam pelos elementos, e conferem o estado e o arquivo gravado numa pasta temporaria. Nenhum toca o cofre do
//! sistema, a pasta de configuracao do usuario nem a rede.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, Point, TestAppContext, WindowHandle};
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Transporte};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;

use super::testes_nota::abrir_janela;
use super::{Raiz, Tela};
use crate::servicos::{Conexao, FuturoConexao, Preparo, Servicos};
use crate::testes_comuns::PastaTemporaria;

const SENHA: &str = "senha-do-teste-123";
const CNPJ: &str = "11222333000181";

fn servicos(
    arquivo: &Path,
    cofre: Arc<CofreEmMemoria>,
    conexao: Arc<dyn Conexao>,
) -> Arc<Servicos> {
    let cofre: Arc<dyn Cofre> = cofre;
    Arc::new(Servicos::com(
        Some(arquivo.to_path_buf()),
        Arc::new(|_| None),
        cofre,
        false,
        conexao,
        Arc::new(chrono::Utc::now),
    ))
}

fn abrir(
    cx: &mut TestAppContext,
    servicos: Arc<Servicos>,
) -> (WindowHandle<gpui_kit::base::Root>, Entity<Raiz>) {
    // alto o bastante para o formulario inteiro aparecer sem rolar
    abrir_janela(cx, servicos, 1120., 1500.)
}

type Resposta = Result<(u16, Vec<u8>), FalhaRede>;

/// Transporte de teste: uma resposta fixa, e a lista do que foi pedido.
#[derive(Clone)]
struct Gravador {
    resposta: Arc<Mutex<Resposta>>,
    pedidos: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl Transporte for Gravador {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        _corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        self.pedidos.lock().unwrap().push(format!("{metodo} {url}"));
        // um pouco de demora de rede, para provar que a tela nao trava esperando
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.resposta.lock().unwrap().clone()
    }
}

struct ConexaoDeTeste(Gravador);

impl Conexao for ConexaoDeTeste {
    fn testar(&self, preparo: Preparo) -> FuturoConexao {
        let transporte = self.0.clone();
        Box::pin(async move {
            let ambiente = preparo.ambiente;
            ClienteNfse::com_transporte(preparo.into_certificado(), ambiente, None, transporte)
                .unwrap()
                .testar()
                .await
        })
    }
}

fn conexao_que_responde(codigo: u16, corpo: &str) -> (Arc<ConexaoDeTeste>, Gravador) {
    let gravador = Gravador {
        resposta: Arc::new(Mutex::new(Ok((codigo, corpo.as_bytes().to_vec())))),
        pedidos: Arc::default(),
    };
    (Arc::new(ConexaoDeTeste(gravador.clone())), gravador)
}

fn sem_rede() -> Arc<dyn Conexao> {
    Arc::new(ConexaoDeTeste(Gravador {
        resposta: Arc::new(Mutex::new(Err(FalhaRede::Rede("teste sem rede".into())))),
        pedidos: Arc::default(),
    }))
}

fn arquivo_completo(pasta: &PastaTemporaria, pfx: &Path) -> PathBuf {
    let caminho = pasta.caminho().join("rustnf.toml");
    let mut c = Config::default();
    c.emitente.cnpj = CNPJ.into();
    c.emitente.nome = "OFICINA TESTE".into();
    c.emitente.inscricao_municipal = "123456".into();
    c.emitente.municipio = "3550308".into();
    c.sefin.pfx = pfx.to_string_lossy().into_owned();
    c.notas.pasta = pasta.caminho().join("notas").to_string_lossy().into_owned();
    c.servidor.porta = 9090;
    c.salvar(&caminho).unwrap();
    caminho
}

/// Clica no campo, (opcionalmente apaga o que ha) e digita; os eventos de digitacao correm depois do quadro, entao
/// espera-os antes de seguir.
fn digitar(
    cx: &mut TestAppContext,
    janela: WindowHandle<gpui_kit::base::Root>,
    id: &'static str,
    texto: &str,
    apagar: bool,
) {
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        if apagar {
            window.press("ctrl-a", cx);
        }
        window.input(texto, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn clicar(cx: &mut TestAppContext, janela: WindowHandle<gpui_kit::base::Root>, id: &'static str) {
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Quem nao sabe o codigo do IBGE acha o municipio pelo nome, e o codigo vai para o campo.
#[gpui_kit::test]
fn o_municipio_se_acha_pelo_nome(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-municipio");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            cx.notify();
        });
    });
    clicar(cx, janela, "procurar-municipio");
    digitar(cx, janela, "buscar-municipio-busca", "uberaba mg", true);
    cx.run_until_parked();
    clicar(cx, janela, "buscar-municipio-0");
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.formulario.dados.municipio, "3170107");
        assert_eq!(r.entradas.municipio.read(cx).value(), "3170107");
    });
}

/// Fechar a janela com a configuracao alterada pergunta antes; sem alteracao, fecha.
#[gpui_kit::test]
fn fechar_com_a_configuracao_alterada_pergunta_antes(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-fechar");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    let pode = |cx: &mut TestAppContext| {
        cx.update_window(janela.into(), |_, window, cx| {
            raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
        })
        .unwrap()
    };
    assert!(pode(cx));
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            cx.notify();
        });
    });
    digitar(cx, janela, "nome", "OFICINA NOVA LTDA", true);
    assert!(!pode(cx));
    cx.run_until_parked();
    clicar(cx, janela, "ok");
    cx.run_until_parked();
    assert!(
        cx.update(|cx| cx.windows().is_empty()),
        "confirmado, a janela fecha"
    );
    assert_ne!(
        Config::ler(&arquivo).unwrap().emitente.nome,
        "OFICINA NOVA LTDA"
    );
}

#[gpui_kit::test]
fn configuracoes_digita_salva_e_o_arquivo_fica_igual_ao_da_linha_de_comando(
    cx: &mut TestAppContext,
) {
    let pasta = PastaTemporaria::nova("janela-salvar");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            cx.notify();
        });
    });
    digitar(cx, janela, "nome", "OFICINA NOVA LTDA", true);
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("nome").value(), Some("OFICINA NOVA LTDA"));
    })
    .unwrap();
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(r.formulario.alterado());
        assert_eq!(r.formulario.motivo_sem_salvar(), None);
    });
    // Ctrl+S salva (o foco esta no campo, dentro da janela)
    cx.update_window(janela.into(), |_, window, cx| {
        window.press("ctrl-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let lido = Config::ler(&arquivo).unwrap();
    assert_eq!(lido.emitente.nome, "OFICINA NOVA LTDA");
    // o que a tela nao edita ([servidor]) sobreviveu ao Salvar
    assert_eq!(lido.servidor.porta, 9090);
    cx.update(|cx| assert!(!raiz.read(cx).formulario.alterado()));

    // e o botao Salvar faz o mesmo
    digitar(cx, janela, "serie", "7", true);
    cx.update(|cx| assert!(raiz.read(cx).formulario.alterado()));
    clicar(cx, janela, "salvar");
    let lido = Config::ler(&arquivo).unwrap();
    assert_eq!(lido.emitente.serie, "7");
    assert_eq!(lido.servidor.porta, 9090);
    cx.update(|cx| assert!(!raiz.read(cx).formulario.alterado()));

    // Ctrl+Shift+D descarta o que foi digitado e nao salvo: o campo volta ao valor do arquivo
    digitar(cx, janela, "nome", "NOME QUE NAO FICA", true);
    cx.update(|cx| assert!(raiz.read(cx).formulario.alterado()));
    cx.update_window(janela.into(), |_, window, cx| {
        window.press("ctrl-shift-d", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!raiz.read(cx).formulario.alterado()));
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("nome").value(), Some("OFICINA NOVA LTDA"));
    })
    .unwrap();
    assert_eq!(
        Config::ler(&arquivo).unwrap().emitente.nome,
        "OFICINA NOVA LTDA"
    );
    // fora das Configuracoes o atalho nao faz nada
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Inicio;
            cx.notify();
        });
    });
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("ctrl-shift-d", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(raiz.read(cx).tela, Tela::Inicio));
}

#[gpui_kit::test]
fn primeiro_uso_percorre_os_tres_passos_guarda_a_senha_e_grava_o_arquivo(cx: &mut TestAppContext) {
    use crate::modelo::campo::Campo;
    use crate::modelo::passos::Passo;
    let pasta = PastaTemporaria::nova("janela-primeiro-uso");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = pasta.caminho().join("novo").join("rustnf.toml");
    let notas = pasta.caminho().join("minhas-notas");
    let cofre = Arc::new(CofreEmMemoria::novo());
    let (janela, raiz) = abrir(cx, servicos(&arquivo, cofre.clone(), sem_rede()));
    cx.run_until_parked();
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(r.pergunta_o_primeiro_uso());
        assert!(r.info.as_ref().unwrap().novo);
    });

    // passo 1: com tudo vazio, Continuar mostra o que falta embaixo de cada campo e nao sai do passo
    clicar(cx, janela, "continuar");
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.passo, Passo::Emitente);
        assert!(
            r.tentou_continuar,
            "o clique em Continuar nao chegou ao botao"
        );
        let e = r.erros_visiveis();
        assert_eq!(
            e.do_campo(Campo::Documento),
            Some("Informe o CNPJ ou o CPF.")
        );
        assert_eq!(
            e.do_campo(Campo::Nome),
            Some("Informe o nome ou a razão social.")
        );
    });

    digitar(cx, janela, "documento", CNPJ, false);
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        // a mascara aparece sozinha
        assert_eq!(window.find("documento").value(), Some("11.222.333/0001-81"));
    })
    .unwrap();
    digitar(cx, janela, "nome", "OFICINA TESTE", false);
    digitar(cx, janela, "inscricao", "123456", false);
    digitar(cx, janela, "municipio", "3550308", false);
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.formulario.dados.documento, "11.222.333/0001-81");
        assert_eq!(
            r.formulario.rotulo_do_municipio().texto().as_deref(),
            Some("São Paulo - SP")
        );
    });
    // ninguem escolheu o Simples: a tela pede, em vez de seguir com um regime que a pessoa nao disse
    clicar(cx, janela, "continuar");
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.passo, Passo::Emitente);
        assert!(r.erros_visiveis().do_campo(Campo::OpSimples).is_some());
    });
    clicar(cx, janela, "simples-2");
    clicar(cx, janela, "continuar");
    cx.update(|cx| assert_eq!(raiz.read(cx).passo, Passo::Certificado));

    // passo 2: arquivo e senha digitados; a senha vai para o cofre so' depois de abrir o certificado
    digitar(cx, janela, "pfx", &pfx.to_string_lossy(), false);
    digitar(cx, janela, "senha", "senha-errada", false);
    clicar(cx, janela, "continuar");
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.passo, Passo::Certificado, "senha errada nao avanca");
        assert_eq!(
            r.erros_visiveis().do_campo(Campo::Senha),
            Some("Senha do certificado incorreta.")
        );
    });
    assert!(
        cofre.ler(CNPJ).unwrap().is_none(),
        "senha errada nao pode ir para o cofre"
    );
    digitar(cx, janela, "senha", SENHA, true);
    clicar(cx, janela, "continuar");
    cx.update(|cx| assert_eq!(raiz.read(cx).passo, Passo::Notas));
    assert_eq!(cofre.ler(CNPJ).unwrap().unwrap().expor(), SENHA);

    // passo 3: pasta das notas e Concluir
    digitar(
        cx,
        janela,
        "pasta-das-notas",
        &notas.to_string_lossy(),
        false,
    );
    clicar(cx, janela, "continuar");
    let lido = Config::ler(&arquivo).unwrap();
    assert_eq!(lido.emitente.cnpj, CNPJ);
    assert_eq!(lido.emitente.nome, "OFICINA TESTE");
    assert_eq!(lido.emitente.municipio, "3550308");
    assert_eq!(lido.emitente.op_simples, 2);
    assert_eq!(lido.sefin.pfx, pfx.to_string_lossy());
    assert_eq!(lido.notas.pasta, notas.to_string_lossy());
    assert!(notas.is_dir(), "a pasta das notas e' criada");
    // a senha nao esta em arquivo nenhum
    assert!(!std::fs::read_to_string(&arquivo).unwrap().contains(SENHA));
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(
            !r.pergunta_o_primeiro_uso(),
            "configuracao completa: o Inicio mostra o resumo"
        );
        assert!(matches!(
            r.cert,
            crate::modelo::certificado::EstadoCertificado::Valido { .. }
        ));
    });
}

#[gpui_kit::test]
fn testar_conexao_nao_trava_a_tela_e_mostra_o_resultado(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-conexao");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (conexao, gravador) = conexao_que_responde(
        404,
        r#"{"tipoAmbiente":2,"versaoAplicativo":"SefinNacional_1.8.0","erro":{"codigo":"E2401","descricao":"Chave de acesso nao encontrada."}}"#,
    );
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre
        .guardar(CNPJ, &rustnf_app::segredo::Segredo::novo(SENHA.into()))
        .unwrap();
    let (janela, raiz) = abrir(cx, servicos(&arquivo, cofre, conexao));
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            r.secao = super::Secao::Sefin;
            cx.notify();
        });
    });
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("testar-conexao", cx);
    })
    .unwrap();
    // a chamada de rede leva ~150 ms no runtime proprio; a tela continua respondendo e mostra que esta trabalhando
    cx.update(|cx| {
        assert!(raiz.read(cx).ocupado.conexao);
        assert!(raiz.read(cx).resultado_conexao.is_none());
    });
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("resultado-da-conexao").is_none());
    })
    .unwrap();
    cx.executor().allow_parking();
    let t0 = std::time::Instant::now();
    loop {
        let pronto = cx.update(|cx| raiz.read(cx).resultado_conexao.is_some());
        if pronto {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "a conexao nunca respondeu"
        );
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(!r.ocupado.conexao);
        let (ok, texto) = r.resultado_conexao.clone().unwrap();
        assert!(ok, "{texto}");
        assert!(texto.contains("Conexao com o SEFIN ok"), "{texto}");
    });
    assert_eq!(gravador.pedidos.lock().unwrap().len(), 1);
}

#[gpui_kit::test]
fn tab_percorre_os_campos_na_ordem_visual_e_enter_confirma_o_primeiro_uso(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-tab");
    let arquivo = pasta.caminho().join("rustnf.toml");
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("documento", cx);
        assert_eq!(window.find("documento").focused(), Some(true));
        // ordem visual do passo 1: documento, inscricao, nome, municipio
        for esperado in ["inscricao", "nome", "municipio"] {
            window.press("tab", cx);
            assert_eq!(
                window.find(esperado).focused(),
                Some(true),
                "o Tab devia ir para {esperado}"
            );
        }
        // Enter num campo do primeiro uso confirma o passo (aqui falta tudo: mostra o que falta)
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(r.tentou_continuar, "o Enter nao confirmou o passo");
        assert!(r
            .erros_visiveis()
            .do_campo(crate::modelo::campo::Campo::Documento)
            .is_some());
    });
}

#[gpui_kit::test]
fn quem_ja_emitia_continua_a_numeracao_pela_tela(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-numero-inicial");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let notas_dir = pasta.caminho().join("notas");
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            r.secao = super::Secao::Notas;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(raiz.read(cx).proximo_dps, Some(1)));

    // texto que nao e' numero: aviso no campo, sem perguntar nada
    digitar(cx, janela, "proximo-numero-dps", "15a", true);
    clicar(cx, janela, "continuar-deste-numero");
    cx.update(|cx| {
        assert!(raiz
            .read(cx)
            .erros_externos
            .contains_key(&crate::modelo::campo::Campo::ProximoDps));
    });

    // a ultima DPS do outro sistema foi a 1500: pergunta e, confirmado, a serie continua na 1501
    digitar(cx, janela, "proximo-numero-dps", "1501", true);
    clicar(cx, janela, "continuar-deste-numero");
    assert_eq!(
        rustnf_app::notas::Notas::abrir(&notas_dir)
            .unwrap()
            .proximo_numero("1")
            .unwrap(),
        1,
        "so' a confirmacao muda a numeracao"
    );

    clicar(cx, janela, "ok");
    cx.run_until_parked();

    assert_eq!(
        rustnf_app::notas::Notas::abrir(&notas_dir)
            .unwrap()
            .proximo_numero("1")
            .unwrap(),
        1501
    );
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert_eq!(r.proximo_dps, Some(1501));
        assert!(!r
            .erros_externos
            .contains_key(&crate::modelo::campo::Campo::ProximoDps));
        // a Nova nota ja' mostra o numero novo
        assert_eq!(r.nova.read(cx).numero_provisorio, 1501);
    });

    // voltar atras: recusado com a frase do numero que vale, e nada muda
    digitar(cx, janela, "proximo-numero-dps", "100", true);
    clicar(cx, janela, "continuar-deste-numero");
    clicar(cx, janela, "ok");
    cx.run_until_parked();
    cx.update(|cx| {
        let r = raiz.read(cx);
        let erro = r
            .erros_externos
            .get(&crate::modelo::campo::Campo::ProximoDps)
            .cloned()
            .unwrap_or_default();
        assert!(
            erro.contains("já foi usado") && erro.contains("1501"),
            "{erro}"
        );
        assert_eq!(r.proximo_dps, Some(1501));
    });
}

/// Como [`abrir`], numa janela baixa: o formulario nao cabe e a tela precisa rolar.
fn abrir_baixa(
    cx: &mut TestAppContext,
    servicos: Arc<Servicos>,
) -> (WindowHandle<gpui_kit::base::Root>, Entity<Raiz>) {
    abrir_janela(cx, servicos, 1120., 480.)
}

fn deslocamento(cx: &mut TestAppContext, raiz: &Entity<Raiz>) -> f32 {
    cx.update(|cx| {
        let r = raiz.read(cx);
        f32::from(r.rolagem_da_tela(cx).unwrap().offset().y)
    })
}

fn apertar(cx: &mut TestAppContext, janela: WindowHandle<gpui_kit::base::Root>, tecla: &str) {
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press(tecla, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
}

#[gpui_kit::test]
fn o_teclado_rola_a_tela_e_o_tab_leva_a_tela_ate_o_campo(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-rolagem");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (janela, raiz) = abrir_baixa(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            cx.notify();
        });
    });
    cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    assert_eq!(deslocamento(cx, &raiz), 0.0);

    // com o foco num campo, PageDown rola a tela (o campo de uma linha nao usa a tecla)
    clicar(cx, janela, "documento");
    apertar(cx, janela, "pagedown");
    let depois_da_pagina = deslocamento(cx, &raiz);
    assert!(depois_da_pagina < -100.0, "PageDown: {depois_da_pagina}");
    // PageUp volta
    apertar(cx, janela, "pageup");
    assert_eq!(deslocamento(cx, &raiz), 0.0, "PageUp");
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.rolagem.set_offset(Point::default());
            cx.notify();
        });
    });

    // Tab de campo em campo: o campo que ganha o foco aparece; a tela desce sozinha
    clicar(cx, janela, "documento");
    // documento -> inscricao -> nome -> municipio -> procurar -> serie, que fica abaixo da dobra nesta janela
    for _ in 0..5 {
        apertar(cx, janela, "tab");
    }
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("serie").focused(),
            Some(true),
            "o Tab devia chegar na serie"
        );
    })
    .unwrap();
    let depois_do_tab = deslocamento(cx, &raiz);
    assert!(depois_do_tab < -50.0, "Tab: {depois_do_tab}");
    // a tela vai ao fim; Shift+Tab ate o documento (primeiro campo, agora acima da area) traz a tela de volta
    apertar(cx, janela, "pagedown");
    apertar(cx, janela, "pagedown");
    let longe = deslocamento(cx, &raiz);
    assert!(longe < depois_do_tab, "PageDown: {longe}");
    for _ in 0..5 {
        apertar(cx, janela, "shift-tab");
    }
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("documento").focused(), Some(true));
    })
    .unwrap();
    let de_volta = deslocamento(cx, &raiz);
    assert!(de_volta > longe, "Shift+Tab: {de_volta} x {longe}");
}

#[gpui_kit::test]
fn o_selo_da_janela_diz_que_o_endereco_nao_e_oficial(cx: &mut TestAppContext) {
    use crate::modelo::nfe_lista::EscolhaDeNotas;
    let pasta = PastaTemporaria::nova("janela-nao-oficial");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let cofre = || Arc::new(CofreEmMemoria::novo());
    let (_, raiz) = abrir(cx, servicos(&arquivo, cofre(), sem_rede()));
    assert!(
        cx.update(|cx| !raiz.read(cx).em_endereco_nao_oficial()),
        "sem trocar nada"
    );

    let mut c = Config::ler(&arquivo).unwrap();
    c.nfe
        .urls
        .insert("autorizacao".into(), "http://127.0.0.1:4050/x".into());
    c.salvar(&arquivo).unwrap();
    let (_, raiz) = abrir(cx, servicos(&arquivo, cofre(), sem_rede()));
    cx.update(|cx| {
        raiz.update(cx, |r, _| {
            r.tela = Tela::Notas;
            r.escolha_notas = EscolhaDeNotas::Nfse;
            assert!(!r.em_endereco_nao_oficial(), "a NFS-e segue na Sefin");
            r.escolha_notas = EscolhaDeNotas::Nfe;
            assert!(r.em_endereco_nao_oficial());
            r.escolha_notas = EscolhaDeNotas::Nfce;
            assert!(
                r.em_endereco_nao_oficial(),
                "a NFC-e usa os enderecos da NF-e"
            );
            r.tela = Tela::NovaNota;
            r.escolha_notas = EscolhaDeNotas::Nfe;
            assert!(r.em_endereco_nao_oficial(), "a NF-e nova tambem");
        });
    });
}

/// O arquivo mudou por fora e o Salvar recusa; seguindo a mensagem (descartar e refazer), salva.
#[gpui_kit::test]
fn descartar_le_o_arquivo_que_mudou_por_fora_e_o_salvar_volta(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-mudou-por-fora");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let (janela, raiz) = abrir(
        cx,
        servicos(&arquivo, Arc::new(CofreEmMemoria::novo()), sem_rede()),
    );
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            cx.notify();
        });
    });
    let mut por_fora = Config::ler(&arquivo).unwrap();
    por_fora.emitente.inscricao_municipal = "777".into();
    por_fora.salvar(&arquivo).unwrap();
    digitar(cx, janela, "nome", "OFICINA NOVA LTDA", true);
    clicar(cx, janela, "salvar");
    assert_eq!(
        Config::ler(&arquivo).unwrap().emitente.nome,
        "OFICINA TESTE",
        "o que mudou por fora nao se perde"
    );
    cx.update_window(janela.into(), |_, window, cx| {
        window.press("ctrl-shift-d", cx);
    })
    .unwrap();
    cx.run_until_parked();
    digitar(cx, janela, "nome", "OFICINA NOVA LTDA", true);
    clicar(cx, janela, "salvar");
    let lido = Config::ler(&arquivo).unwrap();
    assert_eq!(
        (
            lido.emitente.nome.as_str(),
            lido.emitente.inscricao_municipal.as_str()
        ),
        ("OFICINA NOVA LTDA", "777")
    );
}

/// Os botoes de guardar e de apagar a senha, e os da tabela de aliquotas, fazem o que dizem.
#[gpui_kit::test]
fn os_botoes_da_senha_e_das_aliquotas_fazem_o_que_dizem(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-senha-aliquotas");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let cofre = Arc::new(CofreEmMemoria::novo());
    let (janela, raiz) = abrir(cx, servicos(&arquivo, Arc::clone(&cofre), sem_rede()));
    cx.run_until_parked();
    let na_secao = |cx: &mut TestAppContext, s: super::raiz::Secao| {
        cx.update(|cx| {
            raiz.update(cx, |r, cx| {
                r.tela = Tela::Configuracoes;
                r.secao = s;
                cx.notify();
            });
        });
    };
    let ate = |cx: &mut TestAppContext, o_que: &str, guardada: bool| {
        let cofre = Arc::clone(&cofre);
        super::testes_notas::esperar_ate(cx, o_que, move |_| {
            cofre.ler(CNPJ).unwrap().is_some() == guardada
        });
        cx.run_until_parked();
    };
    na_secao(cx, super::raiz::Secao::Sefin);
    digitar(cx, janela, "senha", SENHA, false);
    clicar(cx, janela, "guardar-senha");
    ate(cx, "a senha no cofre", true);
    let r = raiz.clone();
    super::testes_notas::esperar_ate(cx, "a tela saber da senha", move |cx| {
        cx.update(|cx| r.read(cx).senha_guardada == Some(true))
    });
    clicar(cx, janela, "apagar-senha");
    clicar(cx, janela, "cancel");
    assert!(cofre.ler(CNPJ).unwrap().is_some(), "cancelar nao apaga");
    clicar(cx, janela, "apagar-senha");
    clicar(cx, janela, "ok");
    ate(cx, "a senha apagada", false);

    na_secao(cx, super::raiz::Secao::Aliquotas);
    let linhas = |cx: &mut TestAppContext| cx.update(|cx| raiz.read(cx).entradas.aliquotas.len());
    let antes = linhas(cx);
    clicar(cx, janela, "adicionar-aliquota");
    assert_eq!(linhas(cx), antes + 1);
    clicar(cx, janela, "remover-aliquota-0");
    assert_eq!(linhas(cx), antes);
}

/// Trocou a senha com o teste no ar: o resultado era da senha de antes, e a tela pede para conferir de novo.
#[gpui_kit::test]
fn o_teste_do_certificado_nao_vale_para_a_senha_trocada_no_meio(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let pasta = PastaTemporaria::nova("janela-senha-no-meio");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let cofre = Arc::new(CofreEmMemoria::novo());
    let (janela, raiz) = abrir(cx, servicos(&arquivo, cofre, sem_rede()));
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            r.secao = super::raiz::Secao::Sefin;
            cx.notify();
        });
    });
    digitar(cx, janela, "senha", SENHA, true);
    // controle: sem mexer em nada, o resultado aparece
    clicar(cx, janela, "testar-certificado");
    cx.update(|cx| assert!(matches!(raiz.read(cx).resultado_cert, Some(Ok(_)))));
    cx.update_window(janela.into(), |_, window, cx| {
        raiz.update(cx, |r, cx| {
            r.testar_certificado(window, cx);
            (r.entradas.senha).update(cx, |e, cx| e.set_value("outra senha", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(!r.ocupado.certificado);
        assert!(r.resultado_cert.is_none(), "{:?}", r.resultado_cert);
    });
    let avisos = cx
        .update_window(janela.into(), |_, window, cx| {
            window.notifications(cx).len()
        })
        .unwrap();
    assert_eq!(avisos, 1);
}

/// No primeiro uso, o certificado trocado com a conferencia no ar nao passa pelo que foi conferido.
#[gpui_kit::test]
fn o_primeiro_uso_nao_segue_com_o_certificado_trocado_no_meio(cx: &mut TestAppContext) {
    use crate::modelo::campo::Campo;
    use crate::modelo::passos::Passo;
    let pasta = PastaTemporaria::nova("janela-pfx-no-meio");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let outro = pasta.caminho().join("nao-existe.pfx");
    let arquivo = pasta.caminho().join("novo").join("rustnf.toml");
    let cofre = Arc::new(CofreEmMemoria::novo());
    let (janela, raiz) = abrir(cx, servicos(&arquivo, cofre, sem_rede()));
    cx.run_until_parked();
    digitar(cx, janela, "documento", CNPJ, false);
    digitar(cx, janela, "nome", "OFICINA TESTE", false);
    digitar(cx, janela, "inscricao", "123456", false);
    digitar(cx, janela, "municipio", "3550308", false);
    clicar(cx, janela, "simples-2");
    clicar(cx, janela, "continuar");
    digitar(cx, janela, "pfx", &pfx.to_string_lossy(), false);
    digitar(cx, janela, "senha", SENHA, false);
    cx.update_window(janela.into(), |_, window, cx| {
        raiz.update(cx, |r, cx| {
            assert_eq!(r.passo, Passo::Certificado);
            r.continuar(window, cx);
            r.formulario.definir(Campo::Pfx, &outro.to_string_lossy());
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let r = raiz.read(cx);
        assert!(!r.ocupado.passo);
        assert_eq!(
            r.passo,
            Passo::Certificado,
            "ninguem abriu o certificado novo"
        );
    });
}

/// Guardar a senha limpa o campo: com um teste no ar, o resultado dele seria tomado pelo de outra senha. Um espera o outro.
#[gpui_kit::test]
fn guardar_a_senha_espera_o_teste_do_certificado(cx: &mut TestAppContext) {
    let pasta = PastaTemporaria::nova("janela-guardar-no-teste");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let arquivo = arquivo_completo(&pasta, &pfx);
    let cofre = Arc::new(CofreEmMemoria::novo());
    let (janela, raiz) = abrir(cx, servicos(&arquivo, cofre.clone(), sem_rede()));
    cx.run_until_parked();
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.tela = Tela::Configuracoes;
            r.secao = super::raiz::Secao::Sefin;
            cx.notify();
        });
    });
    for guarda_antes in [false, true] {
        digitar(cx, janela, "senha", SENHA, true);
        cx.update_window(janela.into(), |_, window, cx| {
            raiz.update(cx, |r, cx| {
                r.resultado_cert = None;
                if guarda_antes {
                    r.guardar_senha(window, cx);
                    r.testar_certificado(window, cx);
                    assert!(r.ocupado.senha && !r.ocupado.certificado);
                } else {
                    r.testar_certificado(window, cx);
                    r.guardar_senha(window, cx);
                    assert!(r.ocupado.certificado && !r.ocupado.senha);
                }
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let testou = matches!(raiz.read(cx).resultado_cert, Some(Ok(_)));
            assert_eq!(testou, !guarda_antes);
        });
        assert_eq!(cofre.ler(CNPJ).unwrap().is_some(), guarda_antes);
    }
}
