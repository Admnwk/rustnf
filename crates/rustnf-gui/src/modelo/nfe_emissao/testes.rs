// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes dos textos da conferencia e do desfecho da NF-e: os erros reais da montagem viram pendencias com o que fazer,
//! e cada desfecho do envio tem o seu texto.

use rustnf::nfe::montagem::{Aviso, TipoAviso};
use rustnf::nfe::sefaz::{Desfecho, Resultado, ResultadoEvento};
use rustnf_app::nfe::{montar_pedido, DuasNotas, Emitida};
use rustnf_app::notas::nfe::{NotasNfe, Situacao};
use serde_json::json;

use super::*;
use crate::modelo::nfe_nova::testes::{config_de, contexto, dados_basicos};
use crate::modelo::nfe_nova::{pedido, ItemNfe};
use crate::testes_comuns::PastaTemporaria;

fn conferir_o_pedido(
    mexer: impl FnOnce(&mut serde_json::Value),
) -> (ConferenciaNfe, PastaTemporaria) {
    let pasta = PastaTemporaria::nova("nfe-conf");
    let config = config_de(&pasta, 1, "");
    let mut p = pedido(&dados_basicos(), &contexto(1, None)).unwrap();
    mexer(&mut p);
    let notas = NotasNfe::abrir(config.notas.pasta.trim()).unwrap();
    (
        conferencia(montar_pedido(&config, Some(&notas), p, false)),
        pasta,
    )
}

#[test]
fn a_conferencia_limpa_traz_o_total_e_o_numero() {
    let (c, _p) = conferir_o_pedido(|_| {});
    assert!(c.limpa(), "{c:?}");
    assert_eq!(c.total, "31,80");
    assert_eq!(c.numero, 1);
    assert_eq!(c.serie, "1");
    // Simples: nao ha imposto destacado
    assert!(c.impostos.is_empty(), "{:?}", c.impostos);
}

#[test]
fn a_previsao_so_entra_na_conferencia_limpa_e_falhar_nao_a_derruba() {
    use rustnf::nfe::montagem::{Mudanca, Recusa};
    use rustnf::nfe::vigencias::Ambiente;
    let mudanca = || Mudanca {
        dia: chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
        ambiente: Ambiente::Producao,
        regras: Vec::new(),
        virada_do_ano: false,
        inicio_da_cobranca: false,
        novas: vec![Recusa {
            cstat: "1289".into(),
            texto: "nota de debito bloqueada".into(),
        }],
        resolvidas: Vec::new(),
        parcial: false,
    };
    let (c, _p) = conferir_o_pedido(|_| {});
    assert!(c.limpa(), "{c:?}");
    let com = c.clone().com_previsao(|| Ok(vec![mudanca()]));
    assert_eq!(com.previsao.len(), 1, "{com:?}");
    assert!(com.previsao[0].contains("14/12/2026") && com.previsao[0].contains("1289"));
    assert!(c
        .com_previsao(|| Err(Erro::Uso("x".into())))
        .previsao
        .is_empty());
    // a recusada nao chama a previsao
    let (r, _p) = conferir_o_pedido(|p| p["itens"][0]["ncm"] = json!("1"));
    assert!(!r.limpa(), "{r:?}");
    assert!(r
        .com_previsao(|| panic!("a previsao nao e' pedida na nota recusada"))
        .previsao
        .is_empty());
}

#[test]
fn erro_da_montagem_vira_pendencia_em_portugues_com_o_que_fazer() {
    type Mutacao = fn(&mut serde_json::Value);
    let mutacoes: [(&str, Mutacao); 4] = [
        ("id_dest", |p| p["id_dest"] = json!(7)),
        ("ind_pres", |p| p["ind_pres"] = json!(6)),
        ("mod_frete", |p| p["mod_frete"] = json!(7)),
        ("ncm", |p| p["itens"][0]["ncm"] = json!("1")),
    ];
    let mut recusadas = 0;
    for (nome, f) in mutacoes {
        let (c, _p) = conferir_o_pedido(f);
        if c.limpa() {
            continue;
        }
        recusadas += 1;
        assert!(!c.erros.is_empty(), "{nome}: {c:?}");
        for e in &c.erros {
            assert!(
                !e.mensagem.is_empty() && !e.como_resolver.is_empty(),
                "{nome}: {e:?}"
            );
            // nada de codigo cru no inicio da mensagem
            assert!(!e.mensagem.contains("Rejeicao:"), "{nome}: {}", e.mensagem);
            assert!(
                e.mensagem.chars().next().is_some_and(char::is_uppercase),
                "{nome}: {}",
                e.mensagem
            );
        }
    }
    assert!(
        recusadas >= 1,
        "a biblioteca não recusou nenhuma das mutacoes"
    );
}

