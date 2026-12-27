// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `reforma::valor_final` (NT 2026.012 v1.00, secao 4): `casos/reforma_valor_final.json`, com contas a mao e casos sorteados.
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used)]

use rustnf::reforma::calculo::{ibscbs_do_item, AjusteTolerancia, EntradaItem};
use rustnf::reforma::seletivo::{is_do_item, EntradaIS, ItemIS};
use rustnf::reforma::valor_final::{
    totais_do_valor_final, valor_final_do_item, Ajuste, Caminho, EntradaValorFinal, Tributos,
    ValorFinal, Valores,
};
use rustnf::reforma::{ErroReforma, Resultado};
use serde_json::{json, Value};

const DATA: &str = "2027-04-05";

fn casos() -> Value {
    serde_json::from_str(include_str!("casos/reforma_valor_final.json")).unwrap()
}

fn f2(c: i64) -> String {
    format!(
        "{}{}.{:02}",
        if c < 0 { "-" } else { "" },
        c.abs() / 100,
        c.abs() % 100
    )
}

/// ICMS por dentro (% inteiro), meio para o par.
fn icms(soma: i64, pct: i64) -> i64 {
    let (q, r) = (soma * pct / 100, soma * pct % 100);
    q + i64::from(r > 50 || (r == 50 && q % 2 == 1))
}

/// Os tributos do item como quem emite os monta: a base do IBS/CBS e' o item sem o ICMS e com o Imposto Seletivo.
fn calcular(conta: &Value, data: &str, b: &Valores, aj: &Ajuste) -> Resultado<Tributos> {
    let doc = conta["documento"].as_str().unwrap_or("nfce");
    let dentro = (conta["icms"].as_str()).map(|p| icms(b.soma(), p.parse().unwrap()));
    let mut t = Tributos {
        por_dentro: dentro,
        ..Tributos::default()
    };
    if conta["is"].is_object() {
        let mut e = EntradaIS::de_json(&conta["is"])?;
        (e.data, e.documento) = (data.into(), doc.into());
        e.ajuste_tolerancia = aj.seletivo.clone();
        e.base = e.base.or_else(|| Some(f2(b.soma())));
        t.seletivo = Some(is_do_item(&e)?);
    }
    if conta["ibscbs"].is_object() {
        let v_is = t.seletivo.as_ref().map_or(0, |s| s.v_is);
        let mut j = conta["ibscbs"].clone();
        (j["data"], j["documento"]) = (json!(data), json!(doc));
        if j.get("vbc").is_none() {
            // em 2026 o Imposto Seletivo nao existe, e o PIS e a COFINS dos casos sao zero
            j["vbc"] = json!(f2(b.soma() - dentro.unwrap_or(0) + v_is));
        }
        let mut e = EntradaItem::de_json(&j)?;
        e.ajuste_tolerancia = aj.ibscbs;
        t.ibscbs = Some(ibscbs_do_item(&e)?);
    }
    Ok(t)
}

fn rodar(c: &Value) -> Result<ValorFinal, ErroReforma> {
    let t = |k: &str| c["entrada"][k].as_str().map(String::from);
    let e = EntradaValorFinal {
        data: t("data").unwrap(),
        q_com: t("q_com").unwrap(),
        v_un_com: t("v_un_com"),
        v_prod: t("v_prod"),
        v_desc: t("v_desc"),
        v_frete: t("v_frete"),
        v_seg: t("v_seg"),
        v_outro: t("v_outro"),
    };
    let caminho = match c["caminho"].as_str().unwrap() {
        "anunciado" => Caminho::Anunciado,
        "bruto" => Caminho::Bruto,
        outro => panic!("{outro}"),
    };
    valor_final_do_item(caminho, &e, &|b, aj| calcular(&c["conta"], &e.data, b, aj))
}

/// O ajuste no formato dos casos: so' as esferas com centavo.
fn ajuste(a: &Ajuste) -> Value {
    let AjusteTolerancia {
        ibs_uf,
        ibs_mun,
        cbs,
    } = a.ibscbs;
    let mut m = serde_json::Map::new();
    for (k, v) in [("ibs_uf", ibs_uf), ("ibs_mun", ibs_mun), ("cbs", cbs)] {
        if v != 0 {
            m.insert(k.into(), json!(f2(v)));
        }
    }
    let ibscbs = if m.is_empty() {
        Value::Null
    } else {
        Value::Object(m)
    };
    json!({"ibscbs": ibscbs, "seletivo": a.seletivo})
}

