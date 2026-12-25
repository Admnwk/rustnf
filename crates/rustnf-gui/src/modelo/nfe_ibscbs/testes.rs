// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O IBS e a CBS do regime normal na Nova NF-e e no Caixa, com a nota montada pela aplicacao no dia de cada caso (as
//! contas esperadas sao feitas a' mao: 2026, CBS 0,9% e IBS 0,1%; da cobranca em diante, CBS 10,4% e IBS 0,05% + 0,05%).

use chrono::{DateTime, NaiveDate, Utc};
use rustnf::nfe::montagem;
use rustnf_app::cadastros::{IbsCbsDoProduto, Produto as ProdutoDoCadastro};
use rustnf_app::nfe::preparar;
use rustnf_app::notas::nfe::{NotasNfe, Registro};

use super::*;
use crate::modelo::nfce_caixa::{item_do_produto, Cupom};
use crate::modelo::nfce_correcao::cupom_da_recusada;
use crate::modelo::nfe_fiscal::Pagamento;
use crate::modelo::nfe_modelo::ModeloNfe;
use crate::modelo::nfe_nova::testes::{config_de, contexto, dados_basicos, item};
use crate::modelo::nfe_pedido::pedido;
use crate::modelo::nfe_pendencias::pendencias;
use crate::modelo::nfe_produtos::{Cadastro, Produto};
use crate::testes_comuns::PastaTemporaria;

const TESTE: &str = "2026-12-28";
const VESPERA: &str = "2027-02-28";
const COBRADO: &str = "2027-03-20";
const REGIME: &str = "nao_cumulativo";

fn no_dia(crt: u8, d: &str) -> ContextoNfe {
    ContextoNfe {
        hoje: NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap(),
        ..contexto(crt, RegimePisCofins::da_config(REGIME))
    }
}

fn montada(p: Value, c: &ContextoNfe, doc: Documento) -> Result<montagem::Montada, String> {
    let pasta = PastaTemporaria::nova("nfe-ibscbs");
    let config = config_de(&pasta, c.crt, REGIME);
    let agora: DateTime<Utc> = format!("{}T15:00:00Z", dia(c)).parse().unwrap();
    let p = if doc == Documento::Nfce {
        let mut p = p;
        p["modelo"] = json!(65);
        let notas = rustnf_app::nfce::abrir_pasta(pasta.caminho()).unwrap();
        preparar(&config.como_nfce(), Some(&notas), p, agora, true, false)
    } else {
        let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
        preparar(&config, Some(&notas), p, agora, true, false)
    };
    montagem::montar(&p.map_err(|e| e.mensagem())?.nota).map_err(|e| e.to_string())
}

fn nfe(d: &DadosNfe, c: &ContextoNfe) -> montagem::Montada {
    let p = pedido(d, c).unwrap_or_else(|p| panic!("{p:?}"));
    montada(p, c, Documento::Nfe).unwrap_or_else(|e| panic!("{e}"))
}

fn nfce(cupom: &Cupom, c: &ContextoNfe) -> montagem::Montada {
    let p = cupom.pedido(c).unwrap_or_else(|p| panic!("{p:?}"));
    montada(p, c, Documento::Nfce).unwrap_or_else(|e| panic!("{e}"))
}

fn tag<'a>(xml: &'a str, nome: &str) -> &'a str {
    let i = xml
        .find(&format!("<{nome}>"))
        .unwrap_or_else(|| panic!("sem {nome}: {xml}"));
    let resto = &xml[i + nome.len() + 2..];
    &resto[..resto.find("</").unwrap()]
}

/// R$ 100,00 de cafe com 18% de ICMS.
fn cafe() -> ItemNfe {
    ItemNfe {
        aliquota_icms: "18".into(),
        ..item("Cafe torrado 500g", "10", "10,00")
    }
}

fn venda(i: ItemNfe) -> DadosNfe {
    DadosNfe {
        itens: vec![i],
        ..dados_basicos()
    }
}

fn produto(codigo: &str, valor: &str, icms: &str) -> Produto {
    let mut p = Produto {
        codigo: codigo.into(),
        descricao: format!("Produto {codigo}"),
        valor: valor.into(),
        ncm: "09012100".into(),
        ..Produto::default()
    };
    p.fixado.aliquota_icms = icms.into();
    p
}

