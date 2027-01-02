// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use chrono::NaiveDate;
use rustnf_app::config::Config;

use super::*;
use crate::modelo::nfe_fiscal::Pagamento;
use crate::modelo::nfe_nova::testes::{meio_dia, montar_em};
use crate::modelo::nfe_nova::ContextoNfe;
use crate::modelo::nfe_produtos::Produto;
use crate::testes_comuns::PastaTemporaria;

fn config(crt: u8) -> Config {
    let texto = format!(
        "[emitente]\ncnpj = \"11222333000181\"\nnome = \"LOJA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [nfe]\nuf = \"SP\"\nie = \"000180374400\"\ncrt = {crt}\nregime_pis_cofins = \"nao_cumulativo\"\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n"
    );
    Config::de_texto(&texto).unwrap()
}

fn contexto(c: &Config) -> ContextoNfe {
    ContextoNfe::de_config(c, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), 1)
}

fn produto(codigo: &str, descricao: &str, valor: &str) -> Produto {
    Produto {
        codigo: codigo.into(),
        descricao: descricao.into(),
        valor: valor.into(),
        ncm: "09012100".into(),
        ..Produto::default()
    }
}

fn cupom_de_cafe() -> Cupom {
    let mut c = Cupom::default();
    c.adicionar(
        item_do_produto(&produto("C1", "Cafe torrado 500g", "15,90")),
        2000,
    );
    c
}

/// O pedido passa na montagem estrita da aplicacao, no contexto da NFC-e e no dia dele.
fn conferir(c: &Cupom, config: &Config) -> rustnf_app::nfe::Montado {
    let pasta = PastaTemporaria::nova("caixa-modelo");
    let nfce = config.como_nfce();
    let notas = rustnf_app::nfce::abrir_pasta(pasta.caminho()).unwrap();
    let ctx = contexto(config);
    let mut pedido = c.pedido(&ctx).unwrap();
    pedido["modelo"] = serde_json::json!(65);
    montar_em(&nfce, &notas, pedido, meio_dia(ctx.hoje)).unwrap()
}

#[test]
fn dinheiro_com_troco_o_pedido_passa_na_aplicacao() {
    let cfg = config(1);
    let mut c = cupom_de_cafe();
    assert_eq!(c.totais().total, 3180);
    assert!(c.pagar(Pagamento::Dinheiro, 5000));
    assert_eq!((c.falta(), c.troco()), (0, 1820));
    let m = conferir(&c, &cfg);
    assert_eq!(m.totais["vNF"], "31.80");
    assert!(m.xml.contains("<vTroco>18.20</vTroco>"), "{}", m.xml);
    assert!(m.xml.contains("<mod>65</mod>"));
    assert!(
        m.xml.contains("<tPag>01</tPag><vPag>50.00</vPag>"),
        "{}",
        m.xml
    );
}

#[test]
fn pix_cartao_e_duas_formas_passam_e_cartao_e_pix_levam_o_grupo_card() {
    let cfg = config(1);
    let mut c = cupom_de_cafe();
    assert!(c.pagar(Pagamento::Pix, 0));
    assert_eq!(c.troco(), 0);
    let pix = conferir(&c, &cfg).xml;
    let det = pix
        .split("<detPag>")
        .find(|d| d.contains("<tPag>17</tPag>"))
        .unwrap_or_else(|| panic!("{pix}"));
    assert!(
        det.contains("<card><tpIntegra>2</tpIntegra></card>"),
        "{pix}"
    );
    let mut c = cupom_de_cafe();
    assert!(c.pagar(Pagamento::CartaoCredito, 2000));
    assert_eq!(c.falta(), 1180);
    assert!(c.pagar(Pagamento::Dinheiro, 0));
    assert_eq!(c.pagamentos.len(), 2);
    let m = conferir(&c, &cfg);
    assert!(
        m.xml.contains("<card><tpIntegra>2</tpIntegra></card>"),
        "{}",
        m.xml
    );
    assert!(!m.xml.contains("<vTroco>"), "{}", m.xml);
}

