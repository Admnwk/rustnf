// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! DANFC-e: o conteudo por divisao do Manual (`dados`), as recusas e o PDF de bobina. Os casos estao em
//! `tests/casos/danfce.json` (XML de NFC-e que a montagem e a assinatura do `rustnf` produzem, protocolo ficticio).
//! O ESC/POS esta em `tests/danfce_escpos.rs`.

use std::io::Read;

use flate2::read::ZlibDecoder;
use rustnf::danfce::{
    self, ErroDanfce, Largura, Opcoes, PrecosAnunciados, MERAMENTE_INFORMATIVO,
    TITULO_TRIBUTOS_INFORMATIVOS,
};
use rustnf::nfe::Decimal;
use serde_json::{to_value, Value};

fn casos() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/danfce.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn opcoes(o: &Value) -> Opcoes {
    let mut op = Opcoes::default();
    if let Some(l) = o.get("largura") {
        op.largura = if l == "mm58" {
            Largura::Mm58
        } else {
            Largura::Mm80
        };
    }
    let b = |k: &str| o.get(k).and_then(Value::as_bool);
    op.resumido = b("resumido").unwrap_or(op.resumido);
    op.cancelada = b("cancelada").unwrap_or(op.cancelada);
    op.via_estabelecimento = b("via_estabelecimento").unwrap_or(op.via_estabelecimento);
    op.consumidor_com_nome_e_endereco =
        b("consumidor_com_nome_e_endereco").unwrap_or(op.consumidor_com_nome_e_endereco);
    op.tributos = b("tributos").unwrap_or(op.tributos);
    op.colunas = o.get("colunas").and_then(Value::as_u64).map(|c| c as u8);
    op.tributos_por_item = b("tributos_por_item").unwrap_or(op.tributos_por_item);
    op.precos_anunciados = precos(o);
    op
}

/// `precos_anunciados` do caso: `{"unitarios": ["16.09", null], "frete": "4.04", "desconto": "3.17"}`.
fn precos(o: &Value) -> Option<PrecosAnunciados> {
    let p = o.get("precos_anunciados")?;
    let d = |v: &Value| v.as_str().map(|s| Decimal::ler(s).unwrap());
    Some(PrecosAnunciados {
        unitarios: p["unitarios"].as_array().unwrap().iter().map(d).collect(),
        frete: d(&p["frete"]),
        seguro: d(&p["seguro"]),
        outras: d(&p["outras"]),
        desconto: d(&p["desconto"]),
    })
}

fn xml(c: &Value) -> &[u8] {
    c["xml"].as_str().unwrap().as_bytes()
}

// ---------------------------------------------------------------- conteudo

#[test]
fn o_conteudo_de_cada_caso_confere_com_o_manual() {
    let c = casos();
    let todos = c["casos"].as_array().unwrap();
    assert_eq!(todos.len(), 17);
    for x in todos {
        let nome = x["nome"].as_str().unwrap();
        let d =
            danfce::dados(xml(x), &opcoes(&x["opcoes"])).unwrap_or_else(|e| panic!("{nome}: {e}"));
        let json = to_value(&d).unwrap();
        for (ponteiro, esperado) in x["dados"].as_object().unwrap() {
            let achado = json.pointer(ponteiro).unwrap_or(&Value::Null);
            assert_eq!(achado, esperado, "{nome}: {ponteiro}");
        }
        // mesma entrada, mesmo conteudo e mesmo JSON
        let outra = danfce::dados(xml(x), &opcoes(&x["opcoes"])).unwrap();
        assert_eq!(d, outra, "{nome}: determinismo");
        assert_eq!(to_value(&outra).unwrap(), json, "{nome}: json estavel");
    }
}

#[test]
fn as_recusas_dizem_o_motivo_em_palavras() {
    let c = casos();
    let todas = c["recusas"].as_array().unwrap();
    assert_eq!(todas.len(), 12);
    for x in todas {
        let nome = x["nome"].as_str().unwrap();
        let e = danfce::dados(xml(x), &opcoes(&x["opcoes"])).unwrap_err();
        assert_eq!(e.to_string(), x["erro"].as_str().unwrap(), "{nome}");
        // PDF e ESC/POS recusam do mesmo jeito
        assert_eq!(
            danfce::pdf(xml(x), &opcoes(&x["opcoes"])).unwrap_err(),
            e,
            "{nome}: pdf"
        );
        assert_eq!(
            danfce::escpos(xml(x), &opcoes(&x["opcoes"])).unwrap_err(),
            e,
            "{nome}: escpos"
        );
    }
}

