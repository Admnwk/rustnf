// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O Imposto Seletivo na montagem da NF-e e da NFC-e (NT 2026.013 v1.00, leiaute UB01 a UB11f e W31): o grupo `IS` do
//! item, o `ISTot`, o `vItem` e o `vNFTot`. Os valores esperados de `casos/nfe_is.json` foram escritos a mao das
//! formulas da NT e das tabelas do IT 2026.004. O esquema XSD do leiaute novo ainda nao foi publicado.
//!
//! Todos os testes deste arquivo rodam com o inicio da cobranca da LC 214/2025 (1o/1/2027), o do processo: os casos sao
//! de 2/2/2027 com os tributos no total. O periodo de testes estendido se testa pelo inicio da propria nota.
#![cfg(feature = "nfe")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rustnf::nfe::montagem::{
    campos_desconhecidos, conferir, montar, nota_de_json, previsao, previsao_do_pedido,
    ErroMontagem, Nota, TipoAviso,
};
use rustnf::reforma::calendario::{
    definir_inicio_cobranca, INICIO_COBRANCA_LEI, INICIO_COBRANCA_PROPOSTO,
};
use serde_json::{json, Value};

fn casos() -> Value {
    definir_inicio_cobranca(Some(INICIO_COBRANCA_LEI)).unwrap();
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfe_is.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn caso(j: &Value, secao: &str, nome: &str) -> Value {
    j[secao]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["nome"] == nome)
        .unwrap_or_else(|| panic!("sem {nome}"))["entrada"]
        .clone()
}

fn ler(e: &Value) -> Nota {
    nota_de_json(e).unwrap()
}

fn recusa(e: &Value) -> ErroMontagem {
    nota_de_json(e).and_then(|n| montar(&n)).unwrap_err()
}

/// O texto do no em `caminho` (`det[2]/imposto/IS/gIS/vIS`), ou `None` quando ele nao existe.
fn no(xml: &str, caminho: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).unwrap();
    let mut n = doc
        .descendants()
        .find(|n| n.has_tag_name((rustnf::nfe::montagem::NS, "infNFe")))?;
    for passo in caminho.split('/') {
        let (tag, k) = match passo.split_once('[') {
            Some((t, k)) => (t, k.trim_end_matches(']').parse::<usize>().unwrap()),
            None => (passo, 1),
        };
        n = n
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == tag)
            .nth(k - 1)?;
    }
    Some(n.text().unwrap_or("").to_string())
}

#[test]
fn o_grupo_e_os_totais_dos_casos() {
    let j = casos();
    for c in j["casos"].as_array().unwrap() {
        let nome = c["nome"].as_str().unwrap();
        assert_eq!(campos_desconhecidos(&c["entrada"]), Vec::<String>::new());
        let m = montar(&ler(&c["entrada"])).unwrap_or_else(|e| panic!("{nome}: {e}"));
        for t in c["tags"].as_array().unwrap() {
            let (caminho, texto) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
            assert_eq!(
                no(&m.xml, caminho).as_deref(),
                Some(texto),
                "{nome}: {caminho}"
            );
        }
        for s in c["sem"].as_array().unwrap() {
            let caminho = s.as_str().unwrap();
            assert_eq!(no(&m.xml, caminho), None, "{nome}: {caminho}");
        }
        // o total repetido na resposta e' o do XML
        assert_eq!(
            m.totais.get("vIS").cloned(),
            no(&m.xml, "total/ISTot/vIS"),
            "{nome}"
        );
        assert_eq!(
            m.totais.get("vNFTot").cloned(),
            no(&m.xml, "total/vNFTot"),
            "{nome}"
        );
    }
}

/// O leiaute da NT: o `IS` antes do `IBSCBS` no item e o `ISTot` antes do `IBSCBSTot` no total.
#[test]
fn a_ordem_no_xml() {
    let j = casos();
    let m = montar(&ler(&caso(&j, "casos", "cerveja_fabricante_e_item_comum"))).unwrap();
    let onde = |t: &str| m.xml.find(t).unwrap_or_else(|| panic!("sem {t}"));
    assert!(onde("</ICMS>") < onde("<IS>") && onde("</IS>") < onde("<IBSCBS>"));
    assert!(onde("</ICMSTot>") < onde("<ISTot>") && onde("</ISTot>") < onde("<IBSCBSTot>"));
    assert!(m.xml.contains(
        "<IS><CSTIS>000</CSTIS><cClassTribIS>000001</cClassTribIS><gIS><vBCIS>880.00</vBCIS><gInfAlcool><pAlcool>5.0\
         </pAlcool></gInfAlcool><pIS>4.2000</pIS><vIS>36.96</vIS></gIS></IS>"
    ));
}

