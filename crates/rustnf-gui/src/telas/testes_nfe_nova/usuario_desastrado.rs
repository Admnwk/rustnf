// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz de verdade: troca a empresa com a tela aberta, clica em outra coisa no meio, corrige o
//! documento. Cada teste afirma o certo, e falhava antes do conserto.

use super::*;
use gpui_kit::test::ClickOptions;

fn na_tela_de_produtos(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let p = c.produtos.clone();
    esperar_ate(cx, "os produtos", move |cx| {
        cx.update(|cx| p.read(cx).total() == 3)
    });
}

#[gpui_kit::test]
fn trocar_de_empresa_com_produto_aberto_nao_grava_na_outra(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    clicar(cx, &c, "produtos-novo");
    digitar(cx, &c, "produto-Codigo", "ZZ9");
    digitar(cx, &c, "produto-Descricao", "PRODUTO DA EMPRESA A");
    digitar(cx, &c, "produto-Ncm", "09012100");
    digitar(cx, &c, "produto-Valor", "10,00");
    let mut b = c.config.clone();
    b.notas.pasta = c
        ._pasta
        .caminho()
        .join("notas-da-empresa-B")
        .to_string_lossy()
        .into_owned();
    // a mesma empresa so' mudou a pasta: o produto aberto continua aberto
    cx.update(|cx| {
        c.produtos
            .update(cx, |p, cx| p.definir_config(b.clone(), true, cx))
    });
    cx.run_until_parked();
    assert!(existe(cx, &c, "produto-salvar"), "so' a pasta mudou");
    cx.update(|cx| {
        c.produtos
            .update(cx, |p, cx| p.definir_config(c.config.clone(), true, cx))
    });
    cx.run_until_parked();
    b.emitente.cnpj = "11222333000262".into();
    cx.update(|cx| {
        c.produtos
            .update(cx, |p, cx| p.definir_config(b.clone(), true, cx))
    });
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(300));
    cx.run_until_parked();
    if existe(cx, &c, "produto-salvar") {
        clicar(cx, &c, "produto-salvar");
        std::thread::sleep(Duration::from_millis(500));
        cx.run_until_parked();
    }
    let la: Vec<_> = c
        .servicos
        .ler_produtos(&b)
        .cadastro
        .produtos
        .iter()
        .map(|p| p.descricao.clone())
        .collect();
    assert!(
        !la.iter().any(|d| d.contains("EMPRESA A")),
        "foi parar no cadastro da empresa B: {la:?}"
    );
}

fn ate_os_produtos(cx: &mut TestAppContext, c: &Cenario) {
    mostrar_a_nova_nfe(cx, c);
    para_quem(cx, c);
    clicar(cx, c, "nfe-continuar");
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

fn quantos_itens(cx: &mut TestAppContext, c: &Cenario) -> usize {
    cx.update(|cx| c.nova.read(cx).dados.itens.len())
}

/// O segundo clique caia no botao da linha que subiu, e tirava outro produto.
#[gpui_kit::test]
fn clique_duplo_em_tirar_da_nota_tira_um_so(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_os_produtos(cx, &c);
    for _ in 0..3 {
        clicar(cx, &c, "nfe-adicionar-produto-0");
    }
    assert_eq!(quantos_itens(cx, &c), 3);
    clique_duplo(cx, &c, "nfe-remover-0");
    assert_eq!(quantos_itens(cx, &c), 2);
}

/// O segundo clique do clique duplo nao poe outro produto.
#[gpui_kit::test]
fn clique_duplo_no_produto_achado_poe_um_so(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_os_produtos(cx, &c);
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clique_duplo(cx, &c, "nfe-adicionar-produto-0");
    assert_eq!(quantos_itens(cx, &c), 1);
}

/// Apagar um produto nao fecha a edicao de outro, e abrir outro com a edicao aberta pergunta antes.
#[gpui_kit::test]
fn a_edicao_aberta_de_um_produto_nao_se_perde(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    clicar(cx, &c, "produto-editar-0");
    digitar(cx, &c, "produto-Valor", "77,70");
    clicar(cx, &c, "produto-editar-1");
    let valor = |cx: &mut TestAppContext| {
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("produto-Valor")
                .and_then(|e| e.value().map(str::to_string))
        })
        .unwrap()
    };
    assert_eq!(valor(cx).as_deref(), Some("77,70"));
    clicar(cx, &c, "cancel");
    clicar(cx, &c, "produto-apagar-2");
    clicar(cx, &c, "ok");
    let p = c.produtos.clone();
    esperar_ate(cx, "o produto apagado", move |cx| {
        cx.update(|cx| p.read(cx).total() == 2)
    });
    assert_eq!(valor(cx).as_deref(), Some("77,70"));
    // apagar o que esta' aberto fecha o formulario dele
    clicar(cx, &c, "produto-apagar-0");
    clicar(cx, &c, "ok");
    let p = c.produtos.clone();
    esperar_ate(cx, "o produto aberto apagado", move |cx| {
        cx.update(|cx| p.read(cx).total() == 1)
    });
    assert!(!existe(cx, &c, "produto-salvar"));
}

/// A releitura que falha avisa, e nao esvazia a lista como se o cadastro nao tivesse produto.
#[gpui_kit::test]
fn a_leitura_que_falha_nao_esvazia_os_produtos(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    let antes = cx.update(|cx| c.produtos.read(cx).total());
    assert!(antes > 0);
    let arquivo = std::path::Path::new(c.config.notas.pasta.trim())
        .join("cadastros")
        .join("produtos.json");
    std::fs::write(&arquivo, "{estragado").unwrap();
    cx.update(|cx| c.produtos.update(cx, |p, cx| p.recarregar(cx)));
    let p = c.produtos.clone();
    esperar_ate(cx, "o aviso da leitura", move |cx| {
        cx.update(|cx| p.read(cx).aviso_atual().is_some())
    });
    assert_eq!(cx.update(|cx| c.produtos.read(cx).total()), antes);
}

/// A venda sem nota volta ao assistente com tudo o que foi digitado.
#[gpui_kit::test]
fn a_venda_que_ficou_sem_nota_volta_com_os_produtos(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_os_produtos(cx, &c);
    clicar(cx, &c, "nfe-adicionar-produto-0");
    let desfecho = |d: DesfechoNfeEmissao, cx: &mut TestAppContext| {
        cx.update(|cx| {
            c.nova.update(cx, |n, cx| {
                n.fase = Fase::Desfecho(Box::new(d));
                cx.notify();
            });
        });
    };
    desfecho(
        DesfechoNfeEmissao::ConfiraNaLista {
            texto: "confira".into(),
            em_outra: false,
        },
        cx,
    );
    assert!(!existe(cx, &c, "nfe-voltar-a-venda"));
    desfecho(
        DesfechoNfeEmissao::NumeroJaUsado {
            texto: "numero ja usado".into(),
        },
        cx,
    );
    clicar(cx, &c, "nfe-voltar-a-venda");
    assert!(matches!(fase(cx, &c), Fase::Editando));
    assert_eq!(quantos_itens(cx, &c), 1);
}