#[test]
fn a_recusa_e_tipada() {
    let c = casos();
    let por_nome = |n: &str| {
        let x = c["recusas"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["nome"] == n)
            .unwrap();
        danfce::dados(xml(x), &opcoes(&x["opcoes"])).unwrap_err()
    };
    assert_eq!(
        por_nome("nota_sem_protocolo_fora_da_contingencia"),
        ErroDanfce::SemProtocolo
    );
    assert_eq!(
        por_nome("rejeitada_539"),
        ErroDanfce::Rejeitada("539".into())
    );
    assert_eq!(por_nome("denegada_110"), ErroDanfce::Denegada);
    assert_eq!(
        por_nome("nfe_modelo_55_continua_recusada"),
        ErroDanfce::NaoENfce("55".into())
    );
    assert_eq!(por_nome("sem_qr_code"), ErroDanfce::SemQr);
    assert_eq!(
        por_nome("via_do_estabelecimento_fora_da_contingencia"),
        ErroDanfce::ViaSemContingencia
    );
    assert!(matches!(
        por_nome("preco_anunciado_que_nao_fecha"),
        ErroDanfce::PrecosAnunciados(_)
    ));
}

fn caso(c: &Value, nome: &str) -> Value {
    c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == nome)
        .unwrap()
        .clone()
}

/// Manual 6.1, 3.1.2, figura 2C: a linha dos tributos do item e' facultativa; sem a opcao (o padrao) nao sai, e o
/// cupom resumido nao tem itens.
#[test]
fn os_tributos_do_item_so_saem_com_a_opcao_e_nunca_no_resumido() {
    let c = casos();
    let x = caso(&c, "tributos_por_item");
    let com = danfce::dados(xml(&x), &opcoes(&x["opcoes"])).unwrap();
    assert!(com
        .itens
        .as_ref()
        .unwrap()
        .iter()
        .all(|i| !i.tributos.is_empty()));
    let sem = danfce::dados(xml(&x), &Opcoes::default()).unwrap();
    assert!(sem
        .itens
        .as_ref()
        .unwrap()
        .iter()
        .all(|i| i.tributos.is_empty()));
    assert!(
        to_value(&sem)
            .unwrap()
            .pointer("/itens/0/tributos")
            .is_none(),
        "json sem a chave"
    );
    let bytes = danfce::escpos(xml(&x), &Opcoes::default()).unwrap();
    assert!(!decodificar_latin(&bytes).contains(MERAMENTE_INFORMATIVO));
    let op = Opcoes {
        resumido: true,
        tributos_por_item: true,
        ..Opcoes::default()
    };
    let resumido = danfce::dados(xml(&x), &op).unwrap();
    assert!(resumido.itens.is_none());
    assert!(
        !decodificar_latin(&danfce::escpos(xml(&x), &op).unwrap()).contains(MERAMENTE_INFORMATIVO)
    );
    // o bloco dos totais nao muda com a opcao
    assert_eq!(com.tributos_informativos, sem.tributos_informativos);
    assert_eq!(com.totais, sem.totais);
}

