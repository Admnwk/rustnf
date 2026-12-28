// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O IBS e a CBS do regime normal na Nova NF-e e no Caixa, com a nota montada pela aplicacao no dia de cada caso (as
//! contas esperadas sao feitas a' mao: 2026, CBS 0,9% e IBS 0,1%; de 2027 em diante, CBS 10,4% e IBS 0,05% + 0,05%).

use chrono::{DateTime, NaiveDate, Utc};
use rustnf::nfe::montagem;
use rustnf_app::cadastros::{IbsCbsDoProduto, Produto as ProdutoDoCadastro};
use rustnf_app::nfe::preparar;
use rustnf_app::notas::nfe::{NotasNfe, Registro};

use super::*;
use crate::modelo::nfce_caixa::{item_do_produto, Cupom};
use crate::modelo::nfce_correcao::cupom_da_recusada;
use crate::modelo::nfe_campos::CampoItem;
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
    let mut config = config_de(&pasta, c.crt, REGIME);
    if let Some(desde) = c.regular_desde {
        config.nfe.ibscbs_regular_desde = desde.to_string();
    }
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

/// O valor e o desconto de cada item: a correcao de um cupom nao os muda.
fn por_item(m: &montagem::Montada) -> Vec<(String, Option<String>)> {
    let n = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let texto = |d: rustnf::nfe::Decimal| d.to_string();
    (n.itens.iter())
        .map(|i| (texto(i.valor_produto.unwrap()), i.desconto.map(texto)))
        .collect()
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
        // 100,00 - 18,00 - 1,65 - 7,60 = 72,75
        assert!(m.xml.contains("<gIBSCBS><vBC>72.75</vBC>"), "{}", m.xml);
        assert_eq!(tag(&m.xml, "cClassTrib"), "000001");
        assert_eq!(tag(&m.xml, "vPag"), "100.00");
        assert_eq!(d.totais(&c).total, 10_000);
    }
    // em 2026, 0,9% = 0,65 (0,65475); em fevereiro de 2027, 10,4% = 7,57 (7,566), ainda fora do total
    assert_eq!(tag(&nfe(&d, &no_dia(3, TESTE)).xml, "vCBS"), "0.65");
    let m = nfe(&d, &no_dia(3, VESPERA));
    assert_eq!(tag(&m.xml, "vCBS"), "7.57");
    assert_eq!(tag(&m.xml, "vNFTot"), "100.00");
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

/// O imposto maior que a venda e' problema da aliquota, e nao da classificacao.
#[test]
fn a_base_negativa_diz_o_que_conferir() {
    let mut i = cafe();
    i.aliquota_icms = "95".into();
    let p = pendencias(&venda(i.clone()), &no_dia(3, TESTE));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].mensagem.contains("passam do valor da venda"), "{p:?}");
    // tambem quando faltam so' centavos: 1,00 - 0,95 - 0,02 - 0,08
    i.quantidade = "1".into();
    i.valor = "1,00".into();
    let p = pendencias(&venda(i.clone()), &no_dia(3, TESTE));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].mensagem.contains("passam do valor da venda"), "{p:?}");
    // sem o PIS e a COFINS na conta, os 95% cabem
    assert_eq!(pendencias(&venda(i), &no_dia(3, COBRADO)), Vec::new());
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
        let (volta, avisos) = cupom_da_recusada(&nota, &linha, &cadastro, &c).unwrap();
        assert_eq!(avisos, Vec::<String>::new());
        assert_eq!(volta.totais(), cupom.totais(), "{quantidades:?}");
        for (a, b) in volta.itens.iter().zip(&cupom.itens) {
            assert_eq!(a.valor, b.valor);
        }
        let outra = nfce(&volta, &c);
        assert_eq!(outra.totais, m.totais);
        assert_eq!(por_item(&outra), por_item(&m));
        // sem o produto em Produtos, o preco sai da nota e o total e' o mesmo
        let (mut volta, avisos) = cupom_da_recusada(&nota, &linha, &[], &c).unwrap();
        assert_eq!(avisos.len(), cadastro.len(), "{avisos:?}");
        assert_eq!(volta.totais().total, total);
        // a descricao do primeiro item e' o texto de homologacao, que nao volta: a pessoa a digita
        volta.itens[0].descricao = "Produto A".into();
        // o rateio do desconto pode levar um centavo de um item a outro, como a conferencia da correcao aceita
        let outra = nfce(&volta, &c);
        assert_eq!(outra.totais["vDesc"], m.totais["vDesc"]);
        let desc = |d: &Option<String>| {
            let d = d.as_deref().unwrap_or("0.00").replace('.', "");
            d.parse::<i64>().unwrap()
        };
        for (a, b) in por_item(&outra).iter().zip(&por_item(&m)) {
            assert_eq!(a.0, b.0);
            assert!((desc(&a.1) - desc(&b.1)).abs() <= 1, "{a:?} {b:?}");
        }
        assert_eq!(volta.itens[3].class_trib, "200034");
    }
}

