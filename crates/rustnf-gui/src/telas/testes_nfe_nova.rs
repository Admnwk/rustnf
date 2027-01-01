// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela da Nova NF-e, no ambiente de teste do GPUI, com a SEFAZ de teste (nunca a rede), cofre em memoria e
//! pasta temporaria: o assistente do inicio ao fim (autorizada), o produto do cadastro e o produto novo, a rejeitada que se
//! corrige e sai com o mesmo numero, o caminho do Retomar para a nota sem resposta (sem nota gemea), a SEFAZ fora e a
//! contingencia EPEC (so' sem nota pendente), a producao sem a marcacao (zero chamadas), a nota anterior como modelo e a
//! tela de produtos. Nenhum teste toca o cofre real, a pasta do usuario nem a rede.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::notas::nfe::{NotasNfe, Situacao};
use rustnf_app::segredo::Segredo;

use super::nfe_nova::{Etapa, Fase, NovaNfe};
use super::produtos::TelaProdutos;
use super::testes_nota::{abrir_janela, SemConexao, CNPJ, SENHA};
use super::testes_notas::esperar_ate;
use super::{Raiz, Tela};
use crate::demonstracao_nfe::{
    semear_com, FabricaNfeDemonstracao, NotasDoEnsaio, RoteiroEmissao, RoteiroNfe,
    TransporteNfeDemonstracao,
};
use crate::modelo::nfe_emissao::DesfechoNfeEmissao;
use crate::modelo::nfe_lista::EscolhaDeNotas;
use crate::modelo::nfe_nova::{CorrecaoNfe, PassoNfe};
use crate::modelo::nfe_rascunho::Rascunho;
use crate::modelo::nfe_resultados::{LinhaDaRetomada, ResumoDaRetomada};
use crate::servicos::{FuturoNcm, NcmSemRede, Relogio, Servicos, TabelaNcm};
use crate::testes_comuns::PastaTemporaria;

const AUT: &str = "NFeAutorizacao4";
const EVT: &str = "NFeRecepcaoEvento4";
const STA: &str = "NFeStatusServico4";

struct Cenario {
    janela: WindowHandle<gpui_kit::base::Root>,
    raiz: Entity<Raiz>,
    nova: Entity<NovaNfe>,
    produtos: Entity<TelaProdutos>,
    transporte: TransporteNfeDemonstracao,
    notas: PathBuf,
    ensaio: Option<NotasDoEnsaio>,
    servicos: Arc<Servicos>,
    config: Config,
    _pasta: PastaTemporaria,
}

fn arquivo(pasta: &PastaTemporaria, pfx: &std::path::Path, ambiente: &str, crt: u8) -> Config {
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"LOJA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [sefin]\npfx = '{}'\n[notas]\npasta = '{}'\n\
         [nfe]\nambiente = \"{ambiente}\"\nuf = \"SP\"\nie = \"000180374400\"\ncrt = {crt}\nserie = \"1\"\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n",
        pfx.to_string_lossy(),
        pasta.caminho().join("notas").to_string_lossy()
    );
    Config::de_texto(&texto).unwrap()
}

/// `semeado`: `Some(true)` a pasta ganha as tres NF-e (uma sem resposta), `Some(false)` as duas sem a pendente, `None` vazia.
fn cenario(
    cx: &mut TestAppContext,
    ambiente: &str,
    emissao: RoteiroEmissao,
    semeado: Option<bool>,
) -> Cenario {
    cenario_com(cx, ambiente, emissao, semeado, |_| {}, Arc::new(NcmSemRede))
}

/// O [`cenario`] com a configuracao mexida por `ajuste` antes de abrir a janela.
fn cenario_com(
    cx: &mut TestAppContext,
    ambiente: &str,
    emissao: RoteiroEmissao,
    semeado: Option<bool>,
    ajuste: impl FnOnce(&mut Config),
    ncm: Arc<dyn TabelaNcm>,
) -> Cenario {
    let agora = Arc::new(chrono::Utc::now);
    cenario_em(cx, ambiente, emissao, semeado, ajuste, ncm, agora)
}

/// O [`cenario_com`] com o relogio da janela em `relogio`.
fn cenario_em(
    cx: &mut TestAppContext,
    ambiente: &str,
    emissao: RoteiroEmissao,
    semeado: Option<bool>,
    ajuste: impl FnOnce(&mut Config),
    ncm: Arc<dyn TabelaNcm>,
    relogio: Relogio,
) -> Cenario {
    cx.executor().allow_parking();
    let pasta = PastaTemporaria::nova("janela-nfe-nova");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let mut config = arquivo(&pasta, &pfx, ambiente, 1);
    let transporte =
        TransporteNfeDemonstracao::novo(RoteiroNfe::Registrado, Duration::from_millis(30))
            .com_emissao(emissao);
    // o ensaio semeia as notas e o cadastro com a configuracao do arquivo; o ajuste vale para a janela
    let ensaio = semeado.map(|com| semear_com(&config, &transporte, com).unwrap());
    ajuste(&mut config);
    let arquivo_toml = pasta.caminho().join("rustnf.toml");
    config.salvar(&arquivo_toml).unwrap();
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    let cofre_dyn: Arc<dyn Cofre> = cofre;
    let servicos = Arc::new(
        Servicos::com(
            Some(arquivo_toml),
            Arc::new(|_| None),
            cofre_dyn,
            false,
            Arc::new(SemConexao),
            relogio,
        )
        .com_fabrica_nfe(FabricaNfeDemonstracao::nova(transporte.clone()))
        .com_tabela_ncm(ncm)
        .com_intervalo(Duration::ZERO),
    );
    let (janela, raiz) = abrir_janela(cx, Arc::clone(&servicos), 1300., 3200.);
    cx.run_until_parked();
    let (nova, produtos) = cx.update(|cx| {
        let r = raiz.read(cx);
        (r.nova_nfe.clone(), r.produtos.clone())
    });
    Cenario {
        notas: pasta.caminho().join("notas"),
        janela,
        raiz,
        nova,
        produtos,
        transporte,
        ensaio,
        servicos,
        config,
        _pasta: pasta,
    }
}

