// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Leiaute 1.02 da NFS-e Nacional (Releases 1 a 3 da NT 009, pacote da Producao Restrita de 08/12/2026): `versao`
//! por leiaute e por ambiente, chave com serie da DPS + codigo alfanumerico, teto de 10 ajustes do imovel, regras do
//! condominio com os codigos do Anexo I v1.02 e o tpOper (E0903/E0904). Cada recusa tem a contraprova.

use rustnf::chave_dfe;
use rustnf::nfse::{eventos, montar, Dps};
use serde_json::{json, Value};

fn casos() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn entrada(secao: &str, nome: &str) -> Value {
    casos()[secao]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == nome)
        .unwrap_or_else(|| panic!("caso {nome}"))["entrada"]
        .clone()
}

fn dps(e: Value) -> Dps {
    serde_json::from_value(e).unwrap()
}

fn recusa(e: Value, campo: &str, regra: &str) {
    let err = montar(&dps(e)).expect_err(&format!("deveria recusar em {campo}"));
    assert_eq!(err.campo, campo, "{err}");
    assert!(err.mensagem.contains(regra), "esperava {regra}: {err}");
}

fn passa(e: Value) -> String {
    montar(&dps(e)).unwrap_or_else(|e| panic!("deveria passar: {e}"))
}

// -- versao -------------------------------------------------------------------------------------------------------

#[test]
fn versao_102_so_no_nt009() {
    let x = passa(entrada("dps_nt009", "minima"));
    assert!(
        x.contains(r#"<DPS xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.02">"#),
        "{x}"
    );
    let mut e = entrada("dps", "minima");
    e["leiaute"] = json!("producao");
    let x = passa(e);
    assert!(
        x.contains(r#"<DPS xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.01">"#),
        "{x}"
    );
}

// -- chave --------------------------------------------------------------------------------------------------------

/// Modulo 11, pesos 2..9 da direita, `Ord(ch) - 48` (oraculo independente do da biblioteca).
fn dv(base: &str) -> char {
    let s: u32 = base
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| (u32::from(b) - 48) * (2 + (i as u32 % 8)))
        .sum();
    let r = s % 11;
    char::from_digit(if r < 2 { 0 } else { 11 - r }, 10).unwrap()
}

/// Chave do leiaute 1.02: municipio + ambiente 2 + CNPJ + numero 4 + AAMM 2612 + serie 00001 + `codigo` + DV.
fn chave_102(cnpj: &str, codigo: &str) -> String {
    let base = format!("355030822{cnpj}0000000000004261200001{codigo}");
    assert_eq!(base.len(), 49, "{base}");
    format!("{base}{}", dv(&base))
}

#[test]
fn chave_nova_com_codigo_alfanumerico() {
    let ch = chave_102("11222333000181", "A1Z9");
    assert_eq!(chave_dfe::conferir(&ch), Ok(()), "{ch}");
    assert_eq!(eventos::chave_do_evento(&ch).unwrap(), ch);
    assert_eq!(
        chave_dfe::achar(&format!("chave: {ch}."), false),
        vec![ch.clone()]
    );
    // contraprova: DV errado e minuscula/simbolo no codigo
    let mut errada = ch.clone();
    let ultimo = errada.pop().unwrap();
    errada.push(if ultimo == '0' { '1' } else { '0' });
    assert_eq!(
        chave_dfe::conferir(&errada),
        Err(chave_dfe::ErroChave::DigitoVerificador)
    );
    assert!(eventos::chave_do_evento(&format!("{}A1-9{}", &ch[..45], &ch[49..])).is_err());
}

#[test]
fn chave_com_cnpj_alfanumerico_ate_a_12a_posicao() {
    // CNPJ alfanumerico do exemplo da Receita Federal: 12.ABC.345/01DE-35 (letra na 12a posicao)
    let ch = chave_102("12ABC34501DE35", "0000");
    assert_eq!(chave_dfe::conferir(&ch), Ok(()), "{ch}");
    assert_eq!(eventos::chave_do_evento(&ch).unwrap(), ch);
    // contraprova: letra no DV do CNPJ (13a/14a posicao) segue recusada
    let ch = chave_102("12ABC34501DEA5", "0000");
    assert_eq!(chave_dfe::conferir(&ch), Err(chave_dfe::ErroChave::Formato));
}

fn evento(chave: &str, ambiente: u8) -> Result<eventos::Pedido, rustnf::nfse::ErroNfse> {
    evento_no(chave, ambiente, "auto")
}

fn evento_no(
    chave: &str,
    ambiente: u8,
    leiaute: &str,
) -> Result<eventos::Pedido, rustnf::nfse::ErroNfse> {
    eventos::montar(&eventos::DadosEvento {
        tipo: "101101",
        chave,
        autor: "11222333000181",
        motivo: "1",
        justificativa: "Erro na emissao da nota fiscal",
        ambiente,
        dh_evento: Some("2026-12-08T10:00:00-03:00"),
        ver_aplic: "rustnf",
        leiaute,
    })
}

#[test]
fn evento_versao_por_ambiente_e_chave_nova_so_na_restrita() {
    let nova = chave_102("11222333000181", "A1Z9");
    let p = evento(&nova, 2).unwrap();
    assert!(p.xml.contains(r#"versao="1.02""#), "{}", p.xml);
    assert_eq!(p.id, format!("PRE{nova}101101"));
    let e = evento(&nova, 1).unwrap_err();
    assert_eq!(e.campo, "infPedReg/chNFSe");
    // contraprova: a chave antiga (so' digitos) vai nos dois, com a versao de cada ambiente
    let antiga = chave_102("11222333000181", "0000");
    assert!(evento(&antiga, 1).unwrap().xml.contains(r#"versao="1.01""#));
    assert!(evento(&antiga, 2).unwrap().xml.contains(r#"versao="1.02""#));
}

// -- imovel: maxOccurs 10 -----------------------------------------------------------------------------------------

#[test]
fn ajustes_do_imovel_no_maximo_10() {
    let com = |n: usize| {
        let mut e = entrada("dps_nt009", "locacao");
        let aj = json!({"tipo": "01", "valor": "1"});
        e["ibscbs"]["imovel"]["unidades"][0]["ajustes"] = Value::Array(vec![aj; n]);
        e
    };
    recusa(
        com(11),
        "infDPS/IBSCBS/imovel/gUnidImob[0]/gAjusteBCLocImoveis",
        "no maximo 10",
    );
    let x = passa(com(10));
    assert_eq!(x.matches("<gAjusteBCLocImoveis>").count(), 10);
}

// -- condominio ---------------------------------------------------------------------------------------------------

fn cond() -> Value {
    entrada("dps_nt009", "condominio")
}
const C: &str = "infDPS/IBSCBS/condominios";

#[test]
fn condominio_base_passa() {
    passa(cond());
}

#[test]
fn e0975_grupo_obrigatorio_no_99_05() {
    let mut e = cond();
    e["ibscbs"]["condominio"] = Value::Null;
    e["valores"]["desconto_incondicionado"] = Value::Null;
    recusa(e, C, "E0975");
}

#[test]
fn e0977_tipo_de_cobranca_repetido() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][1] = json!({"tipo": "01", "valor": "150.50"});
    recusa(e, &format!("{C}/gCobranca[1]/tpCobranca"), "E0977");
    // contraprova: o 99 pode repetir
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][1] =
        json!({"tipo": "99", "valor": "150.50", "descricao": "Fundo"});
    passa(e);
}

#[test]
fn e0978_descricao_obrigatoria_no_99() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][2]["descricao"] = json!("");
    recusa(e, &format!("{C}/gCobranca[2]/xTpCobranca"), "E0978");
}

#[test]
fn e0980_cobranca_maior_que_o_servico() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][0] = json!({"tipo": "01", "valor": "1000.01"});
    recusa(e, &format!("{C}/gCobranca[0]/vCobranca"), "E0980");
}

