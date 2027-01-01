// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e recebidas de ponta a ponta: o cliente real da biblioteca sobre um transporte de teste (nada toca a rede), a pasta
//! de notas de verdade e o relogio fixo.

use rustnf::nfse::adn::{CursorAdn, PapelTitular};
use rustnf::nfse::leitura::ler_nfse;
use rustnf::nfse::sefin::FalhaRede;

use super::*;
use crate::notas::{Notas, Situacao};
use crate::testes_adn::{
    chave, cliente, doc_nfse, em, item, item_cancelamento, item_nfse, lote, nenhum, nfse_xml,
    recusa, Resp, TERCEIRO, TITULAR,
};
use crate::testes_comuns::PastaTemporaria;
use crate::testes_sefin::{chave as chave_emitida, pasta_com, registro, situacao_de};

fn emitente() -> Emitente {
    Emitente {
        cnpj: TITULAR.into(),
        ..Emitente::default()
    }
}

fn arquivo_do_cursor(notas: &Notas) -> std::path::PathBuf {
    notas
        .pasta()
        .join("recebidas")
        .join(format!("cursor-restrita-{TITULAR}.json"))
}

fn ult_nsu(notas: &Notas) -> u64 {
    PastaRecebidas::abrir(notas)
        .unwrap()
        .cursor("restrita", TITULAR)
        .unwrap()
        .ult_nsu
}

/// Uma NFS-e em que o titular e' o tomador (o prestador e' o CPF de fora).
fn xml_tomador(n: u64) -> (String, String) {
    let ch = chave(TERCEIRO, n);
    let xml = nfse_xml(&ch, TERCEIRO, TITULAR, "1", n);
    (ch, xml)
}

/// Uma NFS-e em que o titular e' o prestador, de DPS serie `serie` e numero `n_dps`.
fn xml_emitente(n: u64, serie: &str, n_dps: u64) -> (String, String) {
    let ch = chave(TITULAR, n);
    let xml = nfse_xml(&ch, TITULAR, TERCEIRO, serie, n_dps);
    (ch, xml)
}

async fn rodar(c: &dyn Emissor, notas: &Notas, lotes: Option<usize>) -> Result<Sincronizada, Erro> {
    sincronizar(c, notas, &emitente(), lotes).await
}

#[tokio::test]
async fn sincroniza_duas_notas_e_um_cancelamento() {
    let p = PastaTemporaria::nova("recebidas-sync");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch_t, xml_t) = xml_tomador(5);
    let (ch_e, xml_e) = xml_emitente(6, "1", 6);
    let (cliente, gravador) = cliente(vec![
        lote(vec![
            item_nfse(1, &ch_t, &xml_t),
            item_nfse(2, &ch_e, &xml_e),
            item_cancelamento(3, &ch_t),
        ]),
        nenhum(),
    ]);
    let s = rodar(&cliente, &notas, None).await.unwrap();

    assert_eq!(s.para_json()["status"], "em_dia");
    assert!(s.erro().is_none());
    assert_eq!(
        s.tipos,
        Contagem {
            notas: 2,
            eventos: 1,
            outros: 0,
            crus: 0
        }
    );
    assert_eq!(
        s.papeis,
        Papeis {
            emitente: 1,
            tomador: 1,
            intermediario: 0,
            outro: 0
        }
    );
    assert_eq!((s.lotes, s.ult_nsu, s.ha_mais), (1, 3, false));
    // a espera de uma hora, em hora de Brasilia: 12:00 UTC + 1 h = 10:00 -03:00
    assert_eq!(
        s.espera_ate.unwrap().to_rfc3339(),
        "2026-11-29T10:00:00-03:00"
    );
    assert!(s.frase.contains("10:00"), "{}", s.frase);
    assert_eq!(gravador.urls().len(), 2);
    assert!(gravador.urls()[0].ends_with("/DFe/0?cnpjConsulta=11222333000181&lote=true"));

    let mes = notas.pasta().join("recebidas").join("2026").join("10");
    assert!(mes.join(format!("{ch_t}-nfse.xml")).is_file());
    assert!(mes.join(format!("{ch_e}-nfse.xml")).is_file());
    assert!(mes.join(format!("{ch_t}-101101-1-evento.xml")).is_file());
    let lista = listar(&notas, &FiltroRecebidas::default()).unwrap();
    assert_eq!(lista.len(), 2);
    let t = lista.iter().find(|r| r.chave == ch_t).unwrap();
    assert_eq!(t.situacao, SituacaoRecebida::Cancelada);
    assert_eq!(t.papel, Papel::Tomador);
    let e = lista.iter().find(|r| r.chave == ch_e).unwrap();
    assert_eq!(e.situacao, SituacaoRecebida::Autorizada);
    assert_eq!(e.papel, Papel::Emitente);
    assert_eq!(ult_nsu(&notas), 3);
}

