// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Contrato do DANFSe: `tests/casos/danfse.json`. O `dados()` tem de bater com a foto guardada -- conteudo, leiaute
//! e cada operacao da pagina --, menos o desenho do QR (confere-se o texto). Os casos tambem sao impressos em PDF de
//! verdade.

use flate2::read::ZlibDecoder;
use rustnf::danfse::{self, ErroDanfse, Opcoes, Situacao};
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/danfse.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("ler o contrato"))
        .expect("contrato e' JSON")
}

fn texto<'a>(v: &'a Value, campo: &str) -> &'a str {
    v[campo]
        .as_str()
        .unwrap_or_else(|| panic!("campo `{campo}` ausente"))
}

fn op(c: &Value) -> Result<Opcoes<'static>, ErroDanfse> {
    let o = &c["opcoes"];
    Ok(Opcoes {
        situacao: match o.get("situacao").and_then(Value::as_str) {
            Some(s) => s.parse::<Situacao>()?,
            None => Situacao::Valida,
        },
        canhoto: o.get("canhoto").and_then(Value::as_bool).unwrap_or(true),
        municipio: None,
    })
}

fn sem_desenho_do_qr(mut d: Value) -> Value {
    let t = d["qr"]["texto"].clone();
    d["qr"] = serde_json::json!({ "texto": t });
    d
}

fn diferencas(a: &Value, b: &Value, caminho: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                diferencas(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    &format!("{caminho}.{k}"),
                    out,
                );
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diferencas(p, q, &format!("{caminho}[{i}]"), out);
            }
        }
        _ if a != b => out.push(format!("{caminho}: obtido {a} != guardado {b}")),
        _ => {}
    }
}

/// Com `RUSTNF_DANFSE_FOTO=<arquivo>`, grava ali a foto obtida de cada caso (`{nome: dados}`) antes de comparar: e' o
/// que se usa para regerar o contrato depois de uma mudanca lida e aceita.
#[test]
fn foto_guardada_campo_a_campo() {
    let mut fotos = serde_json::Map::new();
    for c in golden()["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let obtido = danfse::dados(texto(c, "xml"), &op(c).expect("opcoes")).expect("dados");
        fotos.insert(nome.to_string(), obtido);
    }
    if let Some(p) = std::env::var_os("RUSTNF_DANFSE_FOTO") {
        std::fs::write(p, Value::Object(fotos.clone()).to_string()).expect("gravar a foto");
    }
    for c in golden()["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let obtido = sem_desenho_do_qr(fotos[nome].clone());
        let guardado = sem_desenho_do_qr(c["dados"].clone());
        let mut dif = Vec::new();
        diferencas(&obtido, &guardado, nome, &mut dif);
        assert!(
            dif.is_empty(),
            "{} diferencas, as primeiras:\n{}",
            dif.len(),
            dif[..dif.len().min(15)].join("\n")
        );
    }
}

#[test]
fn esperado_a_mao() {
    for c in golden()["casos"].as_array().expect("casos") {
        let d = danfse::dados(texto(c, "xml"), &op(c).expect("opcoes")).expect("dados");
        for (k, v) in c["esperado"].as_object().expect("esperado") {
            let obtido = k.split('.').fold(&d, |acc, p| &acc[p]);
            assert_eq!(obtido, v, "{} {k}", texto(c, "nome"));
        }
    }
}

#[test]
fn recusas() {
    for r in golden()["recusas"].as_array().expect("recusas") {
        let erro = op(r)
            .and_then(|o| danfse::dados(texto(r, "xml"), &o))
            .expect_err(texto(r, "nome"))
            .to_string();
        assert!(
            erro.contains(texto(r, "erro")),
            "{}: {erro}",
            texto(r, "nome")
        );
    }
}

/// NT 008 v1.02, item 2.4.5, notas 10 e 12 (v1.03: notas 12 e 14, o Simples como "Aliquota no Simples Nacional"):
/// a linha da Lei 12.741 sai do GRUPO do choice `TCTribTotal` que veio (valores, percentuais, percentual do Simples ou
/// indicador), mesmo zerado; sem estimativa no XML = traco.
#[test]
fn linha_da_lei_12741_pelo_grupo_do_tottrib() {
    let xml = xml_do_caso("pis_retido_dest_tomador_cancelada");
    let ptot = "<pTotTrib><pTotTribFed>13.45</pTotTribFed><pTotTribEst>0</pTotTribEst><pTotTribMun>5</pTotTribMun></pTotTrib>";
    assert_eq!(xml.matches(ptot).count(), 1, "caso base com pTotTrib");
    let lei = "Totais aproximados dos Tributos cfe. Lei nº 12.741/2012: ";
    for (grupo, linha) in [
        ("<pTotTribSN>6.00</pTotTribSN>", "Alíquota no Simples Nacional: 6,00%;"),
        (
            "<pTotTrib><pTotTribFed>0.00</pTotTribFed><pTotTribEst>0.00</pTotTribEst><pTotTribMun>0.00</pTotTribMun></pTotTrib>",
            "Federais: 0,00%; Estaduais: 0,00%; Municipais: 0,00%;",
        ),
        (
            "<indTotTrib>0</indTotTrib>",
            "Federais: -; Estaduais: -; Municipais: -;",
        ),
        (
            "<vTotTrib><vTotTribFed>0.00</vTotTribFed><vTotTribEst>0.00</vTotTribEst><vTotTribMun>0.00</vTotTribMun></vTotTrib>",
            "Federais: R$ 0,00; Estaduais: R$ 0,00; Municipais: R$ 0,00;",
        ),
    ] {
        let d = danfse::dados(&xml.replace(ptot, grupo), &Opcoes::default()).expect(grupo);
        let texto = d["complementares"]["texto"].as_str().expect("texto");
        assert!(
            texto.ends_with(&format!("{lei}{linha}")),
            "{grupo}: {texto}"
        );
    }
}

/// NT 008 v1.02, item 2.4.5, nota 4: operacao sem incidencia do ISSQN (tribISSQN 4) = bloco so' com a frase; imunidade
/// e exportacao seguem com o bloco inteiro.
#[test]
fn nao_incidencia_reduz_o_bloco_municipal() {
    let xml = xml_do_caso("minima");
    assert!(
        xml.contains("<tribISSQN>1</tribISSQN>"),
        "caso base tributavel"
    );
    for (trib, visivel) in [("1", true), ("2", true), ("3", true), ("4", false)] {
        let x = xml.replace(
            "<tribISSQN>1</tribISSQN>",
            &format!("<tribISSQN>{trib}</tribISSQN>"),
        );
        let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
        assert_eq!(d["municipal"]["visivel"], visivel, "tribISSQN {trib}");
        if !visivel {
            assert_eq!(
                d["municipal"]["mensagem"],
                "TRIBUTAÇÃO MUNICIPAL (ISSQN) - OPERAÇÃO NÃO SUJEITA AO ISSQN"
            );
        }
    }
}

/// Leiaute nt009 (XSD prodrest 24/11, `TCInfDPS`): `indDest` e `dest` saem do `IBSCBS` e vao para o `infDPS`, depois do
/// `toma`. NT 008 v1.03, item 2.3.2: `indDest` 0 (o destinatario e' o proprio tomador) = bloco so' com a frase; sem
/// tomador a frase seria falsa e fica a do item 2.3.1.
#[test]
fn destinatario_nos_dois_leiautes() {
    let producao = xml_do_caso("rtc_2027_completa");
    let (i, f) = (
        producao.find("<dest>").expect("dest no caso base"),
        producao.find("</dest>").expect("fim do dest") + "</dest>".len(),
    );
    let dest = &producao[i..f];
    assert!(
        producao[..i].ends_with("<cIndOp>100301</cIndOp>"),
        "caso base com o dest no IBSCBS (producao)"
    );
    let sem_dest = format!("{}{}", &producao[..i], &producao[f..]);
    let nt009 = |ind: &str, com_dest: bool| {
        sem_dest.replacen(
            "</toma>",
            &format!(
                "</toma><indDest>{ind}</indDest>{}",
                if com_dest { dest } else { "" }
            ),
            1,
        )
    };
    let d = danfse::dados(&nt009("1", true), &Opcoes::default()).expect("nt009 indDest 1");
    let p = &d["partes"]["destinatario"];
    assert_eq!(p["visivel"], true, "nt009 indDest 1: {p}");
    assert_eq!(p["nome"], "DESTINO FINAL LTDA");
    assert_eq!(p["documento"], "55.666.777/0001-40");

    let d = danfse::dados(&nt009("0", false), &Opcoes::default()).expect("nt009 indDest 0");
    let p = &d["partes"]["destinatario"];
    assert_eq!(p["visivel"], false);
    assert_eq!(
        p["mensagem"],
        "O DESTINATÁRIO É O PRÓPRIO TOMADOR/ADQUIRENTE DA OPERAÇÃO"
    );

    let a = nt009("0", false).find("<toma>").expect("toma");
    let b = nt009("0", false).find("</toma>").expect("fim do toma") + "</toma>".len();
    let x = nt009("0", false);
    let d = danfse::dados(&format!("{}{}", &x[..a], &x[b..]), &Opcoes::default())
        .expect("nt009 sem tomador");
    assert_eq!(
        d["partes"]["destinatario"]["mensagem"],
        "DESTINATÁRIO DA OPERAÇÃO NÃO IDENTIFICADO NA NFS-e"
    );

    let d = danfse::dados(&producao, &Opcoes::default()).expect("producao");
    assert_eq!(d["partes"]["destinatario"]["nome"], "DESTINO FINAL LTDA");
    let x = sem_dest.replacen(
        "<cIndOp>100301</cIndOp>",
        "<cIndOp>100301</cIndOp><indDest>0</indDest>",
        1,
    );
    let d = danfse::dados(&x, &Opcoes::default()).expect("producao indDest 0");
    assert_eq!(
        d["partes"]["destinatario"]["mensagem"],
        "O DESTINATÁRIO É O PRÓPRIO TOMADOR/ADQUIRENTE DA OPERAÇÃO"
    );
}

