// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela dos cadastros de clientes e de servicos e do "Escolher" na Nova nota e na Nova NF-e, no ambiente de
//! teste do GPUI, com os cadastros que a demonstracao semeia pela camada de aplicacao, cofre em memoria e pasta temporaria.
//! Nenhum toca o cofre real, a pasta do usuario nem a rede.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle};
use rustnf_app::cadastros::{Cadastros, Cliente, Formato, Servico};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;

use super::cadastros::{Aba, Conferido, Edicao, Leitura, TelaCadastros};
use super::nfe_nova::NovaNfe;
use super::nota::NovaNota;
use super::testes_nota::{abrir_janela, SemConexao, CNPJ, SENHA};
use super::testes_notas::esperar_ate;
use super::{Raiz, Tela};
use crate::demonstracao_cadastros::{semear_cadastros, RoteiroCadastros};
use crate::modelo::cadastro_form::{CampoCliente, CampoServico};
use crate::modelo::nfe_fiscal::Contribuinte;
use crate::servicos::Servicos;
use crate::testes_comuns::PastaTemporaria;

struct Cenario {
    janela: WindowHandle<gpui_kit::base::Root>,
    raiz: Entity<Raiz>,
    tela: Entity<TelaCadastros>,
    nova: Entity<NovaNota>,
    nova_nfe: Entity<NovaNfe>,
    config: Config,
    pasta: PastaTemporaria,
}

fn cenario_de(
    cx: &mut TestAppContext,
    roteiro: RoteiroCadastros,
    com_pasta: bool,
    largura: f32,
) -> Cenario {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-cadastros");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let notas = if com_pasta {
        format!(
            "[notas]\npasta = '{}'\n",
            pasta.caminho().join("notas").to_string_lossy()
        )
    } else {
        String::new()
    };
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"OFICINA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [sefin]\npfx = '{}'\n{notas}\
         [nfe]\nambiente = \"homologacao\"\nuf = \"SP\"\nie = \"111111111111\"\ncrt = 1\nserie = \"1\"\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n",
        pfx.to_string_lossy(),
    );
    let config = Config::de_texto(&texto).unwrap();
    let arq = pasta.caminho().join("rustnf.toml");
    config.salvar(&arq).unwrap();
    if com_pasta {
        semear_cadastros(&config, roteiro).unwrap();
    }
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
            Arc::new(chrono::Utc::now),
        )
        .com_intervalo(Duration::ZERO),
    );
    let (janela, raiz) = abrir_janela(cx, servicos, largura, 3200.);
    cx.run_until_parked();
    let (tela, nova, nova_nfe) = cx.update(|cx| {
        let r = raiz.read(cx);
        (r.cadastros.clone(), r.nova.clone(), r.nova_nfe.clone())
    });
    Cenario {
        janela,
        raiz,
        tela,
        nova,
        nova_nfe,
        config,
        pasta,
    }
}

fn cenario(cx: &mut TestAppContext) -> Cenario {
    cenario_de(cx, RoteiroCadastros::Normal, true, 1500.)
}

fn mostrar(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Cadastros, cx)));
    cx.run_until_parked();
}

/// A tela aberta, com a lista lida (`clientes` clientes na pasta).
fn aberta(cx: &mut TestAppContext, c: &Cenario, clientes: usize) {
    mostrar(cx, c);
    esperar_a_lista(cx, c, clientes);
}