/// Sem preco anunciado, o cupom deriva do XML o preco com o IBS, a CBS e o IS que o `vNFTot` soma. Contas a mao: item 1
/// (S 28,80, tributos 0,29), 15,90 -> 16,06 e 31,80 -> 32,12; item 2 (S 33,94, tributos 0,83), 29,94 -> 30,67, que so'
/// fecha com o unitario em 3 casas (6 x 5,112); item 3 (S 12,50, monofasico 1,30), 13,80; frete 4,10 e desconto 3,03.
#[test]
fn sem_preco_anunciado_o_cupom_deriva_o_preco_com_os_tributos() {
    let c = casos();
    let base = caso(&c, "tributos_por_item");
    let x = String::from_utf8(xml(&base).to_vec()).unwrap();
    let com_total = |x: &str, tot: &str| {
        let novo = x.replace("<vNFTot>75.98</vNFTot>", &format!("<vNFTot>{tot}</vNFTot>"));
        assert_ne!(novo, x);
        novo
    };
    let resumo = |x: &str| {
        let d = danfce::dados(x.as_bytes(), &Opcoes::default()).unwrap();
        let itens: Vec<String> = d
            .itens
            .unwrap()
            .iter()
            .map(|i| format!("{} {}", i.valor_unitario, i.valor_total))
            .collect();
        let t = d.totais;
        (
            itens.join("; "),
            [
                t.valor_total,
                t.acrescimos.unwrap(),
                t.desconto.unwrap(),
                t.valor_a_pagar,
            ]
            .join(" "),
        )
    };
    // vNFTot = vNF 75,24 + 2,42 dos itens
    let fecha = com_total(&x, "77.66");
    let (itens, totais) = resumo(&fecha);
    assert_eq!(itens, "16,06 32,12; 5,112 30,67; 13,80 13,80");
    assert_eq!(totais, "76,59 4,10 3,03 77,66");
    let bytes = danfce::escpos(fecha.as_bytes(), &Opcoes::default()).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("6 UN X 5,112"));
    // o vItem do item 3 diz que ele nao somou o tributo: fica com o preco do XML
    let misto = com_total(&x, "76.36").replacen(
        "</vTotCBSMonoItem></gIBSCBSMono></IBSCBS></imposto>",
        "</vTotCBSMonoItem></gIBSCBSMono></IBSCBS></imposto><vItem>12.50</vItem>",
        1,
    );
    let (itens, totais) = resumo(&misto);
    assert_eq!(itens, "16,06 32,12; 5,112 30,67; 12,50 12,50");
    assert_eq!(totais, "75,29 4,10 3,03 76,36");
    // a soma dos tributos dos itens nao da' o vNFTot: os valores do XML
    let (itens, totais) = resumo(&x);
    assert_eq!(itens, "15,90 31,80; 4,99 29,94; 12,50 12,50");
    assert_eq!(totais, "74,24 4,00 3,00 75,98");
    // 100.000 x 0,0123456789: o unitario em 4 casas (0,0123) da' 1.230,00, longe dos 1.234,86 do item com os tributos. Os
    // 4,86 nao sao arredondamento de frete nem de desconto: os valores do XML
    let muitos = fecha
        .replacen("<qCom>2.0000</qCom>", "<qCom>100000.0000</qCom>", 1)
        .replacen(
            "<vUnCom>15.9000000000</vUnCom>",
            "<vUnCom>0.0123456789</vUnCom>",
            1,
        )
        .replacen("<vProd>31.80</vProd>", "<vProd>1234.57</vProd>", 1);
    let (itens, totais) = resumo(&muitos);
    assert!(
        itens.ends_with("1.234,57; 4,99 29,94; 12,50 12,50"),
        "{itens}"
    );
    assert!(totais.contains(" 4,00 3,00 "), "{totais}");
    // 20.000 x 0,5000 com 0,50 de tributos: o unitario em 4 casas (0,5000) da' 10.000,00 e o item custa 10.000,50. Cabe no
    // limite de uma nota de 20 itens, mas o frete nao leva os 0,50 de um item
    let det = |n: u32, resto: &str| format!("<det nItem=\"{n}\">{resto}");
    let (cabeca, resto) = fecha.split_once("<det nItem=\"1\">").unwrap();
    let (um, resto) = resto.split_once("</det>").unwrap();
    let grande = um
        .replacen("<qCom>2.0000</qCom>", "<qCom>20000.0000</qCom>", 1)
        .replacen(
            "<vUnCom>15.9000000000</vUnCom>",
            "<vUnCom>0.5000000000</vUnCom>",
            1,
        )
        .replacen("<vProd>31.80</vProd>", "<vProd>10000.00</vProd>", 1)
        .replacen("<vCBS>0.26</vCBS>", "<vCBS>0.47</vCBS>", 1)
        .replacen("<vDesc>3.00</vDesc>", "", 1);
    // 17 itens iguais ao terceiro, sem tributo
    let terceiro = resto.split_once("<det nItem=\"3\">").unwrap().1;
    let sem_tributo = terceiro.split_once("<IBSCBS>").unwrap().0.to_string() + "</imposto></det>";
    let extras: String = (4..=20).map(|n| det(n, &sem_tributo)).collect();
    let (dets, fim) = resto.split_once("<total>").unwrap();
    let vinte = format!(
        "{cabeca}{}</det>{dets}{extras}<total>{fim}",
        det(1, &grande)
    );
    // 0,50 + 0,83 + 1,30 = 2,63
    let vinte = vinte.replace("<vNFTot>77.66</vNFTot>", "<vNFTot>77.87</vNFTot>");
    let d = danfce::dados(vinte.as_bytes(), &Opcoes::default()).unwrap();
    assert_eq!(d.itens.as_ref().unwrap().len(), 20);
    assert_eq!(d.itens.unwrap()[1].valor_total, "29,94");
    assert_eq!(d.totais.acrescimos.as_deref(), Some("4,00"));
    assert!(!d.valores_comerciais);
    // 1.000 x 0,5000 com 0,02 de tributos: cada item deixa 2 centavos, sempre para o mesmo lado. Com 10 deles o frete
    // leva os 0,20 (4,10 + 0,20); com 40, os 0,80 passam do teto da nota
    let pequeno = um
        .replacen("<qCom>2.0000</qCom>", "<qCom>1000.0000</qCom>", 1)
        .replacen(
            "<vUnCom>15.9000000000</vUnCom>",
            "<vUnCom>0.5000000000</vUnCom>",
            1,
        )
        .replacen("<vProd>31.80</vProd>", "<vProd>500.00</vProd>", 1)
        .replacen("<vIBS>0.03</vIBS>", "<vIBS>0.00</vIBS>", 1)
        .replacen("<vCBS>0.26</vCBS>", "<vCBS>0.02</vCBS>", 1)
        .replacen("<vDesc>3.00</vDesc>", "", 1);
    let com_pequenos = |quantos: u32, tot: &str| {
        let extras: String = (4..4 + quantos)
            .map(|n| det(n, &pequeno) + "</det>")
            .collect();
        let x = format!("{cabeca}{}</det>{dets}{extras}<total>{fim}", det(1, um))
            .replace("<vNFTot>77.66</vNFTot>", &format!("<vNFTot>{tot}</vNFTot>"));
        danfce::dados(x.as_bytes(), &Opcoes::default()).unwrap()
    };
    let d = com_pequenos(10, "77.86");
    assert!(d.valores_comerciais);
    assert_eq!(d.totais.acrescimos.as_deref(), Some("4,30"));
    let d = com_pequenos(40, "78.46");
    assert!(!d.valores_comerciais);
    assert_eq!(d.totais.acrescimos.as_deref(), Some("4,00"));
    // o preco anunciado informado vale mais que o derivado
    let p = Opcoes {
        precos_anunciados: Some(PrecosAnunciados {
            unitarios: vec![None, None, None],
            outras: Some(Decimal::ler("2.42").unwrap()),
            ..PrecosAnunciados::default()
        }),
        ..Opcoes::default()
    };
    let d = danfce::dados(fecha.as_bytes(), &p).unwrap();
    assert_eq!(d.itens.unwrap()[0].valor_unitario, "15,90");
}