#[test]
fn desconto_e_rateado_e_cpf_entra_so_quando_confere() {
    let cfg = config(1);
    let mut c = Cupom::default();
    c.adicionar(
        item_do_produto(&produto("C1", "Cafe torrado 500g", "15,90")),
        1000,
    );
    c.adicionar(
        item_do_produto(&produto("F1", "Filtro de papel", "8,99")),
        1000,
    );
    c.desconto = "5,00".into();
    let t = c.totais();
    assert_eq!((t.produtos, t.desconto, t.total), (2489, 500, 1989));
    let soma: i64 = c
        .itens_com_rateio()
        .iter()
        .map(|i| i.desconto_centavos().unwrap())
        .sum();
    assert_eq!(soma, 500, "o rateio fecha o desconto sem sobrar centavo");
    c.cpf = "52998224725".into();
    assert!(c.cpf_confere());
    assert!(c.pagar(Pagamento::Dinheiro, 0));
    let m = conferir(&c, &cfg);
    assert_eq!(m.totais["vNF"], "19.89");
    assert!(m.xml.contains("<CPF>52998224725</CPF>"));
    assert!(m.xml.contains("<indIEDest>9</indIEDest>"));
    c.cpf = "52998224726".into();
    assert!(!c.cpf_confere());
    assert!(c
        .pendencias(&contexto(&cfg))
        .iter()
        .any(|p| p.mensagem.contains("CPF")));
    // sem CPF o cupom sai sem destinatario
    c.cpf.clear();
    assert!(!conferir(&c, &cfg).xml.contains("<dest>"));
}

#[test]
fn regime_normal_pede_a_aliquota_e_passa_com_ela() {
    let cfg = config(3);
    let mut c = Cupom::default();
    c.adicionar(
        item_do_produto(&produto("C1", "Cafe torrado 500g", "10,00")),
        1000,
    );
    assert!(c.pagar(Pagamento::Pix, 0));
    let p = c.pendencias(&contexto(&cfg));
    assert!(p.iter().any(|p| p.mensagem.contains("alíquota")), "{p:?}");
    c.itens[0].aliquota_icms = "18".into();
    assert!(c.pendencias(&contexto(&cfg)).is_empty());
    let m = conferir(&c, &cfg);
    assert_eq!(m.totais["vICMS"], "1.80", "{:?}", m.totais);
}

#[test]
fn cfop_de_outro_estado_fixado_no_cadastro_nao_vale_no_caixa() {
    let cfg = config(1);
    let mut c = cupom_de_cafe();
    c.itens[0].cfop = Some("6108".into());
    assert!(c.pagar(Pagamento::Pix, 0));
    let m = conferir(&c, &cfg);
    assert!(m.xml.contains("<CFOP>5102</CFOP>"), "{}", m.xml);
}

#[test]
fn as_pendencias_dizem_o_que_fazer() {
    let cfg = config(1);
    let ctx = contexto(&cfg);
    let c = Cupom::default();
    assert!(c.pendencias(&ctx)[0].mensagem.contains("vazio"));
    let mut c = cupom_de_cafe();
    assert!(c.pendencias(&ctx)[0].mensagem.contains("pagamento"));
    c.pagar(Pagamento::Dinheiro, 1000);
    let p = c.pendencias(&ctx);
    assert!(p[0].mensagem.contains("Faltam R$ 21,80"), "{p:?}");
    // cartao acima do total nao tem troco
    let mut c = cupom_de_cafe();
    c.pagar(Pagamento::CartaoDebito, 4000);
    assert_eq!(c.troco(), 0);
    assert!(c.pendencias(&ctx)[0].mensagem.contains("passa do total"));
    // produto sem NCM
    let mut c = Cupom::default();
    c.adicionar(
        item_do_produto(&Produto {
            ncm: String::new(),
            ..produto("X", "Sem ncm", "1,00")
        }),
        1000,
    );
    c.pagar(Pagamento::Pix, 0);
    assert!(c
        .pendencias(&ctx)
        .iter()
        .any(|p| p.mensagem.contains("NCM")));
}

#[test]
fn quantidade_soma_na_mesma_linha_muda_e_tira() {
    let mut c = Cupom::default();
    let p = item_do_produto(&produto("C1", "Cafe", "15,90"));
    c.adicionar(p.clone(), 1000);
    c.adicionar(p, 500);
    assert_eq!(c.itens.len(), 1);
    assert_eq!(quantidade_em_texto(&c.itens[0]), "1,5");
    c.mudar_quantidade(0, -1000);
    assert_eq!(quantidade_em_texto(&c.itens[0]), "0,5");
    c.mudar_quantidade(0, -1000);
    assert_eq!(
        quantidade_em_texto(&c.itens[0]),
        "0,5",
        "nunca zera a linha"
    );
    c.mudar_quantidade(0, 2000);
    assert_eq!(quantidade_em_texto(&c.itens[0]), "2,5");
    c.tirar(0);
    assert!(c.vazio());
    assert_eq!(quantidade_digitada(""), Some(1000));
    assert_eq!(quantidade_digitada("0,5"), Some(500));
    assert_eq!(quantidade_digitada("0"), None);
    assert_eq!(quantidade_digitada("abc"), None);
}

