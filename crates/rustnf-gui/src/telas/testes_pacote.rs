// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes da janela do "Pacote do mês para o contador" e da linha de totais acima da lista, no ambiente de teste do
//! GPUI, com o relógio fixo, o emissor de demonstração (nunca a Sefin), pasta temporária e um abridor de arquivos que
//! só anota o pedido. Nenhum toca o cofre real, a pasta do usuário, a rede nem abre programa externo.

use std::path::Path;

use gpui_kit::{Entity, TestAppContext};
use rustnf::chave_dfe::{self, Montar};
use rustnf_app::notas::nfe::{NotasNfe, Registro as RegistroNfe, Situacao as SituacaoNfe};
use rustnf_app::notas::{Notas, Registro};

use super::pacote::{Fase, PacoteDoMes, Previa};
use super::testes_nota::{cenario_no_dia, clicar, digitar, existe, Cenario, CNPJ};
use super::testes_notas::{autorizar, dps, esperar_a_lista, esperar_ate, ir_para, tela_notas};
use super::Tela;
use crate::modelo::certificado::Gravidade;
use crate::servicos::Destino;

/// O dia dos testes: 02/12/2026, 12h em Brasília.
const HOJE: &str = "2026-12-02T15:00:00Z";

/// Poe na pasta uma NFS-e emitida em `emissao` com a competência `competencia`.
fn semear_em(
    c: &Cenario,
    numero: u64,
    nome: &str,
    valor: &str,
    emissao: &str,
    competencia: &str,
) -> String {
    let mut d = dps(numero, "52998224725", nome, valor, CNPJ);
    d.emissao = Some(format!("{emissao}T10:00:00-03:00"));
    d.competencia = Some(competencia.into());
    let (chave, xml) = autorizar(c, &d);
    let nfse = rustnf::nfse::leitura::ler_nfse(&xml).unwrap();
    Notas::abrir(&c.notas)
        .unwrap()
        .guardar(&Registro::da_nfse(&nfse), &xml)
        .unwrap();
    chave
}

/// Poe na pasta uma NF-e autorizada emitida em `emissao` (`AAAA-MM-DD`).
fn semear_nfe(c: &Cenario, numero: u64, valor: &str, emissao: &str) -> String {
    let chave = chave_dfe::montar(&Montar {
        cuf: 35,
        aamm: "2611",
        emitente: CNPJ,
        modelo: 55,
        serie: 1,
        numero,
        tp_emis: 1,
        codigo: Some(12_345_670 + numero),
    })
    .unwrap();
    let pasta = NotasNfe::abrir(&c.notas).unwrap();
    let r = RegistroNfe {
        chave: chave.clone(),
        serie: "1".into(),
        numero: numero.to_string(),
        emissao: format!("{emissao}T10:00:00-03:00"),
        valor: valor.into(),
        ambiente: "homologacao".into(),
        ..RegistroNfe::default()
    };
    pasta.guardar_pendente(&r, "<NFe>assinada</NFe>").unwrap();
    pasta
        .concluir(
            &chave,
            SituacaoNfe::Autorizada,
            Some(&format!("<nfeProc>{chave}</nfeProc>")),
            "135260000000001",
            "100",
        )
        .unwrap();
    chave
}

fn pacote(cx: &mut TestAppContext, c: &Cenario) -> Entity<PacoteDoMes> {
    let notas = tela_notas(cx, c);
    cx.update(|cx| notas.read(cx).pacote.clone())
}

fn esperar_a_previa(cx: &mut TestAppContext, p: &Entity<PacoteDoMes>) {
    let p = p.clone();
    esperar_ate(cx, "a leitura do mes", move |cx| {
        cx.update(|cx| !matches!(p.read(cx).previa, Previa::Lendo))
    });
}

fn frases_da_previa(cx: &mut TestAppContext, p: &Entity<PacoteDoMes>) -> Vec<String> {
    cx.update(|cx| match &p.read(cx).previa {
        Previa::Pronta(sel) => crate::modelo::pacote::linhas_da_previa(sel),
        outra => panic!("previa: {outra:?}"),
    })
}