#[test]
fn as_recusas() {
    let j = casos();
    for c in j["erros"].as_array().unwrap() {
        let nome = c["nome"].as_str().unwrap();
        let e = recusa(&c["entrada"]);
        assert_eq!(e.campo, "IS", "{nome}: {e}");
        assert_eq!(e.regra, c["regra"].as_str().unwrap(), "{nome}: {e}");
    }
}

/// Os itens com o aviso do produto sujeito sem o grupo.
fn avisados(n: &Nota) -> Vec<u64> {
    rustnf::nfe::montagem::avisos(n)
        .into_iter()
        .filter(|a| a.tipo == TipoAviso::SemImpostoSeletivo)
        .map(|a| a.item.unwrap() as u64)
        .collect()
}

/// Os itens que a conferencia recusa com a 1013.
fn recusados(n: &Nota) -> Vec<u64> {
    conferir(n)
        .iter()
        .filter_map(|r| r.strip_prefix("1013-Rejeicao: "))
        .map(|r| {
            let (_, item) = r.split_once("[nItem: ").unwrap();
            item.trim_end_matches(']').parse().unwrap()
        })
        .collect()
}

fn em(n: &Nota, tp_amb: i64, dia: &str) -> Nota {
    let mut c = n.clone();
    c.tp_amb = tp_amb;
    c.emissao = chrono::DateTime::parse_from_rfc3339(&format!("{dia}T10:00:00-03:00")).unwrap();
    c
}

/// UB01-30 (1013): em homologacao a regra ja' vale nos dias dos casos, e a conferencia recusa os mesmos itens do aviso, com
/// a cobranca iniciada ou nao.
#[test]
fn produto_sujeito_sem_o_grupo() {
    let j = casos();
    for c in j["sem_o_grupo"].as_array().unwrap() {
        let mut n = ler(&c["entrada"]);
        assert_eq!(json!(avisados(&n)), c["itens"], "{}", c["nome"]);
        if n.tp_amb == 2 {
            assert_eq!(json!(recusados(&n)), c["itens"], "{}", c["nome"]);
            n.inicio_cobranca = INICIO_COBRANCA_PROPOSTO;
            assert_eq!(
                json!(recusados(&n)),
                c["itens"],
                "{} antes da cobranca",
                c["nome"]
            );
            assert_eq!(
                json!(avisados(&n)),
                c["itens"],
                "{} antes da cobranca",
                c["nome"]
            );
        } else {
            assert_eq!(recusados(&n), Vec::<u64>::new(), "{}", c["nome"]);
        }
    }
}

/// Em producao a regra vale em 15/03/2027: antes, so' o aviso, e so' com a cobranca iniciada (1o/3).
#[test]
fn a_1013_em_producao_vale_na_data_da_nt() {
    let j = casos();
    let mut n = ler(&caso(&j, "sem_o_grupo", "cerveja_sem_o_grupo"));
    n.inicio_cobranca = INICIO_COBRANCA_PROPOSTO;
    let nada = Vec::<u64>::new();
    for (dia, aviso, recusa) in [
        ("2027-02-28", &nada, &nada),
        ("2027-03-01", &vec![2], &nada),
        ("2027-03-14", &vec![2], &nada),
        ("2027-03-15", &vec![2], &vec![2]),
    ] {
        let n = em(&n, 1, dia);
        assert_eq!(&avisados(&n), aviso, "aviso em {dia}");
        assert_eq!(&recusados(&n), recusa, "recusa em {dia}");
    }
    // a mesma data no texto do aviso, para quem le antes dela
    let textos = rustnf::nfe::montagem::avisos(&em(&n, 1, "2027-03-10"));
    assert!(
        textos.iter().any(|a| a.mensagem.contains("15/03/2027")),
        "{textos:?}"
    );
}

