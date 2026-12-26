// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use chrono::NaiveDate;
use rustnf_app::config::Config;
use rustnf_app::nfe::{montar_pedido, Montado};
use serde_json::{json, Value};

use super::*;
use crate::modelo::nfe_nova::ContextoNfe;
use crate::testes_comuns::PastaTemporaria;

const CPF: &str = "52998224725";

fn config() -> Config {
    Config::de_texto(
        "[emitente]\ncnpj = \"11222333000181\"\nnome = \"LOJA DE TESTE LTDA\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [nfe]\nuf = \"SP\"\nie = \"000180374400\"\ncrt = 1\n\
         [nfe.endereco]\nlogradouro = \"Rua das Flores\"\nnumero = \"100\"\nbairro = \"Centro\"\nmunicipio = \"Sao Paulo\"\ncep = \"01001000\"\n",
    )
    .unwrap()
}

fn contexto(c: &Config) -> ContextoNfe {
    ContextoNfe::de_config(c, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), 1)
}

fn produto(codigo: &str, ncm: &str, valor: &str) -> Produto {
    Produto {
        codigo: codigo.into(),
        descricao: format!("Produto {codigo}"),
        valor: valor.into(),
        ncm: ncm.into(),
        ..Produto::default()
    }
}

fn montar(c: &Cupom, config: &Config) -> (Value, Montado) {
    let pasta = PastaTemporaria::nova("caixa-correcao");
    let notas = rustnf_app::nfce::abrir_pasta(pasta.caminho()).unwrap();
    let mut pedido = c.pedido(&contexto(config)).unwrap();
    pedido["modelo"] = json!(65);
    let m = montar_pedido(&config.como_nfce(), Some(&notas), pedido.clone(), true).unwrap();
    (pedido, m)
}

/// Uma venda com desconto rateado, duas quantidades, CPF e troco.
fn venda(cadastro: &[Produto]) -> Cupom {
    let mut c = Cupom::default();
    c.adicionar(item_do_produto(&cadastro[0]), 2000);
    c.adicionar(item_do_produto(&cadastro[1]), 500);
    c.desconto = "1,01".into();
    c.cpf = CPF.into();
    assert!(c.pagar(Pagamento::Pix, 1000));
    assert!(c.pagar(Pagamento::Dinheiro, 5000));
    c
}

fn recusada(numero: &str) -> Registro {
    Registro {
        serie: "1".into(),
        numero: numero.into(),
        destinatario_documento: CPF.into(),
        recusa: "778 - Informado NCM inexistente".into(),
        offline: true,
        ..Registro::default()
    }
}

#[test]
fn o_cupom_volta_com_a_mesma_venda_e_o_dado_fiscal_do_cadastro_de_agora() {
    let cfg = config();
    let antes = [
        produto("A1", "09012100", "15,90"),
        produto("B2", "19053100", "7,40"),
    ];
    let vendida = venda(&antes);
    let (_, m) = montar(&vendida, &cfg);
    let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    // o NCM se corrige em Produtos; o preco de la' mudou depois da venda, e nao entra na correcao
    let agora = [produto("A1", "09012200", "19,90"), antes[1].clone()];
    let (c, avisos) =
        cupom_da_recusada(&nota, &recusada("7"), &agora, &contexto(&config())).unwrap();
    assert_eq!(avisos, Vec::<String>::new());
    assert_eq!(c.totais(), vendida.totais());
    assert_eq!((c.cpf.as_str(), c.troco()), (CPF, vendida.troco()));
    assert_eq!(c.pagamentos, vendida.pagamentos);
    assert_eq!(c.itens[0].valor, "15,90");
    assert!(c.venda.is_empty() && !c.vazio());

    let (pedido, nova) = montar(&c, &cfg);
    assert_eq!(
        (&pedido["serie"], &pedido["numero"]),
        (&json!("1"), &json!(7))
    );
    assert_eq!(nova.totais["vNF"], m.totais["vNF"]);
    assert!(nova.xml.contains("<NCM>09012200</NCM>"), "{}", nova.xml);
    assert!(nova.xml.contains("<nNF>7</nNF>"), "{}", nova.xml);
    // a venda comum segue sem numero: quem numera e' a aplicacao
    let (comum, _) = montar(&vendida, &cfg);
    assert!(comum.get("numero").is_none() && comum.get("serie").is_none());
}