/// O codigo digitado na nota que ja' e' de outro produto nao troca o do cadastro.
#[gpui_kit::test]
fn o_codigo_de_outro_produto_nao_e_trocado_pela_nota(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    let cadastro = c.servicos.ler_produtos(&c.config).cadastro;
    let existente = cadastro.produtos[0].clone();
    let mut item = existente.para_item();
    item.do_cadastro = false;
    item.guardar = true;
    item.valor = "99,00".into();
    // o mesmo produto digitado de novo atualiza o preco; outro nome ou outro NCM e' outro produto
    assert_eq!(cadastro.novos_da_nota(std::slice::from_ref(&item)).len(), 1);
    item.descricao = "ACUCAR CRISTAL".into();
    assert_eq!(
        cadastro.dono_do_codigo(&item).map(|p| &p.descricao),
        Some(&existente.descricao)
    );
    assert!(cadastro.novos_da_nota(&[item]).is_empty());
}

/// O botao "Corrigir e transmitir" do detalhe leva a nota recusada, com a chave dela, para a Nova NF-e.
#[gpui_kit::test]
fn o_botao_corrigir_e_transmitir_abre_a_correcao_da_mesma_nota(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::EpecRecusada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-verificar-sefaz");
    let nova = c.nova.clone();
    esperar_ate(cx, "a resposta da SEFAZ", move |cx| {
        cx.update(|cx| nova.read(cx).status.is_some())
    });
    digitar(
        cx,
        &c,
        "nfe-motivo-da-contingencia",
        "SEFAZ da UF fora do ar desde as nove horas",
    );
    clicar(cx, &c, "nfe-emitir-epec");
    let DesfechoNfeEmissao::EpecRegistrado { chave, .. } = esperar_o_desfecho(cx, &c) else {
        panic!("{:?}", desfecho(cx, &c))
    };
    NotasNfe::abrir(&c.notas)
        .unwrap()
        .anotar_recusa(&chave, "778 - Informado NCM inexistente")
        .unwrap();
    let lista = cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            r.ir_para(Tela::Notas, cx);
            r.escolher_notas(EscolhaDeNotas::Nfe, cx);
            r.nfe.update(cx, |n, cx| n.recarregar(cx));
            r.nfe.clone()
        })
    });
    let (l, alvo) = (lista.clone(), chave.clone());
    let janela = c.janela;
    esperar_ate(cx, "a nota na lista", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| {
            window.render_frame(cx);
            l.update(cx, |n, cx| {
                let i = (0..n.lista.quantas())
                    .find(|i| n.lista.linha(*i).is_some_and(|x| x.chave == alvo));
                if let Some(i) = i {
                    n.abrir(i, window, cx);
                }
                i.is_some()
            })
        })
        .unwrap()
    });
    esperar_ate(cx, "o detalhe da nota", move |cx| {
        cx.update(|cx| lista.read(cx).detalhe_pronto())
    });
    clicar(cx, &c, "nfe-corrigir-e-transmitir");
    let nova = c.nova.clone();
    esperar_ate(cx, "a correcao aberta", move |cx| {
        cx.update(|cx| {
            nova.read(cx)
                .dados
                .corrige
                .as_ref()
                .is_some_and(|x| x.chave == chave)
        })
    });
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::NovaNota);
}

/// O nome que a pessoa digitou fica quando ela corrige o documento; so' sai o que veio da NF-e anterior.
#[gpui_kit::test]
fn trocar_o_documento_nao_tira_o_nome_que_a_pessoa_digitou(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    assert!(esperar_o_desfecho(cx, &c).a_venda_tem_nota());
    clicar(cx, &c, "nfe-nova-nota-limpa");
    digitar(cx, &c, "nfe-Nome", "Nome que digitei");
    digitar(cx, &c, "nfe-Documento", "52998224725");
    let nova = c.nova.clone();
    esperar_ate(cx, "o cliente da pasta", move |cx| {
        cx.update(|cx| !nova.read(cx).dados.logradouro.is_empty())
    });
    digitar(cx, &c, "nfe-Documento", "11222333000181");
    cx.run_until_parked();
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert_eq!(
            (d.nome.as_str(), d.logradouro.as_str()),
            ("Nome que digitei", "")
        );
    });
}

/// O rascunho que voltou com o CPF pela metade: terminar de digita-lo nao e' trocar de cliente.
#[gpui_kit::test]
fn completar_o_cpf_do_rascunho_nao_apaga_o_cliente(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            let mut d = n.dados.clone();
            d.documento = "529982".into();
            d.nome = "Cliente do rascunho".into();
            d.logradouro = "Rua que digitei".into();
            n.aplicar_dados(d, window, cx);
        });
    })
    .unwrap();
    digitar(cx, &c, "nfe-Documento", "52998224725");
    cx.run_until_parked();
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert_eq!(
            (d.nome.as_str(), d.logradouro.as_str()),
            ("Cliente do rascunho", "Rua que digitei")
        );
    });
}

/// O rascunho que ja' foi gravado nao se grava de novo ao fechar: outra janela pode ter posto o dela na mesma pasta. O que foi
/// digitado no ultimo instante, sim.
#[gpui_kit::test]
fn fechar_a_janela_so_grava_o_rascunho_que_falta(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    mostrar_a_nova_nfe(cx, &c);
    let na_pasta = || c.servicos.ler_rascunho_nfe(&c.config).map(|r| r.dados.nome);
    let fechar = |cx: &mut TestAppContext| {
        let pode = cx
            .update_window(c.janela.into(), |_, window, cx| {
                c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
            })
            .unwrap();
        assert!(pode);
    };
    digitar(cx, &c, "nfe-Nome", "Maria de Teste");
    cx.executor().advance_clock(Duration::from_millis(900));
    let nova = c.nova.clone();
    esperar_ate(cx, "o rascunho gravado", move |cx| {
        cx.update(|cx| !nova.read(cx).rascunho_por_gravar())
    });
    assert_eq!(na_pasta().as_deref(), Some("Maria de Teste"));
    let mut da_outra = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    da_outra.dados.nome = "Cliente da outra janela".into();
    c.servicos
        .gravar_rascunho_nfe(&c.config, &da_outra)
        .unwrap();
    fechar(cx);
    assert_eq!(na_pasta().as_deref(), Some("Cliente da outra janela"));
    digitar(cx, &c, "nfe-Nome", "Digitado agora");
    fechar(cx);
    assert!(na_pasta().unwrap().contains("Digitado agora"));
}

fn a_empresa(c: &Cenario, cnpj: &str, pasta: &str) -> Config {
    let mut k = c.config.clone();
    k.emitente.cnpj = cnpj.into();
    k.notas.pasta = (c._pasta.caminho().join(pasta))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&k.notas.pasta).unwrap();
    k
}

