// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que uma pessoa apressada faz com os cadastros: clica em outro com um aberto, e edita o que outro programa ja' mudou.

use super::*;

fn nome_na_tela(cx: &mut TestAppContext, c: &Cenario) -> String {
    cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Nome))
}

/// Novo ou Editar com um cadastro aberto e mexido pergunta antes; sem mexer, troca direto.
#[gpui_kit::test]
fn abrir_outro_cadastro_pergunta_antes_de_largar_o_digitado(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cliente-editar-0");
    clicar(cx, &c, "cliente-editar-1");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::EditarCliente("maria".into()),
        "nada foi digitado: nao ha' o que perguntar"
    );
    digitar(cx, &c, "cliente-Nome", "MARIA DIGITADA");
    for id in ["cliente-editar-0", "cadastros-novo-cliente"] {
        clicar(cx, &c, id);
        assert_eq!(nome_na_tela(cx, &c), "MARIA DIGITADA", "{id}");
        clicar_no_dialogo(cx, &c, "cancel");
        assert_eq!(nome_na_tela(cx, &c), "MARIA DIGITADA", "{id}");
    }
    clicar(cx, &c, "cliente-editar-0");
    clicar_no_dialogo(cx, &c, "ok");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::EditarCliente("acme".into())
    );
    assert!(clientes_do_disco(&c)
        .iter()
        .all(|c| c.nome != "MARIA DIGITADA"));
}

/// O que o assistente gravou depois da leitura da tela nao e' desfeito pelo Guardar da tela.
#[gpui_kit::test]
fn o_cadastro_mudado_por_fora_nao_e_desfeito(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let cadastros = Cadastros::abrir(c.config.notas.pasta.trim()).unwrap();
    let mut maria = clientes_do_disco(&c)
        .into_iter()
        .find(|c| c.apelido == "maria")
        .unwrap();
    maria.email = "novo@exemplo.com.br".into();
    (cadastros.clientes())
        .gravar(maria, rustnf_app::cadastros::Modo::Trocar)
        .unwrap();
    // a lista da tela ainda e' a de antes
    clicar(cx, &c, "cliente-editar-1");
    digitar(cx, &c, "cliente-Nome", "Maria da Tela");
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let erro = cx
        .update(|cx| c.tela.read(cx).erro_geral.clone())
        .expect("a recusa e' dita");
    assert!(erro.contains("mudou"), "{erro}");
    let maria = clientes_do_disco(&c)
        .into_iter()
        .find(|c| c.apelido == "maria")
        .unwrap();
    assert_eq!(maria.email, "novo@exemplo.com.br");
    assert_ne!(maria.nome, "Maria da Tela");
}

/// Apagar um servico pergunta antes, e so' tira o servico daquela linha.
#[gpui_kit::test]
fn apagar_um_servico_pelo_botao_tira_so_ele(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cadastros-aba-1");
    let tela = c.tela.clone();
    esperar_ate(cx, "os servicos", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 3)
    });
    let sai = cx.update(|cx| c.tela.read(cx).servicos_achados[1].codigo.clone());
    clicar(cx, &c, "servico-apagar-1");
    clicar_no_dialogo(cx, &c, "cancel");
    assert_eq!(servicos_do_disco(&c).len(), 3);
    clicar(cx, &c, "servico-apagar-1");
    clicar_no_dialogo(cx, &c, "ok");
    let tela = c.tela.clone();
    esperar_ate(cx, "o servico apagado", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 2)
    });
    let ficaram = servicos_do_disco(&c);
    assert!(ficaram.len() == 2 && ficaram.iter().all(|s| s.codigo != sai));
}