fn esperar_a_lista(cx: &mut TestAppContext, c: &Cenario, clientes: usize) {
    let tela = c.tela.clone();
    esperar_ate(cx, "a lista de clientes", move |cx| {
        cx.update(|cx| {
            let t = tela.read(cx);
            t.leitura == Leitura::Pronta && t.total_de_clientes == clientes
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

/// Clica num botao de dentro do dialogo aberto (`ok` ou `cancel`).
fn clicar_no_dialogo(cx: &mut TestAppContext, c: &Cenario, botao: &'static str) {
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.within("dialog").click(botao, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn clientes_do_disco(c: &Cenario) -> Vec<Cliente> {
    Cadastros::abrir(c.config.notas.pasta.trim())
        .unwrap()
        .clientes()
        .listar("")
        .unwrap()
}

fn servicos_do_disco(c: &Cenario) -> Vec<Servico> {
    Cadastros::abrir(c.config.notas.pasta.trim())
        .unwrap()
        .servicos()
        .listar("")
        .unwrap()
}

fn esperar_de_novo_sem_salvar(cx: &mut TestAppContext, c: &Cenario) {
    let tela = c.tela.clone();
    esperar_ate(cx, "o fim do guardar", move |cx| {
        cx.update(|cx| !tela.read(cx).salvando)
    });
}

/// Abre o formulario de cliente novo e digita apelido, nome e documento.
fn novo_cliente(cx: &mut TestAppContext, c: &Cenario, apelido: &str, nome: &str, documento: &str) {
    clicar(cx, c, "cadastros-novo-cliente");
    digitar(cx, c, "cliente-Apelido", apelido);
    digitar(cx, c, "cliente-Nome", nome);
    digitar(cx, c, "cliente-Documento", documento);
}

// ---------------------------------------------------------------- a tela

#[gpui_kit::test]
fn a_tela_tem_as_duas_abas_e_lista_os_clientes_e_os_servicos(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    assert!(existe(cx, &c, "cadastros-aba-0"));
    assert!(existe(cx, &c, "cadastros-aba-1"));
    assert!(existe(cx, &c, "cliente-editar-3"));
    assert!(!existe(cx, &c, "cliente-editar-4"));
    let apelidos: Vec<String> = cx.update(|cx| {
        c.tela
            .read(cx)
            .clientes
            .iter()
            .map(|c| c.apelido.clone())
            .collect()
    });
    assert_eq!(apelidos, ["acme", "maria", "mercado", "padaria"]);
    // a outra aba
    clicar(cx, &c, "cadastros-aba-1");
    let tela = c.tela.clone();
    esperar_ate(cx, "os servicos", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 3)
    });
    assert_eq!(cx.update(|cx| c.tela.read(cx).aba), Aba::Servicos);
    assert!(existe(cx, &c, "servico-editar-2"));
    assert!(!existe(cx, &c, "cliente-editar-0"));
}

#[gpui_kit::test]
fn a_busca_e_a_da_aplicacao_e_a_lista_vazia_oferece_o_primeiro_cadastro(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    digitar(cx, &c, "cadastros-busca", "pao quente");
    let tela = c.tela.clone();
    esperar_ate(cx, "a busca", move |cx| {
        cx.update(|cx| tela.read(cx).clientes.len() == 1)
    });
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).clientes[0].apelido.clone()),
        "padaria"
    );
    // o total da aba nao muda com a busca
    assert_eq!(cx.update(|cx| c.tela.read(cx).total_de_clientes), 4);
    // sem cadastro nenhum, a tela explica para que serve e oferece "Cliente novo" e "Importar"
    let vazio = cenario_de(cx, RoteiroCadastros::Vazio, true, 1500.);
    aberta(cx, &vazio, 0);
    assert!(existe(cx, &vazio, "cadastros-vazio"));
    assert!(existe(cx, &vazio, "cadastros-vazio-novo-cliente"));
    assert!(existe(cx, &vazio, "cadastros-vazio-importar"));
    clicar(cx, &vazio, "cadastros-vazio-novo-cliente");
    assert_eq!(
        cx.update(|cx| vazio.tela.read(cx).edicao.clone()),
        Edicao::NovoCliente
    );
}

#[gpui_kit::test]
fn sem_pasta_de_notas_a_tela_explica_e_leva_as_configuracoes(cx: &mut TestAppContext) {
    let c = cenario_de(cx, RoteiroCadastros::Normal, false, 1500.);
    mostrar(cx, &c);
    assert!(existe(cx, &c, "cadastros-ir-configuracoes"));
    assert!(!existe(cx, &c, "cadastros-aba-0"));
    clicar(cx, &c, "cadastros-ir-configuracoes");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Configuracoes);
}

// ---------------------------------------------------------------- cliente

#[gpui_kit::test]
fn cliente_com_documento_errado_mostra_o_erro_ao_lado_do_campo_e_nao_grava(
    cx: &mut TestAppContext,
) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    novo_cliente(cx, &c, "padaria2", "Padaria Dois LTDA", "11222333000182");
    // ao sair do campo, o digito ja e' conferido (pela aplicacao)
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| {
            t.sair_do_campo_cliente(CampoCliente::Documento, cx)
        });
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| c
            .tela
            .read(cx)
            .erro_do_campo_cliente(CampoCliente::Documento)),
        Some("O dígito verificador não confere".to_string())
    );
    // e guardar recusa, com o mesmo erro ao lado do mesmo campo
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    assert_eq!(
        cx.update(|cx| c
            .tela
            .read(cx)
            .erro_do_campo_cliente(CampoCliente::Documento)),
        Some("O dígito verificador não confere".to_string())
    );
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::NovoCliente
    );
    assert_eq!(clientes_do_disco(&c).len(), 4, "nada foi gravado");
}