fn mostrar_a_nova_nfe(cx: &mut TestAppContext, c: &Cenario) {
    cx.update(|cx| {
        c.raiz.update(cx, |r, cx| {
            r.ir_para(Tela::NovaNota, cx);
            r.escolher_notas(EscolhaDeNotas::Nfe, cx);
        })
    });
    cx.run_until_parked();
    let nova = c.nova.clone();
    esperar_ate(cx, "a Nova NF-e pronta", move |cx| {
        cx.update(|cx| nova.read(cx).pronta)
    });
    // o cadastro e o contexto chegam fora da tela
    let nova = c.nova.clone();
    esperar_ate(cx, "o cadastro lido", move |cx| {
        cx.update(|cx| !nova.read(cx).cadastro.produtos.is_empty() || nova.read(cx).dados.vazio())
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

fn digitar(cx: &mut TestAppContext, c: &Cenario, id: &str, texto: &str) {
    let id = id.to_string();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id.clone(), cx);
        window.press("ctrl-a", cx);
        window.input(texto, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn existe(cx: &mut TestAppContext, c: &Cenario, id: &str) -> bool {
    let id = id.to_string();
    cx.update_window(c.janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn passo(cx: &mut TestAppContext, c: &Cenario) -> PassoNfe {
    cx.update(|cx| c.nova.read(cx).passo)
}

fn fase(cx: &mut TestAppContext, c: &Cenario) -> Fase {
    cx.update(|cx| c.nova.read(cx).fase.clone())
}

fn desfecho(cx: &mut TestAppContext, c: &Cenario) -> Option<DesfechoNfeEmissao> {
    match fase(cx, c) {
        Fase::Desfecho(d) => Some(*d),
        _ => None,
    }
}

fn esperar_o_desfecho(cx: &mut TestAppContext, c: &Cenario) -> DesfechoNfeEmissao {
    let nova = c.nova.clone();
    esperar_ate(cx, "o desfecho da NF-e", move |cx| {
        cx.update(|cx| matches!(nova.read(cx).fase, Fase::Desfecho(_)))
    });
    desfecho(cx, c).unwrap()
}

fn esperar_a_conferencia(cx: &mut TestAppContext, c: &Cenario) {
    let nova = c.nova.clone();
    esperar_ate(cx, "a conferência", move |cx| {
        cx.update(|cx| {
            let n = nova.read(cx);
            !n.conferindo && (n.conferencia.limpa() || !n.conferencia.erros.is_empty())
        })
    });
}

fn notas_da_pasta(c: &Cenario) -> Vec<(String, Situacao)> {
    NotasNfe::abrir(&c.notas)
        .unwrap()
        .listar()
        .unwrap()
        .iter()
        .map(|r| (r.numero.clone(), r.situacao))
        .collect()
}

/// Preenche o "Para quem" pela tela: cliente pessoa fisica de Sao Paulo, para uso proprio, sem inscricao estadual.
fn para_quem(cx: &mut TestAppContext, c: &Cenario) {
    digitar(cx, c, "nfe-Documento", "52998224725");
    digitar(cx, c, "nfe-Nome", "MARIA SOUZA DE TESTE");
    clicar(cx, c, "nfe-consumo-0");
    // CPF: a pessoa escolhe que nao tem inscricao estadual
    clicar(cx, c, "nfe-contribuinte-1");
    digitar(cx, c, "nfe-Logradouro", "Avenida Paulista");
    digitar(cx, c, "nfe-Numero", "1000");
    digitar(cx, c, "nfe-Bairro", "Bela Vista");
    digitar(cx, c, "nfe-CodMunicipio", "3550308");
}

/// Anda do "Para quem" ate o "Conferir" com um produto do cadastro (o primeiro que a busca achar).
fn ate_o_conferir_com_produto_do_cadastro(cx: &mut TestAppContext, c: &Cenario) {
    mostrar_a_nova_nfe(cx, c);
    para_quem(cx, c);
    clicar(cx, c, "nfe-continuar");
    assert_eq!(passo(cx, c), PassoNfe::OQueVendeu);
    digitar(cx, c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, c, "nfe-adicionar-produto-0");
    clicar(cx, c, "nfe-continuar");
    assert_eq!(passo(cx, c), PassoNfe::ComoRecebeu);
    clicar(cx, c, "nfe-continuar");
    assert_eq!(passo(cx, c), PassoNfe::ComoEntrega);
    clicar(cx, c, "nfe-continuar");
    assert_eq!(passo(cx, c), PassoNfe::Conferir);
    esperar_a_conferencia(cx, c);
}

// ---------------------------------------------------------------- o assistente do inicio ao fim

#[gpui_kit::test]
fn o_assistente_do_inicio_ao_fim_autoriza_a_nota_e_guarda_o_produto_novo(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    mostrar_a_nova_nfe(cx, &c);
    assert_eq!(passo(cx, &c), PassoNfe::ParaQuem);
    // continuar sem preencher: o passo nao anda e diz o que falta
    clicar(cx, &c, "nfe-continuar");
    assert_eq!(passo(cx, &c), PassoNfe::ParaQuem);
    assert!(
        cx.update(|cx| c.nova.read(cx).tentou),
        "a tela mostra o que falta"
    );
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    assert_eq!(passo(cx, &c), PassoNfe::OQueVendeu);
    // produto novo, com NCM, descricao e valor
    clicar(cx, &c, "nfe-produto-novo");
    let id = cx.update(|cx| c.nova.read(cx).linhas[0].id);
    digitar(
        cx,
        &c,
        &format!("nfe-item-{id}-Descricao"),
        "Moedor de cafe manual",
    );
    digitar(cx, &c, &format!("nfe-item-{id}-Codigo"), "M7");
    digitar(cx, &c, &format!("nfe-item-{id}-Valor"), "50");
    digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "82100090");
    clicar(cx, &c, "nfe-continuar");
    assert_eq!(passo(cx, &c), PassoNfe::ComoRecebeu);
    // Pix
    clicar(cx, &c, "nfe-pagamento-1");
    clicar(cx, &c, "nfe-continuar");
    clicar(cx, &c, "nfe-continuar");
    assert_eq!(passo(cx, &c), PassoNfe::Conferir);
    esperar_a_conferencia(cx, &c);
    let (limpa, total, numero) = cx.update(|cx| {
        let n = c.nova.read(cx);
        (
            n.conferencia.limpa(),
            n.conferencia.total.clone(),
            n.conferencia.numero,
        )
    });
    assert!(
        limpa,
        "{:?}",
        cx.update(|cx| c.nova.read(cx).conferencia.erros.clone())
    );
    assert_eq!(total, "50,00");
    // a conferencia nao gasta numero nem fala com a SEFAZ
    assert_eq!(numero, 4, "as 3 notas do ensaio usam 1, 2 e 3");
    assert!(c.transporte.chamadas().is_empty());
    clicar(cx, &c, "nfe-enviar");
    let d = esperar_o_desfecho(cx, &c);
    match &d {
        DesfechoNfeEmissao::Autorizada {
            numero,
            guardada,
            protocolo,
            ..
        } => {
            assert_eq!(numero, "4");
            assert!(guardada);
            assert!(!protocolo.is_empty());
        }
        outro => panic!("{outro:?}"),
    }
    assert_eq!(c.transporte.chamadas_de(AUT), 1);
    assert!(notas_da_pasta(&c).contains(&("4".into(), Situacao::Autorizada)));
    assert!(existe(cx, &c, "nfe-copiar-chave"));
    assert!(existe(cx, &c, "nfe-ver-na-lista"));
    // o produto novo entrou no cadastro (os tres do ensaio mais ele)
    let servicos = Arc::clone(&c.servicos);
    let config = c.config.clone();
    esperar_ate(cx, "o produto guardado", move |_| {
        servicos
            .ler_produtos(&config)
            .cadastro
            .produtos
            .iter()
            .any(|p| p.codigo == "M7" && p.ncm == "82100090")
    });
    // o rascunho some com a nota feita
    let r = c.servicos.ler_rascunho_nfe(&c.config);
    assert!(r.is_none(), "o rascunho não serve mais");
    // Nova NF-e: o assistente volta vazio
    clicar(cx, &c, "nfe-nova-nota-limpa");
    assert_eq!(passo(cx, &c), PassoNfe::ParaQuem);
    assert!(cx.update(|cx| c.nova.read(cx).dados.vazio()));
}

#[gpui_kit::test]
fn o_produto_do_cadastro_vem_com_ncm_valor_e_a_conferencia_fecha(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    let (desc, ncm, valor, total) = cx.update(|cx| {
        let n = c.nova.read(cx);
        let i = &n.dados.itens[0];
        (
            i.descricao.clone(),
            i.ncm.clone(),
            i.valor.clone(),
            n.conferencia.total.clone(),
        )
    });
    assert_eq!(desc, "Cafe torrado 500g");
    assert_eq!(ncm, "09012100");
    assert_eq!(valor, "15,90");
    assert_eq!(total, "15,90");
    // o produto do cadastro nao entra de novo no cadastro quando nada mudou
    let sem_novos = cx.update(|cx| {
        let n = c.nova.read(cx);
        n.cadastro.novos_da_nota(&n.dados.itens).is_empty()
    });
    assert!(sem_novos);
    assert!(c.transporte.chamadas().is_empty());
}

#[gpui_kit::test]
fn rejeitada_volta_a_editar_e_a_correcao_autoriza_com_o_mesmo_numero(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Rejeitada, Some(true));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a recusa da SEFAZ", move |cx| {
        cx.update(|cx| {
            matches!(nova.read(cx).fase, Fase::Editando) && nova.read(cx).rejeicao.is_some()
        })
    });
    let r = cx.update(|cx| c.nova.read(cx).rejeicao.clone()).unwrap();
    match r {
        DesfechoNfeEmissao::Rejeitada {
            cstat,
            motivo,
            o_que_fazer,
            numero,
            ..
        } => {
            assert_eq!(cstat, "778");
            assert!(motivo.contains("NCM"), "{motivo}");
            assert_eq!(numero, "4");
            assert!(o_que_fazer.contains("continua livre"));
        }
        outro => panic!("{outro:?}"),
    }
    // a SEFAZ recusou: nada ficou na pasta e o numero 4 continua livre
    assert!(!notas_da_pasta(&c).iter().any(|(n, _)| n == "4"));
    // os dados estao intactos; a pessoa volta ao passo, confere e envia de novo
    assert_eq!(cx.update(|cx| c.nova.read(cx).dados.itens.len()), 1);
    esperar_a_conferencia_depois_da_rejeicao(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let d = esperar_o_desfecho(cx, &c);
    assert!(
        matches!(&d, DesfechoNfeEmissao::Autorizada { numero, .. } if numero == "4"),
        "{d:?}"
    );
    assert_eq!(
        c.transporte.chamadas_de(AUT),
        2,
        "uma recusada e uma autorizada"
    );
    let autorizadas = notas_da_pasta(&c)
        .into_iter()
        .filter(|(n, s)| n == "4" && *s == Situacao::Autorizada)
        .count();
    assert_eq!(autorizadas, 1);
}

fn esperar_a_conferencia_depois_da_rejeicao(cx: &mut TestAppContext, c: &Cenario) {
    // a rejeicao leva ao passo do problema; a pessoa segue ate o Conferir
    for _ in 0..5 {
        if passo(cx, c) == PassoNfe::Conferir {
            break;
        }
        clicar(cx, c, "nfe-continuar");
    }
    assert_eq!(passo(cx, c), PassoNfe::Conferir);
    esperar_a_conferencia(cx, c);
}

// ---------------------------------------------------------------- sem resposta e o Retomar

#[gpui_kit::test]
fn sem_resposta_deixa_a_nota_pendente_e_o_retomar_acha_a_mesma_chave_sem_nota_gemea(
    cx: &mut TestAppContext,
) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::SemResposta, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let d = esperar_o_desfecho(cx, &c);
    let chave = match &d {
        DesfechoNfeEmissao::SemResposta { chave, numero, .. } => {
            assert_eq!(numero, "3", "o ensaio sem a pendente usa 1 e 2");
            chave.clone()
        }
        outro => panic!("{outro:?}"),
    };
    // a nota ficou PENDENTE na pasta, com a chave que a tela mostra
    assert!(notas_da_pasta(&c).contains(&("3".into(), Situacao::Pendente)));
    // o texto manda retomar e nao emitir outra; nao ha "emitir de novo"
    assert!(existe(cx, &c, "nfe-retomar"));
    assert!(!existe(cx, &c, "nfe-enviar"));
    assert!(existe(cx, &c, "nfe-ver-na-lista"));
    // a retomada so' consulta a nota depois de 1 segundo na pasta (o minimo da biblioteca)
    std::thread::sleep(Duration::from_millis(1300));
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a nota autorizada pela retomada", move |cx| {
        cx.update(|cx| {
            matches!(
                &nova.read(cx).fase,
                Fase::Desfecho(d) if matches!(**d, DesfechoNfeEmissao::Autorizada { .. })
            )
        })
    });
    match desfecho(cx, &c).unwrap() {
        DesfechoNfeEmissao::Autorizada {
            chave: c2,
            recuperada,
            ..
        } => {
            assert_eq!(c2, chave, "é a MESMA nota");
            assert!(recuperada);
        }
        outro => panic!("{outro:?}"),
    }
    // um unico envio de autorizacao: nenhuma nota gemea
    assert_eq!(c.transporte.chamadas_de(AUT), 1);
    let na_pasta = notas_da_pasta(&c);
    assert_eq!(na_pasta.iter().filter(|(n, _)| n == "3").count(), 1);
    assert!(na_pasta.contains(&("3".into(), Situacao::Autorizada)));
    assert!(!na_pasta.iter().any(|(n, _)| n == "4"));
}

// ---------------------------------------------------------------- SEFAZ fora e a contingencia EPEC

#[gpui_kit::test]
fn sefaz_fora_oferece_a_contingencia_e_o_epec_registra_a_nota(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Fora, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    // antes de verificar, a contingencia nao aparece
    assert!(!cx.update(|cx| c.nova.read(cx).epec_aberto));
    clicar(cx, &c, "nfe-verificar-sefaz");
    let nova = c.nova.clone();
    esperar_ate(cx, "a resposta da SEFAZ", move |cx| {
        cx.update(|cx| nova.read(cx).status.is_some())
    });
    assert!(cx.update(|cx| c.nova.read(cx).epec_aberto));
    assert_eq!(c.transporte.chamadas_de(STA), 1);
    assert_eq!(c.transporte.chamadas_de(AUT), 0, "verificar não emite nada");
    // o botao so' habilita com o motivo de 15 a 255 letras
    assert!(!cx.update(|cx| c.nova.read(cx).pode_epec(cx)));
    digitar(cx, &c, "nfe-motivo-da-contingencia", "curto");
    assert!(!cx.update(|cx| c.nova.read(cx).pode_epec(cx)));
    digitar(
        cx,
        &c,
        "nfe-motivo-da-contingencia",
        "SEFAZ da UF fora do ar desde as nove horas",
    );
    assert!(cx.update(|cx| c.nova.read(cx).pode_epec(cx)));
    clicar(cx, &c, "nfe-emitir-epec");
    let d = esperar_o_desfecho(cx, &c);
    match &d {
        DesfechoNfeEmissao::EpecRegistrado {
            numero, protocolo, ..
        } => {
            assert_eq!(numero, "3");
            assert!(!protocolo.is_empty());
        }
        outro => panic!("{outro:?}"),
    }
    assert_eq!(c.transporte.chamadas_de(EVT), 1);
    assert_eq!(
        c.transporte.chamadas_de(AUT),
        0,
        "a nota não foi enviada a SEFAZ da UF"
    );
    assert!(notas_da_pasta(&c).contains(&("3".into(), Situacao::Epec)));
    // a tela diz o que fazer depois: transmitir a mesma nota
}

