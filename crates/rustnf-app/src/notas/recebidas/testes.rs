// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A pasta das NFS-e recebidas: onde cada arquivo cai, o indice, o cursor so' depois dos documentos, o evento antes da
//! nota e o cancelamento que chega as notas emitidas pelo proprio programa.

use rustnf::nfse::adn::{ConteudoAdn, CursorAdn, PapelTitular};

use super::*;
use crate::notas::{Notas, Situacao};
use crate::testes_adn::{chave, doc_evento, doc_nfse, nfse_xml, TERCEIRO, TITULAR};
use crate::testes_comuns::PastaTemporaria;
use crate::testes_sefin::{chave as chave_emitida, pasta_com, registro, situacao_de};

const AMB: &str = "restrita";

fn cursor_em(nsu: u64) -> CursorAdn {
    CursorAdn {
        ult_nsu: nsu,
        ..CursorAdn::novo()
    }
}

/// Uma NFS-e em que o titular e' o tomador (o prestador e' o CPF de fora).
fn nota_tomador(nsu: u64, n: u64) -> DocAdn {
    let ch = chave(TERCEIRO, n);
    doc_nfse(
        nsu,
        &ch,
        &nfse_xml(&ch, TERCEIRO, TITULAR, "1", n),
        PapelTitular::Tomador,
    )
}

/// Uma NFS-e em que o titular e' o prestador, de DPS serie 1.
fn nota_emitente(nsu: u64, n: u64) -> DocAdn {
    let ch = chave(TITULAR, n);
    doc_nfse(
        nsu,
        &ch,
        &nfse_xml(&ch, TITULAR, TERCEIRO, "1", n),
        PapelTitular::Emitente,
    )
}

fn abrir(rotulo: &str) -> (PastaTemporaria, Notas, PastaRecebidas) {
    let p = PastaTemporaria::nova(rotulo);
    let notas = Notas::abrir(p.caminho()).unwrap();
    let pasta = PastaRecebidas::abrir(&notas).unwrap();
    (p, notas, pasta)
}

#[test]
fn grava_a_nota_e_o_evento_no_mes_da_chave_e_o_cursor_por_ultimo() {
    let (_p, _notas, pasta) = abrir("recebidas-grava");
    let (tomador, emitente) = (nota_tomador(1, 5), nota_emitente(2, 6));
    let cancelamento = doc_evento(3, &tomador.chave, "101101", 1);
    pasta
        .gravar_lote(
            AMB,
            TITULAR,
            &[tomador.clone(), emitente.clone(), cancelamento],
            &cursor_em(3),
        )
        .unwrap();

    let mes = pasta.pasta().join("2026").join("10");
    assert!(mes.join(format!("{}-nfse.xml", tomador.chave)).is_file());
    assert!(mes.join(format!("{}-nfse.xml", emitente.chave)).is_file());
    assert!(mes
        .join(format!("{}-101101-1-evento.xml", tomador.chave))
        .is_file());
    assert_eq!(
        pasta.ler_xml(&tomador.chave).unwrap(),
        tomador.xml,
        "o XML guardado e' o que veio"
    );

    let t = pasta.registro(&tomador.chave).unwrap();
    assert_eq!(t.papel, Papel::Tomador);
    assert_eq!(t.situacao, SituacaoRecebida::Cancelada);
    assert_eq!(t.emitente, TERCEIRO);
    assert_eq!(t.tomador, TITULAR);
    assert_eq!(t.valor, "150.00");
    assert_eq!(t.competencia, "2026-10-01");
    assert_eq!(t.municipio, "Sao Paulo");
    assert_eq!(t.nsu, 1);
    assert_eq!(
        t.eventos,
        vec![EventoVisto {
            codigo: "101101".into(),
            sequencia: 1,
            nsu: 3
        }]
    );
    let e = pasta.registro(&emitente.chave).unwrap();
    assert_eq!(e.papel, Papel::Emitente);
    assert_eq!(e.situacao, SituacaoRecebida::Autorizada);
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap(), cursor_em(3));
    assert_eq!(pasta.listar().unwrap().len(), 2);
}

