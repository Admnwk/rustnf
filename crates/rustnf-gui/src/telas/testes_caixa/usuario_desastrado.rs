// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz de verdade: troca a empresa com a tela aberta, clica em outra coisa no meio, corrige o
//! documento. Cada teste afirma o certo, e falhava antes do conserto.

use super::*;
use gpui_kit::test::ClickOptions;

#[gpui_kit::test]
fn trocar_de_empresa_nao_leva_o_cupom_aberto(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    assert_eq!(cx.update(|cx| c.caixa.read(cx).cupom.itens.len()), 1);
    let mut b = c.config.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = c
        ._pasta
        .caminho()
        .join("notas-da-empresa-B")
        .to_string_lossy()
        .into_owned();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa
            .update(cx, |k, cx| k.definir_config(b, true, window, cx))
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.caixa.read(cx).cupom.itens.len()),
        0,
        "o cupom da empresa A esta' aberto no caixa da B"
    );
}

#[gpui_kit::test]
fn ctrl_enter_em_fechar_o_caixa_nao_emite(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    clicar(cx, &c, "caixa-fechar");
    assert_eq!(cx.update(|cx| c.caixa.read(cx).vista), Vista::Fechamento);
    tecla(cx, &c, "ctrl-enter");
    for _ in 0..100 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        c.transporte.chamadas_de(AUT),
        0,
        "emitiu o cupom que nao estava na tela"
    );
}

/// A pasta ocupada recusa o produto novo, e o formulario fica com o que foi digitado.
#[gpui_kit::test]
fn o_produto_novo_que_nao_grava_fica_no_formulario(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    cx.update(|cx| {
        c.caixa.update(cx, |k, cx| {
            k.novo_aberto = true;
            cx.notify();
        })
    });
    digitar(cx, &c, "caixa-novo-nome", "Pao de queijo");
    digitar(cx, &c, "caixa-novo-valor", "7,50");
    digitar(cx, &c, "caixa-novo-ncm", "19059090");
    let trava = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(c.notas.join(".trava"))
        .unwrap();
    trava.lock().unwrap();
    clicar(cx, &c, "caixa-novo-guardar");
    let caixa = c.caixa.clone();
    esperar_ate(cx, "a recusa do produto novo", move |cx| {
        cx.update(|cx| caixa.read(cx).erro_do_novo.is_some())
    });
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert!(k.novo_aberto && k.cupom.itens.is_empty());
        assert_eq!(k.e.np_descricao.read(cx).value(), "Pao de queijo");
        assert_eq!(k.e.np_ncm.read(cx).value(), "19059090");
    });
    drop(trava);
    clicar(cx, &c, "caixa-novo-guardar");
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o produto novo no cupom", move |cx| {
        cx.update(|cx| caixa.read(cx).cupom.itens.len() == 1)
    });
    assert!(!cx.update(|cx| c.caixa.read(cx).novo_aberto));
}

/// Fechar a janela com a venda a caminho da SEFAZ pergunta antes; com a resposta, fecha.
#[gpui_kit::test]
fn fechar_a_janela_com_a_venda_no_ar_pergunta_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    let pode = |cx: &mut TestAppContext| {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
        })
        .unwrap()
    };
    tecla(cx, &c, "ctrl-enter");
    assert!(
        cx.update(|cx| !c.caixa.read(cx).vendendo()),
        "o envio comecou"
    );
    assert!(!pode(cx));
    assert!(existe(cx, &c, "dialog"));
    clicar(cx, &c, "cancel");
    // CALADO-OK: teste: espera o desfecho, seja qual for
    let _ = esperar_o_desfecho(cx, &c);
    assert!(pode(cx));
}

/// Com o produto novo ainda gravando, a venda nao sai sem ele.
#[gpui_kit::test]
fn emitir_espera_o_produto_novo_terminar_de_gravar(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    assert!(cx.update(|cx| c.caixa.read(cx).pode_emitir()));
    cx.update(|cx| c.caixa.update(cx, |k, _| k.gravando_o_novo = true));
    tecla(cx, &c, "ctrl-enter");
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert!(k.vendendo(), "o envio saiu sem o produto novo");
        assert!(k.por_que_nao_emite().unwrap().contains("produto novo"));
    });
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
}

/// O Cancelar durante a gravacao: o fim dela fechava o formulario aberto depois, com o outro produto digitado.
#[gpui_kit::test]
fn cancelar_o_produto_novo_espera_a_gravacao_terminar(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    let gravando = |sim: bool, cx: &mut TestAppContext| {
        cx.update(|cx| {
            c.caixa.update(cx, |k, cx| {
                k.novo_aberto = true;
                k.gravando_o_novo = sim;
                cx.notify();
            })
        });
    };
    let aberto = |cx: &mut TestAppContext| cx.update(|cx| c.caixa.read(cx).novo_aberto);
    gravando(true, cx);
    clicar(cx, &c, "caixa-novo-cancelar");
    assert!(aberto(cx));
    gravando(false, cx);
    clicar(cx, &c, "caixa-novo-cancelar");
    assert!(!aberto(cx));
}

