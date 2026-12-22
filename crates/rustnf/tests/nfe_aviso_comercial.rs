// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2026.010 v1.10, item 4.13: enquanto o leiaute da NF-e nao tem campo para o preco final, o emitente pode dizer no
//! `infAdFisco` que os valores comerciais do DANFE contemplam o IBS, a CBS e o IS e podem divergir dos campos do XML.
//! A montagem poe o aviso quando o DANFE imprime esses valores (NF-e com `vNFTot` diferente do `vNF` e todo item no
//! total); o pedido pode desligar (`aviso_valor_comercial`). Pedidos com documentos e nomes ficticios.

use rustnf::danfe::{self, Leiaute, Opcoes};
use rustnf::nfe::ler;
use rustnf::nfe::montagem::{
    montar, nota_de_json, nota_de_json_estrito, Montada, AVISO_VALOR_COMERCIAL,
};
use serde_json::{json, Value};

/// Um caso de `nfe_montar_fin.json`.
fn caso_fin(nome: &str) -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/casos/nfe_montar_fin.json");
    let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}"))["entrada"]
        .clone()
}

/// Compra governamental de 2030: vNF 100,00 e vNFTot 114,55 (o IBS e a CBS somam no total).
fn de_2030() -> Value {
    caso_fin("compra_gov_estado_2030_pago")
}

fn montar_v(v: &Value) -> Montada {
    montar(&nota_de_json(v).unwrap()).unwrap()
}

/// O texto do `infAdFisco`, se houver.
fn fisco(xml: &str) -> Option<&str> {
    let i = xml.find("<infAdFisco>")? + "<infAdFisco>".len();
    let f = xml[i..].find("</infAdFisco>")?;
    Some(&xml[i..i + f])
}

/// Os casos de janeiro e fevereiro de 2027 daqui sao os do inicio da cobranca da LC 214/2025 (1o/1/2027).
fn pela_lei(f: impl FnOnce()) {
    use rustnf::reforma::calendario::{com_inicio_fixo_em, INICIO_COBRANCA_LEI};
    com_inicio_fixo_em(INICIO_COBRANCA_LEI, f);
}

#[test]
fn o_aviso_vem_depois_do_texto_do_emitente_quando_o_vnftot_difere_do_vnf() {
    let m = montar_v(&de_2030());
    assert_eq!(
        (m.totais["vNF"].as_str(), m.totais["vNFTot"].as_str()),
        ("100.00", "114.55")
    );
    assert_eq!(
        fisco(&m.xml),
        Some(format!("Fisco: ok; {AVISO_VALOR_COMERCIAL}").as_str())
    );
    // sem texto do emitente, so' o aviso
    let mut v = de_2030();
    v["inf_ad_fisco"] = Value::Null;
    assert_eq!(fisco(&montar_v(&v).xml), Some(AVISO_VALOR_COMERCIAL));
    // o aviso cabe no TString do XSD tal como esta (ASCII, sem espaco nas pontas) e nao muda com `remover_acento`
    assert!(AVISO_VALOR_COMERCIAL.is_ascii());
    assert_eq!(AVISO_VALOR_COMERCIAL.trim(), AVISO_VALOR_COMERCIAL);
    v["remover_acento"] = json!(false);
    assert_eq!(fisco(&montar_v(&v).xml), Some(AVISO_VALOR_COMERCIAL));
}

#[test]
fn o_pedido_desliga_o_aviso() {
    let mut v = de_2030();
    v["aviso_valor_comercial"] = json!(false);
    assert_eq!(fisco(&montar_v(&v).xml), Some("Fisco: ok"));
    v["inf_ad_fisco"] = Value::Null;
    assert_eq!(fisco(&montar_v(&v).xml), None);
    // o campo e' do leiaute do pedido: o pedido estrito o aceita
    assert!(nota_de_json_estrito(&v).is_ok());
    // em texto tambem desliga; outro valor e' recusado com o nome do campo (antes ligava o aviso calado)
    let mut v = de_2030();
    v["aviso_valor_comercial"] = json!("false");
    assert_eq!(fisco(&montar_v(&v).xml), Some("Fisco: ok"));
    for ruim in [json!(0), json!("nao"), json!([])] {
        v["aviso_valor_comercial"] = ruim.clone();
        let e = nota_de_json(&v).unwrap_err();
        assert_eq!(e.campo, "aviso_valor_comercial", "{ruim}: {e}");
    }
}

#[test]
fn sem_diferenca_entre_vnftot_e_vnf_nao_ha_aviso() {
    // 2026: os tributos nao somam no total (VB01-10, excecao 1)
    let m = montar_v(&caso_fin("debito_06_previsto_2026"));
    assert_eq!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    assert_eq!(fisco(&m.xml), Some("Fisco: ok"));
}