#[tokio::test]
async fn o_mesmo_lote_duas_vezes_nao_duplica_nada() {
    let p = PastaTemporaria::nova("recebidas-repete-sync");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch, xml) = xml_tomador(5);
    let respostas = || {
        vec![
            lote(vec![item_nfse(1, &ch, &xml), item_cancelamento(2, &ch)]),
            nenhum(),
        ]
    };
    let (c1, _) = cliente(respostas());
    rodar(&c1, &notas, None).await.unwrap();
    // uma queda antes do cursor: o ADN entrega o mesmo lote de novo
    std::fs::remove_file(arquivo_do_cursor(&notas)).unwrap();
    let (c2, _) = cliente(respostas());
    rodar(&c2, &notas, None).await.unwrap();

    let lista = listar(&notas, &FiltroRecebidas::default()).unwrap();
    assert_eq!(lista.len(), 1, "uma linha por nota");
    assert_eq!(lista[0].eventos.len(), 1, "um evento por tipo e sequencia");
    let mes = notas.pasta().join("recebidas").join("2026").join("10");
    assert_eq!(std::fs::read_dir(mes).unwrap().count(), 2);
}

#[tokio::test]
async fn a_queda_na_gravacao_deixa_o_cursor_no_lote_anterior() {
    let p = PastaTemporaria::nova("recebidas-queda-sync");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch1, xml1) = xml_tomador(5);
    let (ch2, xml2) = xml_tomador(6);
    // o arquivo da segunda nota nao pode ser gravado: no lugar dele ha uma pasta (disco que falha)
    std::fs::create_dir_all(
        notas
            .pasta()
            .join("recebidas")
            .join("2026")
            .join("10")
            .join(format!("{ch2}-nfse.xml")),
    )
    .unwrap();
    let (c, _) = cliente(vec![
        lote(vec![item_nfse(1, &ch1, &xml1)]),
        lote(vec![item_nfse(2, &ch2, &xml2)]),
        nenhum(),
    ]);
    let e = rodar(&c, &notas, None).await.unwrap_err();
    assert!(matches!(e, Erro::Entrada(_)), "{e:?}");
    assert_eq!(ult_nsu(&notas), 1, "o cursor ficou no lote que gravou");
    let lista = listar(&notas, &FiltroRecebidas::default()).unwrap();
    assert_eq!(lista.len(), 1);
}

#[tokio::test]
async fn nenhum_documento_grava_a_espera_e_a_chamada_seguinte_nao_vai_a_rede() {
    let p = PastaTemporaria::nova("recebidas-espera");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (c, gravador) = cliente(vec![nenhum()]);
    let primeira = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(primeira.para_json()["status"], "em_dia");
    assert_eq!(gravador.urls().len(), 1);
    assert!(
        arquivo_do_cursor(&notas).is_file(),
        "a espera ficou gravada no cursor"
    );

    // outra chamada, outro processo: so' o arquivo do cursor lembra da espera
    let segunda = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(gravador.urls().len(), 1, "nao foi a rede");
    assert_eq!(segunda.para_json()["status"], "aguarde");
    assert!(segunda.erro().is_none(), "ainda nao e' hora nao e' falha");
    assert_eq!(
        segunda.espera_ate.unwrap().to_rfc3339(),
        "2026-11-29T10:00:00-03:00"
    );
    assert!(segunda.frase.contains("Aguarde"), "{}", segunda.frase);
}

