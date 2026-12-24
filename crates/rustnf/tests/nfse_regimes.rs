// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O regime do prestador contra a deducao, o beneficio, a retencao, a aliquota e os tributos federais: cada linha e' uma regra
//! do Anexo I (producao 1.01, e v1.02 de 10/12/2026 no `nt009`), com o codigo escrito a mao, e as contraprovas que montam.

use rustnf::nfse::{montar, Dps};
use serde_json::{json, Value};

/// Nao optante, 25.01.01, R$ 1.000,00, tributado, sem retencao nem aliquota. Cada par troca um caminho.
fn dps(trocas: &[(&str, Value)]) -> Dps {
    let mut e = json!({
        "prestador": {"documento": "11222333000181", "op_simples": 1, "apuracao_sn": null, "regime_especial": 0},
        "servico": {"ctribnac": "250101", "descricao": "Servico de teste"},
        "valores": {"servico": "1000", "deducao": null, "federal": null, "total": {"percentual_federal": "4.65"},
                    "municipal": {"tributacao": 1, "retencao": 1, "aliquota": null}},
        "cmun_emissor": "3550308", "numero": 42,
        "tomador": {"nome": "Cliente", "documento": "11444777000161"},
        "emissao": "2026-12-23T10:00:00", "competencia": "2026-12-23", "leiaute": "producao"
    });
    for (caminho, v) in trocas {
        let (pai, filho) = caminho.rsplit_once('/').unwrap();
        e.pointer_mut(pai).unwrap()[filho] = v.clone();
    }
    serde_json::from_value(e).unwrap()
}

/// "" = montou; senao, os codigos entre "(regra " e " do SEFIN)".
fn codigo(d: &Dps) -> String {
    match montar(d) {
        Ok(_) => String::new(),
        Err(e) => {
            let m = e.to_string();
            let i = m.find("(regra ").unwrap_or_else(|| panic!("{m}"));
            m[i + 7..].split([' ', ')']).next().unwrap().to_string()
        }
    }
}