/// So' vale a conferencia do que esta' na tela: outro arquivo, outra opcao ou outra pasta, e a resposta que chega depois nao conta.
#[gpui_kit::test]
fn a_conferencia_do_arquivo_de_antes_nao_se_importa(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let arquivo = |nome: &str, linhas: &str| {
        let a = c.pasta.caminho().join(nome);
        std::fs::write(&a, format!("apelido;documento;nome\n{linhas}")).unwrap();
        a.to_string_lossy().into_owned()
    };
    let a = arquivo("a.csv", "novo1;12345678909;Novo Um\n");
    let b = arquivo("b.csv", "maria;52998224725;Maria Trocada\n");
    clicar(cx, &c, "cadastros-importar-exportar");
    let conferir = |cx: &mut TestAppContext, caminho: &str| {
        let (tela, caminho) = (c.tela.clone(), caminho.to_string());
        cx.update_window(c.janela.into(), |_, window, cx| {
            tela.update(cx, |t, cx| {
                t.digitar_caminho(&caminho, window, cx);
                t.conferir_arquivo(window, cx);
            });
        })
        .unwrap();
    };
    let previsto = |cx: &mut TestAppContext| {
        for _ in 0..15 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        cx.update(|cx| match c.tela.read(cx).arquivos.conferido.clone() {
            Some(Conferido::Previsto { previsao, .. }) => Some((
                previsao.previsao.importacao.criados,
                previsao.previsao.importacao.substituidos,
                previsao.previsao.recusadas.len(),
            )),
            _ => None,
        })
    };
    // escolheu o B com o A ainda sendo lido: vale o B
    conferir(cx, &a);
    conferir(cx, &b);
    assert_eq!(previsto(cx), Some((0, 0, 1)));
    // com o A pronto na tela, escolher o B tira o A na hora: Importar nao grava o arquivo de antes
    conferir(cx, &a);
    assert_eq!(previsto(cx), Some((1, 0, 0)));
    conferir(cx, &b);
    assert!(!cx.update(|cx| c.tela.read(cx).arquivos.pode_importar()));
    // a opcao mudou com a leitura no ar: a previa e' a da opcao de agora
    clicar(cx, &c, "cadastros-substituir");
    assert!(cx.update(|cx| c.tela.read(cx).arquivos.substituir));
    assert_eq!(previsto(cx), Some((0, 1, 0)));
    // e a pasta mudou: a previa era do cadastro da outra
    let mut outra = c.config.clone();
    outra.notas.pasta = (c.pasta.caminho().join("outra"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&outra.notas.pasta).unwrap();
    conferir(cx, &a);
    cx.update(|cx| {
        c.tela
            .update(cx, |t, cx| t.definir_config(outra.clone(), true, cx))
    });
    assert_eq!(previsto(cx), None);
}

/// A importacao que termina depois de a pasta mudar avisa de onde e', e nao mexe no que a tela mostra agora.
#[gpui_kit::test]
fn a_importacao_que_volta_noutra_pasta_so_avisa(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let a = c.pasta.caminho().join("a.csv");
    std::fs::write(&a, "apelido;documento;nome\nnovo1;12345678909;Novo Um\n").unwrap();
    clicar(cx, &c, "cadastros-importar-exportar");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.digitar_caminho(&a.to_string_lossy(), window, cx);
            t.conferir_arquivo(window, cx);
        });
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o arquivo conferido", move |cx| {
        cx.update(|cx| tela.read(cx).arquivos.pode_importar())
    });
    let mut outra = c.config.clone();
    outra.notas.pasta = (c.pasta.caminho().join("outra"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&outra.notas.pasta).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.importar_agora(window, cx);
            t.definir_config(outra.clone(), true, cx);
        });
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o fim da importacao", move |cx| {
        cx.update(|cx| !tela.read(cx).salvando)
    });
    cx.run_until_parked();
    assert_eq!(clientes_do_disco(&c).len(), 5, "entrou na pasta dela");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).arquivos.resultado.clone()),
        None
    );
    assert_eq!(cx.update(|cx| c.tela.read(cx).total_de_clientes), 0);
    let avisos = cx
        .update_window(c.janela.into(), |_, window, cx| {
            window.notifications(cx).len()
        })
        .unwrap();
    assert_eq!(avisos, 1);
}

