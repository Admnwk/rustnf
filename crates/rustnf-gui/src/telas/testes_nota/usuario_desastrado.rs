// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz de verdade: troca a empresa com a tela aberta, clica em outra coisa no meio, corrige o
//! documento. Cada teste afirma o certo, e falhava antes do conserto.

use super::super::testes_notas::{
    abrir_o_detalhe, esperar_a_lista, esperar_ate, ir_para, semear, tela_notas,
};
use super::*;
use crate::modelo::ambiente::Ambiente;
use std::sync::atomic::{AtomicI64, Ordering};

/// A tentativa em aberto segue no ambiente em que nasceu; a configuracao nova vale quando ela termina.
#[gpui_kit::test]
fn tentar_de_novo_depois_de_mudar_para_producao_vai_para_o_ambiente_de_antes(
    cx: &mut TestAppContext,
) {
    let c = cenario(
        cx,
        "restrita",
        &[Desfecho::SemResposta, Desfecho::SemResposta],
        true,
        1120.,
    );
    preencher(cx, &c);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "sem resposta", |n| {
        matches!(n.fase, Fase::Pendente { .. })
    });
    let mut k = Config::ler(&c.arquivo).unwrap();
    k.sefin.ambiente = "producao".into();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova
            .update(cx, |n, cx| n.definir_config(k.clone(), true, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert!(existe(cx, &c, "tentativa-de-outra-configuracao"));
    let ambiente = |cx: &mut TestAppContext| cx.update(|cx| c.nova.read(cx).ambiente());
    assert_eq!(ambiente(cx), Ambiente::Restrita);
    clicar(cx, &c, "tentar-de-novo-emissao");
    esperar(cx, &c, "o reenvio", |n| {
        matches!(n.fase, Fase::Pendente { .. })
    });
    assert_eq!(c.emissor.total_de_chamadas(), 2);
    assert_eq!(ambiente(cx), Ambiente::Restrita);
    cx.update(|cx| c.nova.update(cx, |n, cx| n.desistir(cx)));
    assert!(existe(cx, &c, "emitir"));
    cx.run_until_parked();
    assert_eq!(ambiente(cx), Ambiente::Producao);
}

/// Trocar a pasta (outra empresa) guarda o que estava digitado no rascunho da empresa de antes e abre o da outra.
#[gpui_kit::test]
fn trocar_de_empresa_nao_leva_a_nota_digitada(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    preencher(cx, &c);
    let a = Config::ler(&c.arquivo).unwrap();
    let mut b = a.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = c
        ._pasta
        .caminho()
        .join("notas-da-empresa-B")
        .to_string_lossy()
        .into_owned();
    let trocar = |cx: &mut TestAppContext, k: &Config| {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova
                .update(cx, |n, cx| n.definir_config(k.clone(), true, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
    };
    trocar(cx, &b);
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        ""
    );
    trocar(cx, &a);
    esperar(cx, &c, "o rascunho da empresa A", |n| {
        n.dados.tomador_nome == "Maria de Teste"
    });
}

/// A empresa trocada com o resultado da nota na tela: o modelo escolhido na lista da B ficava no rascunho da A, e a tela vazia.
#[gpui_kit::test]
fn o_modelo_escolhido_depois_de_trocar_de_empresa_fica_na_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    preencher(cx, &c);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "a nota autorizada", |n| {
        matches!(n.fase, Fase::Concluida(_))
    });
    let a = Config::ler(&c.arquivo).unwrap();
    let mut b = a.clone();
    b.emitente.cnpj = "11222333000262".into();
    b.notas.pasta = c
        ._pasta
        .caminho()
        .join("notas-da-empresa-B")
        .to_string_lossy()
        .into_owned();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(b.clone(), true, window, cx);
            assert!(n.config_que_espera.is_some(), "controle: a troca espera");
            let mut modelo = n.dados.clone();
            modelo.tomador_nome = "Bruno da empresa B".into();
            n.receber_modelo(modelo, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert_eq!(n.dados.tomador_nome, "Bruno da empresa B");
        assert_eq!(n.config.notas.pasta, b.notas.pasta);
        let da_a = n.servicos.ler_rascunho(&a);
        assert!(
            da_a.is_none_or(|d| d.tomador_nome != "Bruno da empresa B"),
            "o cliente da B no rascunho da A"
        );
    });
}

/// O nome que a pessoa digitou fica quando ela corrige o documento; so' sai o que o programa trouxe da nota anterior.
#[gpui_kit::test]
fn trocar_o_documento_nao_tira_o_nome_que_a_pessoa_digitou(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    guardar_nota_com_endereco(&c);
    digitar(cx, &c, "nota-tomador-nome", "Nome que digitei");
    digitar(cx, &c, "nota-tomador-documento", "11222333000181");
    esperar(cx, &c, "o endereco da pasta", |n| {
        n.tomador_preenchido.is_some() && !n.dados.end_logradouro.is_empty()
    });
    digitar(cx, &c, "nota-tomador-documento", "52998224725");
    cx.run_until_parked();
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert_eq!(
            (d.tomador_nome.as_str(), d.end_logradouro.as_str()),
            ("Nome que digitei", "")
        );
    });
}

#[gpui_kit::test]
fn trocar_o_documento_tira_os_dados_que_o_programa_preencheu(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    guardar_nota_com_endereco(&c);
    digitar(cx, &c, "nota-tomador-documento", "11222333000181");
    esperar(cx, &c, "o tomador da pasta", |n| {
        n.tomador_preenchido.is_some()
    });
    let antes = cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone());
    assert!(!antes.is_empty(), "controle: a pasta preencheu o nome");
    digitar(cx, &c, "nota-tomador-documento", "52998224725");
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert!(
            d.tomador_nome.is_empty(),
            "documento de outra pessoa com o nome {} e a rua {}",
            d.tomador_nome,
            d.end_logradouro
        );
    });
}