/// A nota do EPEC recusada pela SEFAZ na retomada: o assistente volta a editar e o envio seguinte manda a MESMA nota, corrigida.
#[gpui_kit::test]
fn recusada_na_retomada_a_nota_do_epec_se_corrige_com_a_mesma_chave(cx: &mut TestAppContext) {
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
    let chave = match esperar_o_desfecho(cx, &c) {
        DesfechoNfeEmissao::EpecRegistrado { chave, .. } => chave,
        outro => panic!("{outro:?}"),
    };
    // o assistente como fica quando a transmissao dela nao tem resposta: o Retomar e' daqui
    let sem_resposta = DesfechoNfeEmissao::SemResposta {
        chave: chave.clone(),
        numero: "3".into(),
        serie: "1".into(),
        outra_nota: None,
    };
    c.nova.update(cx, |n, cx| {
        n.fase = Fase::Desfecho(Box::new(sem_resposta));
        cx.notify();
    });
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a recusa da retomada", move |cx| {
        cx.update(|cx| matches!(nova.read(cx).fase, Fase::Editando))
    });
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert_eq!(n.dados.corrige.as_ref().unwrap().chave, chave);
        assert!(matches!(
            &n.rejeicao,
            Some(DesfechoNfeEmissao::Rejeitada { motivo, numero, .. })
                if motivo.contains("NCM") && numero == "3"
        ));
    });
    assert!(notas_da_pasta(&c).contains(&("3".into(), Situacao::Epec)));
    // o rascunho leva a correcao na hora, sem a espera da digitacao: reaberta, a janela nao emite outra nota desta venda
    let (servicos, config, da_nota) = (c.servicos.clone(), c.config.clone(), chave.clone());
    esperar_ate(cx, "o rascunho da correção", move |_| {
        servicos
            .ler_rascunho_nfe(&config)
            .and_then(|r| r.dados.corrige)
            .is_some_and(|x| x.chave == da_nota)
    });
    // a recusa que nao diz o item cai no Conferir, e a conferencia se pede
    assert_eq!(passo(cx, &c), PassoNfe::Conferir);
    clicar(cx, &c, "nfe-conferir-de-novo");
    esperar_a_conferencia(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    match esperar_o_desfecho(cx, &c) {
        DesfechoNfeEmissao::Autorizada { chave: c2, .. } => assert_eq!(c2, chave),
        outro => panic!("{outro:?}"),
    }
    // nenhuma nota gemea: a unica do numero 3 e' a do EPEC
    let na_pasta = notas_da_pasta(&c);
    assert!(na_pasta.contains(&("3".into(), Situacao::Autorizada)));
    assert!(!na_pasta.iter().any(|(n, _)| n == "4"));
}

/// Envia com a SEFAZ parada: a nota 3 fica pendente e o desfecho e' o dela.
fn nota_parada(cx: &mut TestAppContext) -> (Cenario, String) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Fora, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let chave = match esperar_o_desfecho(cx, &c) {
        DesfechoNfeEmissao::SefazFora { chave, numero, .. }
        | DesfechoNfeEmissao::SemResposta { chave, numero, .. } => {
            assert_eq!(numero, "3");
            chave
        }
        outro => panic!("{outro:?}"),
    };
    (c, chave)
}

/// A recusa que a pasta nao gravou nao volta ao formulario: outro envio seria outra nota da mesma venda. E a chamada que caiu
/// sem dizer de que nota era (chave vazia) nao afirma nada dela, e deixa seguir depois da retomada de todas.
#[gpui_kit::test]
fn a_recusa_sem_gravar_e_a_chave_vazia_seguem_no_retomar(cx: &mut TestAppContext) {
    let (c, chave) = nota_parada(cx);
    let (numero, serie) = ("3".to_string(), "1".to_string());
    let presa = DesfechoNfeEmissao::RecusaSemGravar {
        chave: chave.clone(),
        numero: numero.clone(),
        serie: serie.clone(),
        texto: "Recusada.".into(),
    };
    let sem_chave = DesfechoNfeEmissao::SemResposta {
        chave: String::new(),
        numero,
        serie,
        outra_nota: None,
    };
    for d in [presa, sem_chave] {
        c.nova.update(cx, |n, cx| {
            n.fase = Fase::Editando;
            n.retomada = None;
            n.terminou_no_ensaio(d, cx);
        });
        cx.run_until_parked();
        assert!(existe(cx, &c, "nfe-retomar"));
        assert!(!existe(cx, &c, "nfe-enviar") && !existe(cx, &c, "nfe-nova-nota-limpa"));
    }
    let retomar = |cx: &mut TestAppContext| {
        c.nova.update(cx, |n, _| n.retomada = None);
        clicar(cx, &c, "nfe-retomar");
        let nova = c.nova.clone();
        esperar_ate(cx, "a retomada", move |cx| {
            cx.update(|cx| nova.read(cx).retomada.is_some())
        });
    };
    // a SEFAZ segue parada: a nota pode ser esta, e a venda nao se solta
    retomar(cx);
    assert!(matches!(fase(cx, &c), Fase::Desfecho(d) if d.deixa_pendente()));
    assert!(!existe(cx, &c, "nfe-nova-nota-limpa"));
    // nada mais espera a SEFAZ: a tela manda conferir a lista, e tem saida
    NotasNfe::abrir(&c.notas)
        .unwrap()
        .descartar_pendente(&chave)
        .unwrap();
    retomar(cx);
    assert!(matches!(fase(cx, &c), Fase::Desfecho(d) if matches!(&*d,
        DesfechoNfeEmissao::ConfiraNaLista { texto, em_outra: false }
            if texto.contains("Confira na lista") && !texto.contains("não está mais"))));
    assert!(existe(cx, &c, "nfe-nova-nota-limpa"));
}

/// A venda enviada sem se saber se saiu: a janela reaberta traz o que foi digitado com o aviso, ate' a pessoa dizer que entendeu.
#[gpui_kit::test]
fn a_janela_reaberta_avisa_que_a_venda_ja_foi_enviada(cx: &mut TestAppContext) {
    let (c, _) = nota_parada(cx);
    let marcado = |cx: &mut TestAppContext, espera: bool| {
        let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
        esperar_ate(cx, "a marca do rascunho", move |_| {
            (servicos.ler_rascunho_nfe(&config)).is_some_and(|r| r.enviada == espera)
        });
    };
    marcado(cx, true);
    let (janela, raiz) = abrir_janela(cx, Arc::clone(&c.servicos), 1300., 3200.);
    cx.run_until_parked();
    let nova = cx.update(|cx| raiz.read(cx).nova_nfe.clone());
    let n2 = nova.clone();
    esperar_ate(cx, "o rascunho recuperado", move |cx| {
        cx.update(|cx| n2.read(cx).recuperado)
    });
    cx.update(|cx| {
        let n = nova.read(cx);
        assert!(!n.dados.vazio());
        assert!(
            matches!(&n.rejeicao, Some(DesfechoNfeEmissao::ConfiraNaLista { texto, .. })
                if texto.contains("segunda nota"))
        );
    });
    cx.update(|cx| {
        raiz.update(cx, |r, cx| {
            r.ir_para(Tela::NovaNota, cx);
            r.escolher_notas(EscolhaDeNotas::Nfe, cx);
        });
    });
    cx.run_until_parked();
    // com o pedido no ar, nem a nota em branco nem o "Entendi": a resposta cairia sobre a venda seguinte
    let dados = cx.update(|cx| nova.read(cx).dados.clone());
    cx.update(|cx| nova.update(cx, |n, _| n.fase = Fase::Enviando(Etapa::Certificado)));
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nfe-nota-em-branco", cx);
        window.click("nfe-fechar-rejeicao", cx);
        nova.update(cx, |n, cx| n.limpar(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        nova.update(cx, |n, _| {
            assert!(matches!(n.fase, Fase::Enviando(_)) && n.dados == dados && n.ja_enviada);
            n.fase = Fase::Editando;
        });
    });
    marcado(cx, true);
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nfe-fechar-rejeicao", cx);
    })
    .unwrap();
    cx.run_until_parked();
    marcado(cx, false);
    // mesmo assim, o novo envio da mesma venda nao sai: a identidade dela ja tem uma nota na pasta
    let antes = (c.transporte.chamadas_de(AUT), notas_da_pasta(&c).len());
    let n2 = nova.clone();
    esperar_ate(cx, "a conferência", move |cx| {
        cx.update(|cx| n2.read(cx).pode_enviar())
    });
    cx.update_window(janela.into(), |_, window, cx| {
        nova.update(cx, |n, cx| n.enviar(window, cx));
    })
    .unwrap();
    let n2 = nova.clone();
    esperar_ate(cx, "a recusa da segunda nota", move |cx| {
        cx.update(|cx| {
            matches!(&n2.read(cx).rejeicao, Some(DesfechoNfeEmissao::Recusada { pendencias })
                if pendencias[0].mensagem.contains("já tem nota"))
        })
    });
    assert_eq!(
        (c.transporte.chamadas_de(AUT), notas_da_pasta(&c).len()),
        antes
    );
    // e ha' saida para a venda seguinte
    cx.update_window(janela.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("nfe-nota-em-branco", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let n = nova.read(cx);
        assert!(n.dados.vazio() && n.dados.venda.is_empty() && n.rejeicao.is_none());
    });
}

/// Esvaziado, o formulario e' outra venda na hora, sem esperar a gravacao do rascunho.
#[gpui_kit::test]
fn o_formulario_esvaziado_nao_guarda_a_identidade(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    cx.update(|cx| {
        c.nova.update(cx, |n, cx| {
            n.dados.nome = "Cliente".into();
            let venda = n.dados.identidade().to_string();
            n.mudou(cx);
            assert_eq!(n.dados.venda, venda);
            n.dados.nome.clear();
            n.mudou(cx);
            n.dados.nome = "Outro cliente".into();
            n.mudou(cx);
            assert_ne!(n.dados.identidade(), venda);
        });
    });
}

/// O rascunho vai ao disco com a marca ANTES do envio: se ele nao grava, nada sai. O que a pasta tem e nao se le pede a escolha
/// primeiro; escolhido o da tela, a recusa diz que ele nao se guardou.
#[gpui_kit::test]
fn sem_gravar_o_rascunho_a_nota_nao_sai(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    // um diretorio no lugar do arquivo
    let arquivo = c.notas.join(crate::modelo::nfe_rascunho::ARQUIVO);
    if arquivo.exists() {
        std::fs::remove_file(&arquivo).unwrap();
    }
    std::fs::create_dir_all(arquivo.join("x")).unwrap();
    clicar(cx, &c, "nfe-enviar");
    let nova = c.nova.clone();
    esperar_ate(cx, "o pedido de escolher", move |cx| {
        cx.update(|cx| {
            let n = nova.read(cx);
            matches!(n.fase, Fase::Editando) && n.pasta_ocupada()
        })
    });
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
    clicar(cx, &c, "nfe-rascunho-ficar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a escolha", move |cx| {
        cx.update(|cx| !nova.read(cx).pasta_ocupada())
    });
    esperar_a_conferencia(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a recusa", move |cx| {
        cx.update(|cx| {
            matches!(&nova.read(cx).rejeicao, Some(DesfechoNfeEmissao::Recusada { pendencias })
                if pendencias[0].mensagem.contains("nada foi enviado"))
        })
    });
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
}

/// O rascunho ja nasce com a identidade da venda, e a pergunta a' SEFAZ no meio da digitacao nao perde a ultima edicao.
#[gpui_kit::test]
fn o_rascunho_nasce_com_a_identidade_e_leva_a_ultima_edicao(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    mostrar_a_nova_nfe(cx, &c);
    digitar(cx, &c, "nfe-Nome", "Cliente digitado");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.verificar_a_sefaz(window, cx));
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o rascunho com a identidade", move |_| {
        (servicos.ler_rascunho_nfe(&config))
            .is_some_and(|r| r.dados.nome == "Cliente digitado" && !r.dados.venda.is_empty())
    });
}

/// A venda que ja esta em outra nota nao volta ao formulario: o rascunho dela sai.
#[gpui_kit::test]
fn a_venda_em_outra_nota_nao_volta_ao_formulario(cx: &mut TestAppContext) {
    let (c, _) = nota_parada(cx);
    c.nova.update(cx, |n, cx| {
        let rascunho = Rascunho {
            dados: n.dados.clone(),
            passo: n.passo,
            enviada: true,
        };
        (n.servicos.gravar_rascunho_nfe(&n.config, &rascunho)).unwrap();
        assert!(n.servicos.ler_rascunho_nfe(&n.config).is_some());
        n.terminou_no_ensaio(
            DesfechoNfeEmissao::ConfiraNaLista {
                texto: "Trocada.".into(),
                em_outra: true,
            },
            cx,
        );
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert!(n.servicos.ler_rascunho_nfe(&n.config).is_none());
    });
}

