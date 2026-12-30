// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NF-e em EPEC que a SEFAZ da UF recusou sai corrigida com a MESMA chave, sem mudar o que o EPEC registrou.

use chrono::Duration;
use serde_json::{json, Value};

use super::testes_comuns::*;
use super::{
    consultar, corrigir_em_epec, emitir, epec, epec_substituindo, montar_pedido, retomar, Contexto,
    DuasNotas,
};
use crate::notas::nfe::{NotasNfe, Registro, Situacao};

const NPROT_EPEC: &str = "891260000000001";
const GTIN: &str = "Rejeicao: GTIN (cEAN) invalido";

fn depois(c: &Cenario, segundos: i64) -> Contexto<'_, Gravador> {
    c.ctx().com_agora(agora() + Duration::seconds(segundos))
}

fn pedido_epec() -> Value {
    let mut p = pedido();
    p["x_just"] = json!("Falha na comunicacao com a SEFAZ de origem");
    p
}

/// O pedido da correcao: o numero da nota, sem a data, com a informacao complementar nova.
fn corrigido(r: &Registro) -> Value {
    let mut p = pedido();
    p.as_object_mut().unwrap().remove("emissao");
    p["numero"] = json!(r.numero_inteiro());
    p["serie"] = json!(r.serie);
    p["inf_cpl"] = json!("Dado corrigido");
    p
}

/// Uma NF-e em EPEC que a SEFAZ da UF recusou (611) na transmissao.
async fn recusada(rotulo: &str) -> (Cenario, Registro) {
    let c = Cenario::novo(
        rotulo,
        vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))],
    );
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    c.roteiro(vec![(AUT, envio("611", GTIN, ""))]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    assert_eq!((feitos.len(), feitos[0].status), (1, "rejeitada"));
    let aviso = feitos[0].aviso_inteiro().unwrap();
    assert!(
        aviso.contains(&chave) && aviso.contains("com o numero 1 e a serie 1"),
        "{aviso}"
    );
    let r = c.notas.registro(&chave).unwrap();
    assert_eq!(r.situacao, Situacao::Epec);
    assert!(r.recusa.contains("611") && r.corrigivel(), "{}", r.recusa);
    (c, r)
}

#[tokio::test]
async fn a_nota_em_epec_recusada_sai_corrigida_com_a_mesma_chave() {
    let (c, r) = recusada("epec-corrige").await;
    // a conferencia sem rede ja mostra a chave da nota
    let m = montar_pedido(&c.config, Some(&c.notas), corrigido(&r), true).unwrap();
    assert_eq!((m.chave.as_str(), m.numero), (r.chave.as_str(), 1));
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.chave, r.chave);
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    let mandado = c.gravador.corpos().pop().unwrap();
    assert!(mandado.contains("Dado corrigido") && mandado.contains("<tpEmis>4</tpEmis>"));
    let ficou = c.notas.registro(&r.chave).unwrap();
    assert_eq!(
        (ficou.recusa.as_str(), ficou.protocolo_epec.as_str()),
        ("", r.protocolo_epec.as_str())
    );
    assert_eq!((ficou.eventos.len(), ficou.desde), (1, r.desde));
    assert!(c
        .notas
        .ler_proc(&r.chave)
        .unwrap()
        .contains("Dado corrigido"));
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
}