/// O cupom recusado por falta do grupo (1115), de um produto fora do cadastro: a correcao diz que ele sai com a integral.
#[test]
fn a_correcao_diz_que_o_grupo_que_faltava_sai_com_a_integral() {
    for (crt, sem_grupo, diz) in [(3, true, true), (3, false, false), (1, true, false)] {
        let c = no_dia(3, TESTE);
        let mut cupom = Cupom::default();
        cupom.adicionar(item_do_produto(&produto("A", "10,00", "18")), 1000);
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let mut xml = nfce(&cupom, &c).xml;
        if sem_grupo {
            let (i, f) = (
                xml.find("<IBSCBS>").unwrap(),
                xml.find("</IBSCBS>").unwrap(),
            );
            xml.replace_range(i..f + "</IBSCBS>".len(), "");
        }
        let nota = rustnf::nfe::ler(xml.as_bytes()).unwrap();
        let linha = Registro {
            numero: "7".into(),
            emissao: TESTE.into(),
            ..Registro::default()
        };
        let (_, avisos) = cupom_da_recusada(&nota, &linha, &[], &no_dia(crt, TESTE)).unwrap();
        assert_eq!(
            avisos.iter().any(|a| a.contains("000001")),
            diz,
            "{crt} {sem_grupo} {avisos:?}"
        );
    }
}

/// O cupom da cobranca que saiu sem o grupo levou o preco da etiqueta inteiro. Com o grupo, o imposto sai desse preco e o valor da
/// nota muda, o que a correcao nao pode: o Caixa diz isso ao abrir. Onde o valor nao muda, nao diz nada.
#[test]
fn a_correcao_que_mudaria_o_valor_por_falta_do_grupo_se_avisa_na_abertura() {
    let feita = no_dia(3, TESTE);
    for (dia, class, muda) in [
        (TESTE, "", false),
        (VESPERA, "", false),
        (COBRADO, "", true),
        // cesta basica: a aliquota e' zero, e o preco nao muda
        (COBRADO, "200003", false),
    ] {
        let cadastro = [Produto {
            class_trib: class.into(),
            ..produto("A", "10,00", "18")
        }];
        let mut cupom = Cupom::default();
        cupom.adicionar(item_do_produto(&cadastro[0]), 1000);
        assert!(cupom.pagar(Pagamento::Pix, 0));
        // no periodo de testes o preco vai inteiro, como na nota sem o grupo
        let m = nfce(&cupom, &feita);
        let (i, f) = (
            m.xml.find("<IBSCBS>").unwrap(),
            m.xml.find("</IBSCBS>").unwrap(),
        );
        let mut xml = m.xml.clone();
        xml.replace_range(i..f + "</IBSCBS>".len(), "");
        let nota = rustnf::nfe::ler(xml.as_bytes()).unwrap();
        let linha = Registro {
            serie: "1".into(),
            numero: "7".into(),
            emissao: dia.into(),
            ..Registro::default()
        };
        let c = no_dia(3, dia);
        let (volta, avisos) = cupom_da_recusada(&nota, &linha, &cadastro, &c).unwrap();
        assert_eq!(volta.totais().total, 1000);
        // o que a emissao faria com o valor do item
        assert_eq!(
            por_item(&nfce(&volta, &c)) != por_item(&m),
            muda,
            "{dia} {class}"
        );
        assert_eq!(
            avisos.iter().any(|a| a.contains("sem o IBS e a CBS")),
            muda,
            "{dia} {class} {avisos:?}"
        );
    }
}

