// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A entrada do calculo do IBS/CBS recusa, com o nome do campo, o valor que veio em outra forma. Antes a marca em numero
//! ou texto virava `false`, o ambiente em texto virava producao e o grupo que nao era objeto sumia, tudo calado.

use rustnf::reforma::calculo::{ibscbs_do_item, EntradaItem};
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

/// Valor que faltava no grupo saia 0,00 na nota, como se informado. Zero de verdade se informa.
#[test]
fn o_valor_que_falta_no_grupo_e_recusado() {
    for (grupo, cheio, obrigatorios) in [
        (
            "aliquotas",
            json!({"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"}),
            vec!["ibs_uf", "ibs_mun", "cbs"],
        ),
        (
            "estorno",
            json!({"ibs": "1", "cbs": "0"}),
            vec!["ibs", "cbs"],
        ),
        (
            "transf_cred",
            json!({"compet_apur": "2027-01", "ibs": "1", "cbs": 0}),
            vec!["ibs", "cbs"],
        ),
        (
            "ajuste_compet",
            json!({"compet_apur": "2027-01", "ibs": "1", "cbs": "2"}),
            vec!["ibs", "cbs"],
        ),
        (
            "cred_pres_zfm",
            json!({"compet_apur": "2027-01", "tp": "1", "v": "3"}),
            vec!["tp", "v"],
        ),
    ] {
        EntradaItem::de_json(&com(grupo, cheio.clone())).unwrap();
        for k in obrigatorios {
            let mut falta = cheio.clone();
            falta.as_object_mut().unwrap().remove(k);
            assert_eq!(recusa(&com(grupo, falta)), k, "{grupo} sem {k}");
            for x in [Value::Null, json!(""), json!(" ")] {
                let mut vazio = cheio.clone();
                vazio[k] = x.clone();
                assert_eq!(recusa(&com(grupo, vazio)), k, "{grupo} {k} {x}");
            }
        }
    }
    for trib in ["ibs", "cbs"] {
        let v = com(
            "cred_pres",
            json!({"c_cred_pres": "01", trib: {"pct": "5"}}),
        );
        assert_eq!(recusa(&v), "p", "{trib}");
    }
    let e = EntradaItem::de_json(&com("estorno", json!({"ibs": "10.00"}))).unwrap_err();
    assert!(e.to_string().contains("estorno.cbs: obrigatorio"), "{e}");
}

#[test]
fn a_aliquota_publicada_em_forma_errada_e_recusada() {
    let ok = json!({"2027": {"cbs_referencia": "8.8", "cbs": null, "fonte": "",
                             "trocas": [{"inicio": "2027-04-01", "cbs": 11}]}});
    let e = EntradaItem::de_json(&com("publicadas", ok)).unwrap();
    assert_eq!(e.publicadas.unwrap()[&2027].trocas.len(), 1);
    for ruim in [
        json!({"2027": "8.8"}),
        json!({"2027": null}),
        json!({"20x7": {"cbs": "8.8"}}),
        json!({"02027": {"cbs": "8.8"}}),
        json!({"+2027": {"cbs": "8.8"}}),
        json!({"27": {"cbs": "8.8"}}),
        json!({"2027": {"cbs_ref": "8.8"}}),
        json!({"2027": {"cbs": true}}),
        json!({"2027": {"cbs": ""}}),
        json!({"2027": {"ibs_uf": " "}}),
        json!({"2027": {"trocas": [{"inicio": "2027-04-01", "cbs": ""}]}}),
        json!({"2027": {"cbs": {"p": 1}}}),
        json!({"2027": {"trocas": {"inicio": "2027-04-01"}}}),
        json!({"2027": {"trocas": ["2027-04-01"]}}),
        json!({"2027": {"trocas": [{"inicio": "2027-04-01", "cbs_ref": "11"}]}}),
        json!({"2027": {"trocas": [{"inicio": "2027-04-01", "trocas": []}]}}),
    ] {
        assert_eq!(
            recusa(&com("publicadas", ruim.clone())),
            "publicadas",
            "{ruim}"
        );
        // a previa da NFS-e le a mesma tabela
        let t: Result<rustnf::reforma::previa::EntradaTributos, _> =
            serde_json::from_value(json!({"publicadas": ruim}));
        let m = t.unwrap_err().to_string();
        assert!(m.contains("publicadas"), "{ruim}: {m}");
    }
}