/// O rascunho da empresa por onde so' se passou nao entra no formulario da que ficou.
#[gpui_kit::test]
fn o_rascunho_da_empresa_do_meio_nao_vai_para_a_ultima(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    let d = a_empresa(&c, "12ABC34501DE35", "empresa-c");
    digitar(cx, &c, "nfe-Nome", "Cliente da B");
    cx.executor().advance_clock(Duration::from_millis(900));
    let nova = c.nova.clone();
    esperar_ate(cx, "o rascunho gravado", move |cx| {
        cx.update(|cx| !nova.read(cx).rascunho_por_gravar())
    });
    let rascunho = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    c.servicos.gravar_rascunho_nfe(&b, &rascunho).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(b.clone(), true, window, cx);
            n.definir_config(d.clone(), true, window, cx);
        });
    })
    .unwrap();
    for _ in 0..15 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert_eq!(n.config.notas.pasta, d.notas.pasta);
        assert_eq!(n.dados.nome, "");
    });
}

/// A recusa que chega depois de trocarem de empresa continua na tela, e diz de quem e', mesmo com um rascunho na outra.
#[gpui_kit::test]
fn a_troca_de_empresa_nao_apaga_a_recusa_que_chegou(cx: &mut TestAppContext) {
    for com_rascunho in [false, true] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        mostrar_a_nova_nfe(cx, &c);
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        digitar(cx, &c, "nfe-Nome", "Cliente");
        if com_rascunho {
            cx.executor().advance_clock(Duration::from_millis(900));
            let nova = c.nova.clone();
            esperar_ate(cx, "o rascunho gravado", move |cx| {
                cx.update(|cx| !nova.read(cx).rascunho_por_gravar())
            });
            let mut r = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
            r.dados.nome = "Cliente da B".into();
            c.servicos.gravar_rascunho_nfe(&b, &r).unwrap();
        }
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.rejeicao = Some(DesfechoNfeEmissao::EpecRecusado {
                    texto: "recusado".into(),
                });
                n.config_que_espera = Some((b.clone(), true));
                n.trocar_com_a_resposta_na_tela(window, cx);
            });
        })
        .unwrap();
        for _ in 0..15 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        cx.update(|cx| {
            let n = c.nova.read(cx);
            let nome = if com_rascunho { "Cliente da B" } else { "" };
            assert_eq!(n.dados.nome, nome);
            assert!(matches!(
                n.rejeicao,
                Some(DesfechoNfeEmissao::EpecRecusado { .. })
            ));
        });
        assert!(existe(cx, &c, "nfe-resposta-da-outra-empresa"));
        clicar(cx, &c, "nfe-fechar-rejeicao");
        assert!(!existe(cx, &c, "nfe-resposta-da-outra-empresa"));
    }
}

/// Guardar outra vez o produto novo sem codigo troca o que acabou de ser gravado, e nao outro de mesmo nome.
#[gpui_kit::test]
fn seguir_digitando_no_produto_novo_nao_troca_outro_de_mesmo_nome(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    let mut antigo = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
    antigo.codigo = "001".into();
    antigo.descricao = "BROA".into();
    antigo.valor = "1,00".into();
    (c.servicos.guardar_produtos(&c.config, vec![antigo])).unwrap();
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let p = c.produtos.clone();
    esperar_ate(cx, "os produtos", move |cx| {
        cx.update(|cx| p.read(cx).total() == 4)
    });
    clicar(cx, &c, "produtos-novo");
    digitar(cx, &c, "produto-Descricao", "BROA");
    digitar(cx, &c, "produto-Ncm", "09012100");
    digitar(cx, &c, "produto-Valor", "10,00");
    // guarda e segue digitando antes de a gravacao terminar
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("produto-salvar", cx);
        window.click("produto-Valor", cx);
        window.press("ctrl-a", cx);
        window.input("12,00", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let p = c.produtos.clone();
    esperar_ate(cx, "o produto gravado", move |cx| {
        cx.update(|cx| p.read(cx).total() == 5)
    });
    clicar(cx, &c, "produto-salvar");
    let na_pasta = || {
        let mut v: Vec<_> = (c.servicos.ler_produtos(&c.config).cadastro.produtos)
            .into_iter()
            .filter(|p| p.descricao == "BROA")
            .map(|p| (p.codigo == "001", p.valor))
            .collect();
        v.sort();
        v
    };
    for _ in 0..50 {
        cx.run_until_parked();
        if na_pasta()[0].1 == "12,00" {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        na_pasta(),
        [(false, "12,00".to_string()), (true, "1,00".to_string())]
    );
}

/// O produto do cadastro com o codigo trocado para o de outro, ou digitado com outra caixa, nao toma o lugar do outro.
#[gpui_kit::test]
fn trocar_o_codigo_na_nota_nao_troca_outro_produto(cx: &mut TestAppContext) {
    use crate::modelo::nfe_campos::CampoItem;
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    let cadastro = c.servicos.ler_produtos(&c.config).cadastro;
    let (a, b) = (&cadastro.produtos[0], &cadastro.produtos[1]);
    let mut item = a.para_item();
    item.guardar = true;
    cadastro.definir_na_nota(&mut item, CampoItem::Codigo, &b.codigo);
    assert_eq!(
        cadastro.dono_do_codigo(&item).map(|p| &p.codigo),
        Some(&b.codigo)
    );
    assert!(cadastro
        .novos_da_nota(std::slice::from_ref(&item))
        .is_empty());
    cadastro.definir_na_nota(&mut item, CampoItem::Codigo, &b.codigo.to_lowercase());
    assert!(cadastro.novos_da_nota(&[item]).is_empty());
}

/// A configuracao da empresa nova chega pela metade e depois inteira: o aviso do produto que nao foi guardado nao se perde.
#[gpui_kit::test]
fn o_aviso_do_produto_nao_guardado_sobrevive_a_config_pela_metade(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    clicar(cx, &c, "produtos-novo");
    digitar(cx, &c, "produto-Descricao", "PRODUTO DA EMPRESA A");
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    for pronta in [false, true] {
        cx.update(|cx| {
            c.produtos
                .update(cx, |p, cx| p.definir_config(b.clone(), pronta, cx))
        });
        cx.run_until_parked();
    }
    let p = c.produtos.clone();
    esperar_ate(cx, "o aviso", move |cx| {
        cx.update(|cx| {
            p.read(cx)
                .aviso_na_tela()
                .is_some_and(|a| a.contains("não foi guardado"))
        })
    });
}

/// A pasta da empresa de antes deixa de gravar: um diretorio no lugar do arquivo do rascunho.
fn estragar_o_rascunho(c: &Cenario) -> std::path::PathBuf {
    let arquivo = c.notas.join(crate::modelo::nfe_rascunho::ARQUIVO);
    if arquivo.exists() {
        std::fs::remove_file(&arquivo).unwrap();
    }
    std::fs::create_dir_all(arquivo.join("x")).unwrap();
    arquivo
}

/// Sem guardar o que esta' na tela, a troca de empresa espera: a venda de uma nao sai pela outra, e a pessoa escolhe.
#[gpui_kit::test]
fn sem_guardar_o_rascunho_a_troca_de_empresa_espera_a_pessoa(cx: &mut TestAppContext) {
    for guardar in [true, false] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        mostrar_a_nova_nfe(cx, &c);
        digitar(cx, &c, "nfe-Nome", "Cliente da A");
        let arquivo = estragar_o_rascunho(&c);
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova
                .update(cx, |n, cx| n.definir_config(b.clone(), true, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert!(existe(cx, &c, "nfe-troca-presa"));
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert_eq!(n.config.emitente.cnpj, c.config.emitente.cnpj);
            assert_eq!(n.dados.nome, "Cliente da A");
            assert!(!n.pode_enviar() && !n.pode_epec(cx));
        });
        std::fs::remove_dir_all(&arquivo).unwrap();
        if guardar {
            clicar(cx, &c, "nfe-troca-tentar");
        } else {
            // um rascunho de antes, ja' gravado: descartar tira ele tambem
            let velho = crate::modelo::nfe_rascunho::Rascunho {
                dados: cx.update(|cx| c.nova.read(cx).dados.clone()),
                passo: cx.update(|cx| c.nova.read(cx).passo),
                enviada: false,
            };
            c.servicos.gravar_rascunho_nfe(&c.config, &velho).unwrap();
            clicar(cx, &c, "nfe-troca-descartar");
            let (servicos, a) = (Arc::clone(&c.servicos), c.config.clone());
            esperar_ate(cx, "o rascunho descartado", move |_| {
                servicos.ler_rascunho_nfe(&a).is_none()
            });
        }
        cx.run_until_parked();
        assert!(!existe(cx, &c, "nfe-troca-presa"));
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert_eq!(n.config.emitente.cnpj, b.emitente.cnpj);
            assert_eq!(n.dados.nome, "");
        });
        assert_eq!(c.servicos.ler_rascunho_nfe(&c.config).is_some(), guardar);
        assert!(c.servicos.ler_rascunho_nfe(&b).is_none());
    }
}