/// Parte no cartao e o resto em dinheiro: Enter no campo vazio lanca o que falta, como sempre fez.
#[gpui_kit::test]
fn depois_do_cartao_o_enter_vazio_lanca_o_resto_em_dinheiro(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    digitar(cx, &c, "caixa-recebido", "1,00");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.pagar(
                crate::modelo::nfe_fiscal::Pagamento::CartaoDebito,
                window,
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    let quantos = |cx: &mut TestAppContext| cx.update(|cx| c.caixa.read(cx).cupom.pagamentos.len());
    assert_eq!(quantos(cx), 1);
    digitar(cx, &c, "caixa-recebido", "");
    tecla(cx, &c, "enter");
    assert_eq!(quantos(cx), 2);
    // e o Enter a mais, depois do dinheiro, nao lanca nada
    tecla(cx, &c, "enter");
    assert_eq!(quantos(cx), 2);
}

/// O cupom da outra empresa, lido da pasta dela na troca, nao conta como digitado: fechar a janela nao o grava de novo.
#[gpui_kit::test]
fn o_cupom_lido_na_troca_de_empresa_nao_se_grava_ao_fechar(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    let mut da_b = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    let item = da_b.itens[0].clone();
    da_b.itens.push(item);
    let mut b = c.config.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = (c._pasta.caminho().join("notas-da-empresa-B"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&b.notas.pasta).unwrap();
    c.servicos.gravar_rascunho_caixa(&b, &da_b).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa
            .update(cx, |k, cx| k.definir_config(b, true, window, cx))
    })
    .unwrap();
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o cupom da empresa B", move |cx| {
        cx.update(|cx| caixa.read(cx).cupom.itens.len() == 2)
    });
    assert!(!cx.update(|cx| c.caixa.read(cx).rascunho_por_gravar()));
}

/// O cupom que ja' foi gravado nao se grava de novo ao fechar: outra janela pode ter posto o dela na mesma pasta. O produto
/// lancado no ultimo instante, sim.
#[gpui_kit::test]
fn fechar_a_janela_so_grava_o_cupom_que_falta(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    let na_pasta = || {
        c.servicos
            .ler_rascunho_caixa(&c.config)
            .unwrap()
            .itens
            .len()
    };
    let fechar = |cx: &mut TestAppContext| {
        let pode = cx
            .update_window(c.janela.into(), |_, window, cx| {
                c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
            })
            .unwrap();
        assert!(pode);
    };
    digitar(cx, &c, "caixa-busca", "F103");
    tecla(cx, &c, "enter");
    cx.executor().advance_clock(Duration::from_millis(900));
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o cupom gravado", move |cx| {
        cx.update(|cx| {
            let k = caixa.read(cx);
            !k.cupom.itens.is_empty() && !k.rascunho_por_gravar()
        })
    });
    assert_eq!(na_pasta(), 1);
    let mut da_outra = c.servicos.ler_rascunho_caixa(&c.config).unwrap();
    let item = da_outra.itens[0].clone();
    da_outra.itens.extend([item.clone(), item]);
    c.servicos
        .gravar_rascunho_caixa(&c.config, &da_outra)
        .unwrap();
    fechar(cx);
    assert_eq!(na_pasta(), 3, "o cupom da outra janela continua na pasta");
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    assert!(cx.update(|cx| c.caixa.read(cx).rascunho_por_gravar()));
    let na_tela = cx.update(|cx| c.caixa.read(cx).cupom.itens.len());
    fechar(cx);
    assert_eq!(na_pasta(), na_tela);
}

fn a_empresa_b(c: &Cenario) -> Config {
    let mut b = c.config.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = (c._pasta.caminho().join("notas-da-empresa-B"))
        .to_string_lossy()
        .into_owned();
    b
}

/// Quem troca de empresa com a venda a caminho ainda ve se ela foi autorizada.
#[gpui_kit::test]
fn trocar_de_empresa_com_a_venda_no_ar_nao_esconde_o_desfecho(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    let b = a_empresa_b(&c);
    tecla(cx, &c, "ctrl-enter");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            assert!(!k.vendendo(), "controle: a venda esta' no ar");
            k.definir_config(b.clone(), true, window, cx);
        })
    })
    .unwrap();
    let caixa = c.caixa.clone();
    let pasta = b.notas.pasta.clone();
    esperar_ate(cx, "a troca depois da venda", move |cx| {
        cx.update(|cx| caixa.read(cx).config.notas.pasta == pasta)
    });
    cx.run_until_parked();
    assert!(desfecho(cx, &c).is_some());
}

/// Outro produto novo aberto enquanto o primeiro grava: o fim da gravacao nao joga fora o que se digitou nele.
#[gpui_kit::test]
fn o_segundo_produto_novo_nao_se_perde_quando_o_primeiro_grava(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    cx.update(|cx| {
        c.caixa.update(cx, |k, cx| {
            k.novo_aberto = true;
            cx.notify();
        })
    });
    digitar(cx, &c, "caixa-novo-nome", "Pao de queijo");
    digitar(cx, &c, "caixa-novo-valor", "7,50");
    digitar(cx, &c, "caixa-novo-ncm", "19059090");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.guardar_o_produto_novo(window, cx);
            k.e.busca
                .update(cx, |s, cx| s.set_value("Broa", window, cx));
            k.abrir_o_cadastro(window, cx);
        });
    })
    .unwrap();
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o primeiro produto no cupom", move |cx| {
        cx.update(|cx| caixa.read(cx).cupom.itens.len() == 1)
    });
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert!(k.novo_aberto);
        assert_eq!(k.e.np_descricao.read(cx).value(), "Broa");
    });
}

/// A pasta da empresa de antes deixa de gravar: um diretorio no lugar do arquivo do rascunho.
fn estragar_o_rascunho(c: &Cenario) -> std::path::PathBuf {
    let arquivo = c.notas.join(crate::modelo::nfce_rascunho::ARQUIVO);
    if arquivo.exists() {
        std::fs::remove_file(&arquivo).unwrap();
    }
    std::fs::create_dir_all(arquivo.join("x")).unwrap();
    arquivo
}

