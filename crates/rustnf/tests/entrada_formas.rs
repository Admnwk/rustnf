// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A entrada do calculo do IBS/CBS recusa, com o nome do campo, o valor que veio em outra forma. Antes a marca em numero
//! ou texto virava `false`, o ambiente em texto virava producao e o grupo que nao era objeto sumia, tudo calado.

use rustnf::reforma::calculo::EntradaItem;
use serde_json::{json, Value};

fn base() -> Value {
    json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2027-03-22",
           "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"}})
}

fn com(campo: &str, x: Value) -> Value {
    let mut v = base();
    v[campo] = x;
    v
}

/// A regra (nome do campo) da recusa.
fn recusa(v: &Value) -> String {
    match EntradaItem::de_json(v) {
        Ok(_) => panic!("aceitou calado: {v}"),
        Err(e) => e.regra,
    }
}

/// Le uma marca da entrada.
type Marca = fn(&EntradaItem) -> bool;

const MARCAS: [(&str, bool, Marca); 9] = [
    ("simples_nacional", false, |e| e.simples_nacional),
    ("deduz_cred_pres", false, |e| e.deduz_cred_pres),
    ("ind_doacao", false, |e| e.ind_doacao),
    ("cbs_zero_alc_zfm", false, |e| e.cbs_zero_alc_zfm),
    ("isuf_emit", false, |e| e.isuf_emit),
    ("bem_movel_usado", false, |e| e.bem_movel_usado),
    ("ind_transicao_408", false, |e| e.ind_transicao_408),
    ("crt2_sem_regime", false, |e| e.crt2_sem_regime),
    ("validar_vigencia", true, |e| e.validar_vigencia),
];

#[test]
fn a_marca_so_aceita_true_ou_false() {
    for (campo, padrao, le) in MARCAS {
        for x in [json!(1), json!(0), json!("true"), json!("false"), json!({})] {
            assert_eq!(recusa(&com(campo, x.clone())), campo, "{campo} {x}");
        }
        for b in [true, false] {
            let e = EntradaItem::de_json(&com(campo, json!(b))).unwrap();
            assert_eq!(le(&e), b, "{campo} {b}");
        }
        let ausente = EntradaItem::de_json(&base()).unwrap();
        assert_eq!(le(&ausente), padrao, "{campo} ausente");
        let nulo = EntradaItem::de_json(&com(campo, Value::Null)).unwrap();
        assert_eq!(le(&nulo), padrao, "{campo} null");
    }
}

#[test]
fn a_condicao_suspensiva_do_credito_so_aceita_true_ou_false() {
    for trib in ["ibs", "cbs"] {
        let v = |x: Value| {
            let mut c = json!({"c_cred_pres": "01", "vbc": "1000"});
            c[trib] = json!({"p": "1", "cond_sus": x});
            com("cred_pres", c)
        };
        for x in [json!(1), json!("true")] {
            assert_eq!(recusa(&v(x.clone())), "cond_sus", "{trib} {x}");
        }
        for (x, quer) in [
            (json!(true), true),
            (json!(false), false),
            (Value::Null, false),
        ] {
            let c = EntradaItem::de_json(&v(x.clone()))
                .unwrap()
                .cred_pres
                .unwrap();
            let t = if trib == "ibs" { c.ibs } else { c.cbs };
            assert_eq!(t.unwrap().cond_sus, quer, "{trib} {x}");
        }
    }
}

#[test]
fn o_ambiente_e_1_ou_2_em_numero_ou_texto() {
    for (x, homologacao) in [
        (json!(1), false),
        (json!(2), true),
        (json!("1"), false),
        (json!(" 2 "), true),
        (json!(""), false),
        (Value::Null, false),
    ] {
        let e = EntradaItem::de_json(&com("tp_amb", x.clone())).unwrap();
        assert_eq!(e.homologacao, homologacao, "{x}");
    }
    for x in [
        json!(0),
        json!(3),
        json!("homologacao"),
        json!(2.0),
        json!(true),
    ] {
        assert_eq!(recusa(&com("tp_amb", x.clone())), "tp_amb", "{x}");
    }
}

#[test]
fn o_ano_do_documento_referenciado_e_inteiro() {
    type Ano = fn(&EntradaItem) -> Option<i32>;
    let campos: [(&str, Ano); 2] = [
        ("ano_ref_cabecalho", |e| e.ano_ref_cabecalho),
        ("ano_ref_item", |e| e.ano_ref_item),
    ];
    for (campo, ano) in campos {
        for (x, quer) in [
            (json!(2026), Some(2026)),
            (json!("2026"), Some(2026)),
            (json!(""), None),
            (Value::Null, None),
        ] {
            let e = EntradaItem::de_json(&com(campo, x.clone())).unwrap();
            assert_eq!(ano(&e), quer, "{campo} {x}");
        }
        for x in [
            json!("dois mil"),
            json!(2026.0),
            json!(true),
            json!(99_999_999_999_i64),
        ] {
            assert_eq!(recusa(&com(campo, x.clone())), campo, "{campo} {x}");
        }
    }
}

#[test]
fn o_grupo_que_nao_e_objeto_e_recusado() {
    for campo in [
        "aliquotas",
        "publicadas",
        "trib_regular",
        "cred_pres",
        "estorno",
        "mono",
        "transf_cred",
        "ajuste_compet",
        "cred_pres_zfm",
    ] {
        for x in [json!("10"), json!(10), json!(true), json!([])] {
            assert_eq!(recusa(&com(campo, x.clone())), campo, "{campo} {x}");
        }
        EntradaItem::de_json(&com(campo, Value::Null)).unwrap();
    }
    for trib in ["ibs", "cbs"] {
        let v = com("cred_pres", json!({"c_cred_pres": "01", trib: "1"}));
        assert_eq!(recusa(&v), trib);
        assert_eq!(recusa(&com("mono", json!({trib: 1}))), trib);
        for sub in ["padrao", "reten", "ret", "pbio"] {
            let v = com("mono", json!({trib: {sub: "1"}}));
            assert_eq!(recusa(&v), sub);
        }
    }
}

#[test]
fn a_mensagem_diz_o_campo_e_o_que_veio() {
    let de = |campo: &str, x: Value| {
        EntradaItem::de_json(&com(campo, x))
            .unwrap_err()
            .to_string()
    };
    let m = de("ind_doacao", json!(1));
    assert!(
        m.contains("ind_doacao: esperado true ou false, veio 1"),
        "{m}"
    );
    let m = de("tp_amb", json!("homologacao"));
    assert!(m.contains("tp_amb: esperado 1 (producao) ou 2"), "{m}");
    let m = de("cred_pres", json!("12"));
    assert!(m.contains("cred_pres: esperado um objeto"), "{m}");
}
