// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `itens[].preco_etiqueta` e `troco: "auto"`: o cliente paga o preco que viu, a nota passa nas regras e o troco e' o do caixa.

mod nfce_comum;

use nfce_comum::*;
use rustnf::nfe::montagem::{conferir, montar, nota_de_json, nota_de_json_estrito, Montada};
use serde_json::{json, Value};

/// Um dia de cobranca do IBS e da CBS (o inicio e' 1o/3/2027).
const COBRANCA: &str = "2027-03-10T09:00:00-03:00";

/// O pedido da loja do regime normal, com um item pelo preco da etiqueta e ICMS de 18%.
fn venda(emissao: &str, preco: &str, quantidade: &str) -> Value {
    let a = arquivo();
    let mut p = pedido(&a, &json!({"emissao": emissao, "emit.crt": 3}));
    p["itens"] = json!([{
        "codigo": "1", "descricao": "Cafe torrado 500g", "ncm": "09012100", "cfop": "5102", "unidade": "UN",
        "quantidade": quantidade, "preco_etiqueta": preco,
        "icms": {"codigo": "00", "mod_bc": 3, "p_icms": "18.00"},
        "ibscbs": {"cst": "000", "cclass_trib": "000001", "data": &emissao[..10]},
    }]);
    p["troco"] = json!("auto");
    p
}

fn montada(p: &Value) -> Montada {
    let nota = nota_de_json_estrito(p).unwrap_or_else(|e| panic!("{e}: {p}"));
    let lista = conferir(&nota);
    assert!(lista.is_empty(), "{lista:?}: {p}");
    montar(&nota).unwrap_or_else(|e| panic!("{e}: {p}"))
}

fn recusa(p: &Value) -> String {
    nota_de_json(p).unwrap_err().to_string()
}

fn tag<'a>(xml: &'a str, nome: &str) -> Option<&'a str> {
    let (_, resto) = xml.split_once(&format!("<{nome}>"))?;
    resto.split_once(&format!("</{nome}>")).map(|(v, _)| v)
}

/// Centavos de um valor com duas casas.
fn centavos(v: &str) -> i64 {
    assert_eq!(v.split_once('.').map(|(_, c)| c.len()), Some(2), "{v}");
    v.replace('.', "").parse().unwrap()
}

