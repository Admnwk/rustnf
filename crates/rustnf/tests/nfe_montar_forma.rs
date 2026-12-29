// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pedido com um campo na forma errada (texto onde vai lista, objeto onde vai texto) ou com um codigo que o leiaute nao tem e'
//! recusado com o nome do campo. Antes o valor sumia calado, e a nota podia sair sem ele.

use rustnf::nfe::montagem::{montar, nota_de_json};
use serde_json::{json, Value};

const CHAVE: &str = "35260911222333000181550010000000091123456787";

fn pedido() -> Value {
    json!({
        "modelo": 55, "serie": 1, "numero": 10, "emissao": "2026-10-03T09:00:00-03:00",
        "nat_op": "VENDA", "cmun_fg": "3550308", "codigo": 12345670,
        "emit": {"documento": "11222333000181", "nome": "LOJA DE TESTE LTDA", "crt": 1,
                 "ie": "000180374400",
                 "endereco": {"logradouro": "Rua das Flores", "numero": "100", "bairro": "Centro",
                              "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP",
                              "cep": "01001000"}},
        "dest": {"documento": "52998224725", "nome": "CLIENTE TESTE", "ind_ie_dest": 9,
                 "endereco": {"logradouro": "Rua A", "numero": "1", "bairro": "Centro",
                              "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP"}},
        "ind_final": 1, "ind_pres": 1,
        "itens": [{"codigo": "1", "descricao": "Cafe torrado 500g", "ncm": "09012100", "cfop": "5102",
                   "unidade": "UN", "quantidade": "2", "valor_unitario": "15.90",
                   "icms": {"codigo": "102"}, "pis": {"cst": "49"}, "cofins": {"cst": "49"}}],
        "pagamentos": [{"t_pag": "01", "valor": "31.80"}]
    })
}

/// O pedido com `valor` em `onde` (ponteiro JSON; os objetos do caminho nascem se faltam).
fn com(onde: &str, valor: Value) -> Value {
    let mut p = pedido();
    let mut v = &mut p;
    for parte in onde.trim_start_matches('/').split('/') {
        v = match parte.parse::<usize>() {
            Ok(i) => &mut v[i],
            Err(_) => &mut v[parte],
        };
    }
    *v = valor;
    p
}

fn erro_de(p: &Value) -> Option<(String, String)> {
    let e = nota_de_json(p).and_then(|n| montar(&n).map(|_| ())).err()?;
    Some((e.campo, e.mensagem))
}

#[test]
fn o_valor_na_forma_errada_e_recusado_pelo_campo() {
    let mut calados = Vec::new();
    for (onde, valor, campo) in [
        ("/refs_nfe", json!(CHAVE), "refs_nfe"),
        ("/refs_nfe", json!([1]), "refs_nfe"),
        ("/refs_nfe", json!([CHAVE, null]), "refs_nfe"),
        ("/compra_gov/refs", json!(CHAVE), "refs"),
        (
            "/pagamentos",
            json!({"t_pag": "01", "valor": "31.80"}),
            "pagamentos",
        ),
        ("/itens", json!({"codigo": "1"}), "itens"),
        ("/itens/0/rastro", json!({"n_lote": "L1"}), "rastro"),
        ("/itens/0/rastro", json!(["L1"]), "rastro"),
        (
            "/itens/0/combustivel/origens",
            json!({"ind_import": "0"}),
            "origens",
        ),
        ("/cobr/dup", json!({"n_dup": "001"}), "dup"),
        ("/cobr", json!("001"), "cobr"),
        ("/transp/vol", json!({"q_vol": "1"}), "vol"),
        ("/transp/vol", json!([null]), "vol"),
        ("/transp/reboque", json!({"placa": "ABC1D23"}), "reboque"),
        (
            "/transp/vol",
            json!([{"q_vol": "1", "lacres": "L1"}]),
            "lacres",
        ),
        (
            "/transp/vol",
            json!([{"q_vol": "1", "lacres": [["L1"]]}]),
            "lacres",
        ),
        ("/dest/email", json!(["a@exemplo.com"]), "email"),
        ("/inf_cpl", json!({"texto": "Pedido 10"}), "inf_cpl"),
        ("/inf_cpl", json!(true), "inf_cpl"),
        ("/itens/0/inf_ad_prod", json!(["cor azul"]), "inf_ad_prod"),
        ("/itens/0/difal_dispensado", json!(true), "difal_dispensado"),
        ("/itens/0/dfe_ref", json!(CHAVE), "dfe_ref"),
        ("/itens/0/dfe_ref", json!([CHAVE, "um"]), "dfe_ref"),
        ("/itens/0/dfe_ref", json!([CHAVE, "0"]), "dfe_ref"),
        ("/itens/0/dfe_refs", json!([[CHAVE, -1]]), "dfe_refs"),
        ("/itens/0/dfe_refs", json!([[CHAVE, 991]]), "dfe_refs"),
        ("/itens/0/dfe_refs", json!([CHAVE]), "dfe_refs"),
        ("/itens/0/dfe_refs", json!([[CHAVE, 1, true]]), "dfe_refs"),
        ("/itens/0/dfe_refs", json!({"chave": CHAVE}), "dfe_refs"),
    ] {
        let p = com(onde, valor.clone());
        match nota_de_json(&p) {
            Err(e) if e.campo == campo => {}
            outro => calados.push(format!("{onde} = {valor}: {:?}", outro.err())),
        }
    }
    assert!(calados.is_empty(), "{}", calados.join("\n"));
}