#[tokio::test]
async fn o_que_o_epec_registrou_nao_muda() {
    let (c, r) = recusada("epec-fixo").await;
    let antes = c.notas.ler_assinada(&r.chave).unwrap();
    let com = |f: fn(&mut Value)| {
        let mut p = corrigido(&r);
        f(&mut p);
        p
    };
    for (p, diz) in [
        (
            com(|p| {
                p["itens"][0]["valor_unitario"] = json!("999.00");
                p["pagamentos"][0]["valor"] = json!("1998.00");
            }),
            "o valor da nota",
        ),
        (
            com(|p| p["dest"]["documento"] = json!("11222333000262")),
            "o documento do destinatario",
        ),
        (
            com(|p| p["emissao"] = json!("2026-10-01T08:00:00-03:00")),
            "data de emissao",
        ),
    ] {
        for r in [
            emitir(&c.ctx(), p.clone(), true).await.map(|_| ()),
            montar_pedido(&c.config, Some(&c.notas), p, true).map(|_| ()),
        ] {
            let e = r.unwrap_err().to_string();
            assert!(e.contains(diz), "{diz}: {e}");
        }
    }
    // nada foi a rede, e a pasta segue com a nota de antes
    assert_eq!(c.gravador.restantes(), 0);
    assert_eq!(c.notas.ler_assinada(&r.chave).unwrap(), antes);
    assert_eq!(c.notas.registro(&r.chave).unwrap(), r);
}

#[tokio::test]
async fn recusada_de_novo_ela_segue_em_epec_e_o_numero_nao_se_solta() {
    let (c, r) = recusada("epec-de-novo").await;
    c.roteiro(vec![(AUT, envio("778", "Rejeicao: NCM inexistente", ""))]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Epec));
    assert!(e.frase().contains("com a MESMA chave"), "{}", e.frase());
    assert!(e.erro().is_some());
    let ficou = c.notas.registro(&r.chave).unwrap();
    assert!(ficou.recusa.contains("778") && ficou.corrigivel() && ficou.ja_recusada);
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);
    // com o numero inutilizado, corrigir nao adianta
    c.roteiro(vec![(AUT, envio("206", "Rejeicao: NF-e inutilizada", ""))]);
    let e = emitir(&depois(&c, 1000), corrigido(&r), true)
        .await
        .unwrap();
    let frase = e.frase();
    assert!(
        frase.contains("contador") && !frase.contains("emita o pedido de novo"),
        "{frase}"
    );
    let ficou = c.notas.registro(&r.chave).unwrap();
    assert!(ficou.recusa_de_inutilizado() && !r.recusa_de_inutilizado());
    // a pasta refeita dos arquivos nao esquece a recusa
    c.notas.reindexar().unwrap();
    assert_eq!(c.notas.registro(&r.chave).unwrap().recusa, ficou.recusa);
    // o motivo da espera (468) e o do momento (656) nao pedem outra correcao
    for cstat in ["468", "656"] {
        c.roteiro(vec![(AUT, envio(cstat, "Rejeicao: espere", ""))]);
        let e = emitir(&depois(&c, 1800), corrigido(&r), true).await;
        if cstat == "468" {
            let e = e.unwrap();
            assert_eq!(e.situacao, Some(Situacao::Epec));
            assert!(e.frase().contains("retome"), "{}", e.frase());
            // sem recusa anotada, a nota se transmite pela retomada, e o numero dela esta gasto
            assert_eq!(c.notas.registro(&r.chave).unwrap().recusa, "");
        } else {
            assert!(e.unwrap_err().to_string().contains("ja foi gasto"));
        }
    }
}

#[tokio::test]
async fn sem_resposta_a_retomada_manda_a_nota_corrigida() {
    let (c, r) = recusada("epec-sem-resposta").await;
    c.roteiro(vec![(AUT, tempo()), (CON, tempo())]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Epec));
    assert!(e.frase().contains("retome"), "{}", e.frase());
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let feitos = retomar(&depois(&c, 2000)).await.unwrap();
    assert_eq!(feitos[0].situacao, Some(Situacao::Autorizada));
    assert!(c
        .gravador
        .corpos()
        .pop()
        .unwrap()
        .contains("Dado corrigido"));
}

