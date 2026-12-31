// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela dos pedidos do assistente, no ambiente de teste do GPUI, com os pedidos que a demonstracao semeia pela
//! camada de aplicacao, o emissor de demonstracao (nunca a rede), cofre em memoria e pasta temporaria: o selo do menu, a linha
//! do Inicio, a lista, o detalhe, confirmar (uma vez so'), recusar (com motivo), o limite com a segunda confirmacao, o pedido
//! expirado, o registro e as vendas do Stripe que esperam a pessoa. Nenhum toca o cofre real, a pasta do usuario nem a
//! rede.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle};
use rustnf_app::aguardando::{Armazem, Estado};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::pendencias::{self, Pendencia};

use super::layout::texto_do_selo;
use super::notas::Carga;
use super::pedidos::{Aba, Fase, TelaPedidos};
use super::raiz::Estado as EstadoDaJanela;
use super::testes_nota::{abrir_janela, SemConexao, CNPJ, SENHA};
use super::testes_notas::esperar_ate;
use super::{Raiz, Tela};
use crate::demonstracao::{Desfecho, EmissorDemonstracao, Ensaio, FabricaDemonstracao};
use crate::demonstracao_agente::{semear_aguardando, PedidosDoEnsaio, RoteiroAguardando};
use crate::modelo::agente_desfecho::DesfechoDoPedido;
use crate::servicos::Servicos;
use crate::testes_comuns::PastaTemporaria;

struct Cenario {
    janela: WindowHandle<gpui_kit::base::Root>,
    raiz: Entity<Raiz>,
    tela: Entity<TelaPedidos>,
    emissor: Arc<EmissorDemonstracao>,
    ids: PedidosDoEnsaio,
    servicos: Arc<Servicos>,
    config: Config,
    _pasta: PastaTemporaria,
}

fn cenario(cx: &mut TestAppContext, roteiro: RoteiroAguardando, largura: f32) -> Cenario {
    cenario_com(cx, roteiro, largura, "")
}

/// O cenario com mais secoes no arquivo de configuracao (`extra`, TOML).
fn cenario_com(
    cx: &mut TestAppContext,
    roteiro: RoteiroAguardando,
    largura: f32,
    extra: &str,
) -> Cenario {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-pedidos");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"OFICINA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [sefin]\npfx = '{}'\n[notas]\npasta = '{}'\n\
         [nfe]\nambiente = \"homologacao\"\nuf = \"SP\"\nie = \"000180374400\"\ncrt = 1\nserie = \"1\"\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n\
         [limites]\nvalor_maximo_nota = \"1000,00\"\n{extra}",
        pfx.to_string_lossy(),
        pasta.caminho().join("notas").to_string_lossy()
    );
    let config = Config::de_texto(&texto).unwrap();
    let arq = pasta.caminho().join("rustnf.toml");
    config.salvar(&arq).unwrap();
    let ids = semear_aguardando(&config, roteiro, Utc::now()).unwrap();
    let emissor = EmissorDemonstracao::com_ensaio(
        2,
        &[Desfecho::Autorizada],
        Ensaio {
            pasta: Some(pasta.caminho().join("notas")),
            ..Ensaio::default()
        },
        Duration::from_millis(30),
    );
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    let cofre_dyn: Arc<dyn Cofre> = cofre;
    let servicos = Arc::new(
        Servicos::com(
            Some(arq),
            Arc::new(|_| None),
            cofre_dyn,
            false,
            Arc::new(SemConexao),
            Arc::new(Utc::now),
        )
        .com_fabrica(FabricaDemonstracao::nova(Arc::clone(&emissor))),
    );
    let (janela, raiz) = abrir_janela(cx, Arc::clone(&servicos), largura, 2600.);
    cx.run_until_parked();
    let tela = cx.update(|cx| raiz.read(cx).pedidos.clone());
    Cenario {
        janela,
        raiz,
        tela,
        emissor,
        ids,
        servicos,
        config,
        _pasta: pasta,
    }
}