/// Os nomes dos arquivos ficam sem compressao no `.zip`: a conferencia do conteudo, byte a byte, e' a dos testes do
/// aplicativo; aqui basta ver que o arquivo existe, e' um `.zip` e tem cada nome.
fn zip_tem(caminho: &Path, nomes: &[String]) {
    let bytes = std::fs::read(caminho).unwrap();
    assert_eq!(&bytes[..2], b"PK");
    for n in nomes {
        assert!(
            bytes.windows(n.len()).any(|w| w == n.as_bytes()),
            "falta {n}"
        );
    }
}

#[gpui_kit::test]
fn o_dialogo_oferece_os_tres_meses_fechados_e_mostra_o_que_entra_antes_de_gravar(
    cx: &mut TestAppContext,
) {
    let c = cenario_no_dia(cx, HOJE, 1400.);
    // servico de novembro emitido em dezembro, servico de novembro cancelado, servico de outubro
    let a = semear_em(
        &c,
        1,
        "Maria de Teste",
        "100.00",
        "2026-12-02",
        "2026-11-30",
    );
    let b = semear_em(
        &c,
        2,
        "Oficina Exemplo",
        "40.50",
        "2026-11-10",
        "2026-11-10",
    );
    Notas::abrir(&c.notas)
        .unwrap()
        .marcar_cancelada(&b)
        .unwrap();
    semear_em(&c, 3, "Outro Cliente", "7.00", "2026-10-20", "2026-10-20");
    semear_nfe(&c, 1, "150.00", "2026-11-03");
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 3);
    let p = pacote(cx, &c);

    clicar(cx, &c, "pacote-do-mes");
    cx.update(|cx| {
        let p = p.read(cx);
        assert_eq!(p.meses, ["2026-11", "2026-10", "2026-09"]);
        assert_eq!(p.mes.as_deref(), Some("2026-11"));
    });
    for id in [
        "pacote-mes-0",
        "pacote-mes-1",
        "pacote-mes-2",
        "pacote-mes-3",
    ] {
        assert!(existe(cx, &c, id), "falta o botao {id}");
    }
    esperar_a_previa(cx, &p);
    // a contagem e os totais ANTES de gravar: 2 servicos (a competencia de novembro) e 1 NF-e; o ensaio esta em
    // homologacao (as notas entram, com o aviso) e a cancelada nao tem o evento guardado (vai so' na lista)
    assert_eq!(
        frases_da_previa(cx, &p),
        [
            "Em novembro de 2026: 2 notas de serviço e 1 NF-e.",
            "3 notas · R$ 250,00 autorizadas · 1 cancelada (R$ 40,50)",
            "3 notas de homologação (ambiente de testes, sem valor fiscal) estão no pacote: a configuração está em \
             teste. Não mande este pacote ao contador como movimento real.",
            "1 nota de serviço cancelada sem o evento do cancelamento na pasta: vai só na lista (nfse/notas.csv, \
             situação cancelada), sem o XML, para não contar como receita. Para buscar o evento na Sefin, use \
             \"Conferir situação na Sefin\" na tela Notas (ou `rustnf notas atualizar`) e gere o pacote de novo."
        ]
    );
    // ainda nao gravou nada: nem o pedido do "salvar como"
    assert!(!cx.did_prompt_for_new_path());

    // outubro: so' a nota 3
    clicar(cx, &c, "pacote-mes-1");
    esperar_a_previa(cx, &p);
    assert_eq!(
        frases_da_previa(cx, &p),
        [
            "Em outubro de 2026: 1 nota de serviço.",
            "1 nota · R$ 7,00 autorizada",
            "1 nota de homologação (ambiente de testes, sem valor fiscal) está no pacote: a configuração está em \
             teste. Não mande este pacote ao contador como movimento real."
        ]
    );

    // "outro mes": aparece o campo e o mes digitado vale
    clicar(cx, &c, "pacote-mes-3");
    assert!(existe(cx, &c, "pacote-outro-mes"));
    digitar(cx, &c, "pacote-outro-mes", "11/2026");
    esperar_a_previa(cx, &p);
    cx.update(|cx| assert_eq!(p.read(cx).mes.as_deref(), Some("2026-11")));
    digitar(cx, &c, "pacote-outro-mes", "13/2026");
    cx.update(|cx| {
        let p = p.read(cx);
        assert_eq!(p.mes, None);
        assert!(!p.pode_salvar());
    });

    // volta a novembro e grava: o "salvar como" pergunta, o zip sai, e o fim tem o resumo e "Abrir a pasta"
    clicar(cx, &c, "pacote-mes-0");
    esperar_a_previa(cx, &p);
    let destino = c._pasta.caminho().join("notas-2026-11.zip");
    clicar(cx, &c, "pacote-salvar");
    assert!(cx.did_prompt_for_new_path(), "pergunta onde salvar");
    let escolhido = destino.clone();
    cx.simulate_new_path_selection(move |_| Some(escolhido));
    {
        let p = p.clone();
        esperar_ate(cx, "a gravacao", move |cx| {
            cx.run_until_parked();
            cx.update(|cx| matches!(p.read(cx).fase, Fase::Fim(..)))
        });
    }
    let (gravidade, frase) = cx.update(|cx| match &p.read(cx).fase {
        Fase::Fim(g, f, _) => (*g, f.clone()),
        outra => panic!("{outra:?}"),
    });
    assert_eq!(gravidade, Gravidade::Ok, "{frase}");
    assert_eq!(
        frase,
        "Pacote notas-2026-11.zip gravado: 2 notas de serviço e 1 NF-e (5 arquivos). \
         3 notas · R$ 250,00 autorizadas · 1 cancelada (R$ 40,50). \
         Veja o LEIA-ME.txt dentro do pacote: o que ficou fora e por quê."
    );
    assert!(existe(cx, &c, "pacote-abrir-pasta"));
    let chave_nfe = NotasNfe::abrir(&c.notas).unwrap().listar().unwrap()[0]
        .chave
        .clone();
    zip_tem(
        &destino,
        &[
            format!("nfe/{chave_nfe}.xml"),
            "nfe/notas.csv".into(),
            format!("nfse/{a}.xml"),
            "nfse/notas.csv".into(),
            "LEIA-ME.txt".into(),
        ],
    );
    // a cancelada sem o evento guardado vai so' na lista
    let bytes = std::fs::read(&destino).unwrap();
    let nome_b = format!("nfse/{b}.xml");
    assert!(!bytes.windows(nome_b.len()).any(|w| w == nome_b.as_bytes()));
    clicar(cx, &c, "pacote-abrir-pasta");
    assert!(c
        .abridor
        .pedidos()
        .contains(&(Destino::Abrir, c._pasta.caminho().to_path_buf())));
    // a pasta de notas fica como estava
    assert_eq!(Notas::abrir(&c.notas).unwrap().listar().unwrap().len(), 3);
}