#[gpui_kit::test]
fn modelo_com_a_janela_aberta_na_virada_do_mes_usa_a_data_de_hoje(cx: &mut TestAppContext) {
    let agora = Arc::new(AtomicI64::new(
        "2026-12-31T15:00:00Z"
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
            .timestamp(),
    ));
    let relogio = Arc::clone(&agora);
    let c = cenario_de_eventos_no_dia(
        cx,
        "restrita",
        &[Desfecho::Autorizada],
        &[],
        &[],
        false,
        true,
        1120.,
        5200.,
        Arc::new(move || {
            chrono::DateTime::from_timestamp(relogio.load(Ordering::SeqCst), 0).unwrap()
        }),
    );
    let chave = semear(&c, 1, "52998224725", "Maria de Teste", "100.50");
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 1);
    agora.fetch_add(24 * 3600, Ordering::SeqCst);
    abrir_o_detalhe(cx, &c, 0, &chave);
    clicar(cx, &c, "usar-como-modelo");
    let comp = cx.update(|cx| c.nova.read(cx).dados.competencia.clone());
    assert!(
        comp.contains("2027"),
        "hoje e' 01/01/2027 e a nota nasceu com a competencia {comp}"
    );
}

#[gpui_kit::test]
fn cep_que_chega_tarde_nao_escreve_sobre_outro_cep(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    digitar(cx, &c, "nota-end-cep", "01001000");
    // clica em buscar e, antes de a resposta ser pintada, corrige o CEP
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("buscar-cep", cx);
        window.click("nota-end-cep", cx);
        window.press("ctrl-a", cx);
        window.input("12345678", cx);
    })
    .unwrap();
    esperar(cx, &c, "a busca do CEP", |n| !n.buscando_cep);
    cx.update(|cx| {
        let d = &c.nova.read(cx).dados;
        assert_ne!(
            d.end_logradouro, "Praca da Se",
            "o CEP do campo e' {} e a rua e' a do CEP anterior",
            d.end_cep
        );
    });
}

#[gpui_kit::test]
fn exportar_para_o_contador_nao_leva_nota_de_teste(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let teste = semear(&c, 1, "52998224725", "Joana Cliente", "100.50");
    let mut k = Config::ler(&c.arquivo).unwrap();
    let notas = tela_notas(cx, &c);
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 1);
    let exporta = |cx: &mut TestAppContext, pasta: &str| {
        cx.update(|cx| notas.update(cx, |n, _| n.exportacao = None));
        let destino = c._pasta.caminho().join(pasta);
        clicar(cx, &c, "exportar-notas");
        let escolhida = destino.clone();
        cx.simulate_path_prompt_response(move |_| Some(vec![escolhida]));
        esperar_ate(cx, "a exportacao", |cx| {
            cx.run_until_parked();
            cx.update(|cx| notas.read(cx).exportacao.is_some())
        });
        let frase = cx.update(|cx| notas.read(cx).exportacao.clone().unwrap().1);
        // CALADO-OK: teste: a lista que nao foi gravada reprova na conferencia
        let csv = std::fs::read_to_string(destino.join("notas.csv")).unwrap_or_default();
        (frase, csv)
    };
    // no ambiente de teste a lista sai, e a frase diz que ela nao vale
    let (frase, csv) = exporta(cx, "ensaio");
    assert!(
        csv.contains(&teste) && frase.contains("de teste"),
        "{frase}"
    );
    k.sefin.ambiente = "producao".into();
    cx.update(|cx| notas.update(cx, |n, cx| n.definir_config(k, true, cx)));
    cx.run_until_parked();
    let (frase, csv) = exporta(cx, "contador");
    assert!(csv.is_empty() && frase.contains("são de teste"), "{frase}");
}

/// Limpar esquece o cliente anterior: o endereco digitado para o proximo, igual ao dele, sumia ao corrigir o documento.
#[gpui_kit::test]
fn depois_de_limpar_o_endereco_digitado_nao_some_com_o_documento(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    guardar_nota_com_endereco(&c);
    digitar(cx, &c, "nota-tomador-documento", "11222333000181");
    esperar(cx, &c, "o tomador da pasta", |n| {
        n.tomador_preenchido.is_some() && !n.dados.end_logradouro.is_empty()
    });
    let rua = cx.update(|cx| c.nova.read(cx).dados.end_logradouro.clone());
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.limpar(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    digitar(cx, &c, "nota-end-logradouro", &rua);
    digitar(cx, &c, "nota-tomador-documento", "52998224725");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.end_logradouro.clone()),
        rua
    );
}

/// So' a troca de empresa esvazia a tela: a mesma empresa com a pasta noutro lugar, ou a pasta de antes que nao grava mais, segue
/// com o que estava digitado.
#[gpui_kit::test]
fn mudar_a_pasta_nao_perde_o_digitado_que_nao_foi_guardado(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    preencher(cx, &c);
    let a = Config::ler(&c.arquivo).unwrap();
    let em = |nome: &str| {
        let mut k = a.clone();
        k.notas.pasta = (c._pasta.caminho().join(nome))
            .to_string_lossy()
            .into_owned();
        k
    };
    let trocar = |cx: &mut TestAppContext, k: &Config| {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova
                .update(cx, |n, cx| n.definir_config(k.clone(), true, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone())
    };
    assert_eq!(trocar(cx, &em("mesma-empresa")), "Maria de Teste");
    // a pasta em cima de um arquivo nao grava nada
    std::fs::write(c._pasta.caminho().join("arquivo"), b"x").unwrap();
    assert_eq!(trocar(cx, &em("arquivo/notas")), "Maria de Teste");
    let mut b = em("empresa-b");
    b.emitente.cnpj = "11222333000262".into();
    assert_eq!(trocar(cx, &b), "Maria de Teste");
}

/// A nota ficou sem resposta e a pessoa mudou so' a pasta: a nova tentativa ja' vai para a pasta nova. Trocada a empresa, ela espera.
#[gpui_kit::test]
fn a_tentativa_sem_resposta_segue_a_pasta_nova_da_mesma_empresa(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::SemResposta], true, 1120.);
    preencher(cx, &c);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "a nota sem resposta", |n| {
        matches!(n.fase, Fase::Pendente { .. })
    });
    let a = Config::ler(&c.arquivo).unwrap();
    let mut nova = a.clone();
    nova.notas.pasta = (c._pasta.caminho().join("pasta-nova"))
        .to_string_lossy()
        .into_owned();
    let mut b = nova.clone();
    b.emitente.cnpj = "11222333000262".into();
    for (config, espera) in [(&nova, false), (&b, true)] {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.definir_config(config.clone(), true, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert!(matches!(n.fase, Fase::Pendente { .. }));
            assert_eq!(n.config_que_espera.is_some(), espera);
            assert_eq!(n.config.notas.pasta, nova.notas.pasta);
        });
    }
}

