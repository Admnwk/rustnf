// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela das NFS-e recebidas, no ambiente de teste do GPUI, com o ADN de teste (nunca a rede), cofre em memoria,
//! pasta temporaria e um abridor de arquivos que so' anota o pedido: o seletor, a lista, buscar notas novas (com a espera do
//! Ambiente Nacional), o aviso da numeracao, o filtro por papel, o detalhe e o DANFSe. Nenhum toca o cofre real, a pasta do
//! usuario, a rede nem abre programa externo.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::notas::recebidas::{Papel, SituacaoRecebida};
use rustnf_app::segredo::Segredo;

use super::nfse_recebidas::TelaNfseRecebidas;
use super::notas::Carga;
use super::testes_nota::{abrir_janela, SemConexao, CNPJ, SENHA};
use super::testes_notas::esperar_ate;
use super::{Raiz, Tela};
use crate::demonstracao::{Desfecho, EmissorDemonstracao, Ensaio, FabricaDemonstracao};
use crate::demonstracao_nfse_recebidas::{
    semear_nfse_recebidas, AdnDemonstracao, NfseRecebidasDoEnsaio, RoteiroNfseRecebidas,
};
use crate::modelo::nfe_lista::EscolhaDeNotas;
use crate::modelo::nfse_recebidas::FiltroNfseRecebidas;
use crate::modelo::nfse_recebidas_resultados::DesfechoBuscaNfse;
use crate::servicos::{Destino, Servicos};
use crate::testes_comuns::{AbridorDeTeste, PastaTemporaria};

struct Cenario {
    janela: WindowHandle<gpui_kit::base::Root>,
    raiz: Entity<Raiz>,
    tela: Entity<TelaNfseRecebidas>,
    adn: AdnDemonstracao,
    abridor: Arc<AbridorDeTeste>,
    chaves: NfseRecebidasDoEnsaio,
    servicos: Arc<Servicos>,
    config: Config,
    _pasta: PastaTemporaria,
}

fn cenario(cx: &mut TestAppContext, roteiro: RoteiroNfseRecebidas, largura: f32) -> Cenario {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-nfse-recebidas");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"OFICINA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [sefin]\npfx = '{}'\n[notas]\npasta = '{}'\n",
        pfx.to_string_lossy(),
        pasta.caminho().join("notas").to_string_lossy()
    );
    let config = Config::de_texto(&texto).unwrap();
    let arq = pasta.caminho().join("rustnf.toml");
    config.salvar(&arq).unwrap();
    let adn = AdnDemonstracao::novo(2, CNPJ, roteiro).unwrap();
    let chaves = semear_nfse_recebidas(&config, &adn).unwrap();
    let emissor = EmissorDemonstracao::com_ensaio(
        2,
        &[Desfecho::Autorizada],
        Ensaio {
            pasta: Some(pasta.caminho().join("notas")),
            adn: Some(adn.clone()),
            ..Ensaio::default()
        },
        Duration::from_millis(30),
    );
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    let abridor = Arc::new(AbridorDeTeste::default());
    let cofre_dyn: Arc<dyn Cofre> = cofre;
    let servicos = Arc::new(
        Servicos::com(
            Some(arq),
            Arc::new(|_| None),
            cofre_dyn,
            false,
            Arc::new(SemConexao),
            Arc::new(chrono::Utc::now),
        )
        .com_fabrica(FabricaDemonstracao::nova(emissor))
        .com_abridor(abridor.clone())
        .com_intervalo(Duration::ZERO),
    );
    let (janela, raiz) = abrir_janela(cx, Arc::clone(&servicos), largura, 2600.);
    cx.run_until_parked();
    let tela = cx.update(|cx| raiz.read(cx).recebidas.nfse.clone());
    Cenario {
        janela,
        raiz,
        tela,
        adn,
        abridor,
        chaves,
        servicos,
        config,
        _pasta: pasta,
    }
}

fn normal(cx: &mut TestAppContext) -> Cenario {
    cenario(cx, RoteiroNfseRecebidas::Normal, 1400.)
}

fn mostrar(cx: &mut TestAppContext, c: &Cenario, total: usize) {
    cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            r.ir_para(Tela::Notas, cx);
            r.escolher_notas(EscolhaDeNotas::NfseRecebidas, cx);
        })
    });
    cx.run_until_parked();
    esperar_a_lista(cx, c, total);
}