/// Outra janela tirou a nota da pasta: a tela diz isso, em vez de seguir so' com "sem resposta" e nada a retomar.
#[gpui_kit::test]
fn a_nota_que_outra_janela_tirou_da_pasta_se_diz_na_tela(cx: &mut TestAppContext) {
    let (c, chave) = nota_parada(cx);
    NotasNfe::abrir(&c.notas)
        .unwrap()
        .descartar_pendente(&chave)
        .unwrap();
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a retomada", move |cx| {
        cx.update(|cx| nova.read(cx).retomada.is_some())
    });
    match fase(cx, &c) {
        Fase::Desfecho(d) => assert!(
            matches!(&*d, DesfechoNfeEmissao::ConfiraNaLista { texto, em_outra: false }
                if texto.contains("não está mais na pasta")),
            "{d:?}"
        ),
        _ => panic!("a venda voltou ao formulário"),
    }
    assert!(existe(cx, &c, "nfe-confira-na-lista"));
    // e ha' saida: o assistente limpo para outra venda
    assert!(!existe(cx, &c, "nfe-retomar"));
    clicar(cx, &c, "nfe-nova-nota-limpa");
    // a venda pode nao ter nota: pergunta antes de limpar
    clicar(cx, &c, "ok");
    assert!(matches!(fase(cx, &c), Fase::Editando));
}

/// A pasta que nao se le nao prova que a SEFAZ recusou: a tela nao diz que o numero esta livre nem volta ao formulario.
#[gpui_kit::test]
fn a_retomada_com_a_pasta_ilegivel_nao_solta_a_nota(cx: &mut TestAppContext) {
    let (c, chave) = nota_parada(cx);
    let indice = c.notas.join("nfe/indice.json");
    assert!(indice.is_file());
    std::fs::write(&indice, "x").unwrap();
    assert_eq!(
        c.servicos.ler_nfe(&c.config, &chave).err(),
        Some(crate::servicos::ErroTela::LeituraDaPasta)
    );
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a retomada", move |cx| {
        cx.update(|cx| nova.read(cx).retomada.is_some())
    });
    match fase(cx, &c) {
        Fase::Desfecho(d) => assert!(
            matches!(&*d, DesfechoNfeEmissao::SefazFora { chave: k, .. }
                | DesfechoNfeEmissao::SemResposta { chave: k, .. } if *k == chave),
            "{d:?}"
        ),
        _ => panic!("a tela voltou ao formulário com a nota em aberto"),
    }
    assert!(cx.update(|cx| c.nova.read(cx).rejeicao.is_none()));
}

#[gpui_kit::test]
fn a_venda_da_nota_sem_resposta_sai_em_contingencia_no_lugar_dela(cx: &mut TestAppContext) {
    let (c, primeira) = nota_parada(cx);
    // sem o motivo nada sai
    assert!(!cx.update(|cx| c.nova.read(cx).pode_epec_no_lugar(cx)));
    clicar(cx, &c, "nfe-epec-no-lugar");
    assert_eq!(c.transporte.chamadas_de(EVT), 0);
    digitar(
        cx,
        &c,
        "nfe-motivo-da-contingencia",
        "SEFAZ da UF fora do ar desde as nove horas",
    );
    clicar(cx, &c, "nfe-epec-no-lugar");
    let nova = c.nova.clone();
    esperar_ate(cx, "o EPEC registrado", move |cx| {
        cx.update(|cx| {
            matches!(&nova.read(cx).fase, Fase::Desfecho(d)
                if matches!(**d, DesfechoNfeEmissao::EpecRegistrado { .. }))
        })
    });
    assert_eq!(c.transporte.chamadas_de(EVT), 1);
    // numero novo, e as duas notas ligadas na pasta: a retomada so' consulta a primeira
    let notas = NotasNfe::abrir(&c.notas).unwrap();
    let antes = notas.registro(&primeira).unwrap();
    let epec = notas.registro(&antes.substituida_por).unwrap();
    assert_eq!(antes.situacao, Situacao::Pendente);
    assert_eq!((epec.numero.as_str(), epec.situacao), ("4", Situacao::Epec));
    assert_eq!(epec.substitui, primeira);
    assert!(existe(cx, &c, "nfe-original-do-epec"));
    assert!(!existe(cx, &c, "nfe-epec-no-lugar"));
    // a tela que parou no servico fora do ar mostra o EPEC que a retomada acha registrado, com a original ligada
    let parada = || DesfechoNfeEmissao::SefazFora {
        chave: epec.chave.clone(),
        numero: "4".into(),
        serie: "1".into(),
        motivo: "Servico paralisado.".into(),
    };
    c.nova.update(cx, |n, cx| {
        n.fase = Fase::Desfecho(Box::new(parada()));
        cx.notify();
    });
    cx.run_until_parked();
    clicar(cx, &c, "nfe-retomar");
    let (nova, chave) = (c.nova.clone(), epec.chave.clone());
    esperar_ate(cx, "o EPEC da retomada", move |cx| {
        cx.update(|cx| {
            matches!(&nova.read(cx).fase, Fase::Desfecho(d)
                if matches!(&**d, DesfechoNfeEmissao::EpecRegistrado { chave: k, .. } if *k == chave))
        })
    });
    assert!(existe(cx, &c, "nfe-original-do-epec"));
    assert!(!existe(cx, &c, "nfe-epec-fora-da-pasta"));
    // a pasta que tem so' a situacao, sem o registro do EPEC: a tela avisa
    let indice = c.notas.join("nfe/indice.json");
    let texto = std::fs::read_to_string(&indice).unwrap();
    assert!(texto.contains(&epec.protocolo_epec) && !epec.protocolo_epec.is_empty());
    std::fs::write(&indice, texto.replace(&epec.protocolo_epec, "")).unwrap();
    c.nova.update(cx, |n, cx| {
        n.fase = Fase::Desfecho(Box::new(parada()));
        cx.notify();
    });
    cx.run_until_parked();
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "o aviso do EPEC fora da pasta", move |cx| {
        cx.update(|cx| {
            matches!(&nova.read(cx).fase, Fase::Desfecho(d)
                if matches!(&**d, DesfechoNfeEmissao::EpecRegistrado { aviso: Some(a), .. }
                    if a.contains("não tem o protocolo")))
        })
    });
    assert!(existe(cx, &c, "nfe-epec-fora-da-pasta"));
    assert!(existe(cx, &c, "nfe-depois-do-epec"));
    // a nota que nem esta na pasta: a tela nao manda retomar
    let sumiu = DesfechoNfeEmissao::EpecRegistrado {
        chave: epec.chave.clone(),
        numero: "4".into(),
        serie: "1".into(),
        protocolo: "1".into(),
        aviso: Some("a nota não está na pasta".into()),
        na_pasta: false,
    };
    c.nova.update(cx, |n, cx| {
        n.fase = Fase::Desfecho(Box::new(sumiu));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(existe(cx, &c, "nfe-epec-fora-da-pasta"));
    assert!(!existe(cx, &c, "nfe-depois-do-epec"));
    // a nota do EPEC sai autorizada na mesma retomada que pede a baixa da primeira: o pedido fica na tela
    let da_primeira = LinhaDaRetomada {
        chave: primeira,
        numero: "3".into(),
        texto: "a SEFAZ não tem esta nota".into(),
        gravidade: crate::modelo::certificado::Gravidade::Aviso,
        situacao: Some(Situacao::Pendente),
        enviada: false,
        destino: None,
    };
    let autorizada = DesfechoNfeEmissao::Autorizada {
        chave: epec.chave.clone(),
        numero: "4".into(),
        serie: "1".into(),
        protocolo: "135260000000004".into(),
        guardada: true,
        recuperada: false,
        avisos: Vec::new(),
    };
    let da_segunda = LinhaDaRetomada {
        chave: epec.chave,
        numero: "4".into(),
        texto: "a SEFAZ recusou a transmissão".into(),
        gravidade: crate::modelo::certificado::Gravidade::Erro,
        situacao: Some(Situacao::Epec),
        enviada: true,
        destino: None,
    };
    let resumo = ResumoDaRetomada {
        gravidade: da_primeira.gravidade,
        texto: String::new(),
        linhas: vec![da_primeira, da_segunda],
    };
    // recusada a do EPEC, a tela volta a editar: o pedido da primeira aparece la', e so' ele
    let recusada = DesfechoNfeEmissao::Rejeitada {
        cstat: String::new(),
        motivo: "NCM inexistente".into(),
        o_que_fazer: "Corrija e envie de novo.".into(),
        passo: PassoNfe::Conferir,
        numero: "4".into(),
        guia: None,
    };
    let corrige = CorrecaoNfe::da_linha(&notas.registro(&antes.substituida_por).unwrap()).unwrap();
    c.nova.update(cx, |n, cx| {
        n.retomou_no_ensaio(resumo.clone(), Some((recusada, Some(corrige))), cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert!(matches!(n.fase, Fase::Editando));
        assert_eq!(n.outras.len(), 1, "{:?}", n.outras);
        assert_eq!(n.outras[0].numero, "3");
    });
    assert!(existe(cx, &c, "nfe-outra-da-retomada"));
    // fechado o aviso da recusa, o pedido da outra fica
    c.nova.update(cx, |n, cx| {
        n.rejeicao = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(existe(cx, &c, "nfe-outra-da-retomada"));
    // corrigida e autorizada, a tela ainda diz o que fazer com a primeira, sem a recusa velha
    c.nova
        .update(cx, |n, cx| n.terminou_no_ensaio(autorizada.clone(), cx));
    cx.run_until_parked();
    assert!(existe(cx, &c, "nfe-original-do-epec"));
    assert!(existe(cx, &c, "nfe-outra-da-retomada"));
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert!(n.retomada.is_none());
        assert!(n.outras.iter().all(|l| l.numero == "3"), "{:?}", n.outras);
    });
    // autorizada na propria retomada
    c.nova.update(cx, |n, cx| {
        n.retomou_no_ensaio(resumo, Some((autorizada, None)), cx);
    });
    cx.run_until_parked();
    assert!(existe(cx, &c, "nfe-original-do-epec"));
    assert!(existe(cx, &c, "nfe-outra-da-retomada"));
}

/// O detalhe de outra nota, aberto antes da emissao, nao pode aparecer no lugar da lista: a pessoa cancelaria a nota errada.
#[gpui_kit::test]
fn ver_na_lista_mostra_a_lista_e_nao_o_detalhe_aberto_antes(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    clicar(cx, &c, "nfe-enviar");
    esperar_o_desfecho(cx, &c);
    let nfe = cx.update(|cx| c.raiz.read(cx).nfe.clone());
    nfe.update(cx, |n, _| n.detalhe_aberto = true);
    c.nova.update(cx, |n, cx| n.ver_na_lista(cx));
    cx.run_until_parked();
    assert!(cx.update(|cx| c.raiz.read(cx).tela == Tela::Notas));
    assert!(!cx.update(|cx| nfe.read(cx).detalhe_aberto));
}

/// O EPEC que nao sai devolve a tela a' nota pendente: o formulario aberto emitiria uma gemea dela.
#[gpui_kit::test]
fn a_contingencia_que_nao_saiu_volta_a_nota_sem_resposta(cx: &mut TestAppContext) {
    let (c, primeira) = nota_parada(cx);
    let mesma = |cx: &mut TestAppContext| match desfecho(cx, &c) {
        Some(
            DesfechoNfeEmissao::SefazFora { chave, .. }
            | DesfechoNfeEmissao::SemResposta { chave, .. },
        ) => assert_eq!(chave, primeira),
        outro => panic!("{outro:?}"),
    };
    let recusado = DesfechoNfeEmissao::EpecRecusado {
        texto: "Recusado no ensaio.".into(),
    };
    for (d, espera) in [
        (recusado, "Recusado no ensaio."),
        (
            DesfechoNfeEmissao::Recusada {
                pendencias: vec![crate::modelo::nfe_nova::PendenciaNfe {
                    passo: PassoNfe::Conferir,
                    item: None,
                    mensagem: "O certificado venceu.".into(),
                    como_resolver: "Troque-o.".into(),
                }],
            },
            "O certificado venceu. Troque-o.",
        ),
    ] {
        c.nova.update(cx, |n, cx| n.terminou_no_ensaio(d, cx));
        cx.run_until_parked();
        mesma(cx);
        cx.update(|cx| assert_eq!(c.nova.read(cx).nao_saiu.as_deref(), Some(espera)));
        assert!(existe(cx, &c, "nfe-nao-saiu"));
        assert!(existe(cx, &c, "nfe-retomar"));
        // nada saiu: a pendente nao se diz ligada a nenhuma contingencia
        assert!(!existe(cx, &c, "nfe-original-do-epec"));
        assert!(cx.update(|cx| c.nova.read(cx).original.is_none()));
    }
    // o servico parado no meio: a nota do EPEC ficou na pasta, e e' ela que se retoma, sem oferecer outra
    let mut do_epec = primeira.clone();
    do_epec.replace_range(34..35, "4");
    let parado = DesfechoNfeEmissao::SefazFora {
        chave: do_epec.clone(),
        numero: "4".into(),
        serie: "1".into(),
        motivo: "Servico paralisado.".into(),
    };
    c.nova.update(cx, |n, cx| n.terminou_no_ensaio(parado, cx));
    cx.run_until_parked();
    assert!(existe(cx, &c, "nfe-original-do-epec"));
    assert!(existe(cx, &c, "nfe-retomar"));
    assert!(!existe(cx, &c, "nfe-epec-no-lugar"));
    // a chamada que cai sem chave nao troca a nota da tela nem a original
    let caiu = DesfechoNfeEmissao::SemResposta {
        chave: String::new(),
        numero: String::new(),
        serie: String::new(),
        outra_nota: None,
    };
    c.nova.update(cx, |n, cx| n.terminou_no_ensaio(caiu, cx));
    cx.run_until_parked();
    let na_tela = desfecho(cx, &c);
    assert!(
        matches!(&na_tela, Some(DesfechoNfeEmissao::SefazFora { chave, .. }) if *chave == do_epec),
        "{na_tela:?}"
    );
    cx.update(|cx| {
        let original = c.nova.read(cx).original.as_deref();
        assert!(
            matches!(original, Some(DesfechoNfeEmissao::SefazFora { chave, .. } | DesfechoNfeEmissao::SemResposta { chave, .. }) if *chave == primeira)
        );
    });
    assert!(existe(cx, &c, "nfe-nao-saiu"));
    assert_eq!(c.transporte.chamadas_de(EVT), 0);
    // a nota do EPEC nao esta na pasta: a tela volta a' original, que segue pendente, e nao solta a venda
    clicar(cx, &c, "nfe-retomar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a retomada", move |cx| {
        cx.update(|cx| nova.read(cx).retomada.is_some())
    });
    mesma(cx);
    assert!(existe(cx, &c, "nfe-retomar") && !existe(cx, &c, "nfe-nova-nota-limpa"));
}

#[gpui_kit::test]
fn com_nota_sem_resposta_a_contingencia_nao_e_oferecida_e_nada_sai(cx: &mut TestAppContext) {
    // a pasta do ensaio tem uma NF-e sem resposta: o EPEC seria OUTRA nota para a mesma venda
    let c = cenario(cx, "homologacao", RoteiroEmissao::Fora, Some(true));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    let nova = c.nova.clone();
    esperar_ate(cx, "as pendentes lidas", move |cx| {
        cx.update(|cx| nova.read(cx).pendentes == 1)
    });
    clicar(cx, &c, "nfe-verificar-sefaz");
    let nova = c.nova.clone();
    esperar_ate(cx, "a resposta da SEFAZ", move |cx| {
        cx.update(|cx| nova.read(cx).status.is_some())
    });
    assert!(!cx.update(|cx| c.nova.read(cx).pode_epec(cx)));
    assert!(!existe(cx, &c, "nfe-emitir-epec"));
    // nem chamando o botao por baixo dos panos
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova
            .update(cx, |n, cx| n.emitir_em_contingencia(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(c.transporte.chamadas_de(EVT), 0);
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
    assert!(matches!(fase(cx, &c), Fase::Editando));
}

/// Com a verificacao da SEFAZ no ar, o envio nao comeca (nem pelo botao, nem chamado por baixo dos panos): a volta da
/// verificacao poria a fase de antes por cima do envio e o botao Enviar voltaria a valer no meio dele.
#[gpui_kit::test]
fn com_a_verificacao_no_ar_o_envio_nao_comeca(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    assert!(cx.update(|cx| c.nova.read(cx).pode_enviar()));
    cx.update(|cx| c.nova.update(cx, |n, _| n.verificando = true));
    assert!(!cx.update(|cx| c.nova.read(cx).pode_enviar()));
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.enviar(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert!(matches!(fase(cx, &c), Fase::Editando));
    assert_eq!(c.transporte.chamadas_de(AUT), 0);
    cx.update(|cx| c.nova.update(cx, |n, _| n.verificando = false));
    assert!(cx.update(|cx| c.nova.read(cx).pode_enviar()));
}

// ---------------------------------------------------------------- producao

#[gpui_kit::test]
fn em_producao_sem_a_marcacao_nao_ha_nenhuma_chamada(cx: &mut TestAppContext) {
    let c = cenario(cx, "producao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    assert!(existe(cx, &c, "nfe-entendo-efeito-fiscal"));
    assert!(!cx.update(|cx| c.nova.read(cx).pode_enviar()));
    // clicar no botao desabilitado e chamar o envio por baixo dos panos: nada sai
    clicar(cx, &c, "nfe-enviar");
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| n.enviar(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert!(matches!(fase(cx, &c), Fase::Editando));
    assert!(
        c.transporte.chamadas().is_empty(),
        "{:?}",
        c.transporte.chamadas()
    );
    // com a marcacao, o envio acontece (as respostas da SEFAZ aqui sao de teste)
    clicar(cx, &c, "nfe-entendo-efeito-fiscal");
    assert!(cx.update(|cx| c.nova.read(cx).pode_enviar()));
    clicar(cx, &c, "nfe-enviar");
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoNfeEmissao::Autorizada { .. }), "{d:?}");
    assert_eq!(c.transporte.chamadas_de(AUT), 1);
}

#[gpui_kit::test]
fn clique_duplo_no_enviar_envia_uma_vez(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(false));
    ate_o_conferir_com_produto_do_cadastro(cx, &c);
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.enviar(window, cx);
            n.enviar(window, cx);
        });
    })
    .unwrap();
    let d = esperar_o_desfecho(cx, &c);
    assert!(matches!(d, DesfechoNfeEmissao::Autorizada { .. }));
    assert_eq!(c.transporte.chamadas_de(AUT), 1);
    assert_eq!(
        notas_da_pasta(&c)
            .iter()
            .filter(|(_, s)| *s == Situacao::Autorizada)
            .count(),
        2,
        "a do ensaio e a nova (a outra do ensaio esta cancelada)"
    );
}

