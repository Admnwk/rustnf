// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O Imposto Seletivo da janela, com a nota montada pela aplicacao no dia de cada caso (as contas esperadas sao feitas a'
//! mao: cerveja 4,2%; cigarro 66,7% mais R$ 3,50 por vintena).

use chrono::{DateTime, Utc};
use rustnf::nfe::montagem;
use rustnf_app::nfe::preparar;
use rustnf_app::notas::nfe::NotasNfe;
use serde_json::Value;

use super::*;
use crate::modelo::nfe_fiscal::{Pagamento, RegimePisCofins};
use crate::modelo::nfe_modelo::ModeloNfe;
use crate::modelo::nfe_nova::testes::{config_de, contexto, dados_basicos, item};
use crate::modelo::nfe_nova::DadosNfe;
use crate::modelo::nfe_pedido::pedido;
use crate::modelo::nfe_pendencias::pendencias;
use crate::modelo::nfe_produtos::Produto;
use crate::testes_comuns::PastaTemporaria;

const ANTES: &str = "2027-01-20";
const SEM_COBRANCA: &str = "2027-02-10";
const COBRADO: &str = "2027-03-20";

fn dia(t: &str) -> NaiveDate {
    NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
}

fn regime(crt: u8) -> &'static str {
    if crt == 3 {
        "nao_cumulativo"
    } else {
        ""
    }
}

fn no_dia(crt: u8, d: &str) -> ContextoNfe {
    ContextoNfe {
        hoje: dia(d),
        ..contexto(crt, RegimePisCofins::da_config(regime(crt)))
    }
}

/// Dez cervejas de R$ 10,00.
fn cerveja(classe: &str) -> ItemNfe {
    ItemNfe {
        ncm: "22030000".into(),
        seletivo: SeletivoDoItem {
            classe: classe.into(),
            teor: "4,8".into(),
            ..SeletivoDoItem::default()
        },
        ..item("Cerveja artesanal 600ml", "10", "10,00")
    }
}

fn venda(i: ItemNfe) -> DadosNfe {
    DadosNfe {
        itens: vec![i],
        ..dados_basicos()
    }
}

/// O pedido da tela montado pela aplicacao no dia do contexto: o XML e os avisos.
fn montada(d: &DadosNfe, c: &ContextoNfe) -> Result<montagem::Montada, String> {
    montada_em(d, c, "homologacao")
}

fn montada_em(d: &DadosNfe, c: &ContextoNfe, ambiente: &str) -> Result<montagem::Montada, String> {
    let pasta = PastaTemporaria::nova("nfe-seletivo");
    let mut config = config_de(&pasta, c.crt, regime(c.crt));
    config.nfe.ambiente = ambiente.into();
    if c.sem_ie {
        config.nfe.ie.clear();
    }
    let p = pedido(d, c).map_err(|p| format!("pendencias: {p:?}"))?;
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let agora: DateTime<Utc> = format!("{}T15:00:00Z", texto(c.hoje)).parse().unwrap();
    let p = preparar(&config, Some(&notas), p, agora, true, false).map_err(|e| e.mensagem())?;
    montagem::montar(&p.nota).map_err(|e| e.to_string())
}

fn tag<'a>(xml: &'a str, nome: &str) -> Option<&'a str> {
    let i = xml.find(&format!("<{nome}>"))? + nome.len() + 2;
    Some(&xml[i..i + xml[i..].find("</")?])
}

fn mensagens(d: &DadosNfe, c: &ContextoNfe) -> Vec<String> {
    pendencias(d, c).into_iter().map(|p| p.mensagem).collect()
}