/// Esvaziada a' mao com a troca presa, "Tentar guardar de novo" nao deixa para tras o rascunho gravado antes.
#[gpui_kit::test]
fn esvaziar_e_trocar_leva_o_rascunho_velho(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let velho = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    digitar(cx, &c, "nfe-Nome", "Cliente da A");
    let arquivo = estragar_o_rascunho(&c);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(b.clone(), true, window, cx);
            std::fs::remove_dir_all(&arquivo).unwrap();
            c.servicos.gravar_rascunho_nfe(&c.config, &velho).unwrap();
            let vazia = crate::modelo::nfe_nova::DadosNfe {
                venda: velho.dados.venda.clone(),
                ..Default::default()
            };
            n.aplicar_dados(vazia, window, cx);
            n.mudou(cx);
            n.guardar_e_trocar(window, cx);
            assert_eq!(n.config.emitente.cnpj, b.emitente.cnpj);
        });
    })
    .unwrap();
    assert!(c.servicos.ler_rascunho_nfe(&c.config).is_none());
}

fn fecha(cx: &mut TestAppContext, c: &Cenario) -> bool {
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
    })
    .unwrap()
}

fn configurar(cx: &mut TestAppContext, c: &Cenario, config: &Config) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(config.clone(), true, window, cx)
        });
    })
    .unwrap();
}

/// Uma venda digitada, ja' no rascunho da pasta.
fn venda_gravada(cx: &mut TestAppContext, c: &Cenario) {
    mostrar_a_nova_nfe(cx, c);
    digitar(cx, c, "nfe-Nome", "Maria de Teste");
    cx.executor().advance_clock(Duration::from_millis(900));
    let nova = c.nova.clone();
    esperar_ate(cx, "o rascunho gravado", move |cx| {
        cx.update(|cx| !nova.read(cx).rascunho_por_gravar())
    });
    assert!(c.servicos.ler_rascunho_nfe(&c.config).is_some());
}

/// Apagou os campos e fechou, ou trocou de empresa, antes da pausa da gravacao: a venda de antes nao volta.
#[gpui_kit::test]
fn a_venda_esvaziada_no_ultimo_instante_nao_volta(cx: &mut TestAppContext) {
    for troca in [false, true] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        venda_gravada(cx, &c);
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        let da_b = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
        c.servicos.gravar_rascunho_nfe(&b, &da_b).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.aplicar_dados(Default::default(), window, cx);
                n.mudou(cx);
            });
        })
        .unwrap();
        if troca {
            configurar(cx, &c, &b);
        }
        assert!(fecha(cx, &c));
        assert!(c.servicos.ler_rascunho_nfe(&c.config).is_none());
        // fechar logo depois da troca nao apaga o rascunho que a empresa nova tinha
        assert!(c.servicos.ler_rascunho_nfe(&b).is_some());
    }
}

/// A mesma empresa mudou so' a pasta: a venda digitada vai para a nova, sem passar por cima do que ela ja' tem.
#[gpui_kit::test]
fn a_venda_digitada_vai_para_a_pasta_nova(cx: &mut TestAppContext) {
    for ocupada in [false, true] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        venda_gravada(cx, &c);
        let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
        if ocupada {
            let mut dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
            dela.dados.nome = "Da pasta nova".into();
            dela.dados.venda = "outra-venda".into();
            c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
        }
        configurar(cx, &c, &nova);
        // com outro rascunho la', o da tela nao passa por cima, e fechar o perderia: pergunta
        assert_eq!(fecha(cx, &c), !ocupada);
        let nome = (c.servicos.ler_rascunho_nfe(&nova)).map(|r| r.dados.nome);
        let esperado = if ocupada {
            "Da pasta nova"
        } else {
            "Maria de Teste"
        };
        assert_eq!(nome.as_deref(), Some(esperado));
    }
}

/// A pasta que nao grava: fechar pergunta antes, e liberada a pasta a venda vai para ela.
#[gpui_kit::test]
fn fechar_com_a_pasta_sem_gravar_pergunta_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    digitar(cx, &c, "nfe-Nome", "Digitado agora");
    let arquivo = estragar_o_rascunho(&c);
    assert!(!fecha(cx, &c), "fechou sem dizer que a venda se perde");
    assert!(existe(cx, &c, "dialog"));
    clicar(cx, &c, "cancel");
    std::fs::remove_dir_all(&arquivo).unwrap();
    assert!(fecha(cx, &c));
    assert!(c.servicos.ler_rascunho_nfe(&c.config).is_some());
}

/// O aviso do que nao veio da nota de modelo continua depois de reabrir a janela.
#[gpui_kit::test]
fn o_aviso_do_modelo_volta_com_o_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            let modelo = crate::modelo::nfe_modelo::ModeloNfe {
                dados: crate::modelo::nfe_nova::DadosNfe {
                    nome: "Do modelo".into(),
                    ..Default::default()
                },
                avisos: vec!["O frete não veio.".into()],
            };
            n.usar_modelo(modelo, false, window, cx);
        });
    })
    .unwrap();
    configurar(cx, &c, &b);
    cx.run_until_parked();
    assert!(!existe(cx, &c, "nfe-aviso-do-modelo"));
    configurar(cx, &c, &c.config);
    let nova = c.nova.clone();
    esperar_ate(cx, "o rascunho de volta", move |cx| {
        cx.update(|cx| nova.read(cx).dados.nome == "Do modelo")
    });
    assert!(existe(cx, &c, "nfe-aviso-do-modelo"));
}