#[test]
fn os_casos_dao_as_mesmas_tags_o_mesmo_ajuste_e_a_mesma_recusa() {
    let c = casos();
    let mut feitos = vec![];
    for caso in c["casos"].as_array().unwrap() {
        match (rodar(caso), caso["erro"].as_str()) {
            (Ok(r), None) => {
                assert_eq!(json!(r.tags()), caso["tags"], "{caso}");
                assert_eq!(f2(r.v_item), caso["v_item"], "{caso}");
                assert_eq!(ajuste(&r.ajuste), caso["ajuste"], "{caso}");
                feitos.push(r);
            }
            (Err(x), Some(regra)) => assert_eq!(x.regra, regra, "{caso}: {}", x.mensagem),
            (r, _) => panic!("{r:?}, esperado {caso}"),
        }
    }
    assert_eq!(feitos.len(), 349);
    let totais = totais_do_valor_final(&feitos.iter().collect::<Vec<_>>());
    assert_eq!(totais.len(), c["totais"].as_object().unwrap().len());
    for (k, v) in totais {
        assert_eq!(f2(i64::try_from(v).unwrap()), c["totais"][&k], "{k}");
    }
}

/// O que a SEFAZ vai conferir em cada item, sem repetir a conta: quem paga ve o preco anunciado, o final nao e' menor que o
/// bruto, o liquido nao e' maior, e o unitario final vezes a quantidade da' o total com 0,01 de tolerancia.
#[test]
fn as_regras_de_consistencia_da_nt_valem_em_todos_os_casos() {
    for caso in casos()["casos"].as_array().unwrap() {
        let Ok(r) = rodar(caso) else { continue };
        let em = |v: &Valores| [v.v_prod, v.v_frete, v.v_seg, v.v_outro, v.v_desc];
        for (bruto, fim) in em(&r.brutos).into_iter().zip(em(&r.finais)) {
            assert!(fim >= bruto && bruto >= 0, "{caso}");
        }
        if let Some(li) = &r.liquidos {
            for (l, bruto) in em(li).into_iter().zip(em(&r.brutos)) {
                assert!((0..=bruto).contains(&l), "{caso}");
            }
        }
        assert_eq!(r.v_item, r.finais.soma(), "{caso}");
        let fora = r
            .tributos
            .ibscbs
            .as_ref()
            .map_or(0, |i| i.v_ibs + i.v_cbs + i.mono.vtot_ibs + i.mono.vtot_cbs)
            + r.tributos.seletivo.as_ref().map_or(0, |s| s.v_is);
        let cobrado = caso["entrada"]["data"] == DATA;
        assert_eq!(
            r.v_item,
            r.brutos.soma() + if cobrado { fora } else { 0 },
            "{caso}"
        );
        let q: f64 = caso["entrada"]["q_com"].as_str().unwrap().parse().unwrap();
        let total = r.v_un_com_final as f64 / 1e8 * q;
        assert!(
            q == 0.0 || (total - r.finais.v_prod as f64).abs() <= 1.51,
            "{caso}"
        );
    }
}

fn bruto(v_prod: &str, v_frete: &str) -> EntradaValorFinal {
    EntradaValorFinal {
        data: DATA.into(),
        q_com: "1".into(),
        v_prod: Some(v_prod.into()),
        v_frete: Some(v_frete.into()),
        ..EntradaValorFinal::default()
    }
}

/// 110 x 5% (5,50, que se reparte) + 4 x 2,50 (10,00, do produto). Nenhum produto da tabela tem os dois hoje.
#[test]
fn o_seletivo_por_quantidade_fica_no_produto() {
    for (regra, prod, frete) in [
        ("VALOR-OPERACAO", 11_500, 1_050),
        ("VR-VALOR-LIQUIDO", 11_550, 1_000),
    ] {
        let s = ItemIS {
            v_bc: 11_000,
            p_efetiva: 50_000,
            ad_rem: 25_000,
            q_trib: 40_000,
            v_is: 1_550,
            regra_base: vec![regra],
            ..ItemIS::default()
        };
        let f = |_: &Valores, _: &Ajuste| {
            Ok(Tributos {
                seletivo: Some(s.clone()),
                ..Tributos::default()
            })
        };
        let r = valor_final_do_item(Caminho::Bruto, &bruto("100", "10"), &f).unwrap();
        assert_eq!((r.finais.v_prod, r.finais.v_frete), (prod, frete));
    }
}

#[test]
fn a_conta_que_nao_tributa_a_despesa_e_recusada_quando_nao_cabe() {
    let so_produto = |b: &Valores, _: &Ajuste| {
        let s = ItemIS {
            v_is: (b.v_prod + 4) / 10,
            regra_base: vec!["VALOR-OPERACAO"],
            ..ItemIS::default()
        };
        Ok(Tributos {
            seletivo: Some(s),
            ..Tributos::default()
        })
    };
    let r = valor_final_do_item(Caminho::Bruto, &bruto("0.01", "0.30"), &so_produto).unwrap();
    assert_eq!((r.finais.v_prod, r.finais.v_frete), (1, 30));
    let e = valor_final_do_item(Caminho::Bruto, &bruto("0.01", "10000"), &so_produto).unwrap_err();
    assert_eq!(e.regra, "valor_final");
    let so_com_despesa = |b: &Valores, _: &Ajuste| {
        Ok(Tributos {
            por_dentro: Some(if b.v_frete > 0 { b.soma() } else { 0 }),
            ..Tributos::default()
        })
    };
    let e = EntradaValorFinal {
        v_seg: Some("0.10".into()),
        ..bruto("0.50", "0.01")
    };
    let r = valor_final_do_item(Caminho::Bruto, &e, &so_com_despesa).unwrap();
    assert_eq!(r.liquidos, Some(Valores::default()));
}