#[test]
fn o_mesmo_lote_duas_vezes_nao_duplica_nada() {
    let (_p, _notas, pasta) = abrir("recebidas-repete");
    let lote = [
        nota_tomador(1, 5),
        doc_evento(2, &nota_tomador(1, 5).chave, "101101", 1),
    ];
    for _ in 0..2 {
        pasta
            .gravar_lote(AMB, TITULAR, &lote, &cursor_em(2))
            .unwrap();
    }
    let lista = pasta.listar().unwrap();
    assert_eq!(lista.len(), 1, "uma linha por nota");
    assert_eq!(lista[0].eventos.len(), 1, "um evento por tipo e sequencia");
    let arquivos = std::fs::read_dir(pasta.pasta().join("2026").join("10"))
        .unwrap()
        .count();
    assert_eq!(arquivos, 2, "a nota e o evento, uma vez cada");
    assert_eq!(pasta.eventos_soltos().unwrap(), 0);
}

#[test]
fn a_queda_na_gravacao_deixa_o_cursor_no_lote_anterior() {
    let (_p, _notas, pasta) = abrir("recebidas-queda");
    pasta
        .gravar_lote(AMB, TITULAR, &[nota_tomador(1, 5)], &cursor_em(1))
        .unwrap();
    // o arquivo da nota 6 nao pode ser gravado: no lugar dele ha uma pasta (disco que falha)
    let segunda = nota_tomador(2, 6);
    let impedimento = pasta
        .pasta()
        .join("2026")
        .join("10")
        .join(format!("{}-nfse.xml", segunda.chave));
    std::fs::create_dir_all(&impedimento).unwrap();
    let e = pasta
        .gravar_lote(AMB, TITULAR, &[segunda], &cursor_em(2))
        .unwrap_err();
    assert_eq!(e, ErroNotas::Gravacao);
    assert_eq!(
        pasta.cursor(AMB, TITULAR).unwrap(),
        cursor_em(1),
        "o cursor nao passou do lote que gravou"
    );
    assert_eq!(
        pasta.listar().unwrap().len(),
        1,
        "o indice nao ganhou a nota"
    );
}

#[test]
fn evento_que_chega_antes_da_nota_e_aplicado_quando_ela_chega() {
    let (_p, _notas, pasta) = abrir("recebidas-solto");
    let nota = nota_tomador(2, 5);
    pasta
        .gravar_lote(
            AMB,
            TITULAR,
            &[doc_evento(1, &nota.chave, "101101", 1)],
            &cursor_em(1),
        )
        .unwrap();
    assert_eq!(pasta.eventos_soltos().unwrap(), 1);
    assert!(
        pasta.listar().unwrap().is_empty(),
        "sem a nota nao ha linha"
    );
    assert!(pasta
        .pasta()
        .join("2026")
        .join("10")
        .join(format!("{}-101101-1-evento.xml", nota.chave))
        .is_file());

    pasta
        .gravar_lote(AMB, TITULAR, std::slice::from_ref(&nota), &cursor_em(2))
        .unwrap();
    let r = pasta.registro(&nota.chave).unwrap();
    assert_eq!(r.situacao, SituacaoRecebida::Cancelada);
    assert_eq!(r.eventos.len(), 1);
    assert_eq!(r.eventos[0].nsu, 1);
    assert_eq!(pasta.eventos_soltos().unwrap(), 0);
}

