// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Do preco da etiqueta ao valor sem o IBS e a CBS: as contas feitas a' mao e todos os precos de uma faixa.
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used)]

use rustnf::reforma::calculo::{ibscbs_do_item, AjusteTolerancia, EntradaItem, ItemIbsCbs, RedBc};
use rustnf::reforma::preco_final::{sem_tributos, tributos_do_item, SemTributos};
use rustnf::reforma::ErroReforma;
use serde_json::json;

const COBRADO: &str = "2027-03-25";

fn reais(c: i64) -> String {
    format!("{}.{:02}", c / 100, c % 100)
}

/// O item de `valor` centavos com o ICMS destacado de `icms` por cento fora da base.
fn item(
    classe: &str,
    icms: i64,
    data: &str,
    valor: i64,
    ajuste: AjusteTolerancia,
) -> Result<ItemIbsCbs, ErroReforma> {
    ibscbs_do_item(&EntradaItem {
        cst: classe[..3].into(),
        cclass_trib: classe.into(),
        vbc: reais(valor - (valor * icms + 50) / 100),
        data: data.into(),
        ajuste_tolerancia: ajuste,
        ..EntradaItem::default()
    })
}

fn conta(preco: i64, classe: &str, icms: i64, data: &str) -> SemTributos {
    sem_tributos(preco, data, &|v, a| item(classe, icms, data, v, a)).unwrap()
}

#[test]
fn as_contas_feitas_a_mao() {
    let a = |ibs_uf, ibs_mun, cbs| AjusteTolerancia {
        ibs_uf,
        ibs_mun,
        cbs,
    };
    // CBS 10,4% e IBS 0,05% + 0,05%: 9,06 x 10,4% = 0,94
    for (preco, classe, valor, ajuste, cbs) in [
        (1_000, "000001", 906, a(0, 0, 0), 94),
        (303, "000001", 274, a(0, 0, 1), 29),
        (14_366, "000001", 13_000, a(1, 1, 0), 1_352),
        (0, "000001", 0, a(0, 0, 0), 0),
        // aliquota reduzida em 60%: 4,16%
        (100_000, "200034", 95_970, a(0, 0, 0), 3_992),
    ] {
        let r = conta(preco, classe, 0, COBRADO);
        assert_eq!(
            (r.valor, r.ajuste, r.item.cbs.v),
            (valor, ajuste, cbs),
            "{preco}"
        );
        assert_eq!(r.valor + tributos_do_item(&r.item), preco);
    }
}

#[test]
fn ate_a_vespera_da_cobranca_o_valor_e_o_proprio_preco() {
    for data in ["2026-12-25", "2027-02-28"] {
        let r = conta(1_000, "000001", 18, data);
        assert_eq!((r.valor, r.ajuste), (1_000, AjusteTolerancia::default()));
    }
    assert!(conta(1_000, "000001", 18, "2027-03-01").valor < 1_000);
}

/// Todo preco de 0,00 a 60,00 fecha no centavo, e nenhum valor maior caberia.
fn todo_preco_fecha(classe: &str, icms: i64) {
    for preco in 0..=6_000 {
        let r = conta(preco, classe, icms, COBRADO);
        let total = r.valor + tributos_do_item(&r.item);
        assert_eq!(total, preco, "{classe} {icms}% {preco}");
        let acima = r.valor + 1;
        let maior = item(classe, icms, COBRADO, acima, AjusteTolerancia::default()).unwrap();
        assert!(acima + tributos_do_item(&maior) > preco, "{preco}");
    }
}

#[test]
fn todo_preco_fecha_sem_icms() {
    todo_preco_fecha("000001", 0);
}

#[test]
fn todo_preco_fecha_com_icms() {
    todo_preco_fecha("000001", 18);
}

#[test]
fn todo_preco_fecha_com_aliquota_reduzida() {
    todo_preco_fecha("200034", 7);
}

#[test]
fn todo_preco_fecha_sem_tributo() {
    todo_preco_fecha("410001", 18);
}