#[test]
fn a_base_no_periodo_de_testes_tira_o_icms_o_pis_e_a_cofins() {
    let d = venda(cafe());
    for dia in [TESTE, VESPERA] {
        let c = no_dia(3, dia);
        let m = nfe(&d, &c);
        // 100,00 - 18,00 - 1,65 - 7,60 = 72,75; em 2026, 0,9% = 0,65 (0,65475)
        assert!(m.xml.contains("<gIBSCBS><vBC>72.75</vBC>"), "{}", m.xml);
        assert_eq!(tag(&m.xml, "cClassTrib"), "000001");
        assert_eq!(tag(&m.xml, "vPag"), "100.00");
        assert_eq!(d.totais(&c).total, 10_000);
    }
    assert_eq!(tag(&nfe(&d, &no_dia(3, TESTE)).xml, "vCBS"), "0.65");
}

#[test]
fn da_cobranca_em_diante_a_nova_nfe_soma_por_fora() {
    let mut d = venda(cafe());
    let c = no_dia(3, COBRADO);
    // base 82,00: CBS 8,53 (8,528) e IBS 0,04 + 0,04
    let t = d.totais(&c);
    assert_eq!((t.produtos, t.ibs_cbs, t.total), (10_000, 861, 10_861));
    let m = nfe(&d, &c);
    assert!(m.xml.contains("<gIBSCBS><vBC>82.00</vBC>"), "{}", m.xml);
    assert_eq!(tag(&m.xml, "vNFTot"), "108.61");
    assert_eq!(tag(&m.xml, "vPag"), "108.61");
    d.pagamento = Pagamento::APrazo;
    d.parcelas = "2".into();
    d.primeiro_vencimento = "20/04/2027".into();
    let p: i64 = d.parcelas_da_nota(&c).iter().map(|(v, _)| v).sum();
    assert_eq!(p, 10_861);
    assert_eq!(tag(&nfe(&d, &c).xml, "vNFTot"), "108.61");
}

#[test]
fn o_difal_e_o_fundo_de_pobreza_saem_da_base() {
    let mut i = cafe();
    i.aliquota_icms = "7".into();
    i.difal_aliquota = "20,5".into();
    i.difal_fcp = "2".into();
    let mut d = venda(i);
    d.entrega = crate::modelo::nfe_fiscal::Entrega::Propria;
    d.cod_municipio = "2927408".into();
    d.cep = "40020000".into();
    let m = nfe(&d, &no_dia(3, COBRADO));
    assert_eq!(tag(&m.xml, "vICMSUFDest"), "13.50");
    assert_eq!(tag(&m.xml, "vFCPUFDest"), "2.00");
    // 100,00 - 7,00 - 13,50 - 2,00
    assert!(m.xml.contains("<gIBSCBS><vBC>77.50</vBC>"), "{}", m.xml);
}

#[test]
fn so_o_regime_normal_e_quem_nao_tem_inscricao_levam_o_grupo() {
    for crt in [1, 2, 4] {
        assert!(!leva_o_grupo(&no_dia(crt, COBRADO)), "{crt}");
    }
    let d = venda(item("Cafe", "1", "10,00"));
    let c = no_dia(1, COBRADO);
    let p = pedido(&d, &c).unwrap();
    assert!(p["itens"][0].get("ibscbs").is_none());
    assert_eq!(d.totais(&c).total, 1_000);
}

#[test]
fn a_classificacao_que_nao_serve_e_pendencia_na_nota_e_no_caixa() {
    let c = no_dia(3, COBRADO);
    for (class, texto) in [
        ("12345", "não serve"),
        ("999999", "999999"),
        // diferimento e combustivel pedem o que a janela nao pergunta
        ("510001", "510001"),
        ("620001", "620001"),
    ] {
        let mut i = cafe();
        i.class_trib = class.into();
        let p = pendencias(&venda(i.clone()), &c);
        assert_eq!(p.len(), 1, "{class}: {p:?}");
        assert!(p[0].mensagem.contains(texto), "{p:?}");
        let mut cupom = Cupom::default();
        cupom.adicionar(i, 1000);
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let p = cupom.pendencias(&c);
        assert_eq!(p.len(), 1, "{class}: {p:?}");
        assert!(p[0].mensagem.contains(texto), "{p:?}");
    }
}