#[gpui_kit::test]
fn cliente_valido_aparece_na_lista_e_o_apelido_repetido_e_recusado(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    novo_cliente(cx, &c, "joao", "Joao de Ensaio", "12345678909");
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    esperar_a_lista(cx, &c, 5);
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::Nenhuma
    );
    assert!(cx.update(|cx| c.tela.read(cx).clientes.iter().any(|c| c.apelido == "joao")));
    assert_eq!(clientes_do_disco(&c).len(), 5);
    // o mesmo apelido, em maiuscula: a aplicacao recusa e a tela diz ao lado do apelido, em palavras
    novo_cliente(cx, &c, "JOAO", "Outro Joao", "52998224725");
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let erro = cx
        .update(|cx| c.tela.read(cx).erro_do_campo_cliente(CampoCliente::Apelido))
        .expect("o apelido repetido e' recusado");
    assert!(
        erro.starts_with("Já existe um cliente com o apelido 'JOAO'"),
        "{erro}"
    );
    assert_eq!(clientes_do_disco(&c).len(), 5);
}

#[gpui_kit::test]
fn o_apelido_e_sugerido_pelo_nome_ate_a_pessoa_escrever_o_dela(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cadastros-novo-cliente");
    digitar(cx, &c, "cliente-Nome", "Joao da Silva LTDA");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Apelido)),
        "Joao da Silva"
    );
    digitar(cx, &c, "cliente-Apelido", "joaozinho");
    digitar(cx, &c, "cliente-Nome", "Joao da Silva Junior LTDA");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Apelido)),
        "joaozinho",
        "o que a pessoa escreveu vale"
    );
}

#[gpui_kit::test]
fn editar_troca_o_cadastro_e_o_apelido_nao_muda(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.editar_cliente("maria", window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).edicao.clone()),
        Edicao::EditarCliente("maria".into())
    );
    // dentro do formulario o documento aparece inteiro, para a pessoa conferir
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Documento)),
        "529.982.247-25"
    );
    // o apelido do cadastro que ja existe nao e' editavel: digitar nele nao muda nada
    digitar(cx, &c, "cliente-Apelido", "outro");
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).texto_do_cliente(CampoCliente::Apelido)),
        "maria"
    );
    digitar(cx, &c, "cliente-Nome", "Maria Editada");
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let maria = clientes_do_disco(&c)
        .into_iter()
        .find(|c| c.apelido == "maria")
        .unwrap();
    assert_eq!(maria.nome, "Maria Editada");
    assert_eq!(clientes_do_disco(&c).len(), 4);
}

#[gpui_kit::test]
fn editar_o_que_outro_processo_apagou_e_dito_em_palavras_e_a_lista_le_de_novo(
    cx: &mut TestAppContext,
) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.editar_cliente("maria", window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    // o assistente (outro processo) apaga o cliente enquanto a pessoa edita
    Cadastros::abrir(c.config.notas.pasta.trim())
        .unwrap()
        .clientes()
        .apagar("maria")
        .unwrap();
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let erro = cx
        .update(|cx| c.tela.read(cx).erro_geral.clone())
        .expect("o erro e' dito");
    assert!(erro.contains("não está mais no cadastro"), "{erro}");
    // a lista leu de novo
    esperar_a_lista(cx, &c, 3);
    assert_eq!(clientes_do_disco(&c).len(), 3, "nada foi recriado");
}

