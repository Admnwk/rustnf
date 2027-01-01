// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cancelamento, carta de correcao, inutilizacao e EPEC: um teste por desfecho e as regras de numeracao da carta.

use super::testes_comuns::*;
use super::{cancelar, corrigir, emitir, epec, inutilizar};
use crate::erro::Erro;
use crate::notas::nfe::{EventoGuardado, Situacao};
use crate::notas::ErroNotas;
use chrono::{TimeZone, Utc};

const NPROT_EVT: &str = "135260000000077";

/// Uma pasta com a nota 1 autorizada, mais o roteiro seguinte.
async fn com_nota(rotulo: &str, depois: Vec<(&'static str, Resp)>) -> (Cenario, String) {
    let c = Cenario::novo(
        rotulo,
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    c.roteiro(depois);
    (c, e.chave)
}

#[tokio::test]
async fn cancelar_guarda_o_evento_marca_cancelada_e_usa_o_protocolo_da_pasta() {
    let (c, chave) = com_nota(
        "nfe-cancela",
        vec![(
            EVT,
            evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
        )],
    )
    .await;
    // a chave colada com pontuacao serve
    let colada = format!("{}.{}", &chave[..4], &chave[4..]);
    let r = cancelar(&c.ctx(), &colada, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{:?}", r.resultado.frase);
    assert!(r.guardado);
    assert_eq!(r.situacao, Some(Situacao::Cancelada));
    let j = r.para_json();
    assert_eq!(
        (
            j["status"].as_str(),
            j["tipo"].as_str(),
            j["protocolo"].as_str()
        ),
        (Some("registrado"), Some("110111"), Some(NPROT_EVT))
    );
    // o nProt da autorizacao foi para a SEFAZ
    assert!(c
        .gravador
        .corpos()
        .last()
        .unwrap()
        .contains(&format!("<nProt>{NPROT}</nProt>")));
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    assert!(dir
        .join(format!("{chave}-110111-1-procEventoNFe.xml"))
        .is_file());
    let reg = c.notas.registro(&chave).unwrap();
    assert_eq!(reg.situacao, Situacao::Cancelada);
    assert_eq!(reg.eventos.len(), 1);
}

#[tokio::test]
async fn cancelar_so_nota_autorizada_e_a_de_fora_da_pasta_exige_o_protocolo() {
    let c = Cenario::novo("nfe-cancela-recusa", vec![(AUT, tempo()), (CON, tempo())]);
    let pendente = emitir(&c.ctx(), pedido(), true).await.unwrap();
    let erro = cancelar(&c.ctx(), &pendente.chave, "Cancelamento de teste", None)
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(
        erro.to_string().contains("so' se cancela nota autorizada"),
        "{erro}"
    );

    // a nota que nao esta na pasta: sem o protocolo, erro de uso; com ele, vai e nao guarda nada
    let outra = chave_de_outra_pasta();
    let erro = cancelar(&c.ctx(), &outra, "Cancelamento de teste", None)
        .await
        .unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("nProt")),
        "{erro}"
    );
    c.roteiro(vec![(
        EVT,
        evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
    )]);
    let r = cancelar(&c.ctx(), &outra, "Cancelamento de teste", Some(NPROT))
        .await
        .unwrap();
    assert!(r.resultado.registrado());
    assert!(!r.guardado);
    assert_eq!(r.situacao, None);
}

fn chave_de_outra_pasta() -> String {
    use rustnf::chave_dfe::{montar, Montar};
    montar(&Montar {
        cuf: 35,
        aamm: "2610",
        emitente: "11222333000181",
        modelo: 55,
        serie: 1,
        numero: 900,
        tp_emis: 1,
        codigo: Some(12_345_670),
    })
    .unwrap()
}

#[tokio::test]
async fn cancelamento_fora_do_prazo_e_recusa_e_nao_marca_a_nota() {
    let (c, chave) = com_nota(
        "nfe-cancela-501",
        vec![(
            EVT,
            evento(
                "501",
                "Rejeicao: Prazo de Cancelamento superior ao previsto na Legislacao",
                "",
            ),
        )],
    )
    .await;
    let r = cancelar(&c.ctx(), &chave, "Cancelamento depois do prazo", None)
        .await
        .unwrap();
    assert_eq!(r.para_json()["status"], "prazo_vencido");
    assert_eq!(r.erro().unwrap().codigo_saida(), 3);
    assert!(!r.guardado);
    assert_eq!(
        c.notas.registro(&chave).unwrap().situacao,
        Situacao::Autorizada
    );
}

#[tokio::test]
async fn cancelar_sem_resposta_manda_consultar_e_nao_marca() {
    let (c, chave) = com_nota("nfe-cancela-sem", vec![(EVT, tempo()), (CON, tempo())]).await;
    let r = cancelar(&c.ctx(), &chave, "Cancelamento sem resposta", None)
        .await
        .unwrap();
    assert_eq!(r.para_json()["status"], "sem_resposta");
    assert_eq!(r.erro().unwrap().codigo_saida(), 4);
    assert_eq!(
        c.notas.registro(&chave).unwrap().situacao,
        Situacao::Autorizada
    );
}

#[tokio::test]
async fn a_carta_de_correcao_numera_1_2_3_pela_pasta_e_a_recusada_nao_gasta_a_sequencia() {
    let reg = || evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT);
    let (c, chave) = com_nota(
        "nfe-carta",
        vec![
            (EVT, reg()),
            (EVT, reg()),
            (EVT, reg()),
            (
                EVT,
                evento(
                    "594",
                    "Rejeicao: Numero de sequencia do evento maior que o permitido",
                    "",
                ),
            ),
            (EVT, reg()),
        ],
    )
    .await;
    for esperada in 1..=3 {
        let r = corrigir(&c.ctx(), &chave, "Corrigir o complemento do endereco", None)
            .await
            .unwrap();
        assert!(r.erro().is_none());
        assert_eq!(r.para_json()["sequencia"], esperada);
    }
    // P3 (varredura de 15/12): com outra carta em envio (a vez da pasta presa), a carta e' recusada na hora, sem rede
    {
        let ctx = c.ctx();
        let _outra = ctx.notas.unwrap().vez_da_carta().unwrap();
        let e = corrigir(&ctx, &chave, "Corrigir o complemento do endereco", None)
            .await
            .unwrap_err();
        assert!(e.mensagem().contains("carta de correcao"), "{e:?}");
    }
    // a quarta e' recusada: nada guardado, a sequencia 4 continua livre
    let recusada = corrigir(&c.ctx(), &chave, "Corrigir o complemento do endereco", None)
        .await
        .unwrap();
    assert_eq!(recusada.erro().unwrap().codigo_saida(), 3);
    assert!(!recusada.guardado);
    let quarta = corrigir(&c.ctx(), &chave, "Corrigir o complemento do endereco", None)
        .await
        .unwrap();
    assert_eq!(quarta.para_json()["sequencia"], 4);
    let sequencias: Vec<String> = c
        .gravador
        .corpos()
        .iter()
        .skip(1)
        .map(|b| crate::nfe::testes_comuns::entre(b, "<nSeqEvento>", "</nSeqEvento>").to_string())
        .collect();
    assert_eq!(sequencias, ["1", "2", "3", "4", "4"]);
    let reg = c.notas.registro(&chave).unwrap();
    assert_eq!(reg.eventos.iter().filter(|e| e.tipo == "110110").count(), 4);
    assert_eq!(
        reg.situacao,
        Situacao::Autorizada,
        "a carta nao muda a situacao"
    );
}