fn esperar_a_lista(cx: &mut TestAppContext, c: &Cenario, total: usize) {
    let tela = c.tela.clone();
    esperar_ate(cx, "a lista das NFS-e recebidas", move |cx| {
        cx.update(|cx| {
            let t = tela.read(cx);
            t.carga == Carga::Pronta && t.lista.total() == total
        })
    });
}

fn clicar(cx: &mut TestAppContext, c: &Cenario, id: &'static str) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn existe(cx: &mut TestAppContext, c: &Cenario, id: &'static str) -> bool {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn buscar(cx: &mut TestAppContext, c: &Cenario) {
    clicar(cx, c, "nfse-recebidas-buscar");
    let tela = c.tela.clone();
    esperar_ate(cx, "o fim da busca", move |cx| {
        cx.update(|cx| {
            let t = tela.read(cx);
            t.buscando.is_none() && t.ultima_resposta.is_some()
        })
    });
}

fn resposta(cx: &mut TestAppContext, c: &Cenario) -> Option<DesfechoBuscaNfse> {
    cx.update(|cx| c.tela.read(cx).ultima_resposta.clone())
}

fn abrir_a_nota(cx: &mut TestAppContext, c: &Cenario, chave: &str) {
    let tela = c.tela.clone();
    let alvo = chave.to_string();
    let indice = cx.update(|cx| {
        let t = tela.read(cx);
        (0..t.lista.quantas()).find(|i| t.lista.linha(*i).is_some_and(|l| l.chave == alvo))
    });
    let i = indice.expect("a nota esta na lista");
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.abrir(i, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let tela = c.tela.clone();
    esperar_ate(cx, "o detalhe da nota recebida", move |cx| {
        cx.update(|cx| tela.read(cx).detalhe_pronto())
    });
}

// ---------------------------------------------------------------- o seletor e a lista

#[gpui_kit::test]
fn a_opcao_servicos_recebidas_aparece_e_e_lembrada_e_a_nova_nota_nao_a_oferece(
    cx: &mut TestAppContext,
) {
    let c = normal(cx);
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Notas, cx)));
    cx.run_until_parked();
    assert!(
        existe(cx, &c, "notas-documento-4"),
        "Serviços (recebidas) e' a quinta opcao"
    );
    assert!(
        existe(cx, &c, "atualizar-notas"),
        "a NFS-e segue sendo o padrao"
    );
    mostrar(cx, &c, 2);
    assert!(existe(cx, &c, "nfse-recebidas-buscar"));
    assert!(!existe(cx, &c, "atualizar-notas"));
    let config = c.servicos.efetiva(&c.config);
    esperar_ate(cx, "a escolha gravada", |_| {
        c.servicos.ler_escolha_de_notas(&config) == EscolhaDeNotas::NfseRecebidas
    });
    // a Nova nota so' oferece o que se emite
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::NovaNota, cx)));
    cx.run_until_parked();
    assert!(existe(cx, &c, "notas-documento-2"));
    assert!(!existe(cx, &c, "notas-documento-3"));
    assert!(!existe(cx, &c, "notas-documento-4"));
    assert_eq!(c.adn.chamadas(), 0, "olhar nao chama o ADN");
}

#[gpui_kit::test]
fn a_lista_traz_o_papel_e_a_situacao_de_cada_nota(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    let (contratada, cancelada, aviso) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (
            t.lista.da_chave(&c.chaves.contratada).cloned().unwrap(),
            t.lista.da_chave(&c.chaves.cancelada).cloned().unwrap(),
            t.aviso.clone(),
        )
    });
    assert_eq!(
        (contratada.papel, contratada.situacao),
        (Papel::Tomador, SituacaoRecebida::Autorizada)
    );
    assert_eq!(contratada.valor, "480,00");
    assert_eq!(contratada.outra_parte, "ELETRICISTA AVULSO DE ENSAIO");
    assert_eq!(
        contratada.documento, "***.***.***-09",
        "o CPF sai mascarado"
    );
    assert_eq!(cancelada.situacao, SituacaoRecebida::Cancelada);
    assert_eq!(aviso, None, "a numeracao ainda esta em dia");
    assert_eq!(c.adn.chamadas(), 0);
}

// ---------------------------------------------------------------- buscar notas novas

