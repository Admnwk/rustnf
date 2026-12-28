// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do produto no pedido da NF-e e da NFC-e: o `produto` de cada item completa o item pelo cadastro.

use serde_json::{json, Value};

use super::referencias::{resolver_nfe, tem_referencia_nfe};
use super::{Cadastros, Cliente, Formato, IcmsDoProduto, Modo, PisCofinsDoProduto, Produto};
use crate::erro::Erro;
use crate::testes_comuns::PastaTemporaria;

/// O pedido de um caso da montagem da NFC-e (o mesmo que o teste da biblioteca monta e o XSD aceita).
const CASO_NFCE: &str = include_str!("../../../rustnf/tests/casos/nfce_montar.json");

/// O cafe do caso da NFC-e, e um "cafe soluvel" parecido para a referencia ambigua.
fn pasta() -> PastaTemporaria {
    let pasta = PastaTemporaria::nova("cad-produtos");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap();
    let p = cad.produtos();
    p.gravar(
        Produto {
            codigo: "1".into(),
            descricao: "Cafe torrado 500g".into(),
            ncm: "09012100".into(),
            cfop: "5102".into(),
            unidade: "UN".into(),
            valor_unitario: "15.90".into(),
            icms: Some(IcmsDoProduto {
                codigo: "102".into(),
                ..IcmsDoProduto::default()
            }),
            pis: Some(PisCofinsDoProduto {
                cst: "49".into(),
                ..PisCofinsDoProduto::default()
            }),
            cofins: Some(PisCofinsDoProduto {
                cst: "49".into(),
                ..PisCofinsDoProduto::default()
            }),
            ..Produto::default()
        },
        Modo::Criar,
    )
    .unwrap();
    p.gravar(
        Produto {
            codigo: "2".into(),
            descricao: "Cafe soluvel 200g".into(),
            ncm: "21011110".into(),
            unidade: "UN".into(),
            ..Produto::default()
        },
        Modo::Criar,
    )
    .unwrap();
    cad.clientes()
        .gravar(
            Cliente {
                apelido: "ana".into(),
                documento: "52998224725".into(),
                nome: "Ana".into(),
                ..Cliente::default()
            },
            Modo::Criar,
        )
        .unwrap();
    pasta
}

#[test]
fn o_item_pelo_produto_e_o_mesmo_item_do_caso_da_nfce() {
    let pasta = pasta();
    let caso: Value = serde_json::from_str(CASO_NFCE).unwrap();
    let esperado = caso["base"].clone();
    let mut pedido = esperado.clone();
    pedido["itens"] = json!([{"produto": "Cafe torrado", "quantidade": "2"}]);
    assert!(tem_referencia_nfe(&pedido));
    let u = resolver_nfe(&mut pedido, Some(pasta.caminho()), 65).unwrap();
    assert_eq!(pedido, esperado);
    assert_eq!(
        u.produtos,
        vec![json!({"item": 1, "codigo": "1", "descricao": "Cafe torrado 500g"})]
    );
    let mut resposta = json!({});
    u.acrescentar_a(&mut resposta);
    assert_eq!(resposta["produtos"][0]["codigo"], "1");
}

#[test]
fn cliente_e_produtos_juntos_e_item_sem_produto_fica_como_esta() {
    let pasta = pasta();
    let livre = json!({"codigo": "9", "descricao": "Avulso", "quantidade": "1"});
    let mut p = json!({
        "cliente": "ana",
        "itens": [livre.clone(), {"produto": "2", "quantidade": "3", "valor_unitario": "8"}]
    });
    let u = resolver_nfe(&mut p, Some(pasta.caminho()), 65).unwrap();
    assert_eq!(p["dest"]["documento"], "52998224725");
    assert_eq!(p["itens"][0], livre);
    assert_eq!(p["itens"][1]["descricao"], "Cafe soluvel 200g");
    assert_eq!(p["itens"][1]["valor_unitario"], "8");
    assert!(p["itens"][1].get("produto").is_none());
    assert!(p["itens"][1].get("icms").is_none());
    assert_eq!(u.produtos[0]["item"], 2);
    assert_eq!(u.cliente.unwrap()["apelido"], "ana");
}