#[gpui_kit::test]
fn mes_sem_nota_nao_deixa_gravar_e_diz_por_que(cx: &mut TestAppContext) {
    let c = cenario_no_dia(cx, HOJE, 1400.);
    semear_em(
        &c,
        1,
        "Maria de Teste",
        "100.00",
        "2026-11-10",
        "2026-11-10",
    );
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 1);
    let p = pacote(cx, &c);
    clicar(cx, &c, "pacote-do-mes");
    // setembro (o terceiro botao) nao tem nota
    clicar(cx, &c, "pacote-mes-2");
    esperar_a_previa(cx, &p);
    assert_eq!(
        frases_da_previa(cx, &p),
        ["Não há nota em setembro de 2026: nenhum arquivo será criado."]
    );
    // a DPS que ficou sem resposta pode ter virado nota: dizer so' "não há nota" a esconderia
    Notas::abrir(&c.notas)
        .unwrap()
        .anotar_sem_resposta(&rustnf_app::notas::SemResposta {
            serie: "1".into(),
            numero: 90,
            ambiente: 2,
            enviada_em: 1_794_747_600, // 15/11/2026, 10h em Brasilia
            ..rustnf_app::notas::SemResposta::default()
        })
        .unwrap();
    for (botao, linhas) in [("pacote-mes-0", 4), ("pacote-mes-2", 2)] {
        clicar(cx, &c, botao);
        esperar_a_previa(cx, &p);
        let frases = frases_da_previa(cx, &p);
        assert_eq!(frases.len(), linhas, "{frases:?}");
        assert!(
            frases.iter().any(|f| f.contains("sem resposta da Sefin")),
            "{frases:?}"
        );
    }
    cx.update(|cx| assert!(!p.read(cx).pode_salvar()));
    clicar(cx, &c, "pacote-salvar");
    assert!(
        !cx.did_prompt_for_new_path(),
        "botao desligado: nao pergunta nada"
    );
}