/// Sem guardar o cupom aberto, a troca de empresa espera: a venda de uma nao sai pela outra, e a pessoa escolhe.
#[gpui_kit::test]
fn sem_guardar_o_cupom_a_troca_de_empresa_espera_a_pessoa(cx: &mut TestAppContext) {
    for guardar in [true, false] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        mostrar_o_caixa(cx, &c);
        vender_dois_cafes_com_cinquenta(cx, &c);
        let arquivo = estragar_o_rascunho(&c);
        let b = a_empresa_b(&c);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa
                .update(cx, |k, cx| k.definir_config(b.clone(), true, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert!(existe(cx, &c, "caixa-troca-presa"));
        tecla(cx, &c, "ctrl-enter");
        cx.run_until_parked();
        cx.update(|cx| {
            let k = c.caixa.read(cx);
            assert!(k.vendendo());
            assert_eq!(k.config.emitente.cnpj, c.config.emitente.cnpj);
            assert_eq!(k.cupom.itens.len(), 1);
        });
        // o dialogo da NFC-e ja' e' da empresa nova: retomar daqui mandaria as notas dela
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa
                .update(cx, |k, cx| k.retomar_do_desfecho(window, cx));
        })
        .unwrap();
        cx.update(|cx| {
            assert!(c.caixa.read(cx).erro.is_some());
            let operacao = c.dialogo.read(cx).operacao;
            assert!(!matches!(
                operacao,
                crate::telas::nfe_dialogo::Operacao::Retomar
            ));
        });
        assert_eq!(c.transporte.chamadas_de(AUT), 0);
        std::fs::remove_dir_all(&arquivo).unwrap();
        if guardar {
            clicar(cx, &c, "caixa-troca-tentar");
        } else {
            // um cupom de antes, ja' gravado: descartar tira ele tambem
            let cupom = cx.update(|cx| c.caixa.read(cx).cupom.clone());
            c.servicos.gravar_rascunho_caixa(&c.config, &cupom).unwrap();
            clicar(cx, &c, "caixa-troca-descartar");
        }
        cx.run_until_parked();
        if !guardar {
            let (servicos, a) = (Arc::clone(&c.servicos), c.config.clone());
            esperar_ate(cx, "o rascunho descartado", move |_| {
                servicos.ler_rascunho_caixa(&a).is_none()
            });
        }
        assert!(!existe(cx, &c, "caixa-troca-presa"));
        cx.update(|cx| {
            let k = c.caixa.read(cx);
            assert_eq!(k.config.emitente.cnpj, b.emitente.cnpj);
            assert!(k.cupom.itens.is_empty());
        });
        assert_eq!(c.servicos.ler_rascunho_caixa(&c.config).is_some(), guardar);
        assert!(c.servicos.ler_rascunho_caixa(&b).is_none());
    }
}

/// Dois cliques seguidos no mesmo lugar: o segundo leva a contagem 2, como o sistema manda.
fn clique_duplo(cx: &mut TestAppContext, c: &Cenario, id: &'static str) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click_with_options(id, ClickOptions::new().with_count(2), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// O segundo clique do duplo, com o campo do valor ja' vazio, lancaria o que falta como dinheiro que o cliente nao deu.
#[gpui_kit::test]
fn clique_duplo_no_pagamento_lanca_e_tira_um_so(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    digitar(cx, &c, "caixa-quantidade", "2");
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    let pagos = |cx: &mut TestAppContext| -> Vec<i64> {
        cx.update(|cx| {
            let k = c.caixa.read(cx);
            k.cupom.pagamentos.iter().map(|p| p.centavos).collect()
        })
    };
    digitar(cx, &c, "caixa-recebido", "10");
    clique_duplo(cx, &c, "caixa-pagar-0");
    assert_eq!(pagos(cx), [1000]);
    digitar(cx, &c, "caixa-recebido", "5");
    clicar(cx, &c, "caixa-pagar-1");
    assert_eq!(pagos(cx), [1000, 500]);
    clique_duplo(cx, &c, "caixa-tirar-pagamento-0");
    assert_eq!(pagos(cx), [500]);
}

/// Esvaziado a' mao com a troca presa, "Tentar guardar de novo" nao deixa para tras o rascunho gravado antes.
#[gpui_kit::test]
fn esvaziar_e_trocar_leva_o_rascunho_velho(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let velho = c.servicos.ler_rascunho_caixa(&c.config).unwrap();
    digitar(cx, &c, "caixa-busca", "C1");
    tecla(cx, &c, "enter");
    let arquivo = estragar_o_rascunho(&c);
    let b = a_empresa_b(&c);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.definir_config(b.clone(), true, window, cx);
            std::fs::remove_dir_all(&arquivo).unwrap();
            c.servicos.gravar_rascunho_caixa(&c.config, &velho).unwrap();
            k.limpar(window, cx);
            k.guardar_e_trocar(window, cx);
            assert_eq!(k.config.emitente.cnpj, b.emitente.cnpj);
        });
    })
    .unwrap();
    assert!(c.servicos.ler_rascunho_caixa(&c.config).is_none());
}

fn fecha(cx: &mut TestAppContext, c: &Cenario) -> bool {
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
    })
    .unwrap()
}

fn configurar(cx: &mut TestAppContext, c: &Cenario, config: &Config) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.definir_config(config.clone(), true, window, cx)
        })
    })
    .unwrap();
}

/// Um cupom com um item, ja' no rascunho da pasta.
fn cupom_gravado(cx: &mut TestAppContext, c: &Cenario) {
    mostrar_o_caixa(cx, c);
    digitar(cx, c, "caixa-busca", "C1");
    tecla(cx, c, "enter");
    cx.executor().advance_clock(Duration::from_millis(900));
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o cupom gravado", move |cx| {
        cx.update(|cx| !caixa.read(cx).rascunho_por_gravar())
    });
    assert!(c.servicos.ler_rascunho_caixa(&c.config).is_some());
}

fn tirar_tudo(cx: &mut TestAppContext, c: &Cenario) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| k.limpar(window, cx));
    })
    .unwrap();
}

