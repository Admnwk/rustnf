// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A chave de idempotencia: a trava, o registro e a NF-e repetida com a mesma chave (a NFS-e mora em `pedido.rs`, junto
//! do emissor de teste dela).

use serde_json::json;

use super::*;
use crate::nfe::emitir;
use crate::nfe::testes_comuns::*;
use crate::notas::nfe::Situacao;
use crate::testes_comuns::PastaTemporaria;

fn tomar_em(p: &PastaTemporaria, chave: &str, corpo: &Value) -> Result<Idempotencia, Erro> {
    Idempotencia::tomar(Some(p.caminho()), chave, "emitir_nfse", corpo)
}

#[test]
fn chave_fora_do_formato_e_sem_pasta_sao_recusadas_antes_de_tudo() {
    let p = PastaTemporaria::nova("idem-formato");
    for ruim in [
        "",
        "com espaco",
        "acentuação",
        &"x".repeat(256),
        "tab\there",
    ] {
        let e = tomar_em(&p, ruim, &json!({})).unwrap_err();
        assert!(matches!(e, Erro::Uso(_)), "{ruim:?}: {e:?}");
    }
    assert!(tomar_em(&p, &"x".repeat(255), &json!({})).is_ok());
    let e = Idempotencia::tomar(None, "abc", "emitir_nfse", &json!({})).unwrap_err();
    assert!(
        matches!(&e, Erro::Uso(m) if m.contains("pasta de notas")),
        "{e:?}"
    );
}

/// A segunda chamada com a mesma chave enquanto a primeira esta no ar (o 504 seguido da repeticao) e' recusada na hora,
/// tambem de outro fio; solta a primeira, a chave volta a valer.
#[test]
fn em_andamento_recusa_a_segunda_e_solta_ao_sair_do_escopo() {
    let p = PastaTemporaria::nova("idem-andamento");
    let corpo = json!({"valor": "10.00"});
    let primeira = tomar_em(&p, "pedido-1", &corpo).unwrap();
    let de_outro_fio =
        std::thread::scope(|s| s.spawn(|| tomar_em(&p, "pedido-1", &corpo)).join().unwrap());
    let e = de_outro_fio.unwrap_err();
    assert!(
        matches!(&e, Erro::Conflito(m) if m.contains("em andamento")),
        "{e:?}"
    );
    assert_eq!(e.codigo(), "conflito");
    // outra chave nao esbarra
    assert!(tomar_em(&p, "pedido-2", &corpo).is_ok());
    drop(primeira);
    let segunda = tomar_em(&p, "pedido-1", &corpo).unwrap();
    assert!(segunda.anterior().is_some(), "a primeira deixou o registro");
}

#[test]
fn mesma_chave_com_outro_corpo_ou_outro_tipo_e_recusada() {
    let p = PastaTemporaria::nova("idem-corpo");
    drop(tomar_em(&p, "k", &json!({"valor": "10.00"})).unwrap());
    let e = tomar_em(&p, "k", &json!({"valor": "11.00"})).unwrap_err();
    assert!(
        matches!(&e, Erro::Conflito(m) if m.contains("outro pedido")),
        "{e:?}"
    );
    let e = Idempotencia::tomar(
        Some(p.caminho()),
        "k",
        "emitir_nfe",
        &json!({"valor": "10.00"}),
    )
    .unwrap_err();
    assert!(matches!(e, Erro::Conflito(_)), "{e:?}");
    assert!(tomar_em(&p, "k", &json!({"valor": "10.00"})).is_ok());
}

/// O nome do arquivo e' o sha256 da chave: nenhum texto da chave vira caminho; a trava some ao soltar.
#[test]
fn arquivo_e_o_resumo_da_chave_e_a_trava_nao_fica() {
    let p = PastaTemporaria::nova("idem-arquivo");
    let i = tomar_em(&p, "../../fora", &json!({})).unwrap();
    let pasta = p.caminho().join("idempotencia");
    let mut nomes: Vec<String> = std::fs::read_dir(&pasta)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    nomes.sort();
    assert_eq!(nomes.len(), 2, "{nomes:?}");
    assert!(
        nomes.iter().all(|n| n.len() == 64 + 5 || n.len() == 64 + 6),
        "{nomes:?}"
    );
    drop(i);
    let restam: Vec<_> = std::fs::read_dir(&pasta).unwrap().collect();
    assert_eq!(restam.len(), 1, "so' o .json fica");
}