#[test]
fn so_o_produto_da_lista_e_so_da_vigencia_em_diante() {
    let i = cerveja(PRIMEIRA_VENDA);
    assert!(!sujeito(&i, dia(ANTES)));
    assert!(!sujeito(&i, dia("2027-02-01")));
    assert!(sujeito(&i, dia("2027-02-02")));
    assert!(!sujeito(&item("Cafe", "1", "1,00"), dia(COBRADO)));
    // antes da vigencia o grupo nao vai, mesmo com a resposta guardada no cadastro
    assert_eq!(grupo_json(&i, &no_dia(1, ANTES), Documento::Nfe), None);
    assert!(mensagens(&venda(i), &no_dia(1, ANTES)).is_empty());
    // o cadastro consulta a tabela desde ja'
    assert_eq!(dia_do_cadastro(dia("2026-12-25")), dia("2027-02-02"));
    assert_eq!(dia_do_cadastro(dia(COBRADO)), dia(COBRADO));
}

#[test]
fn quem_fabrica_cobra_o_imposto_por_fora_e_o_pagamento_o_soma() {
    let mut d = venda(cerveja(PRIMEIRA_VENDA));
    let c = no_dia(1, COBRADO);
    // 100,00 x 4,2% = 4,20
    let t = d.totais(&c);
    assert_eq!((t.produtos, t.seletivo, t.total), (10_000, 420, 10_420));
    let m = montada(&d, &c).unwrap();
    assert_eq!(tag(&m.xml, "vBCIS"), Some("100.00"), "{}", m.xml);
    assert_eq!(tag(&m.xml, "pAlcool"), Some("4.8"));
    assert_eq!(tag(&m.xml, "vIS"), Some("4.20"));
    assert_eq!(tag(&m.xml, "vNFTot"), Some("104.20"));
    assert_eq!(tag(&m.xml, "vPag"), Some("104.20"));
    assert!(conta(&d.itens[0], &c)
        .unwrap()
        .contains("R$ 4,20 sobre a base de R$ 100,00"));
    // o desconto sai da base, e as parcelas somam o imposto
    d.itens[0].desconto = "10,00".into();
    d.pagamento = Pagamento::APrazo;
    d.parcelas = "2".into();
    d.primeiro_vencimento = "20/04/2027".into();
    // 90,00 x 4,2% = 3,78
    let p: Vec<i64> = d.parcelas_da_nota(&c).iter().map(|(v, _)| *v).collect();
    assert_eq!(p, [4689, 4689]);
    let m = montada(&d, &c).unwrap();
    assert_eq!(tag(&m.xml, "vNFTot"), Some("93.78"), "{}", m.xml);
}

#[test]
fn antes_da_cobranca_o_imposto_vai_na_nota_e_nao_soma() {
    let d = venda(cerveja(PRIMEIRA_VENDA));
    let c = no_dia(1, SEM_COBRANCA);
    let t = d.totais(&c);
    assert_eq!((t.seletivo, t.total), (0, 10_000));
    let m = montada(&d, &c).unwrap();
    assert_eq!(tag(&m.xml, "vIS"), Some("4.20"), "{}", m.xml);
    assert_eq!(tag(&m.xml, "vPag"), Some("100.00"));
    assert!(conta(&d.itens[0], &c).unwrap().contains("não soma"));
    // o ICMS destacado sai da base: 100,00 - 18,00 = 82,00, e 4,2% dela = 3,44
    let mut d = d;
    d.itens[0].aliquota_icms = "18".into();
    let m = montada(&d, &no_dia(3, SEM_COBRANCA)).unwrap();
    assert_eq!(tag(&m.xml, "vBCIS"), Some("82.00"), "{}", m.xml);
    assert_eq!(tag(&m.xml, "vIS"), Some("3.44"));
}

#[test]
fn quem_revende_so_diz_que_o_imposto_ja_foi_pago() {
    for crt in [1, 3] {
        let mut d = venda(cerveja(JA_TRIBUTADO));
        if crt == 3 {
            d.itens[0].aliquota_icms = "18".into();
        }
        let c = no_dia(crt, COBRADO);
        assert_eq!(perguntas(&d.itens[0], c.hoje), Perguntas::default());
        let g = grupo_json(&d.itens[0], &c, Documento::Nfe).unwrap();
        // o teor que sobrou de outra resposta nao vai
        assert_eq!(g, json!({"cst": "410", "cclass_trib_is": "410003"}));
        // no regime normal a CBS e o IBS somam: 82,00 de base, 8,53 + 0,08
        let total = if crt == 3 { 10_861 } else { 10_000 };
        assert_eq!(d.totais(&c).total, total);
        assert_eq!(conta(&d.itens[0], &c), None);
        let m = montada(&d, &c).unwrap();
        assert_eq!(tag(&m.xml, "cClassTribIS"), Some("410003"), "{}", m.xml);
    }
}