fn tags(v: &Value) -> Vec<(String, String)> {
    let e = EntradaItem::de_json(v).unwrap();
    ibscbs_do_item(&e)
        .unwrap_or_else(|x| panic!("{x}: {v}"))
        .tags()
}

/// A regra (nome do campo) da recusa do calculo, com a leitura aceita.
fn recusa_no_calculo(v: &Value) -> String {
    let e = EntradaItem::de_json(v).unwrap();
    match ibscbs_do_item(&e) {
        Ok(i) => panic!("aceitou calado: {v} -> {:?}", i.tags()),
        Err(x) => x.regra,
    }
}

/// O valor de cada campo em branco, `null` ou sem a chave.
fn em_branco(cheio: &Value, caminho: &[&str]) -> Vec<Value> {
    let (campo, pais) = caminho.split_last().unwrap();
    [Some(json!("")), Some(json!(" ")), Some(Value::Null), None]
        .into_iter()
        .map(|x| {
            let mut v = cheio.clone();
            let mut alvo = &mut v;
            for p in pais {
                alvo = &mut alvo[*p];
            }
            let o = alvo.as_object_mut().unwrap();
            match x {
                Some(x) => o.insert((*campo).to_string(), x),
                None => o.remove(*campo),
            };
            v
        })
        .collect()
}

fn mono(classe: &str, data: &str, ibs: Value, cbs: Value) -> Value {
    json!({"cst": "620", "cclass_trib": classe, "vbc": "0", "data": data,
           "mono": {"ibs": ibs, "cbs": cbs}})
}

/// Valor que faltava no subgrupo da monofasia saia 0,00 na nota, como se informado.
#[test]
fn o_valor_que_falta_na_monofasia_e_recusado() {
    let padrao_2027 = mono(
        "620001",
        "2027-05-01",
        json!({"padrao": {"vbc": "1000", "p_uf": "0.05", "p_mun": "0.05"}}),
        json!({"padrao": {"q": "1000.5", "ad_rem": "0.0123"}}),
    );
    let padrao_2026 = mono(
        "620001",
        "2026-05-01",
        json!({"padrao": {"vbc": "1000", "p_uf": "0.1", "p_mun": "0"}}),
        json!({"padrao": {"vbc": "1000", "p": "0.9"}}),
    );
    let ret = mono(
        "620004",
        "2027-05-01",
        json!({"ret": {"v": "1"}, "pbio": {"q": "100", "v": "12.34"}}),
        json!({"ret": {"v": "1"}, "pbio": {"q": "100", "v": "12.34"}}),
    );
    for (cheio, trib, sub, campos) in [
        (&padrao_2027, "ibs", "padrao", vec!["vbc", "p_uf", "p_mun"]),
        (&padrao_2027, "cbs", "padrao", vec!["ad_rem"]),
        (&padrao_2026, "cbs", "padrao", vec!["vbc", "p"]),
        (&ret, "ibs", "ret", vec!["v"]),
        (&ret, "cbs", "pbio", vec!["q", "v"]),
    ] {
        tags(cheio);
        for campo in campos {
            for v in em_branco(cheio, &["mono", trib, sub, campo]) {
                assert_eq!(recusa_no_calculo(&v), campo, "{v}");
            }
        }
    }
    // a quantidade em branco ainda diz a modalidade ad rem: falta a quantidade
    let mut v = padrao_2027.clone();
    v["mono"]["cbs"]["padrao"]["q"] = json!("");
    assert_eq!(recusa_no_calculo(&v), "q");
    let e = EntradaItem::de_json(&v).unwrap();
    let m = ibscbs_do_item(&e).unwrap_err().to_string();
    assert!(m.contains("mono.cbs.padrao.q: obrigatorio"), "{m}");
}