fn rtc_com(trocas: &[(&str, &str)]) -> serde_json::Value {
    let mut x = xml_do_caso("rtc_2027_completa");
    for (de, para) in trocas {
        assert_eq!(x.matches(de).count(), 1, "`{de}` no caso base");
        x = x.replacen(de, para, 1);
    }
    danfse::dados(&x, &Opcoes::default()).expect("dados")
}

fn tem_texto(d: &serde_json::Value, t: &str) -> bool {
    d["pagina"]
        .as_array()
        .expect("pagina")
        .iter()
        .any(|o| o["txt"] == t)
}

fn num(v: &serde_json::Value) -> f64 {
    v.as_f64().expect("numero")
}

/// NT 008 v1.03 (DANFSe v2.1), itens 2.1.3, 2.1.11, 2.3.3 e 2.4.5; opcoes do Anexo VI v1.04.02 da NT 009: regime do
/// IBS/CBS no Simples na linha do prestador, `opSimpNac` 4 e o bloco SIMPLES NACIONAL (suprimido so' para quem nao e'
/// optante; a 2a linha, do `gTribSN`, some sem dado).
#[test]
fn simples_nacional_do_danfse_v21() {
    let d = rtc_com(&[]);
    assert_eq!(d["simples"]["visivel"], true, "caso base ME/EPP");
    assert_eq!(d["simples"]["receita_bruta"], "-");
    assert_eq!(d["simples"]["linha_tributos"], false);
    let l = &d["leiaute"];
    assert!((num(&l["totais"]) - num(&l["simples"]) - 0.65).abs() < 1e-6);
    assert!(tem_texto(&d, "SIMPLES NACIONAL"));
    assert!(tem_texto(&d, "Reg. Apur. Tributária pelo SN para IBS/CBS"));
    assert!(!tem_texto(&d, "Alíq. Total do IBS no Simples Nacional"));
    for (n, t) in [
        ("1", "IBS e CBS apurados pelo SN"),
        ("2", "CBS apurada pelo SN e IBS apurado pelo regime regular"),
        ("3", "IBS e CBS apurados pelo regime regular"),
    ] {
        let d = rtc_com(&[(
            "<regApTribSN>1</regApTribSN>",
            &format!("<regApTribSN>1</regApTribSN><regApIBSCBSSN>{n}</regApIBSCBSSN>"),
        )]);
        assert_eq!(
            d["partes"]["prestador"]["regime_ibscbs_sn"], t,
            "regApIBSCBSSN {n}"
        );
    }
    let d = rtc_com(&[("<opSimpNac>3</opSimpNac>", "<opSimpNac>4</opSimpNac>")]);
    assert_eq!(
        d["partes"]["prestador"]["simples_nacional"],
        "4 - Optante Pendente"
    );
    assert_eq!(d["simples"]["visivel"], true);
    let d = rtc_com(&[("<opSimpNac>3</opSimpNac>", "<opSimpNac>1</opSimpNac>")]);
    assert_eq!(d["simples"]["visivel"], false, "nao optante");
    assert_eq!(d["leiaute"]["totais"], d["leiaute"]["simples"]);
    assert!(!tem_texto(&d, "SIMPLES NACIONAL"));

    let d = rtc_com(&[
        ("<vBC>931.00</vBC>", "<vBC>931.00</vBC><vReceitaBrutaSN>931.00</vReceitaBrutaSN>"),
        (
            "<vTotNF>8775.66</vTotNF>",
            "<vTotNF>8775.66</vTotNF><gTribSN><pIBSSN>1.50</pIBSSN><vIBSSN>13.97</vIBSSN><pCBSSN>2.50</pCBSSN>\
             <vCBSSN>23.28</vCBSSN></gTribSN>",
        ),
    ]);
    let sn = &d["simples"];
    assert_eq!(sn["receita_bruta"], "R$ 931,00");
    assert_eq!(sn["aliq_ibs"], "1,50%");
    assert_eq!(sn["valor_ibs"], "R$ 13,97");
    assert_eq!(sn["aliq_cbs"], "2,50%");
    assert_eq!(sn["valor_cbs"], "R$ 23,28");
    assert_eq!(sn["linha_tributos"], true);
    let l = &d["leiaute"];
    assert!((num(&l["totais"]) - num(&l["simples"]) - 1.30).abs() < 1e-6);
    assert!(tem_texto(&d, "Valor Apurado da CBS no Simples Nacional"));
    assert!(tem_texto(&d, "R$ 23,28"));
}

/// NT 008 v1.03, item 2.4.5: "Codigo da Atividade do Simples Nacional" (`cAtvSN`, Anexo VI v1.04.02 da NT 009) entra
/// entre a descricao do codigo de tributacao e a do servico e empurra o resto 0,66 cm; sem `cAtvSN` some (nota 6).
#[test]
fn atividade_do_simples_empurra_o_resto() {
    let base = rtc_com(&[]);
    assert_eq!(base["servico"]["atividade_sn"], "");
    assert!(!tem_texto(&base, "Código da Atividade do Simples Nacional"));
    for (c, t) in [
        ("14", "Prestação de serviços - Anexo IV"),
        ("90", "Operações não tributadas"),
        // Anexo VI v1.04.02: aspas curvas e meia-risca so' no 09
        (
            "09",
            "Prestação de serviços - Sujeitos ao Fator \u{201C}R\u{201D} \u{2013} Anexo III ou V",
        ),
        ("99", "99"),
    ] {
        let d = rtc_com(&[("</cServ>", &format!("<cAtvSN>{c}</cAtvSN></cServ>"))]);
        assert_eq!(d["servico"]["atividade_sn"], t, "cAtvSN {c}");
        let dy = num(&d["leiaute"]["municipal"]) - num(&base["leiaute"]["municipal"]);
        assert!((dy - 0.66).abs() < 1e-6, "cAtvSN {c}: {dy}");
        assert!(tem_texto(&d, "Código da Atividade do Simples Nacional"));
        assert!(tem_texto(&d, t), "cAtvSN {c} na pagina");
        let y_desc = |d: &serde_json::Value| {
            num(&d["pagina"]
                .as_array()
                .expect("pagina")
                .iter()
                .find(|o| o["txt"] == "Descrição do Serviço" && o["b"] == true)
                .expect("rotulo da descricao")["y"])
        };
        assert!(
            (y_desc(&d) - y_desc(&base) - 0.66).abs() < 1e-3,
            "cAtvSN {c}: rotulo da descricao"
        );
    }
    let d = rtc_com(&[("</cServ>", "<cAtvSN>07</cAtvSN></cServ>")]);
    assert!(d["servico"]["atividade_sn"]
        .as_str()
        .expect("texto")
        .starts_with("Prestação de serviços, cessão de direitos"));
}

/// NT 008 v1.03, item 2.4.5: "Ajustes da Base de Calculo" soma tambem o `vAjusteBCIBSCBSComExt` (pode ser negativo,
/// XSD `TSDec15V2Neg`) e sai sem sinal.
#[test]
fn ajustes_do_ibscbs_somam_o_ajuste_com_exterior_sem_sinal() {
    assert_eq!(rtc_com(&[])["ibscbs"]["exclusoes"], "R$ 434,00");
    let com = |v: &str| {
        rtc_com(&[(
            "</vServPrest>",
            &format!("</vServPrest><vAjusteBC><vAjusteBCIBSCBSComExt>{v}</vAjusteBCIBSCBSComExt></vAjusteBC>"),
        )])["ibscbs"]["exclusoes"]
            .clone()
    };
    assert_eq!(com("100.00"), "R$ 534,00");
    assert_eq!(com("-534.00"), "R$ 100,00");
}