#[gpui_kit::test]
fn buscar_traz_as_notas_novas_para_a_lista_e_o_aviso_da_numeracao_vem_antes_dela(
    cx: &mut TestAppContext,
) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    assert!(!existe(cx, &c, "nfse-recebidas-ajustar-numeracao"));
    buscar(cx, &c);
    let d = resposta(cx, &c).unwrap();
    assert!(
        matches!(d, DesfechoBuscaNfse::Novas { novas: 2, .. }),
        "{d:?}"
    );
    esperar_a_lista(cx, &c, 4);
    // o aviso da numeracao esta na tela, com o botao que ajusta
    assert!(existe(cx, &c, "nfse-recebidas-ajustar-numeracao"));
    let (aviso, fila) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (t.aviso.clone().unwrap(), t.fila.clone())
    });
    assert_eq!(aviso.proximo, c.chaves.numero_fora + 1);
    assert!(aviso.texto().contains("E0014"));
    // a espera de uma hora ficou no cursor e a tela a mostra
    assert!(fila.espera_ate.is_some());
    assert!(fila.texto_da_espera(c.servicos.agora()).is_some());
    // o cancelamento chegou: a nota que a pasta ja tinha agora esta cancelada
    let situacao = cx.update(|cx| {
        c.tela
            .read(cx)
            .lista
            .da_chave(&c.chaves.contratada)
            .unwrap()
            .situacao
    });
    assert_eq!(situacao, SituacaoRecebida::Cancelada);
    // a numeracao e a espera sao desta empresa: ao trocar, a tela nao as oferece a' outra nem enquanto le a pasta
    cx.update(|cx| {
        c.tela.update(cx, |t, cx| {
            let mut outra = t.config.clone();
            outra.emitente.cnpj = "11222333000262".into();
            // a configuracao pela metade no meio da troca nao segura o que era da outra
            t.definir_config(outra.clone(), false, cx);
            t.definir_config(outra, true, cx);
            assert!(t.aviso.is_none() && t.fila.espera_ate.is_none());
            assert!(t.ultima_resposta.is_none() && t.escolhida.is_none());
        });
    });
}

/// O detalhe e a senha que estavam em andamento quando a empresa mudou nao valem para a nova. A numeracao e' da pasta de notas:
/// o ajuste vale para quem usa a mesma, e nao para quem foi a outra.
#[gpui_kit::test]
fn o_que_estava_em_andamento_na_empresa_de_antes_nao_vale_para_a_nova(cx: &mut TestAppContext) {
    for outra_pasta in [false, true] {
        a_troca_com_tudo_em_andamento(cx, outra_pasta);
    }
}

fn a_troca_com_tudo_em_andamento(cx: &mut TestAppContext, outra_pasta: bool) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    buscar(cx, &c);
    esperar_a_lista(cx, &c, 4);
    let na_raiz = cx.update(|cx| c.raiz.read(cx).proximo_dps);
    let proximo = c.chaves.numero_fora + 1;
    assert_ne!(na_raiz, Some(proximo));
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.senha_da_sessao = Some(Segredo::novo("da-empresa-de-antes".into()));
            t.abrir(0, window, cx);
            t.ajustar_a_numeracao(proximo, window, cx);
            let mut outra = t.config.clone();
            outra.emitente.cnpj = "11222333000262".into();
            if outra_pasta {
                outra.notas.pasta.push_str("-da-outra");
            }
            t.definir_config(outra, true, cx);
            assert!(t.senha_da_sessao.is_none());
        });
    })
    .unwrap();
    // o ajuste foi feito na pasta em que se pediu
    let (servicos, config) = (c.servicos.clone(), c.config.clone());
    esperar_ate(cx, "o ajuste", move |_| {
        servicos.proximo_numero(&config).ok() == Some(proximo)
    });
    esperar_a_lista(cx, &c, if outra_pasta { 0 } else { 4 });
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    let esperado = if outra_pasta { na_raiz } else { Some(proximo) };
    assert_eq!(
        cx.update(|cx| c.raiz.read(cx).proximo_dps),
        esperado,
        "{outra_pasta}"
    );
    assert!(!cx.update(|cx| c.tela.read(cx).detalhe_pronto()));
}