#[test]
fn com_icms_destacado_e_imposto_cobrado_a_tela_nao_faz_a_conta() {
    let mut d = venda(cerveja(PRIMEIRA_VENDA));
    d.itens[0].aliquota_icms = "18".into();
    let p = mensagens(&d, &no_dia(3, COBRADO));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("ICMS e Imposto Seletivo"), "{p:?}");
}

#[test]
fn sem_inscricao_o_imposto_cobrado_entra_na_base_do_ibs_e_da_cbs() {
    let mut i = cerveja(PRIMEIRA_VENDA);
    // o CFOP que a empresa sem inscricao pode usar
    i.cfop = Some("5551".into());
    let d = venda(i);
    let base = |dia: &str| -> Value {
        let c = ContextoNfe {
            sem_ie: true,
            ..no_dia(3, dia)
        };
        pedido(&d, &c).unwrap()["itens"][0]["ibscbs"]["vbc"].clone()
    };
    assert_eq!(base(COBRADO), "104.20");
    // no periodo de testes o PIS (1,65) e a COFINS (7,60) saem da base
    assert_eq!(base(SEM_COBRANCA), "90.75");
}

/// A empresa sem inscricao estadual cobra a CBS e o IBS por fora desde o inicio da cobranca: o total da tela, o pagamento
/// e as parcelas sao o vNFTot da nota, com ou sem o Imposto Seletivo.
#[test]
fn sem_inscricao_o_pagamento_e_as_parcelas_somam_a_cbs_e_o_ibs() {
    let sem_ie = |d: &str| ContextoNfe {
        sem_ie: true,
        ..no_dia(3, d)
    };
    for i in [cerveja(PRIMEIRA_VENDA), item("Mesa usada", "3", "33,33")] {
        let mut d = venda(ItemNfe {
            cfop: Some("5551".into()),
            ..i
        });
        d.pagamento = Pagamento::APrazo;
        d.parcelas = "3".into();
        d.primeiro_vencimento = "20/04/2027".into();
        let c = sem_ie(COBRADO);
        let t = d.totais(&c);
        assert!(t.ibs_cbs > 0, "{t:?}");
        let m = montada(&d, &c).unwrap();
        let total = decimal(t.total);
        assert_eq!(tag(&m.xml, "vNFTot"), Some(total.as_str()), "{}", m.xml);
        assert_eq!(tag(&m.xml, "vPag"), Some(total.as_str()));
        let parcelas: i64 = d.parcelas_da_nota(&c).iter().map(|(v, _)| v).sum();
        assert_eq!(parcelas, t.total);
        // antes da cobranca nada soma
        let t = d.totais(&sem_ie(SEM_COBRANCA));
        assert_eq!((t.ibs_cbs, t.total), (0, t.produtos));
    }
}

#[test]
fn sem_resposta_a_janela_avisa_e_a_recusa_diz_onde_responder() {
    let d = venda(cerveja(""));
    // cobrado desde 01/03/2027 e ainda nao exigido
    let c = no_dia(1, "2027-03-05");
    assert!(mensagens(&d, &c).is_empty());
    // em producao a exigencia comeca em 15/03/2027; em homologacao, em 25/01
    let m = montada_em(&d, &c, "producao").unwrap();
    assert!(!m.xml.contains("<IS>"), "{}", m.xml);
    assert!(m
        .avisos
        .iter()
        .any(|a| a.mensagem.contains("Imposto Seletivo")));
    for (dia, ambiente) in [(COBRADO, "producao"), (SEM_COBRANCA, "homologacao")] {
        let e = montada_em(&d, &no_dia(1, dia), ambiente).unwrap_err();
        assert!(e.contains("1013"), "{e}");
    }
}