/// NT 008 v1.03, item 2.4.5, notas 9 e 10: Obra e Imovel nas informacoes complementares como "Inf. Obra - CIB: ...",
/// "Inf. Imovel - CEP: ..." e a inscricao imobiliaria como "Insc. Imob.: ...", na ordem da tabela.
#[test]
fn obra_e_imovel_nas_informacoes_complementares() {
    let resto = |d: serde_json::Value| {
        d["complementares"]["resto"]
            .as_str()
            .expect("resto")
            .to_string()
    };
    assert_eq!(
        resto(rtc_com(&[])),
        "Inf. Obra - Cód. Obra: OBRA-77 | Núm. Ped.: PED-9 | Item Ped.: 10, 20"
    );
    let obra = "<obra><cObra>OBRA-77</cObra></obra>";
    assert_eq!(
        resto(rtc_com(&[(
            obra,
            "<obra><inscImobFisc>IMOB-1</inscImobFisc><cCIB>CIB-OBRA</cCIB></obra>"
        )])),
        "Inf. Obra - CIB: CIB-OBRA | Insc. Imob.: IMOB-1 | Núm. Ped.: PED-9 | Item Ped.: 10, 20"
    );
    assert!(resto(rtc_com(&[(
        obra,
        "<obra><end><CEP>01001000</CEP><xLgr>R</xLgr><nro>1</nro></end></obra>"
    )]))
    .starts_with("Inf. Obra - CEP: 01001000 |"));
    assert!(resto(rtc_com(&[(
        obra,
        "<obra><end><endExt><cEndPost>SW1A1AA</cEndPost><xCidade>Londres</xCidade><xEstProvReg>L</xEstProvReg>\
         </endExt><xLgr>R</xLgr><nro>1</nro></end></obra>"
    )]))
    .starts_with("Inf. Obra - CEP Ext.: SW1A1AA |"));
    let imovel = "<imovel><cMun>3170206</cMun><gUnidImob><inscImobFisc>IMOB-2</inscImobFisc><cCIB>CIB-1</cCIB>\
                  </gUnidImob><gUnidImob><end><CEP>38400100</CEP><xLgr>R</xLgr><nro>1</nro></end></gUnidImob></imovel>";
    assert_eq!(
        resto(rtc_com(&[
            (obra, ""),
            ("<cIndOp>100301</cIndOp>", &format!("<cIndOp>100301</cIndOp>{imovel}")),
        ])),
        "Inf. Imóvel - CIB: CIB-1 | Inf. Imóvel - CEP: 38400100 | Insc. Imob.: IMOB-2 | Núm. Ped.: PED-9 | \
         Item Ped.: 10, 20"
    );
}

/// NT 008 v1.03, item 2.4.5: os campos das informacoes complementares saem por completo e o `xInfComp` e' o que
/// abrevia, tanto no limite de caracteres quanto no de linhas da pagina.
#[test]
fn inf_cont_abrevia_primeiro() {
    let longo = "MMMMMMM ".repeat(600);
    let d = rtc_com(&[(
        "<xInfComp>Pagamento em 30 dias</xInfComp>",
        &format!("<xInfComp>{}</xInfComp>", longo.trim_end()),
    )]);
    let fim = "| Inf. Obra - Cód. Obra: OBRA-77 | Núm. Ped.: PED-9 | Item Ped.: 10, 20 | Totais aproximados dos Tributos";
    let texto = d["complementares"]["texto"].as_str().expect("texto");
    assert!(texto.starts_with("Inf. Cont.: MMMMMMM MMMMMMM"), "{texto}");
    assert!(texto.contains(&format!("... {fim}")), "{texto}");
    let linhas: Vec<&str> = d["leiaute"]["complementares_linhas"]
        .as_array()
        .expect("linhas")
        .iter()
        .map(|v| v.as_str().expect("linha"))
        .collect();
    let junto = linhas.join(" ");
    assert!(junto.contains("Item Ped.: 10, 20"), "{junto}");
    assert!(junto.contains("Municipais: R$ 19,00;"), "{junto}");
    // letra larga: os ~2000 caracteres passam das linhas da pagina e o leiaute abrevia o xInfComp de novo, sem
    // cortar o resto
    assert!(
        junto.matches("MMMMMMM").count() < texto.matches("MMMMMMM").count(),
        "{} linhas: {junto}",
        linhas.len()
    );
    assert!(junto.contains("..."), "{junto}");
}

/// NT 009 v1.01, item 2.16: no leiaute novo CST e cClassTrib ficam direto em `IBSCBS/valores/trib` e o `gIBSCBS`
/// passa a opcional (XSD `TCRTCInfoTribIBSCBS`); no de producao ficam em `trib/gIBSCBS`. O DANFSe le os dois, com ou
/// sem prefixo de namespace.
#[test]
fn cst_e_cclasstrib_nos_dois_leiautes() {
    let producao = xml_do_caso("rtc_2027_completa");
    let antigo = "<trib><gIBSCBS><CST>200</CST><cClassTrib>200001</cClassTrib></gIBSCBS></trib>";
    assert!(
        producao.contains(antigo),
        "caso base no leiaute de producao"
    );
    let nt009 = producao.replace(
        antigo,
        "<trib><CST>200</CST><cClassTrib>200001</cClassTrib></trib>",
    );
    let nt009_com_grupo = producao.replace(
        antigo,
        "<trib><CST>200</CST><cClassTrib>200001</cClassTrib><gIBSCBS></gIBSCBS></trib>",
    );
    let prefixado = regex::Regex::new(r"<(/?)([A-Za-z])")
        .expect("regex")
        .replace_all(&nt009, "<${1}ns2:$2")
        .replace("xmlns=", "xmlns:ns2=");
    assert!(
        prefixado.contains("<ns2:CST>200</ns2:CST>"),
        "prefixo aplicado"
    );
    for (nome, xml) in [
        ("producao", producao.as_str()),
        ("nt009", nt009.as_str()),
        ("nt009 com gIBSCBS", nt009_com_grupo.as_str()),
        ("nt009 com ns2", prefixado.as_str()),
    ] {
        let d = danfse::dados(xml, &Opcoes::default()).unwrap_or_else(|e| panic!("{nome}: {e}"));
        assert_eq!(d["ibscbs"]["cst_cclasstrib"], "200 / 200001", "{nome}");
    }
}

/// NT 009 v1.01, item 2.2: o `finNFSe` sai do `IBSCBS` e vai para o `infDPS`, e 1 e 2 passam a ser as notas de
/// credito e de debito.
#[test]
fn finalidade_nos_dois_leiautes() {
    let producao = xml_do_caso("pis_retido_dest_tomador_cancelada");
    assert!(
        producao.contains("<IBSCBS><finNFSe>1</finNFSe>"),
        "caso base no leiaute de producao"
    );
    let d = danfse::dados(&producao, &Opcoes::default()).expect("producao");
    assert_eq!(d["acesso"]["finalidade"], "NFS-e de substituição");
    for (fin, texto) in [
        ("0", "NFS-e regular"),
        ("1", "NFS-e de crédito"),
        ("2", "NFS-e de débito"),
    ] {
        let x = producao
            .replace("<IBSCBS><finNFSe>1</finNFSe>", "<IBSCBS>")
            .replace("<dCompet>", &format!("<finNFSe>{fin}</finNFSe><dCompet>"));
        let d = danfse::dados(&x, &Opcoes::default()).expect("nt009");
        assert_eq!(d["acesso"]["finalidade"], texto, "nt009 finNFSe {fin}");
    }
}

/// "Total Deducoes/Reducoes" do ISSQN e "Exclusoes" do IBS/CBS. Producao: `vDR` ou, por percentual/documentos, o
/// `vCalcDR`; a base do IBS/CBS (XSD de producao, `TCRTCValoresIBSCBS/vBC`) nao desconta o `vCalcDR`. nt009 (NT 009
/// v1.01, item 2.3): `vBC = vServ - descIncond - (vAjusteBCISSQN + vCalcAjusteBCISSQN) - BM` e o `vCalcReeRepRes`
/// passa a `vCalcAjusteBCIBSCBS` (ou `vCalcAjusteBCLocImoveis`, item 99.03).
#[test]
fn deducoes_e_exclusoes_nos_dois_leiautes() {
    let base = xml_do_caso("minima");
    let serv = "</vServPrest>";
    let vinf = "<valores><vBC>";
    let trib = "<IBSCBS><finNFSe>0</finNFSe><indFinal>0</indFinal><cIndOp>030101</cIndOp><indDest>0</indDest>\
                <valores><trib><gIBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib></gIBSCBS></trib></valores>\
                </IBSCBS></infDPS>";
    assert!(
        base.contains(serv) && base.contains(vinf) && base.contains("</infDPS>"),
        "caso base"
    );
    let com_ibscbs = |ib_valores: &str| {
        base.replace("</infDPS>", trib).replace(
            "</valores><DPS",
            &format!(
                "</valores><IBSCBS><cLocalidadeIncid>1400159</cLocalidadeIncid><valores><vBC>1.00</vBC>{ib_valores}\
                 <uf><pIBSUF>0.10</pIBSUF><pAliqEfetUF>0.10</pAliqEfetUF></uf><mun><pIBSMun>0.00</pIBSMun>\
                 <pAliqEfetMun>0.00</pAliqEfetMun></mun><fed><pCBS>0.90</pCBS><pAliqEfetCBS>0.90</pAliqEfetCBS></fed>\
                 </valores></IBSCBS><DPS"
            ),
        )
    };
    let casos = [
        // (nome, DPS depois do vServPrest, NFS-e valores antes do vBC, IBSCBS/valores, deducoes, exclusoes)
        (
            "producao vDR",
            "<vDedRed><vDR>3.00</vDR></vDedRed>",
            "",
            "",
            "R$ 3,00",
            "R$ 0,62",
        ),
        (
            "producao pDR",
            "<vDedRed><pDR>10.00</pDR></vDedRed>",
            "<vCalcDR>1.25</vCalcDR>",
            "",
            "R$ 1,25",
            "R$ 0,62",
        ),
        (
            "producao reembolso",
            "",
            "",
            "<vCalcReeRepRes>2.00</vCalcReeRepRes>",
            "-",
            "R$ 2,62",
        ),
        (
            "nt009 valor e documentos",
            "<vAjusteBC><vAjusteBCISSQN>3.00</vAjusteBCISSQN></vAjusteBC>",
            "<vCalcAjusteBCISSQN>1.50</vCalcAjusteBCISSQN>",
            "<vCalcAjusteBCIBSCBS>2.00</vCalcAjusteBCIBSCBS>",
            "R$ 4,50",
            "R$ 2,62",
        ),
        (
            "nt009 so' calculado",
            "",
            "<vCalcAjusteBCISSQN>1.50</vCalcAjusteBCISSQN>",
            "",
            "R$ 1,50",
            "R$ 0,62",
        ),
        (
            "nt009 imovel",
            "",
            "",
            "<vCalcAjusteBCLocImoveis>4.00</vCalcAjusteBCLocImoveis>",
            "-",
            "R$ 4,62",
        ),
    ];
    for (nome, dps, nfse, ib, deducoes, exclusoes) in casos {
        let x = com_ibscbs(ib)
            .replace(serv, &format!("{serv}{dps}"))
            .replacen(vinf, &format!("<valores>{nfse}<vBC>"), 1);
        let d = danfse::dados(&x, &Opcoes::default()).unwrap_or_else(|e| panic!("{nome}: {e}"));
        assert_eq!(d["municipal"]["deducoes"], deducoes, "{nome}");
        assert_eq!(d["ibscbs"]["exclusoes"], exclusoes, "{nome}");
    }
}

