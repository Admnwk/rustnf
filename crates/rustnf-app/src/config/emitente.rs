// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Completa o JSON do pedido da DPS com os dados do `[emitente]`.

use serde_json::{json, Map, Value};

use super::modelo::{aliquota_iss_vai_na_dps, Emitente};

/// Campo ausente: nao existe, e' `null` ou e' texto vazio.
pub(crate) fn ausente(objeto: &Map<String, Value>, chave: &str) -> bool {
    match objeto.get(chave) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(_) => false,
    }
}

pub(crate) fn completar(objeto: &mut Map<String, Value>, chave: &str, valor: Value) {
    if ausente(objeto, chave) {
        objeto.insert(chave.into(), valor);
    }
}

pub(crate) fn texto(s: &str) -> Option<Value> {
    (!s.is_empty()).then(|| json!(s))
}

/// Completa, no JSON do pedido da DPS, so' os campos AUSENTES com os dados do emitente. Nunca sobrescreve o que o
/// pedido traz. Pedido que nao e' um objeto, ou `prestador` que nao e' um objeto, ficam como estao (a leitura da DPS
/// recusa depois, com a mensagem de sempre).
pub fn aplicar_emitente(pedido: &mut Value, emitente: &Emitente) {
    let Some(raiz) = pedido.as_object_mut() else {
        return;
    };
    if let Some(v) = texto(&emitente.municipio) {
        completar(raiz, "cmun_emissor", v);
    }
    if let Some(v) = texto(&emitente.serie) {
        completar(raiz, "serie", v);
    }
    let prestador = raiz
        .entry("prestador")
        .or_insert_with(|| Value::Object(Map::new()));
    if prestador.is_null() {
        *prestador = Value::Object(Map::new());
    }
    let Some(p) = prestador.as_object_mut() else {
        return;
    };
    let documento = if emitente.cnpj.is_empty() {
        &emitente.cpf
    } else {
        &emitente.cnpj
    };
    for (chave, valor) in [
        ("documento", texto(documento)),
        ("nome", texto(&emitente.nome)),
        ("im", texto(&emitente.inscricao_municipal)),
    ] {
        if let Some(v) = valor {
            completar(p, chave, v);
        }
    }
    completar(p, "op_simples", json!(emitente.op_simples));
    if emitente.regime_apuracao != 0 {
        completar(p, "apuracao_sn", json!(emitente.regime_apuracao));
    }
    if emitente.regime_especial != 0 {
        completar(p, "regime_especial", json!(emitente.regime_especial));
    }
    completar_aliquota_iss(raiz, &emitente.aliquota_iss);
}

/// Completa `valores.municipal.aliquota` com a aliquota PADRAO `aliquota` (a do `[emitente]` ou a de um servico
/// cadastrado), so' quando a DPS a aceita para o regime do `prestador` do pedido (`aliquota_iss_vai_na_dps`: MEI nunca,
/// ME/EPP so' com retencao, so' tributacao 1 e sem regime especial): a Sefin recusa a aliquota informada fora disso. O
/// beneficio de isencao ou de aliquota diferenciada (E0612) e o `convenio_ativo` do pedido (E0617, E0635, E0640) tambem mandam.
/// A aliquota que o pedido traz nunca e' trocada nem filtrada. Sem `valores` no pedido nada e' criado.
pub(crate) fn completar_aliquota_iss(raiz: &mut Map<String, Value>, aliquota: &str) {
    let aliquota = aliquota.trim().replace(',', ".");
    if aliquota.is_empty() {
        return;
    }
    let prestador = raiz.get("prestador").and_then(Value::as_object);
    let (op_simples, regime_especial) = (
        numero(prestador.and_then(|p| p.get("op_simples")), 1),
        numero(prestador.and_then(|p| p.get("regime_especial")), 0),
    );
    // ME/EPP que apura o ISS fora do Simples
    let iss_fora_do_sn =
        op_simples == 3 && numero(prestador.and_then(|p| p.get("apuracao_sn")), 1) != 1;
    let convenio_ativo = raiz.get("convenio_ativo").and_then(Value::as_bool);
    let Some(valores) = raiz.get_mut("valores").and_then(Value::as_object_mut) else {
        return;
    };
    let municipal = valores
        .entry("municipal")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(m) = municipal.as_object_mut() else {
        return;
    };
    let (tributacao, retencao) = (numero(m.get("tributacao"), 1), numero(m.get("retencao"), 1));
    let com_beneficio = m
        .get("beneficio_numero")
        .and_then(Value::as_str)
        .is_some_and(|b| !b.trim().is_empty());
    let vai = match convenio_ativo {
        _ if com_beneficio && matches!(numero(m.get("beneficio_tipo"), 0), 1 | 4) => false,
        Some(true) if op_simples == 1 || iss_fora_do_sn => false,
        Some(false) if iss_fora_do_sn => tributacao == 1 && regime_especial == 0,
        _ => aliquota_iss_vai_na_dps(op_simples, regime_especial, tributacao, retencao),
    };
    if vai {
        completar(m, "aliquota", json!(aliquota));
    }
}