#[test]
fn nao_se_lanca_pagamento_em_cupom_sem_total() {
    let mut c = Cupom::default();
    assert!(!c.pagar(Pagamento::Dinheiro, 5000));
    assert_eq!((c.pago(), c.troco()), (0, 0));
}

/// Revisao cega 16/12: duas vendas criadas em seguida (mesmo tique do relogio) tinham a mesma identidade e a segunda era
/// recusada como repeticao da primeira.
#[test]
fn duas_vendas_seguidas_tem_identidades_diferentes() {
    let (mut a, mut b) = (Cupom::default(), Cupom::default());
    let (va, vb) = (a.venda().to_string(), b.venda().to_string());
    assert_ne!(va, vb);
    assert_eq!(a.venda(), va, "a identidade nao muda depois de criada");
}

/// A cerveja no Caixa: quem revende so' informa que o imposto ja' foi pago; quem fabrica emite pela Nova NF-e quando ele
/// passa a ser cobrado, porque o cupom nao o soma.
#[test]
fn o_imposto_seletivo_no_caixa() {
    let cfg = config(1);
    let com = |classe: &str, teor: &str| {
        let mut p = produto("B1", "Cerveja 600ml", "10,00");
        p.ncm = "22030000".into();
        p.seletivo.classe = classe.into();
        p.seletivo.teor = teor.into();
        let mut c = Cupom::default();
        c.adicionar(item_do_produto(&p), 1000);
        assert!(c.pagar(Pagamento::Dinheiro, 0));
        c
    };
    let no_dia = |a: i32, m: u32, d: u32| {
        ContextoNfe::de_config(&cfg, NaiveDate::from_ymd_opt(a, m, d).unwrap(), 1)
    };
    let cobrado = no_dia(2027, 3, 20);
    let grupo = |c: &Cupom, x: &ContextoNfe| c.pedido(x).unwrap()["itens"][0]["seletivo"].clone();
    let g = grupo(&com("410003", "4,8"), &cobrado);
    assert_eq!(
        g,
        serde_json::json!({"cst": "410", "cclass_trib_is": "410003"})
    );
    // sem resposta, e antes da vigencia, nada vai: a NFC-e nao exige o grupo
    assert!(grupo(&com("", ""), &cobrado).is_null());
    assert!(grupo(&com("000001", "4,8"), &no_dia(2026, 12, 25)).is_null());
    // a situacao que so' existe na NF-e nao vai no cupom
    assert!(grupo(&com("410001", ""), &cobrado).is_null());
    // antes da cobranca o imposto vai na nota e nao muda o total
    assert_eq!(
        grupo(&com("000001", "4,8"), &no_dia(2027, 2, 10))["base"],
        "10.00"
    );
    let falta = |c: &Cupom| {
        let p = c.pendencias(&cobrado);
        assert_eq!(p.len(), 1, "{p:?}");
        format!("{p:?}")
    };
    assert!(falta(&com("000001", "4,8")).contains("ainda não o cobra"));
    assert!(falta(&com("000001", "")).contains("não fecha no Caixa"));
    // a correcao do cupom vendido antes da cobranca vale pelo dia da venda
    let mut antigo = com("000001", "4,8");
    antigo.corrige = Some(Correcao {
        emissao: "2027-02-28".into(),
        ..Correcao::default()
    });
    assert!(antigo.pendencias(&cobrado).is_empty());
    assert_eq!(grupo(&antigo, &cobrado)["base"], "10.00");
    // o rascunho gravado sem o dia da venda: vale o mes que a chave da nota diz
    for (mes, livre) in [("2702", true), ("2703", false)] {
        antigo.corrige = Some(Correcao {
            chave: format!("35{mes}{}", "1".repeat(38)),
            ..Correcao::default()
        });
        assert_eq!(antigo.pendencias(&cobrado).is_empty(), livre, "{mes}");
    }
    // o consumo do fabricante paga o imposto e so' existe na NF-e
    assert!(falta(&com("000005", "4,8")).contains("não vale no cupom"));
    // quem fabrica e nao respondeu venderia sem o imposto; quem revende nao deve nada
    let mut c = com("", "");
    assert!(c.pendencias(&cobrado).is_empty());
    c.itens[0].origem = crate::modelo::nfe_fiscal::Origem::Fabricou;
    assert!(falta(&c).contains("Falta dizer a situação"));
    assert!(c.pendencias(&no_dia(2027, 2, 10)).is_empty());
}