#[test]
fn no_caixa_o_cliente_paga_o_preco_da_etiqueta() {
    let mut cupom = Cupom::default();
    cupom.adicionar(item_do_produto(&produto("A", "10,00", "18")), 2000);
    assert!(cupom.pagar(Pagamento::Dinheiro, 5000));
    for dia in [TESTE, VESPERA, COBRADO] {
        let m = nfce(&cupom, &no_dia(3, dia));
        assert_eq!(m.totais["vNFTot"], "20.00", "{dia}: {:?}", m.totais);
        assert_eq!(tag(&m.xml, "vTroco"), "30.00");
        if dia != COBRADO {
            assert_eq!(tag(&m.xml, "vUnCom"), "10.0000000000");
            assert_eq!(m.totais["vNF"], "20.00");
        }
    }
    let m = nfce(&cupom, &no_dia(3, COBRADO));
    // 18,41 - 3,31 de ICMS = 15,10 de base; CBS 1,57 e IBS 0,01 + 0,01
    assert_eq!(m.totais["vNF"], "18.41", "{:?}", m.totais);
    assert_eq!(tag(&m.xml, "vUnCom"), "9.2050000000");
    assert!(m.xml.contains("<gIBSCBS><vBC>15.10</vBC>"), "{}", m.xml);
    assert_eq!(tag(&m.xml, "vCBS"), "1.57");
}

/// Precos, pesos e descontos variados: o total do cupom e' sempre a soma das etiquetas menos o desconto, a nota fecha na
/// montagem, e o cupom recusado volta com a mesma venda.
#[test]
fn todo_cupom_fecha_e_volta_igual_na_correcao() {
    let c = no_dia(3, COBRADO);
    let cadastro = [
        produto("A", "10,00", "18"),
        produto("B", "3,03", "0,01"),
        produto("C", "39,90", "7"),
        Produto {
            class_trib: "200034".into(),
            ..produto("D", "7,49", "12")
        },
        Produto {
            class_trib: "200003".into(),
            ..produto("E", "5,99", "7")
        },
    ];
    for (quantidades, desconto) in [
        ([1000, 1000, 350, 3000, 1000], ""),
        ([7000, 13000, 1255, 1000, 2000], "4,37"),
        ([1000, 2000, 5, 17000, 40000], "0,01"),
        ([99000, 1000, 1000, 1000, 1000], "123,45"),
    ] {
        let mut cupom = Cupom::default();
        for (p, q) in cadastro.iter().zip(quantidades) {
            cupom.adicionar(item_do_produto(p), q);
        }
        cupom.desconto = desconto.into();
        let total = cupom.totais().total;
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let m = nfce(&cupom, &c);
        assert_eq!(m.totais["vNFTot"], decimal(total), "{quantidades:?}");
        assert!(m.totais["vNF"] != m.totais["vNFTot"]);

        let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        let linha = Registro {
            serie: "1".into(),
            numero: "7".into(),
            emissao: COBRADO.into(),
            ..Registro::default()
        };
        let (volta, avisos) = cupom_da_recusada(&nota, &linha, &cadastro, 3).unwrap();
        assert_eq!(avisos, Vec::<String>::new());
        assert_eq!(volta.totais(), cupom.totais(), "{quantidades:?}");
        for (a, b) in volta.itens.iter().zip(&cupom.itens) {
            assert_eq!(a.valor, b.valor);
        }
        let outra = nfce(&volta, &c);
        assert_eq!(outra.totais, m.totais);
        // sem o produto em Produtos, o preco sai da nota e o total e' o mesmo
        let (volta, avisos) = cupom_da_recusada(&nota, &linha, &[], 3).unwrap();
        assert_eq!(avisos.len(), cadastro.len(), "{avisos:?}");
        assert_eq!(volta.totais().total, total);
        assert_eq!(volta.itens[3].class_trib, "200034");
    }
}

#[test]
fn o_cupom_impresso_mostra_o_preco_da_etiqueta() {
    for desconto in ["", "5,00"] {
        cupom_impresso(desconto);
    }
}