/// Tirou os itens (ou vendeu) e fechou, ou trocou de empresa, antes da pausa da gravacao: o cupom de antes nao volta.
#[gpui_kit::test]
fn o_cupom_esvaziado_no_ultimo_instante_nao_volta(cx: &mut TestAppContext) {
    for troca in [false, true] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let b = a_empresa_b(&c);
        let da_b = cx.update(|cx| c.caixa.read(cx).cupom.clone());
        std::fs::create_dir_all(&b.notas.pasta).unwrap();
        c.servicos.gravar_rascunho_caixa(&b, &da_b).unwrap();
        tirar_tudo(cx, &c);
        if troca {
            configurar(cx, &c, &b);
        }
        assert!(fecha(cx, &c));
        assert!(c.servicos.ler_rascunho_caixa(&c.config).is_none());
        // fechar logo depois da troca nao apaga o rascunho que a empresa nova tinha
        assert!(c.servicos.ler_rascunho_caixa(&b).is_some());
    }
}

/// A mesma empresa mudou so' a pasta: o cupom aberto vai para a nova, sem passar por cima do que ela ja' tem.
#[gpui_kit::test]
fn o_cupom_aberto_vai_para_a_pasta_nova(cx: &mut TestAppContext) {
    for ocupada in [false, true] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let mut nova = c.config.clone();
        nova.notas.pasta = a_empresa_b(&c).notas.pasta;
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
        dela.itens.push(dela.itens[0].clone());
        dela.venda = "outra-venda".into();
        if ocupada {
            c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
        }
        configurar(cx, &c, &nova);
        // com outro rascunho la', o da tela nao passa por cima, e fechar o perderia: pergunta
        assert_eq!(fecha(cx, &c), !ocupada);
        let itens = (c.servicos.ler_rascunho_caixa(&nova)).map(|k| k.itens.len());
        assert_eq!(itens, Some(if ocupada { 2 } else { 1 }));
    }
}

/// A pasta que nao grava: fechar pergunta antes, e liberada a pasta o cupom vai para ela.
#[gpui_kit::test]
fn fechar_com_a_pasta_sem_gravar_pergunta_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    let arquivo = estragar_o_rascunho(&c);
    for _ in 0..2 {
        assert!(!fecha(cx, &c), "fechou sem dizer que o cupom se perde");
        assert!(existe(cx, &c, "dialog"));
        clicar(cx, &c, "cancel");
    }
    std::fs::remove_dir_all(&arquivo).unwrap();
    assert!(fecha(cx, &c));
    assert!(c.servicos.ler_rascunho_caixa(&c.config).is_some());
}

/// Com a venda no ar, fechar guarda antes o que se digitou nas outras telas.
#[gpui_kit::test]
fn fechar_com_a_venda_no_ar_guarda_os_outros_rascunhos(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    cx.update(|cx| {
        let nfe = c.raiz.read(cx).nova_nfe.clone();
        nfe.update(cx, |n, cx| {
            n.dados.nome = "Digitado agora".into();
            n.mudou(cx);
        });
    });
    tecla(cx, &c, "ctrl-enter");
    assert!(cx.update(|cx| !c.caixa.read(cx).vendendo()), "no ar");
    assert!(!fecha(cx, &c));
    let gravado = c.servicos.ler_rascunho_nfe(&c.config);
    assert_eq!(
        gravado.map(|r| r.dados.nome).as_deref(),
        Some("Digitado agora")
    );
}

/// Esvaziou o cupom e mudou so' a pasta: sai o rascunho da pasta de antes, e o da nova, que ninguem viu, fica.
#[gpui_kit::test]
fn o_cupom_esvaziado_nao_apaga_o_rascunho_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let mut nova = c.config.clone();
    nova.notas.pasta = a_empresa_b(&c).notas.pasta;
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
    tirar_tudo(cx, &c);
    configurar(cx, &c, &nova);
    assert!(fecha(cx, &c));
    assert!(c.servicos.ler_rascunho_caixa(&c.config).is_none());
    assert!(c.servicos.ler_rascunho_caixa(&nova).is_some());
}

/// Mudou a pasta para uma que ja' tem outro cupom, e vendeu em seguida: nada sai enquanto a pessoa nao escolhe com qual ficar.
/// Escolhido o da tela, a identidade da venda vai ao disco antes do envio.
#[gpui_kit::test]
fn a_venda_logo_depois_de_mudar_a_pasta_grava_a_identidade(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    let mut nova = c.config.clone();
    nova.notas.pasta = a_empresa_b(&c).notas.pasta;
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut outro = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    outro.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_caixa(&nova, &outro).unwrap();
    configurar(cx, &c, &nova);
    tecla(cx, &c, "ctrl-enter");
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert!(k.vendendo(), "nada saiu");
        assert!(k
            .erro
            .as_deref()
            .is_some_and(|e| e.contains("Escolha com qual ficar")));
    });
    assert_eq!(c.servicos.ler_rascunho_caixa(&nova), Some(outro));
    clicar(cx, &c, "caixa-rascunho-ficar");
    let caixa = c.caixa.clone();
    esperar_ate(cx, "a escolha", move |cx| {
        cx.update(|cx| !caixa.read(cx).rascunho_por_gravar())
    });
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(c.caixa.read(cx).erro.is_none(), "ja' escolheu");
        window.press("ctrl-enter", cx);
        let k = c.caixa.read(cx);
        assert!(!k.vendendo(), "controle: o envio comecou");
        // antes de qualquer passo do envio rodar
        let gravado = c.servicos.ler_rascunho_caixa(&nova).unwrap();
        assert!(!k.cupom.venda.is_empty());
        assert_eq!(gravado.venda, k.cupom.venda);
    })
    .unwrap();
}