#[tokio::test]
async fn so_se_corrige_a_que_a_sefaz_recusou() {
    let c = Cenario::novo(
        "epec-nao-recusada",
        vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))],
    );
    let chave = epec(&c.ctx(), pedido_epec(), true).await.unwrap().chave;
    let r = c.notas.registro(&chave).unwrap();
    let e = emitir(&c.ctx(), corrigido(&r), true).await.unwrap_err();
    assert!(e.to_string().contains("ja foi gasto"), "{e}");
    let e = corrigir_em_epec(&c.ctx(), corrigido(&r), true, &chave)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("nao espera mais correcao"), "{e}");
    assert_eq!(c.gravador.restantes(), 0);

    // a tela que pede a correcao de uma nota nao emite outra no lugar
    let (c, r) = recusada("epec-da-tela").await;
    let mut p = corrigido(&r);
    p.as_object_mut().unwrap().remove("numero");
    let e = corrigir_em_epec(&c.ctx(), p, true, &r.chave)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("numero e a serie dela"), "{e}");
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e = corrigir_em_epec(&c.ctx(), corrigido(&r), true, &r.chave)
        .await
        .unwrap();
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
}

/// O EPEC que substituia uma pendente continua ligado a ela depois de corrigido.
#[tokio::test]
async fn a_correcao_guarda_o_vinculo_com_a_original() {
    let c = Cenario::novo("epec-vinculo", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap()
        .registrado
        .chave;
    c.notas.anotar_recusa(&novo, "cStat 611: GTIN").unwrap();
    let r = c.notas.registro(&novo).unwrap();
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e = emitir(&c.ctx(), corrigido(&r), true).await.unwrap();
    assert_eq!(
        (e.chave, e.situacao),
        (novo.clone(), Some(Situacao::Autorizada))
    );
    assert_eq!(c.notas.registro(&novo).unwrap().substitui, original);
    assert_eq!(c.notas.registro(&original).unwrap().substituida_por, novo);
}

/// A NF-e do EPEC com o numero inutilizado nunca sai: a original autorizada e' a unica da venda, e nada manda corrigir nem
/// cancelar.
#[tokio::test]
async fn com_o_numero_do_epec_inutilizado_so_a_original_vale() {
    let c = Cenario::novo("epec-inutilizado", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap()
        .registrado
        .chave;
    let inutilizada = || envio("206", "Rejeicao: NF-e inutilizada", "");
    // a original so' aparece autorizada na segunda retomada, com a do EPEC ja recusada
    c.roteiro(vec![(CON, tempo()), (AUT, inutilizada())]);
    retomar(&depois(&c, 5)).await.unwrap();
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (AUT, inutilizada()),
    ]);
    let feitos = retomar(&depois(&c, 600)).await.unwrap();
    assert_eq!(feitos.len(), 2);
    for f in &feitos {
        let aviso = f.aviso_inteiro().unwrap();
        assert!(
            aviso.contains("contador") && !aviso.contains("corrija"),
            "{aviso}"
        );
    }
    // com outra nota sem resposta no lote, o erro ainda manda falar com o contador
    let mut sem = feitos[0].clone();
    (sem.status, sem.situacao) = ("sem_resposta", Some(Situacao::Pendente));
    sem.resultado = Value::Null;
    let lote: Vec<_> = [sem].into_iter().chain(feitos.iter().cloned()).collect();
    let erro = super::erro_da_retomada(&lote).unwrap().to_string();
    assert!(
        erro.contains("sem resultado") && erro.contains("contador"),
        "{erro}"
    );
    let do_epec = feitos.iter().find(|f| f.chave == novo).unwrap();
    assert_eq!(do_epec.duas_notas, Some(DuasNotas::SoAOriginalVale));
    let r = c.notas.registro(&novo).unwrap();
    c.roteiro(vec![(AUT, inutilizada())]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.duas_notas, Some(DuasNotas::SoAOriginalVale));
}