/// Na cobranca, a lista, o detalhe, a planilha e os totais dizem o que o cliente paga (o `vNFTot`), como o DANFE. Em 2026 os dois
/// totais sao iguais e nada muda.
#[test]
fn a_nota_guardada_mostra_o_total_com_o_ibs_e_a_cbs() {
    use crate::modelo::nfe_detalhe::LeituraNfe;
    use crate::modelo::nfe_lista::LinhaNfe;
    use rustnf_app::notas::nfe::{csv, Situacao};
    for (dia, total, por_fora) in [(TESTE, "100,00", ""), (COBRADO, "108,61", "8,61")] {
        let m = nfe(&venda(cafe()), &no_dia(3, dia));
        let lida = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        let r = Registro::da_nfe(&lida, Situacao::Autorizada);
        assert_eq!(r.valor, total.replace(',', "."));
        assert_eq!(LinhaNfe::do_registro(&r).valor, total);
        assert!(csv(std::slice::from_ref(&r)).contains(&format!(";{total};")));
        let somado = rustnf_app::notas::Totais::da_nfe([&r]);
        assert_eq!(somado.valor_autorizado.to_string(), r.valor);
        let l = LeituraNfe::do_xml(Some(&m.xml), &r);
        let d = l.detalhe();
        assert_eq!((d.total.as_str(), d.por_fora.as_str()), (total, por_fora));
        assert_eq!(d.total_produtos, "100,00");
    }
}

/// Uma nota de R$ 10,00 com `desconto`, recusada, e o preco que Produtos tem agora: o total do cupom nao muda.
#[test]
fn o_preco_que_mudou_em_produtos_nao_muda_o_total_da_correcao() {
    let c = no_dia(3, COBRADO);
    for (desconto, agora) in [
        ("0,01", "9,98"),
        ("0,01", "9,99"),
        ("0,02", "10,01"),
        ("", "9,99"),
    ] {
        let mut cupom = Cupom::default();
        cupom.adicionar(item_do_produto(&produto("A", "10,00", "18")), 1000);
        cupom.desconto = desconto.into();
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let m = nfce(&cupom, &c);
        let antes = por_item(&m);
        let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        let linha = Registro {
            serie: "1".into(),
            numero: "7".into(),
            emissao: COBRADO.into(),
            ..Registro::default()
        };
        let (volta, avisos) =
            cupom_da_recusada(&nota, &linha, &[produto("A", agora, "18")], &c).unwrap();
        assert_eq!(avisos, Vec::<String>::new());
        assert_eq!(
            volta.totais().total,
            cupom.totais().total,
            "{desconto} {agora}"
        );
        assert_eq!(por_item(&nfce(&volta, &c)), antes, "{desconto} {agora}");
        // o ICMS tambem mudou: a emissao recusa a correcao, mas o cupom nao mostra outro total
        let outro = [produto("A", agora, "7")];
        let (volta, _) = cupom_da_recusada(&nota, &linha, &outro, &c).unwrap();
        assert_eq!(volta.totais().total, cupom.totais().total);
    }
}

/// O item pesado volta com o preco da etiqueta mesmo depois de o preco de Produtos mudar: o total arredondado daria 39,91.
#[test]
fn o_item_pesado_volta_com_o_preco_da_etiqueta() {
    let c = no_dia(3, COBRADO);
    for desconto in ["", "1,00"] {
        let mut cupom = Cupom::default();
        cupom.adicionar(item_do_produto(&produto("C", "39,90", "7")), 350);
        cupom.desconto = desconto.into();
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let m = nfce(&cupom, &c);
        let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        let linha = Registro {
            numero: "7".into(),
            emissao: COBRADO.into(),
            ..Registro::default()
        };
        let hoje = [produto("C", "45,00", "7")];
        let (volta, avisos) = cupom_da_recusada(&nota, &linha, &hoje, &c).unwrap();
        assert_eq!(avisos, Vec::<String>::new());
        assert_eq!(volta.itens[0].valor, "39,90", "{desconto}");
        assert_eq!(por_item(&nfce(&volta, &c)), por_item(&m));
    }
}