/// So' a NF-e 55 (o "/65" esta' tachado na NT), e nao o produtor rural (excecao 2): com CPF e IE a nota ja' diz; com CNPJ, o
/// pedido diz.
#[test]
fn a_1013_nao_alcanca_a_nfce_nem_o_produtor_rural() {
    let j = casos();
    let e = caso(&j, "sem_o_grupo", "cerveja_sem_o_grupo");
    let boa = ler(&e);
    assert_eq!(recusados(&boa), [2]);
    let livre = |n: &Nota, quem: &str| {
        assert_eq!(recusados(n), Vec::<u64>::new(), "{quem}");
        assert_eq!(avisados(n), Vec::<u64>::new(), "{quem}");
    };
    let mut nfce = boa.clone();
    nfce.modelo = 65;
    livre(&nfce, "NFC-e");
    let mut rural = e.clone();
    rural["emit"]["produtor_rural"] = json!(true);
    assert_eq!(campos_desconhecidos(&rural), Vec::<String>::new());
    livre(&ler(&rural), "produtor rural com CNPJ");
    assert!(!montar(&ler(&rural)).unwrap().xml.contains("rural"));
    rural["emit"]["produtor_rural"] = json!("sim");
    assert!(nota_de_json(&rural).is_err());
    let mut cpf = boa.clone();
    cpf.emit.documento = "529.982.247-25".into();
    assert!(cpf.emit.ie.is_some());
    livre(&cpf, "CPF com IE");
    for ie in [None, Some("ISENTO".to_string())] {
        cpf.emit.ie = ie;
        assert_eq!(recusados(&cpf), [2], "CPF sem inscricao: {:?}", cpf.emit.ie);
    }
}

/// Entre a data da regra e a cobranca, o item com o grupo segue avisado de que o `vIS` ainda nao soma.
#[test]
fn o_aviso_do_vis_antes_da_cobranca_continua_com_a_regra_em_vigor() {
    let j = casos();
    let e = caso(&j, "casos", "cerveja_fabricante_e_item_comum");
    // em homologacao a regra ja' vale em 2/2/2027
    let mut n = em(&ler(&e), 2, "2027-02-02");
    n.inicio_cobranca = INICIO_COBRANCA_PROPOSTO;
    assert!(rustnf::nfe::montagem::avisos(&n)
        .iter()
        .any(|a| a.tipo == TipoAviso::SeletivoAntesDaCobranca));
}

/// A cobranca do IS comeca com a do IBS e da CBS: com o inicio em 1o/3/2027, a nota de 2/2 leva o grupo e o `ISTot`, e o
/// `vItem` e o `vNFTot` ficam sem o `vIS`. O aviso diz desde quando ele se cobra.
#[test]
fn antes_da_cobranca_o_vis_nao_soma() {
    let j = casos();
    let mut n = ler(&caso(&j, "casos", "pequeno_produtor_sem_ibscbs"));
    let avisou = |n: &Nota| {
        montar(n)
            .unwrap()
            .avisos
            .iter()
            .any(|a| a.tipo == TipoAviso::SeletivoAntesDaCobranca && a.item == Some(1))
    };
    assert!(!avisou(&n));
    n.inicio_cobranca = INICIO_COBRANCA_PROPOSTO;
    for it in &mut n.itens {
        // no periodo de testes o PIS e a COFINS seguem no item (Q01-20 e S01-20)
        let zero = || rustnf::nfe::montagem::PisCofins {
            cst: "07".into(),
            vbc: None,
            aliquota: None,
            valor: None,
        };
        it.pis = Some(zero());
        it.cofins = Some(zero());
    }
    let m = montar(&n).unwrap();
    for (caminho, texto) in [
        ("det[1]/imposto/IS/gIS/vIS", "29.57"),
        ("total/ISTot/vIS", "29.57"),
        ("det[1]/vItem", "1000.00"),
        ("total/vNFTot", "1050.00"),
    ] {
        assert_eq!(no(&m.xml, caminho).as_deref(), Some(texto), "{caminho}");
    }
    assert!(avisou(&n));
}

/// O grupo pronto vale para a nota e o item com que foi calculado: trocado o NCM, o EXTIPI, o modelo ou o dia, a montagem
/// manda calcular de novo.
#[test]
fn o_grupo_e_deste_item_e_desta_nota() {
    let j = casos();
    let e = caso(&j, "casos", "pequeno_produtor_sem_ibscbs");
    let boa = ler(&e);
    montar(&boa).unwrap();
    let diz = |n: &Nota, texto: &str| {
        let erro = montar(n).unwrap_err();
        assert!(
            erro.campo == "IS" && erro.mensagem.contains(texto),
            "{texto}: {erro}"
        );
    };
    let mut n = boa.clone();
    n.itens[0].ncm = "22021000".into();
    diz(&n, "o NCM '22030000' e a nota tem '22021000'");
    let mut n = boa.clone();
    n.itens[0].extipi = Some("01".into());
    diz(&n, "o EXTIPI '' e a nota tem '001'");
    let mut n = boa.clone();
    n.emissao += chrono::Duration::days(1);
    diz(&n, "a data '2027-02-02' e a nota tem '2027-02-03'");
}