fn normal(cx: &mut TestAppContext) -> Cenario {
    let c = cenario(cx, RoteiroAguardando::Normal, 1500.);
    esperar_a_lista(cx, &c, 7);
    c
}

fn esperar_a_lista(cx: &mut TestAppContext, c: &Cenario, total: usize) {
    let tela = c.tela.clone();
    esperar_ate(cx, "a lista dos pedidos", move |cx| {
        cx.update(|cx| {
            let t = tela.read(cx);
            t.carga == Carga::Pronta && t.lista.total() == total
        })
    });
}

fn mostrar(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Pedidos, cx)));
    cx.run_until_parked();
}

fn clicar(cx: &mut TestAppContext, c: &Cenario, id: &'static str) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn digitar(cx: &mut TestAppContext, c: &Cenario, id: &'static str, texto: &str) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.press("ctrl-a", cx);
        window.input(texto, cx);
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

/// Abre o detalhe do pedido de id `id`.
fn abrir(cx: &mut TestAppContext, c: &Cenario, id: &str) {
    mostrar(cx, c);
    let tela = c.tela.clone();
    let alvo = id.to_string();
    let i = cx
        .update(|cx| {
            let t = tela.read(cx);
            (0..t.lista.quantas()).find(|i| t.lista.linha(*i).is_some_and(|l| l.id == alvo))
        })
        .expect("o pedido esta na lista");
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.abrir(i, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn fase(cx: &mut TestAppContext, c: &Cenario) -> Fase {
    cx.update(|cx| c.tela.read(cx).fase.clone())
}

fn esperar_o_desfecho(cx: &mut TestAppContext, c: &Cenario) -> DesfechoDoPedido {
    let tela = c.tela.clone();
    esperar_ate(cx, "o desfecho da confirmacao", move |cx| {
        cx.update(|cx| matches!(tela.read(cx).fase, Fase::Desfecho { .. }))
    });
    match fase(cx, c) {
        Fase::Desfecho { desfecho, .. } => desfecho,
        outra => panic!("{outra:?}"),
    }
}

fn estado_do_pedido(c: &Cenario, id: &str) -> Estado {
    Armazem::abrir(c.config.notas.pasta.trim())
        .ler(id, Utc::now())
        .unwrap()
        .0
        .estado
}

fn linhas_do_registro(c: &Cenario) -> Vec<serde_json::Value> {
    c.servicos.ler_registro(&c.config, None).unwrap()
}

fn acao_das_linhas(c: &Cenario, acao: &str) -> usize {
    linhas_do_registro(c)
        .iter()
        .filter(|l| l["acao"] == acao)
        .count()
}

// ---------------------------------------------------------------- o selo, o Inicio e a lista

#[gpui_kit::test]
fn o_selo_do_menu_e_a_linha_do_inicio_mostram_quantos_pedidos_esperam(cx: &mut TestAppContext) {
    let c = normal(cx);
    // a NFS-e de ensaio, o cancelamento, o que passa do limite e a NF-e em producao esperam; os outros tres ja foram decididos
    assert_eq!(cx.update(|cx| c.raiz.read(cx).pedidos_aguardando), 4);
    assert!(
        existe(cx, &c, "inicio-ver-pedidos"),
        "a linha do Inicio tem o botao"
    );
    assert_eq!(texto_do_selo(4), "4");
    clicar(cx, &c, "inicio-ver-pedidos");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Pedidos);
}

#[gpui_kit::test]
fn sem_pedido_nenhum_nao_ha_selo_nem_linha_no_inicio_e_a_tela_explica(cx: &mut TestAppContext) {
    let c = cenario(cx, RoteiroAguardando::Vazio, 1500.);
    esperar_a_lista(cx, &c, 0);
    assert_eq!(cx.update(|cx| c.raiz.read(cx).pedidos_aguardando), 0);
    assert!(
        !existe(cx, &c, "inicio-ver-pedidos"),
        "sem pedido, sem linha no Inicio"
    );
    mostrar(cx, &c);
    assert!(cx.update(|cx| c.tela.read(cx).lista.vazia()));
    assert!(existe(cx, &c, "pedidos-atualizar"));
}

#[gpui_kit::test]
fn a_lista_traz_quem_espera_primeiro_e_o_detalhe_diz_se_vale_de_verdade(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c);
    let (primeiras, ultima) = cx.update(|cx| {
        let t = c.tela.read(cx);
        let aguardando: Vec<bool> = (0..4)
            .map(|i| t.lista.linha(i).unwrap().situacao.em_aberto())
            .collect();
        (aguardando, t.lista.linha(6).unwrap().situacao.rotulo())
    });
    assert_eq!(primeiras, [true; 4], "os quatro que esperam abrem a lista");
    assert_ne!(ultima, "Aguardando", "os decididos vem depois");
    // a NF-e em producao tem o destaque "vale de verdade"; a NFS-e de ensaio, o de teste
    abrir(cx, &c, &c.ids.nfe_producao);
    let d = cx.update(|cx| c.tela.read(cx).detalhe.clone().unwrap());
    assert!(d.producao);
    assert_eq!(d.ambiente, "Produção: vale de verdade");
    abrir(cx, &c, &c.ids.nfse_restrita);
    let d = cx.update(|cx| c.tela.read(cx).detalhe.clone().unwrap());
    assert!(!d.producao);
    assert!(d.ambiente.starts_with("Produção restrita"));
    // nenhum CNPJ ou CPF inteiro na tela: o documento so' existe mascarado
    let linha = cx.update(|cx| {
        c.tela
            .read(cx)
            .lista
            .do_id(&c.ids.nfse_restrita)
            .cloned()
            .unwrap()
    });
    assert!(linha.documento.contains('*'), "{linha:?}");
}