/// O rascunho que ja' foi gravado nao se grava de novo ao fechar: outra janela pode ter posto o dela na mesma pasta. O que foi
/// digitado no ultimo instante, sim.
#[gpui_kit::test]
fn fechar_a_janela_so_grava_o_rascunho_que_falta(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, config) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (Arc::clone(&n.servicos), n.config.clone())
    });
    let na_pasta = || servicos.ler_rascunho(&config).map(|d| d.tomador_nome);
    let fechar = |cx: &mut TestAppContext| {
        let pode = cx
            .update_window(c.janela.into(), |_, window, cx| {
                c.raiz.update(cx, |r, cx| r.pode_fechar(window, cx))
            })
            .unwrap();
        assert!(pode);
    };
    digitar(cx, &c, "nota-tomador-nome", "Maria de Teste");
    cx.executor().advance_clock(Duration::from_millis(900));
    esperar(cx, &c, "o rascunho gravado", |n| !n.rascunho_por_gravar());
    assert_eq!(na_pasta().as_deref(), Some("Maria de Teste"));
    let mut da_outra = servicos.ler_rascunho(&config).unwrap();
    da_outra.tomador_nome = "Cliente da outra janela".into();
    servicos.gravar_rascunho(&config, &da_outra).unwrap();
    fechar(cx);
    assert_eq!(na_pasta().as_deref(), Some("Cliente da outra janela"));
    digitar(cx, &c, "nota-tomador-nome", "Digitado agora");
    fechar(cx);
    assert!(na_pasta().unwrap().contains("Digitado agora"));
}

fn a_empresa(c: &Cenario, cnpj: &str, pasta: &str) -> Config {
    let mut k = Config::ler(&c.arquivo).unwrap();
    k.emitente.cnpj = cnpj.into();
    k.notas.pasta = (c._pasta.caminho().join(pasta))
        .to_string_lossy()
        .into_owned();
    k
}

/// O rascunho da empresa por onde so' se passou nao entra no formulario da que ficou.
#[gpui_kit::test]
fn o_rascunho_da_empresa_do_meio_nao_vai_para_a_ultima(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    let d = a_empresa(&c, "12ABC34501DE35", "empresa-c");
    preencher(cx, &c);
    let servicos = cx.update(|cx| Arc::clone(&c.nova.read(cx).servicos));
    let dados = cx.update(|cx| c.nova.read(cx).dados.clone());
    std::fs::create_dir_all(&b.notas.pasta).unwrap();
    servicos.gravar_rascunho(&b, &dados).unwrap();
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
        assert_eq!(n.dados.tomador_nome, "");
    });
}

/// A resposta que chega depois de trocarem de empresa continua na tela, e diz de quem e'; a primeira digitacao a tira.
#[gpui_kit::test]
fn a_troca_de_empresa_nao_apaga_a_resposta_que_chegou(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::SemResposta], true, 1120.);
    preencher(cx, &c);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "a nota sem resposta", |n| {
        matches!(n.fase, Fase::Pendente { .. })
    });
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(b.clone(), true, window, cx);
            assert!(n.config_que_espera.is_some(), "controle: a troca espera");
            n.desistir(cx);
        });
    })
    .unwrap();
    let pasta = b.notas.pasta.clone();
    esperar(cx, &c, "a troca", move |n| n.config.notas.pasta == pasta);
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert_eq!(n.dados.tomador_nome, "");
        assert!(n.desistencia.is_some());
    });
    assert!(existe(cx, &c, "resposta-da-outra-empresa"));
    digitar(cx, &c, "nota-tomador-nome", "Outra pessoa");
    cx.run_until_parked();
    assert!(!existe(cx, &c, "resposta-da-outra-empresa"));
    assert!(!existe(cx, &c, "aviso-de-desistencia"));
}

/// Fechar com um envio no ar e as Configuracoes mexidas: o aviso diz que elas tambem se perdem.
#[test]
fn o_aviso_de_fechar_com_envio_no_ar_cita_as_configuracoes() {
    use crate::telas::raiz_nfe::texto_do_fechar_com_envio;
    for (config, cadastro) in [(false, false), (true, false), (false, true), (true, true)] {
        let texto = texto_do_fechar_com_envio(config, cadastro);
        assert_eq!(texto.contains("Configurações"), config);
        assert_eq!(
            texto.contains("cadastro") || texto.contains("produto"),
            cadastro
        );
    }
}

/// O arquivo de configuracao que sumiu (a pasta de rede fora) nao vira configuracao vazia na tela.
#[gpui_kit::test]
fn descartar_com_o_arquivo_sumido_fica_com_a_configuracao(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let salvo = |cx: &mut TestAppContext| cx.update(|cx| c.raiz.read(cx).salvo.clone());
    let antes = salvo(cx);
    assert!(!antes.emitente.cnpj.is_empty());
    std::fs::remove_file(&c.arquivo).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.raiz.update(cx, |r, cx| r.reler_o_arquivo(window, cx));
    })
    .unwrap();
    for _ in 0..15 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(salvo(cx) == antes);
}

/// Trocaram de empresa com a senha do certificado pedida: a nota conferida sai pela empresa dela, e a troca vale depois.
#[gpui_kit::test]
fn a_senha_digitada_depois_da_troca_emite_pela_empresa_conferida(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    c.cofre.apagar(CNPJ).unwrap();
    preencher(cx, &c);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "pedido de senha", |n| n.senha_pedida.is_some());
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova
            .update(cx, |n, cx| n.definir_config(b.clone(), true, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    digitar(cx, &c, "senha-da-emissao", SENHA);
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert!(n.config_que_espera.is_some());
        assert_eq!(n.dados.tomador_nome, "Maria de Teste");
    });
    clicar(cx, &c, "usar-senha");
    esperar(cx, &c, "autorizada", |n| {
        matches!(n.fase, Fase::Concluida(_))
    });
    let lista = Notas::abrir(&c.notas).unwrap().listar().unwrap();
    assert_eq!(lista.len(), 1, "a nota ficou na pasta da empresa conferida");
}