/// Esvaziou a venda e mudou so' a pasta: sai o rascunho da pasta de antes, e o da nova, que ninguem viu, fica.
#[gpui_kit::test]
fn a_venda_esvaziada_nao_apaga_o_rascunho_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
    let dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.aplicar_dados(Default::default(), window, cx);
            n.mudou(cx);
        });
    })
    .unwrap();
    configurar(cx, &c, &nova);
    assert!(fecha(cx, &c));
    assert!(c.servicos.ler_rascunho_nfe(&c.config).is_none());
    assert!(c.servicos.ler_rascunho_nfe(&nova).is_some());
}

/// Mudou a pasta para uma com outro rascunho, e so' foi a outro passo: isso nao passa por cima dele.
#[gpui_kit::test]
fn mudar_de_passo_nao_passa_por_cima_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
    let mut dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    dela.dados.nome = "Da pasta nova".into();
    dela.dados.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
    configurar(cx, &c, &nova);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.ir_para_o_passo(crate::modelo::nfe_nova::PassoNfe::OQueVendeu, window, cx);
        });
    })
    .unwrap();
    assert!(!fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_nfe(&nova), Some(dela));
}

/// Limpar com a pasta nova ja' ocupada por outra venda: ela nao se apaga, e e' a que a tela abre.
#[gpui_kit::test]
fn limpar_com_a_pasta_ocupada_abre_a_outra_venda(cx: &mut TestAppContext) {
    // a de outra venda, e a versao desta que outra janela gravou
    for de_outra in [true, false] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        venda_gravada(cx, &c);
        let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
        let mut dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
        dela.dados.nome = "Da pasta nova".into();
        if de_outra {
            dela.dados.venda = "outra-venda".into();
        }
        c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| n.limpar(window, cx));
        })
        .unwrap();
        let tela = c.nova.clone();
        esperar_ate(cx, "a outra venda", move |cx| {
            cx.update(|cx| tela.read(cx).dados.nome == "Da pasta nova")
        });
        assert!(fecha(cx, &c));
        assert_eq!(c.servicos.ler_rascunho_nfe(&nova), Some(dela));
    }
}

/// "Abrir o da pasta" com a pasta lenta, e a pessoa seguiu mexendo: o que ela fez depois do clique fica. Sem mexer, abre.
#[gpui_kit::test]
fn abrir_o_da_pasta_nao_leva_o_que_se_fez_depois_do_clique(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    for mexeu in [true, false] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        venda_gravada(cx, &c);
        let mut la = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
        la.dados.nome = "Da pasta".into();
        c.servicos.gravar_rascunho_nfe(&c.config, &la).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.abrir_o_da_pasta(window, cx);
                // o segundo clique nao le de novo
                n.abrir_o_da_pasta(window, cx);
                if mexeu {
                    n.dados.nome = "Digitado depois".into();
                    n.mudou(cx);
                }
            });
        })
        .unwrap();
        for _ in 0..15 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        let nome = cx.update(|cx| c.nova.read(cx).dados.nome.clone());
        assert_eq!(nome, if mexeu { "Digitado depois" } else { "Da pasta" });
        // so' se avisa quando ele nao abriu
        let avisos = cx
            .update_window(c.janela.into(), |_, window, cx| {
                window.notifications(cx).len()
            })
            .unwrap();
        assert_eq!(avisos, usize::from(mexeu));
    }
}

/// A gravacao passou do prazo e terminou depois: a seguinte nao toma o rascunho da propria tela pelo de outra janela.
#[gpui_kit::test]
fn a_gravacao_que_demorou_nao_parece_de_outra_janela(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    digitar(cx, &c, "nfe-Nome", "Maria de Teste");
    let guardar = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            (c.nova).update(cx, |n, _| (n.guardar_o_rascunho_agora(), n.pasta_ocupada()))
        })
    };
    let trava = cx.update(|cx| Arc::clone(&c.nova.read(cx).rascunho_gravado));
    let presa = trava.lock().unwrap();
    assert_eq!(guardar(cx), (false, false));
    drop(presa);
    let (s2, c2) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "a gravacao atrasada", move |_| {
        s2.ler_rascunho_nfe(&c2).is_some()
    });
    digitar(cx, &c, "nfe-Nome", "Maria da Silva");
    assert_eq!(guardar(cx), (true, false));
    let nome = (c.servicos.ler_rascunho_nfe(&c.config)).map(|r| r.dados.nome);
    assert_eq!(nome.as_deref(), Some("Maria da Silva"));
}

/// A pasta nova com outra venda, e ela ainda nao lida: o que se digita logo depois de limpar nao passa por cima, e a pessoa escolhe.
#[gpui_kit::test]
fn digitar_antes_de_ver_a_outra_venda_nao_passa_por_cima(cx: &mut TestAppContext) {
    for ficar in [true, false] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        venda_gravada(cx, &c);
        let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
        let mut dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
        dela.dados.nome = "Da pasta nova".into();
        dela.dados.venda = "outra-venda".into();
        c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.limpar(window, cx);
                n.dados.nome = "Digitado antes".into();
                n.mudou(cx);
            });
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(900));
        let tela = c.nova.clone();
        esperar_ate(cx, "a pasta ocupada", move |cx| {
            cx.update(|cx| {
                let n = tela.read(cx);
                n.rascunho == crate::telas::nfe_nova::EstadoDoRascunho::Falhou && n.pasta_ocupada()
            })
        });
        assert_eq!(c.servicos.ler_rascunho_nfe(&nova).as_ref(), Some(&dela));
        let (id, nome) = if ficar {
            ("nfe-rascunho-ficar", "Digitado antes")
        } else {
            ("nfe-rascunho-abrir", "Da pasta nova")
        };
        clicar(cx, &c, id);
        let tela = c.nova.clone();
        esperar_ate(cx, "a escolha", move |cx| {
            cx.update(|cx| {
                let n = tela.read(cx);
                n.dados.nome == nome && !n.rascunho_por_gravar()
            })
        });
        assert!(fecha(cx, &c));
        let gravado = c.servicos.ler_rascunho_nfe(&nova).unwrap();
        assert_eq!(gravado.dados.nome, nome);
    }
}

/// Esvaziou a' mao com outra venda na pasta nova: ela aparece na tela.
#[gpui_kit::test]
fn esvaziar_a_mao_abre_a_outra_venda(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
    let mut dela = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    dela.dados.nome = "Da pasta nova".into();
    dela.dados.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_nfe(&nova, &dela).unwrap();
    configurar(cx, &c, &nova);
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nfe-Nome", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(900));
    let (janela, tela) = (c.janela, c.nova.clone());
    esperar_ate(cx, "a outra venda", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.update(|cx| tela.read(cx).dados.nome == "Da pasta nova")
    });
    assert!(fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_nfe(&nova), Some(dela));
}