#[tokio::test]
async fn carta_alem_da_20a_e_de_nota_nao_autorizada_e_recusada_antes_da_rede() {
    let (c, chave) = com_nota("nfe-carta-limite", vec![]).await;
    for seq in 1..=20 {
        let ev = EventoGuardado {
            tipo: "110110".into(),
            sequencia: seq,
            protocolo: "1".into(),
        };
        c.notas
            .guardar_evento(&chave, &ev, "<procEventoNFe/>", "")
            .unwrap();
    }
    let erro = corrigir(&c.ctx(), &chave, "Corrigir o complemento do endereco", None)
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains("20 cartas"), "{erro}");

    // a nota fora da pasta pede a sequencia
    let erro = corrigir(
        &c.ctx(),
        &chave_de_outra_pasta(),
        "Corrigir o complemento do endereco",
        None,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("sequencia")),
        "{erro}"
    );

    // nota cancelada nao se corrige
    let ev = EventoGuardado {
        tipo: "110111".into(),
        sequencia: 1,
        protocolo: "2".into(),
    };
    c.notas
        .guardar_evento(&chave, &ev, "<procEventoNFe/>", "")
        .unwrap();
    let erro = corrigir(&c.ctx(), &chave, "Corrigir o complemento do endereco", None)
        .await
        .unwrap_err();
    assert!(
        erro.to_string().contains("so' se corrige nota autorizada"),
        "{erro}"
    );
    assert!(c.gravador.servicos().len() == 1, "so' a emissao foi a rede");
}