/// A pasta da empresa de antes deixa de gravar: um diretorio no lugar do arquivo do rascunho.
fn estragar_o_rascunho(c: &Cenario) -> std::path::PathBuf {
    let arquivo = c.notas.join(crate::modelo::rascunho::ARQUIVO);
    if arquivo.exists() {
        std::fs::remove_file(&arquivo).unwrap();
    }
    std::fs::create_dir_all(arquivo.join("x")).unwrap();
    arquivo
}

/// Sem guardar o que esta' na tela, a troca de empresa espera: a nota de uma nao sai pela outra, e a pessoa escolhe.
#[gpui_kit::test]
fn sem_guardar_o_rascunho_a_troca_de_empresa_espera_a_pessoa(cx: &mut TestAppContext) {
    for guardar in [true, false] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        preencher(cx, &c);
        let arquivo = estragar_o_rascunho(&c);
        let a = Config::ler(&c.arquivo).unwrap();
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova
                .update(cx, |n, cx| n.definir_config(b.clone(), true, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert!(existe(cx, &c, "nota-troca-presa"));
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert_eq!(n.config.emitente.cnpj, a.emitente.cnpj);
            assert_eq!(n.dados.tomador_nome, "Maria de Teste");
        });
        clicar(cx, &c, "emitir");
        assert!(!existe(cx, &c, "confirmar-emissao"));
        // esvaziar um instante, para redigitar, nao decide por ninguem
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                let digitado = n.dados.clone();
                let vazia = n.ctx.nota_nova();
                n.aplicar_dados(vazia, window, cx);
                n.mudou(cx);
                n.aplicar_dados(digitado, window, cx);
                n.mudou(cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert!(existe(cx, &c, "nota-troca-presa"));
        assert_eq!(c.emissor.total_de_chamadas(), 0);
        std::fs::remove_dir_all(&arquivo).unwrap();
        if guardar {
            clicar(cx, &c, "nota-troca-tentar");
        } else {
            // um rascunho de antes, ja' gravado: descartar tira ele tambem
            let (servicos, velho) = cx.update(|cx| {
                let n = c.nova.read(cx);
                (Arc::clone(&n.servicos), n.dados.clone())
            });
            servicos.gravar_rascunho(&a, &velho).unwrap();
            clicar(cx, &c, "nota-troca-descartar");
            let de_antes = a.clone();
            esperar_ate(cx, "o rascunho descartado", move |_| {
                servicos.ler_rascunho(&de_antes).is_none()
            });
        }
        cx.run_until_parked();
        assert!(!existe(cx, &c, "nota-troca-presa"));
        let servicos = cx.update(|cx| {
            let n = c.nova.read(cx);
            assert_eq!(n.config.emitente.cnpj, b.emitente.cnpj);
            assert_eq!(n.dados.tomador_nome, "");
            Arc::clone(&n.servicos)
        });
        assert_eq!(servicos.ler_rascunho(&a).is_some(), guardar);
        assert!(servicos.ler_rascunho(&b).is_none());
    }
}

/// O modelo que chega com a troca por aplicar nao passa por cima do rascunho da empresa nova sem perguntar.
#[gpui_kit::test]
fn o_modelo_nao_apaga_calado_o_rascunho_da_empresa_nova(cx: &mut TestAppContext) {
    // o rascunho que nao se le agora tambem nao se apaga sem perguntar
    for legivel in [true, false] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        std::fs::create_dir_all(&b.notas.pasta).unwrap();
        preencher(cx, &c);
        let servicos = cx.update(|cx| Arc::clone(&c.nova.read(cx).servicos));
        let modelo = cx.update(|cx| c.nova.read(cx).dados.clone());
        let mut da_b = modelo.clone();
        da_b.tomador_nome = "Cliente da B".into();
        servicos.gravar_rascunho(&b, &da_b).unwrap();
        if !legivel {
            let arquivo =
                std::path::Path::new(&b.notas.pasta).join(crate::modelo::rascunho::ARQUIVO);
            std::fs::write(arquivo, "{preso").unwrap();
        }
        clicar(cx, &c, "emitir");
        clicar(cx, &c, "confirmar-emissao");
        esperar(cx, &c, "a nota autorizada", |n| {
            matches!(n.fase, Fase::Concluida(_))
        });
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.definir_config(b.clone(), true, window, cx);
                assert!(n.config_que_espera.is_some(), "controle: a troca espera");
                let r = n.receber_modelo(modelo.clone(), window, cx);
                assert!(matches!(r, Modelo::PedirConfirmacao(_)));
                let esperado = if legivel { "Cliente da B" } else { "" };
                assert_eq!(n.dados.tomador_nome, esperado);
            });
        })
        .unwrap();
    }
}

/// Esvaziada a' mao com a troca presa, "Tentar guardar de novo" nao deixa para tras o rascunho gravado antes.
#[gpui_kit::test]
fn esvaziar_e_trocar_leva_o_rascunho_velho(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let velho = servicos.ler_rascunho(&a).unwrap();
    digitar(cx, &c, "nota-tomador-nome", "Maria da Silva");
    let arquivo = estragar_o_rascunho(&c);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.definir_config(b.clone(), true, window, cx);
            std::fs::remove_dir_all(&arquivo).unwrap();
            n.servicos.gravar_rascunho(&a, &velho).unwrap();
            let vazia = crate::modelo::nota::DadosNota {
                identidade: velho.identidade.clone(),
                ..n.ctx.nota_nova()
            };
            n.aplicar_dados(vazia, window, cx);
            n.mudou(cx);
            n.guardar_e_trocar(window, cx);
            assert_eq!(n.config.emitente.cnpj, b.emitente.cnpj);
            assert!(n.servicos.ler_rascunho(&a).is_none());
        });
    })
    .unwrap();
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

