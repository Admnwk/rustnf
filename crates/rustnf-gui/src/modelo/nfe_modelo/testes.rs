// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do cliente ja usado e da nota anterior como modelo: a NF-e montada pelo assistente volta a ser o assistente.

use chrono::{Duration, Utc};
use rustnf::nfe;
use rustnf_app::nfe::montar_pedido;
use rustnf_app::notas::nfe::NotasNfe;

use super::*;
use crate::modelo::nfe_nova::testes::{config_de, contexto, dados_basicos, item, CNPJ};
use crate::modelo::nfe_nova::{pedido, pendencias, PassoNfe};
use std::sync::Arc;

use crate::servicos::{ConexaoReal, ErroTela};
use crate::testes_comuns::{servicos_de_teste, PastaTemporaria};
use rustnf_app::config::Config;
use rustnf_app::notas::nfe::Situacao;
use serde_json::{json, Value};

fn nfe_de(d: &DadosNfe, crt: u8, regime: &str) -> Nfe {
    nfe::ler(xml_de(d, crt, regime).as_bytes()).unwrap()
}

fn xml_de(d: &DadosNfe, crt: u8, regime: &str) -> String {
    let pasta = PastaTemporaria::nova("nfe-modelo");
    let config = config_de(&pasta, crt, regime);
    let c = contexto(
        crt,
        crate::modelo::nfe_fiscal::RegimePisCofins::da_config(regime),
    );
    let p = pedido(d, &c).unwrap();
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let m = montar_pedido(&config, Some(&notas), p, true).unwrap();
    m.xml
}

#[test]
fn a_nota_anterior_volta_a_ser_o_assistente() {
    let mut d = dados_basicos();
    d.email = "maria@exemplo.com.br".into();
    d.complemento = "Sala 2".into();
    d.itens = vec![
        item("Cafe torrado 500g", "2", "15,90"),
        crate::modelo::nfe_nova::ItemNfe {
            desconto: "1,00".into(),
            ..item("Filtro de papel 103", "1,5", "8,99")
        },
    ];
    d.entrega = Entrega::TransportadoraPorContaDoCliente;
    d.transp_documento = CNPJ.into();
    d.transp_nome = "TRANSPORTES DE TESTE LTDA".into();
    d.transp_uf = "SP".into();
    d.volumes = "2".into();
    d.especie = "CAIXA".into();
    d.pagamento = Pagamento::Pix;
    let n = nfe_de(&d, 1, "");
    let m = ModeloNfe::da_nfe(&n, 1);
    let r = &m.dados;
    assert_eq!(r.documento, d.documento);
    // a biblioteca poe o texto de teste no nome do cliente das notas de homologacao: nao se copia
    assert_eq!(r.nome, "");
    assert!(
        m.avisos.iter().any(|a| a.contains("nome do cliente")),
        "{:?}",
        m.avisos
    );
    assert_eq!(r.itens[0].descricao, "Cafe torrado 500g");
    assert_eq!(r.email, d.email);
    assert_eq!(r.logradouro, "Avenida Paulista");
    assert_eq!(r.cod_municipio, "3550308");
    assert_eq!(r.consumo, Some(Consumo::Final));
    assert_eq!(r.contribuinte, Some(Contribuinte::Nao));
    assert_eq!(r.itens.len(), 2);
    assert_eq!(r.itens[0].quantidade, "2");
    assert_eq!(r.itens[0].valor, "15,90");
    assert_eq!(r.itens[0].ncm, "09012100");
    assert_eq!(r.itens[0].icms, Some(Icms::SemDestaque));
    assert_eq!(r.itens[1].quantidade, "1,5");
    assert_eq!(r.itens[1].desconto, "1,00");
    assert_eq!(r.pagamento, Pagamento::Pix);
    assert_eq!(r.entrega, Entrega::TransportadoraPorContaDoCliente);
    assert_eq!(r.transp_nome, "TRANSPORTES DE TESTE LTDA");
    assert_eq!(r.volumes, "2");
    assert_eq!(r.especie, "CAIXA");
    // os totais batem com os da nota original
    assert_eq!(r.totais(), d.totais());
    // sem o nome de teste, a conferencia aponta; com ele, o modelo gera pedido
    let faltas = pendencias(r, &contexto(1, None));
    assert_eq!(faltas.len(), 1, "{faltas:?}");
    assert_eq!(faltas[0].passo, PassoNfe::ParaQuem);
    let mut pronto = r.clone();
    pronto.nome = "MARIA SOUZA DE TESTE".into();
    assert!(pedido(&pronto, &contexto(1, None)).is_ok());
}