/// A pasta nova tem a MESMA venda, mudada por outra janela: a da tela nao passa por cima sem a pessoa mandar.
#[gpui_kit::test]
fn a_mesma_venda_mais_nova_na_pasta_nao_se_perde(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let nova = a_empresa(&c, &c.config.emitente.cnpj, "pasta-nova");
    let mut la = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    la.dados.nome = "Escrito na outra janela".into();
    c.servicos.gravar_rascunho_nfe(&nova, &la).unwrap();
    configurar(cx, &c, &nova);
    assert!(!fecha(cx, &c));
    assert_eq!(c.servicos.ler_rascunho_nfe(&nova), Some(la));
}

/// A SEFAZ disse que o numero ja' era de outra nota, e a pessoa voltou a' venda: o rascunho perde a marca de enviada, e a janela reaberta
/// nao diz que a nota pode ter saido.
#[gpui_kit::test]
fn voltar_a_venda_tira_a_marca_de_enviada_do_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    venda_gravada(cx, &c);
    let mut marcado = c.servicos.ler_rascunho_nfe(&c.config).unwrap();
    marcado.enviada = true;
    c.servicos.gravar_rascunho_nfe(&c.config, &marcado).unwrap();
    cx.update(|cx| {
        c.nova.update(cx, |n, cx| {
            let d = DesfechoNfeEmissao::NumeroJaUsado {
                texto: "numero ja usado".into(),
            };
            n.terminou_no_ensaio(d, cx);
        });
    });
    clicar(cx, &c, "nfe-voltar-a-venda");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o rascunho sem a marca", move |_| {
        servicos
            .ler_rascunho_nfe(&config)
            .is_some_and(|r| !r.enviada)
    });
}

/// A pasta fica com o rascunho de outra venda, que a tela ainda nao mostrou: mudou a pasta e voltou, e outra janela gravou no meio.
fn outra_venda_na_pasta(
    cx: &mut TestAppContext,
    c: &Cenario,
) -> crate::modelo::nfe_rascunho::Rascunho {
    let mut dela = crate::modelo::nfe_rascunho::Rascunho {
        dados: cx.update(|cx| c.nova.read(cx).dados.clone()),
        passo: cx.update(|cx| c.nova.read(cx).passo),
        enviada: false,
    };
    dela.dados.nome = "De outra venda".into();
    dela.dados.venda = "outra-venda".into();
    c.servicos.gravar_rascunho_nfe(&c.config, &dela).unwrap();
    let fora = a_empresa(c, &c.config.emitente.cnpj, "pasta-de-passagem");
    configurar(cx, c, &fora);
    configurar(cx, c, &c.config);
    cx.run_until_parked();
    dela
}

/// Emitir com o rascunho de outra venda na pasta nao passa por cima dele: nada sai ate' a pessoa escolher com qual ficar.
#[gpui_kit::test]
fn emitir_nao_passa_por_cima_da_outra_venda(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    let dela = outra_venda_na_pasta(cx, &c);
    esperar_a_conferencia(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let tela = c.nova.clone();
    esperar_ate(cx, "o pedido de escolher", move |cx| {
        cx.update(|cx| {
            let n = tela.read(cx);
            matches!(n.fase, Fase::Editando) && n.pasta_ocupada()
        })
    });
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
    assert_eq!(c.servicos.ler_rascunho_nfe(&c.config), Some(dela));
    clicar(cx, &c, "nfe-rascunho-ficar");
    let tela = c.nova.clone();
    esperar_ate(cx, "a escolha", move |cx| {
        cx.update(|cx| !tela.read(cx).rascunho_por_gravar())
    });
    esperar_a_conferencia(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    assert!(esperar_o_desfecho(cx, &c).a_venda_tem_nota());
    assert_eq!(c.transporte.chamadas_de(AUT), 1);
}

/// A contingencia no lugar da nota parada tambem espera: a tela diz o que vai acontecer, e so' o segundo clique emite.
#[gpui_kit::test]
fn a_contingencia_nao_passa_por_cima_da_outra_venda_sem_avisar(cx: &mut TestAppContext) {
    let (c, _) = nota_parada(cx);
    let dela = outra_venda_na_pasta(cx, &c);
    digitar(
        cx,
        &c,
        "nfe-motivo-da-contingencia",
        "SEFAZ da UF fora do ar desde as nove horas",
    );
    clicar(cx, &c, "nfe-epec-no-lugar");
    let tela = c.nova.clone();
    esperar_ate(cx, "o aviso", move |cx| {
        cx.update(|cx| {
            let n = tela.read(cx);
            matches!(n.fase, Fase::Desfecho(_)) && n.nao_saiu.is_some()
        })
    });
    assert!(existe(cx, &c, "nfe-nao-saiu"));
    // o mesmo aviso vale para o rascunho que nao se le: a frase nao afirma de quem ele e'
    let aviso = cx.update(|cx| c.nova.read(cx).nao_saiu.clone()).unwrap();
    assert!(aviso.contains("não pôde ser lido") && !aviso.contains("de outra venda"));
    assert_eq!(c.transporte.chamadas_de(EVT), 0);
    assert_eq!(c.servicos.ler_rascunho_nfe(&c.config), Some(dela));
    clicar(cx, &c, "nfe-epec-no-lugar");
    let tela = c.nova.clone();
    esperar_ate(cx, "o EPEC registrado", move |cx| {
        cx.update(|cx| {
            matches!(&tela.read(cx).fase, Fase::Desfecho(d)
                if matches!(**d, DesfechoNfeEmissao::EpecRegistrado { .. }))
        })
    });
    assert_eq!(c.transporte.chamadas_de(EVT), 1);
}

/// Avisada de que a contingencia passaria por cima do outro rascunho, a pessoa desiste e retoma: a nota sai autorizada, e o rascunho da
/// outra venda continua na pasta.
#[gpui_kit::test]
fn desistir_da_contingencia_e_retomar_deixa_o_outro_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::SemResposta, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoNfeEmissao::SemResposta { .. }), "{d:?}");
    let dela = outra_venda_na_pasta(cx, &c);
    digitar(
        cx,
        &c,
        "nfe-motivo-da-contingencia",
        "SEFAZ da UF fora do ar desde as nove horas",
    );
    clicar(cx, &c, "nfe-epec-no-lugar");
    let tela = c.nova.clone();
    esperar_ate(cx, "o aviso", move |cx| {
        cx.update(|cx| tela.read(cx).nao_saiu.is_some())
    });
    // a retomada so' consulta a nota depois de 1 segundo na pasta (o minimo da biblioteca)
    std::thread::sleep(Duration::from_millis(1300));
    clicar(cx, &c, "nfe-retomar");
    let tela = c.nova.clone();
    esperar_ate(cx, "a nota autorizada pela retomada", move |cx| {
        cx.update(|cx| {
            matches!(&tela.read(cx).fase, Fase::Desfecho(d)
                if matches!(**d, DesfechoNfeEmissao::Autorizada { .. }))
        })
    });
    cx.run_until_parked();
    assert_eq!(c.servicos.ler_rascunho_nfe(&c.config), Some(dela));
}