#[test]
fn e0982_outra_cobranca_so_com_detalhe_999() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][2]["detalhes"] =
        json!([{"tipo": "001", "valor": "49.50"}]);
    recusa(
        e,
        &format!("{C}/gCobranca[2]/gDetCobranca[0]/tpDetCobranca"),
        "E0982",
    );
}

#[test]
fn e0983_descricao_obrigatoria_no_999() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][2]["detalhes"][0]["descricao"] = json!("");
    recusa(
        e,
        &format!("{C}/gCobranca[2]/gDetCobranca[0]/xTpDetCobranca"),
        "E0983",
    );
}

#[test]
fn e0985_detalhe_maior_que_a_cobranca() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["cobrancas"][0]["detalhes"][0]["valor"] = json!("800.01");
    recusa(
        e,
        &format!("{C}/gCobranca[0]/gDetCobranca[0]/vDetCobranca"),
        "E0985",
    );
}

#[test]
fn e0986_desconto_do_condominio_maior_que_o_da_dps() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["descontos"][0]["valor"] = json!("26");
    recusa(e, &format!("{C}/gDesconto[0]/vDesconto"), "E0986");
}

#[test]
fn e0456_desconto_da_dps_sem_gdesconto() {
    let mut e = cond();
    e["ibscbs"]["condominio"]["descontos"] = json!([]);
    recusa(e, "infDPS/valores/vDescCondIncond/vDescIncond", "E0456");
    // contraprova: sem desconto na DPS e sem gDesconto
    let mut e = cond();
    e["ibscbs"]["condominio"]["descontos"] = json!([]);
    e["valores"]["desconto_incondicionado"] = Value::Null;
    passa(e);
}