#[test]
fn produto_fora_do_cadastro_usa_o_da_nota_e_avisa() {
    let cfg = config();
    let cadastro = [
        produto("A1", "09012100", "15,90"),
        produto("B2", "19053100", "7,40"),
    ];
    let (_, m) = montar(&venda(&cadastro), &cfg);
    let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let (c, avisos) =
        cupom_da_recusada(&nota, &recusada("7"), &cadastro[..1], &contexto(&config())).unwrap();
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    assert!(avisos[0].contains("B2"), "{avisos:?}");
    assert_eq!(c.itens[1].ncm, "19053100");
    // o numero que nao se le nao vira a correcao de outra nota
    assert!(cupom_da_recusada(&nota, &recusada("x"), &cadastro, &contexto(&config())).is_err());
}

#[test]
fn pagamento_que_o_caixa_nao_emite_nao_vira_dinheiro() {
    let cadastro = [
        produto("A1", "09012100", "15,90"),
        produto("B2", "19053100", "7,40"),
    ];
    let (_, m) = montar(&venda(&cadastro), &config());
    for (de, para) in [
        ("<tPag>17</tPag>", "<tPag>05</tPag>"),
        ("<tPag>01</tPag>", "<tPag>99</tPag>"),
        ("<tpIntegra>2</tpIntegra>", "<tpIntegra>1</tpIntegra>"),
    ] {
        assert!(m.xml.contains(de), "{de}");
        let nota = rustnf::nfe::ler(m.xml.replacen(de, para, 1).as_bytes()).unwrap();
        let erro =
            cupom_da_recusada(&nota, &recusada("7"), &cadastro, &contexto(&config())).unwrap_err();
        assert!(erro.contains("o Caixa não emite"), "{para}: {erro}");
    }
}

#[test]
fn a_correcao_vai_no_rascunho_e_nao_se_perde_com_os_itens_tirados() {
    let mut c = Cupom {
        corrige: Some(Correcao {
            chave: "1".repeat(44),
            serie: "1".into(),
            numero: 7,
            recusa: "778 - NCM.".into(),
            emissao: "2027-02-28".into(),
        }),
        ..Cupom::default()
    };
    assert!(!c.vazio());
    let lido =
        crate::modelo::nfce_rascunho::decodificar(&crate::modelo::nfce_rascunho::codificar(&c));
    assert_eq!(lido.as_ref(), Some(&c));
    let aviso = c.corrige.as_ref().unwrap().aviso();
    assert!(
        aviso.contains("nº 7") && aviso.contains("NCM. Corrija"),
        "{aviso}"
    );
    c.corrige = None;
    assert!(c.vazio());
}

#[test]
fn consumidor_que_o_caixa_nao_emite_nao_se_perde_calado() {
    let cadastro = [
        produto("A1", "09012100", "15,90"),
        produto("B2", "19053100", "7,40"),
    ];
    let (_, m) = montar(&venda(&cadastro), &config());
    let mut nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    cupom_da_recusada(&nota, &recusada("7"), &cadastro, &contexto(&config())).unwrap();
    for (documento, nome) in [("11222333000181", ""), (CPF, "MARIA DE TESTE")] {
        let d = nota.dest.as_mut().unwrap();
        d.documento = documento.into();
        d.nome = nome.into();
        let erro =
            cupom_da_recusada(&nota, &recusada("7"), &cadastro, &contexto(&config())).unwrap_err();
        assert!(erro.contains("identifica o consumidor"), "{erro}");
    }
}

#[test]
fn itens_sem_codigo_nao_viram_o_mesmo_produto() {
    let sem = [
        produto("", "09012100", "15,90"),
        produto("", "19053100", "7,40"),
    ];
    let (_, m) = montar(&venda(&sem), &config());
    assert!(m.xml.contains("<cProd>S/C</cProd>"), "{}", m.xml);
    let nota = rustnf::nfe::ler(m.xml.as_bytes()).unwrap();
    let (c, avisos) = cupom_da_recusada(
        &nota,
        &recusada("7"),
        &[produto("S/C", "22021000", "1,00")],
        &contexto(&config()),
    )
    .unwrap();
    assert_eq!(
        (c.itens[0].ncm.as_str(), c.itens[1].ncm.as_str()),
        ("09012100", "19053100")
    );
    assert!(c.itens[0].codigo.is_empty() && c.itens[0].cfop.is_some());
    assert!(
        avisos.len() == 2 && avisos[0].contains("tire o item"),
        "{avisos:?}"
    );
}