#[test]
fn o_caminho_do_campo_vai_na_mensagem() {
    let e = nota_de_json(&com("/itens/0/rastro", json!({"n_lote": "L1"}))).unwrap_err();
    assert!(e.mensagem.contains("itens[1].rastro"), "{}", e.mensagem);
}

/// Ausente, `null` e texto vazio seguem valendo como campo que nao veio; o numero segue valendo como texto.
#[test]
fn o_campo_vazio_segue_como_ausente() {
    let certo = montar(&nota_de_json(&pedido()).unwrap()).unwrap().xml;
    for onde in [
        "/refs_nfe",
        "/itens/0/rastro",
        "/itens/0/dfe_ref",
        "/itens/0/dfe_refs",
    ] {
        for vazio in [json!(null), json!(""), json!([])] {
            let n = nota_de_json(&com(onde, vazio.clone()));
            let n = n.unwrap_or_else(|e| panic!("{onde} = {vazio}: {e}"));
            assert_eq!(montar(&n).unwrap().xml, certo, "{onde} = {vazio}");
        }
    }
    assert_eq!(
        nota_de_json(&com("/refs_nfe", json!([CHAVE])))
            .unwrap()
            .refs_nfe,
        [CHAVE]
    );
    for item in [json!([CHAVE, 2]), json!([CHAVE, "2"])] {
        let n = nota_de_json(&com("/itens/0/dfe_ref", item)).unwrap();
        assert_eq!(n.itens[0].dfe_ref, Some((CHAVE.into(), Some(2))));
    }
    let vol = json!([{"q_vol": 1, "lacres": ["L1", 22]}]);
    let n = nota_de_json(&com("/transp/vol", vol)).unwrap();
    assert_eq!(n.transp.unwrap().vol[0].lacres, ["L1", "22"]);
}

#[test]
fn o_codigo_que_o_leiaute_nao_tem_e_recusado_antes_da_sefaz() {
    let mut passaram = Vec::new();
    for (onde, valor, campo) in [
        ("/tp_nf", json!(2), "tpNF"),
        ("/tp_amb", json!(3), "tpAmb"),
        ("/fin_nfe", json!(7), "finNFe"),
        ("/id_dest", json!(4), "idDest"),
        ("/tp_imp", json!(7), "tpImp"),
        ("/ind_final", json!(2), "indFinal"),
        ("/ind_pres", json!(6), "indPres"),
        ("/proc_emi", json!(5), "procEmi"),
        ("/mod_frete", json!(5), "modFrete"),
        ("/itens/0/ind_tot", json!(2), "indTot"),
        ("/itens/0/icms/orig", json!(9), "orig"),
        ("/pagamentos/0/ind_pag", json!(2), "indPag"),
        ("/emit/endereco/pais", json!("ARGENTINA"), "enderEmit/xPais"),
        ("/dest/endereco/pais", json!("B"), "enderDest/xPais"),
    ] {
        let veio = erro_de(&com(onde, valor.clone()));
        if veio.as_ref().is_none_or(|(c, _)| c != campo) {
            passaram.push(format!("{onde} = {valor}: {veio:?}"));
        }
    }
    let mut icms = pedido();
    icms["emit"]["crt"] = json!(3);
    icms["itens"][0]["icms"] =
        json!({"codigo": "00", "mod_bc": 4, "vbc": "31.80", "p_icms": "18", "v_icms": "5.72"});
    icms["itens"][0]["pis"] = json!({"cst": "07"});
    icms["itens"][0]["cofins"] = json!({"cst": "07"});
    if erro_de(&icms).is_none_or(|(c, _)| c != "modBC") {
        passaram.push(format!("mod_bc 4: {:?}", erro_de(&icms)));
    }
    assert!(passaram.is_empty(), "{}", passaram.join("\n"));
}