/// Uma nota digitada, ja' no rascunho da pasta. Devolve os servicos e a configuracao dela.
fn nota_gravada(cx: &mut TestAppContext, c: &Cenario) -> (Arc<Servicos>, Config) {
    digitar(cx, c, "nota-tomador-nome", "Maria de Teste");
    cx.executor().advance_clock(Duration::from_millis(900));
    esperar(cx, c, "o rascunho gravado", |n| !n.rascunho_por_gravar());
    let (servicos, a) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (Arc::clone(&n.servicos), n.config.clone())
    });
    assert!(servicos.ler_rascunho(&a).is_some());
    (servicos, a)
}

/// Apagou os campos e fechou, ou trocou de empresa, antes da pausa da gravacao: a nota de antes nao volta.
#[gpui_kit::test]
fn a_nota_esvaziada_no_ultimo_instante_nao_volta(cx: &mut TestAppContext) {
    for troca in [false, true] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let b = a_empresa(&c, "11222333000262", "empresa-b");
        std::fs::create_dir_all(&b.notas.pasta).unwrap();
        let da_b = servicos.ler_rascunho(&a).unwrap();
        servicos.gravar_rascunho(&b, &da_b).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                let vazia = n.ctx.nota_nova();
                n.aplicar_dados(vazia, window, cx);
                n.mudou(cx);
            });
        })
        .unwrap();
        if troca {
            configurar(cx, &c, &b);
        }
        assert!(fecha(cx, &c));
        assert!(servicos.ler_rascunho(&a).is_none());
        // fechar logo depois da troca nao apaga o rascunho que a empresa nova tinha
        assert!(servicos.ler_rascunho(&b).is_some());
    }
}

/// A mesma empresa mudou so' a pasta: a nota digitada vai para a nova, sem passar por cima do que ela ja' tem.
#[gpui_kit::test]
fn a_nota_digitada_vai_para_a_pasta_nova(cx: &mut TestAppContext) {
    for ocupada in [false, true] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        if ocupada {
            let mut dela = servicos.ler_rascunho(&a).unwrap();
            dela.tomador_nome = "Da pasta nova".into();
            dela.identidade = "outra-nota".into();
            servicos.gravar_rascunho(&nova, &dela).unwrap();
        }
        configurar(cx, &c, &nova);
        // com outro rascunho la', o da tela nao passa por cima, e fechar o perderia: pergunta
        assert_eq!(fecha(cx, &c), !ocupada);
        let nome = servicos.ler_rascunho(&nova).map(|d| d.tomador_nome);
        let esperado = if ocupada {
            "Da pasta nova"
        } else {
            "Maria de Teste"
        };
        assert_eq!(nome.as_deref(), Some(esperado));
    }
}

/// A pasta que nao grava: fechar pergunta antes, e liberada a pasta a nota vai para ela.
#[gpui_kit::test]
fn fechar_com_a_pasta_sem_gravar_pergunta_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado agora");
    let arquivo = estragar_o_rascunho(&c);
    assert!(!fecha(cx, &c), "fechou sem dizer que a nota se perde");
    assert!(existe(cx, &c, "dialog"));
    clicar(cx, &c, "cancel");
    std::fs::remove_dir_all(&arquivo).unwrap();
    assert!(fecha(cx, &c));
    assert!(servicos.ler_rascunho(&a).is_some());
}

/// O aviso do que nao veio da nota de modelo continua depois de reabrir a janela.
#[gpui_kit::test]
fn o_aviso_do_modelo_volta_com_o_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    let a = Config::ler(&c.arquivo).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            let mut modelo = n.ctx.nota_nova();
            modelo.tomador_nome = "Do modelo".into();
            n.usar_modelo(modelo, false, window, cx);
        });
    })
    .unwrap();
    assert!(existe(cx, &c, "veio-do-modelo"));
    configurar(cx, &c, &b);
    cx.run_until_parked();
    assert!(!existe(cx, &c, "veio-do-modelo"));
    configurar(cx, &c, &a);
    esperar(cx, &c, "o rascunho de volta", |n| {
        n.dados.tomador_nome == "Do modelo"
    });
    assert!(existe(cx, &c, "veio-do-modelo"));
}

/// Uma gravacao pendurada na pasta da rede: trocar de empresa devolve a tela no prazo, e a pessoa decide.
#[gpui_kit::test]
fn a_gravacao_pendurada_nao_congela_a_janela(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    preencher(cx, &c);
    let b = a_empresa(&c, "11222333000262", "empresa-b");
    let trava = cx.update(|cx| Arc::clone(&c.nova.read(cx).rascunho_gravado));
    let (pegou, espera) = std::sync::mpsc::channel();
    let (solta, soltar) = std::sync::mpsc::channel::<()>();
    let pendurada = std::thread::spawn(move || {
        let _presa = trava.lock().unwrap();
        pegou.send(()).unwrap();
        // CALADO-OK: teste: solta quando mandam, ou em 30 s
        let _ = soltar.recv_timeout(Duration::from_secs(30));
    });
    espera.recv().unwrap();
    let antes = std::time::Instant::now();
    configurar(cx, &c, &b);
    assert!(antes.elapsed() < Duration::from_secs(15), "a tela congelou");
    assert!(cx.update(|cx| c.nova.read(cx).troca_presa));
    solta.send(()).unwrap();
    pendurada.join().unwrap();
}

/// O que o aviso de fechar diz dos rascunhos que a pasta nao aceitou.
#[test]
fn o_aviso_de_fechar_diz_qual_rascunho_se_perde() {
    use crate::telas::raiz_nfe::RascunhosQueFaltam;
    assert!(RascunhosQueFaltam::default().texto().is_empty());
    let frases = RascunhosQueFaltam {
        perdidos: vec!["Nova nota", "Nova NF-e"],
        ocupados: vec!["Caixa"],
        antigos: vec!["Nova NF-e"],
        sem_emitente: vec!["Nova nota"],
    }
    .texto();
    assert!(frases[0].contains("(Nova nota, Nova NF-e)") && frases[0].contains("perdido"));
    assert!(frases[1].contains("(Nova nota)") && frases[1].contains("CNPJ"));
    assert!(frases[2].contains("(Caixa)") && frases[2].contains("já tem outro"));
    assert!(frases[3].contains("(Nova NF-e)") && frases[3].contains("aparece de novo"));
}