// ---------------------------------------------------------------- nota como modelo e produtos

#[gpui_kit::test]
fn a_nota_anterior_vira_o_assistente_preenchido(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    let chave = c.ensaio.clone().unwrap().autorizada;
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.raiz.update(cx, |r, cx| {
            r.usar_nfe_como_modelo(chave.clone(), window, cx)
        });
    })
    .unwrap();
    let nova = c.nova.clone();
    esperar_ate(cx, "o modelo aplicado", move |cx| {
        cx.update(|cx| !nova.read(cx).dados.vazio())
    });
    let (tela, escolha, doc, itens, passo_atual, avisos) = cx.update(|cx| {
        let r = c.raiz.read(cx);
        let n = r.nova_nfe.read(cx);
        (
            r.tela,
            r.escolha_notas,
            n.dados.documento.clone(),
            n.dados.itens.clone(),
            n.passo,
            n.dados.avisos_do_modelo.clone(),
        )
    });
    assert_eq!(tela, Tela::NovaNota);
    assert_eq!(escolha, EscolhaDeNotas::Nfe);
    assert_eq!(doc, "52998224725");
    assert_eq!(itens.len(), 1);
    assert_eq!(itens[0].descricao, "Cafe torrado 500g");
    assert_eq!(itens[0].quantidade, "2");
    assert_eq!(itens[0].valor, "15,90");
    assert_eq!(passo_atual, PassoNfe::ParaQuem);
    let _ = avisos;
    // o nome de teste da homologacao nao vem: a conferencia aponta
    let falta = cx.update(|cx| {
        let n = c.nova.read(cx);
        n.todas_as_pendencias()
    });
    assert!(
        falta.iter().any(|p| p.mensagem.contains("nome")),
        "{falta:?}"
    );
    // pedir outra nota como modelo com o assistente preenchido pergunta antes (nao substitui calado)
    let chave2 = c.ensaio.clone().unwrap().cancelada;
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.raiz.update(cx, |r, cx| {
            r.usar_nfe_como_modelo(chave2.clone(), window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    let ainda = cx.update(|cx| c.nova.read(cx).dados.documento.clone());
    assert_eq!(
        ainda, "52998224725",
        "o assistente não foi substituido sem confirmar"
    );
    assert!(c.transporte.chamadas().is_empty());
}

#[gpui_kit::test]
fn a_tela_de_produtos_lista_edita_e_apaga(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    assert!(existe(cx, &c, "produto-editar-0"));
    clicar(cx, &c, "produto-editar-0");
    assert!(existe(cx, &c, "produto-salvar"));
    // NCM com poucos digitos: nao guarda e explica
    digitar(cx, &c, "produto-Ncm", "0901");
    clicar(cx, &c, "produto-salvar");
    assert!(cx.update(|cx| c.produtos.read(cx).erro_atual().is_some()));
    digitar(cx, &c, "produto-Ncm", "09012200");
    digitar(cx, &c, "produto-Valor", "17,50");
    clicar(cx, &c, "produto-salvar");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o produto editado gravado", move |_| {
        servicos
            .ler_produtos(&config)
            .cadastro
            .produtos
            .iter()
            .any(|p| p.valor == "17,50" && p.ncm == "09012200")
    });
    // apagar
    let alvo = c.servicos.ler_produtos(&c.config).cadastro.produtos[1].clone();
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.produtos
            .update(cx, |p, cx| p.apagar(alvo.clone(), window, cx));
    })
    .unwrap();
    let (servicos, config, codigo) = (
        Arc::clone(&c.servicos),
        c.config.clone(),
        alvo.codigo.clone(),
    );
    esperar_ate(cx, "o produto apagado", move |_| {
        !servicos
            .ler_produtos(&config)
            .cadastro
            .produtos
            .iter()
            .any(|p| p.codigo == codigo)
    });
    assert_eq!(
        c.servicos.ler_produtos(&c.config).cadastro.produtos.len(),
        2
    );
    assert!(c.transporte.chamadas().is_empty());
}