/// O preco que nao volta em 2 casas leva junto o desconto, que na nota esta' sem o imposto: o aviso pede os dois.
#[test]
fn o_preco_que_nao_volta_pede_tambem_o_desconto() {
    let c = no_dia(3, COBRADO);
    let mut cupom = Cupom::default();
    cupom.adicionar(item_do_produto(&produto("A", "10,00", "18")), 7000);
    cupom.desconto = "5,00".into();
    assert!(cupom.pagar(Pagamento::Pix, 0));
    let mut nota = rustnf::nfe::ler(nfce(&cupom, &c).xml.as_bytes()).unwrap();
    let linha = Registro {
        numero: "7".into(),
        emissao: COBRADO.into(),
        ..Registro::default()
    };
    // a quantidade de 4 casas nao cabe no Caixa
    nota.itens[0].quantidade = rustnf::nfe::Decimal::ler("7.0001");
    let (volta, avisos) = cupom_da_recusada(&nota, &linha, &[], &c).unwrap();
    assert!(
        avisos[0].contains("Digite o preço") && avisos[0].contains("confira o desconto"),
        "{avisos:?}"
    );
    assert_eq!(
        (volta.itens[0].valor.as_str(), volta.desconto.as_str()),
        ("", "")
    );
}

/// Sem o regime do PIS e da COFINS nas Configuracoes, o cupom do regime normal sairia com os dois zerados.
#[test]
fn o_caixa_sem_o_regime_do_pis_e_da_cofins_nao_emite() {
    let sem = |crt| ContextoNfe {
        regime_pis: None,
        ..no_dia(crt, TESTE)
    };
    let mut cupom = Cupom::default();
    cupom.adicionar(item_do_produto(&produto("A", "10,00", "18")), 1000);
    assert!(cupom.pagar(Pagamento::Pix, 0));
    let p = cupom.pendencias(&sem(3));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].mensagem.contains("regime do PIS"), "{p:?}");
    assert!(cupom.pendencias(&no_dia(3, TESTE)).is_empty());
    // o produto que nao destaca os dois sai sem a resposta
    cupom.itens[0].pis_cst = Some("06".into());
    assert_eq!(cupom.pendencias(&sem(3)), Vec::new());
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
    let falta = |i: &ItemNfe| cadastro.class_trib_que_falta(i);
    assert_eq!(falta(&i).as_deref(), Some("200034"));
    // o rascunho de antes da classificacao: veio do cadastro, sem ela
    i.do_cadastro = true;
    assert_eq!(falta(&i).as_deref(), Some("200034"));
    // na nota do Simples, que nao leva o grupo, nada se completa
    for (crt, fica) in [(1, ""), (3, "200034")] {
        let mut itens = [i.clone()];
        let mudaram = cadastro.completar(&mut itens, &no_dia(crt, TESTE));
        assert_eq!(mudaram.is_empty(), fica.is_empty(), "{crt}");
        assert_eq!(itens[0].class_trib, fica, "{crt}");
    }
    i.class_trib = "000001".into();
    assert_eq!(falta(&i), None);
    // a diferenca se diz a quem leva o grupo, e o cadastro fica com a dele
    let diz = |i: &ItemNfe, crt| {
        cadastro.classificacoes_diferentes(std::slice::from_ref(i), &no_dia(crt, TESTE))
    };
    // o NCM trocado na nota: a guardada nao vem, e a conferencia diz que sai a integral; a digitada para ele nao se avisa
    for (class, frases) in [("", 1), ("200034", 0)] {
        let mut i = i.clone();
        i.ncm = "30049099".into();
        i.class_trib = class.into();
        let d = diz(&i, 3);
        assert_eq!(d.len(), frases, "{d:?}");
        assert!(
            d.iter()
                .all(|(_, t)| t.contains("outro NCM") && t.contains("200034")),
            "{d:?}"
        );
    }
    // sem classificacao no cadastro (apagada em Produtos, ou nunca posta), so' a que nao e' a integral se avisa
    let vazio = Cadastro {
        produtos: vec![Produto {
            class_trib: String::new(),
            ..cadastro.produtos[0].clone()
        }],
    };
    for (class, guardar, frases) in [
        ("000001", true, 0),
        ("200034", true, 1),
        ("200034", false, 1),
    ] {
        let mut i = i.clone();
        i.class_trib = class.into();
        i.guardar = guardar;
        let d = vazio.classificacoes_diferentes(&[i], &no_dia(3, TESTE));
        assert_eq!(d.len(), frases, "{d:?}");
        assert!(
            d.iter()
                .all(|(_, t)| t.contains("não tem nenhuma")
                    && t.contains("fica guardada") == guardar),
            "{d:?}"
        );
    }
    let d = diz(&i, 3);
    assert_eq!(d.len(), 1);
    assert!(
        d[0].1.contains("000001") && d[0].1.contains("200034"),
        "{d:?}"
    );
    assert!(diz(&i, 1).is_empty());
    assert_eq!(cadastro.novos_da_nota(&[i.clone()])[0].class_trib, "200034");
    i.class_trib = "200034".into();
    assert!(diz(&i, 3).is_empty());
    i.class_trib.clear();
    i.ncm = "09012200".into();
    assert_eq!(falta(&i), None);
    i.ncm = "09012100".into();
    i.do_cadastro = false;
    assert_eq!(cadastro.novos_da_nota(&[i])[0].class_trib, "200034");
}