#[gpui_kit::test]
fn apagar_pergunta_antes_e_so_apaga_ao_confirmar(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cliente-apagar-0");
    assert!(existe(cx, &c, "dialog"), "o dialogo de confirmacao abriu");
    assert_eq!(clientes_do_disco(&c).len(), 4, "abrir o dialogo nao apaga");
    // Manter
    clicar_no_dialogo(cx, &c, "cancel");
    assert_eq!(clientes_do_disco(&c).len(), 4);
    // Apagar
    clicar(cx, &c, "cliente-apagar-0");
    clicar_no_dialogo(cx, &c, "ok");
    esperar_a_lista(cx, &c, 3);
    assert!(clientes_do_disco(&c).iter().all(|c| c.apelido != "acme"));
}

#[gpui_kit::test]
fn o_cliente_do_exterior_troca_o_documento_pelo_nif(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cadastros-novo-cliente");
    assert!(existe(cx, &c, "cliente-Documento"));
    assert!(!existe(cx, &c, "cliente-Nif"));
    clicar(cx, &c, "cliente-exterior");
    assert!(cx.update(|cx| c.tela.read(cx).form_cliente.exterior));
    assert!(existe(cx, &c, "cliente-Nif"));
    assert!(!existe(cx, &c, "cliente-Documento"));
    assert!(existe(cx, &c, "cliente-CodPostal"));
}

// ---------------------------------------------------------------- servico

#[gpui_kit::test]
fn o_servico_novo_confere_e_aparece_na_lista(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    clicar(cx, &c, "cadastros-aba-1");
    let tela = c.tela.clone();
    esperar_ate(cx, "os servicos", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 3)
    });
    clicar(cx, &c, "cadastros-novo-servico");
    digitar(cx, &c, "servico-Codigo", "limpeza");
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| {
            t.digitar_servico(
                CampoServico::Descricao,
                "Limpeza do equipamento",
                window,
                cx,
            );
        });
    })
    .unwrap();
    digitar(cx, &c, "servico-Ctribnac", "1401");
    // codigo incompleto: a aplicacao recusa, ao lado do campo
    clicar(cx, &c, "servico-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    assert_eq!(
        cx.update(|cx| c
            .tela
            .read(cx)
            .erro_do_campo_servico(CampoServico::Ctribnac)),
        Some("Informe o código de tributação nacional, 6 dígitos".to_string())
    );
    assert_eq!(servicos_do_disco(&c).len(), 3);
    digitar(cx, &c, "servico-Ctribnac", "140101");
    digitar(cx, &c, "servico-Valor", "1234,5");
    clicar(cx, &c, "servico-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    let tela = c.tela.clone();
    esperar_ate(cx, "o servico na lista", move |cx| {
        cx.update(|cx| tela.read(cx).servicos_achados.len() == 4)
    });
    let s = servicos_do_disco(&c)
        .into_iter()
        .find(|s| s.codigo == "limpeza")
        .unwrap();
    assert_eq!(
        (s.ctribnac.as_str(), s.valor.as_str()),
        ("140101", "1234.50")
    );
}

// ---------------------------------------------------------------- importar e exportar

#[gpui_kit::test]
fn importar_com_uma_linha_ruim_nao_grava_nada_e_lista_a_linha(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let ruim = c.pasta.caminho().join("ruim.csv");
    std::fs::write(
        &ruim,
        "apelido;documento;nome\nok1;12345678909;Bom Um\nruim;11222333000182;Digito errado\n",
    )
    .unwrap();
    clicar(cx, &c, "cadastros-importar-exportar");
    let tela = c.tela.clone();
    let caminho = ruim.to_string_lossy().into_owned();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| {
            t.digitar_caminho(&caminho, window, cx);
            t.conferir_arquivo(window, cx);
        });
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o arquivo conferido", move |cx| {
        cx.update(|cx| tela.read(cx).arquivos.conferido.is_some())
    });
    let conferido = cx.update(|cx| c.tela.read(cx).arquivos.conferido.clone().unwrap());
    let Conferido::Previsto { previsao, .. } = conferido else {
        panic!("{conferido:?}");
    };
    assert_eq!(previsao.previsao.recusadas.len(), 1);
    assert!(
        previsao.previsao.recusadas[0].starts_with("linha 3: documento: o digito verificador"),
        "{:?}",
        previsao.previsao.recusadas
    );
    assert!(!cx.update(|cx| c.tela.read(cx).arquivos.pode_importar()));
    assert!(existe(cx, &c, "cadastros-linhas-recusadas"));
    // mesmo forcando, nada entra: nem a linha boa
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.importar_agora(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(clientes_do_disco(&c).len(), 4);
}