/// O cadastro da pasta nova muda a classificacao do item: isso nao e' a pessoa mexendo, e o outro cupom da pasta fica.
#[gpui_kit::test]
fn a_classificacao_do_cadastro_nao_passa_por_cima_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let mut nova = c.config.clone();
    nova.notas.pasta = a_empresa_b(&c).notas.pasta;
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    dela.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
    configurar(cx, &c, &nova);
    cx.update(|cx| {
        c.caixa.update(cx, |k, cx| {
            k.cupom.itens[0].class_trib = "000000".into();
            k.seguir_a_classificacao(cx);
        });
    });
    assert!(!fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_caixa(&nova), Some(dela));
}

/// Vendeu (ou limpou) com a pasta nova ja' ocupada por outro cupom: ele nao se apaga, e e' o que o Caixa abre.
#[gpui_kit::test]
fn limpar_com_a_pasta_ocupada_abre_o_outro_cupom(cx: &mut TestAppContext) {
    // o de outra venda, e a versao desta que outra janela gravou
    for de_outra in [true, false] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let mut nova = c.config.clone();
        nova.notas.pasta = a_empresa_b(&c).notas.pasta;
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
        dela.itens.push(dela.itens[0].clone());
        if de_outra {
            dela.venda = "outra-venda".into();
        }
        c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
        configurar(cx, &c, &nova);
        tirar_tudo(cx, &c);
        cx.executor().advance_clock(Duration::from_millis(900));
        let (janela, caixa) = (c.janela, c.caixa.clone());
        esperar_ate(cx, "o outro cupom", move |cx| {
            cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.update(|cx| caixa.read(cx).cupom.itens.len() == 2)
        });
        assert!(fecha(cx, &c));
        assert_eq!(c.servicos.ler_rascunho_caixa(&nova), Some(dela));
    }
}

/// "Abrir o da pasta" com a pasta lenta, e a pessoa seguiu mexendo: o que ela fez depois do clique fica. Sem mexer, abre.
#[gpui_kit::test]
fn abrir_o_da_pasta_nao_leva_o_que_se_fez_depois_do_clique(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    // mudou o cupom, digitou o valor recebido, e nao mexeu
    for (muda, digita) in [(true, false), (false, true), (false, false)] {
        let mexeu = muda || digita;
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let mut la = c.servicos.ler_rascunho_caixa(&c.config).unwrap();
        for _ in 0..4 {
            la.itens.push(la.itens[0].clone());
        }
        c.servicos.gravar_rascunho_caixa(&c.config, &la).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                k.abrir_o_da_pasta(window, cx);
                // o segundo clique nao le de novo
                k.abrir_o_da_pasta(window, cx);
                if muda {
                    k.mudar_quantidade(0, 1, cx);
                }
                if digita {
                    k.e.recebido
                        .update(cx, |e, cx| e.set_value("50,00", window, cx));
                }
            });
        })
        .unwrap();
        for _ in 0..15 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        let itens = cx.update(|cx| c.caixa.read(cx).cupom.itens.len());
        assert_eq!(itens, if mexeu { 1 } else { 5 });
        let recebido = cx.update(|cx| c.caixa.read(cx).e.recebido.read(cx).value());
        assert_eq!(recebido.as_ref(), if digita { "50,00" } else { "" });
        // so' se avisa quando ele nao abriu
        let avisos = cx
            .update_window(c.janela.into(), |_, window, cx| {
                window.notifications(cx).len()
            })
            .unwrap();
        assert_eq!(avisos, usize::from(mexeu));
    }
}

/// A gravacao passou do prazo e terminou depois: a seguinte nao toma o cupom do proprio caixa pelo de outra janela.
#[gpui_kit::test]
fn a_gravacao_que_demorou_nao_parece_de_outra_janela(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    let lancar = |cx: &mut TestAppContext| {
        digitar(cx, &c, "caixa-busca", "C1");
        tecla(cx, &c, "enter");
    };
    let guardar = |cx: &mut TestAppContext, prazo: u64| {
        cx.update(|cx| {
            (c.caixa).update(cx, |k, _| {
                let guardou = k.gravar_rascunho_agora(Duration::from_millis(prazo));
                (guardou, k.pasta_ocupada())
            })
        })
    };
    lancar(cx);
    let trava = cx.update(|cx| Arc::clone(&c.caixa.read(cx).rascunho_gravado));
    let presa = trava.lock().unwrap();
    assert_eq!(guardar(cx, 50), (false, false));
    drop(presa);
    let (s2, c2) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "a gravacao atrasada", move |_| {
        s2.ler_rascunho_caixa(&c2).is_some()
    });
    lancar(cx);
    assert_eq!(guardar(cx, 10_000), (true, false));
    let na_tela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    assert_eq!(c.servicos.ler_rascunho_caixa(&c.config), Some(na_tela));
}

/// A pasta nova com outro cupom, e ele ainda nao lido: o que se lanca logo depois de limpar nao passa por cima, e a pessoa escolhe.
#[gpui_kit::test]
fn lancar_antes_de_ver_o_outro_cupom_nao_passa_por_cima(cx: &mut TestAppContext) {
    for ficar in [true, false] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let mut nova = c.config.clone();
        nova.notas.pasta = a_empresa_b(&c).notas.pasta;
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
        dela.itens.push(dela.itens[0].clone());
        dela.venda = "outra-venda".into();
        c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                k.limpar(window, cx);
                k.cupom.itens.push(dela.itens[0].clone());
                k.mudou(cx);
            });
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(900));
        let caixa = c.caixa.clone();
        esperar_ate(cx, "o aviso", move |cx| {
            cx.update(|cx| caixa.read(cx).aviso_rascunho.is_some())
        });
        // o produto seguinte tambem nao decide nada
        cx.update(|cx| {
            c.caixa.update(cx, |k, cx| {
                k.cupom.itens.push(dela.itens[0].clone());
                k.cupom.itens.push(dela.itens[0].clone());
                k.mudou(cx);
            });
        });
        cx.executor().advance_clock(Duration::from_millis(900));
        cx.run_until_parked();
        assert_eq!(c.servicos.ler_rascunho_caixa(&nova).as_ref(), Some(&dela));
        let itens = if ficar {
            clicar(cx, &c, "caixa-rascunho-ficar");
            3
        } else {
            clicar(cx, &c, "caixa-rascunho-abrir");
            2
        };
        let caixa = c.caixa.clone();
        esperar_ate(cx, "a escolha", move |cx| {
            cx.update(|cx| {
                let k = caixa.read(cx);
                k.cupom.itens.len() == itens && !k.rascunho_por_gravar()
            })
        });
        assert!(!existe(cx, &c, "caixa-rascunho-ocupado"));
        assert!(fecha(cx, &c));
        let gravado = c.servicos.ler_rascunho_caixa(&nova).unwrap();
        assert_eq!(gravado.itens.len(), itens);
    }
}