#[test]
fn a_situacao_pede_o_que_falta_e_so_isso() {
    let c = no_dia(1, COBRADO);
    let com = |f: &dyn Fn(&mut ItemNfe)| {
        let mut i = cerveja(PRIMEIRA_VENDA);
        f(&mut i);
        mensagens(&venda(i), &c)
    };
    assert!(com(&|_| {}).is_empty());
    let p = com(&|i| i.seletivo.teor.clear());
    assert!(p.len() == 1 && p[0].contains("teor alcoólico"), "{p:?}");
    let p = com(&|i| i.seletivo.teor = "5,25".into());
    assert!(p.len() == 1 && p[0].contains("casas demais"), "{p:?}");
    assert!(com(&|i| i.seletivo.teor = "5,20".into()).is_empty());
    let p = com(&|i| i.seletivo.classe = "200013".into());
    assert!(p.len() == 1 && p[0].contains("litros"), "{p:?}");
    let p = com(&|i| i.seletivo.classe = "550001".into());
    assert!(p.len() == 1 && p[0].contains("sem a suspensão"), "{p:?}");
    let p = com(&|i| i.seletivo.base = "1,234".into());
    assert!(p.len() == 1 && p[0].contains("não serve"), "{p:?}");
    let p = com(&|i| i.seletivo.classe = "000003".into());
    assert!(p.len() == 1 && p[0].contains("Falta a base"), "{p:?}");
    let p = com(&|i| i.extipi = "09".into());
    assert!(p.len() == 1 && p[0].contains("tabela do Imposto"), "{p:?}");
    // o chope tem linha propria, e o destaque vale escrito dos dois jeitos
    assert!(com(&|i| i.extipi = "1".into()).is_empty());
    // a situacao de veiculo nao serve para cerveja: a biblioteca recusa e a tela diz
    let p = com(&|i| i.seletivo.classe = "200001".into());
    assert!(p.len() == 1 && p[0].contains("não fecha"), "{p:?}");
    // sem o preco, so' a pendencia do preco
    let p = com(&|i| i.valor.clear());
    assert!(!p.iter().any(|m| m.contains("Imposto Seletivo")), "{p:?}");
    // o veiculo nao tem aliquota na tabela
    let p = com(&|i| {
        i.ncm = "87032310".into();
        i.seletivo.teor.clear();
    });
    assert!(
        p.len() == 1 && p[0].contains("alíquota do Imposto"),
        "{p:?}"
    );
}

#[test]
fn a_suspensao_leva_a_situacao_que_valeria_sem_ela() {
    let mut i = cerveja("550001");
    i.seletivo.classe_regular = PRIMEIRA_VENDA.into();
    let c = no_dia(1, COBRADO);
    let regulares = situacoes_regulares(&i, c.hoje);
    assert!(regulares.iter().any(|(k, _)| k == PRIMEIRA_VENDA));
    assert!(!regulares.iter().any(|(k, _)| k.starts_with("550")));
    assert!(situacoes(&i, c.hoje).iter().any(|(k, _)| k == "550001"));
    let g = calculo(&i, &c, Documento::Nfe).unwrap().unwrap();
    assert_eq!((g.v_is, g.v_trib_reg), (0, Some(420)));
    let j = grupo_json(&i, &c, Documento::Nfe).unwrap();
    assert_eq!(
        (&j["cst_reg"], &j["cclass_trib_is_reg"]),
        (&json!("000"), &json!("000001"))
    );
    // nao e' cobrado: o total nao muda
    assert_eq!(venda(i).totais(&c).total, 10_000);
}

#[test]
fn o_cigarro_pede_a_base_e_as_vintenas() {
    let c = no_dia(1, COBRADO);
    let mut i = ItemNfe {
        ncm: "24022000".into(),
        ..cerveja(PRIMEIRA_VENDA)
    };
    let p = perguntas(&i, c.hoje);
    assert_eq!(p.quantidade.as_deref(), Some("20UN"));
    assert!(!p.teor && matches!(p.base, Some((_, false))), "{p:?}");
    assert_eq!(mensagens(&venda(i.clone()), &c).len(), 2);
    i.seletivo.base = "20,00".into();
    i.seletivo.quantidade = "2".into();
    assert!(mensagens(&venda(i.clone()), &c).is_empty());
    // 20,00 x 66,7% + 2 x 3,50 = 13,34 + 7,00
    assert_eq!(cobrado(&i, &c, Documento::Nfe), 2_034);
}

