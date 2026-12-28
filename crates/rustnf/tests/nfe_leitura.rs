// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Leitura da NF-e (modelo 55): `tests/casos/nfe_leitura.json`, com XML ficticios. A leitura NAO confere assinatura
//! nem `digVal`; um dos casos carrega um grupo `Signature` com digest trocado e tem de ler do mesmo jeito.

use rustnf::nfe::{conferir, ler, ErroLeitura, Situacao};
use serde_json::{to_value, Value};

fn casos() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfe_leitura.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn caso<'a>(c: &'a Value, nome: &str) -> &'a Value {
    c["ler"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap()
}

#[test]
fn contrato_ler() {
    let c = casos();
    let todos = c["ler"].as_array().unwrap();
    assert!(todos.len() >= 20);
    for x in todos {
        let nome = x["nome"].as_str().unwrap();
        let nfe =
            ler(x["xml"].as_str().unwrap().as_bytes()).unwrap_or_else(|e| panic!("{nome}: {e}"));
        let json = to_value(&nfe).unwrap();
        for (ponteiro, esperado) in x["esperado"].as_object().unwrap() {
            let achado = json.pointer(ponteiro).unwrap_or(&Value::Null);
            assert_eq!(achado, esperado, "{nome}: {ponteiro}");
        }
        assert_eq!(
            nfe.situacao().como_texto(),
            x["situacao"],
            "{nome}: situacao"
        );
        assert_eq!(
            to_value(conferir(&nfe)).unwrap(),
            x["conferir"],
            "{nome}: conferir"
        );
        if let Some(a) = x.get("autorizada") {
            assert_eq!(nfe.autorizada(), a.as_bool().unwrap(), "{nome}: autorizada");
        }
        if let Some(cst) = x.get("cst_icms") {
            let achados: Vec<String> = nfe.itens.iter().map(|i| i.imposto.cst_icms()).collect();
            assert_eq!(to_value(achados).unwrap(), *cst, "{nome}: cst_icms");
        }
    }
}

#[test]
fn contrato_erros() {
    let c = casos();
    let erros = c["erros"].as_array().unwrap();
    assert!(erros.len() >= 24);
    for x in erros {
        let nome = x["nome"].as_str().unwrap();
        let e = ler(x["xml"].as_str().unwrap().as_bytes()).unwrap_err();
        assert_eq!(e.to_string(), x["erro"].as_str().unwrap(), "{nome}");
    }
}

#[test]
fn o_erro_e_tipado() {
    let c = casos();
    let por_nome = |n: &str| {
        let x = c["erros"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["nome"] == n)
            .unwrap();
        ler(x["xml"].as_str().unwrap().as_bytes()).unwrap_err()
    };
    assert_eq!(por_nome("dtd_vazio"), ErroLeitura::Dtd);
    assert_eq!(por_nome("mal_formado"), ErroLeitura::MalFormado);
    assert_eq!(por_nome("leiaute_200"), ErroLeitura::Leiaute("2.00".into()));
    assert_eq!(por_nome("modelo_57"), ErroLeitura::Modelo("57".into()));
    assert_eq!(por_nome("item_sem_prod"), ErroLeitura::ItemSemProd(1));
}

#[test]
fn situacao_so_vem_do_protocolo() {
    let c = casos();
    let situacao = |nome: &str| {
        ler(caso(&c, nome)["xml"].as_str().unwrap().as_bytes())
            .unwrap()
            .situacao()
    };
    assert_eq!(situacao("proc_autorizada"), Situacao::Autorizada);
    assert_eq!(
        situacao("autorizada_fora_do_prazo_150"),
        Situacao::Autorizada
    );
    assert_eq!(situacao("nfe_solta_sem_protocolo"), Situacao::SemProtocolo);
    assert_eq!(situacao("denegada_110"), Situacao::Denegada);
    assert_eq!(situacao("denegada_301"), Situacao::Denegada);
    assert_eq!(situacao("cancelada_101"), Situacao::Cancelada);
    assert_eq!(situacao("rejeitada_539"), Situacao::Rejeitada);
    assert_eq!(
        situacao("protocolo_de_outra_chave"),
        Situacao::ProtocoloDivergente
    );
}

fn bytes_utf16(texto: &str, little: bool) -> Vec<u8> {
    let mut b = if little {
        vec![0xff, 0xfe]
    } else {
        vec![0xfe, 0xff]
    };
    for u in texto.encode_utf16() {
        b.extend_from_slice(&if little {
            u.to_le_bytes()
        } else {
            u.to_be_bytes()
        });
    }
    b
}