#[test]
fn cancelada_ou_substituida_nunca_volta_nem_troca() {
    let (_p, _notas, pasta) = abrir("recebidas-final");
    let nota = nota_tomador(1, 5);
    let lote = |docs: &[DocAdn], n| {
        pasta
            .gravar_lote(AMB, TITULAR, docs, &cursor_em(n))
            .unwrap();
    };
    lote(&[nota.clone(), doc_evento(2, &nota.chave, "105102", 1)], 2);
    assert_eq!(
        pasta.registro(&nota.chave).unwrap().situacao,
        SituacaoRecebida::Substituida
    );
    // um cancelamento depois nao troca a substituicao, e a nota reentregue nao a devolve a autorizada
    lote(&[doc_evento(3, &nota.chave, "101101", 1)], 3);
    lote(&[nota], 3);
    let r = pasta.registro(&chave(TERCEIRO, 5)).unwrap();
    assert_eq!(r.situacao, SituacaoRecebida::Substituida);
    assert_eq!(r.eventos.len(), 2);
}

#[test]
fn o_cancelamento_de_nota_da_pasta_de_emitidas_chega_a_emitida() {
    let (_p, notas) = pasta_com(
        "recebidas-emitidas",
        &[
            registro(1, Situacao::Autorizada, "A cancelar"),
            registro(2, Situacao::Autorizada, "A substituir"),
            registro(3, Situacao::Cancelada, "Ja cancelada"),
            registro(4, Situacao::AnaliseFiscal, "Em analise"),
            registro(5, Situacao::Autorizada, "Sem evento"),
        ],
    );
    let pasta = PastaRecebidas::abrir(&notas).unwrap();
    let eventos = [
        doc_evento(1, &chave_emitida(1), "101101", 1),
        doc_evento(2, &chave_emitida(2), "105102", 1),
        // a emitida que ja esta cancelada nao volta atras, nem troca de situacao
        doc_evento(3, &chave_emitida(3), "105102", 1),
        doc_evento(4, &chave_emitida(4), "105104", 1),
        // uma nota de fora da pasta de emitidas: nao ha o que acompanhar, e isso nao e' erro
        doc_evento(5, &chave(TERCEIRO, 9), "101101", 1),
    ];
    pasta
        .gravar_lote(AMB, TITULAR, &eventos, &cursor_em(5))
        .unwrap();
    assert_eq!(situacao_de(&notas, 1), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 2), Situacao::Substituida);
    assert_eq!(situacao_de(&notas, 3), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 4), Situacao::Cancelada);
    assert_eq!(situacao_de(&notas, 5), Situacao::Autorizada);
}

#[test]
fn evento_que_nao_cancela_nao_mexe_na_emitida() {
    let (_p, notas) = pasta_com(
        "recebidas-emitidas-outro",
        &[registro(1, Situacao::Autorizada, "Cliente")],
    );
    let pasta = PastaRecebidas::abrir(&notas).unwrap();
    // 203202: confirmacao do tomador
    let confirmacao = doc_evento(1, &chave_emitida(1), "203202", 1);
    pasta
        .gravar_lote(AMB, TITULAR, &[confirmacao], &cursor_em(1))
        .unwrap();
    assert_eq!(situacao_de(&notas, 1), Situacao::Autorizada);
}

#[test]
fn cursor_torto_e_erro_e_o_arquivo_fica() {
    let (_p, _notas, pasta) = abrir("recebidas-torto");
    pasta
        .gravar_lote(AMB, TITULAR, &[nota_tomador(1, 5)], &cursor_em(1))
        .unwrap();
    let arquivo = pasta.pasta().join(format!("cursor-{AMB}-{TITULAR}.json"));
    std::fs::write(&arquivo, "{\"ult_nsu\":\"abc\"}").unwrap();
    assert_eq!(
        pasta.cursor(AMB, TITULAR).unwrap_err(),
        ErroNotas::CursorDaNfseIlegivel
    );
    assert_eq!(
        std::fs::read_to_string(&arquivo).unwrap(),
        "{\"ult_nsu\":\"abc\"}",
        "nada foi apagado nem regravado"
    );
    assert_eq!(pasta.listar().unwrap().len(), 1, "os documentos ficam");
}

#[test]
fn sem_arquivo_o_cursor_e_o_de_quem_nunca_consultou() {
    let (_p, _notas, pasta) = abrir("recebidas-novo");
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap(), CursorAdn::novo());
    assert!(pasta.cursores().unwrap().is_empty());
}