/// Tirou os itens a' mao com outro cupom na pasta nova: ele aparece no Caixa.
#[gpui_kit::test]
fn esvaziar_a_mao_abre_o_outro_cupom(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let mut nova = c.config.clone();
    nova.notas.pasta = a_empresa_b(&c).notas.pasta;
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut dela = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    dela.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_caixa(&nova, &dela).unwrap();
    configurar(cx, &c, &nova);
    cx.update(|cx| {
        c.caixa.update(cx, |k, cx| {
            k.cupom.itens.clear();
            k.mudou(cx);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(900));
    let (janela, caixa) = (c.janela, c.caixa.clone());
    esperar_ate(cx, "o outro cupom", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.update(|cx| caixa.read(cx).cupom.venda == "outra-venda")
    });
    assert!(fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_caixa(&nova), Some(dela));
}

/// A pasta nova tem a MESMA venda, com um item a mais posto por outra janela: ele nao some calado.
#[gpui_kit::test]
fn a_mesma_venda_mais_nova_na_pasta_nao_se_perde(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let mut nova = c.config.clone();
    nova.notas.pasta = a_empresa_b(&c).notas.pasta;
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut la = c.servicos.ler_rascunho_caixa(&c.config).unwrap();
    la.itens.push(la.itens[0].clone());
    c.servicos.gravar_rascunho_caixa(&nova, &la).unwrap();
    configurar(cx, &c, &nova);
    assert!(!fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_caixa(&nova), Some(la));
}

/// O cupom da empresa por onde so' se passou nao entra no caixa da que ficou.
#[gpui_kit::test]
fn o_cupom_da_empresa_do_meio_nao_vai_para_a_ultima(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    cupom_gravado(cx, &c);
    let b = a_empresa_b(&c);
    std::fs::create_dir_all(&b.notas.pasta).unwrap();
    let da_b = cx.update(|cx| c.caixa.read(cx).cupom.clone());
    c.servicos.gravar_rascunho_caixa(&b, &da_b).unwrap();
    let mut d = b.clone();
    d.emitente.cnpj = "12ABC34501DE35".into();
    d.notas.pasta = (c._pasta.caminho().join("notas-da-empresa-C"))
        .to_string_lossy()
        .into_owned();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.definir_config(b.clone(), true, window, cx);
            k.definir_config(d.clone(), true, window, cx);
        });
    })
    .unwrap();
    for _ in 0..15 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert_eq!(k.config.notas.pasta, d.notas.pasta);
        assert!(k.cupom.vazio());
    });
}

/// Esvaziar o cupom na pasta nova tira so' o rascunho desta venda: o de outra fica, e a copia desta nao volta.
#[gpui_kit::test]
fn esvaziar_na_pasta_nova_tira_so_o_desta_venda(cx: &mut TestAppContext) {
    for da_propria in [false, true] {
        let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
        cupom_gravado(cx, &c);
        let mut nova = c.config.clone();
        nova.notas.pasta = a_empresa_b(&c).notas.pasta;
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut la = cx.update(|cx| c.caixa.read(cx).cupom.clone());
        if !da_propria {
            la.venda = "outra-venda".into();
        }
        c.servicos.gravar_rascunho_caixa(&nova, &la).unwrap();
        configurar(cx, &c, &nova);
        cx.update(|cx| {
            c.caixa.update(cx, |k, cx| {
                k.cupom.itens.clear();
                k.mudou(cx);
            });
        });
        assert!(fecha(cx, &c));
        assert_eq!(c.servicos.ler_rascunho_caixa(&nova).is_none(), da_propria);
    }
}