#[test]
fn clicar_de_novo_na_resposta_a_desfaz() {
    let mut i = cerveja("");
    let e = Escolha::Situacao(PRIMEIRA_VENDA.into());
    e.clone().aplicar(&mut i);
    assert!(e.marcada(&i));
    e.aplicar(&mut i);
    assert_eq!(i.seletivo.classe, "");
    Escolha::Excecao("01".into()).aplicar(&mut i);
    assert_eq!(i.extipi, "01");
    Escolha::Excecao(String::new()).aplicar(&mut i);
    assert_eq!(i.extipi, "");
    // o destaque do cadastro que a tabela nao distingue tem como sair
    i.ncm = "22041010".into();
    i.extipi = "07".into();
    let x = excecoes(&i, dia(COBRADO));
    assert!(x.iter().any(|(c, _)| c.is_empty()), "{x:?}");
    i.extipi.clear();
    assert!(excecoes(&i, dia(COBRADO)).is_empty());
}

#[test]
fn a_nota_anterior_e_a_correcao_trazem_a_resposta() {
    let c = no_dia(1, SEM_COBRANCA);
    let ler = |i: ItemNfe| {
        let m = montada(&venda(i), &c).unwrap();
        rustnf::nfe::ler(m.xml.as_bytes()).unwrap()
    };
    let i = ItemNfe {
        extipi: "01".into(),
        ..cerveja(PRIMEIRA_VENDA)
    };
    let volta = ModeloNfe::da_nfe(&ler(i.clone()), 1).dados.itens[0].clone();
    assert_eq!(volta.extipi, "01");
    assert_eq!(volta.seletivo, i.seletivo);
    // a correcao so' traz a base que a tela nao calcularia
    let registro = rustnf_app::notas::nfe::Registro {
        numero: "7".into(),
        emissao: format!("{SEM_COBRANCA}T12:00:00-03:00"),
        ..Default::default()
    };
    let corrigir = |i: ItemNfe| {
        ModeloNfe::da_recusada(&ler(i), &registro, 1)
            .unwrap()
            .dados
            .itens[0]
            .seletivo
            .base
            .clone()
    };
    assert_eq!(corrigir(i.clone()), "");
    // onde a regra nao e' o valor da venda, a base volta mesmo quando os dois numeros coincidem
    let mut declarada = i.clone();
    declarada.seletivo.classe = "000003".into();
    declarada.seletivo.base = "100,00".into();
    assert_eq!(corrigir(declarada), "100,00");
    let mut outra = i;
    outra.seletivo.base = "80,00".into();
    assert_eq!(corrigir(outra), "80,00");
}

/// A mascara roda a cada tecla: o ponto recem-digitado nao pode sumir, senao 1.5 vintena vira 15.
#[test]
fn o_ponto_digitado_na_quantidade_do_seletivo_nao_some() {
    use crate::modelo::nfe_campos::CampoItem;
    let teclado = |campo: CampoItem, teclas: &str| {
        let mut i = cerveja("200013");
        teclas.chars().fold(String::new(), |antes, t| {
            campo.definir(&mut i, &format!("{antes}{t}"))
        })
    };
    for campo in [CampoItem::SeletivoQuantidade, CampoItem::SeletivoLitros] {
        for (teclas, vale) in [("1.5", "1.5"), ("1,5", "1.5"), ("1.200,50", "1200.5")] {
            let v = crate::modelo::mascara::quantidade_com_milhar(&teclado(campo, teclas));
            assert_eq!(v.as_deref(), Some(vale), "{teclas}");
        }
    }
    // o que nao se le e' pendencia, e nao outro numero
    let c = no_dia(1, SEM_COBRANCA);
    for (litros, serve) in [
        ("1234.567", false),
        ("0.500", false),
        ("0", true),
        ("0,", true),
        ("1.200,50", true),
    ] {
        let mut i = cerveja("200013");
        i.seletivo.litros = litros.into();
        let p = format!("{:?}", mensagens(&venda(i), &c));
        assert_eq!(!p.contains("não se lê"), serve, "{litros}: {p}");
    }
}