type Troca = (&'static str, Value);

fn simples() -> Vec<Troca> {
    vec![
        ("/prestador/op_simples", json!(3)),
        ("/prestador/apuracao_sn", json!(1)),
        ("/valores/total", json!({"percentual_sn": "6"})),
    ]
}
fn mei() -> Vec<Troca> {
    vec![
        ("/prestador/op_simples", json!(2)),
        ("/valores/total", json!({})),
    ]
}
fn especial() -> Vec<Troca> {
    vec![("/prestador/regime_especial", json!(3))]
}
fn imune() -> Vec<Troca> {
    vec![
        ("/valores/municipal/tributacao", json!(2)),
        ("/valores/municipal/imunidade", json!(1)),
    ]
}
fn ativo(sim: bool) -> Troca {
    ("/convenio_ativo", json!(sim))
}
fn aliquota() -> Troca {
    ("/valores/municipal/aliquota", json!("3.00"))
}
fn retido() -> Troca {
    ("/valores/municipal/retencao", json!(2))
}
fn beneficio(tipo: u8) -> Vec<Troca> {
    let mut v = vec![
        (
            "/valores/municipal/beneficio_numero",
            json!("35503080100001"),
        ),
        ("/valores/municipal/beneficio_tipo", json!(tipo)),
    ];
    match tipo {
        2 => v.push((
            "/valores/municipal/beneficio_reducao_percentual",
            json!("10"),
        )),
        3 => v.push(("/valores/municipal/beneficio_reducao_valor", json!("10"))),
        _ => {}
    }
    v
}
fn deducao() -> Troca {
    ("/valores/deducao", json!({"percentual": "10"}))
}
fn nt009() -> Troca {
    ("/leiaute", json!("nt009"))
}

fn com(base: Vec<Troca>, mais: &[Troca]) -> String {
    codigo(&dps(&[base, mais.to_vec()].concat()))
}

#[test]
fn regime_especial_simples_e_mei() {
    assert_eq!(com(especial(), &imune()), "E0172");
    assert_eq!(com(mei(), &especial()), "E0174");
    assert_eq!(com(simples(), &especial()), "E0175");
    assert_eq!(com(especial(), &[]), "");
}

#[test]
fn retencao_por_regime() {
    assert_eq!(com(imune(), &[retido()]), "E0580");
    assert_eq!(com(mei(), &[retido()]), "E0583");
    assert_eq!(com(especial(), &[retido()]), "E0588");
    assert_eq!(com(beneficio(1), &[retido(), ativo(true)]), "E0594");
    let bingo = ("/servico/ctribnac", json!("220101"));
    assert_eq!(com(vec![bingo.clone()], &[retido()]), "E0596");
    assert_eq!(com(vec![bingo], &[retido(), nt009()]), "");
}

#[test]
fn aliquota_por_regime_e_convenio() {
    let casos = [
        (vec![], vec![aliquota(), ativo(true)], "E0617"),
        (vec![], vec![aliquota(), ativo(false)], ""),
        (vec![], vec![ativo(false)], "E0619"),
        (vec![], vec![ativo(true)], ""),
        // sem saber do convenio, a Sefin decide
        (vec![], vec![aliquota()], ""),
        (vec![], vec![], ""),
        (simples(), vec![retido(), ativo(true)], "E0621"),
        (simples(), vec![retido(), ativo(false)], "E0628"),
        (simples(), vec![aliquota(), ativo(true)], "E0625"),
        (simples(), vec![aliquota(), ativo(false)], "E0631"),
        // recusada nos dois casos: nao precisa do convenio
        (simples(), vec![retido()], "E0621/E0628"),
        (simples(), vec![aliquota()], "E0625/E0631"),
        (simples(), vec![retido(), aliquota()], ""),
        (simples(), vec![], ""),
        (mei(), vec![aliquota()], "E0600"),
        (imune(), vec![aliquota()], "E0602"),
        (especial(), vec![aliquota()], "E0604"),
        (beneficio(4), vec![aliquota(), ativo(true)], "E0612"),
    ];
    for (i, (base, mais, espera)) in casos.into_iter().enumerate() {
        assert_eq!(com(base, &mais), espera, "caso {i}");
    }
    let fora_do_sn = || {
        let mut v = simples();
        v[1] = ("/prestador/apuracao_sn", json!(2));
        v
    };
    assert_eq!(com(fora_do_sn(), &[aliquota(), ativo(true)]), "E0635");
    assert_eq!(com(fora_do_sn(), &[ativo(false)]), "E0640");
    assert_eq!(com(fora_do_sn(), &[aliquota()]), "");
}

#[test]
fn deducao_por_regime() {
    assert_eq!(com(imune(), &[deducao()]), "E0435");
    assert_eq!(com(mei(), &[deducao()]), "E0436");
    assert_eq!(com(especial(), &[deducao()]), "E0438");
    assert_eq!(com(beneficio(1), &[deducao(), ativo(true)]), "E0439");
    let manutencao = ("/servico/ctribnac", json!("140101"));
    let fora = [deducao(), manutencao.clone()];
    assert_eq!(com(simples(), &fora), "E0441/E0442");
    // 25.03.01 esta' na lista dos subitens em que o ME/EPP deduz
    let da_lista = ("/servico/ctribnac", json!("250301"));
    assert_eq!(com(simples(), &[deducao(), da_lista]), "");
    assert_eq!(com(vec![], &fora), "");
    // o ajuste de BC do leiaute 1.02
    let com_nt = |b: Vec<Troca>, m: &[Troca]| com(b, &[m, &[nt009()]].concat());
    assert_eq!(com_nt(especial(), &[deducao()]), "E0445");
    assert_eq!(com_nt(beneficio(1), &[deducao(), ativo(true)]), "E0448");
    assert_eq!(
        com_nt(vec![], &[deducao(), aliquota(), ativo(false)]),
        "E0449"
    );
    assert_eq!(
        com_nt(simples(), &[deducao(), manutencao.clone(), ativo(true)]),
        "E0455"
    );
    assert_eq!(
        com_nt(simples(), &[deducao(), manutencao, ativo(false)]),
        "E0452"
    );
}

#[test]
fn beneficio_municipal() {
    assert_eq!(com(imune(), &beneficio(2)), "E0533");
    assert_eq!(com(mei(), &beneficio(2)), "E0534");
    assert_eq!(com(especial(), &beneficio(2)), "E0535");
    assert_eq!(com(beneficio(2), &[ativo(false), aliquota()]), "E0537");
    assert_eq!(
        com(simples(), &[beneficio(2), vec![ativo(true)]].concat()),
        "E0536"
    );
    let obra = ("/servico/ctribnac", json!("070201"));
    let na_obra = [beneficio(2), vec![ativo(true), obra]].concat();
    // a obra pede o grupo dela, com outra regra: a do beneficio nao aparece
    assert_ne!(com(simples(), &na_obra), "E0536");
    for tipo in 1..=4 {
        assert_eq!(com(beneficio(tipo), &[]), "", "{tipo}");
    }
    let valor = ("/valores/municipal/beneficio_reducao_valor", json!("10"));
    let percentual = (
        "/valores/municipal/beneficio_reducao_percentual",
        json!("10"),
    );
    assert_eq!(com(beneficio(1), std::slice::from_ref(&valor)), "E0565");
    assert_eq!(
        com(beneficio(1), std::slice::from_ref(&percentual)),
        "E0577"
    );
    let so_tipo = |t: u8| beneficio(t)[..2].to_vec();
    assert_eq!(com(so_tipo(3), &[]), "E0567");
    assert_eq!(com(so_tipo(2), &[]), "E0579");
    // sem o numero o grupo nao sairia, calado
    let e = montar(&dps(&[valor])).unwrap_err();
    assert!(e.campo.ends_with("/BM/nBM"), "{e}");
    // sem o tipo, isencao sem reducao: a mensagem ensina o campo
    let e = montar(&dps(&beneficio(1)[..1])).unwrap_err();
    assert!(e.mensagem.contains("beneficio_tipo"), "{e}");
}

#[test]
fn tributos_federais() {
    let federal = ("/valores/federal", json!({"retencao_irrf": "15"}));
    assert_eq!(com(mei(), std::slice::from_ref(&federal)), "E0676");
    let pf = ("/prestador/documento", json!("52998224725"));
    assert_eq!(
        com(vec![pf.clone()], std::slice::from_ref(&federal)),
        "E0675"
    );
    assert_eq!(com(vec![pf], &[federal.clone(), nt009()]), "");
    assert_eq!(com(vec![], &[federal]), "");
}

/// As condicoes que uma regra sozinha nao mostra: a excecao do repasse, quem nao tem ISS a informar e o municipio desconhecido.
#[test]
fn condicoes_que_se_cruzam() {
    let repasse = json!({"tipo": 101, "valor_total": 300, "valor_aplicado": "250.5", "emissao": "2026-12-01",
        "competencia": "2026-12-01", "dfe_tipo": 1, "dfe_chave": "35503082211222333000181000000000004226120000000017",
        "fornecedor": {"nome": "Corretor", "documento": "52998224725"}});
    // E0455: o documento de repasse sozinho passa; com o percentual junto, nao
    let ajuste = |v: Value| [("/valores/deducao", v), nt009(), ativo(true)];
    let so_repasse = json!({"ajustes": [repasse.clone()]});
    assert_ne!(com(simples(), &ajuste(so_repasse)), "E0455");
    let com_percentual = json!({"percentual": "10", "ajustes": [repasse]});
    assert_eq!(com(simples(), &ajuste(com_percentual)), "E0455");
    // sem ISS a informar, a falta da aliquota nao se cobra (E0619)
    assert_eq!(com(vec![], &[ativo(false)]), "E0619");
    assert_eq!(com(imune(), &[ativo(false)]), "");
    assert_eq!(com(especial(), &[ativo(false)]), "");
    // aliquota diferenciada no municipio ativo: a do beneficio vale, e o ME/EPP com retencao nao informa outra (E0621)
    let reforma = vec![
        ("/servico/ctribnac", json!("070501")),
        ("/servico/obra", json!({"codigo": "123456789012"})),
        retido(),
        ativo(true),
    ];
    assert_eq!(com(simples(), &reforma), "E0621");
    assert_eq!(com(simples(), &[reforma, beneficio(4)].concat()), "");
    // sem saber do municipio, a regra comum aos dois casos vem antes da que muda com ele (E0441/E0442)
    let bingo = ("/servico/ctribnac", json!("220101"));
    assert_eq!(com(simples(), &[deducao(), bingo, retido()]), "E0596");
}