#[gpui_kit::test]
fn importar_mostra_antes_quantos_entram_e_o_resultado_em_palavras(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let bom = c.pasta.caminho().join("bom.csv");
    std::fs::write(
        &bom,
        "apelido;documento;nome\nmaria;52998224725;Maria Trocada\nnovo1;12345678909;Novo Um\nnovo2;11222333000181;Novo Dois\n",
    )
    .unwrap();
    clicar(cx, &c, "cadastros-importar-exportar");
    let (tela, caminho) = (c.tela.clone(), bom.to_string_lossy().into_owned());
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| {
            t.digitar_caminho(&caminho, window, cx);
            t.conferir_arquivo(window, cx);
        });
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "o arquivo conferido", move |cx| {
        cx.update(|cx| tela.read(cx).arquivos.conferido.is_some())
    });
    // "maria" ja existe e "substituir" esta desligado: a aplicacao recusa a linha, e nada pode ser importado
    let Some(Conferido::Previsto { previsao, .. }) =
        cx.update(|cx| c.tela.read(cx).arquivos.conferido.clone())
    else {
        panic!("o arquivo devia estar conferido");
    };
    assert_eq!(previsao.previsao.recusadas.len(), 1);
    assert!(!cx.update(|cx| c.tela.read(cx).arquivos.substituir));
    assert!(!cx.update(|cx| c.tela.read(cx).arquivos.pode_importar()));
    // ligando "substituir", a previsao muda: 2 novos e 1 trocado
    let tela = c.tela.clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        tela.update(cx, |t, cx| t.marcar_substituir(true, window, cx));
    })
    .unwrap();
    let tela = c.tela.clone();
    esperar_ate(cx, "a nova previsao", move |cx| {
        cx.update(|cx| tela.read(cx).arquivos.pode_importar())
    });
    let Some(Conferido::Previsto { previsao, .. }) =
        cx.update(|cx| c.tela.read(cx).arquivos.conferido.clone())
    else {
        panic!("o arquivo devia estar conferido");
    };
    assert_eq!(
        (
            previsao.previsao.importacao.criados,
            previsao.previsao.importacao.substituidos
        ),
        (2, 1)
    );
    assert_eq!(clientes_do_disco(&c).len(), 4, "a previsao nao grava");
    clicar(cx, &c, "cadastros-importar-agora");
    esperar_a_lista(cx, &c, 6);
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).arquivos.resultado.clone()),
        Some("Importado: 2 clientes novos, 1 trocado.".to_string())
    );
    assert_eq!(
        clientes_do_disco(&c)
            .into_iter()
            .find(|c| c.apelido == "maria")
            .unwrap()
            .nome,
        "Maria Trocada"
    );
}

#[gpui_kit::test]
fn exportar_grava_o_que_a_importacao_le_de_volta(cx: &mut TestAppContext) {
    let c = cenario(cx);
    aberta(cx, &c, 4);
    let destino = c.pasta.caminho().join("clientes.csv");
    let tela = c.tela.clone();
    let alvo = destino.clone();
    cx.update(|cx| tela.update(cx, |t, cx| t.exportar_para(alvo, Formato::Csv, cx)));
    let tela = c.tela.clone();
    esperar_ate(cx, "a exportacao", move |cx| {
        cx.update(|cx| tela.read(cx).arquivos.resultado.is_some())
    });
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).arquivos.resultado.clone()),
        Some("Exportei 4 clientes para clientes.csv.".to_string())
    );
    let texto = std::fs::read_to_string(&destino).unwrap();
    let outra = PastaTemporaria::nova("janela-cadastros-volta");
    let r = Cadastros::abrir(outra.caminho())
        .unwrap()
        .clientes()
        .importar(&texto, Formato::detectar(&texto), false)
        .unwrap();
    assert_eq!(r.criados, 4);
}

// ---------------------------------------------------------------- escolher na Nova nota