#[test]
fn os_cursores_da_pasta_dizem_de_quem_sao() {
    let (_p, _notas, pasta) = abrir("recebidas-cursores");
    pasta.gravar_lote(AMB, TITULAR, &[], &cursor_em(7)).unwrap();
    pasta
        .gravar_lote("producao", TERCEIRO, &[], &cursor_em(9))
        .unwrap();
    let c = pasta.cursores().unwrap();
    assert_eq!(c.len(), 2);
    assert_eq!(
        (
            c[0].ambiente.as_str(),
            c[0].documento.as_str(),
            c[0].cursor.ult_nsu
        ),
        ("producao", TERCEIRO, 9)
    );
    assert_eq!(c[1].cursor.ult_nsu, 7);
}

#[test]
fn o_que_nao_tem_chave_valida_ou_nao_abriu_vai_para_outros() {
    let (_p, _notas, pasta) = abrir("recebidas-outros");
    let mut sem_chave = nota_tomador(1, 5);
    sem_chave.chave = "123".into();
    if let ConteudoAdn::Nfse { nota, .. } = &mut sem_chave.conteudo {
        nota.chave = "456".into();
    }
    let mut cru = nota_tomador(2, 6);
    cru.xml = String::new();
    cru.conteudo = ConteudoAdn::Cru {
        motivo: "gzip ilegivel".into(),
    };
    cru.arquivo_original = Some("QUJD".into());
    let mut dps = nota_tomador(3, 7);
    dps.conteudo = ConteudoAdn::Outro;
    pasta
        .gravar_lote(AMB, TITULAR, &[sem_chave, cru, dps], &cursor_em(3))
        .unwrap();
    let outros = pasta.pasta().join("outros");
    assert!(outros.join("1-nfse.xml").is_file());
    assert_eq!(
        std::fs::read_to_string(outros.join("2-cru.b64")).unwrap(),
        "QUJD"
    );
    assert!(outros.join("3-outro.xml").is_file());
    assert!(
        pasta.listar().unwrap().is_empty(),
        "nenhuma delas entra no indice"
    );
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap().ult_nsu, 3);
}

#[test]
fn o_documento_e_o_ambiente_viram_nome_de_arquivo_so_se_forem_validos() {
    let (_p, _notas, pasta) = abrir("recebidas-nome");
    for (amb, doc) in [
        ("homologacao", TITULAR),
        (AMB, "../x"),
        (AMB, ""),
        (AMB, "11222333000181111"),
    ] {
        assert_eq!(
            pasta.gravar_lote(amb, doc, &[], &cursor_em(1)).unwrap_err(),
            ErroNotas::Gravacao,
            "{amb} {doc}"
        );
    }
}

#[test]
fn a_pasta_do_mes_sai_do_aamm_da_chave() {
    let (_p, _notas, pasta) = abrir("recebidas-mes");
    assert!(pasta.do_mes("12345").is_err());
    let ch = chave(TERCEIRO, 5);
    assert!(pasta.do_mes(&ch).unwrap().ends_with("10"));
}

#[test]
fn o_csv_tem_titulos_virgula_decimal_e_protege_formula() {
    let (_p, _notas, pasta) = abrir("recebidas-csv");
    pasta
        .gravar_lote(AMB, TITULAR, &[nota_tomador(1, 5)], &cursor_em(1))
        .unwrap();
    let mut lista = pasta.listar().unwrap();
    lista[0].tomador_nome = "=1+1".into();
    let texto = csv(&lista);
    let linhas: Vec<&str> = texto.split("\r\n").collect();
    assert!(linhas[0].starts_with("competencia;emissao;papel;situacao"));
    assert!(linhas[1].contains(";150,00;"), "{}", linhas[1]);
    assert!(linhas[1].contains(";'=1+1;"), "{}", linhas[1]);
    assert!(linhas[1].starts_with("2026-10-01;2026-10-02;tomador;autorizada;"));
}

