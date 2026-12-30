// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A atualizacao em lote com o cliente real da biblioteca sobre um transporte de teste: nada sai para a rede.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::testes_sefin::{chave, emissor, pasta_com, registro, situacao_de, Gravador};

async fn rodar(gravador: &Gravador, notas: &Notas, filtro: &Filtro) -> Relatorio {
    atualizar_situacoes(&emissor(gravador), notas, filtro, Duration::ZERO)
        .await
        .unwrap()
}

#[tokio::test]
async fn cada_linha_da_regra_da_situacao() {
    let (_p, notas) = pasta_com(
        "atualizacao-regra",
        &[
            registro(1, Situacao::Autorizada, "Cancelada"),
            registro(2, Situacao::Autorizada, "Deferida"),
            registro(3, Situacao::Autorizada, "Substituida"),
            registro(4, Situacao::Autorizada, "Em analise"),
            registro(5, Situacao::Autorizada, "Indeferida"),
            registro(6, Situacao::Autorizada, "Sem evento"),
            registro(7, Situacao::Autorizada, "Por oficio"),
        ],
    );
    let gravador = Gravador::novo()
        .com_evento(7, "305101", 1)
        .com_evento(1, "101101", 1)
        .com_evento(2, "101103", 1)
        .com_evento(2, "105104", 1)
        .com_evento(3, "105102", 1)
        .com_evento(4, "101103", 1)
        .com_evento(5, "101103", 1)
        .com_evento(5, "105105", 1)
        .com_nota(5)
        .com_nota(6);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.conferidas, 7);
    assert!(r.falhas.is_empty(), "{:?}", r.falhas);
    let mudancas: Vec<(u64, Situacao)> = [1, 2, 3, 4, 7]
        .iter()
        .map(|n| (*n, situacao_de(&notas, *n)))
        .collect();
    assert_eq!(
        mudancas,
        vec![
            (1, Situacao::Cancelada),
            (2, Situacao::Cancelada),
            (3, Situacao::Substituida),
            (4, Situacao::AnaliseFiscal),
            (7, Situacao::Cancelada),
        ]
    );
    assert_eq!(situacao_de(&notas, 5), Situacao::Autorizada);
    assert_eq!(situacao_de(&notas, 6), Situacao::Autorizada);
    assert_eq!(r.mudaram.len(), 5);
    assert_eq!(r.iguais, 2);
    let uma = r.mudaram.iter().find(|m| m.chave == chave(4)).unwrap();
    assert_eq!(
        (uma.de, uma.para),
        (Situacao::Autorizada, Situacao::AnaliseFiscal)
    );
}

/// Achando o cancelamento, o XML do evento fica guardado ao lado da nota, tambem na nota que a pasta ja dava como
/// cancelada (a que foi cancelada antes de a pasta guardar eventos): e' a prova que vai no pacote do mes.
#[tokio::test]
async fn o_evento_do_cancelamento_fica_guardado_mesmo_na_que_ja_era_cancelada() {
    let (_p, notas) = pasta_com(
        "atualizacao-evento",
        &[
            registro(1, Situacao::Autorizada, "Cancelada agora"),
            registro(2, Situacao::Cancelada, "Cancelada antes"),
            registro(3, Situacao::Autorizada, "Sem evento"),
        ],
    );
    let gravador = Gravador::novo()
        .com_evento(1, "101101", 1)
        .com_evento(2, "101101", 1)
        .com_nota(3);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert!(r.falhas.is_empty(), "{:?}", r.falhas);
    let lista = notas.listar().unwrap();
    let de = |n| lista.iter().find(|r| r.chave == chave(n)).unwrap();
    for n in [1, 2] {
        assert!(notas.tem_evento_de_cancelamento(de(n)).unwrap(), "nota {n}");
        assert_eq!(notas.eventos_guardados(de(n)).unwrap()[0].tipo, "101101");
    }
    assert!(notas.eventos_guardados(de(3)).unwrap().is_empty());
}