/// Trocar de empresa e voltar com a busca no ar: a resposta dela nao aparece, e as notas que ela gravou sim.
#[gpui_kit::test]
fn quem_troca_de_empresa_e_volta_ve_as_notas_da_busca_que_terminou_depois(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.buscar(window, cx);
            let desta = t.config.clone();
            let mut outra = desta.clone();
            outra.emitente.cnpj = "11222333000262".into();
            t.definir_config(outra, true, cx);
            t.definir_config(desta, true, cx);
        });
    })
    .unwrap();
    esperar_a_lista(cx, &c, 4);
    assert!(cx.update(|cx| c.tela.read(cx).fila.espera_ate.is_some()));
    assert_eq!(resposta(cx, &c), None);
}

/// A busca que estava no ar quando a empresa mudou nao responde na tela da nova: um aviso diz o que houve e de quem e'.
#[gpui_kit::test]
fn a_busca_da_empresa_de_antes_nao_responde_na_tela_da_nova(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.buscar(window, cx);
            assert!(t.buscando.is_some());
            let mut outra = t.config.clone();
            outra.emitente.cnpj = "11222333000262".into();
            t.definir_config(outra, true, cx);
        });
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o fim da busca de antes", move |cx| {
        cx.update(|cx| tela.read(cx).buscando.is_none())
    });
    assert_eq!(resposta(cx, &c), None);
    let avisos = cx
        .update_window(c.janela.into(), |_, window, cx| {
            window.notifications(cx).len()
        })
        .unwrap();
    assert_eq!(avisos, 1);
}

#[gpui_kit::test]
fn depois_de_uma_busca_em_dia_o_botao_fica_desligado_e_clicar_nao_chama_o_adn(
    cx: &mut TestAppContext,
) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    buscar(cx, &c);
    esperar_a_lista(cx, &c, 4);
    let antes = c.adn.chamadas();
    assert!(antes >= 2);
    cx.update(|cx| {
        c.tela.update(cx, |t, _| t.ultima_resposta = None);
    });
    clicar(cx, &c, "nfse-recebidas-buscar");
    cx.run_until_parked();
    assert_eq!(
        c.adn.chamadas(),
        antes,
        "ZERO chamadas ao clicar antes da hora"
    );
    assert!(
        resposta(cx, &c).is_none(),
        "o botao desligado nem inicia a busca"
    );
}

#[gpui_kit::test]
fn o_roteiro_espera_mostra_o_horario_e_o_botao_nem_chama(cx: &mut TestAppContext) {
    let c = cenario(cx, RoteiroNfseRecebidas::Espera, 1400.);
    mostrar(cx, &c, 2);
    let (fila, texto) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (t.fila.clone(), t.fila.texto_da_espera(c.servicos.agora()))
    });
    assert!(fila.esperando(c.servicos.agora()).is_some());
    let texto = texto.expect("a frase da espera");
    assert!(texto.contains("pediu para esperar até"), "{texto}");
    clicar(cx, &c, "nfse-recebidas-buscar");
    assert_eq!(c.adn.chamadas(), 0);
    assert!(resposta(cx, &c).is_none());
}

#[gpui_kit::test]
fn o_roteiro_vazio_diz_nada_novo(cx: &mut TestAppContext) {
    let c = cenario(cx, RoteiroNfseRecebidas::Vazio, 1400.);
    mostrar(cx, &c, 2);
    buscar(cx, &c);
    let d = resposta(cx, &c).unwrap();
    assert!(matches!(d, DesfechoBuscaNfse::NadaNovo { .. }), "{d:?}");
    assert_eq!(d.titulo(), "Nada novo");
    assert_eq!(cx.update(|cx| c.tela.read(cx).lista.total()), 2);
}

// ---------------------------------------------------------------- filtro, detalhe e DANFSe

#[gpui_kit::test]
fn o_filtro_por_papel_separa_as_notas(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    buscar(cx, &c);
    esperar_a_lista(cx, &c, 4);
    clicar(cx, &c, "nfse-recebidas-filtro-2");
    let (filtro, quantas, papel) = cx.update(|cx| {
        let l = &c.tela.read(cx).lista;
        (l.filtro(), l.quantas(), l.linha(0).map(|x| x.papel))
    });
    assert_eq!(filtro, FiltroNfseRecebidas::EmitidasFora);
    assert_eq!((quantas, papel), (1, Some(Papel::Emitente)));
    clicar(cx, &c, "nfse-recebidas-filtro-1");
    assert_eq!(cx.update(|cx| c.tela.read(cx).lista.quantas()), 3);
    clicar(cx, &c, "nfse-recebidas-filtro-0");
    assert_eq!(cx.update(|cx| c.tela.read(cx).lista.quantas()), 4);
}