/// A classificacao que veio com o produto e' do codigo e do NCM com que veio: trocado um deles, ela sai e a conferencia diz. O
/// cadastro pode ter mudado no meio, ou nem ter o produto (a nota anterior como modelo).
#[test]
fn a_classificacao_que_veio_com_o_produto_nao_passa_a_outro() {
    let com = |class: &str| Cadastro {
        produtos: vec![Produto {
            class_trib: class.into(),
            ..produto("A", "10,00", "18")
        }],
    };
    let c = no_dia(3, TESTE);
    let do_cadastro = || com("200003").produtos[0].para_item();
    let do_modelo = || {
        let mut i = cafe();
        i.codigo = "A".into();
        i.class_trib = "200003".into();
        let xml = nfe(&venda(i), &c).xml;
        let lida = rustnf::nfe::ler(xml.as_bytes()).unwrap();
        ModeloNfe::da_nfe(&lida, 3).dados.itens[0].clone()
    };
    let completado = || {
        let mut i = [do_cadastro()];
        i[0].class_trib.clear();
        com("200003").completar(&mut i, &c);
        i[0].clone()
    };
    // o rascunho de antes de o item dizer quem pos a classificacao: conta como a que veio com o produto
    let do_rascunho_antigo = || {
        let mut v = serde_json::to_value(do_modelo()).unwrap();
        let campos = v.as_object_mut().unwrap();
        assert!(campos.remove("class_trib_digitada").is_some());
        assert!(campos.remove("class_trib_que_saiu").is_some());
        serde_json::from_value::<ItemNfe>(v).unwrap()
    };
    let veio = "a classificação do IBS/CBS 200003 veio com o produto e saiu";
    for item in [
        do_cadastro(),
        do_modelo(),
        completado(),
        do_rascunho_antigo(),
    ] {
        assert_eq!(item.class_trib, "200003");
        for (agora, frase) in [
            (com("200003"), "outro NCM"),
            (com("200034"), "outro NCM"),
            (com(""), veio),
            (Cadastro::default(), veio),
        ] {
            let mut i = item.clone();
            let (_, saiu) = agora.definir_na_nota(&mut i, CampoItem::Ncm, "22030000");
            assert!(saiu);
            assert_eq!(i.class_trib, "");
            let d = agora.classificacoes_diferentes(&[i.clone()], &c);
            assert_eq!(d.len(), 1, "{d:?}");
            assert!(d[0].1.contains(frase), "{d:?}");
            let no_simples = no_dia(1, TESTE);
            let d = agora.classificacoes_diferentes(&[i.clone()], &no_simples);
            assert!(d.is_empty(), "{d:?}");
            // a escolhida para o NCM novo fica, e nada mais se avisa
            agora.definir_na_nota(&mut i, CampoItem::ClassTrib, "200034");
            let (_, saiu) = agora.definir_na_nota(&mut i, CampoItem::Ncm, "22030001");
            assert!(!saiu);
            assert_eq!(i.class_trib, "200034");
            assert!(agora.classificacoes_diferentes(&[i.clone()], &c).is_empty());
            // apagada pela pessoa, a que tinha saido antes nao volta ao aviso
            agora.definir_na_nota(&mut i, CampoItem::ClassTrib, "");
            assert_eq!(i.class_trib_que_saiu, "");
        }
        // o codigo trocado tambem; outro campo, ou o mesmo NCM escrito com pontos, nao
        let agora = com("200034");
        let mut i = item.clone();
        for (campo, texto, sai) in [
            (CampoItem::Valor, "11,00", false),
            (CampoItem::Ncm, "0901.21.00", false),
            (CampoItem::Codigo, "B", true),
        ] {
            let (_, saiu) = agora.definir_na_nota(&mut i, campo, texto);
            assert_eq!(saiu, sai, "{texto}");
        }
    }
    // o outro codigo que o cadastro tem com a mesma classificacao: ela vale para ele
    let mut dois = com("200003");
    dois.produtos.push(Produto {
        class_trib: "200003".into(),
        ..produto("B", "10,00", "18")
    });
    let mut i = do_cadastro();
    assert!(!dois.definir_na_nota(&mut i, CampoItem::Codigo, "B").1);
    // o produto esta' em Produtos sem classificacao: o NCM apagado e redigitado, ou o codigo trocado pelo de outro, tira a que veio da
    // nota anterior, e a conferencia diz
    let mut sem = com("");
    sem.produtos.push(produto("B", "10,00", "18"));
    for passos in [
        vec![(CampoItem::Ncm, "0901210"), (CampoItem::Ncm, "09012100")],
        vec![(CampoItem::Codigo, "B")],
    ] {
        let mut i = [do_modelo()];
        for (campo, texto) in passos {
            sem.definir_na_nota(&mut i[0], campo, texto);
        }
        assert!(sem.completar(&mut i, &c).is_empty());
        let d = sem.classificacoes_diferentes(&i, &c);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].1.contains(veio), "{d:?}");
        // com a classificacao em Produtos, ela volta e nada se avisa
        let tem = com("200003");
        i[0].codigo = "A".into();
        assert_eq!(tem.completar(&mut i, &c), [0]);
        assert!(tem.classificacoes_diferentes(&i, &c).is_empty());
    }
    // o campo que o programa preencheu nao conta como digitado; a digitada igual a' do cadastro sai como a dele
    let mut i = do_cadastro();
    com("200003").definir_na_nota(&mut i, CampoItem::ClassTrib, "200003");
    assert!(!i.class_trib_digitada);
    i.class_trib_digitada = true;
    let (_, saiu) = com("200003").definir_na_nota(&mut i, CampoItem::Ncm, "22030000");
    assert!(saiu && !i.class_trib_digitada);
}