#[test]
fn cada_rejeicao_listada_vira_uma_pendencia_so_dela() {
    let e = Erro::recusa(
        "",
        "999-Rejeicao: Destinatario com IE inválida; 888-Rejeicao: Valor do pagamento diferente do total",
    );
    let p = erros_da_recusa(&e);
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].passo, PassoNfe::ParaQuem);
    assert_eq!(p[0].mensagem, "Destinatario com IE inválida");
    assert!(
        p[0].como_resolver.contains("inscrição estadual"),
        "{}",
        p[0].como_resolver
    );
    assert_eq!(p[1].passo, PassoNfe::ComoRecebeu);
    // erro que nao e' recusa tambem vira pendencia
    let p = erros_da_recusa(&Erro::Uso("informe [notas].pasta".into()));
    assert_eq!(p.len(), 1);
    // a regra desconhecida cita o codigo da SEFAZ
    // o NCM esta' certo: o que falta e' a resposta do imposto, no cartao do produto
    let p = erros_da_recusa(&Erro::recusa(
        "",
        "1013-Rejeicao: E exigido o uso do Imposto Seletivo para este NCM [nItem: 2]",
    ));
    assert!(p[0].como_resolver.contains("Imposto Seletivo"), "{p:?}");
    assert!(p[0].como_resolver.contains("cartão"), "{p:?}");
    let p = erros_da_recusa(&Erro::recusa("", "777-Rejeicao: Algo no item"));
    assert!(
        p[0].como_resolver.contains("regra 777"),
        "{}",
        p[0].como_resolver
    );
}

#[test]
fn o_numero_com_nota_pendente_manda_retomar() {
    let e = Erro::recusa(
        "nNF",
        "o número 5 da serie 1 está com uma NF-e pendente (chave 35): retome os pendentes para saber o que a SEFAZ fez antes de emitir",
    );
    let p = erros_da_recusa(&e);
    assert!(
        p[0].como_resolver.contains("Retomar"),
        "{}",
        p[0].como_resolver
    );
}

pub(crate) fn emitida(desfecho: Desfecho, situacao: Option<Situacao>) -> Emitida {
    Emitida {
        chave: "35261011222333000181550010000000051123456704".into(),
        serie: "1".into(),
        numero: 5,
        resultado: Resultado {
            desfecho,
            chave: "35261011222333000181550010000000051123456704".into(),
            recibo: None,
            xml_retorno: String::new(),
            xml_enviado: String::new(),
            recuperada: false,
            frase: "frase".into(),
            detalhe: String::new(),
            alertas: Vec::new(),
            outro_conteudo: false,
        },
        avisos: vec![Aviso {
            tipo: TipoAviso::CfopForaDaTabela,
            item: None,
            mensagem: "x".into(),
        }],
        desconhecidos: Vec::new(),
        situacao,
        duas_notas: None,
        recusa_nao_gravada: false,
    }
}