fn cupom_impresso(desconto: &str) {
    let mut cupom = Cupom::default();
    for (p, q) in [
        (produto("A", "10,00", "18"), 2000),
        (produto("C", "39,90", "7"), 350),
        (produto("D", "7,49", "12"), 3000),
    ] {
        cupom.adicionar(item_do_produto(&p), q);
    }
    cupom.desconto = desconto.into();
    assert!(cupom.pagar(Pagamento::Pix, 0));
    let m = nfce(&cupom, &no_dia(3, COBRADO));
    let qr = "<infNFeSupl><qrCode>https://www.homologacao.nfce.fazenda.sp.gov.br/qrcode?p=1|3|2</qrCode>\
              <urlChave>https://www.homologacao.nfce.fazenda.sp.gov.br/consulta</urlChave></infNFeSupl></NFe>";
    let i = m.xml.find("Id=\"NFe").unwrap() + 7;
    let xml = format!(
        "<nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"4.00\">{}<protNFe versao=\"4.00\"><infProt>\
         <tpAmb>2</tpAmb><verAplic>T</verAplic><chNFe>{}</chNFe><dhRecbto>2027-03-20T12:00:00-03:00</dhRecbto>\
         <nProt>135260000000100</nProt><digVal>EmFBiKHM/5Jeb43AVoQTGc5s1JM=</digVal><cStat>100</cStat>\
         <xMotivo>Autorizado o uso da NF-e</xMotivo></infProt></protNFe></nfeProc>",
        m.xml.replace("</NFe>", qr),
        &m.xml[i..i + 44]
    );
    let nota = rustnf::nfe::ler(xml.as_bytes()).unwrap();
    let doc = rustnf::danfce::dados_da_nfe(&nota, &rustnf::danfce::Opcoes::default()).unwrap();
    assert!(!doc.precos_sem_tributos);
    let linhas: Vec<(&str, &str)> = (doc.itens.iter().flatten())
        .map(|i| (i.valor_unitario.as_str(), i.valor_total.as_str()))
        .collect();
    let etiquetas = [("10,00", "20,00"), ("39,90", "13,97"), ("7,49", "22,47")];
    assert_eq!(linhas, etiquetas);
    assert_eq!(doc.totais.valor_total, "56,44");
    let descontado = Some(desconto.to_string()).filter(|d| !d.is_empty());
    assert_eq!(doc.totais.desconto, descontado);
}

#[test]
fn a_classificacao_vai_e_volta_do_cadastro() {
    let gravado = ProdutoDoCadastro {
        codigo: "R1".into(),
        descricao: "Remedio".into(),
        ncm: "30049099".into(),
        ibscbs: Some(IbsCbsDoProduto {
            cst: "200".into(),
            cclass_trib: "200034".into(),
        }),
        ..ProdutoDoCadastro::default()
    };
    let mut p = Produto::do_cadastro(&gravado, 3);
    assert_eq!(p.class_trib, "200034");
    assert_eq!(p.para_item().class_trib, "200034");
    let volta = |p: &Produto| p.para_cadastro("R1".into(), Some(&gravado), 3).ibscbs;
    assert_eq!(volta(&p), gravado.ibscbs);
    p.class_trib = "000001".into();
    assert_eq!(volta(&p).unwrap().cst, "000");
    p.class_trib.clear();
    assert_eq!(volta(&p), None);

    // o produto digitado na nota sem a classificacao nao apaga a do cadastro
    let cadastro = Cadastro {
        produtos: vec![Produto {
            class_trib: "200034".into(),
            ..produto("A", "10,00", "18")
        }],
    };
    let mut i = cadastro.produtos[0].para_item();
    i.do_cadastro = false;
    i.guardar = true;
    i.valor = "11,00".into();
    i.class_trib.clear();
    assert_eq!(cadastro.novos_da_nota(&[i])[0].class_trib, "200034");
}

#[test]
fn a_nota_anterior_como_modelo_traz_a_classificacao() {
    for (class, volta) in [("200034", "200034"), ("", "")] {
        let mut i = cafe();
        i.class_trib = class.into();
        let m = nfe(&venda(i), &no_dia(3, TESTE));
        let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        assert_eq!(ModeloNfe::da_nfe(&nota, 3).dados.itens[0].class_trib, volta);
    }
}

#[test]
fn o_unitario_tem_ate_dez_casas_e_no_minimo_duas() {
    assert_eq!(unitario(1_000, 2_000, 1_841), "9.205");
    assert_eq!(unitario(1_000, 1_000, 1_000), "10.00");
    assert_eq!(unitario(40, 120, 100), "0.3333333333");
    assert_eq!(unitario(40, 120, 109), "0.3633333333");
    assert_eq!(unitario(40, 120, 110), "0.3666666667");
    // 0,350 de 39,90 = 13,97: o unitario segue os 39,90, e nao os 13,97 arredondados
    assert_eq!(unitario(3_990, 1_397, 1_270), "36.2727272727");
}