#[test]
fn nota_a_prazo_volta_sem_data_e_a_conferencia_aponta() {
    let mut d = dados_basicos();
    d.pagamento = Pagamento::APrazo;
    d.parcelas = "3".into();
    d.primeiro_vencimento = (Utc::now().date_naive() + Duration::days(30))
        .format("%d/%m/%Y")
        .to_string();
    let n = nfe_de(&d, 1, "");
    let m = ModeloNfe::da_nfe(&n, 1);
    assert_eq!(m.dados.pagamento, Pagamento::APrazo);
    assert_eq!(m.dados.parcelas, "3");
    assert!(m.dados.primeiro_vencimento.is_empty());
    assert!(m.avisos.iter().any(|a| a.contains("já venceram")));
    let p = pendencias(&m.dados, &contexto(1, None));
    assert!(p
        .iter()
        .any(|p| p.passo == PassoNfe::ComoRecebeu && p.mensagem.contains("primeira parcela")));
}

#[test]
fn regime_normal_guarda_a_aliquota_e_o_icms_de_codigo_estranho_fica_como_estava() {
    let mut d = dados_basicos();
    d.itens[0].aliquota_icms = "18".into();
    let n = nfe_de(&d, 3, "cumulativo");
    let m = ModeloNfe::da_nfe(&n, 3);
    assert_eq!(m.dados.itens[0].icms, Some(Icms::Tributado));
    assert_eq!(m.dados.itens[0].aliquota_icms, "18");
    assert!(m.dados.itens[0].icms_codigo.is_none());
    // um item com CST que a tabela nao oferece vira "escolhido a mao", e nao e' trocado
    let mut g = Grupo::default();
    g.textos.insert("CST".into(), "20".into());
    g.textos.insert("orig".into(), "1".into());
    let mut it = n.itens[0].clone();
    it.imposto.icms = Some(g);
    let i = item_do_xml(&it, false, &mut Vec::new());
    assert_eq!(i.icms_codigo.as_deref(), Some("20"));
    assert_eq!(i.origem_mercadoria, 1);
    assert_eq!(i.icms, None);
}

#[test]
fn cliente_ja_usado_so_completa_o_que_esta_vazio() {
    let n = nfe_de(&dados_basicos(), 1, "");
    let c = ClienteConhecido::da_nfe(&n).unwrap();
    assert_eq!(c.documento, "52998224725");
    let mut d = DadosNfe {
        documento: c.documento.clone(),
        nome: "Nome que a pessoa digitou".into(),
        ..DadosNfe::default()
    };
    let feitos = c.completar(&mut d);
    // o nome digitado fica; o resto vem
    assert_eq!(d.nome, "Nome que a pessoa digitou");
    assert!(!feitos.contains(&"nome"));
    assert!(feitos.contains(&"rua"));
    assert_eq!(c.nome, "", "o nome de homologação não vira nome de cliente");
    assert_eq!(d.logradouro, "Avenida Paulista");
    assert_eq!(d.cod_municipio, "3550308");
    assert_eq!(d.consumo, Some(Consumo::Final));
    // completar de novo nao muda nada
    assert!(c.completar(&mut d).is_empty());
    assert!(
        c.aviso(&feitos).contains("529.982.247-25"),
        "{}",
        c.aviso(&feitos)
    );
}

#[test]
fn valor_com_mais_de_duas_casas_nao_e_arredondado_calado() {
    let n = nfe_de(&dados_basicos(), 1, "");
    let mut it = n.itens[0].clone();
    it.valor_unitario = Decimal::ler("123.4567");
    let mut avisos = Vec::new();
    let i = item_do_xml(&it, true, &mut avisos);
    assert!(i.valor.is_empty());
    assert!(avisos[0].contains("mais de 2 casas"), "{avisos:?}");
    assert_eq!(
        dinheiro_exato(Decimal::ler("15.90")).as_deref(),
        Some("15,90")
    );
    assert_eq!(
        dinheiro_exato(Decimal::ler("15.900")).as_deref(),
        Some("15,90")
    );
    assert_eq!(quantidade(Decimal::ler("1.500")), "1,5");
    assert_eq!(quantidade(Decimal::ler("2")), "2");
}