#[tokio::test]
async fn evento_que_chega_antes_da_nota_vale_quando_ela_chega() {
    let p = PastaTemporaria::nova("recebidas-antes");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch, xml) = xml_tomador(5);
    let (c, _) = cliente(vec![
        lote(vec![item_cancelamento(1, &ch)]),
        lote(vec![item_nfse(2, &ch, &xml)]),
        nenhum(),
    ]);
    rodar(&c, &notas, None).await.unwrap();
    let r = mostrar(&notas, &ch).unwrap();
    assert_eq!(r.recebida.situacao, SituacaoRecebida::Cancelada);
    assert_eq!(r.recebida.eventos.len(), 1);
    assert_eq!(cursor(&notas).unwrap()["eventos_sem_nota"], 0);
}

#[tokio::test]
async fn o_cancelamento_de_nota_da_pasta_de_emitidas_atualiza_a_emitida() {
    let (_p, notas) = pasta_com(
        "recebidas-emitida-sync",
        &[
            registro(1, Situacao::Autorizada, "Cliente A"),
            registro(2, Situacao::Autorizada, "Cliente B"),
        ],
    );
    let (c, _) = cliente(vec![
        lote(vec![item_cancelamento(1, &chave_emitida(1))]),
        nenhum(),
    ]);
    rodar(&c, &notas, None).await.unwrap();
    assert_eq!(situacao_de(&notas, 1), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 2), Situacao::Autorizada);
}

#[tokio::test]
async fn aviso_da_numeracao_quando_a_dps_foi_usada_fora_do_programa() {
    let p = PastaTemporaria::nova("recebidas-aviso");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch, xml) = xml_emitente(6, "1", 42);
    let (c, _) = cliente(vec![lote(vec![item_nfse(1, &ch, &xml)]), nenhum()]);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(s.avisos.len(), 1, "{:?}", s.avisos);
    let a = &s.avisos[0];
    assert!(
        a.contains("a DPS serie 1 numero 42 foi usada fora do rustnf"),
        "{a}"
    );
    assert!(a.contains("E0014"), "{a}");
    assert!(a.contains("--proximo 43"), "{a}");
    assert_eq!(s.para_json()["avisos"][0], json!(a));
    // a sincronizacao nao mexe na numeracao
    assert_eq!(notas.proximo_numero("1").unwrap(), 1);

    // o aviso vale ate a pessoa ajustar: depois do ajuste, some
    notas.definir_proximo("1", 43).unwrap();
    let (c, _) = cliente(vec![]);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert!(s.avisos.is_empty(), "{:?}", s.avisos);
}

#[tokio::test]
async fn a_numeracao_fora_do_programa_se_le_da_pasta_sem_sincronizar() {
    let p = PastaTemporaria::nova("recebidas-numeracao-fora");
    let notas = Notas::abrir(p.caminho()).unwrap();
    assert_eq!(
        numeracao_fora(&notas, &emitente(), "restrita").unwrap(),
        None
    );
    let (a, xa) = xml_emitente(6, "1", 42);
    let (b, xb) = xml_emitente(7, "1", 40);
    let (c, _) = cliente(vec![
        lote(vec![item_nfse(1, &a, &xa), item_nfse(2, &b, &xb)]),
        nenhum(),
    ]);
    rodar(&c, &notas, None).await.unwrap();
    // sem a rede: o indice da pasta basta, e o texto e' o mesmo do aviso da sincronizacao
    let n = numeracao_fora(&notas, &emitente(), "restrita")
        .unwrap()
        .unwrap();
    assert_eq!((n.serie, n.maior, n.quantas, n.proximo()), (1, 42, 2, 43));
    assert!(
        n.aviso().contains("--serie 1 --proximo 43"),
        "{}",
        n.aviso()
    );
    // em producao, a nota de TESTE nao manda pular numero
    assert_eq!(
        numeracao_fora(&notas, &emitente(), "producao").unwrap(),
        None
    );
    // depois do ajuste da numeracao, some
    notas.definir_proximo("1", 43).unwrap();
    assert_eq!(
        numeracao_fora(&notas, &emitente(), "restrita").unwrap(),
        None
    );
}