#[test]
fn item_fora_do_total_tira_o_aviso() {
    // com `indTot` 0 o DANFE imprime os valores do XML
    let mut v = de_2030();
    let mut fora = v["itens"][0].clone();
    fora["ind_tot"] = json!(0);
    v["itens"].as_array_mut().unwrap().push(fora);
    let m = montar_v(&v);
    assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
    assert_eq!(fisco(&m.xml), Some("Fisco: ok"));
}

/// NFC-e de 2027, regime normal, com IBS/CBS: vNFTot diferente do vNF, mas a NT 2026.010 e' a do DANFE da NF-e.
#[test]
fn a_nfce_nao_leva_o_aviso() {
    pela_lei(|| {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/casos/nfce_montar.json");
        let c: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let mut v = c["base"].clone();
        v["emissao"] = json!("2027-01-04T09:00:00-03:00");
        v["emit"]["crt"] = json!(3);
        v["inf_ad_fisco"] = json!("Fisco: ok");
        let it = v["itens"][0].as_object_mut().unwrap();
        it.remove("pis");
        it.remove("cofins");
        it.insert("icms".into(), json!({"codigo": "40"}));
        it.insert(
            "ibscbs".into(),
            json!({"cst": "000", "cclass_trib": "000001", "vbc": "31.80", "data": "2027-01-04",
               "aliquotas": {"ibs_uf": "0.05", "ibs_mun": "0.05", "cbs": "10.4"}}),
        );
        v["pagamentos"] = json!([{"t_pag": "01", "valor": "40.00"}]);
        v["troco"] = json!("4.66");
        let m = montar(&nota_de_json(&v).unwrap()).unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(m.totais.get("vNFTot"), m.totais.get("vNF"));
        assert_eq!(fisco(&m.xml), Some("Fisco: ok"));
        // a mesma nota como NF-e leva
        v["modelo"] = json!(55);
        v["dest"] = json!({"documento": "52998224725", "nome": "CLIENTE TESTE", "ind_ie_dest": 9,
        "endereco": {"logradouro": "Rua A", "numero": "1", "bairro": "Centro",
                     "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP"}});
        let m = montar(&nota_de_json(&v).unwrap()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fisco(&m.xml),
            Some(format!("Fisco: ok; {AVISO_VALOR_COMERCIAL}").as_str())
        );
    });
}

#[test]
fn texto_que_nao_cabe_com_o_aviso_e_recusado_com_o_caminho() {
    let mut v = de_2030();
    // 2000 = o maximo do infAdFisco: sozinho cabe, com o aviso nao
    v["inf_ad_fisco"] = json!("A".repeat(2000));
    let e = montar(&nota_de_json(&v).unwrap()).unwrap_err();
    assert_eq!(e.campo, "infAdFisco", "{e}");
    let msg = e.to_string();
    assert!(
        msg.contains("4.13") && msg.contains("aviso_valor_comercial"),
        "{msg}"
    );
    v["aviso_valor_comercial"] = json!(false);
    assert!(montar(&nota_de_json(&v).unwrap()).is_ok());
    // o limite e' o do campo com o aviso: no limite exato, cabe
    let livre = 2000 - "; ".len() - AVISO_VALOR_COMERCIAL.len();
    v["aviso_valor_comercial"] = json!(true);
    v["inf_ad_fisco"] = json!("A".repeat(livre));
    assert_eq!(fisco(&montar_v(&v).xml).map(str::len), Some(2000));
    v["inf_ad_fisco"] = json!("A".repeat(livre + 1));
    assert!(montar(&nota_de_json(&v).unwrap()).is_err());
    // o XSD conta caractere, nao byte: com acento (2 bytes em UTF-8) o limite e' o mesmo
    v["remover_acento"] = json!(false);
    v["inf_ad_fisco"] = json!("\u{c9}".repeat(livre));
    assert_eq!(
        fisco(&montar_v(&v).xml).map(|s| s.chars().count()),
        Some(2000)
    );
}

#[test]
fn o_danfe_reproduz_o_aviso_e_imprime_os_valores_com_o_tributo() {
    let m = montar_v(&de_2030());
    let nfe = ler(m.xml.as_bytes()).unwrap();
    let op = Opcoes {
        canhoto: true,
        logo: None,
        protocolo_epec: None,
        cancelada: false,
        leiaute: Leiaute::Auto,
    };
    let d = danfe::dados_da_nfe(&nfe, &op).unwrap();
    let texto = d.to_string();
    assert!(texto.contains(AVISO_VALOR_COMERCIAL), "{texto}");
    // o total da nota do DANFE e' o vNFTot (item 4.11), e nao o vNF do XML
    assert!(texto.contains("114,55"), "{texto}");
}