/// `ambGer` (XSD `TSAmbGeradorNFSe`): 1 Prefeitura, 2 Sistema Nacional da NFS-e. Producao ou homologacao e' o `tpAmb`,
/// que ja' sai em "Tipo de Ambiente".
#[test]
fn ambiente_gerador_e_a_descricao_do_leiaute() {
    let xml = xml_do_caso("minima");
    assert!(xml.contains("<ambGer>2</ambGer>"), "caso base");
    for (amb, texto) in [
        ("1", "Prefeitura"),
        ("2", "Sistema Nacional da NFS-e"),
        ("9", "-"),
    ] {
        let x = xml.replace("<ambGer>2</ambGer>", &format!("<ambGer>{amb}</ambGer>"));
        let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
        assert_eq!(d["cabecalho"]["ambiente_gerador"], texto, "ambGer {amb}");
    }
}

/// `regApTribSN` (XSD `TSRegimeApuracaoSimpNac`) tem 3 opcoes.
#[test]
fn regime_de_apuracao_do_simples_com_as_tres_opcoes() {
    let xml = xml_do_caso("rtc_2027_completa");
    assert!(xml.contains("<regApTribSN>1</regApTribSN>"), "caso base");
    let x = xml.replace(
        "<regApTribSN>1</regApTribSN>",
        "<regApTribSN>3</regApTribSN>",
    );
    let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
    assert_eq!(
        d["partes"]["prestador"]["regime_sn"],
        "3 - Regime de apuração dos tributos federais e municipal por fora do SN conforme respectivas legislações \
         federal e municipal de cada tributo"
    );
}

/// NT 008 v1.02, item 2.4.5, BENEFICIO MUNICIPAL: a descricao das 4 opcoes, sem os marcadores do leiaute
/// (`'ppBM'`, `'vInfoBM'`, `'aliqDifBM'`); o valor tem campo proprio (CALCULO DO BM).
#[test]
fn beneficio_municipal_sem_os_marcadores_do_leiaute() {
    let xml = xml_do_caso("minima");
    let vinf = "<valores><vBC>";
    assert!(xml.contains(vinf), "caso base");
    for (tp, texto) in [
        ("1", "Isenção"),
        ("2", "Redução da BC em percentual"),
        ("3", "Redução da BC em valor"),
        ("4", "Alíquota diferenciada"),
    ] {
        let x = xml.replacen(vinf, &format!("<valores><tpBM>{tp}</tpBM><vBC>"), 1);
        let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
        assert_eq!(d["municipal"]["beneficio"], texto, "tpBM {tp}");
    }
}

/// NT 008 v1.02, item 2.4.5, INFORMACOES COMPLEMENTARES: "Inf. A. T. Mun.:" vem do `xOutInf` de `NFSe/infNFSe` (o
/// unico lugar do leiaute onde ele existe, `TCInfNFSe`).
#[test]
fn informacao_da_administracao_municipal_vem_da_nfse() {
    let xml = xml_do_caso("minima");
    let x = xml.replacen(
        "</valores><DPS",
        "</valores><xOutInf>USO DA PREFEITURA 123</xOutInf><DPS",
        1,
    );
    let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
    let t = d["complementares"]["texto"].as_str().expect("texto");
    assert!(
        t.starts_with("Inf. A. T. Mun.: USO DA PREFEITURA 123 | "),
        "{t}"
    );
}

/// NT 008 v1.02, item 2.4.5: o bloco PRESTADOR / FORNECEDOR vem de `infDPS/prest`. Quem emite pela pessoa do tomador
/// ou do intermediario (`tpEmit` 2 ou 3) fica em `emit`; o prestador so' existe no `prest`. NIF sem mascara e endereco
/// do exterior com cidade e codigo postal.
#[test]
fn prestador_vem_do_prest_quando_quem_emite_e_outro() {
    let xml = xml_do_caso("minima");
    let prest_antes = "<prest><CNPJ>11222333000181</CNPJ><IM>4455</IM>";
    assert!(
        xml.contains(prest_antes) && xml.contains("<tpEmit>1</tpEmit>"),
        "caso base"
    );
    let prest_ext = "<prest><NIF>DE123456789</NIF><xNome>FOREIGN SUPPLIER GMBH</xNome><end><endExt><cPais>DE</cPais>\
                     <cEndPost>10115</cEndPost><xCidade>Berlin</xCidade><xEstProvReg>Berlin</xEstProvReg></endExt>\
                     <xLgr>INVALIDENSTRASSE</xLgr><nro>10</nro><xBairro>Mitte</xBairro></end>\
                     <email>billing@supplier.example</email>";
    for tp in ["2", "3"] {
        let x = xml
            .replace("<tpEmit>1</tpEmit>", &format!("<tpEmit>{tp}</tpEmit>"))
            .replace(prest_antes, prest_ext);
        let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
        let p = &d["partes"]["prestador"];
        assert_eq!(p["nome"], "FOREIGN SUPPLIER GMBH", "tpEmit {tp}");
        assert_eq!(p["documento"], "DE123456789", "tpEmit {tp}");
        assert_eq!(p["municipio_uf"], "Berlin", "tpEmit {tp}");
        assert_eq!(p["ibge_cep"], "10115", "tpEmit {tp}");
        assert_eq!(p["endereco"], "INVALIDENSTRASSE, 10, Mitte", "tpEmit {tp}");
        assert_eq!(p["email"], "billing@supplier.example", "tpEmit {tp}");
        assert_eq!(
            p["simples_nacional"], "1 - Não Optante",
            "tpEmit {tp}: regTrib do prest"
        );
    }
    // tpEmit 1: o prest da DPS so' traz o documento; o bloco continua vindo do emitente
    let d = danfse::dados(&xml, &Opcoes::default()).expect("dados");
    assert_eq!(d["partes"]["prestador"]["nome"], "OFICINA DE TESTE LTDA");
}

/// NIF de 11 ou 14 caracteres nao e' CPF nem CNPJ: sai como esta. Codigo postal do exterior com 8 caracteres nao e' CEP.
#[test]
fn nif_e_codigo_postal_do_exterior_sem_mascara() {
    let xml = xml_do_caso("minima");
    let toma = "<toma><CNPJ>33444555000172</CNPJ><xNome>CLIENTE EXEMPLO SA</xNome><end><endNac><cMun>3503208</cMun>\
                <CEP>05422030</CEP></endNac>";
    assert!(xml.contains(toma), "caso base");
    for (nif, postal) in [("12345678901", "AB12 3CD"), ("ABCDEFGHIJKLMN", "12345678")] {
        let x = xml.replace(
            toma,
            &format!(
                "<toma><NIF>{nif}</NIF><xNome>CLIENTE EXTERIOR</xNome><end><endExt><cPais>GB</cPais>\
                 <cEndPost>{postal}</cEndPost><xCidade>London</xCidade><xEstProvReg>London</xEstProvReg></endExt>"
            ),
        );
        let d = danfse::dados(&x, &Opcoes::default()).expect("dados");
        let t = &d["partes"]["tomador"];
        assert_eq!(t["documento"], nif);
        assert_eq!(t["ibge_cep"], postal);
        assert_eq!(t["municipio_uf"], "London");
    }
}