/// A venda sem internet que a SEFAZ recusou ou que foi cancelada: o aviso do caixa deixa de mandar transmitir. A nota se procura na
/// pasta da venda, mesmo depois de trocar de empresa, e a pasta que nao se le nao vira "a nota sumiu".
#[gpui_kit::test]
fn o_aviso_de_transmitir_sai_quando_a_nota_acaba_de_outro_jeito(cx: &mut TestAppContext) {
    for troca in [false, true] {
        let c = cenario(cx, "", RoteiroNfce::Fora, false, false);
        mostrar_o_caixa(cx, &c);
        vender_dois_cafes_com_cinquenta(cx, &c);
        tecla(cx, &c, "ctrl-enter");
        let d = esperar_o_desfecho(cx, &c);
        let DesfechoCaixa::Offline { chave, .. } = d else {
            panic!("{d:?}")
        };
        if troca {
            let b = a_empresa_b(&c);
            std::fs::create_dir_all(&b.notas.pasta).unwrap();
            configurar(cx, &c, &b);
        }
        let a_pasta_mudou = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                c.caixa.update(cx, |k, _| k.erro = None);
                c.dialogo
                    .update(cx, |_, cx| cx.emit(EventoDialogoNfe::MudouAPasta));
            });
            for _ in 0..15 {
                cx.run_until_parked();
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // nada mudou na nota: o aviso fica
        a_pasta_mudou(cx);
        assert!(
            matches!(desfecho(cx, &c), Some(DesfechoCaixa::Offline { .. })),
            "{:?}",
            desfecho(cx, &c)
        );
        let notas = NotasNfe::abrir_nfce(&c.notas).unwrap();
        // a lista ilegivel: o aviso fica, e a tela diz que nao deu para conferir
        let lista = notas.pasta().join("indice.json");
        let boa = std::fs::read(&lista).unwrap();
        std::fs::write(&lista, "{estragada").unwrap();
        a_pasta_mudou(cx);
        cx.update(|cx| {
            let k = c.caixa.read(cx);
            assert!(matches!(k.desfecho, Some(DesfechoCaixa::Offline { .. })));
            let erro = k.erro.as_deref().expect("a tela diz que nao leu");
            assert!(erro.contains("Não deu para ver"), "{erro}");
        });
        std::fs::write(&lista, boa).unwrap();
        // a pasta fora do ar nao e' a nota fora da lista, e ela nao volta vazia
        let guardada = c.notas.with_file_name("notas-fora-do-ar");
        std::fs::rename(&c.notas, &guardada).unwrap();
        a_pasta_mudou(cx);
        assert!(
            matches!(desfecho(cx, &c), Some(DesfechoCaixa::Offline { .. })),
            "{:?}",
            desfecho(cx, &c)
        );
        // CALADO-OK: teste: outra tela pode ter recriado a pasta vazia
        let _ = std::fs::remove_dir_all(&c.notas);
        std::fs::rename(&guardada, &c.notas).unwrap();
        notas
            .anotar_recusa(&chave, "778 - Informado NCM inexistente")
            .unwrap();
        a_pasta_mudou(cx);
        let d = desfecho(cx, &c).unwrap();
        assert!(d.titulo().contains("recusada"), "{d:?}");
        assert!(!d.deixa_pendente() && d.texto().contains("778"), "{d:?}");
    }
}

/// Trocaram de empresa enquanto o produto novo gravava: ele fica no cadastro da empresa dele, e o cupom e a lista da outra nao mudam.
#[gpui_kit::test]
fn o_produto_novo_nao_entra_no_cupom_da_outra_empresa(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let c = cenario(cx, "", RoteiroNfce::Autorizada, false, false);
    mostrar_o_caixa(cx, &c);
    let b = a_empresa_b(&c);
    std::fs::create_dir_all(&b.notas.pasta).unwrap();
    let mut da_b = c.servicos.ler_produtos(&c.config).cadastro.produtos;
    da_b.truncate(1);
    da_b[0].codigo = "B1".into();
    da_b[0].descricao = "Produto da empresa B".into();
    c.servicos.guardar_produtos(&b, da_b).unwrap();
    for gravando in [true, false] {
        configurar(cx, &c, &c.config);
        cx.run_until_parked();
        cx.update(|cx| {
            c.caixa.update(cx, |k, cx| {
                k.novo_aberto = true;
                cx.notify();
            })
        });
        digitar(cx, &c, "caixa-novo-nome", "Pao de queijo");
        digitar(cx, &c, "caixa-novo-valor", "7,50");
        digitar(cx, &c, "caixa-novo-ncm", "19059090");
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                if gravando {
                    k.guardar_o_produto_novo(window, cx);
                }
                k.definir_config(b.clone(), true, window, cx);
            });
        })
        .unwrap();
        let caixa = c.caixa.clone();
        esperar_ate(cx, "o cadastro da empresa B", move |cx| {
            cx.update(|cx| {
                let k = caixa.read(cx);
                !k.gravando_o_novo && k.cadastro.tem("B1")
            })
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let k = c.caixa.read(cx);
            assert!(k.cupom.itens.is_empty(), "{:?}", k.cupom.itens);
            assert_eq!(k.cadastro.produtos.len(), 1, "a lista e' a da empresa B");
            assert!(!k.novo_aberto, "o formulario era da outra empresa");
        });
        let avisos = cx
            .update_window(c.janela.into(), |_, window, cx| {
                window.notifications(cx).len()
            })
            .unwrap();
        assert!(avisos > 0, "gravando: {gravando}");
        let tem = |k: &Config| {
            (c.servicos.ler_produtos(k).cadastro.produtos)
                .iter()
                .any(|p| p.descricao == "Pao de queijo")
        };
        assert!(tem(&c.config) && !tem(&b), "gravando: {gravando}");
    }
}

/// A pasta de notas mudou com a venda no ar: a nota dela esta' na pasta em que saiu, e e' la' que o aviso a procura.
#[gpui_kit::test]
fn o_aviso_procura_a_nota_na_pasta_em_que_a_venda_saiu(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Fora, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    tecla(cx, &c, "ctrl-enter");
    assert!(
        !cx.update(|cx| c.caixa.read(cx).vendendo()),
        "a venda no ar"
    );
    let mut outra = c.config.clone();
    outra.notas.pasta = (c._pasta.caminho().join("notas-novas"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&outra.notas.pasta).unwrap();
    configurar(cx, &c, &outra);
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoCaixa::Offline { .. }), "{d:?}");
    cx.update(|cx| {
        let k = c.caixa.read(cx);
        assert_eq!(k.config_do_desfecho.notas.pasta, c.config.notas.pasta);
        assert_eq!(k.config.notas.pasta, outra.notas.pasta);
    });
}