fn reais(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

#[test]
fn o_cliente_paga_o_preco_da_etiqueta_e_o_troco_sai_certo() {
    // precos vizinhos (o arredondamento muda a cada centavo) e valores que denunciam erro de centavo
    let precos = (1_590..1_690).chain([99, 1_999, 28_990, 289_013]);
    let mut fecharam = 0;
    for preco in precos {
        for (quantidade, vezes) in [("1", 1), ("3", 3)] {
            let total = preco * vezes;
            let mut p = venda(COBRANCA, &reais(preco), quantidade);
            p["pagamentos"] = json!([{"t_pag": "01", "valor": reais(total + 5_000)}]);
            // o preco que nao fecha no centavo e' recusado, nunca aproximado
            let nota = match nota_de_json(&p) {
                Err(e) => {
                    assert!(e.to_string().contains("nao fecha no centavo"), "{e}");
                    continue;
                }
                Ok(n) => n,
            };
            assert_eq!(nota.troco.as_deref(), Some("50.00"), "{preco} x {vezes}");
            let m = montada(&p);
            assert_eq!(m.totais["vNFTot"], reais(total), "{preco} x {vezes}");
            // o vProd vai sem o imposto, e o que falta para o preco e' o IBS e a CBS
            let sem = centavos(&m.totais["vProd"]);
            assert!(sem < total, "{preco} x {vezes}: {sem}");
            assert_eq!(tag(&m.xml, "vTroco"), Some("50.00"));
            fecharam += 1;
        }
    }
    assert!(fecharam >= 190, "so' {fecharam} precos fecharam");
}

#[test]
fn o_desconto_da_etiqueta_tambem_leva_o_imposto() {
    let mut p = venda(COBRANCA, "15.90", "2");
    p["itens"][0]["desconto"] = json!("1.80");
    p["pagamentos"] = json!([{"t_pag": "17", "valor": "30.00"}]);
    let m = montada(&p);
    assert_eq!(m.totais["vNFTot"], "30.00");
    let desconto = centavos(&m.totais["vDesc"]);
    assert!((1..180).contains(&desconto), "{desconto}");
    // o ICMS e' o do valor sem o imposto, ja' com o desconto
    let base = centavos(&m.totais["vProd"]) - desconto;
    assert_eq!(centavos(&m.totais["vBC"]), base);
    assert_eq!(tag(&m.xml, "vTroco"), None);
}

#[test]
fn antes_da_cobranca_o_preco_e_o_proprio_valor_e_a_base_sai_sem_os_tributos() {
    let mut p = venda("2026-12-28T09:00:00-03:00", "100.00", "1");
    p["regime_pis_cofins"] = json!("cumulativo");
    p["itens"][0]["pis"] =
        json!({"cst": "01", "vbc": "100.00", "aliquota": "0.65", "valor": "0.65"});
    p["itens"][0]["cofins"] =
        json!({"cst": "01", "vbc": "100.00", "aliquota": "3.00", "valor": "3.00"});
    p["pagamentos"] = json!([{"t_pag": "01", "valor": "100.00"}]);
    let m = montada(&p);
    assert_eq!(m.totais["vProd"], "100.00");
    assert_eq!(m.totais["vNF"], "100.00");
    // 100,00 - 18,00 de ICMS - 0,65 de PIS - 3,00 de COFINS
    let grupo = m.xml.split_once("<IBSCBS>").unwrap().1;
    assert_eq!(tag(grupo, "vBC"), Some("78.35"));
}

#[test]
fn no_simples_sem_o_grupo_o_preco_da_etiqueta_e_o_valor_da_venda() {
    let a = arquivo();
    let mut p = pedido(&a, &json!({}));
    p["itens"][0]["valor_unitario"] = Value::Null;
    p["itens"][0]["preco_etiqueta"] = json!("15.90");
    let m = montada(&p);
    let mut igual = pedido(&a, &json!({}));
    igual["itens"][0]["valor_unitario"] = json!("15.90");
    assert_eq!(m.xml, montada(&igual).xml);
}

#[test]
fn o_que_a_conta_nao_faz_e_recusado_com_o_nome_do_campo() {
    for (campo, valor) in [
        ("valor_unitario", json!("15.90")),
        ("valor_produto", json!("15.90")),
        ("frete", json!("5.00")),
        ("ipi", json!({"cst": "50", "valor": "1.00"})),
        ("seletivo", json!({"cst": "000"})),
        ("icms_uf_dest", json!({"vbc": 1000})),
    ] {
        let mut p = venda(COBRANCA, "15.90", "1");
        p["itens"][0][campo] = valor;
        let e = recusa(&p);
        assert!(e.contains(campo) && e.contains("item 1"), "{campo}: {e}");
    }
    for (grupo, campo) in [("ibscbs", "vbc"), ("icms", "v_icms"), ("icms", "p_fcp")] {
        let mut p = venda(COBRANCA, "15.90", "1");
        p["itens"][0][grupo][campo] = json!("1.00");
        let e = recusa(&p);
        assert!(e.contains(&format!("{grupo}.{campo}")), "{e}");
    }
    let mut p = venda(COBRANCA, "15.90", "1");
    p["itens"][0]["icms"]["codigo"] = json!("10");
    assert!(recusa(&p).contains("ICMS 10"));
    p["itens"][0]["icms"] = json!({"codigo": "00"});
    assert!(recusa(&p).contains("p_icms"));
    for (campo, valor) in [
        ("preco_etiqueta", "-1"),
        ("quantidade", "0"),
        ("desconto", "20.00"),
    ] {
        let mut p = venda(COBRANCA, "15.90", "1");
        p["itens"][0][campo] = json!(valor);
        assert!(nota_de_json(&p).is_err(), "{campo}");
    }
}

#[test]
fn so_o_dinheiro_da_troco() {
    let mut p = venda(COBRANCA, "30.00", "1");
    // cartao de 25,00 e dinheiro de 20,00 para 30,00: 15,00 de troco saem do dinheiro
    p["pagamentos"] = json!([
        {"t_pag": "17", "valor": "25.00"}, {"t_pag": "01", "valor": "20.00"}
    ]);
    assert_eq!(nota_de_json(&p).unwrap().troco.as_deref(), Some("15.00"));
    montada(&p);
    // o PIX de 50,00 para 30,00 e' valor errado
    p["pagamentos"] = json!([{"t_pag": "17", "valor": "50.00"}]);
    let e = recusa(&p);
    assert!(e.contains("20.00") && e.contains("dinheiro"), "{e}");
    // o que falta pagar nao e' troco: a conferencia diz a rejeicao
    p["pagamentos"] = json!([{"t_pag": "01", "valor": "10.00"}]);
    let nota = nota_de_json(&p).unwrap();
    assert_eq!(nota.troco, None);
    assert!(conferir(&nota).iter().any(|l| l.starts_with("865-")));
    // a nota que nao monta recusa pelo motivo dela
    let mut p = venda(COBRANCA, "30.00", "1");
    p["itens"][0]["cfop"] = json!("1");
    p["pagamentos"] = json!([{"t_pag": "01", "valor": "50.00"}]);
    assert!(!conferir(&nota_de_json(&p).unwrap()).is_empty());
}

/// O que a nota nao mostra nao pode mudar o imposto dela.
#[test]
fn o_que_nao_vai_na_nota_nao_muda_a_conta_e_e_recusado() {
    let com = |emissao: &str, muda: &dyn Fn(&mut Value)| {
        let mut p = venda(emissao, "15.90", "1");
        muda(&mut p["itens"][0]);
        p
    };
    // reducao de base no ICMS 00, que nao tem pRedBC; no 20 ela vale e aparece
    let p = com(COBRANCA, &|i| i["icms"]["p_red_bc"] = json!("50"));
    assert!(recusa(&p).contains("p_red_bc"), "{}", recusa(&p));
    let p = com(
        COBRANCA,
        &|i| i["icms"] = json!({"codigo": "20", "mod_bc": 3, "p_icms": "18.00", "p_red_bc": "50"}),
    );
    assert_eq!(tag(&montada(&p).xml, "pRedBC"), Some("50.0000"));
    let p = com(
        COBRANCA,
        &|i| i["icms"] = json!({"codigo": "20", "mod_bc": 3, "p_icms": "18.00", "p_red_bc": "150"}),
    );
    assert!(recusa(&p).contains("0 a 100"), "{}", recusa(&p));
    // PIS e COFINS nao tributados com valor, no periodo em que eles saem da base
    for nome in ["pis", "cofins"] {
        let grupo = |v: &str| json!({"cst": "07", "valor": v});
        let p = com("2026-12-28T09:00:00-03:00", &|i| i[nome] = grupo("1.00"));
        assert!(recusa(&p).contains(&format!("{nome}.valor")), "{nome}");
        let p = com("2026-12-28T09:00:00-03:00", &|i| i[nome] = grupo("0.00"));
        assert!(nota_de_json(&p).is_ok(), "{nome}");
    }
}

#[test]
fn a_unidade_tributavel_diferente_e_as_casas_a_mais_sao_recusadas() {
    let com = |campo: &str, valor: &str| {
        let mut p = venda(COBRANCA, "10.00", "1");
        p["itens"][0][campo] = json!(valor);
        p
    };
    assert!(recusa(&com("quantidade_trib", "12")).contains("quantidade_trib"));
    assert!(nota_de_json(&com("quantidade_trib", "1.0")).is_ok());
    assert!(recusa(&com("desconto", "1.005")).contains("casas"));
    assert!(recusa(&com("desconto", "-1.00")).contains("negativo"));
    assert!(recusa(&com("preco_etiqueta", "10.12345678901")).contains("casas"));
}

#[test]
fn o_item_nao_sai_de_graca_nem_com_desconto_escondido() {
    for vazio in ["   ", "0", "0.00"] {
        let mut p = venda(COBRANCA, vazio, "1");
        p["pagamentos"] = json!([{"t_pag": "01", "valor": "20.00"}]);
        assert!(recusa(&p).contains("preco_etiqueta"), "{vazio:?}");
    }
    let com = |deduz: Value| {
        let mut p = venda(COBRANCA, "100.00", "1");
        p["itens"][0]["icms"] = json!({"codigo": "40", "v_icms_deson": "18.00", "mot_des_icms": 9, "ind_deduz_deson": deduz});
        p
    };
    assert!(recusa(&com(json!(1))).contains("ind_deduz_deson"));
    // a desoneracao que so' se informa nao muda o que o cliente paga
    let m = montar(&nota_de_json(&com(json!(0))).unwrap()).unwrap();
    assert_eq!(m.totais["vNFTot"], "100.00");
}