#[test]
fn municipio_resolvido_por_quem_chama() {
    let c = &golden()["casos"][0];
    let f = |ibge: &str| (ibge == "3503208").then(|| ("Araraquara".to_string(), "SP".to_string()));
    let d = danfse::dados(
        texto(c, "xml"),
        &Opcoes {
            municipio: Some(&f),
            ..Opcoes::default()
        },
    )
    .expect("dados");
    assert_eq!(d["partes"]["tomador"]["municipio_uf"], "Araraquara / SP");
}

#[test]
fn qr_e_a_consulta_publica() {
    let c = &golden()["casos"][1];
    let d = danfse::dados(texto(c, "xml"), &Opcoes::default()).expect("dados");
    assert_eq!(
        texto(&d["qr"], "texto"),
        format!("{}{}", danfse::CONSULTA, texto(&d["acesso"], "chave"))
    );
    assert!(d["qr"]["n"].as_u64().expect("n") >= 25);
}

#[test]
fn situacao_desconhecida_e_recusada() {
    assert_eq!(
        "anulada".parse::<Situacao>(),
        Err(ErroDanfse::Situacao("anulada".into()))
    );
    assert_eq!("cancelada".parse::<Situacao>(), Ok(Situacao::Cancelada));
}

// ---------------------------------------------------------------- DANFSe Especial

/// O caso base trocado para um novo fato gerador (NT 007, item 3.a): cTribNac 99.03.01, sem codigo municipal, com a
/// descricao da NBS e o que vier em `grupos` logo depois do `cIndOp`.
fn especial_com(ctrib: &str, grupos: &str, trocas: &[(&str, &str)]) -> serde_json::Value {
    let mut t: Vec<(&str, String)> = vec![
        (
            "<cTribNac>140101</cTribNac><cTribMun>001</cTribMun>",
            format!("<cTribNac>{ctrib}</cTribNac>"),
        ),
        (
            "<xTribMun>Manutenção de ar condicionado</xTribMun>",
            "<xNBS>Serviços de aluguel de imóveis residenciais próprios</xNBS>".into(),
        ),
        (
            "<xTribNac>Manutenção e reparação de máquinas</xTribNac>",
            "<xTribNac>Locação de Bens Imóveis</xTribNac>".into(),
        ),
        (
            "<cIndOp>100301</cIndOp>",
            format!("<cIndOp>100301</cIndOp>{grupos}"),
        ),
        ("<obra><cObra>OBRA-77</cObra></obra>", String::new()),
    ];
    t.extend(trocas.iter().map(|(a, b)| (*a, (*b).to_string())));
    let t: Vec<(&str, &str)> = t.iter().map(|(a, b)| (*a, b.as_str())).collect();
    rtc_com(&t)
}

const IMOVEL: &str = "<imovel><cMun>3170206</cMun><gLocacao><pCopropriedade>50.00</pCopropriedade>\
    <vTotOper>2400.00</vTotOper><vDescIncondTot>100.00</vDescIncondTot><dVencOrig>2027-03-05</dVencOrig></gLocacao>\
    <gUnidImob><inscImobFisc>IMOB-2</inscImobFisc><cCIB>12345678901234567890</cCIB></gUnidImob>\
    <gUnidImob><end><CEP>38400100</CEP><xLgr>RUA DAS FLORES</xLgr><nro>45</nro><xBairro>CENTRO</xBairro></end>\
    </gUnidImob></imovel>";

fn unidades(n: usize) -> String {
    format!(
        "<imovel><cMun>3170206</cMun>{}</imovel>",
        (1..=n)
            .map(|i| format!("<gUnidImob><cCIB>CIB-{i}</cCIB></gUnidImob>"))
            .collect::<String>()
    )
}

fn condominio(cob: usize, desc: usize) -> String {
    let c: String = (1..=cob)
        .map(|i| format!("<gCobranca><tpCobranca>0{}</tpCobranca><vCobranca>{i}00.00</vCobranca></gCobranca>", 1 + i % 5))
        .collect();
    let d: String = (1..=desc)
        .map(|i| format!("<gDesconto><tpDesconto>1</tpDesconto><xTpDesconto>Pontualidade {i}</xTpDesconto><vDesconto>1.00</vDesconto></gDesconto>"))
        .collect();
    format!("<condominios><dVencOrig>2027-03-10</dVencOrig>{c}{d}</condominios>")
}

fn textos(d: &serde_json::Value) -> Vec<String> {
    d["pagina"]
        .as_array()
        .expect("pagina")
        .iter()
        .filter_map(|o| o["txt"].as_str().map(str::to_string))
        .collect()
}

/// NT 007, item 3.a, e NT 008 v1.03, secao 3: os novos fatos geradores (99.02.01, 99.03.01 a 99.03.05, 99.04.01 e o
/// 99.05.01 dos condominios) saem no DANFSe Especial; o 99.01.01, que ja' existia, e os demais codigos no Padrao.
#[test]
fn especial_so_nos_novos_fatos_geradores() {
    for c in ["990201", "990301", "990305", "990401", "990501"] {
        assert_eq!(especial_com(c, "", &[])["especial"], true, "{c}");
    }
    for c in ["990101", "140101", "9903"] {
        let d = especial_com(c, "", &[]);
        assert_eq!(d["especial"], false, "{c}");
        assert!(d.get("objeto").is_none(), "{c}");
        assert!(tem_texto(&d, "DANFSe v2.1"), "{c}");
    }
    assert_eq!(rtc_com(&[])["especial"], false);
}

/// NT 008 v1.03, itens 3.1, 3.1.1 e 3.4 (Anexo II): cabecalho "DANFSe Especial v1.0" com "Operacao Nao Sujeita ao
/// ISSQN" e o tipo de ambiente; Fornecedor e Adquirente sem Indicador Municipal; "Operacao / Fornecimento" so' com o
/// codigo nacional e as descricoes do codigo e da NBS; sem bloco do ISSQN nem a frase dele; totais da operacao.
#[test]
fn cabecalho_partes_e_operacao_do_especial() {
    let d = especial_com("990301", IMOVEL, &[]);
    let t = textos(&d);
    for x in [
        "DANFSe Especial v1.0",
        "Operação Não Sujeita ao ISSQN",
        "Tipo de Ambiente: Produção",
        "FORNECEDOR",
        "ADQUIRENTE",
        "OPERAÇÃO / FORNECIMENTO",
        "Código de Tributação Nacional",
        "99.03.01",
        "Local da Operação / Sigla UF / País",
        "Locação de Bens Imóveis",
        "Serviços de aluguel de imóveis residenciais próprios",
        "Descrição da Operação",
        "VALOR DA OPER. / FORNECIMENTO",
        "Total das Retenções Federais",
    ] {
        assert!(t.iter().any(|y| y == x), "falta `{x}`");
    }
    for x in [
        "DANFSe v2.1",
        "Indicador Municipal (Inscrição)",
        "SERVIÇO PRESTADO",
        "TRIBUTAÇÃO MUNICIPAL (ISSQN)",
        "Ambiente Gerador: Sistema Nacional da NFS-e",
        "Município: Uberlândia / MG",
    ] {
        assert!(!t.iter().any(|y| y == x), "sobra `{x}`");
    }
    assert!(!t.iter().any(|y| y.contains("NÃO SUJEITA AO ISSQN")));
    assert_eq!(d["municipal"]["visivel"], false);
    assert_eq!(d["partes"]["prestador"]["titulo"], "FORNECEDOR");
    assert_eq!(d["partes"]["prestador"]["im"], "");
    assert_eq!(d["servico"]["codigo_trib"], "99.03.01");
    // com codigo municipal no XML, o Especial segue so' com o nacional (item 3.1.1)
    let d2 = especial_com(
        "990301",
        IMOVEL,
        &[(
            "<cTribNac>990301</cTribNac>",
            "<cTribNac>990301</cTribNac><cTribMun>001</cTribMun>",
        )],
    );
    assert_eq!(d2["servico"]["codigo_trib"], "99.03.01");
    // o imovel tem bloco proprio: nao se repete nas informacoes complementares
    assert_eq!(
        d["complementares"]["resto"],
        "Núm. Ped.: PED-9 | Item Ped.: 10, 20"
    );
}