/// Trocaram de empresa com o cliente gravando: o aviso de perda so' aparece se a pessoa seguiu digitando depois do Guardar.
#[gpui_kit::test]
fn a_troca_de_empresa_so_avisa_o_que_se_perdeu_mesmo(cx: &mut TestAppContext) {
    for mexe in [false, true] {
        let c = cenario(cx);
        aberta(cx, &c, 4);
        novo_cliente(cx, &c, "novo1", "Novo Um", "12345678909");
        let mut outra = c.config.clone();
        outra.emitente.cnpj = "11222333000262".into();
        outra.notas.pasta = (c.pasta.caminho().join("outra"))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&outra.notas.pasta).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.tela.update(cx, |t, cx| {
                t.guardar_cliente(window, cx);
                assert!(t.salvando);
                if mexe {
                    t.form_cliente.definir(CampoCliente::Nome, "Novo Um Silva");
                }
                t.definir_config(outra.clone(), true, cx);
            });
        })
        .unwrap();
        let tela = c.tela.clone();
        esperar_ate(cx, "o fim da gravacao", move |cx| {
            cx.update(|cx| !tela.read(cx).salvando)
        });
        cx.run_until_parked();
        assert_eq!(clientes_do_disco(&c).len(), 5, "entrou na pasta dele");
        let (_, aviso) = cx.update(|cx| c.tela.read(cx).aviso.clone()).unwrap();
        assert!(aviso.contains("O cliente 'novo1' foi guardado"), "{aviso}");
        assert_eq!(aviso.contains("não foi guardado"), mexe, "{aviso}");
    }
}

/// A gravacao falha depois da troca de empresa: o aviso fica na tela, com o nome do cadastro e o motivo.
#[gpui_kit::test]
fn o_cadastro_que_falha_depois_da_troca_de_empresa_deixa_aviso(cx: &mut TestAppContext) {
    for servico in [false, true] {
        let c = cenario(cx);
        aberta(cx, &c, 4);
        let mut outra = c.config.clone();
        outra.emitente.cnpj = "11222333000262".into();
        outra.notas.pasta = (c.pasta.caminho().join("outra"))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&outra.notas.pasta).unwrap();
        let (arquivo, quem) = if servico {
            ("servicos.json", "O serviço 'S-9' não foi guardado")
        } else {
            novo_cliente(cx, &c, "novo1", "Novo Um", "12345678909");
            ("clientes.json", "O cliente 'novo1' não foi guardado")
        };
        let cadastros = std::path::Path::new(c.config.notas.pasta.trim()).join("cadastros");
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.tela.update(cx, |t, cx| {
                if servico {
                    let mut f = crate::modelo::cadastro_form::FormServico::novo();
                    f.definir(crate::modelo::cadastro_form::CampoServico::Codigo, "S-9");
                    t.novo_servico_com(f, window, cx);
                }
                std::fs::write(cadastros.join(arquivo), "{estragado").unwrap();
                if servico {
                    t.guardar_servico(window, cx);
                } else {
                    t.guardar_cliente(window, cx);
                }
                assert!(t.salvando);
                t.definir_config(outra.clone(), true, cx);
            });
        })
        .unwrap();
        let tela = c.tela.clone();
        esperar_ate(cx, "o fim da gravacao", move |cx| {
            cx.update(|cx| !tela.read(cx).salvando)
        });
        cx.run_until_parked();
        let (_, aviso) = cx.update(|cx| c.tela.read(cx).aviso.clone()).unwrap();
        assert!(aviso.contains(quem), "{aviso}");
    }
}

/// A mesma empresa mudou so' a pasta enquanto o cadastro novo gravava, e a pessoa seguiu digitando: o Guardar seguinte o cria na pasta
/// nova, com o que ela digitou.
#[gpui_kit::test]
fn o_cadastro_que_se_digita_entra_na_pasta_nova(cx: &mut TestAppContext) {
    use crate::modelo::cadastro_form::{CampoServico, FormServico};
    for servico in [false, true] {
        let c = cenario(cx);
        aberta(cx, &c, 4);
        let nova = c.pasta.caminho().join("notas-novas");
        std::fs::create_dir_all(&nova).unwrap();
        let mut config = c.config.clone();
        config.notas.pasta = nova.to_string_lossy().into_owned();
        if servico {
            let modelo = servicos_do_disco(&c)[0].clone();
            let mut f = FormServico::do_servico(&modelo);
            f.definir(CampoServico::Codigo, "S-9");
            cx.update_window(c.janela.into(), |_, window, cx| {
                c.tela.update(cx, |t, cx| t.novo_servico_com(f, window, cx));
            })
            .unwrap();
        } else {
            novo_cliente(cx, &c, "novo1", "Novo Um", "12345678909");
        }
        for vez in 0..2 {
            cx.update_window(c.janela.into(), |_, window, cx| {
                c.tela.update(cx, |t, cx| {
                    if servico {
                        t.guardar_servico(window, cx);
                    } else {
                        t.guardar_cliente(window, cx);
                    }
                    assert!(t.salvando);
                    if vez == 0 {
                        t.form_servico.definir(CampoServico::Descricao, "Depois");
                        t.form_cliente.definir(CampoCliente::Nome, "Novo Depois");
                        t.definir_config(config.clone(), true, cx);
                    }
                });
            })
            .unwrap();
            let tela = c.tela.clone();
            esperar_ate(cx, "o fim da gravacao", move |cx| {
                cx.update(|cx| !tela.read(cx).salvando)
            });
            cx.run_until_parked();
        }
        let la = Cadastros::abrir(&nova).unwrap();
        let achou = if servico {
            la.servicos().listar("").unwrap()[0].descricao == "Depois"
        } else {
            la.clientes().listar("").unwrap()[0].nome == "Novo Depois"
        };
        assert!(achou, "servico={servico}");
    }
}