/// Esvaziou a nota e mudou so' a pasta: sai o rascunho da pasta de antes, e o da nova, que ninguem viu, fica.
#[gpui_kit::test]
fn a_nota_esvaziada_nao_apaga_o_rascunho_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let dela = servicos.ler_rascunho(&a).unwrap();
    servicos.gravar_rascunho(&nova, &dela).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            let vazia = n.ctx.nota_nova();
            n.aplicar_dados(vazia, window, cx);
            n.mudou(cx);
        });
    })
    .unwrap();
    configurar(cx, &c, &nova);
    assert!(fecha(cx, &c));
    assert!(servicos.ler_rascunho(&a).is_none());
    assert!(servicos.ler_rascunho(&nova).is_some());
}

/// A pasta de antes ja' nao gravava e a nova tem outro rascunho: o da nova fica, e a tela diz que o dela nao foi guardado.
#[gpui_kit::test]
fn a_nota_que_nao_gravava_nao_passa_por_cima_da_pasta_nova(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut dela = servicos.ler_rascunho(&a).unwrap();
    dela.tomador_nome = "Da pasta nova".into();
    dela.identidade = "outra-nota".into();
    servicos.gravar_rascunho(&nova, &dela).unwrap();
    estragar_o_rascunho(&c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado agora");
    configurar(cx, &c, &nova);
    cx.executor().advance_clock(Duration::from_millis(900));
    esperar(cx, &c, "a pasta ocupada", |n| {
        n.rascunho == crate::telas::nota::EstadoDoRascunho::Falhou && n.pasta_ocupada()
    });
    assert_eq!(servicos.ler_rascunho(&nova).as_ref(), Some(&dela));
    // continuar digitando nao decide nada: so' o botao
    digitar(cx, &c, "nota-tomador-nome", "Decidido");
    cx.executor().advance_clock(Duration::from_millis(900));
    esperar(cx, &c, "a pasta ainda ocupada", |n| {
        n.rascunho == crate::telas::nota::EstadoDoRascunho::Falhou
    });
    assert_eq!(servicos.ler_rascunho(&nova), Some(dela));
    clicar(cx, &c, "nota-rascunho-ficar");
    esperar(cx, &c, "o da tela na pasta", |n| !n.rascunho_por_gravar());
    assert!(!existe(cx, &c, "nota-rascunho-ocupado"));
    assert!(fecha(cx, &c));
    let nome = servicos.ler_rascunho(&nova).map(|d| d.tomador_nome);
    assert_eq!(nome.as_deref(), Some("Decidido"));
}

/// A pasta nova com outro rascunho, e ele ainda nao lido: o que se digita logo depois de limpar, ou de esvaziar a' mao, nao passa por
/// cima. "Abrir o da pasta" o poe na tela.
#[gpui_kit::test]
fn digitar_antes_de_ver_o_outro_rascunho_nao_passa_por_cima(cx: &mut TestAppContext) {
    for limpa in [true, false] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut dela = servicos.ler_rascunho(&a).unwrap();
        dela.tomador_nome = "Da pasta nova".into();
        dela.identidade = "outra-nota".into();
        servicos.gravar_rascunho(&nova, &dela).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                if limpa {
                    n.limpar(window, cx);
                } else {
                    let vazia = n.ctx.nota_nova();
                    n.aplicar_dados(vazia, window, cx);
                    n.mudou(cx);
                }
                n.dados.tomador_nome = "Digitado ja'".into();
                n.mudou(cx);
            });
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(900));
        esperar(cx, &c, "a pasta ocupada", |n| {
            n.rascunho == crate::telas::nota::EstadoDoRascunho::Falhou && n.pasta_ocupada()
        });
        assert_eq!(servicos.ler_rascunho(&nova).as_ref(), Some(&dela));
        clicar(cx, &c, "nota-rascunho-abrir");
        esperar(cx, &c, "o da pasta na tela", |n| {
            n.dados.tomador_nome == "Da pasta nova"
        });
        assert!(fecha(cx, &c));
        assert_eq!(servicos.ler_rascunho(&nova), Some(dela));
    }
}

/// Esvaziou a' mao, campo por campo, com outro rascunho na pasta nova: ele aparece na tela.
#[gpui_kit::test]
fn esvaziar_a_mao_abre_o_outro_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut dela = servicos.ler_rascunho(&a).unwrap();
    dela.tomador_nome = "Da pasta nova".into();
    dela.identidade = "outra-nota".into();
    servicos.gravar_rascunho(&nova, &dela).unwrap();
    configurar(cx, &c, &nova);
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nota-tomador-nome", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(900));
    let (janela, tela) = (c.janela, c.nova.clone());
    esperar_ate(cx, "o outro na tela", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.update(|cx| tela.read(cx).dados.tomador_nome == "Da pasta nova")
    });
    assert!(fecha(cx, &c));
    assert_eq!(servicos.ler_rascunho(&nova), Some(dela));
}

/// A pasta nova tem a MESMA nota, mudada por outra janela: a da tela nao passa por cima sem a pessoa mandar.
#[gpui_kit::test]
fn a_mesma_nota_mais_nova_na_pasta_nao_se_perde(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut la = servicos.ler_rascunho(&a).unwrap();
    la.descricao = "Escrito na outra janela".into();
    servicos.gravar_rascunho(&nova, &la).unwrap();
    configurar(cx, &c, &nova);
    assert!(!fecha(cx, &c));
    assert_eq!(servicos.ler_rascunho(&nova), Some(la));
}

/// A nota saiu e a pasta nao deixa apagar o rascunho dela: a tela avisa na hora, e fechar avisa de novo.
#[gpui_kit::test]
fn o_rascunho_que_nao_sai_da_pasta_se_avisa(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    nota_gravada(cx, &c);
    estragar_o_rascunho(&c);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.limpar(window, cx));
    })
    .unwrap();
    let janela = c.janela;
    esperar_ate(cx, "o aviso na tela", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.notifications(cx).len() == 1
        })
        .unwrap()
    });
    assert!(!fecha(cx, &c));
}