/// O bloco do Imposto Seletivo aparece so' no produto da lista, a resposta soma o imposto e a escolha rara mora nos
/// detalhes fiscais.
#[gpui_kit::test]
fn o_imposto_seletivo_se_responde_no_cartao_do_produto(cx: &mut TestAppContext) {
    let c = cenario_em(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |_| {},
        Arc::new(NcmSemRede),
        Arc::new(|| "2027-03-20T15:00:00Z".parse().unwrap()),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    assert!(
        !existe(cx, &c, "nfe-seletivo-0"),
        "o cafe nao esta' na lista"
    );
    let id = cx.update(|cx| c.nova.read(cx).linhas[0].id);
    digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "22030000");
    digitar(cx, &c, &format!("nfe-item-{id}-Valor"), "100,00");
    assert!(existe(cx, &c, "nfe-seletivo-0"));
    let total = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let n = c.nova.read(cx);
            n.dados.totais(&n.ctx).total
        })
    };
    let classe = |cx: &mut TestAppContext| {
        cx.update(|cx| c.nova.read(cx).dados.itens[0].seletivo.classe.clone())
    };
    // ninguem escolheu pela pessoa
    assert_eq!((classe(cx).as_str(), total(cx)), ("", 10_000));
    clicar(cx, &c, "nfe-seletivo-0-fabrico");
    assert!(!existe(cx, &c, "nfe-seletivo-0-conta"), "falta o teor");
    digitar(cx, &c, &format!("nfe-item-{id}-SeletivoTeor"), "4,8");
    assert!(existe(cx, &c, "nfe-seletivo-0-conta"));
    assert_eq!((classe(cx).as_str(), total(cx)), ("000001", 10_420));
    // o chope e' outra linha da tabela
    clicar(cx, &c, "nfe-seletivo-0-excecao-1");
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.itens[0].extipi.clone()),
        "01"
    );
    clicar(cx, &c, "nfe-seletivo-0-revendo");
    assert_eq!((classe(cx).as_str(), total(cx)), ("410003", 10_000));
    assert!(!existe(cx, &c, &format!("nfe-item-{id}-SeletivoTeor")));
    assert!(!existe(cx, &c, "nfe-seletivo-0-situacao-1"));
    clicar(cx, &c, "nfe-detalhes-0");
    clicar(cx, &c, "nfe-seletivo-0-situacao-1");
    assert_eq!(classe(cx), "000002");
    assert!(c.transporte.chamadas().is_empty());
}

/// O cadastro guarda a situacao antes de o imposto comecar, para a primeira nota ja' sair com ela.
#[gpui_kit::test]
fn o_imposto_seletivo_se_guarda_no_cadastro_de_produtos(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    clicar(cx, &c, "produto-editar-0");
    assert!(!existe(cx, &c, "produto-seletivo"));
    digitar(cx, &c, "produto-Ncm", "22030000");
    assert!(existe(cx, &c, "produto-seletivo"));
    assert!(!existe(cx, &c, "produto-seletivo-situacao-0"));
    clicar(cx, &c, "produto-seletivo-todas");
    assert!(existe(cx, &c, "produto-seletivo-situacao-0"));
    clicar(cx, &c, "produto-seletivo-fabrico");
    // o cadastro recusa duas casas: com o codigo trocado, o produto antigo continua la'
    let antigo = c.servicos.ler_produtos(&c.config).cadastro.produtos[0]
        .codigo
        .clone();
    digitar(cx, &c, "produto-Codigo", "NOVO1");
    digitar(cx, &c, "produto-SeletivoTeor", "4,85");
    clicar(cx, &c, "produto-salvar");
    let produtos = c.produtos.clone();
    esperar_ate(cx, "a recusa do teor", move |cx| {
        cx.update(|cx| produtos.read(cx).erro_atual().is_some())
    });
    let lidos = c.servicos.ler_produtos(&c.config).cadastro.produtos;
    assert!(lidos.iter().any(|p| p.codigo == antigo));
    digitar(cx, &c, "produto-SeletivoTeor", "4,8");
    // a base e' de cada venda
    assert!(!existe(cx, &c, "produto-SeletivoBase"));
    clicar(cx, &c, "produto-salvar");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o produto gravado", move |_| {
        (servicos.ler_produtos(&config).cadastro.produtos.iter())
            .any(|p| p.seletivo.classe == "000001" && p.seletivo.teor == "4,8")
    });
}

/// Para o cadastro `c1` e `C1` sao o mesmo produto, e o codigo apagado na edicao continua o de antes: guardar nao pode
/// excluir o produto que acabou de gravar.
#[gpui_kit::test]
fn mudar_so_a_caixa_do_codigo_ou_apaga_lo_nao_exclui_o_produto(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    let nome = c.servicos.ler_produtos(&c.config).cadastro.produtos[0]
        .descricao
        .clone();
    let codigo = c.servicos.ler_produtos(&c.config).cadastro.produtos[0]
        .codigo
        .to_lowercase();
    for (digitado, valor) in [(codigo.as_str(), "21,00"), ("", "22,00")] {
        clicar(cx, &c, "produto-editar-0");
        // a lista muda por baixo da edicao aberta: o produto editado continua sendo ele, e nao o vizinho
        cx.update(|cx| c.produtos.update(cx, |p, _| p.inverter_a_lista()));
        digitar(cx, &c, "produto-Codigo", digitado);
        if digitado.is_empty() {
            cx.update_window(c.janela.into(), |_, window, cx| {
                window.press("backspace", cx)
            })
            .unwrap();
        }
        digitar(cx, &c, "produto-Valor", valor);
        clicar(cx, &c, "produto-salvar");
        let (servicos, config, nome) = (Arc::clone(&c.servicos), c.config.clone(), nome.clone());
        esperar_ate(cx, "o produto gravado", move |_| {
            let l = servicos.ler_produtos(&config).cadastro.produtos;
            l.len() == 3 && l.iter().any(|p| p.valor == valor && p.descricao == nome)
        });
        cx.run_until_parked();
        let l = c.servicos.ler_produtos(&c.config).cadastro.produtos;
        let p = l.iter().find(|p| p.valor == valor);
        assert!(
            l.len() == 3 && p.is_some_and(|p| p.codigo.to_lowercase() == codigo),
            "{l:?}"
        );
    }
}

/// Recusado porque outro programa mudou o produto, a frase manda cancelar e abrir de novo: a edicao nova traz o que mudou.
#[gpui_kit::test]
fn depois_da_recusa_o_produto_reabre_com_o_que_mudou_no_codigo_ou_preco(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    clicar(cx, &c, "produto-editar-0");
    let mut de_fora = c.servicos.ler_produtos(&c.config).cadastro.produtos[0].clone();
    let codigo = de_fora.codigo.clone();
    de_fora.valor = "99,00".into();
    (c.servicos.guardar_produtos(&c.config, vec![de_fora])).unwrap();
    digitar(cx, &c, "produto-Descricao", "Nome novo");
    clicar(cx, &c, "produto-salvar");
    let produtos = c.produtos.clone();
    esperar_ate(cx, "a recusa", move |cx| {
        cx.update(|cx| {
            let erro = produtos.read(cx).erro_atual().map(str::to_string);
            erro.is_some_and(|e| e.contains("mudou no cadastro"))
        })
    });
    clicar(cx, &c, "produto-cancelar");
    clicar(cx, &c, "produto-editar-0");
    digitar(cx, &c, "produto-Descricao", "Nome novo");
    clicar(cx, &c, "produto-salvar");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o produto gravado com o preco de fora", move |_| {
        let l = servicos.ler_produtos(&config).cadastro.produtos;
        let p = l.iter().find(|p| p.codigo == codigo);
        p.is_some_and(|p| p.descricao == "Nome novo" && p.valor == "99,00")
    });
}

#[gpui_kit::test]
fn o_rascunho_da_nfe_sobrevive_a_fechar_a_janela(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    mostrar_a_nova_nfe(cx, &c);
    digitar(cx, &c, "nfe-Nome", "Cliente do rascunho");
    // o rascunho espera uns instantes depois da ultima mudanca (o relogio do teste e' do executor)
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o rascunho gravado", move |_| {
        servicos
            .ler_rascunho_nfe(&config)
            .is_some_and(|r| r.dados.nome == "Cliente do rascunho")
    });
    // o rascunho da NFS-e e' outro arquivo
    assert!(c.servicos.ler_rascunho(&c.config).is_none());
}

// ---------------------------------------------------------------- Buscar NCM