#[tokio::test]
async fn sem_aviso_com_numero_menor_serie_de_outro_papel_ou_nota_da_pasta() {
    let (_p, notas) = pasta_com(
        "recebidas-sem-aviso",
        &[registro(5, Situacao::Autorizada, "Cliente")],
    );
    // a pasta de emitidas ja esta no 5: o proximo e' o 6
    assert_eq!(notas.proximo_numero("1").unwrap(), 6);
    let (menor_ch, menor) = xml_emitente(10, "1", 3);
    let (outra_ch, outra_serie) = xml_emitente(11, "2", 90);
    let (tomador_ch, tomador) = xml_tomador(12);
    // a nota que o proprio programa emitiu tem a chave 5 da pasta de emitidas: nao e' "fora do rustnf"
    let ch_da_pasta = chave_emitida(5);
    let da_pasta = nfse_xml(&ch_da_pasta, TITULAR, TERCEIRO, "1", 90);
    let (c, _) = cliente(vec![
        lote(vec![
            item_nfse(1, &menor_ch, &menor),
            item_nfse(2, &outra_ch, &outra_serie),
            item_nfse(3, &tomador_ch, &tomador),
            item_nfse(4, &ch_da_pasta, &da_pasta),
        ]),
        nenhum(),
    ]);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert!(s.avisos.is_empty(), "{:?}", s.avisos);
    assert_eq!(s.tipos.notas, 4);

    // e com o numero igual ao proximo, avisa (o limite e' >=, nao >)
    let (igual_ch, igual) = xml_emitente(13, "1", 6);
    std::fs::remove_file(arquivo_do_cursor(&notas)).unwrap();
    let (c, _) = cliente(vec![lote(vec![item_nfse(5, &igual_ch, &igual)]), nenhum()]);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(s.avisos.len(), 1);
    assert!(s.avisos[0].contains("numero 6 "), "{:?}", s.avisos);
}

#[tokio::test]
async fn a_serie_do_aviso_e_a_do_emitente_da_configuracao() {
    let p = PastaTemporaria::nova("recebidas-serie");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch, xml) = xml_emitente(6, "2", 7);
    let (c, _) = cliente(vec![lote(vec![item_nfse(1, &ch, &xml)]), nenhum()]);
    let com_serie_2 = Emitente {
        serie: "002".into(),
        ..emitente()
    };
    let s = sincronizar(&c, &notas, &com_serie_2, None).await.unwrap();
    assert_eq!(s.avisos.len(), 1, "{:?}", s.avisos);
    assert!(s.avisos[0].contains("serie 2 numero 7"), "{:?}", s.avisos);
}

#[tokio::test]
async fn cursor_torto_e_erro_e_nada_e_apagado_nem_chamado() {
    let p = PastaTemporaria::nova("recebidas-torto-sync");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch, xml) = xml_tomador(5);
    let (c1, _) = cliente(vec![lote(vec![item_nfse(1, &ch, &xml)]), nenhum()]);
    rodar(&c1, &notas, None).await.unwrap();
    std::fs::write(arquivo_do_cursor(&notas), "isto nao e' um cursor").unwrap();

    let (c2, gravador) = cliente(vec![]);
    let e = rodar(&c2, &notas, None).await.unwrap_err();
    assert!(e.to_string().contains("cursor das NFS-e recebidas"), "{e}");
    assert!(
        gravador.urls().is_empty(),
        "sem cursor legivel nao se chama o ADN"
    );
    assert_eq!(
        std::fs::read_to_string(arquivo_do_cursor(&notas)).unwrap(),
        "isto nao e' um cursor"
    );
    assert_eq!(
        listar(&notas, &FiltroRecebidas::default()).unwrap().len(),
        1,
        "as notas ficam"
    );
    assert!(cursor(&notas).is_err());
}

#[tokio::test]
async fn recusa_certificado_e_sem_resposta_tem_cada_um_seu_codigo_de_saida() {
    let p = PastaTemporaria::nova("recebidas-codigos");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let casos = [
        (recusa(400, "E2243", "consulta recusada"), "rejeitada", 3),
        (
            recusa(403, "E2210", "certificado invalido"),
            "certificado",
            3,
        ),
        (Resp::R(500, Vec::new()), "indisponivel", 4),
        (Resp::F(FalhaRede::Tempo), "indisponivel", 4),
    ];
    for (resposta, status, saida) in casos {
        let (c, _) = cliente(vec![resposta]);
        let s = rodar(&c, &notas, None).await.unwrap();
        assert_eq!(s.para_json()["status"], status);
        let e = s.erro().unwrap();
        assert_eq!(e.codigo_saida(), saida, "{status}: {e}");
    }
    assert!(!arquivo_do_cursor(&notas).exists(), "nada andou");
}