/// A leitura que comecou antes da troca de empresa chega depois dela: os produtos, o regime e as notas por transmitir sao da outra, e
/// nao entram no Caixa de agora. A nota a corrigir tambem nao.
#[gpui_kit::test]
fn a_leitura_da_empresa_de_antes_nao_entra_no_caixa_de_agora(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Fora, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    tecla(cx, &c, "ctrl-enter");
    let d = esperar_o_desfecho(cx, &c);
    let chave = d.chave().unwrap().to_string();
    let mut b = c.config.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = (c._pasta.caminho().join("empresa-b"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&b.notas.pasta).unwrap();
    for trocou in [true, false] {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                k.config = c.config.clone();
                k.erro = None;
                k.reler_o_cadastro(cx);
                k.atualizar_o_contexto(cx);
                k.recarregar_pendentes(cx);
                k.corrigir_a_recusada(chave.clone(), window, cx);
                k.cadastro.produtos.clear();
                k.pendentes.clear();
                k.contexto.numero_provisorio = 777;
                if trocou {
                    k.config = b.clone();
                }
            });
        })
        .unwrap();
        let caixa = c.caixa.clone();
        if !trocou {
            esperar_ate(cx, "a leitura desta", move |cx| {
                cx.update(|cx| {
                    let k = caixa.read(cx);
                    !k.cadastro.produtos.is_empty()
                        && !k.pendentes.is_empty()
                        && k.contexto.numero_provisorio != 777
                })
            });
            continue;
        }
        esperar_ate(cx, "o motivo", move |cx| {
            cx.update(|cx| (caixa.read(cx).erro.as_ref()).is_some_and(|e| e.contains("mudou")))
        });
        for _ in 0..20 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                assert!(k.cadastro.produtos.is_empty() && k.pendentes.is_empty());
                assert_eq!(k.contexto.numero_provisorio, 777);
                // a nota da ultima venda e' da outra: retomar aqui nao a acharia
                k.erro = None;
                k.retomar_do_desfecho(window, cx);
                assert!((k.erro.as_ref()).is_some_and(|e| e.contains("pasta de notas de antes")));
                // o cupom dela, sim: o arquivo sai da pasta da venda
                k.abrir_o_cupom(cx);
                k.salvar_escpos(cx);
            });
        })
        .unwrap();
        let abridor = c.abridor.clone();
        esperar_ate(cx, "o cupom e o da impressora", move |_| {
            abridor.pedidos().len() == 2
        });
        assert_eq!(cx.update(|cx| c.caixa.read(cx).erro.clone()), None);
    }
}

/// A mesma empresa mudou a pasta de lugar depois da venda: a nota foi junto, e o aviso, o cupom e o Retomar a acham la'.
#[gpui_kit::test]
fn a_pasta_que_muda_de_lugar_leva_a_nota_da_ultima_venda(cx: &mut TestAppContext) {
    let c = cenario(cx, "", RoteiroNfce::Fora, false, false);
    mostrar_o_caixa(cx, &c);
    vender_dois_cafes_com_cinquenta(cx, &c);
    tecla(cx, &c, "ctrl-enter");
    let d = esperar_o_desfecho(cx, &c);
    let chave = d.chave().unwrap().to_string();
    // na mesma pasta valem as opcoes de agora, e nao as de quando vendeu
    let mut opcao = c.config.clone();
    opcao.emitente.nome.push_str(" Filial");
    let usada = (c.servicos).config_da_nota_nfce(opcao.clone(), c.config.clone(), &chave);
    assert_eq!(usada.unwrap().emitente.nome, opcao.emitente.nome);

    let nova = c._pasta.caminho().join("notas-de-lugar-novo");
    std::fs::rename(c.config.notas.pasta.trim(), &nova).unwrap();
    let mut mudou = c.config.clone();
    mudou.notas.pasta = nova.to_string_lossy().into_owned();
    configurar(cx, &c, &mudou);
    let caixa = c.caixa.clone();
    esperar_ate(cx, "as notas por transmitir", move |cx| {
        cx.update(|cx| caixa.read(cx).pendentes_lidos)
    });
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.caixa.update(cx, |k, cx| {
            k.abrir_o_cupom(cx);
            k.salvar_escpos(cx);
            k.retomar_do_desfecho(window, cx);
        });
    })
    .unwrap();
    let abridor = c.abridor.clone();
    esperar_ate(cx, "o cupom e o da impressora", move |_| {
        abridor.pedidos().len() == 2
    });
    assert_eq!(cx.update(|cx| c.caixa.read(cx).erro.clone()), None);
    assert!(!c.notas.exists(), "a pasta velha nao volta vazia");

    // a lista da pasta nova nao se le agora: a tela diz isso, e a pasta velha continua sem voltar
    let lista = nova.join("nfce").join("indice.json");
    let boa = std::fs::read(&lista).unwrap();
    std::fs::write(&lista, "{estragado").unwrap();
    cx.update(|cx| c.caixa.update(cx, |k, cx| k.abrir_o_cupom(cx)));
    let caixa = c.caixa.clone();
    esperar_ate(cx, "o motivo", move |cx| {
        cx.update(|cx| caixa.read(cx).erro.is_some())
    });
    let erro = cx.update(|cx| c.caixa.read(cx).erro.clone()).unwrap();
    assert_eq!(erro, crate::servicos::ErroTela::LeituraDaPasta.texto());
    assert!(!c.notas.exists());
    std::fs::write(&lista, boa).unwrap();

    // Retomar com a lista por ler, e com ela lida e sem a nota: nao abre sobre a pasta errada
    for (lidos, espera) in [
        (false, "ainda não foram lidas"),
        (true, "pasta de notas de antes"),
    ] {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.caixa.update(cx, |k, cx| {
                k.erro = None;
                k.pendentes.clear();
                k.pendentes_lidos = lidos;
                k.retomar_do_desfecho(window, cx);
                assert!((k.erro.as_ref()).is_some_and(|e| e.contains(espera)));
            });
        })
        .unwrap();
    }
}