#[gpui_kit::test]
fn sem_pasta_de_notas_o_botao_fica_desligado_e_explica(cx: &mut TestAppContext) {
    let c = cenario_no_dia(cx, HOJE, 1400.);
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 0);
    // a configuracao perde a pasta de notas
    let notas = tela_notas(cx, &c);
    cx.update(|cx| {
        notas.update(cx, |n, cx| {
            n.definir_config(rustnf_app::config::Config::default(), false, cx);
        });
    });
    cx.run_until_parked();
    // o botao existe e esta desligado: o clique nao abre nada. A explicacao e' um texto, que o suporte de teste da
    // janela nao acha; o texto e' o do erro de pasta que a tela ja usa.
    assert!(existe(cx, &c, "pacote-do-mes"));
    let p = pacote(cx, &c);
    clicar(cx, &c, "pacote-do-mes");
    cx.update(|cx| {
        let p = p.read(cx);
        assert!(p.meses.is_empty() && !p.tem_pasta(), "o dialogo nao abriu");
    });
    assert!(!existe(cx, &c, "pacote-salvar"));
    assert_eq!(
        crate::servicos::ErroTela::Pasta.texto(),
        "Não foi possível usar essa pasta para guardar as notas."
    );
}

#[gpui_kit::test]
fn a_linha_de_totais_segue_a_busca_e_o_filtro(cx: &mut TestAppContext) {
    let c = cenario_no_dia(cx, HOJE, 1400.);
    semear_em(
        &c,
        1,
        "Maria de Teste",
        "1000.10",
        "2026-11-10",
        "2026-11-10",
    );
    semear_em(
        &c,
        2,
        "Oficina Exemplo",
        "2000.20",
        "2026-11-11",
        "2026-11-11",
    );
    let c3 = semear_em(&c, 3, "Maria Outra", "120.00", "2026-11-12", "2026-11-12");
    Notas::abrir(&c.notas)
        .unwrap()
        .marcar_cancelada(&c3)
        .unwrap();
    ir_para(cx, &c, Tela::Notas);
    esperar_a_lista(cx, &c, 3);
    let notas = tela_notas(cx, &c);
    // as notas do cenario sao de teste: a tela diz isso antes dos totais delas
    let frase = |cx: &mut TestAppContext| {
        let f = cx.update(|cx| notas.read(cx).lista.frase_dos_totais());
        f.strip_prefix("De teste, sem valor fiscal: ")
            .expect(&f)
            .to_string()
    };
    assert!(existe(cx, &c, "pacote-do-mes"));
    assert_eq!(
        frase(cx),
        "3 notas · R$ 3.000,30 autorizadas · 1 cancelada (R$ 120,00)"
    );
    // a busca: as duas "Maria" (uma autorizada, uma cancelada)
    digitar(cx, &c, "busca-de-notas", "maria");
    assert_eq!(
        frase(cx),
        "2 notas · R$ 1.000,10 autorizada · 1 cancelada (R$ 120,00)"
    );
    // o filtro "Canceladas" (o terceiro): so' a cancelada
    clicar(cx, &c, "filtro-notas-2");
    assert_eq!(frase(cx), "1 nota · 1 cancelada (R$ 120,00)");
}