#[gpui_kit::test]
fn o_detalhe_abre_o_danfse_e_o_xml_so_pelo_pedido_ao_sistema(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    abrir_a_nota(cx, &c, &c.chaves.contratada);
    assert!(existe(cx, &c, "nfse-recebidas-abrir-danfse"));
    clicar(cx, &c, "nfse-recebidas-abrir-danfse");
    let abridor = c.abridor.clone();
    esperar_ate(cx, "o pedido de abrir o DANFSe", move |_| {
        !abridor.pedidos().is_empty()
    });
    let pedidos = c.abridor.pedidos();
    assert_eq!(pedidos.len(), 1);
    assert_eq!(pedidos[0].0, Destino::Abrir);
    let pdf: PathBuf = pedidos[0].1.clone();
    assert!(pdf.is_file());
    assert_eq!(pdf.extension().and_then(|e| e.to_str()), Some("pdf"));
    assert_eq!(std::fs::read(&pdf).unwrap().get(..4), Some(&b"%PDF"[..]));
    clicar(cx, &c, "nfse-recebidas-mostrar-na-pasta");
    let abridor = c.abridor.clone();
    esperar_ate(cx, "o pedido de mostrar o XML", move |_| {
        abridor.pedidos().len() == 2
    });
    assert_eq!(c.abridor.pedidos()[1].0, Destino::Mostrar);
    // so' leu e abriu: nada foi ao ADN
    assert_eq!(c.adn.chamadas(), 0);
}

#[gpui_kit::test]
fn a_nota_cancelada_mostra_a_situacao_certa_e_o_danfse_sai(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    abrir_a_nota(cx, &c, &c.chaves.cancelada);
    // o selo e o aviso sao `div` sem clique: o suporte de teste nao os acha, entao se confere o que o detalhe leu
    assert!(existe(cx, &c, "nfse-recebidas-abrir-danfse"));
    let situacao = cx.update(|cx| {
        c.tela
            .read(cx)
            .lista
            .da_chave(&c.chaves.cancelada)
            .unwrap()
            .situacao
    });
    assert_eq!(situacao, SituacaoRecebida::Cancelada);
    clicar(cx, &c, "nfse-recebidas-abrir-danfse");
    let abridor = c.abridor.clone();
    esperar_ate(cx, "o DANFSe da cancelada", move |_| {
        !abridor.pedidos().is_empty()
    });
    assert!(c.abridor.pedidos()[0].1.is_file());
}

#[gpui_kit::test]
fn em_janela_estreita_o_detalhe_e_uma_pagina_com_voltar(cx: &mut TestAppContext) {
    let c = cenario(cx, RoteiroNfseRecebidas::Normal, 800.);
    mostrar(cx, &c, 2);
    abrir_a_nota(cx, &c, &c.chaves.contratada);
    assert!(existe(cx, &c, "nfse-recebidas-voltar-a-lista"));
    assert!(
        !existe(cx, &c, "nfse-recebidas-buscar"),
        "a pagina do detalhe cobre a lista"
    );
    clicar(cx, &c, "nfse-recebidas-voltar-a-lista");
    assert!(existe(cx, &c, "nfse-recebidas-buscar"));
}

// ---------------------------------------------------------------- numeracao

#[gpui_kit::test]
fn ajustar_a_numeracao_tira_o_aviso_e_avisa_a_janela(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c, 2);
    buscar(cx, &c);
    esperar_a_lista(cx, &c, 4);
    let proximo = cx.update(|cx| c.tela.read(cx).aviso.clone().unwrap().proximo);
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        c.tela
            .update(cx, |t, cx| t.ajustar_a_numeracao(proximo, window, cx));
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o aviso sumir", move |cx| {
        cx.update(|cx| tela.read(cx).aviso.is_none())
    });
    assert_eq!(
        c.servicos.proximo_numero(&c.config).unwrap(),
        c.chaves.numero_fora + 1
    );
    assert!(!existe(cx, &c, "nfse-recebidas-ajustar-numeracao"));
    // a janela soube: a secao Notas das Configuracoes e a Nova nota mostram o novo numero
    let na_raiz = cx.update(|cx| c.raiz.read(cx).proximo_dps);
    assert_eq!(na_raiz, Some(c.chaves.numero_fora + 1));
}