#[test]
fn registro_ilegivel_recusa_sem_emitir() {
    let p = PastaTemporaria::nova("idem-ilegivel");
    drop(tomar_em(&p, "k", &json!({})).unwrap());
    let pasta = p.caminho().join("idempotencia");
    let json = std::fs::read_dir(&pasta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|c| c.extension().is_some_and(|x| x == "json"))
        .unwrap();
    std::fs::write(&json, b"{ meio arquivo").unwrap();
    let e = tomar_em(&p, "k", &json!({})).unwrap_err();
    assert!(
        matches!(&e, Erro::Entrada(m) if m.contains("ilegivel")),
        "{e:?}"
    );
}

#[tokio::test]
async fn anotar_sem_chave_em_curso_nao_faz_nada_e_com_chave_grava_o_numero() {
    assert!(anotar("1", 7, None).is_ok());
    assert!(anterior().is_none());
    let p = PastaTemporaria::nova("idem-anotar");
    let i = tomar_em(&p, "k", &json!({})).unwrap();
    i.valer_durante(async { anotar("1", 7, Some("ABC")).unwrap() })
        .await;
    drop(i);
    let i = tomar_em(&p, "k", &json!({})).unwrap();
    let a = i.anterior().unwrap();
    assert_eq!(
        (a.serie.as_deref(), a.numero, a.chave.as_deref()),
        (Some("1"), Some(7), Some("ABC"))
    );
    let visto = i.valer_durante(async { anterior() }).await;
    assert_eq!(visto.as_ref(), Some(a));
}

// -- NF-e ---------------------------------------------------------------------------------------------------------

fn chave_nfe(c: &Cenario, chave: &str) -> Result<Idempotencia, Erro> {
    Idempotencia::tomar(
        Some(&c.pasta.caminho().join("notas")),
        chave,
        "emitir_nfe",
        &pedido(),
    )
}