#[tokio::test]
async fn lotes_fora_da_faixa_nao_chamam_a_rede() {
    let p = PastaTemporaria::nova("recebidas-uso");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (c, gravador) = cliente(vec![]);
    for lotes in [0, LOTES_MAXIMO + 1] {
        let e = rodar(&c, &notas, Some(lotes)).await.unwrap_err();
        assert!(matches!(e, Erro::Uso(_)), "{e:?}");
    }
    assert!(gravador.urls().is_empty());
}

#[tokio::test]
async fn ha_mais_quando_o_limite_de_lotes_para_antes_do_fim() {
    let p = PastaTemporaria::nova("recebidas-ha-mais");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch1, xml1) = xml_tomador(5);
    let (ch2, xml2) = xml_tomador(6);
    let (c, _) = cliente(vec![
        lote(vec![item_nfse(1, &ch1, &xml1)]),
        lote(vec![item_nfse(2, &ch2, &xml2)]),
    ]);
    let s = rodar(&c, &notas, Some(1)).await.unwrap();
    assert!(s.ha_mais);
    assert_eq!(s.para_json()["status"], "parcial");
    assert_eq!(s.lotes, 1);
    assert!(s.espera_ate.is_none());
    assert_eq!(ult_nsu(&notas), 1);
}

#[tokio::test]
async fn documento_que_nao_abriu_fica_guardado_e_conta() {
    let p = PastaTemporaria::nova("recebidas-cru");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (c, _) = cliente(vec![
        lote(vec![
            item(1, &chave(TERCEIRO, 5), "NFSE", None, "isto nao e' XML"),
            item(2, &chave(TERCEIRO, 6), "DPS", None, "<DPS/>"),
        ]),
        nenhum(),
    ]);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(s.tipos.crus, 1);
    assert_eq!(s.tipos.outros, 1);
    assert_eq!(s.crus, vec![1]);
    assert_eq!(s.para_json()["crus"][0], "1");
    let outros = notas.pasta().join("recebidas").join("outros");
    assert!(outros.join("1-cru.xml").is_file());
    assert!(outros.join("2-outro.xml").is_file());
    assert!(listar(&notas, &FiltroRecebidas::default())
        .unwrap()
        .is_empty());
}

/// Tres notas de competencias e papeis diferentes na pasta.
async fn pasta_de_tres() -> (PastaTemporaria, Notas, [String; 3]) {
    let p = PastaTemporaria::nova("recebidas-lista");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let (ch1, x1) = xml_tomador(5);
    let (ch2, x2) = xml_tomador(6);
    let (ch3, x3) = xml_emitente(7, "1", 7);
    let (c, _) = cliente(vec![
        lote(vec![
            item_nfse(1, &ch1, &em(&x1, "2026-08-15")),
            item_nfse(2, &ch2, &em(&x2, "2026-10-15")),
            item_nfse(3, &ch3, &em(&x3, "2026-09-15")),
            item_cancelamento(4, &ch2),
        ]),
        nenhum(),
    ]);
    rodar(&c, &notas, None).await.unwrap();
    (p, notas, [ch1, ch2, ch3])
}