/// A nota em EPEC recusada volta para o assistente com o numero dela, e o pedido o leva.
#[test]
fn a_recusada_volta_como_correcao() {
    let c = contexto(1, None);
    let xml = xml_de(&dados_basicos(), 1, "");
    let n = nfe::ler(xml.as_bytes()).unwrap();
    let mut r = rustnf_app::notas::nfe::Registro {
        chave: "k".into(),
        serie: "3".into(),
        numero: "12".into(),
        recusa: "cStat 611: GTIN.".into(),
        ..Default::default()
    };
    let mut m = ModeloNfe::da_recusada(&n, &xml, &r, 1).unwrap();
    // o XML de homologacao traz o texto de teste no lugar do nome
    m.dados.nome = dados_basicos().nome;
    let x = m.dados.corrige.clone().unwrap();
    assert_eq!(
        (x.chave.as_str(), x.serie.as_str(), x.numero),
        ("k", "3", 12)
    );
    let aviso = x.aviso();
    assert!(
        aviso.contains("NF-e 12 (série 3)") && aviso.contains("(cStat 611: GTIN)"),
        "{aviso}"
    );
    let p = pedido(&m.dados, &c).unwrap();
    assert_eq!(
        (&p["numero"], &p["serie"]),
        (&serde_json::json!(12), &serde_json::json!("3"))
    );
    // a venda nova nao leva numero
    m.dados.corrige = None;
    assert!(pedido(&m.dados, &c).unwrap().get("numero").is_none());
    r.numero = "x".into();
    assert!(ModeloNfe::da_recusada(&n, &xml, &r, 1).is_err());
    r.numero = "12".into();
    // o que o assistente trocaria calado, com a mesma chave, nao se abre nele
    let muda: [(&str, fn(&mut Nfe)); 7] = [
        ("devolução", |n| n.ide.finalidade = "4".into()),
        ("entrada", |n| n.ide.tipo_nf = "0".into()),
        ("cita outra nota", |n| {
            n.ide.referencias.push(Default::default())
        }),
        ("natureza", |n| {
            n.ide.natureza_operacao = "BONIFICACAO".into()
        }),
        ("pagamento", |n| n.pagamentos.push(n.pagamentos[0].clone())),
        ("pagamento", |n| n.pagamentos.clear()),
        ("pagamento", |n| n.pagamentos[0].meio = "90".into()),
    ];
    for (o_que, trocar) in muda {
        let mut outra = n.clone();
        trocar(&mut outra);
        let e = ModeloNfe::da_recusada(&outra, &xml, &r, 1).unwrap_err();
        assert!(e.contains(o_que) && e.contains("linha de comando"), "{e}");
    }
    // e o que so' o XML mostra: um grupo que o assistente nunca escreve
    for grupo in [
        "<infAdic><infCpl>x</infCpl></infAdic>",
        "<entrega/>",
        "<compra/>",
    ] {
        let com = xml.replace("</infNFe>", &format!("{grupo}</infNFe>"));
        assert_ne!(com, xml);
        let e = ModeloNfe::da_recusada(&n, &com, &r, 1).unwrap_err();
        assert!(e.contains("não preenche"), "{e}");
    }
}

/// A nota a prazo se corrige com as parcelas dela; a que o assistente dividiria de outro jeito nao se abre nele.
#[test]
fn a_correcao_a_prazo_guarda_as_parcelas() {
    let mut d = dados_basicos();
    d.pagamento = Pagamento::APrazo;
    d.parcelas = "3".into();
    let primeiro = Utc::now() + Duration::days(40);
    d.primeiro_vencimento = primeiro.format("%d/%m/%Y").to_string();
    let xml = xml_de(&d, 1, "");
    let n = nfe::ler(xml.as_bytes()).unwrap();
    let r = rustnf_app::notas::nfe::Registro {
        chave: "k".into(),
        serie: "3".into(),
        numero: "12".into(),
        ..Default::default()
    };
    let m = ModeloNfe::da_recusada(&n, &xml, &r, 1).unwrap();
    assert_eq!(m.dados.parcelas_da_nota(), d.parcelas_da_nota());
    assert_eq!(m.dados.parcelas_da_nota().len(), 3);
    assert!(!m.avisos.iter().any(|a| a.contains("venceram")));
    let muda: [fn(&mut nfe::Cobranca); 4] = [
        |c| c.duplicatas.truncate(1),
        |c| c.duplicatas[0].valor = c.duplicatas[2].valor.map(|v| v.mais(v)),
        |c| c.duplicatas[1].vencimento = c.duplicatas[0].vencimento,
        |c| c.duplicatas.clear(),
    ];
    for trocar in muda {
        let mut outra = n.clone();
        trocar(outra.cobranca.as_mut().unwrap());
        let e = ModeloNfe::da_recusada(&outra, &xml, &r, 1).unwrap_err();
        assert!(e.contains("de outro jeito"), "{e}");
    }
}