/// NT 008 v1.03, item 3.1.2 e 3.4.1: municipio, vencimento, copropriedade e valores do `gLocacao`, um CIB ou endereco
/// por unidade e a inscricao imobiliaria; o bloco ocupa o lugar do ISSQN (15,10 a 17,05 no Anexo II).
#[test]
fn imoveis_objeto_da_operacao() {
    let d = especial_com("990301", IMOVEL, &[]);
    let im = &d["objeto"]["imovel"];
    assert_eq!(im["municipio"], "3170206 / UBERLÂNDIA / MG");
    assert_eq!(im["vencimento"], "05/03/2027");
    assert_eq!(im["copropriedade"], "50,00%");
    assert_eq!(im["valor_operacao"], "R$ 2.400,00");
    assert_eq!(im["desconto_incond"], "R$ 100,00");
    assert_eq!(im["desconto_cond"], "-");
    assert_eq!(im["unidades"][0]["local"], "12345678901234567890");
    assert_eq!(im["unidades"][0]["inscricao"], "IMOB-2");
    assert_eq!(
        im["unidades"][1]["local"],
        "RUA DAS FLORES, 45, CENTRO, CEP 38.400-100"
    );
    assert_eq!(im["unidades"][1]["inscricao"], "-");
    let l = &d["leiaute"];
    assert_eq!(l["objeto"]["imovel"], l["municipal"]);
    // 3 linhas de 0,65 e a 2a unidade numa linha de texto a mais
    let alt = num(&l["federal"]) - num(&l["objeto"]["imovel"]);
    assert!(
        (alt - (1.95 + 7.0 * 1.2 / (72.0 / 2.54))).abs() < 1e-3,
        "{alt}"
    );
    let t = textos(&d);
    for x in [
        "IMÓVEIS OBJETO DA OPERAÇÃO",
        "Percentual de Copropriedade",
        "CIB(s) / Endereço(s)",
        "Inscrição(ões) Imobiliária(s)",
        "RUA DAS FLORES, 45, CENTRO, CEP 38.400-100",
    ] {
        assert!(t.iter().any(|y| y == x), "falta `{x}`");
    }
    assert!(!t.iter().any(|y| y == "BENS MÓVEIS OBJETO DA OPERAÇÃO"));
    assert!(!t.iter().any(|y| y == "OPERAÇÕES DE CONDOMÍNIOS"));

    // sem gLocacao (condominio, exemplo b do item 3.4.1.1) a linha da copropriedade some; sem imovel, o bloco todo
    let d = especial_com("990501", &unidades(1), &[]);
    let alt = num(&d["leiaute"]["federal"]) - num(&d["leiaute"]["objeto"]["imovel"]);
    assert!((alt - 1.30).abs() < 1e-6, "{alt}");
    assert!(!tem_texto(&d, "Percentual de Copropriedade"));
    let d = especial_com("990201", "", &[]);
    assert_eq!(d["objeto"]["imovel"]["visivel"], false);
    assert_eq!(d["leiaute"]["federal"], d["leiaute"]["municipal"]);
}

/// NT 008 v1.03, item 3.4.1, INFORMACOES COMPLEMENTARES do Especial: so' Inf. Cont.; NFS-e Subst.; Doc. Ref.;
/// Doc. Tec.; Num. Ped.; Item Ped. (sem obra, evento, inscricao imobiliaria nem informacao da administracao
/// municipal, que o Padrao do item 2.4.5 tem).
#[test]
fn complementares_do_especial_so_com_os_campos_da_secao_3() {
    let extras: [(&str, &str); 3] = [
        (
            "</cServ>",
            "</cServ><obra><cObra>OBRA-9</cObra></obra><atvEvento><idAtvEvt>EVT-5</idAtvEvt></atvEvento>",
        ),
        (
            "<xPed>PED-9</xPed>",
            "<idDocTec>TEC-2</idDocTec><docRef>REF-1</docRef><xPed>PED-9</xPed>",
        ),
        (
            "</valores><IBSCBS><cLocalidadeIncid>",
            "</valores><xOutInf>USO DA PREFEITURA 123</xOutInf><IBSCBS><cLocalidadeIncid>",
        ),
    ];
    let texto = |d: &serde_json::Value| {
        d["complementares"]["texto"]
            .as_str()
            .expect("texto")
            .to_string()
    };
    let t = texto(&especial_com("990301", IMOVEL, &extras));
    let mut pos = 0;
    for x in [
        "Inf. Cont.: Pagamento em 30 dias",
        "Doc. Ref.: REF-1",
        "Doc. Tec.: TEC-2",
        "Núm. Ped.: PED-9",
        "Item Ped.: 10, 20",
    ] {
        let i = t[pos..]
            .find(x)
            .unwrap_or_else(|| panic!("falta `{x}` em ordem: {t}"));
        pos += i + x.len();
    }
    for x in [
        "Inf. Obra",
        "Cod. Evt.",
        "Inf. A. T. Mun.",
        "Insc. Imob.",
        "Inf. Imóvel",
    ] {
        assert!(!t.contains(x), "`{x}` no Especial: {t}");
    }
    // o Padrao segue com eles
    let p = texto(&rtc_com(&extras));
    for x in [
        "Inf. Obra - Cód. Obra: OBRA-9",
        "Cod. Evt.: EVT-5",
        "Inf. A. T. Mun.: USO DA PREFEITURA 123",
    ] {
        assert!(p.contains(x), "falta `{x}` no Padrao: {p}");
    }
}

/// NT 008 v1.03, item 3.4.1, notas 5 e 6: ate' 5 unidades/cobrancas/descontos e 10 bens moveis, um por linha; acima
/// disso os primeiros e "(...)".
#[test]
fn listas_do_especial_com_o_limite_da_nota() {
    let d = especial_com("990301", &unidades(7), &[]);
    let im = &d["objeto"]["imovel"];
    assert_eq!(im["unidades"].as_array().expect("unidades").len(), 5);
    assert_eq!(im["mais"], true);
    let t = textos(&d);
    assert!(t.iter().any(|y| y == "CIB-5"));
    assert!(!t.iter().any(|y| y == "CIB-6"));
    assert_eq!(
        t.iter().filter(|y| *y == "(...)").count(),
        2,
        "CIB e inscricao"
    );
    let alt = num(&d["leiaute"]["federal"]) - num(&d["leiaute"]["objeto"]["imovel"]);
    assert!(
        (alt - (1.30 + 5.0 * 7.0 * 1.2 / (72.0 / 2.54))).abs() < 1e-3,
        "{alt}"
    );

    // exatamente 5: todos, sem "(...)"
    let d = especial_com("990301", &unidades(5), &[]);
    assert_eq!(d["objeto"]["imovel"]["mais"], false);
    assert!(!tem_texto(&d, "(...)"));
    assert!(tem_texto(&d, "CIB-5"));

    let bens: String = (1..=12)
        .map(|i| format!("<bensMoveis><cNCMBemMovel>84295190</cNCMBemMovel><xNCMBemMovel>Escavadeira {i}</xNCMBemMovel><qtdNCMBemMovel>{i}</qtdNCMBemMovel></bensMoveis>"))
        .collect();
    let d = especial_com("990401", &bens, &[]);
    let bm = &d["objeto"]["bens"];
    assert_eq!(bm["itens"].as_array().expect("itens").len(), 10);
    assert_eq!(bm["itens"][0]["ncm"], "8429.51.90");
    assert_eq!(bm["mais"], true);
    let t = textos(&d);
    assert!(t.iter().any(|y| y == "BENS MÓVEIS OBJETO DA OPERAÇÃO"));
    assert!(t.iter().any(|y| y == "Escavadeira 10"));
    assert!(!t.iter().any(|y| y == "Escavadeira 11"));
    assert_eq!(d["leiaute"]["objeto"]["itens"], 10);

    let d = especial_com("990501", &condominio(2, 1), &[]);
    let cd = &d["objeto"]["condominio"];
    assert_eq!(cd["vencimento"], "10/03/2027");
    assert_eq!(cd["cobrancas"][0]["tipo"], "Condomínio Privativo");
    assert_eq!(cd["cobrancas"][0]["descricao"], "-");
    assert_eq!(cd["cobrancas"][1]["valor"], "R$ 200,00");
    assert_eq!(cd["descontos"][0]["tipo"], "Desconto Incondicionado");
    assert_eq!(cd["descontos"][0]["descricao"], "Pontualidade 1");
    let alt = num(&d["leiaute"]["federal"]) - num(&d["leiaute"]["objeto"]["condominio"]);
    assert!(
        (alt - (1.94 + 7.0 * 1.2 / (72.0 / 2.54))).abs() < 1e-3,
        "{alt}"
    );
    for x in [
        "OPERAÇÕES DE CONDOMÍNIOS",
        "Tipo(s) de Cobrança",
        "Valor do(s) Desconto(s)",
        "Pontualidade 1",
    ] {
        assert!(tem_texto(&d, x), "falta `{x}`");
    }
    // sem desconto, a linha dele some
    let d = especial_com("990501", &condominio(1, 0), &[]);
    let alt = num(&d["leiaute"]["federal"]) - num(&d["leiaute"]["objeto"]["condominio"]);
    assert!((alt - 1.30).abs() < 1e-6, "{alt}");
    assert!(!tem_texto(&d, "Tipo(s) de Desconto"));
}