/// O XML do cancelamento que nao grava nao some calado: com a situacao ja' igual, a nota vai para as falhas do relatorio
/// (e a proxima atualizacao tenta de novo).
#[tokio::test]
async fn o_evento_do_cancelamento_que_nao_grava_vai_para_as_falhas() {
    let (_p, notas) = pasta_com(
        "atualizacao-evento-falha",
        &[registro(2, Situacao::Cancelada, "Cancelada antes")],
    );
    // no lugar do arquivo do evento, uma pasta: a gravacao atomica nao consegue trocar
    let nota = notas.caminho_do_xml_guardado(&chave(2)).unwrap();
    std::fs::create_dir(nota.with_file_name(format!("{}-101101-1.xml", chave(2)))).unwrap();
    let gravador = Gravador::novo().com_evento(2, "101101", 1);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.iguais, 0);
    assert_eq!(r.falhas.len(), 1, "{:?}", r.falhas);
    assert!(
        r.falhas[0].motivo.contains("XML do evento"),
        "{}",
        r.falhas[0].motivo
    );
}

/// Revisao cega 16/12: a nota que MUDA para cancelada e cujo XML do evento nao grava saia como mudanca sem aviso (so' a
/// proxima atualizacao dizia que faltava o XML).
#[tokio::test]
async fn a_mudanca_para_cancelada_sem_o_xml_do_evento_vem_com_aviso() {
    let (_p, notas) = pasta_com(
        "atualizacao-muda-sem-evento",
        &[registro(1, Situacao::Autorizada, "Cancelada agora")],
    );
    let nota = notas.caminho_do_xml_guardado(&chave(1)).unwrap();
    std::fs::create_dir(nota.with_file_name(format!("{}-101101-1.xml", chave(1)))).unwrap();
    let gravador = Gravador::novo().com_evento(1, "101101", 1);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.mudaram.len(), 1, "{:?}", r.falhas);
    assert_eq!(r.mudaram[0].para, Situacao::Cancelada);
    assert!(
        r.mudaram[0]
            .aviso
            .as_deref()
            .is_some_and(|a| a.contains("XML do evento")),
        "{:?}",
        r.mudaram[0]
    );
}

#[tokio::test]
async fn para_de_consultar_no_primeiro_evento_que_decide() {
    let (_p, notas) = pasta_com(
        "atualizacao-para",
        &[registro(1, Situacao::Autorizada, "Cancelada")],
    );
    let gravador = Gravador::novo()
        .com_evento(1, "101101", 1)
        .com_evento(1, "105102", 1);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.mudaram.len(), 1);
    assert_eq!(gravador.urls().len(), 1, "{:?}", gravador.urls());
    assert!(gravador.urls()[0].ends_with("/eventos/101101/1"));
}

#[tokio::test]
async fn novo_pedido_de_analise_depois_de_um_indeferido_volta_a_analise() {
    let (_p, notas) = pasta_com(
        "atualizacao-pedidos",
        &[registro(1, Situacao::Autorizada, "Dois pedidos")],
    );
    let gravador = Gravador::novo()
        .com_evento(1, "101103", 1)
        .com_evento(1, "105105", 1)
        .com_evento(1, "101103", 2);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.mudaram.len(), 1, "{r:?}");
    assert_eq!(situacao_de(&notas, 1), Situacao::AnaliseFiscal);
}