#[tokio::test]
async fn listar_da_mais_recente_para_a_mais_antiga_e_filtra() {
    let (_p, notas, [ch1, ch2, ch3]) = pasta_de_tres().await;
    let chaves = |f: &FiltroRecebidas| -> Vec<String> {
        listar(&notas, f)
            .unwrap()
            .into_iter()
            .map(|r| r.chave)
            .collect()
    };
    assert_eq!(
        chaves(&FiltroRecebidas::default()),
        [ch2.clone(), ch3.clone(), ch1.clone()]
    );
    let por_papel = FiltroRecebidas {
        papel: Some(Papel::Emitente),
        ..FiltroRecebidas::default()
    };
    assert_eq!(chaves(&por_papel), std::slice::from_ref(&ch3));
    let por_situacao = FiltroRecebidas {
        situacao: Some(SituacaoRecebida::Cancelada),
        ..FiltroRecebidas::default()
    };
    assert_eq!(chaves(&por_situacao), std::slice::from_ref(&ch2));
    let por_periodo = FiltroRecebidas {
        de: Some("2026-09".into()),
        ate: Some("2026-09".into()),
        ..FiltroRecebidas::default()
    };
    assert_eq!(
        chaves(&por_periodo),
        std::slice::from_ref(&ch3),
        "a competencia, inclusive nas pontas"
    );
    let desde = FiltroRecebidas {
        de: Some("2026-09".into()),
        ..FiltroRecebidas::default()
    };
    assert_eq!(chaves(&desde), [ch2.clone(), ch3.clone()]);
    for busca in [
        "prestador",
        "PRESTADOR",
        "cliente fict",
        TERCEIRO,
        "52998224",
        &ch1,
    ] {
        let f = FiltroRecebidas {
            busca: busca.into(),
            ..FiltroRecebidas::default()
        };
        assert!(!chaves(&f).is_empty(), "{busca}");
    }
    let nenhuma = FiltroRecebidas {
        busca: "ninguem com esse nome".into(),
        ..FiltroRecebidas::default()
    };
    assert!(chaves(&nenhuma).is_empty());
    let torto = FiltroRecebidas {
        de: Some("09/2026".into()),
        ..FiltroRecebidas::default()
    };
    assert!(matches!(listar(&notas, &torto), Err(Erro::Entrada(_))));
}

#[tokio::test]
async fn mostrar_da_a_nota_os_eventos_e_o_caminho() {
    let (_p, notas, [_, ch2, _]) = pasta_de_tres().await;
    // a chave colada com pontuacao e em minusculas
    let colada = format!("{}.{}", &ch2[..10], ch2[10..].to_lowercase());
    let d = mostrar(&notas, &colada).unwrap();
    assert_eq!(d.recebida.chave, ch2);
    assert!(d.arquivo.is_file());
    assert!(!d.emitida_pelo_programa);
    let j = d.para_json();
    assert_eq!(j["nota"]["situacao"], "cancelada");
    assert_eq!(j["eventos"][0]["codigo"], "101101");
    assert_eq!(j["eventos"][0]["descricao"], "Cancelamento de NFS-e");
    assert_eq!(j["situacao_em_palavras"], "cancelada");
    assert!(j["arquivo"].as_str().unwrap().ends_with("-nfse.xml"));

    assert!(matches!(
        mostrar(&notas, &chave(TERCEIRO, 99)),
        Err(Erro::NaoEncontrada(_))
    ));
    assert!(matches!(mostrar(&notas, "123"), Err(Erro::Entrada(_))));
}

#[tokio::test]
async fn mostrar_diz_se_a_nota_e_da_pasta_de_emitidas() {
    let (_p, notas) = pasta_com(
        "recebidas-mostrar-emitida",
        &[registro(5, Situacao::Autorizada, "Cliente")],
    );
    let ch = chave_emitida(5);
    let (c, _) = cliente(vec![
        lote(vec![item_nfse(
            1,
            &ch,
            &nfse_xml(&ch, TITULAR, TERCEIRO, "1", 5),
        )]),
        nenhum(),
    ]);
    rodar(&c, &notas, None).await.unwrap();
    assert!(mostrar(&notas, &ch).unwrap().emitida_pelo_programa);
}

#[tokio::test]
async fn o_cursor_mostra_de_quem_e_ate_quando_espera() {
    let (_p, notas, _) = pasta_de_tres().await;
    let v = cursor(&notas).unwrap();
    assert_eq!(v["cursores"].as_array().unwrap().len(), 1);
    let c = &v["cursores"][0];
    assert_eq!(c["ambiente"], "restrita");
    assert_eq!(c["documento"], TITULAR);
    assert_eq!(c["ult_nsu"], "4");
    assert_eq!(c["espera_ate"], "2026-11-29T10:00:00-03:00");
    assert_eq!(v["eventos_sem_nota"], 0);
}