/// Com R$ 80,00 fora da base, 98,10 + 1,88 de CBS (10,4% de 18,10) + 0,01 + 0,01: a conta recusa os valores abaixo dos 80,00, e
/// a busca passa por eles.
#[test]
fn a_reducao_em_reais_nao_impede_o_preco_de_fechar() {
    let conta = |preco| {
        sem_tributos(preco, COBRADO, &|v, ajuste| {
            ibscbs_do_item(&EntradaItem {
                cst: "000".into(),
                cclass_trib: "000001".into(),
                vbc: reais(v),
                data: COBRADO.into(),
                red_bc: Some(RedBc {
                    ibs: Some("80.00".into()),
                    cbs: Some("80.00".into()),
                }),
                ajuste_tolerancia: ajuste,
                ..EntradaItem::default()
            })
        })
    };
    let r = conta(10_000).unwrap();
    assert_eq!((r.valor, r.item.cbs.v), (9_810, 188));
    // e o preco menor que a reducao segue recusado
    assert!(conta(5_000).is_err());
    // o que sai da base em reais tambem: 92,46 + 1,30 de CBS (10,4% de 12,46) + 0,01 + 0,01 = 93,78
    let menos_80 = |preco| {
        sem_tributos(preco, COBRADO, &|v, ajuste| {
            ibscbs_do_item(&EntradaItem {
                cst: "000".into(),
                cclass_trib: "000001".into(),
                vbc: if v < 8_000 {
                    format!("-{}", reais(8_000 - v))
                } else {
                    reais(v - 8_000)
                },
                data: COBRADO.into(),
                ajuste_tolerancia: ajuste,
                ..EntradaItem::default()
            })
        })
    };
    let r = menos_80(9_378).unwrap();
    assert_eq!((r.valor, r.item.cbs.v), (9_246, 130));
    assert!(menos_80(5_000).is_err());
    // a recusa que nao vem do valor pequeno sai na hora
    let vezes = std::cell::Cell::new(0);
    let e = sem_tributos(10_000, COBRADO, &|v, a| {
        vezes.set(vezes.get() + 1);
        item("999999", 0, COBRADO, v, a)
    });
    assert!(e.is_err() && vezes.get() == 1);
}

#[test]
fn o_que_nao_fecha_e_recusado() {
    let regra = |r: Result<SemTributos, ErroReforma>| r.unwrap_err().regra;
    assert_eq!(
        regra(sem_tributos(-1, COBRADO, &|v, a| item(
            "000001", 0, COBRADO, v, a
        ))),
        "preco_final"
    );
    // quem monta o item sem repassar o ajuste nao recebe um preco errado
    let surdo = |v, _| item("000001", 0, COBRADO, v, AjusteTolerancia::default());
    assert_eq!(regra(sem_tributos(303, COBRADO, &surdo)), "preco_final");
}

#[test]
fn o_ajuste_so_aceita_um_centavo_e_onde_ha_aliquota() {
    let com = |ajuste: serde_json::Value| {
        EntradaItem::de_json(&json!({
            "cst": "000", "cclass_trib": "000001", "vbc": "10.00", "data": COBRADO, "ajuste_tolerancia": ajuste
        }))
        .and_then(|e| ibscbs_do_item(&e))
    };
    let cbs = |a| com(a).unwrap().v_cbs;
    assert_eq!(cbs(json!(null)), 104);
    assert_eq!(cbs(json!({"cbs": "0.01"})), 105);
    assert_eq!(cbs(json!({"cbs": -0.01})), 103);
    assert_eq!(cbs(json!({"cbs": "0.00", "ibs_uf": ""})), 104);
    for ruim in [
        json!({"cbs": "0.02"}),
        json!({"is": "0.01"}),
        json!("0.01"),
        // o IBS de 10,00 e' 0,01 (0,005): dois centavos a menos nao cabem
        json!({"ibs_uf": "-0.01", "ibs_mun": "-0.02"}),
    ] {
        assert_eq!(
            com(ruim.clone()).unwrap_err().regra,
            "ajuste_tolerancia",
            "{ruim}"
        );
    }
    let direto = |classe: &str, vbc: &str, ajuste| {
        ibscbs_do_item(&EntradaItem {
            cst: classe[..3].into(),
            cclass_trib: classe.into(),
            vbc: vbc.into(),
            data: COBRADO.into(),
            ajuste_tolerancia: ajuste,
            ..EntradaItem::default()
        })
    };
    let um = AjusteTolerancia {
        cbs: 1,
        ..AjusteTolerancia::default()
    };
    // sem o grupo de tributos, sem aliquota (cesta basica) e valor que ficaria negativo
    assert_eq!(direto("410001", "10.00", um).unwrap_err().regra, "UB13");
    assert_eq!(
        direto("200003", "10.00", um).unwrap_err().regra,
        "UB67-10/1069"
    );
    let menos = AjusteTolerancia { cbs: -1, ..um };
    assert_eq!(
        direto("000001", "0.00", menos).unwrap_err().regra,
        "UB67-10/1069"
    );
    let dois = AjusteTolerancia { cbs: 2, ..um };
    assert_eq!(
        direto("000001", "10.00", dois).unwrap_err().regra,
        "UB67-10/1069"
    );
}