/// Autorizada na primeira; a repeticao com a mesma chave nao envia nada e diz qual nota ja saiu.
#[tokio::test]
async fn nfe_repetida_com_a_mesma_chave_nao_emite_segunda_nota() {
    let c = Cenario::novo(
        "idem-nfe-aut",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let i = chave_nfe(&c, "venda-42").unwrap();
    let e = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap();
    drop(i);
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    let enviados = c.gravador.servicos().len();

    let i = chave_nfe(&c, "venda-42").unwrap();
    assert_eq!(
        i.anterior().unwrap().chave.as_deref(),
        Some(e.chave.as_str())
    );
    let erro = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap_err();
    assert!(
        matches!(&erro, Erro::Conflito(m) if m.contains(&e.chave) && m.contains("autorizada")),
        "{erro:?}"
    );
    assert_eq!(c.gravador.servicos().len(), enviados, "nada foi a SEFAZ");
    assert_eq!(c.notas.listar().unwrap().len(), 1);
    assert_eq!(
        c.notas
            .proximo_numero(crate::nfe::testes_comuns::HOM, "1")
            .unwrap(),
        2,
        "um numero so'"
    );
}

/// Sem resposta da SEFAZ a nota fica pendente: a repeticao com a chave manda retomar, nunca emite outra.
#[tokio::test]
async fn nfe_pendente_repetida_manda_retomar() {
    let c = Cenario::novo("idem-nfe-pend", vec![(AUT, tempo()), (CON, tempo())]);
    let i = chave_nfe(&c, "venda-43").unwrap();
    let e = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap();
    drop(i);
    assert_eq!(e.situacao, Some(Situacao::Pendente));
    let i = chave_nfe(&c, "venda-43").unwrap();
    let erro = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap_err();
    assert!(
        matches!(&erro, Erro::Conflito(m) if m.contains(&e.chave) && m.contains("retome")),
        "{erro:?}"
    );
    assert_eq!(c.notas.listar().unwrap().len(), 1);
}

/// A rejeitada sai da pasta: a repeticao com a chave emite de novo (nao ha nota a proteger) e regrava a chave.
#[tokio::test]
async fn nfe_rejeitada_repetida_emite_de_novo() {
    let c = Cenario::novo(
        "idem-nfe-rej",
        vec![(
            AUT,
            envio("225", "Rejeicao: Falha no Schema XML do lote de NFe", ""),
        )],
    );
    let i = chave_nfe(&c, "venda-44").unwrap();
    let e = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap();
    drop(i);
    assert_eq!(e.situacao, None);
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let i = chave_nfe(&c, "venda-44").unwrap();
    let e2 = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap();
    drop(i);
    assert_eq!(e2.situacao, Some(Situacao::Autorizada));
    assert_eq!(e2.numero, 1);
    let i = chave_nfe(&c, "venda-44").unwrap();
    assert_eq!(
        i.anterior().unwrap().chave.as_deref(),
        Some(e2.chave.as_str())
    );
}

/// Revisao cega 16/12: o registro da chave com a chave da nota estragada (nao e' chave de NF-e) era lido como "nada
/// emitido" e a repeticao emitia outra nota. Agora recusa sem enviar.
#[tokio::test]
async fn nfe_chave_anotada_invalida_recusa_sem_emitir() {
    let c = Cenario::novo(
        "idem-nfe-estragada",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    drop(chave_nfe(&c, "venda-45").unwrap());
    let pasta = c.pasta.caminho().join("notas").join("idempotencia");
    let json = std::fs::read_dir(&pasta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap();
    let mut r: Registro = serde_json::from_slice(&std::fs::read(&json).unwrap()).unwrap();
    r.serie = Some("1".into());
    r.numero = Some(1);
    r.chave = Some("123".into());
    std::fs::write(&json, serde_json::to_vec(&r).unwrap()).unwrap();
    let i = chave_nfe(&c, "venda-45").unwrap();
    let erro = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap_err();
    assert!(
        matches!(&erro, Erro::Conflito(m) if m.contains("danificado")),
        "{erro:?}"
    );
    assert_eq!(c.gravador.servicos().len(), 0, "nada foi a SEFAZ");
    assert!(c.notas.listar().unwrap().is_empty());
}

/// Revisao cega 16/12: a chave que nao grava o numero tira a pendente da pasta e nada vai a SEFAZ (o retomar nao a
/// acharia). O ramo em que nem a pendente sai devolve `Conflito` mandando NAO retomar (`emissao.rs`).
#[tokio::test]
async fn nfe_chave_que_nao_grava_tira_a_pendente_e_nada_e_enviado() {
    let c = Cenario::novo(
        "idem-nfe-nao-grava",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let i = chave_nfe(&c, "venda-46").unwrap();
    let pasta = c.pasta.caminho().join("notas").join("idempotencia");
    let json = std::fs::read_dir(&pasta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap();
    // o registro vira pasta: a gravacao atomica do numero falha
    std::fs::remove_file(&json).unwrap();
    std::fs::create_dir(&json).unwrap();
    let erro = i
        .valer_durante(emitir(&c.ctx(), pedido(), true))
        .await
        .unwrap_err();
    assert!(
        matches!(&erro, Erro::Entrada(m) if m.contains("nada foi enviado")),
        "{erro:?}"
    );
    assert_eq!(c.gravador.servicos().len(), 0, "nada foi a SEFAZ");
    assert!(c.notas.listar().unwrap().is_empty(), "a pendente saiu");
}
/// Sem chave, nada muda: dois pedidos iguais sao duas notas (o comportamento de sempre).
#[tokio::test]
async fn nfe_sem_chave_continua_como_antes() {
    let c = Cenario::novo(
        "idem-nfe-sem",
        vec![
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
        ],
    );
    emitir(&c.ctx(), pedido(), true).await.unwrap();
    emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(
        c.notas
            .proximo_numero(crate::nfe::testes_comuns::HOM, "1")
            .unwrap(),
        3
    );
}

/// O programa que morre (ou a pasta que nao grava) entre a chave e a nota: a chave ja sabe qual era. Na ordem contraria ficava
/// uma nota pendente de que a chave nao sabia, e a repeticao fazia a segunda.
#[tokio::test]
async fn a_chave_sabe_da_nota_antes_de_ela_entrar_na_pasta() {
    let c = Cenario::novo("idem-ordem", vec![]);
    // o numero vem no pedido: a unica coisa que falta gravar e' a nota
    let mut p = pedido();
    p["numero"] = json!(7);
    let tomar = || {
        Idempotencia::tomar(
            Some(&c.pasta.caminho().join("notas")),
            "venda-46",
            "emitir_nfe",
            &p,
        )
        .unwrap()
    };
    let i = tomar();
    let trava = crate::notas::trava::segurar(c.notas.pasta());
    i.valer_durante(emitir(&c.ctx(), p.clone(), true))
        .await
        .unwrap_err();
    drop(trava);
    drop(i);
    assert!(c.gravador.servicos().is_empty(), "nada foi enviado");
    assert!(c.notas.listar().unwrap().is_empty());
    assert!(tomar().anterior().unwrap().chave.is_some());
}

/// A venda ensaiada em teste sai na producao com a mesma chave; a de producao continua segurando a chave nos dois ambientes.
#[tokio::test]
async fn a_nota_de_teste_nao_segura_a_chave_na_producao() {
    let mut c = Cenario::novo(
        "idem-teste-producao",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    let segura = |config: &crate::config::Config, tp_amb: Option<&Value>| {
        crate::nfe::segura_a_chave(&c.notas, &e.chave, tp_amb, config).unwrap()
    };
    assert!(segura(&c.config, None));
    assert!(!segura(&c.config, Some(&json!(1))));
    c.config.nfe.ambiente = "producao".into();
    assert!(!segura(&c.config, None));
    assert!(segura(&c.config, Some(&json!(2))));
}

/// Preparar e emitir com a mesma chave falam do mesmo pedido, em qualquer ordem.
#[test]
fn preparar_e_emitir_com_a_mesma_chave_nao_fazem_duas_notas() {
    use crate::aguardando::{Novo, Origem};
    let p = PastaTemporaria::nova("idem-preparar");
    let agora = chrono::Utc::now();
    let armazem = Armazem::abrir(p.caminho());
    let pedir = || {
        armazem
            .criar(
                Novo {
                    acao: "emitir_nfse".into(),
                    argumentos: json!({}),
                    ambiente: "producao restrita: teste".into(),
                    emissor: Value::Null,
                    previa: json!({}),
                    pediu: Origem {
                        face: "http".into(),
                        perfil: "preparar".into(),
                        solicitante: String::new(),
                    },
                },
                24,
                agora,
            )
            .unwrap()
    };
    let pedido = pedir();
    let i = tomar_em(&p, "k", &json!({})).unwrap();
    i.conferir_para_emitir().unwrap();
    i.anotar_aguardando(&pedido.id).unwrap();
    drop(i);
    // o pedido espera uma pessoa: emitir por fora dele faria a segunda nota
    let i = tomar_em(&p, "k", &json!({})).unwrap();
    let e = i.conferir_para_emitir().unwrap_err();
    assert!(
        matches!(&e, Erro::Conflito(m) if m.contains(&pedido.id)),
        "{e:?}"
    );
    // recusado, a chave volta a valer
    armazem
        .recusar(&pedido.id, "nao era", "teste", agora)
        .unwrap();
    i.conferir_para_emitir().unwrap();
    drop(i);

    // vencido tambem solta a chave, e quem registra o vencimento e' a leitura do pedido
    let vencido = pedir();
    let depois = agora + chrono::Duration::hours(25);
    assert!(armazem.ainda_vale(&vencido.id, agora).unwrap());
    assert!(!armazem.ainda_vale(&vencido.id, depois).unwrap());
    let (_, acabou_de_vencer) = armazem.ler(&vencido.id, depois).unwrap();
    assert!(acabou_de_vencer);

    // o contrario: a chave que ja enviou nao deixa outro a' espera
    let caminho = p.caminho().join("idempotencia");
    let i = tomar_em(&p, "nfse", &json!({})).unwrap();
    i.conferir_para_preparar(|_| Ok(true)).unwrap();
    gravar(
        &i.caminho,
        &Registro {
            serie: Some("1".into()),
            numero: Some(9),
            ..i.registro.clone()
        },
    )
    .unwrap();
    drop(i);
    // o numero tomado e a nota que nao foi (recusada na montagem, ou rejeitada): nada a proteger
    let i = tomar_em(&p, "nfse", &json!({})).unwrap();
    i.conferir_para_preparar(|_| Ok(false)).unwrap();
    // enviada, ainda que sem resposta: a DPS esta na pasta
    crate::notas::Notas::abrir(p.caminho())
        .unwrap()
        .anotar_sem_resposta(&crate::notas::SemResposta {
            serie: "1".into(),
            numero: 9,
            id_dps: format!("DPS355030821122233300018100001{:015}", 9),
            ambiente: 2,
            enviada_em: agora.timestamp(),
            valor_servico: "10.00".into(),
            ..Default::default()
        })
        .unwrap();
    let e = i.conferir_para_preparar(|_| Ok(false)).unwrap_err();
    assert!(e.to_string().contains("1/9"), "{e}");
    // repetir ESTA DPS nao gasta o limite; com outra serie, outro numero ou outro ambiente, e' outra nota
    let repete = |serie, numero, ambiente| i.dps_que_se_repete(serie, numero, ambiente).unwrap();
    assert_eq!(repete("1", None, 2).as_deref(), Some("dps:1-9"));
    assert_eq!(repete("1", Some(9), 2).as_deref(), Some("dps:1-9"));
    for (serie, numero, ambiente) in [("2", None, 2), ("1", Some(10), 2), ("1", None, 1)] {
        assert_eq!(repete(serie, numero, ambiente), None);
    }
    // da NF-e, so' a nota que ainda esta na pasta segura a chave
    gravar(
        &i.caminho,
        &Registro {
            chave: Some("CHAVE".into()),
            numero: Some(9),
            ..i.registro.clone()
        },
    )
    .unwrap();
    drop(i);
    let i = tomar_em(&p, "nfse", &json!({})).unwrap();
    assert!(i.conferir_para_preparar(|_| Ok(true)).is_err());
    i.conferir_para_preparar(|_| Ok(false)).unwrap();
    assert!(caminho.exists());
}

/// A chave que nao gravou tira da fila o pedido que acabou de nascer. Se nem isso grava, o erro diz qual ficou: a repeticao criaria
/// outro igual, e os dois poderiam ser confirmados.
#[test]
fn o_pedido_sem_a_chave_sai_da_fila_ou_o_erro_diz_qual_ficou() {
    use crate::disco::falha::{self, Defeito};
    let p = PastaTemporaria::nova("idem-desfaz");
    let armazem = crate::aguardando::Armazem::abrir(p.caminho());
    let agora = chrono::Utc::now();
    let pedir = || {
        armazem
            .criar(
                crate::aguardando::Novo {
                    acao: "emitir_nfse".into(),
                    argumentos: json!({}),
                    previa: json!({}),
                    ambiente: "teste".into(),
                    emissor: Value::Null,
                    pediu: crate::aguardando::Origem {
                        face: "mcp".into(),
                        perfil: "preparar".into(),
                        solicitante: String::new(),
                    },
                },
                24,
                agora,
            )
            .unwrap()
            .id
    };
    let da_chave = || Erro::Entrada("a chave nao gravou".into());
    let id = pedir();
    let e = armazem.desfazer_sem_a_chave(&id, da_chave(), agora);
    assert_eq!(e.mensagem(), da_chave().mensagem());
    assert!(!armazem.ainda_vale(&id, agora).unwrap());
    for original in [da_chave(), Erro::Interno] {
        let id = pedir();
        falha::ligar(Defeito::SoLeitura, 1);
        let e = armazem.desfazer_sem_a_chave(&id, original, agora);
        assert!(falha::desligar().is_some());
        assert!(e.mensagem().contains(&id), "{e:?}");
        assert!(e.mensagem().contains("recuse-o"), "{e:?}");
        assert!(armazem.ainda_vale(&id, agora).unwrap());
    }
}