/// Poe na pasta uma nota em EPEC recusada, com o pedido do assistente mexido por `mudar`.
fn recusada_na_pasta(d: &DadosNfe, config: &Config, mudar: fn(&mut Value)) -> String {
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let mut p = pedido(d, &contexto(config.nfe.crt, None)).unwrap();
    p["tp_emis"] = json!(4);
    p["dh_cont"] = json!(Utc::now().to_rfc3339());
    p["x_just"] = json!("SEFAZ da UF fora do ar desde as nove horas");
    mudar(&mut p);
    let xml = montar_pedido(config, Some(&notas), p, true).unwrap().xml;
    let r = Registro::da_nfe(&nfe::ler(xml.as_bytes()).unwrap(), Situacao::Pendente);
    notas.guardar_pendente(&r, &xml).unwrap();
    notas.marcar_epec(&r.chave).unwrap();
    notas.anotar_recusa(&r.chave, "cStat 611: GTIN").unwrap();
    r.chave
}

/// A correcao so' abre se, sem ninguem editar, ela for a mesma nota: o CFOP e o codigo de barras que a tela nao leva nao se
/// trocam calados.
#[test]
fn a_correcao_sem_editar_e_a_mesma_nota() {
    let mut a_prazo = dados_basicos();
    a_prazo.pagamento = Pagamento::APrazo;
    a_prazo.primeiro_vencimento = Utc::now().format("%d/%m/%Y").to_string();
    let mut com_st = dados_basicos();
    com_st.itens[0].icms = Some(Icms::JaCobradoAntes);
    com_st.itens[0].cest = "1709600".into();
    com_st.itens[0].st_base = "100,00".into();
    com_st.itens[0].st_aliquota = "18".into();
    com_st.itens[0].st_valor = "18,00".into();
    let nada: fn(&mut Value) = |_| {};
    let casos: [(&str, DadosNfe, fn(&mut Value), bool); 5] = [
        ("comum", dados_basicos(), nada, true),
        ("a-prazo", a_prazo, nada, true),
        ("com-st", com_st, nada, true),
        (
            "gtin",
            dados_basicos(),
            |p| p["itens"][0]["gtin"] = json!("7891000315507"),
            false,
        ),
        (
            "cfop",
            dados_basicos(),
            |p| p["itens"][0]["cfop"] = json!("5101"),
            false,
        ),
    ];
    for (nome, d, mudar, abre) in casos {
        let pasta = PastaTemporaria::nova(&format!("nfe-sem-editar-{nome}"));
        let config = config_de(&pasta, 1, "");
        let chave = recusada_na_pasta(&d, &config, mudar);
        let (s, _) = servicos_de_teste(&pasta.caminho().join("rustnf.toml"), Arc::new(ConexaoReal));
        match s.correcao_da_nfe(&config, &chave) {
            Ok(m) => {
                assert!(abre, "{nome}");
                assert!(
                    !m.avisos.iter().any(|a| a.contains("comparar")),
                    "{nome}: {:?}",
                    m.avisos
                );
            }
            Err(ErroTela::Valor(t)) => {
                assert!(
                    !abre && t.contains("preencheria de outro jeito"),
                    "{nome}: {t}"
                );
            }
            Err(outro) => panic!("{nome}: {outro:?}"),
        }
    }
}

/// A correcao feita dias depois guarda o vencimento que ja passou: e' o da venda. A venda nova nao pode vencer antes de hoje.
#[test]
fn a_correcao_aceita_o_vencimento_que_passou() {
    let mut d = dados_basicos();
    d.pagamento = Pagamento::APrazo;
    let ontem = Utc::now() - Duration::days(1);
    d.primeiro_vencimento = ontem.format("%d/%m/%Y").to_string();
    let c = contexto(1, None);
    let vencida = |d: &DadosNfe| {
        (pendencias(d, &c).iter()).any(|p| p.mensagem.contains("vence antes de hoje"))
    };
    assert!(vencida(&d));
    d.corrige = CorrecaoNfe::da_linha(&Registro {
        chave: "k".into(),
        serie: "1".into(),
        numero: "3".into(),
        ..Registro::default()
    });
    assert!(d.corrige.is_some() && !vencida(&d));
}