#[test]
fn o_dia_do_seletivo_no_cadastro_e_o_de_brasilia() {
    let em = |t: &str| crate::modelo::nfe_produtos::dia_em_brasilia(t.parse().unwrap()).to_string();
    assert_eq!(em("2027-03-01T02:30:00Z"), "2027-02-28", "23h30 da vespera");
    assert_eq!(em("2027-03-01T03:00:00Z"), "2027-03-01");
}

#[test]
fn o_zero_informado_volta_como_zero() {
    let mut i = cerveja("200013");
    i.seletivo.litros = "0".into();
    let m = montada(&venda(i), &no_dia(1, SEM_COBRANCA)).unwrap();
    let n = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let volta = &ModeloNfe::da_nfe(&n, 1).dados.itens[0];
    assert_eq!(volta.seletivo.litros, "0,00", "{}", m.xml);
}

/// O ponto de milhar que a pessoa digita vale mil, e nao um: 120.000 litros tem reducao menor que 120, e mil vintenas
/// pagam mil vezes a aliquota por vintena.
#[test]
fn o_milhar_digitado_nos_litros_e_nas_vintenas_vale_mil() {
    use crate::modelo::nfe_campos::CampoItem;
    let c = no_dia(1, COBRADO);
    let conta = |mut i: ItemNfe, campo: CampoItem, texto: &str| {
        campo.definir(&mut i, texto);
        calculo(&i, &c, Documento::Nfe).unwrap()
    };
    let litros = |t: &str| conta(cerveja("200013"), CampoItem::SeletivoLitros, t);
    let certo = rustnf::reforma::seletivo::reducao_pequeno_produtor(Some("120000.00")).unwrap();
    let errado = rustnf::reforma::seletivo::reducao_pequeno_produtor(Some("120.00")).unwrap();
    assert_ne!(certo, errado);
    for t in ["120000", "120.000", "120.000,00", "120000,0"] {
        assert_eq!(litros(t).unwrap().p_red, Some(certo * 10_000), "{t}");
    }
    assert!(litros("1.000.000").is_err());
    let cigarro = ItemNfe {
        ncm: "24022000".into(),
        seletivo: SeletivoDoItem {
            classe: PRIMEIRA_VENDA.into(),
            base: "20,00".into(),
            ..SeletivoDoItem::default()
        },
        ..item("Cigarro", "1", "100,00")
    };
    for t in ["1000", "1.000", "1.000,0"] {
        // 20,00 x 66,7% + 1000 x 3,50 = 13,34 + 3.500,00
        let g = conta(cigarro.clone(), CampoItem::SeletivoQuantidade, t).unwrap();
        assert_eq!(g.v_is, 351_334, "{t}");
    }
}

/// O produto digitado de novo, com o codigo do cadastro e sem responder, nao apaga a resposta que o cadastro tem.
#[test]
fn a_nota_sem_resposta_nao_apaga_a_do_cadastro() {
    use crate::modelo::nfe_produtos::Cadastro;
    let mut cadastro = Cadastro::default();
    let mut com = cerveja(PRIMEIRA_VENDA);
    com.extipi = "01".into();
    cadastro.produtos.push(Produto::do_item(&com));
    let digitado = ItemNfe {
        valor: "11,00".into(),
        guardar: true,
        ..cerveja("")
    };
    let mut digitado = digitado;
    digitado.seletivo = SeletivoDoItem::default();
    let n = cadastro.novos_da_nota(std::slice::from_ref(&digitado));
    assert_eq!(n[0].valor, "11,00");
    assert_eq!(
        (n[0].seletivo.classe.as_str(), n[0].extipi.as_str()),
        (PRIMEIRA_VENDA, "01")
    );
    // escolhido do cadastro, a pessoa viu a resposta e a tirou
    digitado.do_cadastro = true;
    let n = cadastro.novos_da_nota(&[digitado]);
    assert_eq!(n[0].seletivo.classe, "");
}