/// Com o nome e o endereco ja' digitados, a pasta so' completa as respostas do cliente: trocado o documento, elas saem.
#[gpui_kit::test]
fn trocar_o_documento_tira_as_respostas_do_cliente_de_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    assert!(esperar_o_desfecho(cx, &c).a_venda_tem_nota());
    clicar(cx, &c, "nfe-nova-nota-limpa");
    for (campo, texto) in [
        ("nfe-Nome", "Nome que digitei"),
        ("nfe-Logradouro", "Rua que digitei"),
        ("nfe-Numero", "7"),
        ("nfe-Bairro", "Centro"),
        ("nfe-CodMunicipio", "3550308"),
        ("nfe-Documento", "52998224725"),
    ] {
        digitar(cx, &c, campo, texto);
    }
    let nova = c.nova.clone();
    esperar_ate(cx, "as respostas da pasta", move |cx| {
        cx.update(|cx| nova.read(cx).dados.contribuinte.is_some())
    });
    digitar(cx, &c, "nfe-Documento", "11222333000181");
    cx.run_until_parked();
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert_eq!((d.consumo, d.contribuinte), (None, None));
        assert_eq!(
            (d.nome.as_str(), d.logradouro.as_str()),
            ("Nome que digitei", "Rua que digitei")
        );
    });
}

/// O produto gravou e a lista nao se releu: ele entra nela como ficou, e o que se digitou depois continua no formulario.
#[gpui_kit::test]
fn a_releitura_que_falha_nao_fecha_o_produto_que_se_edita(cx: &mut TestAppContext) {
    use crate::modelo::nfe_produtos::{Cadastro, Lido};
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    clicar(cx, &c, "produto-editar-0");
    digitar(cx, &c, "produto-Valor", "11,00");
    let antes = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
    let mut novo = antes.clone();
    novo.valor = "11,00".into();
    let gravado = (c.servicos.salvar_produto(&c.config, &novo, Some(&antes))).unwrap();
    let enviado = cx.update(|cx| c.produtos.read(cx).o_que_vai());
    // seguiu digitando enquanto gravava
    digitar(cx, &c, "produto-Valor", "12,00");
    cx.update(|cx| {
        c.produtos.update(cx, |p, cx| {
            let lido = Lido {
                cadastro: Cadastro::default(),
                aviso: Some("não deu para ler".into()),
                lida: false,
            };
            p.salvou(&enviado, Ok(gravado), lido, &c.config);
            assert_eq!(p.total(), 3);
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(
        existe(cx, &c, "produto-salvar"),
        "o formulario segue aberto"
    );
    clicar(cx, &c, "produto-salvar");
    let (servicos, config, codigo) = (Arc::clone(&c.servicos), c.config.clone(), antes.codigo);
    esperar_ate(cx, "o segundo valor no cadastro", move |cx| {
        cx.run_until_parked();
        (servicos.ler_produtos(&config).cadastro.produtos)
            .iter()
            .any(|p| p.codigo == codigo && p.valor == "12,00")
    });
    assert_eq!(
        c.servicos.ler_produtos(&c.config).cadastro.produtos.len(),
        3
    );
}

/// Trocou de empresa com um produto aberto, e o cadastro da nova nao se le: os dois avisos aparecem.
#[gpui_kit::test]
fn o_aviso_da_leitura_nao_esconde_o_do_produto_nao_guardado(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    clicar(cx, &c, "produtos-novo");
    digitar(cx, &c, "produto-Descricao", "PRODUTO DA EMPRESA A");
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    let cadastros = std::path::Path::new(&b.notas.pasta).join("cadastros");
    std::fs::create_dir_all(&cadastros).unwrap();
    std::fs::write(cadastros.join("produtos.json"), "{estragado").unwrap();
    let da_leitura = c.servicos.ler_produtos(&b).aviso.unwrap();
    cx.update(|cx| {
        c.produtos
            .update(cx, |p, cx| p.definir_config(b.clone(), true, cx))
    });
    let p = c.produtos.clone();
    esperar_ate(cx, "os dois avisos", move |cx| {
        cx.update(|cx| {
            (p.read(cx).aviso_na_tela())
                .is_some_and(|a| a.contains("não foi guardado") && a.contains(&da_leitura))
        })
    });
}

/// Trocaram de empresa com o produto gravando: ele fica no cadastro dele, e a tela nao diz que se perdeu. O que se digitou depois do
/// Guardar, sim.
#[gpui_kit::test]
fn a_troca_de_empresa_nao_da_por_perdido_o_produto_que_gravava(cx: &mut TestAppContext) {
    for mexe in [false, true] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        na_tela_de_produtos(cx, &c);
        clicar(cx, &c, "produtos-novo");
        digitar(cx, &c, "produto-Descricao", "PRODUTO DA EMPRESA A");
        digitar(cx, &c, "produto-Ncm", "09012100");
        digitar(cx, &c, "produto-Valor", "10,00");
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("produto-salvar", cx);
            if mexe {
                window.click("produto-Valor", cx);
                window.press("ctrl-a", cx);
                window.input("12,00", cx);
            }
        })
        .unwrap();
        cx.update(|cx| {
            c.produtos
                .update(cx, |p, cx| p.definir_config(b.clone(), true, cx));
        });
        let p = c.produtos.clone();
        esperar_ate(cx, "o aviso de como terminou", move |cx| {
            cx.run_until_parked();
            cx.update(|cx| {
                (p.read(cx).aviso_na_tela()).is_some_and(|a| a.contains("foi guardado no cadastro"))
            })
        });
        // reler a lista (entrar na tela de novo) nao o apaga; abrir um produto, sim
        cx.update(|cx| c.produtos.update(cx, |p, cx| p.recarregar(cx)));
        cx.run_until_parked();
        let aviso = cx.update(|cx| c.produtos.read(cx).aviso_na_tela()).unwrap();
        assert!(aviso.contains("foi guardado no cadastro"), "{aviso}");
        assert_eq!(aviso.contains("não foi guardado"), mexe, "{aviso}");
        clicar(cx, &c, "produtos-novo");
        assert_eq!(cx.update(|cx| c.produtos.read(cx).aviso_na_tela()), None);
        let tem = |k: &Config| {
            (c.servicos.ler_produtos(k).cadastro.produtos)
                .iter()
                .any(|p| p.descricao == "PRODUTO DA EMPRESA A")
        };
        assert!(tem(&c.config) && !tem(&b));
    }
}

/// Apagou, e a lista nao se releu: o produto que saiu do cadastro sai da tela tambem.
#[gpui_kit::test]
fn o_produto_apagado_sai_da_lista_mesmo_sem_reler(cx: &mut TestAppContext) {
    use crate::modelo::nfe_produtos::{Cadastro, Lido};
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    let p = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
    let sem_ler = || Lido {
        cadastro: Cadastro::default(),
        aviso: Some("não deu para ler".into()),
        lida: false,
    };
    cx.update(|cx| {
        c.produtos.update(cx, |t, _| {
            t.apagou(&t.o_que_vai(), &p, sem_ler(), &c.config);
            assert_eq!(t.total(), 2);
            // o da pasta de antes nao mexe na lista de agora
            let mut outra = c.config.clone();
            outra.notas.pasta.push_str("-b");
            let q = c.servicos.ler_produtos(&c.config).cadastro.produtos[1].clone();
            t.apagou(&t.o_que_vai(), &q, sem_ler(), &outra);
            assert_eq!(t.total(), 2);
        });
    });
}

/// A mesma empresa mudou so' a pasta com o Guardar (ou o Apagar) no ar: o formulario do produto que ja' foi resolvido se fecha, e
/// Guardar de novo nao o repete.
#[gpui_kit::test]
fn a_pasta_que_muda_no_meio_fecha_o_produto_ja_resolvido(cx: &mut TestAppContext) {
    for caso in ["guardou", "falhou", "apagou"] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        na_tela_de_produtos(cx, &c);
        clicar(cx, &c, "produto-editar-0");
        digitar(cx, &c, "produto-Valor", "11,00");
        let p = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
        let mut nova = c.config.clone();
        nova.notas.pasta = (c._pasta.caminho().join("notas-novas"))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        cx.update(|cx| {
            c.produtos.update(cx, |t, cx| {
                let aberto = t.o_que_vai();
                t.definir_config(nova.clone(), true, cx);
                assert!(t.tem_o_que_perder(), "a mesma empresa: o formulario fica");
                let lido = c.servicos.ler_produtos(&c.config);
                match caso {
                    "apagou" => {
                        t.apagou(&aberto, &p, lido, &c.config);
                        assert!((t.aviso_na_tela()).is_some_and(|a| a.contains("foi apagado")));
                    }
                    "guardou" => {
                        t.salvou(&aberto, Ok(p.clone()), lido, &c.config);
                        assert!((t.aviso_na_tela()).is_some_and(|a| a.contains("foi guardado")));
                    }
                    _ => t.salvou(
                        &aberto,
                        Err(crate::servicos::ErroTela::Pasta),
                        lido,
                        &c.config,
                    ),
                }
                // o que falhou continua aberto, com o motivo nele
                assert_eq!(t.tem_o_que_perder(), caso == "falhou", "{caso}");
                assert_eq!(t.erro_atual().is_some(), caso == "falhou", "{caso}");
            });
        });
    }
}