fn pronta_a_nova_nota(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::NovaNota, cx)));
    cx.run_until_parked();
    let nova = c.nova.clone();
    esperar_ate(cx, "a Nova nota pronta", move |cx| {
        cx.update(|cx| nova.read(cx).pronta)
    });
}

/// Abre "Escolher cliente" na Nova nota e espera a lista do dialogo.
fn abrir_a_escolha(cx: &mut TestAppContext, c: &Cenario, botao: &'static str, quantos: usize) {
    clicar(cx, c, botao);
    let nova = c.nova.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == quantos)
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn escolher_cliente_preenche_o_tomador_so_no_clique(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    // a busca devolve um so': a janela NAO escolhe sozinha
    digitar(cx, &c, "escolher-cadastro-busca", "padaria");
    let nova = c.nova.clone();
    esperar_ate(cx, "a busca do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos() == ["padaria"])
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        ""
    );
    clicar(cx, &c, "escolher-cadastro-0");
    let d = cx.update(|cx| c.nova.read(cx).dados.clone());
    assert_eq!(d.tomador_nome, "Padaria Pao Quente LTDA");
    assert_eq!(d.tomador_documento, "11.222.333/0001-81");
    assert_eq!(d.end_cep, "01001-000");
    assert_eq!(d.end_municipio, "3550308");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).origem_do_tomador.clone()),
        Some("Do cadastro: padaria".to_string())
    );
    // os campos continuam editaveis: o documento muda e a linha "do cadastro" some
    digitar(cx, &c, "nota-tomador-nome", "Outro nome");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Outro nome"
    );
}

#[gpui_kit::test]
fn com_tomador_digitado_pergunta_antes_de_trocar(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado a mao");
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-3");
    // a pergunta esta na tela e o que foi digitado ainda esta la
    assert!(existe(cx, &c, "dialog"));
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Digitado a mao"
    );
    // "Manter o que digitei"
    clicar_no_dialogo(cx, &c, "cancel");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Digitado a mao"
    );
    // de novo, e agora "Trocar"
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-3");
    clicar_no_dialogo(cx, &c, "ok");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.tomador_nome.clone()),
        "Padaria Pao Quente LTDA"
    );
}

#[gpui_kit::test]
fn cliente_do_exterior_nao_cabe_na_nova_nota_e_nada_muda(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-tomador-nome", "Digitado a mao");
    abrir_a_escolha(cx, &c, "nota-escolher-cliente", 4);
    clicar(cx, &c, "escolher-cadastro-0");
    let (nome, aviso) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (n.dados.tomador_nome.clone(), n.aviso_do_tomador.clone())
    });
    assert_eq!(nome, "Digitado a mao");
    assert!(aviso.is_some_and(|a| a.contains("é do exterior")));
}

#[gpui_kit::test]
fn escolher_servico_preenche_e_o_valor_digitado_fica(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-valor-servico", "99,90");
    abrir_a_escolha(cx, &c, "nota-escolher-servico", 3);
    // "revisao" tem valor padrao de R$ 450,00: o valor digitado vence
    clicar(cx, &c, "escolher-cadastro-1");
    let d = cx.update(|cx| c.nova.read(cx).dados.clone());
    assert_eq!(d.descricao, "Revisão geral do equipamento");
    assert_eq!(d.ctribnac, "14.01.01");
    assert_eq!(d.valor_servico, "99,90");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).origem_do_servico.clone()),
        Some("Do cadastro: revisao".to_string())
    );
    // com o valor vazio, o do cadastro entra
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nota-valor-servico", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.valor_servico.clone()),
        ""
    );
    abrir_a_escolha(cx, &c, "nota-escolher-servico", 3);
    clicar(cx, &c, "escolher-cadastro-1");
    // o servico ja era o mesmo: sem pergunta, o valor entra
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.valor_servico.clone()),
        "450,00"
    );
}