// ---------------------------------------------------------------- confirmar

#[gpui_kit::test]
fn confirmar_autoriza_a_nota_e_o_pedido_vira_confirmado_com_um_envio(cx: &mut TestAppContext) {
    let c = normal(cx);
    abrir(cx, &c, &c.ids.nfse_restrita);
    assert!(existe(cx, &c, "pedido-confirmar"));
    clicar(cx, &c, "pedido-confirmar");
    assert!(existe(cx, &c, "pedido-confirmar-ok"));
    assert_eq!(
        c.emissor.chamadas().len(),
        0,
        "abrir o dialogo nao envia nada"
    );
    clicar(cx, &c, "pedido-confirmar-ok");
    let d = esperar_o_desfecho(cx, &c);
    let DesfechoDoPedido::Feito {
        titulo,
        numero,
        abre_a_nota,
        ..
    } = &d
    else {
        panic!("{d:?}");
    };
    assert_eq!(titulo, "NFS-e autorizada");
    assert!(numero.is_some(), "{d:?}");
    assert!(abre_a_nota);
    assert_eq!(c.emissor.chamadas().len(), 1, "UMA chamada ao emissor");
    assert_eq!(
        estado_do_pedido(&c, &c.ids.nfse_restrita),
        Estado::Confirmado
    );
    // a janela mostra o resultado e o botao que leva as Notas; Confirmar some do pedido ja decidido
    assert!(existe(cx, &c, "pedido-abrir-notas"));
    assert!(!existe(cx, &c, "pedido-confirmar"));
    // a trilha tem a confirmacao pela janela, com o desfecho
    let linhas = linhas_do_registro(&c);
    let confirmou = linhas
        .iter()
        .filter(|l| l["acao"] == "confirmar_aguardando" && l["face"] == "janela")
        .count();
    assert_eq!(confirmou, 2, "a intencao e o desfecho: {linhas:?}");
    // o numero da DPS gasto entrou na pasta de notas: a lista de Notas a mostra
    let notas = c.servicos.efetiva(&c.config);
    assert_eq!(c.servicos.listar_notas(&notas).unwrap().len(), 1);
}