#[tokio::test]
async fn danfse_da_recebida_sai_do_xml_guardado() {
    let p = PastaTemporaria::nova("recebidas-danfse-ops");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let casos: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../rustnf/tests/casos/danfse.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let amostra = casos["casos"][0]["xml"].as_str().unwrap();
    // a chave da amostra do DANFSe nao fecha o digito verificador: troca pela de uma nota ficticia valida
    let chave_da_amostra = ler_nfse(amostra).unwrap().chave;
    let xml = &amostra.replace(&chave_da_amostra, &chave(TITULAR, 25));
    let nota = ler_nfse(xml).unwrap();
    let pasta = PastaRecebidas::abrir(&notas).unwrap();
    let doc = doc_nfse(1, &nota.chave, xml, PapelTitular::Tomador);
    pasta
        .gravar_lote("restrita", TITULAR, &[doc], &Default::default())
        .unwrap();
    let pdf = danfse(&notas, &nota.chave, true).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let caminho = guardar_danfse(&notas, &nota.chave, &pdf).unwrap();
    assert!(caminho.is_file());
    assert!(matches!(
        danfse(&notas, &chave(TERCEIRO, 99), true),
        Err(Erro::NaoEncontrada(_))
    ));
}

#[tokio::test]
async fn comecar_numa_data_poe_o_cursor_antes_do_primeiro_nsu_e_nunca_volta() {
    let p = PastaTemporaria::nova("recebidas-desde");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let dia = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let hoje = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let (ch, xml) = xml_tomador(5);
    let (c, gravador) = cliente(vec![
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS", "PrimeiroNSU": 500}),
        ),
        lote(vec![item_nfse(500, &ch, &xml)]),
        nenhum(),
    ]);
    let frase = comecar_em(&c, &notas, dia, hoje).await.unwrap();
    assert!(frase.contains("500"), "{frase}");
    assert_eq!(ult_nsu(&notas), 499);
    let s = rodar(&c, &notas, None).await.unwrap();
    assert_eq!(s.ult_nsu, 500);
    let urls = gravador.urls();
    assert!(urls[0].ends_with("/DFe/PrimeiroNSU/2026-12-01"), "{urls:?}");
    assert!(
        urls[1].contains("/DFe/499?"),
        "a distribuicao pede a partir de 499 (exclusive): {urls:?}"
    );
    // o cursor andou: a data nao vale mais, e nada sai para a rede
    let antes = gravador.urls().len();
    let e = comecar_em(&c, &notas, dia, hoje).await.unwrap_err();
    assert!(
        matches!(e, Erro::Uso(ref m) if m.contains("nunca volta")),
        "{e:?}"
    );
    assert_eq!(gravador.urls().len(), antes);
    assert_eq!(ult_nsu(&notas), 500);
}

#[tokio::test]
async fn comecar_numa_data_sem_documento_futura_ou_recusada_nao_mexe_no_cursor() {
    let p = PastaTemporaria::nova("recebidas-desde-nada");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let dia = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let hoje = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let (c, gravador) = cliente(vec![
        Resp::json(
            404,
            json!({"StatusProcessamento": "NENHUM_DOCUMENTO_LOCALIZADO"}),
        ),
        recusa(400, "E2210", "Certificado de transmissao invalido."),
    ]);
    assert!(matches!(
        comecar_em(&c, &notas, dia, hoje).await,
        Err(Erro::NaoEncontrada(_))
    ));
    assert!(matches!(
        comecar_em(&c, &notas, dia, hoje).await,
        Err(Erro::Rede(_))
    ));
    let futura = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    assert!(matches!(
        comecar_em(&c, &notas, futura, hoje).await,
        Err(Erro::Uso(_))
    ));
    assert_eq!(gravador.urls().len(), 2, "a data futura nao chama a rede");
    assert_eq!(ult_nsu(&notas), 0);
    assert!(!arquivo_do_cursor(&notas).exists());
}

/// A espera gravada com o relogio adiantado nao prende a busca, e nao se mostra a quem le o cursor.
#[test]
fn a_espera_que_a_busca_ignora_nao_sai_no_cursor() {
    let p = PastaTemporaria::nova("recebidas-espera-torta");
    let notas = Notas::abrir(p.caminho()).unwrap();
    PastaRecebidas::abrir(&notas).unwrap();
    for (horas, sai) in [(24 * 31, false), (1, true), (-5, true)] {
        let cursor = CursorAdn {
            ult_nsu: 9,
            espera_ate: Some(Utc::now() + chrono::Duration::hours(horas)),
            ..CursorAdn::novo()
        };
        std::fs::write(arquivo_do_cursor(&notas), cursor.para_json()).unwrap();
        let v = super::cursor(&notas).unwrap();
        assert_eq!(
            v["cursores"][0]["espera_ate"].is_string(),
            sai,
            "{horas} h: {v}"
        );
    }
}