#[tokio::test]
async fn divergencia_nunca_devolve_a_autorizada() {
    let (_p, notas) = pasta_com(
        "atualizacao-divergencia",
        &[
            registro(1, Situacao::Cancelada, "A"),
            registro(2, Situacao::Substituida, "B"),
            registro(3, Situacao::AnaliseFiscal, "C"),
            registro(4, Situacao::Cancelada, "D"),
        ],
    );
    // a Sefin tem as notas e nenhum evento; da 4 so' um pedido de analise
    let gravador = Gravador::novo()
        .com_nota(1)
        .com_nota(2)
        .com_nota(3)
        .com_nota(4)
        .com_evento(4, "101103", 1);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert!(r.mudaram.is_empty(), "{r:?}");
    assert_eq!(r.falhas.len(), 4, "{r:?}");
    assert!(r.falhas.iter().all(|f| f.motivo.contains("divergencia")));
    assert_eq!(situacao_de(&notas, 1), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 2), Situacao::Substituida);
    assert_eq!(situacao_de(&notas, 3), Situacao::AnaliseFiscal);
    assert_eq!(situacao_de(&notas, 4), Situacao::Cancelada);
}

#[tokio::test]
async fn cancelada_na_sefin_troca_substituida_da_pasta_e_analise_indeferida_volta_a_autorizada() {
    let (_p, notas) = pasta_com(
        "atualizacao-trocas",
        &[
            registro(1, Situacao::Substituida, "A"),
            registro(2, Situacao::AnaliseFiscal, "B"),
        ],
    );
    let gravador = Gravador::novo()
        .com_evento(1, "101101", 1)
        .com_evento(2, "101103", 1)
        .com_evento(2, "105105", 1);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert!(r.falhas.is_empty(), "{r:?}");
    assert_eq!(situacao_de(&notas, 1), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 2), Situacao::Autorizada);
}

#[tokio::test]
async fn nota_nao_encontrada_vai_para_as_falhas_sem_mudar_o_indice() {
    let (_p, notas) = pasta_com(
        "atualizacao-sem-nota",
        &[registro(1, Situacao::Autorizada, "Fantasma")],
    );
    // a Sefin nao tem a nota nem evento algum
    let r = rodar(&Gravador::novo(), &notas, &Filtro::default()).await;
    assert_eq!(r.conferidas, 1);
    assert_eq!(r.falhas.len(), 1);
    assert_eq!(r.falhas[0].chave, chave(1));
    assert!(r.falhas[0].motivo.contains("nao encontrou"));
    assert_eq!(r.iguais, 0);
    assert_eq!(situacao_de(&notas, 1), Situacao::Autorizada);
}

#[tokio::test]
async fn a_falha_de_uma_nota_nao_para_as_outras() {
    let (_p, notas) = pasta_com(
        "atualizacao-falha",
        &[
            registro(1, Situacao::Autorizada, "Muda"),
            registro(2, Situacao::Autorizada, "Cancelada"),
            registro(3, Situacao::Autorizada, "Evento de outra nota"),
            registro(4, Situacao::Autorizada, "Normal"),
        ],
    );
    let gravador = Gravador::novo()
        .muda(1)
        .com_evento(2, "101101", 1)
        .com_evento_trocado(3, "101101", 1)
        .com_nota(4);
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r.conferidas, 4);
    assert_eq!(r.falhas.len(), 2, "{r:?}");
    let chaves: Vec<&str> = r.falhas.iter().map(|f| f.chave.as_str()).collect();
    assert!(chaves.contains(&chave(1).as_str()) && chaves.contains(&chave(3).as_str()));
    assert_eq!(r.mudaram.len(), 1);
    assert_eq!(r.iguais, 1);
    assert_eq!(situacao_de(&notas, 1), Situacao::Autorizada);
    assert_eq!(situacao_de(&notas, 2), Situacao::Cancelada);
    // o evento que veio de outra nota nao cancela a nota pedida
    assert_eq!(situacao_de(&notas, 3), Situacao::Autorizada);
}