#[gpui_kit::test]
fn guardar_como_cliente_abre_o_formulario_preenchido_sem_gravar(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    assert!(
        cx.update_window(c.janela.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("nota-guardar-cliente").disabled()
        })
        .unwrap()
            == Some(true),
        "sem tomador, nada a guardar"
    );
    digitar(cx, &c, "nota-tomador-documento", "12345678909");
    digitar(cx, &c, "nota-tomador-nome", "Joao de Ensaio");
    clicar(cx, &c, "nota-guardar-cliente");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    let (edicao, doc, apelido) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (
            t.edicao.clone(),
            t.texto_do_cliente(CampoCliente::Documento),
            t.texto_do_cliente(CampoCliente::Apelido),
        )
    });
    assert_eq!(edicao, Edicao::NovoCliente);
    assert_eq!(doc, "123.456.789-09");
    assert_eq!(apelido, "Joao de Ensaio");
    assert_eq!(
        clientes_do_disco(&c).len(),
        4,
        "nada e' gravado sem Guardar"
    );
    // so' o clique em Guardar grava
    clicar(cx, &c, "cliente-guardar");
    esperar_de_novo_sem_salvar(cx, &c);
    assert_eq!(clientes_do_disco(&c).len(), 5);
}

#[gpui_kit::test]
fn guardar_como_servico_leva_a_descricao_e_os_codigos(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nota(cx, &c);
    digitar(cx, &c, "nota-ctribnac", "140101");
    clicar(cx, &c, "nota-guardar-servico");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    let (edicao, ctribnac) = cx.update(|cx| {
        let t = c.tela.read(cx);
        (t.edicao.clone(), t.texto_do_servico(CampoServico::Ctribnac))
    });
    assert_eq!(edicao, Edicao::NovoServico);
    assert_eq!(ctribnac, "14.01.01");
    assert_eq!(servicos_do_disco(&c).len(), 3);
}

// ---------------------------------------------------------------- escolher na Nova NF-e

fn pronta_a_nova_nfe(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            r.ir_para(Tela::NovaNota, cx);
            r.escolher_notas(crate::modelo::nfe_lista::EscolhaDeNotas::Nfe, cx);
        })
    });
    cx.run_until_parked();
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a Nova NF-e pronta", move |cx| {
        cx.update(|cx| nova.read(cx).pronta)
    });
}

#[gpui_kit::test]
fn escolher_cliente_na_nfe_preenche_pela_conversao_do_pedido(cx: &mut TestAppContext) {
    let c = cenario(cx);
    pronta_a_nova_nfe(cx, &c);
    clicar(cx, &c, "nfe-escolher-cliente");
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == 4)
    });
    cx.run_until_parked();
    // o cliente do exterior e' recusado em palavras, sem preencher nada
    clicar(cx, &c, "escolher-cadastro-0");
    let (doc, aviso) = cx.update(|cx| {
        let n = c.nova_nfe.read(cx);
        (n.dados.documento.clone(), n.aviso_do_cliente.clone())
    });
    assert_eq!(doc, "");
    assert!(aviso.is_some_and(|a| a.contains("é do exterior") && a.contains("a Nova NF-e")));
    // o cliente com inscricao estadual vira a escolha de contribuinte da tela
    clicar(cx, &c, "nfe-escolher-cliente");
    let nova = c.nova_nfe.clone();
    esperar_ate(cx, "a lista do dialogo", move |cx| {
        cx.update(|cx| nova.read(cx).escolher.read(cx).apelidos().len() == 4)
    });
    cx.run_until_parked();
    clicar(cx, &c, "escolher-cadastro-2");
    let d = cx.update(|cx| c.nova_nfe.read(cx).dados.clone());
    assert_eq!(d.documento, "11222333000181");
    assert_eq!(d.nome, "Mercado Bom Preco LTDA");
    assert_eq!(d.ie, "111111111111");
    assert_eq!(d.contribuinte, Some(Contribuinte::ComIe));
    assert_eq!(d.cod_municipio, "3550308");
    assert_eq!(
        cx.update(|cx| c.nova_nfe.read(cx).origem_do_cliente.clone()),
        Some("Do cadastro: mercado".to_string())
    );
    // "Guardar como cliente" abre o formulario com o que esta na tela
    clicar(cx, &c, "nfe-guardar-cliente");
    assert_eq!(cx.update(|cx| c.raiz.read(cx).tela), Tela::Cadastros);
    assert_eq!(
        cx.update(|cx| c
            .tela
            .read(cx)
            .texto_do_cliente(CampoCliente::InscricaoEstadual)),
        "111111111111"
    );
    assert_eq!(
        cx.update(|cx| c.tela.read(cx).form_cliente.indicador_ie),
        Some(1)
    );
}