/// O Apagar termina depois da troca de empresa: o cadastro de mesmo nome que se edita na outra continua aberto, e o aviso diz de onde
/// saiu o apagado.
#[gpui_kit::test]
fn o_apagar_da_outra_empresa_nao_fecha_o_cadastro_desta(cx: &mut TestAppContext) {
    for servico in [false, true] {
        let c = cenario(cx);
        aberta(cx, &c, 4);
        let (um, outro) = (
            clientes_do_disco(&c)[0].clone(),
            servicos_do_disco(&c)[0].clone(),
        );
        let mut config = c.config.clone();
        config.emitente.cnpj = "11222333000262".into();
        config.notas.pasta = (c.pasta.caminho().join("outra"))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&config.notas.pasta).unwrap();
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.tela.update(cx, |t, cx| {
                if servico {
                    t.apagar_servico(&outro.codigo, window, cx);
                } else {
                    t.apagar_cliente(&um.apelido, window, cx);
                }
                t.definir_config(config.clone(), true, cx);
                // a lista que a tela ainda tem faz as vezes da pasta nova com o mesmo nome
                t.clientes = vec![um.clone()];
                t.servicos_achados = vec![outro.clone()];
                if servico {
                    t.editar_servico(&outro.codigo, window, cx);
                } else {
                    t.editar_cliente(&um.apelido, window, cx);
                }
                assert!(t.edicao != Edicao::Nenhuma);
            });
        })
        .unwrap();
        let tela = c.tela.clone();
        esperar_ate(cx, "o aviso do apagado", move |cx| {
            cx.update(|cx| {
                (tela.read(cx).aviso.as_ref())
                    .is_some_and(|(_, a)| a.contains("foi apagado do cadastro da pasta"))
            })
        });
        assert!(
            cx.update(|cx| c.tela.read(cx).edicao != Edicao::Nenhuma),
            "servico={servico}"
        );
    }
}

/// O Apagar falha depois da troca de pasta: o aviso fica na tela, com o nome do cadastro e o motivo.
#[gpui_kit::test]
fn o_apagar_que_falha_depois_da_troca_de_pasta_deixa_aviso(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let (um, outro) = (
        clientes_do_disco(&c)[0].clone(),
        servicos_do_disco(&c)[0].clone(),
    );
    let cadastros = std::path::Path::new(c.config.notas.pasta.trim()).join("cadastros");
    for arquivo in ["clientes.json", "servicos.json"] {
        std::fs::write(cadastros.join(arquivo), "{estragado").unwrap();
    }
    let mut nova = c.config.clone();
    nova.notas.pasta = (c.pasta.caminho().join("notas-novas"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&nova.notas.pasta).unwrap();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.tela.update(cx, |t, cx| {
            t.apagar_cliente(&um.apelido, window, cx);
            t.apagar_servico(&outro.codigo, window, cx);
            t.definir_config(nova.clone(), true, cx);
        });
    })
    .unwrap();
    let quem = [
        format!(
            "O cliente '{}' não foi apagado do cadastro da pasta",
            um.apelido
        ),
        format!(
            "O serviço '{}' não foi apagado do cadastro da pasta",
            outro.codigo
        ),
    ];
    let tela = c.tela.clone();
    esperar_ate(cx, "os dois avisos", move |cx| {
        cx.update(|cx| {
            (tela.read(cx).aviso.as_ref())
                .is_some_and(|(_, a)| quem.iter().all(|q| a.contains(q.as_str())))
        })
    });
}