#[gpui_kit::test]
fn confirmar_duas_vezes_seguidas_envia_uma_so_vez(cx: &mut TestAppContext) {
    let c = normal(cx);
    abrir(cx, &c, &c.ids.nfse_restrita);
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| {
            t.confirmar(false, None, window, cx);
            t.confirmar(false, None, window, cx);
        });
    })
    .unwrap();
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoDoPedido::Feito { .. }), "{d:?}");
    assert_eq!(c.emissor.chamadas().len(), 1);
    // e confirmar de novo um pedido ja confirmado nao envia nada
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.confirmar(false, None, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(c.emissor.chamadas().len(), 1);
}

#[gpui_kit::test]
fn pedido_expirado_ou_decidido_nao_tem_botao_de_confirmar_e_nada_sai(cx: &mut TestAppContext) {
    let c = normal(cx);
    for id in [&c.ids.expirado, &c.ids.recusado, &c.ids.confirmado] {
        abrir(cx, &c, id);
        assert!(!existe(cx, &c, "pedido-confirmar"), "{id}");
        assert!(!existe(cx, &c, "pedido-recusar"), "{id}");
        assert!(cx.update(|cx| c.tela.read(cx).detalhe.is_some()), "{id}");
        let tela = c.tela.clone();
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            tela.update(cx, |t, cx| t.confirmar(false, None, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(c.emissor.chamadas().len(), 0);
    assert_eq!(estado_do_pedido(&c, &c.ids.expirado), Estado::Expirado);
}

#[gpui_kit::test]
fn pedido_que_passa_do_limite_so_sai_com_a_segunda_confirmacao(cx: &mut TestAppContext) {
    let c = normal(cx);
    abrir(cx, &c, &c.ids.acima_do_limite);
    // o limite aparece ao abrir e liga o aviso: "Confirmar" fica desligado e nao abre o dialogo
    let tela = c.tela.clone();
    esperar_ate(cx, "o limite do pedido", move |cx| {
        cx.update(|cx| tela.read(cx).limite_do_pedido.is_some())
    });
    assert!(existe(cx, &c, "pedido-acima-do-limite"));
    clicar(cx, &c, "pedido-confirmar");
    assert!(!existe(cx, &c, "pedido-confirmar-ok"));
    // e a aplicacao ainda recusa quem tentar confirmar por fora da tela
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.confirmar(false, None, window, cx));
    })
    .unwrap();
    let d = esperar_o_desfecho(cx, &c);
    let DesfechoDoPedido::AcimaDoLimite { texto } = &d else {
        panic!("{d:?}");
    };
    assert!(
        texto.contains("R$ 1.500,00") && texto.contains("R$ 1.000,00") && texto.contains("é de"),
        "{texto}"
    );
    assert_eq!(
        c.emissor.chamadas().len(),
        0,
        "a primeira confirmacao nao passa do limite"
    );
    assert_eq!(
        estado_do_pedido(&c, &c.ids.acima_do_limite),
        Estado::Aguardando
    );
    assert_eq!(acao_das_linhas(&c, "acima_do_limite"), 0);
    // "Confirmar mesmo assim" so' abre a SEGUNDA pergunta: ainda nao envia
    assert!(existe(cx, &c, "pedido-acima-do-limite"));
    clicar(cx, &c, "pedido-acima-do-limite");
    assert!(existe(cx, &c, "pedido-acima-ok"));
    assert_eq!(c.emissor.chamadas().len(), 0);
    // voltar da segunda pergunta nao envia nada
    clicar(cx, &c, "pedido-acima-voltar");
    assert_eq!(c.emissor.chamadas().len(), 0);
    clicar(cx, &c, "pedido-acima-do-limite");
    clicar(cx, &c, "pedido-acima-ok");
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoDoPedido::Feito { .. }), "{d:?}");
    assert_eq!(c.emissor.chamadas().len(), 1);
    assert_eq!(
        estado_do_pedido(&c, &c.ids.acima_do_limite),
        Estado::Confirmado
    );
    assert_eq!(
        acao_das_linhas(&c, "acima_do_limite"),
        1,
        "fica no registro"
    );
}