/// Com a NF-e do EPEC recusada, a original autorizada e' a unica nota da venda: so' se cancela depois da correcao.
#[tokio::test]
async fn a_original_nao_se_cancela_antes_da_correcao() {
    let c = Cenario::novo("epec-e-original", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    let novo = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap()
        .registrado
        .chave;
    // na mesma retomada: a original aparece autorizada e a do EPEC e' recusada
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (AUT, envio("611", GTIN, "")),
    ]);
    let feitos = retomar(&depois(&c, 5)).await.unwrap();
    let de = |k: &str| feitos.iter().find(|f| f.chave == k).unwrap();
    assert_eq!(de(&original).a_fazer(), "consultar");
    assert!(de(&original)
        .aviso_inteiro()
        .unwrap()
        .contains("corrija a 2"));
    assert_eq!(de(&novo).duas_notas, Some(DuasNotas::CorrijaEstaAntes));
    assert_eq!(c.notas.registro(&original).unwrap().a_fazer(), "consultar");
    // corrigida e sem resposta: ela ainda pode ser recusada de novo, e a original segue sendo a unica que vale
    let r = c.notas.registro(&novo).unwrap();
    c.roteiro(vec![(AUT, tempo()), (CON, tempo())]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Epec));
    assert_eq!(e.duas_notas, Some(DuasNotas::RetomeEstaAntes));
    assert_eq!(c.notas.registro(&original).unwrap().a_fazer(), "consultar");
    // a pasta refeita dos arquivos tambem sabe disso
    c.notas.reindexar().unwrap();
    assert_eq!(c.notas.registro(&original).unwrap().a_fazer(), "consultar");
    // recusada de novo, quem corrige ve que e' para corrigir antes de cancelar a outra
    c.roteiro(vec![(AUT, envio("611", GTIN, ""))]);
    retomar(&depois(&c, 2000)).await.unwrap();
    let r = c.notas.registro(&novo).unwrap();
    c.roteiro(vec![(AUT, envio("611", GTIN, ""))]);
    let e = emitir(&depois(&c, 2500), corrigido(&r), true)
        .await
        .unwrap();
    assert_eq!(e.duas_notas, Some(DuasNotas::CorrijaEstaAntes));
    // corrigida, a ordem de cancelar a original volta, e quem corrigiu a ve
    let r = c.notas.registro(&novo).unwrap();
    c.roteiro(vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))]);
    let e = emitir(&depois(&c, 3000), corrigido(&r), true)
        .await
        .unwrap();
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    assert_eq!(e.duas_notas, Some(DuasNotas::CanceleAOriginal));
    assert!(e.frase().contains("cancele-a"), "{}", e.frase());
    assert_eq!(c.notas.registro(&original).unwrap().a_fazer(), "cancelar");
}

/// A consulta que leu a nota antes da correcao nao guarda o protocolo da corrigida com o XML de antes.
#[tokio::test]
async fn a_consulta_nao_junta_o_protocolo_ao_xml_trocado_no_meio() {
    let (c, r) = recusada("epec-consulta").await;
    let antes = c.notas.ler_assinada(&r.chave).unwrap().unwrap();
    let nova = antes.replace("<verProc>", "<verProc>CORRIGIDA ");
    assert_ne!(nova, antes);
    // a outra janela troca o XML enquanto a resposta vem
    let (pasta, linha, xml) = (c.notas.pasta().to_path_buf(), r.clone(), nova.clone());
    let trocar = move |corpo: &str| {
        let notas = NotasNfe::abrir(pasta.parent().unwrap()).unwrap();
        notas.trocar_a_do_epec(&linha, &xml).unwrap();
        match consulta("100", "Autorizado o uso da NF-e", NPROT) {
            Resp::Din(f) => f(corpo),
            outra => outra,
        }
    };
    c.roteiro(vec![(CON, Resp::Din(Box::new(trocar)))]);
    let v = consultar(&c.ctx(), &r.chave).await.unwrap();
    assert_eq!(v.situacao, Some(Situacao::Epec));
    assert!(c.notas.ler_proc(&r.chave).is_err());
    assert_eq!(c.notas.ler_assinada(&r.chave).unwrap().unwrap(), nova);
    // com a outra janela ainda mandando a nota, tambem nao
    let certo = || (CON, consulta("100", "Autorizado o uso da NF-e", NPROT));
    c.roteiro(vec![certo()]);
    let vez = c.notas.vez_de_enviar().unwrap();
    let v = consultar(&c.ctx(), &r.chave).await.unwrap();
    assert_eq!(
        (v.situacao, v.em_outra_janela),
        (Some(Situacao::Epec), true)
    );
    let aviso = v.para_json()["aviso"].to_string();
    assert!(aviso.contains("consulte de novo"), "{aviso}");
    drop(vez);
    // sem ninguem no meio, a consulta fecha a nota com o XML que esta na pasta
    c.roteiro(vec![certo()]);
    let v = consultar(&c.ctx(), &r.chave).await.unwrap();
    assert_eq!(
        (v.situacao, v.em_outra_janela),
        (Some(Situacao::Autorizada), false)
    );
    assert!(c.notas.ler_proc(&r.chave).unwrap().contains("CORRIGIDA "));
}