/// O Manual 6.1 exige o preco com o IBS, a CBS e o IS (3.1.2 e 3.1.3, OBS. 2): o cupom que sai com o do XML quando o
/// `vNFTot` os soma tem de dizer isso, no conteudo e no JSON.
#[test]
fn o_cupom_com_os_precos_sem_os_tributos_avisa() {
    let c = casos();
    let padrao = Opcoes::default();
    let avisa = |x: &str, op: &Opcoes| {
        let d = danfce::dados(x.as_bytes(), op).unwrap();
        let json = to_value(&d).unwrap();
        // a chave so' existe quando ha' o que avisar
        assert_eq!(
            json.get("precos_sem_tributos"),
            d.precos_sem_tributos.then_some(&Value::Bool(true))
        );
        d.precos_sem_tributos
    };
    let x = String::from_utf8(xml(&caso(&c, "tributos_por_item")).to_vec()).unwrap();
    // a soma dos itens nao da' o vNFTot
    assert!(avisa(&x, &padrao));
    let resumido = Opcoes {
        resumido: true,
        ..Opcoes::default()
    };
    assert!(
        avisa(&x, &resumido),
        "os totais do resumido tambem saem sem"
    );
    // fecha: preco derivado, nada a avisar; o mesmo com um item fora do total (indTot 0): avisa
    let fecha = x.replace("<vNFTot>75.98</vNFTot>", "<vNFTot>77.66</vNFTot>");
    assert_ne!(fecha, x);
    assert!(!avisa(&fecha, &padrao));
    let fora = fecha.replacen("<indTot>1</indTot>", "<indTot>0</indTot>", 1);
    assert_ne!(fora, fecha);
    assert!(avisa(&fora, &padrao));
    // vNFTot igual ao vNF (as regras de 2026) e nota sem vNFTot: o preco do XML e' o preco
    let igual = x.replace("<vNFTot>75.98</vNFTot>", "<vNFTot>75.24</vNFTot>");
    assert!(!avisa(&igual, &padrao));
    let sem = x.replace("<vNFTot>75.98</vNFTot>", "");
    assert!(!avisa(&sem, &padrao));
    // com o preco anunciado a conta fecha
    let anunciado = caso(&c, "preco_anunciado");
    let texto = String::from_utf8(xml(&anunciado).to_vec()).unwrap();
    assert!(!avisa(&texto, &opcoes(&anunciado["opcoes"])));
    assert!(avisa(&texto, &padrao));
}