#[test]
fn guardar_o_produto_da_nota_nao_apaga_a_classificacao() {
    let mut cadastro = Cadastro {
        produtos: vec![Produto {
            class_trib: "200034".into(),
            ..produto("A", "10,00", "18")
        }],
    };
    // a do Simples nao a mostra; com outro NCM e' outro produto, e a antiga nao passa a ele
    for (do_cadastro, ncm, fica) in [
        (true, "09012100", "200034"),
        (false, "09012100", "200034"),
        (false, "09012200", ""),
    ] {
        let mut i = cadastro.produtos[0].para_item();
        i.do_cadastro = do_cadastro;
        i.guardar = true;
        i.valor = "11,00".into();
        i.ncm = ncm.into();
        i.class_trib.clear();
        assert_eq!(cadastro.novos_da_nota(&[i])[0].class_trib, fica, "{ncm}");
    }
    // a releitura que falhou nao esvazia a lista da tela, e o aviso que vem uma vez so' nao some
    let lido = |lida, aviso: Option<&str>| crate::modelo::nfe_produtos::Lido {
        cadastro: Cadastro::default(),
        aviso: aviso.map(Into::into),
        lida,
    };
    let (mut aviso, mut ruim) = (Some("passagem".to_string()), false);
    cadastro.receber(lido(false, Some("falhou")), &mut aviso, &mut ruim);
    assert_eq!((aviso.as_deref(), ruim), (Some("falhou"), true));
    assert_eq!(cadastro.produtos.len(), 1);
    cadastro.receber(lido(true, None), &mut aviso, &mut ruim);
    assert_eq!((aviso.as_deref(), ruim), (None, false));
    assert!(cadastro.produtos.is_empty());
    aviso = Some("passagem".into());
    cadastro.receber(lido(true, None), &mut aviso, &mut ruim);
    assert_eq!(aviso.as_deref(), Some("passagem"));
}