/// O dialogo de busca (NCM ou classificacao) da tela `buscar` mostra a lista (a busca roda fora da tela).
fn esperar_a_lista(
    cx: &mut TestAppContext,
    buscar: Entity<super::buscar_codigo::BuscarCodigo>,
    pronto: impl Fn(&[String]) -> bool + 'static,
) {
    esperar_ate(cx, "a lista do dialogo de busca", move |cx| {
        cx.update(|cx| pronto(&buscar.read(cx).codigos()))
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn o_buscar_ncm_do_produto_mostra_as_opcoes_e_so_preenche_o_que_a_pessoa_clica(
    cx: &mut TestAppContext,
) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    let ncm = |cx: &mut TestAppContext| cx.update(|cx| c.nova.read(cx).dados.itens[0].ncm.clone());
    assert_eq!(ncm(cx), "09012100");
    clicar(cx, &c, "nfe-buscar-ncm-0");
    // o dialogo abre buscando pela descricao do produto
    assert!(existe(cx, &c, "buscar-ncm-busca"));
    let buscar = cx.update(|cx| c.nova.read(cx).buscar_ncm.clone());
    assert_eq!(
        cx.update(|cx| buscar.read(cx).termo(cx)),
        "Cafe torrado 500g"
    );
    digitar(cx, &c, "buscar-ncm-busca", "camiseta algodao");
    esperar_a_lista(cx, buscar.clone(), |l| l.iter().any(|n| n == "61091000"));
    // varias opcoes: nada e' escolhido sozinho
    assert_eq!(ncm(cx), "09012100");
    digitar(cx, &c, "buscar-ncm-busca", "2203");
    esperar_a_lista(cx, buscar, |l| l == ["22030000"]);
    // nem quando a busca devolve um so'
    assert_eq!(ncm(cx), "09012100");
    clicar(cx, &c, "buscar-ncm-0");
    assert_eq!(ncm(cx), "22030000");
    assert!(!existe(cx, &c, "buscar-ncm-busca"), "o dialogo fecha");
    let campo = cx.update(|cx| {
        let n = c.nova.read(cx);
        n.linhas[0].entradas[&crate::modelo::nfe_campos::CampoItem::Ncm]
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(campo, "2203.00.00");
    assert!(c.transporte.chamadas().is_empty());
}

#[gpui_kit::test]
fn o_buscar_ncm_do_cadastro_de_produtos_preenche_e_guarda(cx: &mut TestAppContext) {
    let c = cenario(cx, "homologacao", RoteiroEmissao::Autorizada, Some(true));
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    clicar(cx, &c, "produto-editar-0");
    clicar(cx, &c, "produto-buscar-ncm");
    let buscar = cx.update(|cx| c.produtos.read(cx).buscar_ncm.clone());
    digitar(cx, &c, "buscar-ncm-busca", "2203");
    esperar_a_lista(cx, buscar, |l| l == ["22030000"]);
    clicar(cx, &c, "buscar-ncm-0");
    clicar(cx, &c, "produto-salvar");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "o NCM escolhido gravado", move |_| {
        servicos
            .ler_produtos(&config)
            .cadastro
            .produtos
            .iter()
            .any(|p| p.ncm == "22030000")
    });
    assert!(c.transporte.chamadas().is_empty());
}

/// No regime normal a classificacao do IBS/CBS se guarda em Produtos e vai com o produto para a nota.
#[gpui_kit::test]
fn a_classificacao_do_ibs_cbs_se_guarda_em_produtos_no_regime_normal(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.crt = 3,
        Arc::new(NcmSemRede),
    );
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    clicar(cx, &c, "produto-editar-0");
    clicar(cx, &c, "produto-buscar-ctrib");
    let buscar = cx.update(|cx| c.produtos.read(cx).buscar_class_trib.clone());
    digitar(cx, &c, "buscar-ctrib-busca", "cesta basica");
    esperar_a_lista(cx, buscar, |l| l == ["200003"]);
    clicar(cx, &c, "buscar-ctrib-0");
    clicar(cx, &c, "produto-salvar");
    let (servicos, config) = (Arc::clone(&c.servicos), c.config.clone());
    esperar_ate(cx, "a classificacao gravada", move |_| {
        let lido = servicos.ler_produtos(&config).cadastro;
        lido.produtos.iter().any(|p| p.class_trib == "200003")
    });
    assert!(c.transporte.chamadas().is_empty());
}

/// O produto digitado com o codigo de um do cadastro leva a classificacao dele, e nao a tributacao integral; a que a pessoa
/// digitou fica.
#[gpui_kit::test]
fn o_produto_digitado_leva_a_classificacao_do_cadastro(cx: &mut TestAppContext) {
    for (digitada, fica) in [("", "200003"), ("000001", "000001")] {
        let c = cenario_com(
            cx,
            "homologacao",
            RoteiroEmissao::Autorizada,
            Some(true),
            |config| config.nfe.crt = 3,
            Arc::new(NcmSemRede),
        );
        let mut cafe = c.servicos.ler_produtos(&c.config).cadastro.produtos;
        cafe.retain(|p| p.codigo == "C1");
        cafe[0].class_trib = "200003".into();
        (c.servicos.guardar_produtos(&c.config, cafe)).unwrap();
        mostrar_a_nova_nfe(cx, &c);
        // o cadastro mudou com o programa aberto: a tela o le de novo ao abrir
        let nova = c.nova.clone();
        esperar_ate(cx, "a classificacao nova no cadastro da tela", move |cx| {
            cx.update(|cx| {
                let p = &nova.read(cx).cadastro.produtos;
                p.iter().any(|p| p.class_trib == "200003")
            })
        });
        para_quem(cx, &c);
        clicar(cx, &c, "nfe-continuar");
        clicar(cx, &c, "nfe-produto-novo");
        let id = cx.update(|cx| c.nova.read(cx).linhas[0].id);
        for (campo, texto) in [
            ("Descricao", "Cafe digitado"),
            ("Codigo", "C1"),
            ("Valor", "50"),
            ("Ncm", "09012100"),
        ] {
            digitar(cx, &c, &format!("nfe-item-{id}-{campo}"), texto);
        }
        clicar(cx, &c, "nfe-detalhes-0");
        if !digitada.is_empty() {
            digitar(cx, &c, &format!("nfe-item-{id}-ClassTrib"), digitada);
        }
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                n.ir_para_o_passo(PassoNfe::ComoRecebeu, window, cx);
            });
        })
        .unwrap();
        let (class, campo) = cx.update(|cx| {
            let n = c.nova.read(cx);
            let e = &n.linhas[0].entradas[&crate::modelo::nfe_campos::CampoItem::ClassTrib];
            let campo = e.read(cx).value().to_string();
            (n.dados.itens[0].class_trib.clone(), campo)
        });
        assert_eq!((class.as_str(), campo.as_str()), (fica, fica));
        // trocado o NCM, a que veio do cadastro sai do produto e do campo; a digitada fica
        clicar(cx, &c, "nfe-voltar");
        digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "82100090");
        let depois = if digitada.is_empty() { "" } else { digitada };
        let (class, campo) = cx.update(|cx| {
            let n = c.nova.read(cx);
            let e = &n.linhas[0].entradas[&crate::modelo::nfe_campos::CampoItem::ClassTrib];
            let campo = e.read(cx).value().to_string();
            (n.dados.itens[0].class_trib.clone(), campo)
        });
        assert_eq!((class.as_str(), campo.as_str()), (depois, depois));
    }
}

/// Com a nota no Conferir, a classificacao posta em Produtos entra nela ao voltar, e a conferencia se refaz.
#[gpui_kit::test]
fn a_classificacao_posta_em_produtos_entra_na_nota_aberta(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| {
            config.nfe.crt = 3;
            config.nfe.regime_pis_cofins = "nao_cumulativo".into();
        },
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    cx.update(|cx| {
        c.nova.update(cx, |n, _| {
            n.dados.itens[0].aliquota_icms = "18".into();
            n.dados.pagamento = crate::modelo::nfe_fiscal::Pagamento::Pix;
        });
    });
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.ir_para_o_passo(PassoNfe::Conferir, window, cx);
        });
    })
    .unwrap();
    // no passo dos produtos, a releitura tambem completa, e o campo mostra
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            let limpo = n.cadastro.clone();
            for p in &mut n.cadastro.produtos {
                p.class_trib = "200034".into();
            }
            n.passo = PassoNfe::OQueVendeu;
            n.aplicar_o_cadastro(window, cx);
            assert_eq!(n.dados.itens[0].class_trib, "200034");
            n.dados.itens[0].class_trib.clear();
            n.cadastro = limpo;
            n.ir_para_o_passo(PassoNfe::Conferir, window, cx);
        });
    })
    .unwrap();
    let versao = cx.update(|cx| c.nova.read(cx).versao_da_conferencia);
    let mut cafe = c.servicos.ler_produtos(&c.config).cadastro.produtos;
    cafe.retain(|p| p.codigo == "C1");
    cafe[0].class_trib = "200003".into();
    (c.servicos.guardar_produtos(&c.config, cafe)).unwrap();
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    mostrar_a_nova_nfe(cx, &c);
    let (nova, janela) = (c.nova.clone(), c.janela);
    esperar_ate(cx, "a classificacao na nota", move |cx| {
        cx.update_window(janela.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| nova.read(cx).dados.itens[0].class_trib == "200003")
    });
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert_eq!(n.passo, PassoNfe::Conferir);
        assert!(n.versao_da_conferencia > versao, "a conferencia se refez");
    });
    esperar_a_conferencia(cx, &c);
    cx.update(|cx| {
        let n = c.nova.read(cx);
        assert!(n.conferencia.limpa(), "{:?}", n.conferencia.erros);
    });
    // o cadastro que deixou de se ler e voltou, sem mudar a nota: a pendencia entra e sai da conferencia
    for (ruim, erros) in [(true, 1), (false, 0)] {
        cx.update_window(c.janela.into(), |_, window, cx| {
            c.nova.update(cx, |n, cx| {
                let class = if ruim { "" } else { "200003" };
                n.dados.itens[0].class_trib = class.into();
                if ruim {
                    n.cadastro.produtos.clear();
                }
                n.leitura_ruim = ruim;
                n.aplicar_o_cadastro(window, cx);
            });
        })
        .unwrap();
        esperar_a_conferencia(cx, &c);
        cx.update(|cx| {
            let n = c.nova.read(cx);
            assert_eq!(
                n.conferencia.erros.len(),
                erros,
                "{:?}",
                n.conferencia.erros
            );
        });
    }
    mostrar_a_nova_nfe(cx, &c);
    let nova = c.nova.clone();
    esperar_ate(cx, "o cadastro de volta", move |cx| {
        cx.update(|cx| !nova.read(cx).cadastro.produtos.is_empty())
    });
    esperar_a_conferencia(cx, &c);
    // a da nota que nao e' a do cadastro se avisa na conferencia
    cx.update_window(c.janela.into(), |_, window, cx| {
        c.nova.update(cx, |n, cx| {
            n.dados.itens[0].class_trib = "000001".into();
            n.conferir(window, cx);
        });
    })
    .unwrap();
    esperar_a_conferencia(cx, &c);
    cx.update(|cx| {
        let avisos = &c.nova.read(cx).conferencia.avisos;
        assert!(
            avisos
                .iter()
                .any(|a| a.texto.contains("a do cadastro é 200003")),
            "{avisos:?}"
        );
    });
    // a classificacao que chega entre a conferencia e o clique: nada sai, e a pessoa confere de novo
    cx.update(|cx| {
        c.nova
            .update(cx, |n, _| n.dados.itens[0].class_trib.clear());
    });
    clicar(cx, &c, "nfe-enviar");
    let nova = c.nova.clone();
    esperar_ate(cx, "a classificacao que chegou depois", move |cx| {
        cx.update(|cx| {
            let n = nova.read(cx);
            !n.travado() && n.dados.itens[0].class_trib == "200003"
        })
    });
    assert!(c.transporte.chamadas().is_empty());
    // a que outro programa grava depois da conferencia tambem: o envio le o cadastro de novo
    esperar_a_conferencia(cx, &c);
    let mut p = c.servicos.ler_produtos(&c.config).cadastro.produtos;
    p.retain(|p| p.class_trib == "200003");
    let antes = p[0].clone();
    p[0].class_trib = "200034".into();
    (c.servicos.salvar_produto(&c.config, &p[0], Some(&antes))).unwrap();
    clicar(cx, &c, "nfe-enviar");
    let nova = c.nova.clone();
    esperar_ate(cx, "o aviso da classificacao nova", move |cx| {
        cx.update(|cx| {
            let n = nova.read(cx);
            let avisos = &n.conferencia.avisos;
            !n.travado()
                && avisos
                    .iter()
                    .any(|a| a.texto.contains("a do cadastro é 200034"))
        })
    });
    assert!(c.transporte.chamadas().is_empty());
}

/// O produto entra com a classificacao de Produtos, ela muda la' com a nota aberta e o NCM e' trocado na nota: a antiga nao passa
/// ao outro NCM. A digitada para ele fica.
#[gpui_kit::test]
fn a_classificacao_antiga_do_cadastro_nao_passa_ao_outro_ncm(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.crt = 3,
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    let cadastro_com = |cx: &mut TestAppContext, class: &str| {
        cx.update(|cx| {
            c.nova.update(cx, |n, _| {
                for p in &mut n.cadastro.produtos {
                    p.class_trib = class.into();
                }
            });
        });
    };
    cadastro_com(cx, "200003");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    cadastro_com(cx, "200034");
    let class = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let n = c.nova.read(cx);
            let campo = n.linhas[0].entradas[&crate::modelo::nfe_campos::CampoItem::ClassTrib]
                .read(cx)
                .value()
                .to_string();
            assert_eq!(campo, n.dados.itens[0].class_trib);
            campo
        })
    };
    assert_eq!(class(cx), "200003");
    let id = cx.update(|cx| c.nova.read(cx).linhas[0].id);
    digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "22030000");
    assert_eq!(class(cx), "");
    clicar(cx, &c, "nfe-detalhes-0");
    digitar(cx, &c, &format!("nfe-item-{id}-ClassTrib"), "000001");
    digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "22030001");
    assert_eq!(class(cx), "000001");
}