/// Imovel com 5+ unidades, condominio com 20 cobrancas e 10 descontos e o bloco do Simples: a pagina nao comporta tudo,
/// e cada lista mostra menos registros (e "(...)"); as informacoes complementares saem inteiras, com a linha da Lei
/// 12.741, antes do canhoto.
#[test]
fn especial_cheio_cabe_na_pagina() {
    let d = especial_com(
        "990501",
        &format!("{}{}", unidades(9), condominio(20, 10)),
        &[],
    );
    let l = &d["leiaute"];
    let passo = 6.5 * 1.2 / (72.0 / 2.54);
    let topo = num(&l["complementares"]) + num(&l["desloc"]) + 0.41;
    let linhas = l["complementares_linhas"].as_array().expect("linhas");
    assert!(
        topo + linhas.len() as f64 * passo + 0.10 <= 28.14 + 1e-9,
        "{topo} {l}"
    );
    let compl: Vec<&str> = linhas
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    assert!(compl.iter().all(|x| !x.ends_with("...")), "{compl:?}");
    assert!(compl.join(" ").contains("Item Ped.: 10, 20"), "{compl:?}");
    assert!(
        compl.join(" ").ends_with("Municipais: R$ 19,00;"),
        "{compl:?}"
    );
    let o = &l["objeto"];
    assert!(num(&o["unidades"]) + num(&o["cobrancas"]) + num(&o["descontos"]) < 15.0);
    for k in ["unidades", "cobrancas", "descontos"] {
        assert!(num(&o[k]) >= 1.0, "{k}");
    }
    assert!(
        textos(&d).iter().filter(|y| *y == "(...)").count() >= 6,
        "(...) em cada coluna cortada"
    );
}

/// Listas no limite da nota (5 e 10, sem excedente no XML), todos os grupos e as 2 linhas do Simples: a pagina corta
/// registros mesmo sem excedente, cada lista cortada ganha "(...)" dentro do proprio bloco e nenhuma fica sem registro.
#[test]
fn especial_apertado_corta_e_marca_dentro_do_bloco() {
    let bens: String = (1..=10)
        .map(|i| format!("<bensMoveis><cNCMBemMovel>84295190</cNCMBemMovel><xNCMBemMovel>Bem {i}</xNCMBemMovel><qtdNCMBemMovel>1</qtdNCMBemMovel></bensMoveis>"))
        .collect();
    let imovel = IMOVEL.replace(
        "</imovel>",
        &(3..=5)
            .map(|i| format!("<gUnidImob><cCIB>CIB-{i}</cCIB></gUnidImob>"))
            .collect::<String>(),
    ) + "</imovel>";
    let d = especial_com(
        "990501",
        &format!("{imovel}{bens}{}", condominio(5, 5)),
        &[(
            "<vTotNF>8775.66</vTotNF>",
            "<vTotNF>8775.66</vTotNF><gTribSN><pIBSSN>1.50</pIBSSN><vIBSSN>13.97</vIBSSN></gTribSN>",
        )],
    );
    let o = &d["objeto"];
    assert_eq!(o["imovel"]["unidades"].as_array().expect("u").len(), 5);
    assert_eq!(o["imovel"]["mais"], false);
    assert_eq!(o["condominio"]["mais_cobrancas"], false);
    let lo = &d["leiaute"]["objeto"];
    for k in ["unidades", "itens", "cobrancas", "descontos"] {
        assert!(num(&lo[k]) >= 1.0, "{k} {lo}");
    }
    assert!(
        num(&lo["unidades"]) + num(&lo["itens"]) + num(&lo["cobrancas"]) + num(&lo["descontos"])
            < 25.0,
        "cortou: {lo}"
    );
    let ops = d["pagina"].as_array().expect("pagina");
    let y_de = |t: &str| {
        ops.iter()
            .filter(|o| o["txt"] == t)
            .map(|o| num(&o["y"]))
            .collect::<Vec<f64>>()
    };
    let mut titulos: Vec<f64> = [
        "IMÓVEIS OBJETO DA OPERAÇÃO",
        "BENS MÓVEIS OBJETO DA OPERAÇÃO",
        "OPERAÇÕES DE CONDOMÍNIOS",
        "TRIBUTAÇÃO FEDERAL (EXCETO CBS)",
    ]
    .iter()
    .map(|t| y_de(t)[0])
    .collect();
    titulos.sort_by(f64::total_cmp);
    let marcas = y_de("(...)");
    assert!(!marcas.is_empty(), "lista cortada sem (...)");
    // a linha "(...)" conta na altura do bloco: fica longe do titulo do bloco seguinte
    for y in &marcas {
        let prox = titulos.iter().find(|t| *t > y).expect("bloco seguinte");
        assert!(
            *y < prox - 0.15,
            "(...) em {y} encosta no bloco seguinte ({prox})"
        );
    }
}

// ---------------------------------------------------------------- PDF

/// Os fluxos do PDF, descomprimidos quando sao zlib; o resto fica como esta.
fn fluxos(pdf: &[u8]) -> Vec<Vec<u8>> {
    let mut saida = Vec::new();
    let mut i = 0;
    while let Some(p) = find(&pdf[i..], b"stream") {
        let ini = i + p + b"stream".len();
        let ini = if pdf[ini..].starts_with(b"\r\n") {
            ini + 2
        } else if pdf[ini..].starts_with(b"\n") {
            ini + 1
        } else {
            i = ini;
            continue;
        };
        let Some(fim) = find(&pdf[ini..], b"endstream") else {
            break;
        };
        let bruto = &pdf[ini..ini + fim];
        let mut aberto = Vec::new();
        if ZlibDecoder::new(bruto).read_to_end(&mut aberto).is_ok() {
            saida.push(aberto);
        } else {
            saida.push(bruto.to_vec());
        }
        i = ini + fim + b"endstream".len();
    }
    saida
}

fn find(palheiro: &[u8], agulha: &[u8]) -> Option<usize> {
    palheiro.windows(agulha.len()).position(|w| w == agulha)
}

fn contem(pdf: &[u8], agulha: &[u8]) -> bool {
    find(pdf, agulha).is_some() || fluxos(pdf).iter().any(|f| find(f, agulha).is_some())
}

/// O PDF sem o corpo dos fluxos (binarios compactados): so' dicionarios, metadados e estrutura.
fn sem_fluxos(pdf: &[u8]) -> String {
    let mut resto = pdf;
    let mut saida = Vec::new();
    while let Some(i) = find(
        resto, b"stream
",
    ) {
        saida.extend_from_slice(&resto[..i]);
        let Some(fim) = find(&resto[i..], b"endstream") else {
            break;
        };
        resto = &resto[i + fim + b"endstream".len()..];
    }
    saida.extend_from_slice(resto);
    String::from_utf8_lossy(&saida).into_owned()
}

#[test]
fn pdf_de_verdade_com_uma_pagina_e_sem_rastro_de_maquina() {
    let g = golden();
    let c = g["casos"]
        .as_array()
        .expect("casos")
        .iter()
        .find(|c| texto(c, "nome") == "rtc_2027_completa")
        .expect("caso completo");
    let pdf = danfse::pdf(texto(c, "xml"), &op(c).expect("opcoes")).expect("pdf");
    if let Some(destino) = std::env::var_os("RUSTNF_DANFSE_EXEMPLO") {
        std::fs::write(destino, &pdf).expect("gravar o exemplar");
    }
    assert!(pdf.starts_with(b"%PDF-"), "nao e' PDF");
    assert!(
        pdf.len() > 20_000,
        "PDF pequeno demais: {} bytes",
        pdf.len()
    );

    // uma pagina: o no `/Pages` declara `/Count 1` e so' ha um objeto `/Type/Page`
    assert!(contem(&pdf, b"/Count 1"), "o PDF nao declara uma pagina");
    let paginas = pdf
        .windows(b"/Type/Page/".len())
        .filter(|w| w.starts_with(b"/Type/Page") && w[b"/Type/Page".len()] != b's')
        .count();
    assert_eq!(paginas, 1, "esperada 1 pagina");

    // nenhum caminho de maquina nem nome de usuario nos metadados e nos fluxos
    for rastro in [&b"\\Users\\"[..], b"/Users/", b"/home/", b"/tmp/"] {
        assert!(
            !contem(&pdf, rastro),
            "rastro de maquina no PDF: {}",
            String::from_utf8_lossy(rastro)
        );
    }
    // letra de unidade seguida de barra invertida, so' nos trechos de texto: fonte e imagem sao binarios e casam
    // por acaso (os pixels do logotipo, por exemplo)
    let unidade = regex::Regex::new(r"(?i)[a-z]:\\[a-z_]").expect("padrao valido");
    let textos = std::iter::once(sem_fluxos(&pdf)).chain(
        fluxos(&pdf)
            .into_iter()
            .filter(|b| {
                b.iter()
                    .all(|c| c.is_ascii_graphic() || c.is_ascii_whitespace())
            })
            .filter_map(|b| String::from_utf8(b).ok()),
    );
    for t in textos {
        if let Some(m) = unidade.find(&t) {
            panic!("caminho de maquina no PDF: {:?}", &t[m.start()..m.end()]);
        }
    }
    // o logotipo vai como imagem, com a transparencia dele
    assert!(contem(&pdf, b"/Subtype/Image"), "logotipo ausente");
    assert!(contem(&pdf, b"/SMask"), "logotipo sem a transparencia");
    // o titulo do documento leva o numero da NFS-e
    assert!(contem(&pdf, b"DANFSe 1234"), "titulo ausente");
}

fn xml_do_caso(nome: &str) -> String {
    let g = golden();
    let c = g["casos"]
        .as_array()
        .expect("casos")
        .iter()
        .find(|c| texto(c, "nome") == nome)
        .unwrap_or_else(|| panic!("caso `{nome}` ausente"));
    texto(c, "xml").to_string()
}