// ---------------------------------------------------------------- recusar

#[gpui_kit::test]
fn recusar_sem_motivo_fica_desligado_e_com_motivo_o_pedido_e_recusado(cx: &mut TestAppContext) {
    let c = normal(cx);
    abrir(cx, &c, &c.ids.cancelamento);
    assert!(!existe(cx, &c, "pedido-recusa-enviar"));
    clicar(cx, &c, "pedido-recusar");
    assert!(existe(cx, &c, "pedido-recusa-enviar"));
    assert!(
        !cx.update(|cx| c.tela.read(cx).pode_recusar()),
        "sem motivo, nao recusa"
    );
    // tentar recusar mesmo assim (o botao desligado e a regra do servico) nao muda o pedido
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.recusar(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        estado_do_pedido(&c, &c.ids.cancelamento),
        Estado::Aguardando
    );
    // so' espacos tambem nao e' motivo
    digitar(cx, &c, "pedido-motivo", "   ");
    assert!(!cx.update(|cx| c.tela.read(cx).pode_recusar()));
    digitar(cx, &c, "pedido-motivo", "Nao era para cancelar esta nota");
    assert!(cx.update(|cx| c.tela.read(cx).pode_recusar()));
    clicar(cx, &c, "pedido-recusa-enviar");
    let id = c.ids.cancelamento.clone();
    esperar_ate(cx, "a recusa", |_| {
        estado_do_pedido(&c, &id) == Estado::Recusado
    });
    let a = Armazem::abrir(c.config.notas.pasta.trim())
        .ler(&id, Utc::now())
        .unwrap()
        .0;
    assert_eq!(a.motivo.as_deref(), Some("Nao era para cancelar esta nota"));
    assert_eq!(c.emissor.chamadas().len(), 0);
    assert_eq!(
        c.emissor.pedidos_de_cancelamento().len(),
        0,
        "recusar nao cancela nada"
    );
    // vai para o registro, pela janela
    assert_eq!(
        acao_das_linhas(&c, "recusar_aguardando"),
        4,
        "2 do ensaio e 2 desta recusa"
    );
    // e o selo do menu cai para tres
    esperar_ate(cx, "o selo", |cx| {
        cx.update(|cx| c.raiz.read(cx).pedidos_aguardando) == 3
    });
}

// ---------------------------------------------------------------- o registro e a janela estreita

#[gpui_kit::test]
fn o_registro_mostra_as_linhas_do_mes_da_mais_nova_para_a_mais_antiga(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c);
    clicar(cx, &c, "pedidos-aba-1");
    let tela = c.tela.clone();
    esperar_ate(cx, "o registro", move |cx| {
        cx.update(|cx| tela.read(cx).registro.carga == Carga::Pronta)
    });
    assert_eq!(cx.update(|cx| c.tela.read(cx).aba), Aba::Registro);
    assert!(existe(cx, &c, "registro-atualizar"));
    let linhas = cx.update(|cx| c.tela.read(cx).registro.linhas.clone());
    // 7 pedidos do assistente + a recusa e a expiracao que a propria semeadura e a leitura gravaram
    assert!(linhas.len() >= 8, "{} linhas", linhas.len());
    assert!(linhas
        .iter()
        .any(|l| l.por_onde == "Assistente por MCP local"));
    assert!(linhas.iter().all(|l| !l.quem.is_empty()));
    assert!(
        linhas
            .iter()
            .any(|l| l.o_que == "Recusar pedido" && l.por_onde == "Programa para Windows"),
        "{linhas:?}"
    );
    // CPF e CNPJ nunca aparecem inteiros
    for l in &linhas {
        for t in [&l.alvo, &l.quem, &l.o_que] {
            assert!(!t.contains(CNPJ), "{t}");
        }
    }
}