/// O `mes_ref` que o pedido nao traz sai da chave da nota referenciada; o grupo vale pela tabela daquele mes.
#[test]
fn o_mes_da_nota_referenciada() {
    let j = casos();
    let n = ler(&caso(&j, "casos", "devolucao_mes_da_referenciada"));
    let s = n.itens[0].seletivo.as_ref().unwrap();
    assert_eq!(s.data, "2027-05-03");
    assert!(s.mes_ref.as_deref().is_some_and(|m| m < "2027-05"), "{s:?}");
    // a nota referenciada do item (marco) vale no lugar da do cabecalho (fevereiro)
    assert_eq!(s.mes_ref.as_deref(), Some("2027-02"));
    let mut n = n.clone();
    let marco = "35270311222333000181550010000000111876543210";
    n.itens[0].dfe_ref = Some((marco.into(), Some(1)));
    n.itens[0].seletivo.as_mut().unwrap().mes_ref = Some("2027-03".into());
    let m = montar(&n);
    assert!(m.is_ok(), "{:?}", m.err());
    // a mesma nota como venda comum: sem nota referenciada na regra, sem mes
    let mut e = caso(&j, "casos", "pequeno_produtor_sem_ibscbs");
    e["refs_nfe"] = json!([]);
    assert_eq!(ler(&e).itens[0].seletivo.as_ref().unwrap().mes_ref, None);
}

/// A previsao de vigencia muda so' o dia da nota: o grupo do item acompanha, e nenhuma data acusa o calculo de outra. O
/// pedido relido antes do leiaute novo e' recusado pela data (225).
#[test]
fn a_previsao_acompanha_o_grupo() {
    let j = casos();
    let e = caso(&j, "casos", "pequeno_produtor_sem_ibscbs");
    let n = ler(&e);
    let ms = previsao(&n, n.emissao.date_naive(), 90);
    assert!(!ms.is_empty());
    for m in &ms {
        let textos: Vec<&str> = m.novas.iter().map(|r| r.texto.as_str()).collect();
        assert!(
            !m.parcial && !textos.iter().any(|t| t.contains("Imposto Seletivo")),
            "{} {textos:?}",
            m.dia
        );
    }
    // o 200013 (pequeno produtor) vence em 31/12/2027: a virada para 2028 recusa, no grupo pronto tambem
    let dezembro = chrono::NaiveDate::from_ymd_opt(2027, 12, 20).unwrap();
    let ms = previsao(&n, dezembro, 400);
    let virada = ms
        .iter()
        .find(|m| m.dia.to_string() == "2028-01-01")
        .unwrap();
    assert!(
        virada.novas.iter().any(|r| r.texto.contains("1017")),
        "{virada:?}"
    );
    // a recusa cita o dia conferido: em 2029 ela e' a mesma, nem nova nem resolvida
    let seguinte = ms
        .iter()
        .find(|m| m.dia.to_string() == "2029-01-01")
        .unwrap();
    assert!(!seguinte.afeta(), "{seguinte:?}");
    // o mesmo com o dia em dd/mm/aaaa (506: a saida antes da emissao)
    let mut antes = n.clone();
    antes.saida = Some(antes.emissao - chrono::Duration::days(1));
    let texto = "Data de Saida menor que a Data de Emissao";
    assert!(conferir(&antes).iter().any(|r| r.contains(texto)));
    for m in previsao(&antes, antes.emissao.date_naive(), 90) {
        let mut mudou = m.novas.iter().chain(&m.resolvidas);
        assert!(!mudou.any(|r| r.texto.contains(texto)), "{m:?}");
    }
    let hoje = chrono::NaiveDate::from_ymd_opt(2027, 1, 20).unwrap();
    let ms = previsao_do_pedido(&e, hoje, 20).unwrap();
    let no_dia = ms
        .iter()
        .find(|m| {
            m.regras.iter().any(|r| r.chave == "nt2026_013.campos")
                && m.dia.to_string() == "2027-02-02"
        })
        .unwrap();
    assert!(no_dia.novas.is_empty(), "{no_dia:?}");
}