/// Sem CNPJ nem CPF na configuracao nao ha' rascunho: fechar diz isso, e nao que a pasta falhou.
#[gpui_kit::test]
fn sem_emitente_fechar_pergunta_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let mut sem = a_empresa(&c, "", "notas");
    sem.emitente.cpf.clear();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova
            .update(cx, |n, cx| n.definir_config(sem, false, window, cx));
    })
    .unwrap();
    digitar(cx, &c, "nota-tomador-nome", "Maria de Teste");
    assert!(!fecha(cx, &c));
}

/// A pasta so' mudou de lugar, com o rascunho de um instante antes: o que se digitou agora vai para ela, sem pergunta.
#[gpui_kit::test]
fn a_pasta_renomeada_recebe_o_que_se_digitou_agora(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    let (servicos, a) = nota_gravada(cx, &c);
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let antes = servicos.ler_rascunho(&a).unwrap();
    servicos.gravar_rascunho(&nova, &antes).unwrap();
    digitar(cx, &c, "nota-tomador-nome", "Digitado agora");
    configurar(cx, &c, &nova);
    assert!(fecha(cx, &c));
    let nome = servicos.ler_rascunho(&nova).map(|d| d.tomador_nome);
    assert_eq!(nome.as_deref(), Some("Digitado agora"));
}

/// A nota sai com a pasta nova ja' ocupada por outro rascunho: ele fica, e e' o que "Nova nota" abre.
#[gpui_kit::test]
fn emitir_com_a_pasta_ocupada_nao_apaga_o_outro_rascunho(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    preencher(cx, &c);
    let (servicos, a) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (Arc::clone(&n.servicos), n.config.clone())
    });
    let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    let mut outro = cx.update(|cx| c.nova.read(cx).dados.clone());
    outro.tomador_nome = "De outra nota".into();
    outro.identidade = "outra-nota".into();
    servicos.gravar_rascunho(&nova, &outro).unwrap();
    configurar(cx, &c, &nova);
    clicar(cx, &c, "emitir");
    clicar(cx, &c, "confirmar-emissao");
    esperar(cx, &c, "autorizada", |n| {
        matches!(n.fase, Fase::Concluida(_)) && !n.rascunho_por_gravar()
    });
    assert_eq!(servicos.ler_rascunho(&nova).as_ref(), Some(&outro));
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.nova_nota(window, cx));
    })
    .unwrap();
    esperar(cx, &c, "o outro rascunho na tela", |n| {
        n.dados.tomador_nome == "De outra nota"
    });
    assert_eq!(servicos.ler_rascunho(&nova), Some(outro));
}

/// A pasta mudou com a nota ja' autorizada na tela: o rascunho que a nova tinha continua la', e e' o que "Nova nota" abre. A copia
/// antiga da nota que saiu nao volta.
#[gpui_kit::test]
fn a_pasta_que_muda_com_a_nota_concluida_guarda_o_rascunho_dela(cx: &mut TestAppContext) {
    for da_propria in [false, true] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let mut la = servicos.ler_rascunho(&a).unwrap();
        assert!(!la.identidade.is_empty());
        preencher(cx, &c);
        let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        if !da_propria {
            la.tomador_nome = "De outra nota".into();
            la.identidade = "outra-nota".into();
        }
        servicos.gravar_rascunho(&nova, &la).unwrap();
        clicar(cx, &c, "emitir");
        clicar(cx, &c, "confirmar-emissao");
        esperar(cx, &c, "autorizada", |n| {
            matches!(n.fase, Fase::Concluida(_)) && !n.rascunho_por_gravar()
        });
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| n.nova_nota(window, cx));
        })
        .unwrap();
        for _ in 0..20 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        let nome = cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone());
        assert_eq!(nome, if da_propria { "" } else { "De outra nota" });
        assert_eq!(servicos.ler_rascunho(&nova).is_none(), da_propria);
    }
}

/// O rascunho da pasta nova nao se le agora: a nota sai, e a tela nao diz que ele ja' nao esta' la'.
#[test]
fn o_rascunho_que_nao_se_le_nao_conta_como_apagado() {
    use crate::telas::rascunho::{Alvo, Dela, Fez, Ultimo};
    let pasta = PastaTemporaria::nova("alvo-do-rascunho");
    let mut config = Config::default();
    config.notas.pasta = pasta.caminho().to_string_lossy().into_owned();
    std::fs::write(pasta.caminho().join("r.json"), "{preso").unwrap();
    let alvo = || {
        let ultimo = Ultimo::default();
        ultimo.guardou(b"antes".to_vec());
        Alvo {
            minha: "minha".into(),
            vendida: false,
            so_se_faltar: true,
            ultimo,
        }
    };
    let ha = |identidade: &str, bytes: &[u8]| {
        Some(Dela {
            identidade: identidade.into(),
            bytes: bytes.to_vec(),
        })
    };
    let tira = |alvo: &Alvo, dela: Option<Dela>| {
        let mut apagou = false;
        let fez = alvo.tirar(
            &config,
            "r.json",
            || dela,
            || {
                apagou = true;
                true
            },
        );
        (fez, apagou)
    };
    assert_eq!(tira(&alvo(), None), (Fez::Nao, false));
    assert_eq!(tira(&alvo(), ha("outra", b"x")), (Fez::Sim, false));
    assert_eq!(tira(&alvo(), ha("minha", b"antes")), (Fez::Sim, true));
    // a versao que a pessoa nao viu so' sai se a venda virou nota
    assert_eq!(tira(&alvo(), ha("minha", b"x")), (Fez::Sim, false));
    let vendida = Alvo {
        vendida: true,
        ..alvo()
    };
    assert_eq!(tira(&vendida, ha("minha", b"x")), (Fez::Sim, true));
    assert_eq!(tira(&vendida, ha("outra", b"x")), (Fez::Sim, false));
    // o que estava na tela quando a pessoa a limpou, e o que ela gravou antes disso, ela viu
    let descartada = alvo();
    descartada.ultimo.descartou(b"na tela".to_vec());
    for visto in [&b"na tela"[..], b"antes"] {
        assert_eq!(tira(&descartada, ha("minha", visto)), (Fez::Sim, true));
    }
    assert_eq!(tira(&descartada, ha("minha", b"x")), (Fez::Sim, false));
    // a tela que nunca gravou nada nao tem o que tirar
    let nunca = Alvo {
        minha: String::new(),
        ..alvo()
    };
    assert_eq!(tira(&nunca, None), (Fez::Sim, false));
    let grava =
        |dela: Option<Dela>| alvo().gravar(&config, "r.json", b"novo".to_vec(), || dela, || true);
    assert_eq!(grava(None), Fez::Ocupada);
    assert_eq!(grava(ha("", b"x")), Fez::Ocupada);
    assert_eq!(grava(ha("outra", b"x")), Fez::Ocupada);
    // a mesma nota: o que esta tela gravou, ou o que ela vai gravar; outro conteudo e' de outra janela
    assert_eq!(grava(ha("minha", b"antes")), Fez::Sim);
    assert_eq!(grava(ha("minha", b"novo")), Fez::Sim);
    assert_eq!(grava(ha("minha", b"de outra janela")), Fez::Ocupada);
    // a pasta vazia que nao grava nao esta' ocupada, e o que nao se gravou nao conta como gravado
    let a = alvo();
    for (deu, fez) in [(false, Fez::Nao), (true, Fez::Sim)] {
        let gravou = a.gravar(&config, "nao-ha.json", b"novo".to_vec(), || None, || deu);
        assert_eq!(gravou, fez);
        assert_eq!(tira(&a, ha("minha", b"novo")).1, deu);
    }
    // de volta a' tela vazia: a que saiu nao volta; a versao dela que a pessoa nao viu, sim, se nao virou nota
    assert!(!alvo().volta(&ha("minha", b"antes").unwrap()));
    assert!(alvo().volta(&ha("minha", b"x").unwrap()));
    assert!(!vendida.volta(&ha("minha", b"x").unwrap()));
    assert!(vendida.volta(&ha("outra", b"x").unwrap()));
}