/// Manual 6.1, 3.1.2 e 3.1.3: com o preco anunciado, a conta do cupom fecha no valor a pagar do XML; sem preco
/// anunciado em item nenhum, o cupom e' o do XML.
#[test]
fn o_preco_anunciado_fecha_no_valor_a_pagar_do_xml() {
    let c = casos();
    let x = caso(&c, "preco_anunciado");
    let base = caso(&c, "producao_cpf_com_acrescimo_desconto_e_tributos");
    let v = |s: &str| Some(Decimal::ler(s).unwrap());
    // sem vNFTot: os valores do XML fecham sozinhos (vNF 75,24)
    let do_xml = Opcoes {
        precos_anunciados: Some(PrecosAnunciados {
            unitarios: vec![None, None, None],
            ..PrecosAnunciados::default()
        }),
        ..Opcoes::default()
    };
    assert_eq!(
        danfce::dados(xml(&base), &do_xml).unwrap(),
        danfce::dados(xml(&base), &Opcoes::default()).unwrap()
    );
    // com vNFTot 75,98 > vNF, os valores do XML nao fecham: o cupom diria 75,24 de itens e cobraria 75,98
    let e = danfce::dados(xml(&x), &do_xml).unwrap_err();
    assert!(
        e.to_string().contains("da 75,24") && e.to_string().contains("75,98"),
        "{e}"
    );
    // um centavo a mais no desconto anunciado tambem nao fecha
    let mut p = opcoes(&x["opcoes"]);
    p.precos_anunciados.as_mut().unwrap().desconto = v("3.18");
    assert!(matches!(
        danfce::dados(xml(&x), &p),
        Err(ErroDanfce::PrecosAnunciados(_))
    ));
    // negativo
    for k in 0..5 {
        let mut p = opcoes(&x["opcoes"]);
        let neg = Some(Decimal::ZERO.menos(Decimal::ler("1").unwrap()));
        let pa = p.precos_anunciados.as_mut().unwrap();
        match k {
            0 => pa.unitarios[1] = neg,
            1 => pa.frete = neg,
            2 => pa.seguro = neg,
            3 => pa.outras = neg,
            _ => pa.desconto = neg,
        }
        let e = danfce::dados(xml(&x), &p).unwrap_err();
        assert!(e.to_string().contains("negativo"), "{k}: {e}");
    }
    // seguro e outras anunciados entram nos acrescimos (4,04 + 0,10 + 0,04 - 3,31 = 0,87 = 4,04 - 3,17)
    let mut p = opcoes(&x["opcoes"]);
    let pa = p.precos_anunciados.as_mut().unwrap();
    (pa.seguro, pa.outras, pa.desconto) = (v("0.10"), v("0.04"), v("3.31"));
    let d = danfce::dados(xml(&x), &p).unwrap();
    assert_eq!(d.totais.acrescimos.as_deref(), Some("4,18"));
    assert_eq!(d.totais.desconto.as_deref(), Some("3,31"));
    assert_eq!(d.totais.valor_a_pagar, "75,98");
    // o total do item e' arredondado a 2 casas antes de somar: 6 x 5,0499 = 30,2994 -> 30,30, e a conta fecha
    let mut p = opcoes(&x["opcoes"]);
    p.precos_anunciados.as_mut().unwrap().unitarios[1] = v("5.0499");
    let d = danfce::dados(xml(&x), &p).unwrap();
    let it = &d.itens.as_ref().unwrap()[1];
    assert_eq!(
        (it.valor_unitario.as_str(), it.valor_total.as_str()),
        ("5,0499", "30,30")
    );
    assert_eq!(d.totais.valor_total, "75,11");
    // o que o vNF tem alem de itens, acrescimos e desconto (aqui 1,00 de IPI) entra na conta do mesmo jeito
    let com_ipi = x["xml"]
        .as_str()
        .unwrap()
        .replacen("<vIPI>0.00</vIPI>", "<vIPI>1.00</vIPI>", 1)
        .replacen("<vNF>75.24</vNF>", "<vNF>76.24</vNF>", 1)
        .replacen("<vNFTot>75.98</vNFTot>", "<vNFTot>76.98</vNFTot>", 1);
    assert!(com_ipi.contains("<vNFTot>76.98</vNFTot>") && com_ipi.contains("<vIPI>1.00</vIPI>"));
    let d = danfce::dados(com_ipi.as_bytes(), &opcoes(&x["opcoes"])).unwrap();
    assert_eq!(
        (
            d.totais.valor_total.as_str(),
            d.totais.valor_a_pagar.as_str()
        ),
        ("75,11", "76,98")
    );
    // a mesma conta vale no cupom resumido (sem os itens, com o Valor total anunciado)
    let mut r = opcoes(&x["opcoes"]);
    r.resumido = true;
    let d = danfce::dados(xml(&x), &r).unwrap();
    assert!(d.itens.is_none());
    assert_eq!(d.totais.valor_total, "75,11");
}