#[test]
fn a_nota_anterior_como_modelo_traz_a_classificacao() {
    for (class, volta) in [("200034", "200034"), ("", "000001")] {
        let mut i = cafe();
        i.class_trib = class.into();
        let m = nfe(&venda(i), &no_dia(3, TESTE));
        let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
        assert_eq!(ModeloNfe::da_nfe(&nota, 3).dados.itens[0].class_trib, volta);
    }
}

/// O Simples que optou pelo regime regular: da data em diante a nota leva o tpRegimeIBSCBS 1 e o grupo, na Nova NF-e e no Caixa;
/// na vespera, e no MEI, nada muda.
#[test]
fn o_simples_no_regime_regular_leva_o_ibs_e_a_cbs_do_dia_da_opcao_em_diante() {
    let optante = |crt, dia: &str| ContextoNfe {
        regular_desde: NaiveDate::from_ymd_opt(2027, 3, 10),
        ..no_dia(crt, dia)
    };
    // no CRT 1 nao ha' ICMS destacado e a base e' a venda: CBS 10,40 e IBS 0,05 + 0,05. No CRT 2 (excesso de sublimite) o ICMS
    // de 18% sai da base: CBS 8,53 e IBS 0,04 + 0,04
    let sem_icms = item("Cafe torrado 500g", "10", "10,00");
    for (crt, i, icms, imposto, base, com_imposto) in [
        (1, sem_icms, "", 1_050, "100.00", "110.50"),
        (2, cafe(), "18", 861, "82.00", "108.61"),
    ] {
        let d = venda(i);
        let c = optante(crt, COBRADO);
        let t = d.totais(&c);
        assert_eq!(
            (t.produtos, t.ibs_cbs, t.total),
            (10_000, imposto, 10_000 + imposto)
        );
        let m = nfe(&d, &c);
        assert!(
            m.xml.contains(&format!(
                "<CRT>{crt}</CRT><tpRegimeIBSCBS>1</tpRegimeIBSCBS>"
            )),
            "{}",
            m.xml
        );
        assert!(
            m.xml.contains(&format!("<gIBSCBS><vBC>{base}</vBC>")),
            "{}",
            m.xml
        );
        assert_eq!(tag(&m.xml, "vNFTot"), com_imposto);

        // no Caixa o preco e' o da etiqueta: o cliente paga o que viu
        let mut cupom = Cupom::default();
        cupom.adicionar(item_do_produto(&produto("A", "10,00", icms)), 1000);
        assert!(cupom.pagar(Pagamento::Pix, 0));
        let m = nfce(&cupom, &c);
        assert_eq!(tag(&m.xml, "vNFTot"), "10.00");
        assert!(m.xml.contains("<gIBSCBS>"), "{}", m.xml);

        // no dia da opcao, o pedido da janela leva o campo do emitente junto com o grupo
        let virada = optante(crt, "2027-03-10");
        assert_eq!(
            pedido(&d, &virada).unwrap()["emit"],
            json!({"tp_regime_ibscbs": 1})
        );

        // na vespera da opcao, a nota do Simples de sempre
        let antes = optante(crt, "2027-03-09");
        assert_eq!(d.totais(&antes).total, 10_000);
        let m = nfe(&d, &antes);
        assert!(!m.xml.contains("tpRegimeIBSCBS") && !m.xml.contains("<gIBSCBS><vBC>"));
    }
}