#[test]
fn o_cadastro_guarda_a_resposta_sem_a_base_da_venda() {
    let mut i = cerveja(PRIMEIRA_VENDA);
    i.extipi = "01".into();
    i.seletivo.base = "80,00".into();
    i.seletivo.quantidade = "3".into();
    let p = Produto::do_item(&i);
    let c = p.para_cadastro("P1".into(), None, 1);
    let g = c.seletivo.clone().unwrap();
    assert_eq!(
        (g.cclass_trib_is.as_str(), g.p_alcool.as_str()),
        ("000001", "4,8")
    );
    assert_eq!(c.extipi, "01");
    let volta = Produto::do_cadastro(&c, 1).para_item();
    assert_eq!(volta.extipi, "01");
    assert_eq!(volta.seletivo, i.seletivo.do_cadastro());
    // trocada para "revendo", o teor que sobrou nao vai: a linha de comando o poria no pedido
    let mut revende = i.clone();
    revende.seletivo.classe = JA_TRIBUTADO.into();
    let r = Produto::do_item(&revende).para_cadastro("P1".into(), Some(&c), 1);
    let g = r.seletivo.unwrap();
    assert_eq!(
        (g.cclass_trib_is.as_str(), g.p_alcool.as_str()),
        ("410003", "")
    );
    // o cadastro recusa o teor com duas casas, e a tela diz sem nome de campo
    let e =
        crate::modelo::cadastro_erros::erro_geral("seletivo.p_alcool: no maximo 1 casa decimal");
    assert_eq!(e, "O teor alcoólico: no máximo 1 casa decimal");
    // trocado o NCM por um fora da lista, a excecao da TIPI (que era do outro) sai do cadastro e nao vai na nota
    let mut fora = i.clone();
    fora.ncm = "09012100".into();
    let f = Produto::do_item(&fora);
    let sem_nada = f.para_cadastro("P1".into(), Some(&c), 1);
    assert_eq!((sem_nada.extipi.as_str(), sem_nada.seletivo), ("", None));
    let m = montada(&venda(fora), &no_dia(1, COBRADO)).unwrap();
    assert!(!m.xml.contains("<EXTIPI>"), "{}", m.xml);
    // a que a linha de comando gravou num produto fora da lista fica
    let mut cafe = c.clone();
    (cafe.ncm, cafe.extipi) = ("09012100".into(), "02".into());
    assert_eq!(f.para_cadastro("P1".into(), Some(&cafe), 1).extipi, "02");
    // o zero a' direita nao vira segunda casa
    let mut zero = i.clone();
    zero.seletivo.teor = "5,20".into();
    let z = Produto::do_item(&zero).para_cadastro("P1".into(), None, 1);
    assert_eq!(z.seletivo.unwrap().p_alcool, "5,2");
    // os litros vao e voltam com o milhar
    let mut pequeno = i.clone();
    pequeno.seletivo.classe = "200013".into();
    pequeno.seletivo.litros = "120.000,00".into();
    let q = Produto::do_item(&pequeno).para_cadastro("P1".into(), None, 1);
    assert_eq!(q.seletivo.as_ref().unwrap().litros_alcool, "120000");
    assert_eq!(Produto::do_cadastro(&q, 1).seletivo.litros, "120.000");
    for zero in ["0", "0,00"] {
        pequeno.seletivo.litros = zero.into();
        let q = Produto::do_item(&pequeno).para_cadastro("P1".into(), None, 1);
        assert_eq!(Produto::do_cadastro(&q, 1).seletivo.litros, "0", "{zero}");
    }
    // tirada a resposta, o grupo sai do cadastro
    i.seletivo.classe.clear();
    let sem = Produto::do_item(&i).para_cadastro("P1".into(), Some(&c), 1);
    assert_eq!(sem.seletivo, None);
}