/// O cadastro que nao se leu nao diz a classificacao: a nota espera, a nao ser que a pessoa a digite.
#[gpui_kit::test]
fn sem_ler_o_cadastro_a_nota_nao_sai_com_a_integral_calada(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.crt = 3,
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    let avisa = |cx: &mut TestAppContext, crt: u8, ruim: bool, class: &str| {
        cx.update(|cx| {
            c.nova.update(cx, |n, _| {
                n.ctx.crt = crt;
                n.leitura_ruim = ruim;
                n.dados.itens = vec![crate::modelo::nfe_nova::ItemNfe {
                    class_trib: class.into(),
                    ..Default::default()
                }];
                let p = n.pendencias_do_passo(PassoNfe::OQueVendeu);
                p.iter()
                    .any(|p| p.mensagem.contains("cadastro de produtos não se lê"))
            })
        })
    };
    assert!(avisa(cx, 3, true, ""));
    assert!(!avisa(cx, 3, true, "000001"));
    assert!(!avisa(cx, 3, false, ""));
    assert!(!avisa(cx, 1, true, ""));
}

/// No Simples o campo nao aparece: a nota dele nao leva o grupo.
#[gpui_kit::test]
fn no_simples_a_classificacao_do_ibs_cbs_nao_se_pergunta(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.crt = 1,
        Arc::new(NcmSemRede),
    );
    cx.update(|cx| c.raiz.update(cx, |r, cx| r.ir_para(Tela::Produtos, cx)));
    let produtos = c.produtos.clone();
    esperar_ate(cx, "o cadastro na tela", move |cx| {
        cx.update(|cx| produtos.read(cx).total() == 3)
    });
    clicar(cx, &c, "produto-editar-0");
    assert!(existe(cx, &c, "produto-buscar-ncm"));
    assert!(!existe(cx, &c, "produto-buscar-ctrib"));
}

/// O regime normal com inscricao estadual responde o ICMS e a classificacao do IBS/CBS no mesmo lugar.
#[gpui_kit::test]
fn no_regime_normal_os_detalhes_tem_o_icms_e_a_classificacao(cx: &mut TestAppContext) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.crt = 3,
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    clicar(cx, &c, "nfe-detalhes-0");
    assert!(existe(cx, &c, "nfe-buscar-ctrib-0"));
    assert!(existe(cx, &c, "nfe-icms-0-0"));
}

// ---------------------------------------------------------------- Buscar classificacao (emitente sem IE)

#[gpui_kit::test]
fn o_buscar_classificacao_do_produto_sem_ie_so_preenche_o_que_a_pessoa_clica(
    cx: &mut TestAppContext,
) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.ie.clear(),
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    let class =
        |cx: &mut TestAppContext| cx.update(|cx| c.nova.read(cx).dados.itens[0].class_trib.clone());
    assert_eq!(class(cx), "");
    // o botao mora nos detalhes fiscais, junto do campo
    assert!(!existe(cx, &c, "nfe-buscar-ctrib-0"));
    clicar(cx, &c, "nfe-detalhes-0");
    clicar(cx, &c, "nfe-buscar-ctrib-0");
    assert!(existe(cx, &c, "buscar-ctrib-busca"));
    // atualizar a tabela e' so' da NCM
    assert!(!existe(cx, &c, "buscar-ctrib-atualizar"));
    let buscar = cx.update(|cx| c.nova.read(cx).buscar_class_trib.clone());
    // campo vazio: abre so' com a busca
    assert_eq!(cx.update(|cx| buscar.read(cx).termo(cx)), "");
    digitar(cx, &c, "buscar-ctrib-busca", "medicamentos");
    esperar_a_lista(cx, buscar.clone(), |l| l.len() > 1);
    // varias opcoes: nada e' escolhido sozinho
    assert_eq!(class(cx), "");
    digitar(cx, &c, "buscar-ctrib-busca", "cesta basica");
    esperar_a_lista(cx, buscar.clone(), |l| l == ["200003"]);
    // nem quando a busca devolve uma so'
    assert_eq!(class(cx), "");
    clicar(cx, &c, "buscar-ctrib-0");
    assert_eq!(class(cx), "200003");
    assert!(!existe(cx, &c, "buscar-ctrib-busca"), "o dialogo fecha");
    let campo = cx.update(|cx| {
        let n = c.nova.read(cx);
        n.linhas[0].entradas[&crate::modelo::nfe_campos::CampoItem::ClassTrib]
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(campo, "200003");
    // reaberto, busca pelo codigo do campo; o NCM do produto nao foi tocado
    clicar(cx, &c, "nfe-buscar-ctrib-0");
    assert_eq!(cx.update(|cx| buscar.read(cx).termo(cx)), "200003");
    esperar_a_lista(cx, buscar, |l| l == ["200003"]);
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.itens[0].ncm.clone()),
        "09012100"
    );
    assert!(c.transporte.chamadas().is_empty());
}

/// O dialogo da classificacao mostra o que a LC 214 diz do NCM do produto: o item da lei e as classificacoes do
/// anexo, clicaveis; sem citacao, diz que a lei nao o cita.
#[gpui_kit::test]
fn a_classificacao_sugerida_pelo_ncm_vem_com_o_item_da_lei_e_a_pessoa_clica(
    cx: &mut TestAppContext,
) {
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |config| config.nfe.ie.clear(),
        Arc::new(NcmSemRede),
    );
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    clicar(cx, &c, "nfe-detalhes-0");
    let class =
        |cx: &mut TestAppContext| cx.update(|cx| c.nova.read(cx).dados.itens[0].class_trib.clone());
    // cafe (0901.21.00): Anexo I, item 8, so' a 200003; nada escolhido sozinho
    clicar(cx, &c, "nfe-buscar-ctrib-0");
    let buscar = cx.update(|cx| c.nova.read(cx).buscar_class_trib.clone());
    assert_eq!(
        cx.update(|cx| buscar.read(cx).sugeridos()),
        [("Anexo I, item 8".to_string(), vec!["200003".to_string()])]
    );
    assert!(existe(cx, &c, "buscar-ctrib-sugestoes"));
    assert!(!existe(cx, &c, "buscar-ctrib-sem-sugestao"));
    assert_eq!(class(cx), "");
    clicar(cx, &c, "buscar-ctrib-sugestao-0-0");
    assert_eq!(class(cx), "200003");
    assert!(!existe(cx, &c, "buscar-ctrib-busca"), "o dialogo fecha");
    // com o NCM da cerveja a lei nao cita o produto: o dialogo diz
    let id = cx.update(|cx| c.nova.read(cx).linhas[0].id);
    digitar(cx, &c, &format!("nfe-item-{id}-Ncm"), "22030000");
    clicar(cx, &c, "nfe-buscar-ctrib-0");
    assert!(cx.update(|cx| buscar.read(cx).sugeridos()).is_empty());
    assert!(existe(cx, &c, "buscar-ctrib-sem-sugestao"));
    assert!(!existe(cx, &c, "buscar-ctrib-sugestoes"));
    // o Buscar NCM nao mostra a sugestao da classificacao
    clicar(cx, &c, "buscar-ctrib-cancelar");
    clicar(cx, &c, "nfe-buscar-ncm-0");
    assert!(!existe(cx, &c, "buscar-ncm-sugestoes"));
    assert!(!existe(cx, &c, "buscar-ncm-sem-sugestao"));
    assert!(c.transporte.chamadas().is_empty());
}

// ---------------------------------------------------------------- Atualizar a tabela da NCM

/// A tabela da NCM dos testes: anota as pastas e responde, em ordem, as `respostas` (sem mexer no processo nem ir a rede).
struct NcmDeTeste {
    carregadas: std::sync::Mutex<Vec<String>>,
    pedidas: std::sync::Mutex<Vec<String>>,
    /// `None` = a tarefa cai (`panic`).
    respostas: std::sync::Mutex<
        Vec<Option<Result<rustnf_app::ncm::Atualizacao, rustnf_app::ncm::ErroAtualizacao>>>,
    >,
}

impl TabelaNcm for NcmDeTeste {
    fn carregar(&self, pasta: &str) -> Result<bool, rustnf_app::ncm::ErroAtualizacao> {
        self.carregadas.lock().unwrap().push(pasta.to_string());
        Ok(false)
    }

    fn atualizar(&self, pasta: String) -> FuturoNcm {
        self.pedidas.lock().unwrap().push(pasta);
        let r = self.respostas.lock().unwrap().remove(0);
        Box::pin(async move { r.expect("a tarefa da atualizacao cai de proposito") })
    }
}

#[gpui_kit::test]
fn atualizar_a_tabela_da_ncm_pelo_dialogo_diz_o_que_houve(cx: &mut TestAppContext) {
    use rustnf_app::ncm::{Atualizacao, ErroAtualizacao};
    let atualizada = Atualizacao::Atualizada {
        de: chrono::NaiveDate::from_ymd_opt(2026, 12, 20),
        para: chrono::NaiveDate::from_ymd_opt(2027, 3, 1).unwrap(),
        ato: "Resolucao Gecex n 999/2027".into(),
        folhas: 10_600,
    };
    let gravador = Arc::new(NcmDeTeste {
        carregadas: std::sync::Mutex::default(),
        pedidas: std::sync::Mutex::default(),
        respostas: std::sync::Mutex::new(vec![
            None,
            Some(Err(ErroAtualizacao::Indisponivel)),
            Some(Ok(atualizada.clone())),
        ]),
    });
    let c = cenario_com(
        cx,
        "homologacao",
        RoteiroEmissao::Autorizada,
        Some(true),
        |_| {},
        gravador.clone(),
    );
    // a carga da configuracao poe em uso a tabela gravada na pasta de notas
    let pasta = c.config.notas.pasta.clone();
    assert!(gravador.carregadas.lock().unwrap().contains(&pasta));
    mostrar_a_nova_nfe(cx, &c);
    para_quem(cx, &c);
    clicar(cx, &c, "nfe-continuar");
    digitar(cx, &c, "nfe-busca-de-produto", "cafe torrado");
    clicar(cx, &c, "nfe-adicionar-produto-0");
    clicar(cx, &c, "nfe-buscar-ncm-0");
    let buscar = cx.update(|cx| c.nova.read(cx).buscar_ncm.clone());
    assert_eq!(cx.update(|cx| buscar.read(cx).aviso_tabela()), None);
    // so' no clique vai a rede
    assert!(gravador.pedidas.lock().unwrap().is_empty());
    let aviso = |cx: &mut TestAppContext,
                 b: Entity<super::buscar_codigo::BuscarCodigo>,
                 esperado: String| {
        esperar_ate(cx, "o aviso da atualizacao", move |cx| {
            cx.update(|cx| b.read(cx).aviso_tabela().as_deref() == Some(esperado.as_str()))
        });
    };
    // a tarefa que cai e' falha do programa, nao "confira a internet"
    clicar(cx, &c, "buscar-ncm-atualizar");
    aviso(cx, buscar.clone(), ErroAtualizacao::Interno.frase());
    clicar(cx, &c, "buscar-ncm-atualizar");
    aviso(cx, buscar.clone(), ErroAtualizacao::Indisponivel.frase());
    assert!(existe(cx, &c, "buscar-ncm-aviso-tabela"));
    clicar(cx, &c, "buscar-ncm-atualizar");
    aviso(cx, buscar.clone(), atualizada.frase());
    assert_eq!(
        *gravador.pedidas.lock().unwrap(),
        [pasta.clone(), pasta.clone(), pasta]
    );
    // o dialogo segue aberto e o NCM do produto nao muda
    assert!(existe(cx, &c, "buscar-ncm-busca"));
    assert_eq!(
        cx.update(|cx| c.nova.read(cx).dados.itens[0].ncm.clone()),
        "09012100"
    );
    assert!(c.transporte.chamadas().is_empty());
}

mod usuario_desastrado;