/// A original que so' sai autorizada depois da recusa da NF-e do EPEC: o aviso nao manda cancela-la porque o EPEC se registrou.
#[tokio::test]
async fn a_original_autorizada_depois_da_recusa_espera_a_correcao() {
    let c = Cenario::novo("epec-original-depois", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap();
    c.roteiro(vec![(CON, tempo()), (AUT, envio("611", GTIN, ""))]);
    retomar(&depois(&c, 5)).await.unwrap();
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (AUT, tempo()),
        (CON, tempo()),
    ]);
    let feitos = retomar(&depois(&c, 900)).await.unwrap();
    let f = feitos.iter().find(|f| f.chave == original).unwrap();
    assert_eq!(f.a_fazer(), "consultar");
    let aviso = f.aviso_inteiro().unwrap();
    assert!(
        aviso.contains("corrija a 2") && !aviso.contains("estiver registrado"),
        "{aviso}"
    );
}

/// A linha que so' tem a recusa, sem a marca de que ja houve uma: corrigida e sem resposta, ela ainda segura a original.
#[tokio::test]
async fn a_linha_sem_a_marca_da_recusa_segura_a_original() {
    let c = Cenario::novo("epec-sem-marca", vec![(AUT, tempo()), (CON, tempo())]);
    let original = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    c.roteiro(vec![(EVT, evento("136", "Evento registrado", NPROT_EPEC))]);
    let e = epec_substituindo(&c.ctx(), pedido_epec(), true, Some(&original))
        .await
        .unwrap();
    c.roteiro(vec![
        (CON, consulta("100", "Autorizado", NPROT)),
        (AUT, envio("611", GTIN, "")),
    ]);
    retomar(&depois(&c, 5)).await.unwrap();
    let indice = c.notas.pasta().join("indice.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&indice).unwrap()).unwrap();
    for n in v["notas"].as_array_mut().unwrap() {
        n.as_object_mut().unwrap().remove("ja_recusada");
    }
    std::fs::write(&indice, v.to_string()).unwrap();
    let a_fazer = || c.notas.registro(&original).unwrap().a_fazer();
    assert!(c.notas.registro(&e.registrado.chave).unwrap().ja_recusada);
    assert_eq!(a_fazer(), "consultar");
    let r = c.notas.registro(&e.registrado.chave).unwrap();
    c.roteiro(vec![(AUT, tempo()), (CON, tempo())]);
    let e = emitir(&depois(&c, 900), corrigido(&r), true).await.unwrap();
    assert_eq!(e.duas_notas, Some(DuasNotas::RetomeEstaAntes));
    assert_eq!(a_fazer(), "consultar");
    // autorizada por um evento, a recusa de antes nao conta mais
    let r = c.notas.registro(&e.chave).unwrap();
    let pede = |s| DuasNotas::depois_do_evento(&c.notas, &r, s);
    assert_eq!(pede(Situacao::Epec), Some(DuasNotas::RetomeEstaAntes));
    assert_eq!(
        pede(Situacao::Autorizada),
        Some(DuasNotas::CanceleAOriginal)
    );
}

/// O 539 so' diz onde o XML do cupom ficou se ele ficou.
#[test]
fn o_cupom_sem_arquivo_nao_se_diz_guardado() {
    let texto = super::emissao::o_cupom_saiu_da_lista;
    assert!(texto("k", true).contains("recusadas/k-NFe.xml"));
    let sem = texto("k", false);
    assert!(
        !sem.contains("recusadas/") && sem.contains("nao estava na pasta"),
        "{sem}"
    );
}

/// Cada campo que o EPEC registrou, mudado sozinho no XML: a correcao e' recusada pelo nome dele.
#[tokio::test]
async fn cada_campo_do_epec_se_confere() {
    let (c, r) = recusada("epec-campos").await;
    let antes = c.notas.ler_assinada(&r.chave).unwrap().unwrap();
    // troca o valor da tag dentro do grupo (ou poe a tag nele)
    let com = |grupo: &str, tag: &str, valor: &str| {
        let i = antes.find(&format!("<{grupo}>")).unwrap() + grupo.len() + 2;
        let f = i + antes[i..].find(&format!("</{grupo}>")).unwrap();
        let dentro = &antes[i..f];
        let (abre, fecha) = (format!("<{tag}>"), format!("</{tag}>"));
        let novo = match (dentro.find(&abre), dentro.find(&fecha)) {
            (Some(a), Some(b)) => {
                format!("{}{valor}{}", &dentro[..a + abre.len()], &dentro[b..])
            }
            _ => format!("{dentro}{abre}{valor}{fecha}"),
        };
        format!("{}{novo}{}", &antes[..i], &antes[f..])
    };
    super::correcao::como_o_epec_registrou(&r, &antes, &antes).unwrap();
    for (grupo, tag, valor, diz) in [
        (
            "emit",
            "IE",
            "110042490114",
            "inscricao estadual do emitente",
        ),
        ("ide", "tpNF", "0", "o tipo"),
        (
            "dest",
            "IE",
            "12345674",
            "inscricao estadual do destinatario",
        ),
        ("enderDest", "UF", "RJ", "a UF do destinatario"),
        ("ICMSTot", "vNF", "1.11", "o valor da nota"),
        ("ICMSTot", "vICMS", "1.11", "o valor do ICMS,"),
        ("ICMSTot", "vST", "1.11", "o valor do ICMS-ST"),
    ] {
        let nova = com(grupo, tag, valor);
        assert_ne!(nova, antes, "{tag}");
        let e = super::correcao::como_o_epec_registrou(&r, &antes, &nova).unwrap_err();
        assert!(e.to_string().contains(diz), "{tag}: {e}");
    }
}

/// So' a nota em EPEC recusada, e que nao esta em outro EPEC, troca de XML com a mesma chave.
#[tokio::test]
async fn so_a_recusada_em_epec_troca_de_xml() {
    let c = Cenario::novo("epec-troca", vec![(AUT, tempo()), (CON, tempo())]);
    let chave = emitir(&c.ctx(), pedido(), true).await.unwrap().chave;
    let r = c.notas.registro(&chave).unwrap();
    assert_eq!(r.situacao, Situacao::Pendente);
    let antes = c.notas.ler_assinada(&chave).unwrap();
    assert!(c.notas.trocar_a_do_epec(&r, "<outra/>").is_err());
    assert_eq!(c.notas.ler_assinada(&chave).unwrap(), antes);
    let em_epec = Registro {
        situacao: Situacao::Epec,
        recusa: "cStat 611: x".into(),
        ..r
    };
    assert!(em_epec.corrigivel());
    let trocada = Registro {
        substituida_por: "outra".into(),
        ..em_epec
    };
    assert!(!trocada.corrigivel());
}