fn pdf_com(nome: &str, situacao: Situacao, canhoto: bool) -> Vec<u8> {
    let op = Opcoes {
        situacao,
        canhoto,
        municipio: None,
    };
    danfse::pdf(&xml_do_caso(nome), &op).expect("pdf")
}

#[test]
fn mesma_entrada_gera_os_mesmos_bytes() {
    let a = pdf_com("rtc_2027_completa", Situacao::Valida, true);
    let b = pdf_com("rtc_2027_completa", Situacao::Valida, true);
    assert_eq!(a, b, "o PDF nao e' deterministico");
    let c = pdf_com("rtc_2027_completa", Situacao::Cancelada, true);
    assert_eq!(
        c,
        pdf_com("rtc_2027_completa", Situacao::Cancelada, true),
        "o PDF da cancelada nao e' deterministico"
    );
}

#[test]
fn os_casos_do_contrato_geram_pdf() {
    let g = golden();
    for c in g["casos"].as_array().expect("casos") {
        let nome = texto(c, "nome");
        let pdf = danfse::pdf(texto(c, "xml"), &op(c).expect("opcoes")).expect("pdf");
        assert!(pdf.starts_with(b"%PDF-"), "{nome}: nao e' PDF");
        assert!(pdf.len() > 10_000, "{nome}: PDF pequeno demais");
        assert!(contem(&pdf, b"/Count 1"), "{nome}: nao declara uma pagina");
    }
}

#[test]
fn a_marca_dagua_aumenta_o_pdf_e_o_canhoto_pode_sair() {
    let valida = pdf_com("rtc_2027_completa", Situacao::Valida, true);
    let cancelada = pdf_com("rtc_2027_completa", Situacao::Cancelada, true);
    let substituida = pdf_com("rtc_2027_completa", Situacao::Substituida, true);
    assert!(cancelada.len() > valida.len(), "cancelada sem marca");
    assert!(substituida.len() > valida.len(), "substituida sem marca");
    let sem_canhoto = pdf_com("rtc_2027_completa", Situacao::Valida, false);
    assert!(sem_canhoto.starts_with(b"%PDF-"));
    assert_ne!(sem_canhoto, valida, "o canhoto nao muda o PDF");
}

#[test]
fn as_duas_fontes_vao_embutidas_como_subconjunto() {
    let pdf = pdf_com("rtc_2027_completa", Situacao::Valida, true);
    let nomes = regex::bytes::Regex::new(r"/BaseFont/([A-Z]{6})\+(LiberationSans(?:-Bold)?)/")
        .expect("padrao valido");
    let mut achados: Vec<String> = nomes
        .captures_iter(&pdf)
        .map(|c| String::from_utf8_lossy(&c[2]).into_owned())
        .collect();
    achados.sort();
    achados.dedup();
    assert_eq!(achados, ["LiberationSans", "LiberationSans-Bold"]);
    assert!(
        !contem(&pdf, b"/BaseFont/LiberationSans"),
        "fonte inteira, sem subconjunto"
    );
    let embutidas = regex::bytes::Regex::new(r"/FontFile2 \d+ 0 R")
        .expect("padrao valido")
        .find_iter(&pdf)
        .count();
    assert_eq!(embutidas, 2, "esperadas 2 fontes embutidas");
}

// ---- texto extraivel: o conteudo e' lido de volta pelo mapa ToUnicode de cada fonte

/// O corpo do objeto `n` (do fim da linha `N 0 obj` ate `endobj`).
fn objeto(pdf: &[u8], n: u32) -> &[u8] {
    let marca = format!("\n{n} 0 obj\n");
    let ini = find(pdf, marca.as_bytes()).unwrap_or_else(|| panic!("objeto {n} ausente"));
    let corpo = &pdf[ini + marca.len()..];
    &corpo[..find(corpo, b"endobj").expect("fim do objeto")]
}

/// O fluxo do objeto `n`, descomprimido.
fn fluxo_do_objeto(pdf: &[u8], n: u32) -> Vec<u8> {
    let corpo = objeto(pdf, n);
    let ini = find(corpo, b"stream\n").expect("fluxo") + b"stream\n".len();
    let fim = find(corpo, b"endstream").expect("fim do fluxo");
    let mut aberto = Vec::new();
    ZlibDecoder::new(&corpo[ini..fim])
        .read_to_end(&mut aberto)
        .expect("fluxo zlib");
    aberto
}

/// Mapa codigo -> caractere de um ToUnicode (`beginbfchar`: `<0001> <0044>`).
fn mapa_tounicode(cmap: &str) -> std::collections::HashMap<u16, char> {
    let par = regex::Regex::new(r"<([0-9A-Fa-f]{4})>\s*<([0-9A-Fa-f]{4})>").expect("padrao valido");
    par.captures_iter(cmap)
        .filter_map(|c| {
            let cod = u16::from_str_radix(&c[1], 16).ok()?;
            let car = char::from_u32(u32::from_str_radix(&c[2], 16).ok()?)?;
            Some((cod, car))
        })
        .collect()
}

/// Desfaz os escapes de uma cadeia literal do PDF (`\000`, `\n`, `\(` ...).
fn cadeia_literal(bytes: &[u8]) -> Vec<u8> {
    let mut saida = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            saida.push(bytes[i]);
            i += 1;
        } else if bytes[i + 1].is_ascii_digit() {
            i += 1;
            let mut v = 0u32;
            for _ in 0..3 {
                if i < bytes.len() && bytes[i].is_ascii_digit() {
                    v = v * 8 + u32::from(bytes[i] - b'0');
                    i += 1;
                }
            }
            saida.push(v as u8);
        } else {
            saida.push(match bytes[i + 1] {
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'b' => 8,
                b'f' => 12,
                outro => outro,
            });
            i += 2;
        }
    }
    saida
}

/// Todo o texto desenhado na pagina, um trecho por operacao, lido pelos mapas ToUnicode.
fn texto_do_pdf(pdf: &[u8]) -> Vec<String> {
    let numero = |t: &str| t.parse::<u32>().expect("numero de objeto");
    let recursos = regex::Regex::new(r"/(f\d+) (\d+) 0 R").expect("padrao valido");
    let ini = find(pdf, b"/Font<<").expect("recursos de fonte");
    let bloco = String::from_utf8_lossy(&pdf[ini..ini + 80]).into_owned();
    let to_unicode = regex::Regex::new(r"/ToUnicode (\d+) 0 R").expect("padrao valido");
    let mapas: std::collections::HashMap<String, std::collections::HashMap<u16, char>> = recursos
        .captures_iter(&bloco)
        .map(|c| {
            let fonte = String::from_utf8_lossy(objeto(pdf, numero(&c[2]))).into_owned();
            let cmap = fluxo_do_objeto(
                pdf,
                numero(&to_unicode.captures(&fonte).expect("ToUnicode")[1]),
            );
            (
                c[1].to_string(),
                mapa_tounicode(&String::from_utf8_lossy(&cmap)),
            )
        })
        .collect();
    let conteudo = fluxos(pdf)
        .into_iter()
        .find(|f| find(f, b" Tf ").is_some())
        .expect("conteudo da pagina");
    let trecho = regex::bytes::Regex::new(r"(?s)/(f\d+) [\d.]+ Tf [^\[]*\[\((.*?)\)\]TJ")
        .expect("padrao valido");
    trecho
        .captures_iter(&conteudo)
        .map(|c| {
            let mapa = &mapas[std::str::from_utf8(&c[1]).expect("nome da fonte")];
            cadeia_literal(&c[2])
                .chunks(2)
                .map(|p| mapa[&u16::from_be_bytes([p[0], p[1]])])
                .collect()
        })
        .collect()
}

#[test]
fn o_texto_do_pdf_e_extraivel() {
    let pdf = pdf_com("rtc_2027_completa", Situacao::Valida, true);
    let linhas = texto_do_pdf(&pdf);
    for esperado in [
        "1234",
        "MARIA DE TESTE",
        "CLIMA SERVICOS LTDA",
        "DANFSe v2.1",
    ] {
        assert!(
            linhas.iter().any(|l| l == esperado),
            "texto `{esperado}` nao extraivel; ha {} trechos",
            linhas.len()
        );
    }
}

#[test]
fn pdf_recusa_o_que_nao_e_nfse() {
    let e = danfse::pdf(
        "<DPS xmlns=\"http://www.sped.fazenda.gov.br/nfse\"/>",
        &Opcoes::default(),
    )
    .unwrap_err();
    assert!(matches!(e, ErroDanfse::NaoENfse(_)), "{e}");
}

#[test]
fn consulta_publica_de_municipio_pela_tabela_embutida() {
    use rustnf::danfse::municipio::buscar;
    assert_eq!(
        buscar("4106902"),
        Some(("CURITIBA".to_string(), "PR".to_string()))
    );
    assert_eq!(
        buscar("3550308"),
        Some(("SÃO PAULO".to_string(), "SP".to_string()))
    );
    // codigo que nao consta, curto demais ou com sobra: sem resposta
    assert_eq!(buscar("0000000"), None);
    assert_eq!(buscar("35503"), None);
    assert_eq!(buscar(" 3550308"), None);
    assert_eq!(buscar(""), None);
}