/// Campo opcional em branco vale como ausente, e nao como zero.
#[test]
fn o_campo_opcional_em_branco_vale_como_ausente() {
    let ret = json!({"ret": {"v": "1"}, "pbio": {"q": "100", "v": "12.34"}});
    let biodiesel = mono("620004", "2027-05-01", ret.clone(), ret);
    let regular = json!({"cst": "550", "cclass_trib": "550001", "vbc": "1000", "data": "2026-05-01",
                         "trib_regular": {"cst": "000", "cclass_trib": "000001"}});
    let credito = json!({"cst": "000", "cclass_trib": "000003", "vbc": "500", "data": "2026-10-03",
                         "cred_pres": {"c_cred_pres": "4", "ibs": {"p": "1"}, "cbs": {"p": "2"}}});
    let reducao = json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2027-03-22",
                         "publicadas": {"2027": {"cbs_referencia": "8.8"}}, "red_bc": {"cbs": "200"}});
    for (cheio, caminho) in [
        (&biodiesel, vec!["mono", "cbs", "pbio", "ad_rem"]),
        (&regular, vec!["trib_regular", "ibs_uf"]),
        (&regular, vec!["trib_regular", "ibs_mun"]),
        (&regular, vec!["trib_regular", "cbs"]),
        (&credito, vec!["cred_pres", "vbc"]),
        (&reducao, vec!["red_bc", "ibs"]),
    ] {
        let quer = tags(cheio);
        for v in em_branco(cheio, &caminho) {
            assert_eq!(tags(&v), quer, "{v}");
        }
    }
    let t = tags(&biodiesel);
    assert!(
        t.iter()
            .any(|(k, x)| k.ends_with("vCBSDiferenca") && x == "12.34"),
        "{t:?}"
    );
    let t = tags(&credito);
    assert!(
        t.iter()
            .any(|(k, x)| k.ends_with("vBCCredPres") && x == "500.00"),
        "{t:?}"
    );
    let mut v = reducao.clone();
    v["red_bc"]["cbs"] = json!(" ");
    assert_eq!(recusa_no_calculo(&v), "UB16a-30/1310");
}

/// O Simples (`trib_sn`) e a compra governamental pedem percentual e valor: em branco e' recusado, nao zero.
#[test]
fn o_simples_e_a_compra_governamental_em_branco_sao_recusados() {
    let sn = json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2027-03-22",
                    "publicadas": {"2027": {"cbs_referencia": "8.8"}},
                    "trib_sn": {"ibs": {"p": "0.1", "v": "1"}, "cbs": {"p": "0.9", "v": "9"}}});
    tags(&sn);
    for (trib, regra) in [("ibs", "gTribSN/gIBSSN"), ("cbs", "gTribSN/gCBSSN")] {
        for campo in ["p", "v"] {
            for v in em_branco(&sn, &["trib_sn", trib, campo]) {
                assert_eq!(recusa_no_calculo(&v), regra, "{v}");
            }
        }
    }
    let gov = json!({"cst": "000", "cclass_trib": "000001", "vbc": "1000", "data": "2026-05-01",
                     "compra_gov": {"p_redutor": "0", "tp_ente": 1,
                        "trib": {"ibs_uf": {"p": "0.1", "v": "1"}, "ibs_mun": {"p": "0", "v": "0"},
                                 "cbs": {"p": "0.9", "v": "9"}}}});
    tags(&gov);
    for v in em_branco(&gov, &["compra_gov", "p_redutor"]) {
        assert_eq!(recusa_no_calculo(&v), "compra_gov", "{v}");
    }
    for esfera in ["ibs_uf", "ibs_mun", "cbs"] {
        for campo in ["p", "v"] {
            for v in em_branco(&gov, &["compra_gov", "trib", esfera, campo]) {
                assert_eq!(recusa_no_calculo(&v), "gTribCompraGov", "{v}");
            }
        }
    }
}