/// Manual 6.1, 3.1.3: o "Valor a Pagar" sai sempre e e' o `vNFTot` quando o XML o traz, senao o `vNF`.
#[test]
fn o_valor_a_pagar_sai_sempre_e_e_o_vnftot_quando_ha() {
    let c = casos();
    for x in c["casos"].as_array().unwrap() {
        let nome = x["nome"].as_str().unwrap();
        let d = danfce::dados(xml(x), &opcoes(&x["opcoes"])).unwrap();
        let s = x["xml"].as_str().unwrap();
        let tag = if s.contains("<vNFTot>") {
            "vNFTot"
        } else {
            "vNF"
        };
        let bruto = s
            .split(&format!("<{tag}>"))
            .nth(1)
            .and_then(|r| r.split('<').next())
            .unwrap();
        assert_eq!(d.totais.valor_a_pagar, bruto.replace('.', ","), "{nome}");
        assert!(
            danfce::escpos(xml(x), &opcoes(&x["opcoes"]))
                .unwrap()
                .windows(16)
                .any(|w| w == b"Valor a Pagar R$"),
            "{nome}: escpos"
        );
    }
}

/// Manual 6.1, figura E: o bloco sai so' com o grupo de totais da reforma no XML, logo depois das formas de pagamento
/// e do troco e antes da consulta pela chave; cada linha e' um campo que o XML traz (o retido anteriormente, nao).
#[test]
fn o_bloco_de_tributos_informativos_sai_so_com_o_grupo_da_reforma_e_no_lugar_do_manual() {
    let c = casos();
    for x in c["casos"].as_array().unwrap() {
        let nome = x["nome"].as_str().unwrap();
        let s = x["xml"].as_str().unwrap();
        let op = opcoes(&x["opcoes"]);
        let d = danfce::dados(xml(x), &op).unwrap();
        let tem_grupo = s.contains("<IBSCBSTot>") || s.contains("<ISTot>");
        assert_eq!(!d.tributos_informativos.is_empty(), tem_grupo, "{nome}");
        assert!(
            d.tributos_informativos
                .iter()
                .all(|t| !t.rotulo.contains("Ret.") && t.valor.starts_with("R$ ")),
            "{nome}"
        );
        let texto = decodificar_latin(&danfce::escpos(xml(x), &op).unwrap());
        let pos = |t: &str| texto.find(t);
        match pos(TITULO_TRIBUTOS_INFORMATIVOS) {
            None => assert!(!tem_grupo, "{nome}: bloco ausente"),
            Some(b) => {
                let pagamento = pos("FORMA PAGAMENTO").unwrap();
                let consulta = pos("Consulte pela Chave de Acesso").unwrap();
                assert!(pagamento < b && b < consulta, "{nome}: ordem");
                if let Some(t) = pos("Troco R$") {
                    assert!(t < b, "{nome}: depois do troco");
                }
            }
        }
    }
}

/// O texto do ESC/POS com os comandos trocados por espaco (so' para achar a ordem das divisoes).
fn decodificar_latin(b: &[u8]) -> String {
    b.iter()
        .map(|&c| {
            if c.is_ascii_graphic() || c == b' ' {
                c as char
            } else {
                ' '
            }
        })
        .collect()
}

// ---------------------------------------------------------------- PDF

fn find(palheiro: &[u8], agulha: &[u8]) -> Option<usize> {
    palheiro.windows(agulha.len()).position(|w| w == agulha)
}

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

fn contem(pdf: &[u8], agulha: &[u8]) -> bool {
    find(pdf, agulha).is_some() || fluxos(pdf).iter().any(|f| find(f, agulha).is_some())
}