#[test]
fn cada_desfecho_do_envio_tem_o_seu_texto() {
    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Autorizada {
            cstat: "100".into(),
            motivo: "Autorizado".into(),
            protocolo: "135260000000001".into(),
            nfe_proc: None,
        },
        Some(Situacao::Autorizada),
    )));
    match &d {
        DesfechoNfeEmissao::Autorizada {
            numero,
            serie,
            protocolo,
            guardada,
            avisos,
            ..
        } => {
            assert_eq!((numero.as_str(), serie.as_str()), ("5", "1"));
            assert_eq!(protocolo, "135260000000001");
            assert!(guardada);
            assert_eq!(avisos.len(), 1);
        }
        outro => panic!("{outro:?}"),
    }
    assert!(d.concluiu() && !d.deixa_pendente());

    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Rejeitada {
            cstat: "233".into(),
            motivo: "Rejeicao: IE do destinatario não cadastrada".into(),
        },
        None,
    )));
    match &d {
        DesfechoNfeEmissao::Rejeitada {
            o_que_fazer,
            passo,
            numero,
            cstat,
            ..
        } => {
            assert_eq!(cstat, "233");
            assert_eq!(*passo, PassoNfe::ParaQuem);
            assert_eq!(numero, "5");
            assert!(o_que_fazer.contains("continua livre"), "{o_que_fazer}");
        }
        outro => panic!("{outro:?}"),
    }
    assert!(!d.concluiu() && !d.deixa_pendente());

    // com orientacao propria: o que fazer vem da biblioteca, a tela so' diz o passo e o numero
    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Rejeitada {
            cstat: "778".into(),
            motivo: "Rejeicao: Informado NCM inexistente [nItem:2]".into(),
        },
        None,
    )));
    match &d {
        DesfechoNfeEmissao::Rejeitada {
            o_que_fazer,
            guia: Some(g),
            ..
        } => {
            assert_eq!(g.onde, "produto 2, NCM do produto");
            assert!(g.o_que_fazer.contains("NCM"), "{g:?}");
            assert_eq!(
                o_que_fazer,
                "Corrija no passo \"O que vendeu\" e envie de novo: o número 5 continua livre."
            );
        }
        outro => panic!("{outro:?}"),
    }
    // caminho que nao e' corrigir (consumo indevido): a tela nao promete numero livre
    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Rejeitada {
            cstat: "656".into(),
            motivo: "Rejeicao: Consumo Indevido".into(),
        },
        None,
    )));
    match &d {
        DesfechoNfeEmissao::Rejeitada {
            o_que_fazer,
            guia: Some(g),
            ..
        } => {
            assert!(o_que_fazer.is_empty(), "{o_que_fazer}");
            assert!(g.o_que_fazer.contains("espere"), "{g:?}");
        }
        outro => panic!("{outro:?}"),
    }

    let d = DesfechoNfeEmissao::de(Ok(emitida(Desfecho::SemResposta, Some(Situacao::Pendente))));
    assert!(matches!(&d, DesfechoNfeEmissao::SemResposta { numero, .. } if numero == "5"));
    assert!(d.deixa_pendente());

    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Indisponivel {
            cstat: "108".into(),
            motivo: "Serviço paralisado momentaneamente".into(),
        },
        Some(Situacao::Pendente),
    )));
    assert!(
        matches!(&d, DesfechoNfeEmissao::SefazFora { motivo, .. } if motivo.starts_with("Serviço"))
    );
    assert!(d.deixa_pendente());

    let d = DesfechoNfeEmissao::de(Ok(emitida(
        Desfecho::Denegada {
            cstat: "110".into(),
            motivo: "Uso Denegado".into(),
            protocolo: String::new(),
            nfe_proc: None,
        },
        Some(Situacao::Denegada),
    )));
    match &d {
        DesfechoNfeEmissao::Denegada { guia: Some(g), .. } => {
            assert!(g.o_que_fazer.contains("Não reenvie"), "{g:?}");
        }
        outro => panic!("{outro:?}"),
    }

    let d = DesfechoNfeEmissao::de(Err(Erro::recusa(
        "nNF",
        "o número 5 da serie 1 já foi gasto",
    )));
    assert!(matches!(&d, DesfechoNfeEmissao::Recusada { pendencias } if !pendencias.is_empty()));
    assert!(!d.deixa_pendente());
}

#[test]
fn o_epec_diz_o_prazo_que_a_aplicacao_anota_e_o_que_fazer() {
    // sem o protocolo na pasta, o DANFE da contingencia nao sai: a tela nao o promete
    assert!(!depois_do_epec(false).contains("já pode acompanhar"));
    let t = depois_do_epec(true);
    assert!(t.contains("168 horas"), "{t}");
    assert!(t.contains("Retomar"));
    assert!(O_QUE_E_EPEC.contains("fora do ar"));
    let por_que = por_que_nao_ha_epec(1);
    assert!(por_que.contains("1 nota sem resposta"), "{por_que}");
    assert!(por_que.contains("OUTRA nota"));
    assert!(por_que_nao_ha_epec(3).contains("3 notas sem resposta"));
    assert_eq!(
        numero_e_serie("35261011222333000181550010000000051123456704"),
        ("5".into(), "1".into())
    );
    let _ = ItemNfe::default();
}

/// Com nota sem resposta na pasta, o Enviar avisa que a mesma venda se retoma (antes a nota nova saia calada, gemea).
#[test]
fn com_pendente_na_pasta_o_enviar_manda_retomar_a_mesma_venda() {
    let t = aviso_de_pendentes_ao_enviar(2);
    assert!(t.contains("2 notas sem resposta"), "{t}");
    assert!(t.contains("Retomar"), "{t}");
}