/// Numero pequeno do pedido (`1`, `"1"`); ausente ou ilegivel = `padrao`.
fn numero(v: Option<&Value>, padrao: u8) -> u8 {
    match v {
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(padrao),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(padrao),
        _ => padrao,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn emitente() -> Emitente {
        Emitente {
            cnpj: "11222333000181".into(),
            nome: "OFICINA TESTE".into(),
            inscricao_municipal: "123456".into(),
            municipio: "3550308".into(),
            op_simples: 3,
            regime_apuracao: 1,
            serie: "7".into(),
            ..Emitente::default()
        }
    }

    #[test]
    fn completa_o_que_falta() {
        let mut p = json!({"servico": {"descricao": "x"}});
        aplicar_emitente(&mut p, &emitente());
        assert_eq!(p["prestador"]["documento"], "11222333000181");
        assert_eq!(p["prestador"]["nome"], "OFICINA TESTE");
        assert_eq!(p["prestador"]["im"], "123456");
        assert_eq!(p["prestador"]["op_simples"], 3);
        assert_eq!(p["prestador"]["apuracao_sn"], 1);
        assert_eq!(p["cmun_emissor"], "3550308");
        assert_eq!(p["serie"], "7");
        assert_eq!(p["servico"]["descricao"], "x");
        assert!(p["prestador"].get("regime_especial").is_none());
    }

    #[test]
    fn nunca_sobrescreve_o_que_o_pedido_traz() {
        let mut p = json!({
            "prestador": {"documento": "52998224725", "op_simples": 1, "nome": ""},
            "cmun_emissor": 4106902,
            "serie": 2
        });
        aplicar_emitente(&mut p, &emitente());
        assert_eq!(p["prestador"]["documento"], "52998224725");
        assert_eq!(p["prestador"]["op_simples"], 1);
        assert_eq!(p["cmun_emissor"], 4106902);
        assert_eq!(p["serie"], 2);
        // texto vazio conta como ausente
        assert_eq!(p["prestador"]["nome"], "OFICINA TESTE");
    }

    #[test]
    fn emitente_vazio_so_poe_o_regime() {
        let mut p = json!({});
        aplicar_emitente(&mut p, &Emitente::default());
        assert_eq!(p, json!({"prestador": {"op_simples": 1}}));
    }

    #[test]
    fn aliquota_do_iss_so_onde_a_dps_a_aceita() {
        let com = |op: u8, retencao: u8, tributacao: u8| {
            let mut e = emitente();
            e.op_simples = op;
            e.aliquota_iss = "2,5".into();
            let mut p = json!({"valores": {"servico": "100", "municipal": {"retencao": retencao, "tributacao": tributacao}}});
            aplicar_emitente(&mut p, &e);
            p["valores"]["municipal"].get("aliquota").cloned()
        };
        // nao optante: vai (quem configura e' de municipio sem convenio)
        assert_eq!(com(1, 1, 1), Some(json!("2.5")));
        // ME/EPP: so' com retencao
        assert_eq!(com(3, 2, 1), Some(json!("2.5")));
        assert_eq!(com(3, 1, 1), None);
        // MEI nunca; ISS nao tributavel nunca
        assert_eq!(com(2, 2, 1), None);
        assert_eq!(com(1, 1, 2), None);
        // nunca sobrescreve a do pedido
        let mut e = emitente();
        e.op_simples = 1;
        e.aliquota_iss = "2.5".into();
        let mut p = json!({"valores": {"servico": "100", "municipal": {"aliquota": "3"}}});
        aplicar_emitente(&mut p, &e);
        assert_eq!(p["valores"]["municipal"]["aliquota"], "3");
        // sem `valores` no pedido nada e' criado
        let mut p = json!({});
        aplicar_emitente(&mut p, &e);
        assert!(p.get("valores").is_none());
    }

    /// A aliquota padrao nao entra onde o beneficio ou o municipio a proibem: a nota seria recusada por um valor que o pedido nao trouxe.
    #[test]
    fn aliquota_padrao_respeita_o_beneficio_e_o_convenio() {
        let com = |op: u8, apuracao: u8, mais: Value, convenio: Option<bool>| {
            let mut e = emitente();
            (e.op_simples, e.regime_apuracao) = (op, apuracao);
            e.aliquota_iss = "2.00".into();
            let mut p = json!({"valores": {"servico": "100", "municipal": mais}});
            if let Some(c) = convenio {
                p["convenio_ativo"] = json!(c);
            }
            aplicar_emitente(&mut p, &e);
            p["valores"]["municipal"].get("aliquota").is_some()
        };
        let beneficio =
            |tipo: u8| json!({"beneficio_numero": "35503080100001", "beneficio_tipo": tipo});
        for (tipo, vai) in [(1, false), (2, true), (3, true), (4, false)] {
            assert_eq!(com(1, 0, beneficio(tipo), None), vai, "beneficio {tipo}");
        }
        // o tipo sem o numero nao e' beneficio
        assert!(com(1, 0, json!({"beneficio_tipo": 1}), None));
        // nao optante: a do municipio ativo vale (E0617); fora do Sistema Nacional, a do pedido
        assert!(!com(1, 0, json!({}), Some(true)));
        assert!(com(1, 0, json!({}), Some(false)));
        // ME/EPP com o ISS fora do Simples: o mesmo (E0635, E0640)
        assert!(!com(3, 2, json!({"retencao": 2}), Some(true)));
        assert!(com(3, 2, json!({}), Some(false)));
        assert!(!com(3, 2, json!({"tributacao": 2}), Some(false)));
        // o que apura pelo Simples segue so' com a retencao
        assert!(!com(3, 1, json!({}), Some(false)));
        assert!(com(3, 1, json!({"retencao": 2}), Some(true)));
    }

    #[test]
    fn pedido_fora_do_formato_fica_como_esta() {
        let mut p = json!([1, 2]);
        aplicar_emitente(&mut p, &emitente());
        assert_eq!(p, json!([1, 2]));
        let mut p = json!({"prestador": "texto"});
        aplicar_emitente(&mut p, &emitente());
        assert_eq!(p["prestador"], "texto");
    }
}