#[gpui_kit::test]
fn em_janela_estreita_o_detalhe_e_uma_pagina_com_o_botao_de_voltar(cx: &mut TestAppContext) {
    let c = cenario(cx, RoteiroAguardando::Normal, 900.);
    esperar_a_lista(cx, &c, 7);
    abrir(cx, &c, &c.ids.nfse_restrita);
    assert!(existe(cx, &c, "pedidos-voltar-a-lista"));
    assert!(existe(cx, &c, "pedido-confirmar"));
    clicar(cx, &c, "pedidos-voltar-a-lista");
    assert!(existe(cx, &c, "pedidos-atualizar"));
}

#[gpui_kit::test]
fn sem_pasta_de_notas_a_tela_explica_o_que_falta(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-pedidos-sem-pasta");
    let arq = pasta.caminho().join("rustnf.toml");
    Config::default().salvar(&arq).unwrap();
    let servicos = Arc::new(Servicos::com(
        Some(arq),
        Arc::new(|_| None),
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(SemConexao),
        Arc::new(Utc::now),
    ));
    let (janela, raiz) = abrir_janela(cx, servicos, 1500., 2600.);
    cx.run_until_parked();
    let r2 = raiz.clone();
    esperar_ate(cx, "a configuracao", move |cx| {
        cx.update(|cx| matches!(r2.read(cx).estado, EstadoDaJanela::Pronto))
    });
    cx.update(|cx| raiz.update(cx, |r, cx| r.ir_para(Tela::Pedidos, cx)));
    cx.run_until_parked();
    let achou = cx
        .update_window(janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.try_find("pedidos-ir-para-configuracoes").is_some()
        })
        .unwrap();
    assert!(achou);
}

// ---------------------------------------------------------------- as vendas do Stripe

const PONTE_LIGADA: &str = "[stripe]\nmodo = \"aguardar\"\n";

fn venda(sessao: &str, quando: &str, valor: Option<&str>) -> Pendencia {
    Pendencia {
        chave: format!("stripe-{sessao}"),
        quando: quando.into(),
        valor: valor.map(str::to_string),
        motivos: vec!["o CPF/CNPJ de quem comprou não veio no Checkout".into()],
    }
}

fn semear_vendas(c: &Cenario, vendas: &[Pendencia]) {
    for v in vendas {
        pendencias::gravar(std::path::Path::new(c.config.notas.pasta.trim()), v).unwrap();
    }
}

fn esperar_as_vendas(cx: &mut TestAppContext, c: &Cenario, total: usize) {
    let tela = c.tela.clone();
    esperar_ate(cx, "a lista das vendas do Stripe", move |cx| {
        cx.update(|cx| {
            let t = tela.read(cx);
            t.vendas.carga == Carga::Pronta && t.vendas.lista.len() == total && !t.vendas.resolvendo
        })
    });
}

fn vendas_na_pasta(c: &Cenario) -> usize {
    pendencias::listar(std::path::Path::new(c.config.notas.pasta.trim()))
        .unwrap()
        .len()
}