#[tokio::test]
async fn inutilizar_guarda_a_faixa_e_recusa_antes_da_rede_a_faixa_que_tem_nota() {
    let (c, chave) = com_nota(
        "nfe-inutiliza",
        vec![
            (
                INU,
                inutilizacao(
                    "102",
                    "Inutilizacao de numero homologado",
                    "135260000000300",
                ),
            ),
            (
                INU,
                inutilizacao(
                    "563",
                    "Rejeicao: Ja existe pedido de Inutilizacao com a mesma faixa",
                    "135260000000300",
                ),
            ),
        ],
    )
    .await;
    let r = inutilizar(&c.ctx(), None, 2, 3, "Numeros pulados por falha do sistema")
        .await
        .unwrap();
    assert!(r.erro().is_none());
    assert!(r.guardada);
    assert_eq!(r.para_json()["status"], "inutilizada");
    let faixas = c.notas.inutilizacoes().unwrap();
    assert_eq!(
        (faixas[0].inicio, faixas[0].fim, faixas[0].serie.as_str()),
        (2, 3, "1")
    );
    assert_eq!(faixas[0].protocolo, "135260000000300");
    assert_eq!(faixas[0].ano, "2026");
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 4);
    assert!(c
        .pasta
        .caminho()
        .join("notas/nfe/inutilizacao/2026/1-2-3-homologacao-procInutNFe.xml")
        .is_file());

    // a faixa que tem a nota 1 nem vai a rede
    let antes = c.gravador.servicos().len();
    let erro = inutilizar(&c.ctx(), None, 1, 3, "Numeros pulados por falha do sistema")
        .await
        .unwrap_err();
    assert_eq!(erro.codigo_saida(), 3);
    assert!(erro.to_string().contains(&chave), "{erro}");
    assert_eq!(c.gravador.servicos().len(), antes);

    // o 563 (a mesma faixa de novo) tambem e' faixa inutilizada
    let r = inutilizar(&c.ctx(), None, 4, 4, "Numero pulado por falha do sistema")
        .await
        .unwrap();
    assert_eq!(r.para_json()["status"], "ja_inutilizada");
    assert!(r.guardada);
}