/// A gravacao passou do prazo e terminou depois: a seguinte nao toma o rascunho da propria tela pelo de outra janela.
#[gpui_kit::test]
fn a_gravacao_que_demorou_nao_parece_de_outra_janela(cx: &mut TestAppContext) {
    let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
    digitar(cx, &c, "nota-tomador-nome", "Maria de Teste");
    let (servicos, config, trava) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (
            Arc::clone(&n.servicos),
            n.config.clone(),
            Arc::clone(&n.rascunho_gravado),
        )
    });
    let guardar = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            (c.nova).update(cx, |n, _| (n.guardar_o_rascunho_agora(), n.pasta_ocupada()))
        })
    };
    let presa = trava.lock().unwrap();
    assert_eq!(guardar(cx), (false, false));
    drop(presa);
    let (s2, c2) = (Arc::clone(&servicos), config.clone());
    esperar_ate(cx, "a gravacao atrasada", move |_| {
        s2.ler_rascunho(&c2).is_some()
    });
    digitar(cx, &c, "nota-tomador-nome", "Maria da Silva");
    assert_eq!(guardar(cx), (true, false));
    let nome = servicos.ler_rascunho(&config).map(|d| d.tomador_nome);
    assert_eq!(nome.as_deref(), Some("Maria da Silva"));
}

/// "Abrir o da pasta" com a pasta lenta, e a pessoa seguiu mexendo: o que ela fez depois do clique fica. Sem mexer, abre.
#[gpui_kit::test]
fn abrir_o_da_pasta_nao_leva_o_que_se_fez_depois_do_clique(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    for mexeu in [true, false] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let mut la = servicos.ler_rascunho(&a).unwrap();
        la.tomador_nome = "Da pasta".into();
        servicos.gravar_rascunho(&a, &la).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.abrir_o_da_pasta(window, cx);
                // o segundo clique nao le de novo
                n.abrir_o_da_pasta(window, cx);
                if mexeu {
                    n.dados.tomador_nome = "Digitado depois".into();
                    n.mudou(cx);
                }
            });
        })
        .unwrap();
        for _ in 0..15 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        let nome = cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone());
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

/// Descartar a nota da tela, no botao ou apagando os campos, nao apaga a versao dela que outra janela gravou: a tela a abre.
#[gpui_kit::test]
fn descartar_nao_apaga_a_versao_que_nao_se_viu(cx: &mut TestAppContext) {
    for no_botao in [true, false] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut la = servicos.ler_rascunho(&a).unwrap();
        la.descricao = "Escrito na outra janela".into();
        servicos.gravar_rascunho(&nova, &la).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                if no_botao {
                    return n.limpar(window, cx);
                }
                let vazia = crate::modelo::nota::DadosNota {
                    identidade: n.dados.identidade.clone(),
                    ..n.ctx.nota_nova()
                };
                n.aplicar_dados(vazia, window, cx);
                n.mudou(cx);
            });
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(900));
        let (janela, tela) = (c.janela, c.nova.clone());
        esperar_ate(cx, "a outra versao na tela", move |cx| {
            cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.update(|cx| tela.read(cx).dados.descricao == "Escrito na outra janela")
        });
        assert_eq!(servicos.ler_rascunho(&nova), Some(la));
    }
}

/// Esvaziar a nota na pasta nova tira so' o rascunho dela: o de outra fica, e a copia desta nao volta.
#[gpui_kit::test]
fn esvaziar_na_pasta_nova_tira_so_o_desta_nota(cx: &mut TestAppContext) {
    for da_propria in [false, true] {
        let c = cenario(cx, "restrita", &[Desfecho::Autorizada], true, 1120.);
        let (servicos, a) = nota_gravada(cx, &c);
        let nova = a_empresa(&c, &a.emitente.cnpj, "pasta-nova");
        std::fs::create_dir_all(&nova.notas.pasta).unwrap();
        let mut la = servicos.ler_rascunho(&a).unwrap();
        if !da_propria {
            la.identidade = "outra-nota".into();
        }
        servicos.gravar_rascunho(&nova, &la).unwrap();
        configurar(cx, &c, &nova);
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                let vazia = crate::modelo::nota::DadosNota {
                    identidade: n.dados.identidade.clone(),
                    ..n.ctx.nota_nova()
                };
                n.aplicar_dados(vazia, window, cx);
                n.mudou(cx);
            });
        })
        .unwrap();
        assert!(fecha(cx, &c));
        assert_eq!(servicos.ler_rascunho(&nova).is_none(), da_propria);
    }
}