#[test]
fn produto_ambiguo_ou_inexistente_recusa_com_o_numero_do_item_sem_mexer_no_pedido() {
    let pasta = pasta();
    let original = json!({
        "cliente": "ana",
        "itens": [{"produto": "1", "quantidade": "1"}, {"produto": "cafe", "quantidade": "1"}]
    });
    let mut p = original.clone();
    let m = resolver_nfe(&mut p, Some(pasta.caminho()), 55)
        .unwrap_err()
        .mensagem();
    assert!(m.starts_with("itens[2].produto: "), "{m}");
    assert!(m.contains("casa com 2 cadastros"), "{m}");
    assert_eq!(p, original);
    let mut p = json!({"itens": [{"produto": "acucar"}]});
    let e = resolver_nfe(&mut p, Some(pasta.caminho()), 55).unwrap_err();
    assert!(
        matches!(&e, Erro::Entrada(m) if m.starts_with("itens[1].produto: ")),
        "{e:?}"
    );
    let m = resolver_nfe(
        &mut json!({"itens": [{"produto": 7}]}),
        Some(pasta.caminho()),
        55,
    )
    .unwrap_err()
    .mensagem();
    assert!(m.starts_with("itens[1].produto: informe em texto"), "{m}");
}

#[test]
fn sem_pasta_e_sem_referencia() {
    let m = resolver_nfe(&mut json!({"itens": [{"produto": "1"}]}), None, 65)
        .unwrap_err()
        .mensagem();
    assert!(m.contains("produtos"), "{m}");
    let original = json!({"itens": [{"produto": null, "codigo": "1"}, 5]});
    assert!(!tem_referencia_nfe(&original));
    let mut p = original.clone();
    assert!(resolver_nfe(&mut p, None, 65).unwrap().vazio());
    assert_eq!(p, json!({"itens": [{"codigo": "1"}, 5]}));
}

#[test]
fn produtos_vao_e_voltam_pela_planilha() {
    let pasta = pasta();
    let cad = Cadastros::abrir(pasta.caminho()).unwrap();
    let csv = cad.produtos().exportar(Formato::Csv).unwrap();
    assert!(
        csv.starts_with("codigo;descricao;ncm;cfop;unidade;valor_unitario;"),
        "{csv}"
    );
    let outra = PastaTemporaria::nova("cad-produtos-csv");
    let destino = Cadastros::abrir(outra.caminho()).unwrap().produtos();
    destino.importar(&csv, Formato::Csv, false).unwrap();
    assert_eq!(
        destino.listar("").unwrap(),
        cad.produtos().listar("").unwrap()
    );
    // a planilha de quem cadastra: virgula decimal, NCM com pontos, origem em texto
    let planilha =
        "codigo;descricao;ncm;unidade;valor_unitario;icms.codigo;icms.orig;pis.cst;cofins.cst\n\
                    ACU;Acucar 1kg;1701.99.00;un;5,49;102;0;49;49\n";
    destino.importar(planilha, Formato::Csv, false).unwrap();
    let acu = destino.resolver("acu").unwrap();
    assert_eq!(
        (
            acu.ncm.as_str(),
            acu.unidade.as_str(),
            acu.valor_unitario.as_str()
        ),
        ("17019900", "UN", "5.49")
    );
    assert_eq!(acu.icms.unwrap().orig, Some(0));
    // linha errada: nada e' gravado
    let ruim = "codigo;descricao;ncm;unidade\nB;Bom;17019900;UN\nR;Ruim;1701;UN\n";
    let m = destino
        .importar(ruim, Formato::Csv, false)
        .unwrap_err()
        .mensagem();
    assert!(m.contains("ncm"), "{m}");
    assert!(destino.resolver("B").is_err());
}

/// `1.500` na planilha brasileira e' mil e quinhentos, e o produto entrava por um e meio. O que o proprio programa exporta entra
/// de volta.
#[test]
fn o_preco_com_ponto_de_milhar_nao_entra_por_outro_valor() {
    let ler = |preco: &str| {
        super::csv::ler::<Produto>(&format!("codigo;valor_unitario\n1;{preco}\n"))
            .unwrap()
            .remove(0)
    };
    let e = ler("1.500").unwrap_err();
    assert!(e.contains("1500") && e.contains("1,500"), "{e}");
    for (preco, lido) in [
        ("1500", "1500"),
        ("1,500", "1,500"),
        ("1.50", "1.50"),
        ("0.125", "0.125"),
        ("15.9000", "15.9000"),
    ] {
        assert_eq!(ler(preco).unwrap().1["valor_unitario"], lido);
    }
}
