// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do cliente ja usado e da nota anterior como modelo: a NF-e montada pelo assistente volta a ser o assistente.

use chrono::{Duration, Utc};
use rustnf::nfe;
use rustnf_app::nfe::montar_pedido;
use rustnf_app::notas::nfe::NotasNfe;

use super::*;
use crate::modelo::nfe_fiscal::Origem;
use crate::modelo::nfe_nova::testes::{config_de, contexto, dados_basicos, item, CNPJ};
use crate::modelo::nfe_nova::{pedido, pendencias, PassoNfe};
use std::sync::Arc;

use crate::servicos::{ConexaoReal, ErroTela};
use crate::testes_comuns::{servicos_de_teste, PastaTemporaria};
use rustnf_app::config::Config;
use rustnf_app::notas::nfe::Situacao;
use serde_json::{json, Value};

fn nfe_de(d: &DadosNfe, crt: u8, regime: &str) -> Nfe {
    let pasta = PastaTemporaria::nova("nfe-modelo");
    let config = config_de(&pasta, crt, regime);
    let c = contexto(
        crt,
        crate::modelo::nfe_fiscal::RegimePisCofins::da_config(regime),
    );
    let p = pedido(d, &c).unwrap();
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let m = montar_pedido(&config, Some(&notas), p, true).unwrap();
    nfe::ler(m.xml.as_bytes()).unwrap()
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
    let c = contexto(1, None);
    assert_eq!(r.totais(&c), d.totais(&c));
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
    let n = nfe_de(&dados_basicos(), 1, "");
    let mut r = rustnf_app::notas::nfe::Registro {
        chave: "k".into(),
        serie: "3".into(),
        numero: "12".into(),
        recusa: "cStat 611: GTIN.".into(),
        ..Default::default()
    };
    let mut m = ModeloNfe::da_recusada(&n, &r, 1).unwrap();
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
    assert!(ModeloNfe::da_recusada(&n, &r, 1).is_err());
    r.numero = "12".into();
    // o que o assistente trocaria calado, com a mesma chave, nao se abre nele
    type Mexida = (&'static str, fn(&mut Nfe));
    let muda: [Mexida; 7] = [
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
        let e = ModeloNfe::da_recusada(&outra, &r, 1).unwrap_err();
        assert!(e.contains(o_que) && e.contains("linha de comando"), "{e}");
    }
}

/// Poe na pasta uma nota em EPEC recusada, com o pedido do assistente mexido por `mudar`.
fn recusada_na_pasta(d: &DadosNfe, config: &Config, mudar: fn(&mut Value)) -> String {
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    let regime = RegimePisCofins::da_config(&config.nfe.regime_pis_cofins);
    let mut p = pedido(d, &contexto(config.nfe.crt, regime)).unwrap();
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

/// A correcao so' abre se, sem ninguem editar, ela for a mesma nota: o que a tela nao leva nao se troca calado.
#[test]
fn a_correcao_sem_editar_e_a_mesma_nota() {
    let com = |f: fn(&mut DadosNfe)| {
        let mut d = dados_basicos();
        f(&mut d);
        d
    };
    let a_prazo = || {
        let mut d = dados_basicos();
        d.pagamento = Pagamento::APrazo;
        d.parcelas = "3".into();
        d.primeiro_vencimento = rustnf_app::nfe::hoje_em_brasilia()
            .format("%d/%m/%Y")
            .to_string();
        d
    };
    let com_st = com(|d| {
        d.itens[0].icms = Some(Icms::JaCobradoAntes);
        d.itens[0].cest = "1709600".into();
        d.itens[0].st_base = "100,00".into();
        d.itens[0].st_aliquota = "18".into();
        d.itens[0].st_valor = "18,00".into();
    });
    let tributada = |d: &mut DadosNfe| {
        d.itens[0].icms = Some(Icms::Tributado);
        d.itens[0].aliquota_icms = "12".into();
    };
    let mut com_difal = com(|d| {
        d.cod_municipio = "3304557".into();
        d.cep = "20040002".into();
        d.presenca = Presenca::Internet;
        d.entrega = Entrega::Propria;
        d.itens[0].difal_aliquota = "20".into();
        d.itens[0].difal_fcp = "2".into();
    });
    tributada(&mut com_difal);
    let mut com_regime = com(|d| d.regime_pis = Some(RegimePisCofins::Cumulativo));
    tributada(&mut com_regime);
    type Mudar = fn(&mut Value);
    let nada: Mudar = |_| {};
    let casos: [(&str, DadosNfe, u8, &str, Mudar, bool); 11] = [
        ("comum", dados_basicos(), 1, "", nada, true),
        (
            "fabricou",
            com(|d| d.itens[0].origem = Origem::Fabricou),
            1,
            "",
            nada,
            true,
        ),
        ("a-prazo", a_prazo(), 1, "", nada, true),
        ("com-st", com_st, 1, "", nada, true),
        ("difal", com_difal, 3, "cumulativo", nada, true),
        ("regime", com_regime, 3, "", nada, true),
        (
            "cfop",
            dados_basicos(),
            1,
            "",
            |p| p["itens"][0]["cfop"] = json!("5101"),
            true,
        ),
        (
            "gtin",
            dados_basicos(),
            1,
            "",
            |p| p["itens"][0]["gtin"] = json!("7891000315507"),
            false,
        ),
        (
            "informacoes",
            dados_basicos(),
            1,
            "",
            |p| p["inf_cpl"] = json!("PEDIDO 77"),
            false,
        ),
        (
            "parcelas",
            a_prazo(),
            1,
            "",
            |p| {
                p["cobr"]["dup"][0]["v_dup"] = json!("10.10");
                p["cobr"]["dup"][1]["v_dup"] = json!("11.10");
            },
            false,
        ),
        (
            "uma-parcela",
            a_prazo(),
            1,
            "",
            |p| {
                p["cobr"]["dup"].as_array_mut().unwrap().truncate(1);
                p["cobr"]["dup"][0]["v_dup"] = json!("31.80");
            },
            false,
        ),
    ];
    for (nome, d, crt, regime, mudar, abre) in casos {
        let pasta = PastaTemporaria::nova(&format!("nfe-sem-editar-{nome}"));
        let config = config_de(&pasta, crt, regime);
        let chave = recusada_na_pasta(&d, &config, mudar);
        let (s, _) = servicos_de_teste(&pasta.caminho().join("rustnf.toml"), Arc::new(ConexaoReal));
        match s.correcao_da_nfe(&config, &chave) {
            Ok(m) => {
                assert!(abre, "{nome}");
                assert_eq!(m.dados.primeiro_vencimento, d.primeiro_vencimento);
                let pede = |a: &String| a.contains("venceram") || a.contains("compra");
                assert!(!m.avisos.iter().any(pede), "{nome}: {:?}", m.avisos);
            }
            Err(ErroTela::Valor(t)) => {
                assert!(!abre && t.contains("linha de comando"), "{nome}: {t}");
            }
            Err(outro) => panic!("{nome}: {outro:?}"),
        }
    }
}

/// A nota que nao se monta com a configuracao de agora diz o motivo.
#[test]
fn a_correcao_que_nao_monta_diz_por_que() {
    let pasta = PastaTemporaria::nova("nfe-nao-monta");
    let mut config = config_de(&pasta, 1, "");
    let chave = recusada_na_pasta(&dados_basicos(), &config, |_| {});
    let (s, _) = servicos_de_teste(&pasta.caminho().join("rustnf.toml"), Arc::new(ConexaoReal));
    assert!(s.correcao_da_nfe(&config, &chave).is_ok());
    config.nfe.ie = "110042490114".into();
    let Err(ErroTela::Valor(t)) = s.correcao_da_nfe(&config, &chave) else {
        panic!("a IE mudou: a correcao nao se abre");
    };
    assert!(
        t.contains("não se monta de novo") && t.contains("inscricao estadual"),
        "{t}"
    );
}

/// A correcao feita dias depois guarda o vencimento que ja passou: e' o da venda. A venda nova nao pode vencer antes de hoje.
#[test]
fn a_correcao_aceita_o_vencimento_que_passou() {
    let mut d = dados_basicos();
    d.pagamento = Pagamento::APrazo;
    let hoje = rustnf_app::nfe::hoje_em_brasilia();
    let ontem = hoje - Duration::days(1);
    d.primeiro_vencimento = ontem.format("%d/%m/%Y").to_string();
    let c = contexto(1, None);
    let vencida = |d: &DadosNfe| {
        (pendencias(d, &c).iter()).any(|p| p.mensagem.contains("parcela vence antes d"))
    };
    assert!(vencida(&d));
    d.corrige = CorrecaoNfe::da_linha(&Registro {
        emissao: (Utc::now() - Duration::days(2)).to_rfc3339(),
        chave: "k".into(),
        serie: "1".into(),
        numero: "3".into(),
        ..Registro::default()
    });
    assert!(d.corrige.is_some() && !vencida(&d));
    // mas nao antes da emissao dela
    d.corrige.as_mut().unwrap().emissao = hoje.to_string();
    assert!(vencida(&d));
}

/// Trocado o documento, a situacao fiscal de um cliente nao vai na nota do outro; a que a pessoa mudou depois e' dela, e fica.
#[test]
fn as_respostas_do_cliente_saem_com_o_documento_dele() {
    let com = |consumo, contribuinte| DadosNfe {
        consumo,
        contribuinte,
        ..DadosNfe::default()
    };
    let (final_, nao) = (Some(Consumo::Final), Some(Contribuinte::Nao));
    let r = RespostasDoCliente::de(Some("A".into()), &com(final_, nao)).unwrap();
    let mut d = com(final_, nao);
    assert!(!r.largar("A", &mut d));
    assert_eq!((d.consumo, d.contribuinte), (final_, nao));
    assert!(r.largar("B", &mut d));
    assert_eq!((d.consumo, d.contribuinte), (None, None));
    let mut d = com(Some(Consumo::Revenda), nao);
    assert!(r.largar("B", &mut d));
    assert_eq!((d.consumo, d.contribuinte), (Some(Consumo::Revenda), None));
    // so' o que a pasta trouxe e' do cliente: o consumo que a pessoa ja' tinha respondido fica
    let r = RespostasDoCliente::com_mais(None, "A".into(), &com(final_, None), &com(final_, nao))
        .unwrap();
    let mut d = com(final_, nao);
    assert!(r.largar("B", &mut d));
    assert_eq!((d.consumo, d.contribuinte), (final_, None));
    assert_eq!(
        RespostasDoCliente::de(Some("A".into()), &com(None, None)),
        None
    );
}