#[tokio::test]
async fn respeita_o_intervalo_e_nunca_consulta_em_paralelo() {
    let (_p, notas) = pasta_com(
        "atualizacao-ritmo",
        &[
            registro(1, Situacao::Autorizada, "A"),
            registro(2, Situacao::Autorizada, "B"),
        ],
    );
    let gravador = Gravador::novo()
        .com_nota(1)
        .com_nota(2)
        .com_atraso(Duration::from_millis(15));
    let intervalo = Duration::from_millis(60);
    let r = atualizar_situacoes(&emissor(&gravador), &notas, &Filtro::default(), intervalo)
        .await
        .unwrap();
    assert_eq!(r.iguais, 2);
    // 5 consultas de evento + 1 da nota, por nota
    let chamadas = gravador.chamadas.lock().unwrap().clone();
    assert_eq!(chamadas.len(), 12);
    assert_eq!(
        gravador.simultaneas.load(Ordering::SeqCst),
        1,
        "nenhuma consulta em paralelo"
    );
    for par in chamadas.windows(2) {
        let folga = par[1].1.duration_since(par[0].2);
        assert!(
            folga >= intervalo.mul_f32(0.9),
            "so' {folga:?} entre duas consultas"
        );
    }
}

#[tokio::test]
async fn o_filtro_escolhe_as_notas_conferidas() {
    let (_p, notas) = pasta_com(
        "atualizacao-filtro",
        &[
            registro(1, Situacao::Autorizada, "Maria Souza"),
            registro(2, Situacao::Autorizada, "Joao Lima"),
            registro(3, Situacao::Cancelada, "Joao Cancelado"),
        ],
    );
    let gravador = Gravador::novo().com_nota(1).com_nota(2).com_nota(3);
    let filtro = Filtro::novo(None, None, Some(Situacao::Autorizada), "joao").unwrap();
    let r = rodar(&gravador, &notas, &filtro).await;
    assert_eq!(r.conferidas, 1);
    assert!(
        gravador.urls().iter().all(|u| u.contains(&chave(2))),
        "{:?}",
        gravador.urls()
    );
    // a nota fora do filtro nem foi consultada, mesmo divergente
    assert_eq!(situacao_de(&notas, 3), Situacao::Cancelada);
}

#[tokio::test]
async fn pasta_vazia_nao_consulta_nada() {
    let (_p, notas) = pasta_com("atualizacao-vazia", &[]);
    let gravador = Gravador::novo();
    let r = rodar(&gravador, &notas, &Filtro::default()).await;
    assert_eq!(r, Relatorio::default());
    assert!(gravador.urls().is_empty());
}

#[tokio::test]
async fn o_acompanhamento_conta_as_notas_e_para_o_lote_onde_pedir() {
    let (_p, notas) = pasta_com(
        "atualizacao-parar",
        &[
            registro(1, Situacao::Autorizada, "Um"),
            registro(2, Situacao::Autorizada, "Dois"),
            registro(3, Situacao::Autorizada, "Tres"),
        ],
    );
    let gravador = Gravador::novo()
        .com_evento(1, "101101", 1)
        .com_evento(2, "101101", 1)
        .com_evento(3, "101101", 1);
    let lista = notas.listar().unwrap();
    let mut vistos = Vec::new();
    let r = atualizar_lista(
        &emissor(&gravador),
        &notas,
        &lista,
        Duration::ZERO,
        &mut |feitas, total| {
            vistos.push((feitas, total));
            feitas < 2
        },
    )
    .await;
    // a terceira nota nao foi tocada; as duas conferidas ficaram gravadas
    assert_eq!(vistos, vec![(0, 3), (1, 3), (2, 3)]);
    assert_eq!(r.conferidas, 2);
    assert_eq!(r.mudaram.len(), 2);
    let canceladas = (1..=3)
        .filter(|n| situacao_de(&notas, *n) == Situacao::Cancelada)
        .count();
    assert_eq!(canceladas, 2);
    // a lista vem da mais recente para a mais antiga: a que ficou por ultimo nao foi consultada
    assert!(
        gravador.urls().iter().all(|u| !u.contains(&lista[2].chave)),
        "{:?}",
        gravador.urls()
    );
}