/// Sem `tp_integra` o cartao ia com `tpIntegra` 0, que o leiaute nao tem: a SEFAZ recusava a nota inteira.
#[test]
fn o_cartao_sem_tp_integra_e_recusado() {
    for cartao in [
        json!({"t_band": "01"}),
        json!({"tp_integra": 0}),
        json!({"tp_integra": 3}),
    ] {
        let p = com(
            "/pagamentos/0",
            json!({"t_pag": "03", "valor": "31.80", "cartao": cartao.clone()}),
        );
        assert_eq!(
            erro_de(&p).map(|e| e.0).as_deref(),
            Some("tpIntegra"),
            "{cartao}"
        );
    }
    let p = com(
        "/pagamentos/0",
        json!({"t_pag": "03", "valor": "31.80", "cartao": {"tp_integra": 2}}),
    );
    assert_eq!(erro_de(&p), None);
}

/// O FCP em numero virava 0 e a base do destino em texto era ignorada: o DIFAL saia menor, sem aviso.
#[test]
fn o_difal_nao_ignora_o_que_nao_le() {
    let grupo = |fcp: Value, base: Value, ano: Value| {
        let g = json!({"vbc": 10000, "aliquota_interna": "18", "aliquota_inter": "12", "ano": ano, "fcp": fcp, "vbc_uf_dest": base});
        nota_de_json(&com("/itens/0/icms_uf_dest", g))
            .map(|n| format!("{:?}", n.itens[0].icms_uf_dest))
    };
    let certo = grupo(json!("2"), json!(15000), json!(2026)).unwrap();
    assert_eq!(grupo(json!(2), json!(15000), json!("2026")).unwrap(), certo);
    let sem = grupo(json!(null), json!(null), json!(2026)).unwrap();
    assert_eq!(grupo(json!(""), json!(""), json!(2026)).unwrap(), sem);
    assert_ne!(sem, certo);
    for (fcp, base, ano, campo) in [
        (json!(2.5), json!(15000), json!(2026), "fcp"),
        (json!("2"), json!(150.5), json!(2026), "vbc_uf_dest"),
        (json!("2"), json!("150,00"), json!(2026), "vbc_uf_dest"),
        (json!("2"), json!("15000"), json!(2026), "vbc_uf_dest"),
        (json!("2"), json!(15000), json!("dois mil"), "ano"),
    ] {
        let e = grupo(fcp, base, ano).unwrap_err();
        assert!(e.mensagem.contains(campo), "{campo}: {}", e.mensagem);
    }
    let em_texto =
        json!({"vbc": "100", "aliquota_interna": "18", "aliquota_inter": "12", "ano": 2026});
    let e = nota_de_json(&com("/itens/0/icms_uf_dest", em_texto)).unwrap_err();
    assert!(e.mensagem.contains("centavos"), "{}", e.mensagem);
    let sem = json!({"vbc": 10000, "aliquota_interna": "18", "ano": 2026});
    let e = nota_de_json(&com("/itens/0/icms_uf_dest", sem)).unwrap_err();
    assert!(
        e.mensagem.contains("aliquota_inter: obrigatoria"),
        "{}",
        e.mensagem
    );
    let e = grupo(json!("2"), json!(null), json!("")).unwrap_err();
    assert!(e.mensagem.contains("ano: obrigatorio"), "{}", e.mensagem);
}