/// 31/12 as 22h de Brasilia ja' e' 1o/01 em UTC: o ano da inutilizacao e' o de Brasilia, o da SEFAZ.
#[tokio::test]
async fn o_ano_da_inutilizacao_e_o_de_brasilia() {
    let mut c = Cenario::novo(
        "nfe-inutiliza-ano",
        vec![(
            INU,
            inutilizacao(
                "102",
                "Inutilizacao de numero homologado",
                "135260000000301",
            ),
        )],
    );
    let virada = Utc.with_ymd_and_hms(2026, 1, 1, 1, 0, 0).unwrap();
    c.cliente = c.cliente.com_relogio(move || virada);
    let r = inutilizar(
        // o relogio de quem chama ja' passou da meia-noite: quem diz o ano e' o do cliente, que tambem o confere
        &c.ctx().com_agora(virada + chrono::Duration::hours(3)),
        None,
        1,
        1,
        "Numero pulado por falha do sistema",
    )
    .await
    .unwrap();
    assert!(r.guardada, "{:?}", r.para_json());
    assert_eq!(c.notas.inutilizacoes().unwrap()[0].ano, "2025");
}

#[tokio::test]
async fn inutilizar_rejeitada_nao_guarda_e_o_emitente_cpf_nao_inutiliza() {
    let c = Cenario::novo(
        "nfe-inutiliza-rej",
        vec![(
            INU,
            inutilizacao("241", "Rejeicao: Um numero da faixa ja foi utilizado", ""),
        )],
    );
    let r = inutilizar(
        &c.ctx(),
        Some("1"),
        1,
        2,
        "Numeros pulados por falha do sistema",
    )
    .await
    .unwrap();
    assert_eq!(r.erro().unwrap().codigo_saida(), 3);
    assert!(!r.guardada);
    assert!(c.notas.inutilizacoes().unwrap().is_empty());

    let mut config = c.config.clone();
    config.emitente.cnpj = String::new();
    config.emitente.cpf = "52998224725".into();
    let ctx = super::Contexto::novo(&c.cliente, &c.certificado, &config, Some(&c.notas))
        .com_agora(agora());
    let erro = inutilizar(&ctx, None, 1, 2, "Numeros pulados por falha do sistema")
        .await
        .unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("CNPJ")),
        "{erro}"
    );
}

#[tokio::test]
async fn epec_registrado_deixa_a_nota_em_epec_e_o_recusado_nao_gasta_numero() {
    let c = Cenario::novo(
        "nfe-epec",
        vec![
            (
                EVT,
                evento("228", "Rejeicao: Data de emissao muito atrasada", ""),
            ),
            (
                EVT,
                evento(
                    "136",
                    "Evento registrado, mas nao vinculado a NF-e",
                    "891260000000001",
                ),
            ),
        ],
    );
    let mut p = pedido();
    p["x_just"] = serde_json::json!("Falha na comunicacao com a SEFAZ de origem");
    // recusado: a nota sai da pasta e o numero volta
    let r = epec(&c.ctx(), p.clone(), true).await.unwrap();
    assert_eq!(r.erro().unwrap().codigo_saida(), 3);
    assert_eq!(r.situacao, None);
    assert!(c.notas.listar().unwrap().is_empty());
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 1);

    // registrado: a nota fica em EPEC, com o protocolo como o DANFE o imprime
    let r = epec(&c.ctx(), p, true).await.unwrap();
    assert!(r.erro().is_none(), "{}", r.resultado.frase);
    assert_eq!(r.situacao, Some(Situacao::Epec));
    assert!(r.guardado);
    let reg = c.notas.registro(&r.chave).unwrap();
    assert_eq!(reg.protocolo_epec, "891260000000001 03/10/2026 09:00:03");
    assert_eq!(reg.eventos[0].tipo, "110140");
    assert!(c
        .notas
        .ler_assinada(&r.chave)
        .unwrap()
        .unwrap()
        .contains("<tpEmis>4</tpEmis>"));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
    // sem motivo da contingencia, nem monta
    let erro = epec(&c.ctx(), pedido(), true).await.unwrap_err();
    assert!(
        matches!(erro, Erro::Uso(ref m) if m.contains("motivo")),
        "{erro}"
    );
}