#[test]
fn ncm_fora_da_tabela_e_aviso_com_o_caminho_da_busca_e_nao_impede() {
    let (c, _p) = conferir_o_pedido(|p| p["itens"][0]["ncm"] = json!("12345678"));
    assert!(c.erros.is_empty(), "{c:?}");
    let a = c
        .avisos
        .iter()
        .find(|a| {
            a.texto
                .starts_with("O NCM não está na tabela do programa: Item 1: o NCM 1234.56.78")
        })
        .unwrap_or_else(|| panic!("{:?}", c.avisos));
    assert_eq!(a.item, Some(0));
    assert_eq!(a.passo, PassoNfe::OQueVendeu);
    assert!(
        a.texto
            .ends_with("Use \"Buscar NCM\" no produto para conferir o código."),
        "{}",
        a.texto
    );
}

/// A venda que tem outra nota: a janela diz o que fazer com ela em qualquer desfecho da correcao.
#[test]
fn a_outra_nota_da_venda_aparece_em_todo_desfecho() {
    let com = |desfecho, situacao, duas| {
        let mut e = emitida(desfecho, Some(situacao));
        e.duas_notas = Some(duas);
        (DesfechoNfeEmissao::de(Ok(e)), texto_das_duas_notas(duas))
    };
    let (d, texto) = com(
        Desfecho::Denegada {
            cstat: "110".into(),
            motivo: "Uso Denegado".into(),
            protocolo: String::new(),
            nfe_proc: None,
        },
        Situacao::Denegada,
        DuasNotas::OriginalPodeValer,
    );
    assert!(matches!(&d, DesfechoNfeEmissao::Denegada { motivo, .. } if motivo.ends_with(texto)));
    let (d, texto) = com(
        Desfecho::SemResposta,
        Situacao::Epec,
        DuasNotas::RetomeEstaAntes,
    );
    assert!(
        matches!(&d, DesfechoNfeEmissao::SemResposta { outra_nota, .. } if *outra_nota == Some(texto))
    );
    let (d, texto) = com(
        Desfecho::Rejeitada {
            cstat: "778".into(),
            motivo: "Informado NCM inexistente".into(),
        },
        Situacao::Epec,
        DuasNotas::CorrijaEstaAntes,
    );
    assert!(
        matches!(&d, DesfechoNfeEmissao::Rejeitada { o_que_fazer, .. } if o_que_fazer.ends_with(texto))
    );
    let (d, texto) = com(
        Desfecho::NumeroJaUsado {
            motivo: "Duplicidade de NF-e com diferenca na Chave de Acesso".into(),
            chave_existente: None,
            situacao_existente: None,
        },
        Situacao::Epec,
        DuasNotas::RetomeEstaAntes,
    );
    assert!(matches!(&d, DesfechoNfeEmissao::NumeroJaUsado { texto: t } if t.ends_with(texto)));
}

/// O servico parado (108/109) nao recusa o EPEC: a nota que ficou pendente na pasta se retoma, em vez de dizer que nada saiu.
#[test]
fn o_epec_com_o_servico_parado_fica_pendente_se_a_nota_esta_na_pasta() {
    let chave = "35261011222333000181550010000000051123456704";
    let parado = || DesfechoEvento::Indisponivel {
        cstat: "108".into(),
        motivo: "Servico Paralisado Momentaneamente".into(),
    };
    let feito = |desfecho: DesfechoEvento, situacao, aviso| {
        DesfechoNfeEmissao::do_epec(Ok(Registrado {
            chave: chave.into(),
            resultado: ResultadoEvento {
                desfecho,
                chave: chave.into(),
                tp_evento: "110140".into(),
                seq: 1,
                autorizador: String::new(),
                xml_enviado: String::new(),
                xml_retorno: String::new(),
                proc_evento: None,
                recuperado: false,
                ja_registrado: false,
                frase: String::new(),
                detalhe: String::new(),
            },
            guardado: false,
            situacao,
            avisos: Vec::new(),
            aviso,
            duas_notas: None,
            anterior: None,
        }))
    };
    let com = |situacao: Option<Situacao>| feito(parado(), situacao, None);
    // o numero que a SEFAZ diz ser de outra nota, ou inutilizado, nao "continua livre"
    for (cstat, livre) in [
        ("485", false),
        ("661", false),
        ("662", false),
        ("302", true),
    ] {
        let recusa = DesfechoEvento::Rejeitado {
            cstat: cstat.into(),
            motivo: "Rejeicao".into(),
        };
        // a pasta nao gravou a recusa: Retomar antes de qualquer envio
        let presa = feito(recusa.clone(), Some(Situacao::Pendente), None);
        assert!(
            presa.deixa_pendente()
                && presa.por_que_nao_saiu().is_none()
                && presa.substituivel().is_none()
                && matches!(&presa, DesfechoNfeEmissao::RecusaSemGravar { texto, .. }
                    if texto.contains("use Retomar") && !texto.contains("livre")),
            "{cstat}: {presa:?}"
        );
        let d = feito(recusa, None, None);
        assert!(
            matches!(&d, DesfechoNfeEmissao::EpecRecusado { texto }
                if texto.contains("continua livre") == livre),
            "{cstat}: {d:?}"
        );
    }
    // registrado, e a pasta nao o gravou: a tela diz, com o motivo
    let registrado = DesfechoEvento::Registrado {
        cstat: "136".into(),
        motivo: "ok".into(),
        protocolo: "1".into(),
        fora_do_prazo: false,
    };
    let aviso = Some(rustnf_app::notas::ErroNotas::Gravacao.into());
    // a nota sumiu da pasta durante o envio: nao ha o que retomar, e a tela o diz
    let sumiu = feito(
        registrado.clone(),
        None,
        Some(rustnf_app::nfe::AvisoDaPasta::epec_sem_nota()),
    );
    assert!(
        matches!(&sumiu, DesfechoNfeEmissao::EpecRegistrado { aviso: Some(a), na_pasta: false, .. }
            if a.contains("saiu da pasta") && !a.contains("Retomar")),
        "{sumiu:?}"
    );
    let d = feito(registrado, None, aviso);
    assert!(
        matches!(&d, DesfechoNfeEmissao::EpecRegistrado { aviso: Some(a), na_pasta: true, .. }
            if a.contains("não peça de novo") && a.contains("Motivo: ")),
        "{d:?}"
    );
    let pendente = com(Some(Situacao::Pendente));
    assert!(pendente.deixa_pendente(), "{pendente:?}");
    assert!(pendente.por_que_nao_saiu().is_none(), "{pendente:?}");
    // sem nota na pasta, nada ha' para retomar
    let nada = com(None);
    assert!(!nada.deixa_pendente(), "{nada:?}");
    assert!(nada.por_que_nao_saiu().is_some(), "{nada:?}");
}