#[test]
fn guarda_o_danfse_ao_lado_do_xml() {
    let (_p, _notas, pasta) = abrir("recebidas-danfse");
    let nota = nota_tomador(1, 5);
    pasta
        .gravar_lote(AMB, TITULAR, std::slice::from_ref(&nota), &cursor_em(1))
        .unwrap();
    let destino = pasta.guardar_danfse(&nota.chave, b"%PDF-1.4").unwrap();
    assert_eq!(
        destino,
        pasta
            .caminho_do_xml(&nota.chave)
            .unwrap()
            .with_extension("pdf")
    );
    assert_eq!(std::fs::read(destino).unwrap(), b"%PDF-1.4");
    assert_eq!(
        pasta.guardar_danfse(&chave(TERCEIRO, 8), b"x").unwrap_err(),
        ErroNotas::NaoEncontrada
    );
}

#[test]
fn o_mes_da_linha_vem_da_competencia_e_cai_na_chave() {
    let (_p, _notas, pasta) = abrir("recebidas-mes-da-linha");
    pasta
        .gravar_lote(AMB, TITULAR, &[nota_tomador(1, 5)], &cursor_em(1))
        .unwrap();
    let mut r = pasta.listar().unwrap().remove(0);
    assert_eq!(r.mes(), "2026-10");
    r.competencia.clear();
    assert_eq!(r.mes(), "2026-10", "do processamento");
    r.emissao.clear();
    assert_eq!(r.mes(), "2026-10", "da chave");
    // chave estragada (acento no lugar do ano e mes): sem mes, sem parar o programa
    r.chave = format!("{}aç1{}", &r.chave[..36], &r.chave[40..]);
    assert_eq!(r.mes(), "");
}

/// O cursor das NFS-e recebidas nunca volta: a busca que termina por ultimo vindo de tras nao regrava o de antes.
#[test]
fn o_cursor_gravado_nunca_volta() {
    let (_p, _notas, pasta) = abrir("recebidas-adn-cursor-volta");
    pasta
        .gravar_lote(AMB, TITULAR, &[], &cursor_em(200))
        .unwrap();
    pasta
        .gravar_lote(AMB, TITULAR, &[], &cursor_em(100))
        .unwrap();
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap().ult_nsu, 200);
    pasta
        .gravar_lote(AMB, TITULAR, &[], &cursor_em(201))
        .unwrap();
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap().ult_nsu, 201);
}

/// Uma busca do ADN por vez para o mesmo titular e ambiente.
#[test]
fn uma_busca_por_vez_do_mesmo_titular() {
    let (_p, _notas, pasta) = abrir("recebidas-adn-busca-exclusiva");
    let primeira = pasta.busca_exclusiva(AMB, TITULAR).unwrap();
    assert_eq!(
        pasta.busca_exclusiva(AMB, TITULAR).unwrap_err(),
        ErroNotas::BuscaEmAndamento
    );
    assert!(pasta.busca_exclusiva(AMB, TERCEIRO).is_ok());
    drop(primeira);
    assert!(pasta.busca_exclusiva(AMB, TITULAR).is_ok());
}

/// A lista gravada por uma versao mais nova nao se regrava aqui, e o cursor nao anda: o campo que esta nao conhece sumiria calado.
#[test]
fn a_lista_de_versao_mais_nova_nao_se_regrava() {
    let (_p, _notas, pasta) = abrir("recebidas-mais-nova");
    let indice = pasta.pasta().join("indice.json");
    let texto = r#"{"versao": 99, "recebidas": [], "soltos": [], "novidade": 1}"#;
    std::fs::write(&indice, texto).unwrap();
    let feito = pasta.gravar_lote(AMB, TITULAR, &[nota_tomador(1, 5)], &cursor_em(1));
    assert_eq!(feito.unwrap_err(), ErroNotas::MaisNovo);
    assert_eq!(std::fs::read_to_string(&indice).unwrap(), texto);
    assert_eq!(pasta.cursor(AMB, TITULAR).unwrap().ult_nsu, 0);
}