/// A leitura que comecou antes da troca de empresa chega depois dela: os produtos, o regime e o numero sao da outra, e nao entram.
#[gpui_kit::test]
fn a_leitura_da_empresa_de_antes_nao_entra_na_de_agora(cx: &mut TestAppContext) {
    use crate::modelo::nfe_produtos::Cadastro;
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    cx.run_until_parked();
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    for trocou in [true, false] {
        cx.update(|cx| {
            c.nova.update(cx, |n, cx| {
                n.config = c.config.clone();
                n.reler_o_cadastro(cx);
                n.atualizar_o_contexto(cx);
                n.cadastro = Cadastro::default();
                n.ctx.numero_provisorio = 777;
                if trocou {
                    n.config = b.clone();
                }
            });
        });
        if !trocou {
            let nova = c.nova.clone();
            esperar_ate(cx, "a leitura desta", move |cx| {
                cx.update(|cx| {
                    let n = nova.read(cx);
                    !n.cadastro.produtos.is_empty() && n.ctx.numero_provisorio != 777
                })
            });
            continue;
        }
        for _ in 0..20 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert!(n.cadastro.produtos.is_empty());
            assert_eq!(n.ctx.numero_provisorio, 777);
        });
    }
}

/// Os produtos novos da nota autorizada gravam enquanto a pasta muda, ou nao gravam: a tela diz o que houve.
#[gpui_kit::test]
fn os_produtos_da_nota_dizem_onde_ficaram(cx: &mut TestAppContext) {
    for (estraga, muda, espera) in [
        (false, true, Some("foram guardados no cadastro da pasta")),
        (true, true, Some("entraram no cadastro da pasta")),
        (true, false, Some("entraram no cadastro.")),
        (false, false, None),
    ] {
        let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
        mostrar_a_nova_nfe(cx, &c);
        cx.run_until_parked();
        let mut nova = c.config.clone();
        nova.notas.pasta = (c._pasta.caminho().join("notas-novas"))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        if estraga {
            let cadastros = std::path::Path::new(c.config.notas.pasta.trim()).join("cadastros");
            std::fs::create_dir_all(&cadastros).unwrap();
            std::fs::write(cadastros.join("produtos.json"), "{estragado").unwrap();
        }
        cx.update(|cx| {
            c.nova.update(cx, |n, cx| {
                let mut i = crate::modelo::nfe_nova::testes::item("PRODUTO DA NOTA", "1", "10,00");
                i.ncm = "09012100".into();
                i.guardar = true;
                n.dados.itens = vec![i];
                n.guardar_os_produtos(cx);
                if muda {
                    n.config = nova.clone();
                }
            });
        });
        let tela = c.nova.clone();
        esperar_ate(cx, "o fim da gravacao", move |cx| {
            cx.update(|cx| {
                let n = tela.read(cx);
                n.aviso_dos_produtos.is_some() || n.produtos_guardados.is_some()
            })
        });
        let aviso = cx.update(|cx| c.nova.read(cx).aviso_dos_produtos.clone());
        match espera {
            Some(t) => assert!((aviso.as_ref()).is_some_and(|a| a.contains(t)), "{aviso:?}"),
            None => assert_eq!(aviso, None),
        }
    }
}

/// O Apagar do produto falha depois da troca de pasta: o aviso fica, com o nome dele e o motivo.
#[gpui_kit::test]
fn o_produto_que_nao_se_apagou_na_pasta_de_antes_deixa_aviso(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    na_tela_de_produtos(cx, &c);
    let p = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
    let nova = a_empresa(&c, "11222333000262", "empresa-b");
    let cadastros = std::path::Path::new(c.config.notas.pasta.trim()).join("cadastros");
    std::fs::create_dir_all(&cadastros).unwrap();
    std::fs::write(cadastros.join("produtos.json"), "{estragado").unwrap();
    let quem = format!(
        "O produto \"{}\" não foi apagado do cadastro da pasta",
        p.descricao
    );
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.produtos.update(cx, |t, cx| {
            t.apagar(p, window, cx);
            t.definir_config(nova.clone(), true, cx);
        });
    })
    .unwrap();
    let t = c.produtos.clone();
    esperar_ate(cx, "o aviso", move |cx| {
        cx.update(|cx| (t.read(cx).aviso_na_tela()).is_some_and(|a| a.contains(&quem)))
    });
}