#[test]
fn codificacoes_do_arquivo() {
    let c = casos();
    let xml = caso(&c, "proc_autorizada")["xml"]
        .as_str()
        .unwrap()
        .replace("Sao Paulo", "S\u{e3}o Paulo");
    let esperado = ler(xml.as_bytes()).unwrap();
    assert_eq!(
        esperado.emit.endereco.as_ref().unwrap().municipio,
        "S\u{e3}o Paulo"
    );
    assert_eq!(
        ler(&bytes_utf16(&xml, true)).unwrap(),
        esperado,
        "UTF-16 LE com BOM"
    );
    assert_eq!(
        ler(&bytes_utf16(&xml, false)).unwrap(),
        esperado,
        "UTF-16 BE com BOM"
    );
    let mut com_bom = vec![0xef, 0xbb, 0xbf];
    com_bom.extend_from_slice(xml.as_bytes());
    assert_eq!(ler(&com_bom).unwrap(), esperado, "UTF-8 com BOM");
    let latin1: Vec<u8> = xml
        .replace("UTF-8", "ISO-8859-1")
        .chars()
        .map(|ch| u8::try_from(u32::from(ch)).unwrap())
        .collect();
    assert_eq!(ler(&latin1).unwrap(), esperado, "ISO-8859-1 declarado");
    let erro = ler(b"<?xml version=\"1.0\" encoding=\"koi8-r\"?><NFe/>").unwrap_err();
    assert_eq!(erro, ErroLeitura::Codificacao("koi8-r".into()));
}

#[test]
fn arquivo_grande_demais_e_recusado() {
    let grande = vec![b' '; rustnf::nfe::LIMITE_BYTES + 1];
    assert_eq!(ler(&grande).unwrap_err(), ErroLeitura::Grande);
}

#[test]
fn a_leitura_nao_confere_a_assinatura() {
    // o digest do Signature do caso e' trocado e a leitura segue: quem precisa de prova confere a assinatura a parte
    let c = casos();
    let x = caso(&c, "proc_com_assinatura_que_nao_e_conferida");
    let nfe = ler(x["xml"].as_str().unwrap().as_bytes()).unwrap();
    assert!(nfe.autorizada() && nfe.chave_valida());
}

#[test]
fn le_todos_os_dfe_referenciados_do_item() {
    // PL_010i (NT 2025.002 v1.60, producao 14/12/2026): ate 99 `DFeReferenciado` por item (leiauteNFe_v4.00.xsd,
    // maxOccurs 99); a leitura traz todos, na ordem, e o item sem o grupo fica com a lista vazia
    let c = casos();
    let base = caso(&c, "proc_autorizada")["xml"].as_str().unwrap();
    let refs = "<DFeReferenciado><chaveAcesso>35261011222333000181550010000040011123456789</chaveAcesso>\
                <nItem>1</nItem></DFeReferenciado><DFeReferenciado>\
                <chaveAcesso>35261011222333000181550010000040021123456786</chaveAcesso></DFeReferenciado>";
    let xml = base.replacen("</det>", &format!("{refs}</det>"), 1);
    let nfe = ler(xml.as_bytes()).unwrap();
    let r = &nfe.itens[0].dfe_referenciado;
    assert_eq!(r.len(), 2, "{r:?}");
    assert_eq!(
        r[0]["chaveAcesso"],
        "35261011222333000181550010000040011123456789"
    );
    assert_eq!(r[0]["nItem"], "1");
    assert_eq!(
        r[1]["chaveAcesso"],
        "35261011222333000181550010000040021123456786"
    );
    assert!(!r[1].contains_key("nItem"));
    assert!(nfe.itens[1].dfe_referenciado.is_empty());
}

/// NT 2026.013 v1.00 (Imposto Seletivo, campos em producao em 02/02/2027): `vBCIS`, `pIS`, `vIS`, `gRed` e
/// `gTribRegular` dentro do `gIS` (UB04; UB11a tem pai UB04). Valores ficticios.
const IS_NT2026_013: &str = "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><gIS><vBCIS>10.00</vBCIS>\
<pIS>5.0000</pIS><gRed><pRedAliqIS>40.0000</pRedAliqIS><pAliqEfetIS>3.0000</pAliqEfetIS></gRed><vIS>0.30</vIS>\
<gTribRegular><CSTRegIS>200</CSTRegIS><cClassTribRegIS>200001</cClassTribRegIS><pAliqEfetRegIS>5.0000</pAliqEfetRegIS>\
<vTribRegIS>0.50</vTribRegIS></gTribRegular></gIS></IS>";

/// O IS do PL_010i: os valores como filhos diretos.
const IS_PL_010I: &str =
    "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><vBCIS>10.00</vBCIS>\
<pIS>5.0000</pIS><vIS>0.50</vIS></IS>";

/// O XML do 1o caso com o grupo `is` no imposto do 1o item.
fn com_is(is: &str) -> String {
    let c = casos();
    let base = c["ler"][0]["xml"].as_str().unwrap();
    assert!(base.contains("</imposto>") && !base.contains("<IS>"));
    base.replacen("</imposto>", &format!("{is}</imposto>"), 1)
}

fn dec(s: &str) -> rustnf::nfe::Decimal {
    rustnf::nfe::Decimal::ler(s).unwrap()
}