fn objeto(pdf: &[u8], n: u32) -> &[u8] {
    let marca = format!("\n{n} 0 obj\n");
    let ini = find(pdf, marca.as_bytes()).unwrap_or_else(|| panic!("objeto {n} ausente"));
    let corpo = &pdf[ini + marca.len()..];
    &corpo[..find(corpo, b"endobj").expect("fim do objeto")]
}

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

fn mapa_tounicode(cmap: &str) -> std::collections::HashMap<u16, char> {
    let par = regex::Regex::new(r"<([0-9A-Fa-f]{4})>\s*<([0-9A-Fa-f]{4})>").unwrap();
    par.captures_iter(cmap)
        .filter_map(|c| {
            let cod = u16::from_str_radix(&c[1], 16).ok()?;
            let car = char::from_u32(u32::from_str_radix(&c[2], 16).ok()?)?;
            Some((cod, car))
        })
        .collect()
}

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

/// Todo o texto desenhado na pagina, um trecho por operacao, lido pelos mapas ToUnicode de cada fonte.
fn texto_do_pdf(pdf: &[u8]) -> Vec<String> {
    let numero = |t: &str| t.parse::<u32>().expect("numero de objeto");
    let recursos = regex::Regex::new(r"/(f\d+) (\d+) 0 R").unwrap();
    let ini = find(pdf, b"/Font<<").expect("recursos de fonte");
    let bloco = String::from_utf8_lossy(&pdf[ini..ini + 80]).into_owned();
    let to_unicode = regex::Regex::new(r"/ToUnicode (\d+) 0 R").unwrap();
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
    let trecho = regex::bytes::Regex::new(r"(?s)/(f\d+) [\d.]+ Tf [^\[]*\[\((.*?)\)\]TJ").unwrap();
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

/// (largura, altura) do `/MediaBox`, em mm.
fn tamanho_mm(pdf: &[u8]) -> (f64, f64) {
    let r = regex::bytes::Regex::new(r"/MediaBox\s*\[\s*0\s+0\s+([\d.]+)\s+([\d.]+)\s*\]").unwrap();
    let c = r.captures(pdf).expect("MediaBox");
    let n = |i: usize| std::str::from_utf8(&c[i]).unwrap().parse::<f64>().unwrap() / 72.0 * 25.4;
    (n(1), n(2))
}

#[test]
fn o_pdf_e_de_bobina_com_uma_pagina_e_os_mesmos_bytes_sempre() {
    let c = casos();
    for x in c["casos"].as_array().unwrap() {
        let nome = x["nome"].as_str().unwrap();
        let op = opcoes(&x["opcoes"]);
        let pdf = danfce::pdf(xml(x), &op).unwrap_or_else(|e| panic!("{nome}: {e}"));
        assert!(pdf.starts_with(b"%PDF-"), "{nome}");
        assert_eq!(
            pdf,
            danfce::pdf(xml(x), &op).unwrap(),
            "{nome}: bytes estaveis"
        );
        assert!(contem(&pdf, b"/Count 1"), "{nome}: uma pagina");
        let (w, h) = tamanho_mm(&pdf);
        let esperado = if op.largura == Largura::Mm58 {
            58.0
        } else {
            80.0
        };
        assert!((w - esperado).abs() < 0.05, "{nome}: largura {w}");
        // a altura vem do conteudo: cupom com itens e QR tem de passar de 8 cm e nao de 40
        assert!((80.0..400.0).contains(&h), "{nome}: altura {h}");
        for rastro in [&b"\\Users\\"[..], b"/Users/", b"/home/", b"/tmp/"] {
            assert!(!contem(&pdf, rastro), "{nome}: rastro de maquina");
        }
        assert!(contem(&pdf, b"DANFC-e 000000100"), "{nome}: titulo");
    }
}

#[test]
fn a_altura_do_pdf_acompanha_o_conteudo() {
    let c = casos();
    let por_nome = |n: &str| {
        let x = c["casos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["nome"] == n)
            .unwrap();
        tamanho_mm(&danfce::pdf(xml(x), &opcoes(&x["opcoes"])).unwrap()).1
    };
    // o resumido (sem a divisao II) e' mais curto que o completo da mesma nota
    assert!(
        por_nome("resumido_sem_a_divisao_ii") < por_nome("homologacao_nao_identificado_com_troco")
    );
}

#[test]
fn o_texto_do_pdf_e_extraivel() {
    let c = casos();
    for x in c["casos"].as_array().unwrap() {
        let nome = x["nome"].as_str().unwrap();
        let pdf = danfce::pdf(xml(x), &opcoes(&x["opcoes"])).unwrap();
        let linhas = texto_do_pdf(&pdf);
        for esperado in x["pdf_texto"].as_array().unwrap() {
            let e = esperado.as_str().unwrap();
            // o texto que quebra em varias linhas do cupom sai em varios trechos: confere por trecho ou por palavras
            let achou = linhas.iter().any(|l| l == e)
                || e.split(' ').all(|p| linhas.iter().any(|l| l.contains(p)));
            assert!(
                achou,
                "{nome}: texto `{e}` nao extraivel; ha {} trechos: {linhas:?}",
                linhas.len()
            );
        }
    }
}

#[test]
fn o_pdf_de_58_mm_cabe_na_largura_do_papel() {
    // o texto mais comprido do caso de 58 mm quebra em linhas: nenhum trecho passa de 50 mm de largura util
    let c = casos();
    let x = c["casos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nome"] == "bobina_de_58_mm")
        .unwrap();
    let pdf = danfce::pdf(xml(x), &opcoes(&x["opcoes"])).unwrap();
    let linhas = texto_do_pdf(&pdf);
    assert!(linhas.iter().any(|l| l.contains("Acréscimos")));
    assert!(linhas.iter().all(|l| l.chars().count() < 60), "{linhas:?}");
}

/// P2 2.8 (varredura de 15/12): sem o `vNF` do `ICMSTot` ou sem o `vProd` de um item, o cupom imprimia R$ 0,00 como o
/// valor da venda; agora o XML incompleto e' recusado com o motivo.
#[test]
fn xml_sem_vnf_ou_sem_vprod_e_recusado() {
    let c = casos();
    let x = &c["casos"][0];
    let texto = x["xml"].as_str().unwrap();
    let o = opcoes(&x["opcoes"]);
    let tirar = |t: &str, tag: &str| {
        let ini = t.find(&format!("<{tag}>")).unwrap();
        let fim = t[ini..].find(&format!("</{tag}>")).unwrap() + ini + tag.len() + 3;
        format!("{}{}", &t[..ini], &t[fim..])
    };
    // o vNF do ICMSTot (o ultimo do XML; o vProd de cada item vem antes)
    let ini_tot = texto.find("<ICMSTot>").unwrap();
    let sem_vnf = format!("{}{}", &texto[..ini_tot], tirar(&texto[ini_tot..], "vNF"));
    let e = danfce::dados(sem_vnf.as_bytes(), &o).unwrap_err();
    assert!(e.to_string().contains("vNF"), "{e}");
    let sem_vprod = tirar(texto, "vProd");
    let e = danfce::dados(sem_vprod.as_bytes(), &o).unwrap_err();
    assert!(e.to_string().contains("vProd"), "{e}");
}

/// NT 2026.013 v1.00 (campos em producao em 02/02/2027): o `vIS` do item dentro do `gIS` sai na linha dos tributos do
/// item como o do PL_010i (filho direto do `IS`), nunca de fora. Valores ficticios.
#[test]
fn o_vis_do_item_dentro_do_gis_sai_como_o_do_pl_010i() {
    let c = casos();
    let x = caso(&c, "tributos_por_item");
    let o = opcoes(&x["opcoes"]);
    // o caso traz 1 IS no leiaute do PL_010i; o mesmo, com os valores dentro do gIS
    let velho = x["xml"].as_str().unwrap();
    let plano = "<vBCIS>29.94</vBCIS><pIS>1.6700</pIS><vIS>0.50</vIS></IS>";
    assert_eq!(velho.matches(plano).count(), 1);
    let novo = velho.replace(
        plano,
        &format!("<gIS>{}</gIS></IS>", &plano[..plano.len() - 5]),
    );
    let is_dos_itens = |t: &str| -> Vec<Option<String>> {
        let d = danfce::dados(t.as_bytes(), &o).unwrap();
        d.itens
            .unwrap()
            .iter()
            .map(|i| {
                i.tributos
                    .iter()
                    .find(|t| t.rotulo == "IS")
                    .map(|t| t.valor.clone())
            })
            .collect()
    };
    let antes = is_dos_itens(velho);
    assert!(antes.contains(&Some("R$ 0,50".into())), "{antes:?}");
    assert_eq!(is_dos_itens(&novo), antes);
    let todos = |t: &str| to_value(danfce::dados(t.as_bytes(), &o).unwrap()).unwrap();
    assert_eq!(todos(&novo), todos(velho));
}