/// So' a chave que se le, emitida em modo normal ou na SVC, libera a contingencia no lugar dela.
#[test]
fn so_a_chave_legivel_e_que_nao_e_de_epec_se_substitui() {
    let sem = |chave: &str| {
        DesfechoNfeEmissao::SemResposta {
            chave: chave.into(),
            numero: "5".into(),
            serie: "1".into(),
            outra_nota: None,
        }
        .substituivel()
        .is_some()
    };
    let (antes, depois) = ("3526101122233300018155001000000005", "123456704");
    for (tp_emis, vale) in [
        ("1", true),
        ("6", true),
        ("7", true),
        ("4", false),
        ("x", false),
    ] {
        assert_eq!(sem(&format!("{antes}{tp_emis}{depois}")), vale, "{tp_emis}");
    }
    assert!(!sem(&format!("{}\u{e7}123456789", &antes[..33])));
    assert!(!sem(""));
}

/// A SEFAZ tem a chave com outro conteudo: o aviso sai em qualquer situacao, e o da pasta que nao gravou nao some atras dele.
#[test]
fn o_outro_conteudo_nao_esconde_a_pasta_que_nao_gravou() {
    for (situacao, quantos) in [(Situacao::Autorizada, 1), (Situacao::Pendente, 2)] {
        let mut e = emitida(
            Desfecho::Autorizada {
                cstat: "100".into(),
                motivo: "Autorizado".into(),
                protocolo: "135260000000001".into(),
                nfe_proc: None,
            },
            Some(situacao),
        );
        e.avisos.clear();
        e.resultado.outro_conteudo = true;
        let DesfechoNfeEmissao::Autorizada {
            guardada, avisos, ..
        } = DesfechoNfeEmissao::de(Ok(e))
        else {
            unreachable!()
        };
        assert!(!guardada && avisos[0] == OUTRO_CONTEUDO, "{avisos:?}");
        assert_eq!(avisos.len(), quantos, "{avisos:?}");
    }
    let mut e = emitida(
        Desfecho::Denegada {
            cstat: "302".into(),
            motivo: "Uso Denegado".into(),
            protocolo: String::new(),
            nfe_proc: None,
        },
        Some(Situacao::Denegada),
    );
    e.resultado.outro_conteudo = true;
    let d = DesfechoNfeEmissao::de(Ok(e));
    assert!(
        matches!(&d, DesfechoNfeEmissao::Denegada { motivo, .. } if motivo.contains(XML_DE_OUTRO)),
        "{d:?}"
    );
    assert!(motivo_da_denegada(true).contains(XML_DE_OUTRO));
    assert!(!motivo_da_denegada(false).contains(XML_DE_OUTRO));
}