#[test]
fn a_recusa_da_conta_sobe_e_o_por_dentro_ruim_e_recusado() {
    let e = EntradaValorFinal {
        v_un_com: Some("3.03".into()),
        v_prod: None,
        ..bruto("", "1")
    };
    let recusa = |_: &Valores, _: &Ajuste| Err(ErroReforma::novo("NCM fora", "UB01-25/1011"));
    let sem = EntradaValorFinal {
        v_frete: None,
        ..e.clone()
    };
    for x in [e, sem] {
        let r = valor_final_do_item(Caminho::Anunciado, &x, &recusa).unwrap_err();
        assert_eq!(r.regra, "UB01-25/1011");
    }
    for (com, cheio) in [
        (Some(100), None),
        (Some(100), Some(-100)),
        (Some(-100), Some(100)),
        // mais tributo por dentro que o proprio valor (11,00): a despesa liquida sairia negativa
        (Some(1_000), Some(2_000)),
    ] {
        let f = |b: &Valores, _: &Ajuste| {
            Ok(Tributos {
                por_dentro: if b.v_frete > 0 { com } else { cheio },
                ..Tributos::default()
            })
        };
        let r = valor_final_do_item(Caminho::Bruto, &bruto("10", "1"), &f).unwrap_err();
        assert_eq!(r.regra, "por_dentro");
    }
}

/// O quilo da balanca vem com 3 casas: na quantidade, "1.500" e' um quilo e meio, como no resto da nota. No preco, e' ambiguo.
#[test]
fn quantidade_com_tres_casas_e_decimal() {
    let sem_tributo = |_: &Valores, _: &Ajuste| Ok(Tributos::default());
    let mut e = EntradaValorFinal {
        data: DATA.into(),
        q_com: "1.500".into(),
        v_un_com: Some("2.00".into()),
        ..EntradaValorFinal::default()
    };
    for caminho in [Caminho::Anunciado, Caminho::Bruto] {
        let r = valor_final_do_item(caminho, &e, &sem_tributo).unwrap();
        assert_eq!((r.brutos.v_prod, r.finais.v_prod), (300, 300));
    }
    e.v_un_com = Some("1.500".into());
    let r = valor_final_do_item(Caminho::Anunciado, &e, &sem_tributo).unwrap_err();
    assert_eq!(r.regra, "v_un_com");
}

/// O centavo do Imposto Seletivo (NT 2026.013, UB11-10): 100,00 de cerveja com 4,8% de alcool da' 4,20.
#[test]
fn o_seletivo_aceita_um_centavo_a_mais_ou_a_menos() {
    let base = json!({"cst": "000", "cclass_trib_is": "000001", "ncm": "22030000", "p_alcool": "4.8", "data": DATA,
                      "documento": "nfe"});
    let rodar = |troca: Value| {
        let mut e = base.clone();
        for (k, v) in troca.as_object().unwrap() {
            e[k] = v.clone();
        }
        is_do_item(&EntradaIS::de_json(&e).unwrap())
    };
    for (aj, v) in [
        (json!(null), 420),
        (json!(""), 420),
        (json!("0"), 420),
        (json!("0.01"), 421),
        (json!("-0.01"), 419),
        (json!(0.01), 421),
    ] {
        let it = rodar(json!({"base": "100", "ajuste_tolerancia": aj})).unwrap();
        assert_eq!(it.v_is, v);
        assert!(it.tags().contains(&("IS/gIS/vIS".to_string(), f2(v))));
    }
    for ruim in [
        json!({"base": "100", "ajuste_tolerancia": "0.02"}),
        json!({"base": "0", "ajuste_tolerancia": "-0.01"}),
        json!({"base": "100", "ajuste_tolerancia": "0.011"}),
        json!({"cst": "550", "cclass_trib_is": "550001", "cst_reg": "000", "cclass_trib_is_reg": "000001",
               "base": "100", "ajuste_tolerancia": "0.01"}),
        json!({"cst": "410", "cclass_trib_is": "410001", "p_alcool": null, "ajuste_tolerancia": "0.01"}),
    ] {
        assert_eq!(rodar(ruim).unwrap_err().regra, "ajuste_tolerancia");
    }
}