/// B1 (erros-basicos 15/12): a SEFAZ registrou o cancelamento e a pasta nao grava o `procEventoNFe`. Antes, o `?` virava
/// erro e o resultado se perdia (a pessoa repetia o cancelamento ou achava que a nota seguia valendo); agora o resultado
/// volta registrado, com o protocolo e o aviso de que a pasta ficou para tras.
#[tokio::test]
async fn cancelamento_registrado_que_a_pasta_nao_grava_volta_com_aviso_e_nao_como_erro() {
    let (c, chave) = com_nota(
        "nfe-cancela-sem-pasta",
        vec![(
            EVT,
            evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
        )],
    )
    .await;
    // o destino do procEventoNFe e' uma PASTA: a gravacao atomica falha no rename
    let dir = c.pasta.caminho().join("notas/nfe/2026/10");
    std::fs::create_dir_all(dir.join(format!("{chave}-110111-1-procEventoNFe.xml"))).unwrap();
    let r = cancelar(&c.ctx(), &chave, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    assert!(r.erro().is_none(), "{:?}", r.resultado.frase);
    assert!(!r.guardado);
    assert!(r.aviso.as_ref().is_some_and(|a| a
        .to_string()
        .contains("pasta de notas nao pode ser atualizada")));
    let j = r.para_json();
    assert_eq!(j["status"], "registrado");
    assert_eq!(j["protocolo"], NPROT_EVT);
    let aviso = j["aviso"].as_str().unwrap();
    assert!(
        aviso.contains("NAO repita") && aviso.contains("Motivo: nao foi possivel gravar"),
        "{aviso}"
    );
}

/// O motivo diz a causa, e nunca manda repetir: o evento ja esta na SEFAZ.
#[test]
fn o_motivo_da_pasta_nao_manda_tentar_de_novo() {
    for (e, causa) in [
        (
            ErroNotas::Bloqueada,
            "a pasta esta em uso por outro processo",
        ),
        (
            ErroNotas::Gravacao,
            "nao foi possivel gravar na pasta de notas",
        ),
        (ErroNotas::Corrompido, "ilegivel"),
    ] {
        let a = super::AvisoDaPasta::from(e);
        assert!(a.motivo.contains(causa), "{a}");
        let texto = a.to_string();
        assert!(
            texto.contains("NAO repita") && !texto.contains("tente de novo"),
            "{texto}"
        );
    }
}

/// A SEFAZ inutilizou a faixa e a pasta nao gravou: a resposta traz o protocolo e o aviso. Antes virava erro, e a pessoa pedia
/// de novo uma coisa que nao tem volta.
#[tokio::test]
async fn a_inutilizacao_que_a_pasta_nao_grava_volta_com_o_protocolo() {
    let c = Cenario::novo("nfe-inut-sem-gravar", vec![]);
    let (resposta, presa) = e_a_pasta_nao_grava(
        inutilizacao("102", "Inutilizacao de numero homologado", NPROT),
        c.notas.pasta(),
    );
    c.roteiro(vec![(INU, resposta)]);
    let r = inutilizar(&c.ctx(), None, 5, 7, "Numeros pulados no teste")
        .await
        .unwrap();
    drop(presa.lock().unwrap().take());
    assert!(r.erro().is_none(), "{:?}", r.resultado);
    let j = r.para_json();
    assert_eq!(j["guardada"], false, "{j}");
    assert!(j["aviso"].as_str().unwrap().contains("protocolo"), "{j}");
}

/// A nota foi emitida com IE e a empresa ficou sem ela depois: consultar, corrigir e cancelar seguem na SEFAZ da UF, onde a nota
/// esta, e nao na SVRS da configuracao de agora.
#[tokio::test]
async fn a_nota_da_pasta_se_procura_onde_foi_autorizada_e_nao_pela_ie_de_agora() {
    let (mut c, chave) = com_nota("nfe-ie-de-antes", vec![]).await;
    c.config.nfe.ie = String::new();
    c.gravador = Gravador::novo(vec![
        (CON, consulta("100", "Autorizado o uso da NF-e", NPROT)),
        (EVT, evento("135", "Evento registrado", NPROT_EVT)),
        (EVT, evento("135", "Evento registrado", NPROT_EVT)),
    ]);
    // um cliente por pedido, como na linha de comando: nada passa de um para o outro
    c.cliente = cliente(&c.config, c.gravador.clone());
    super::consultar(&c.ctx(), &chave).await.unwrap();
    c.cliente = cliente(&c.config, c.gravador.clone());
    corrigir(&c.ctx(), &chave, "Corrigir o numero do pedido", None)
        .await
        .unwrap();
    c.cliente = cliente(&c.config, c.gravador.clone());
    cancelar(&c.ctx(), &chave, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    let urls = c.gravador.urls();
    assert_eq!(urls.len(), 3);
    assert!(
        urls.iter().all(|u| u.contains("fazenda.sp.gov.br")),
        "{urls:?}"
    );
}

/// A empresa sem IE consulta a nota do fornecedor: quem a tem e' a SEFAZ da UF dele, e nao a SVRS.
#[tokio::test]
async fn a_nota_do_fornecedor_nao_segue_a_situacao_da_empresa() {
    let (nota, chave) = com_nota("nfe-de-terceiro", vec![]).await;
    let nosso = nota.config.emitente.cnpj.clone();
    for (cnpj, cpf, quer) in [
        ("11222333000262", "", "fazenda.sp.gov.br"),
        ("", "52998224725", "fazenda.sp.gov.br"),
        (nosso.as_str(), "", "svrs.rs.gov.br"),
    ] {
        let mut c = Cenario::novo("nfe-de-terceiro-consulta", vec![]);
        c.config.nfe.ie = String::new();
        c.config.emitente.cnpj = cnpj.into();
        c.config.emitente.cpf = cpf.into();
        c.gravador = Gravador::novo(vec![(
            CON,
            consulta("100", "Autorizado o uso da NF-e", NPROT),
        )]);
        c.cliente = cliente(&c.config, c.gravador.clone());
        super::consultar(&c.ctx(), &chave).await.unwrap();
        let urls = c.gravador.urls();
        assert!(
            urls.len() == 1 && urls[0].contains(quer),
            "{cnpj}{cpf}: {urls:?}"
        );
    }
}

/// O fornecedor sem IE: o XML da nota recebida diz, e a consulta vai a SVRS mesmo com a nossa empresa tendo IE.
#[tokio::test]
async fn a_nota_recebida_diz_se_o_fornecedor_tem_ie() {
    let (nota, chave) = com_nota("nfe-fornecedor-sem-ie", vec![]).await;
    let mut c = Cenario::novo(
        "nfe-fornecedor-sem-ie-consulta",
        vec![(CON, consulta("100", "Autorizado o uso da NF-e", NPROT))],
    );
    drop(nota);
    c.config.emitente.cnpj = "11222333000262".into();
    let recebidas = c.notas.recebidas().unwrap();
    recebidas.garantir_linha(&chave, "homologacao").unwrap();
    let arquivo = recebidas.caminho_do_proc(&chave).unwrap();
    std::fs::create_dir_all(arquivo.parent().unwrap()).unwrap();
    std::fs::write(
        arquivo,
        "<nfeProc><NFe><infNFe><emit><xNome>FORNECEDOR</xNome></emit></infNFe></NFe></nfeProc>",
    )
    .unwrap();
    super::consultar(&c.ctx(), &chave).await.unwrap();
    let urls = c.gravador.urls();
    assert!(
        urls.len() == 1 && urls[0].contains("svrs.rs.gov.br"),
        "{urls:?}"
    );
}