#[test]
fn is_da_nt2026_013_le_o_gis_e_o_codigo_da_tributacao_regular_e_texto() {
    let nfe = ler(com_is(IS_NT2026_013).as_bytes()).unwrap();
    let imp = &nfe.itens[0].imposto;
    let g = imp.seletivo.as_ref().unwrap();
    assert_eq!(g.texto("gIS/gTribRegular/CSTRegIS"), "200");
    assert_eq!(g.texto("gIS/gTribRegular/cClassTribRegIS"), "200001");
    assert!(!g.valores.contains_key("gIS/gTribRegular/CSTRegIS"));
    assert!(!g.valores.contains_key("gIS/gTribRegular/cClassTribRegIS"));
    assert_eq!(g.valor("gIS/vIS"), dec("0.30"));
    let p = imp.seletivo_plano().unwrap();
    assert_eq!(
        (p.valor("vBCIS"), p.valor("pIS"), p.valor("vIS")),
        (dec("10.00"), dec("5.0000"), dec("0.30"))
    );
    assert_eq!(p.valor("gRed/pAliqEfetIS"), dec("3.0000"));
    assert_eq!(p.texto("gTribRegular/CSTRegIS"), "200");
    assert_eq!(p.valor("gTribRegular/vTribRegIS"), dec("0.50"));
    assert_eq!((p.texto("CSTIS"), p.nome.as_str()), ("000", "IS"));
    assert!(p
        .valores
        .keys()
        .chain(p.textos.keys())
        .all(|k| !k.starts_with("gIS/")));
}

#[test]
fn is_do_pl_010i_continua_como_esta_no_plano() {
    let nfe = ler(com_is(IS_PL_010I).as_bytes()).unwrap();
    let imp = &nfe.itens[0].imposto;
    assert_eq!(imp.seletivo_plano().as_ref(), imp.seletivo.as_ref());
    assert_eq!(imp.seletivo.as_ref().unwrap().valor("vIS"), dec("0.50"));
    let sem = ler(c_sem_is().as_bytes()).unwrap();
    assert!(sem.itens[0].imposto.seletivo_plano().is_none());
}

fn c_sem_is() -> String {
    casos()["ler"][0]["xml"].as_str().unwrap().to_string()
}

#[test]
fn is_com_o_mesmo_campo_dentro_e_fora_do_gis_e_recusado() {
    let os_dois = IS_PL_010I.replace(
        "</IS>",
        "<gIS><vBCIS>10.00</vBCIS><pIS>5.0000</pIS><vIS>0.30</vIS></gIS></IS>",
    );
    assert_eq!(
        ler(com_is(&os_dois).as_bytes()).unwrap_err(),
        ErroLeitura::SeletivoRepetido("pIS, vBCIS, vIS".into())
    );
    let so_um = IS_PL_010I.replace("</IS>", "<gIS><vIS>0.30</vIS></gIS></IS>");
    let e = ler(com_is(&so_um).as_bytes()).unwrap_err();
    assert_eq!(e, ErroLeitura::SeletivoRepetido("vIS".into()));
    assert!(e.to_string().contains("vIS dentro e fora do gIS"), "{e}");
}

#[test]
fn no_grupo_montado_a_mao_com_os_dois_vale_o_do_gis() {
    let mut g = rustnf::nfe::Grupo {
        nome: "IS".into(),
        ..Default::default()
    };
    g.valores.insert("vIS".into(), dec("1.00"));
    g.valores.insert("gIS/vIS".into(), dec("2.00"));
    g.valores.insert("zz".into(), dec("3.00"));
    let imp = rustnf::nfe::Imposto {
        seletivo: Some(g),
        ..Default::default()
    };
    let p = imp.seletivo_plano().unwrap();
    assert_eq!(
        p.valores.into_iter().collect::<Vec<_>>(),
        vec![
            ("vIS".to_string(), dec("2.00")),
            ("zz".to_string(), dec("3.00"))
        ]
    );
}

/// Um arquivo feito com milhares de grupos um dentro do outro acabava com a pilha e derrubava o programa.
#[test]
fn o_xml_aninhado_demais_e_recusado_sem_derrubar() {
    let com = |niveis: usize| {
        format!(
            "<NFe xmlns=\"http://www.portalfiscal.inf.br/nfe\"><infNFe versao=\"4.00\" Id=\"NFe1\"><compra>{}{}</compra></infNFe></NFe>",
            "<a>".repeat(niveis),
            "</a>".repeat(niveis)
        )
    };
    let e = rustnf::nfe::ler(com(50_000).as_bytes()).unwrap_err();
    assert!(matches!(e, ErroLeitura::MalFormado), "{e:?}");
    // a profundidade de um arquivo de verdade segue para as outras conferencias
    let e = rustnf::nfe::ler(com(20).as_bytes()).unwrap_err();
    assert!(!matches!(e, ErroLeitura::MalFormado), "{e:?}");
}