#[test]
fn e0927_imovel_obrigatorio_no_99_05() {
    // cIndOp que nao e' de operacao com imovel e sem o imovel: E0927 (Anexo I v1.02, linha 624)
    let mut e = cond();
    e["ibscbs"]["cind_op"] = json!("100301");
    e["ibscbs"]["imovel"] = Value::Null;
    recusa(e, "infDPS/IBSCBS/imovel", "E0927");
    // com o cIndOp do condominio (020201, operacao com imovel) e sem o imovel, a E0932 cobra antes
    let mut e = cond();
    e["ibscbs"]["imovel"] = Value::Null;
    recusa(e, "infDPS/IBSCBS/imovel", "E0932");
    // contraprova: o caso-base (020201 com o imovel) passa
    passa(cond());
}

// -- tpOper (E0903/E0904) -----------------------------------------------------------------------------------------

fn com_item(leiaute: &str, ctribnac: &str, tp_oper: Option<u8>) -> Value {
    let mut e = entrada("dps_nt009", "completa");
    e["leiaute"] = json!(leiaute);
    e["servico"]["ctribnac"] = json!(ctribnac);
    e["ibscbs"]["tp_oper"] = json!(tp_oper);
    e["ibscbs"]["refs_nfse"] = json!([]);
    e["ibscbs"]["tp_ente_gov"] = Value::Null;
    e
}

#[test]
fn tp_oper_no_nt009_sem_25_05_e_15_09() {
    let campo = "infDPS/IBSCBS/tpOper";
    recusa(com_item("nt009", "250501", Some(1)), campo, "E0904");
    recusa(com_item("nt009", "150901", Some(1)), campo, "E0904");
    passa(com_item("nt009", "250501", None));
    // 17.12 segue na lista: tpOper permitido, mas nao obrigatorio
    passa(com_item("nt009", "171201", Some(1)));
    passa(com_item("nt009", "171201", None));
}

// -- leitura: emitRepres ------------------------------------------------------------------------------------------

fn nfse_com(repres: &str) -> String {
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.02\"><infNFSe Id=\"NFS{}\">\
         <nNFSe>4</nNFSe><emit><CNPJ>11222333000181</CNPJ><xNome>OFICINA TESTE</xNome></emit>{repres}\
         </infNFSe></NFSe>",
        chave_102("11222333000181", "A1Z9")
    )
}

#[test]
fn le_o_representante_do_emitente() {
    let n = rustnf::nfse::ler_nfse(&nfse_com(
        "<emitRepres><indRepresentacao>2</indRepresentacao><CPF>52998224725</CPF></emitRepres>",
    ))
    .unwrap();
    assert_eq!(n.representante_indicador, "2");
    assert_eq!(n.representante_documento, "52998224725");
    assert_eq!(n.emitente_documento, "11222333000181");
    assert_eq!(n.chave, chave_102("11222333000181", "A1Z9"));
    // contraprova: sem o grupo, vazio
    let n = rustnf::nfse::ler_nfse(&nfse_com("")).unwrap();
    assert_eq!(n.representante_indicador, "");
    assert_eq!(n.representante_documento, "");
}

// -- mensagem da chave: o erro de verdade, nao sempre o DV ----------------------------------------------------------

/// `ch` com o AAMM trocado por `aamm` e o DV refeito (a chave segue com DV certo).
fn com_aamm(ch: &str, aamm: &str) -> String {
    let base = format!("{}{aamm}{}", &ch[..36], &ch[40..49]);
    format!("{base}{}", dv(&base))
}

#[test]
fn chave_do_evento_diz_o_erro_de_verdade() {
    let boa = chave_102("11222333000181", "0000");
    let mes = com_aamm(&boa, "2613");
    let e = eventos::chave_do_evento(&mes).unwrap_err();
    assert!(e.mensagem.contains("mes (AAMM)"), "{e}");
    assert!(!e.mensagem.contains("digito"), "{e}");
    // contraprova: DV errado segue dizendo DV
    let mut dv_errado = boa.clone();
    let u = dv_errado.pop().unwrap();
    dv_errado.push(if u == '0' { '1' } else { '0' });
    let e = eventos::chave_do_evento(&dv_errado).unwrap_err();
    assert!(e.mensagem.contains("digito verificador"), "{e}");
}

#[test]
fn chave_substituida_diz_o_erro_de_verdade() {
    let mut e = entrada("dps", "completa");
    e["leiaute"] = json!("producao");
    let ch = e["substituicao"]["chave"].as_str().unwrap().to_string();
    e["substituicao"]["chave"] = json!(com_aamm(&ch, "2613"));
    recusa(e, "infDPS/subst/chSubstda", "mes (AAMM)");
    // contraprova: DV errado segue dizendo DV
    let mut e = entrada("dps", "completa");
    e["leiaute"] = json!("producao");
    let mut errada = ch.clone();
    let u = errada.pop().unwrap();
    errada.push(if u == '0' { '1' } else { '0' });
    e["substituicao"]["chave"] = json!(errada);
    recusa(e, "infDPS/subst/chSubstda", "digito verificador");
}