#[gpui_kit::test]
fn a_venda_do_stripe_espera_na_aba_e_ja_resolvi_so_tira_depois_de_confirmar(
    cx: &mut TestAppContext,
) {
    let c = cenario_com(cx, RoteiroAguardando::Normal, 1500., PONTE_LIGADA);
    esperar_a_lista(cx, &c, 7);
    semear_vendas(
        &c,
        &[
            venda("cs_test_nova", "2026-12-21T15:00:00Z", None),
            venda("cs_test_antiga", "2026-12-20T13:05:00Z", Some("1500.00")),
        ],
    );
    mostrar(cx, &c);
    // janela larga: na aba dos pedidos o detalhe fica ao lado; na das vendas, nao
    assert!(existe(cx, &c, "pedidos-sem-escolha"));
    clicar(cx, &c, "pedidos-aba-2");
    assert_eq!(cx.update(|cx| c.tela.read(cx).aba), Aba::Vendas);
    esperar_as_vendas(cx, &c, 2);
    assert!(!existe(cx, &c, "pedidos-sem-escolha"));
    // a mais antiga primeiro, com o valor em reais e o codigo da venda no Stripe
    let lista = cx.update(|cx| c.tela.read(cx).vendas.lista.clone());
    assert_eq!(lista[0].sessao, "cs_test_antiga");
    assert_eq!(lista[0].valor, "R$ 1.500,00");
    assert_eq!(lista[1].valor, "valor não informado");
    assert!(existe(cx, &c, "venda-0") && existe(cx, &c, "venda-1"));
    clicar(cx, &c, "venda-copiar-0");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("cs_test_antiga")
    );
    // "Ja resolvi" pede a confirmacao; cancelar nao tira nada
    clicar(cx, &c, "venda-resolvi-0");
    assert!(existe(cx, &c, "venda-confirmar-0"));
    clicar(cx, &c, "venda-cancelar-0");
    assert!(!existe(cx, &c, "venda-confirmar-0"));
    assert_eq!(vendas_na_pasta(&c), 2);
    assert_eq!(acao_das_linhas(&c, "resolver_pendencia_stripe"), 0);
    // confirmado: sai da pasta e da lista, com quem resolveu no registro
    clicar(cx, &c, "venda-resolvi-0");
    clicar(cx, &c, "venda-confirmar-0");
    esperar_as_vendas(cx, &c, 1);
    assert_eq!(vendas_na_pasta(&c), 1);
    assert_eq!(acao_das_linhas(&c, "resolver_pendencia_stripe"), 2);
    let restante = cx.update(|cx| c.tela.read(cx).vendas.lista.clone());
    assert_eq!(restante[0].sessao, "cs_test_nova");
    assert!(existe(cx, &c, "vendas-aviso"));
}

#[gpui_kit::test]
fn com_a_ponte_ligada_e_nada_esperando_a_aba_diz_que_nao_ha_venda(cx: &mut TestAppContext) {
    let c = cenario_com(cx, RoteiroAguardando::Normal, 1500., PONTE_LIGADA);
    esperar_a_lista(cx, &c, 7);
    mostrar(cx, &c);
    clicar(cx, &c, "pedidos-aba-2");
    esperar_as_vendas(cx, &c, 0);
    assert!(existe(cx, &c, "vendas-vazio"));
}

#[gpui_kit::test]
fn sem_a_ponte_a_aba_so_aparece_se_alguma_venda_espera(cx: &mut TestAppContext) {
    let c = normal(cx);
    mostrar(cx, &c);
    assert!(!existe(cx, &c, "pedidos-aba-2"));
    // a ponte desligada depois de a venda ficar: a venda nao some da vista
    semear_vendas(
        &c,
        &[venda(
            "cs_test_ficou",
            "2026-12-21T15:00:00Z",
            Some("10.00"),
        )],
    );
    cx.update(|cx| c.tela.update(cx, |t, cx| t.recarregar(cx)));
    esperar_as_vendas(cx, &c, 1);
    assert!(existe(cx, &c, "pedidos-aba-2"));
    // a pessoa abre a aba e pede "Ja resolvi"; nisso o aviso seguinte do Stripe resolve a venda sozinho
    clicar(cx, &c, "pedidos-aba-2");
    clicar(cx, &c, "venda-resolvi-0");
    assert!(cx.update(|cx| c.tela.read(cx).vendas.confirmando.is_some()));
    pendencias::apagar(
        std::path::Path::new(c.config.notas.pasta.trim()),
        "stripe-cs_test_ficou",
    )
    .unwrap();
    cx.update(|cx| c.tela.update(cx, |t, cx| t.recarregar(cx)));
    esperar_as_vendas(cx, &c, 0);
    // a pergunta some com a venda, e a aba aberta nao some debaixo da pessoa
    assert!(cx.update(|cx| c.tela.read(cx).vendas.confirmando.is_none()));
    assert!(existe(cx, &c, "pedidos-aba-2"));
    assert!(existe(cx, &c, "vendas-vazio"));
}

mod usuario_desastrado;
