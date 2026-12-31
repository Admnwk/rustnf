// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O mes de uma nota de servico: pela emissao do indice ou pela competencia lida do XML.

use std::time::Instant;

use rustnf::nfse::leitura::ler_nfse;

use super::testes::chave;
use super::*;
use crate::testes_comuns::PastaTemporaria;

/// O XML de uma NFS-e autorizada (so' o que a leitura usa), processada em `processada` e com a competencia dada.
pub(super) fn xml_da_nota(n: u64, processada: &str, competencia: &str, valor: &str) -> String {
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{}\">\
         <nNFSe>{n}</nNFSe><dhProc>{processada}</dhProc><cStat>100</cStat><ambGer>2</ambGer>\
         <valores><vLiq>{valor}</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"DPS1\"><tpAmb>2</tpAmb>\
         <serie>1</serie><nDPS>{n}</nDPS><dCompet>{competencia}</dCompet>\
         <toma><CNPJ>11222333000181</CNPJ><xNome>Cliente</xNome></toma>\
         <valores><vServPrest><vServ>{valor}</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>",
        chave(n)
    )
}

/// Guarda a nota `n` na pasta, pelo caminho normal.
pub(super) fn guardar(notas: &Notas, n: u64, processada: &str, competencia: &str) -> Registro {
    let xml = xml_da_nota(n, processada, competencia, "100.00");
    let registro = Registro::da_nfse(&ler_nfse(&xml).unwrap());
    assert_eq!(registro.chave, chave(n));
    notas.guardar(&registro, &xml).unwrap();
    registro
}

fn numeros(d: &NotasDoMes) -> Vec<String> {
    let mut v: Vec<String> = d.registros.iter().map(|r| r.numero.clone()).collect();
    v.sort();
    v
}

#[test]
fn nota_de_30_11_emitida_em_02_12_cai_em_novembro_pela_competencia_e_em_dezembro_pela_emissao() {
    let p = PastaTemporaria::nova("mes-competencia");
    let notas = Notas::abrir(p.caminho()).unwrap();
    // servico de 30/11 emitido em 02/12
    guardar(&notas, 1, "2026-12-02T09:00:00-03:00", "2026-11-30");
    // servico e emissao em novembro
    guardar(&notas, 2, "2026-11-10T09:00:00-03:00", "2026-11-10");
    // servico de outubro emitido em novembro
    guardar(&notas, 3, "2026-11-05T09:00:00-03:00", "2026-10-28");

    let nov = notas.do_mes("2026-11", Por::Competencia).unwrap();
    assert_eq!(numeros(&nov), ["1", "2"]);
    assert_eq!(nov.por_emissao, 0);
    let dez = notas.do_mes("2026-12", Por::Competencia).unwrap();
    assert!(dez.registros.is_empty(), "{dez:?}");

    let nov_emissao = notas.do_mes("2026-11", Por::Emissao).unwrap();
    assert_eq!(numeros(&nov_emissao), ["2", "3"]);
    let dez_emissao = notas.do_mes("2026-12", Por::Emissao).unwrap();
    assert_eq!(numeros(&dez_emissao), ["1"]);
    let out = notas.do_mes("2026-10", Por::Competencia).unwrap();
    assert_eq!(numeros(&out), ["3"]);
}

#[test]
fn sem_xml_ou_com_xml_ilegivel_cai_pela_emissao_e_e_contada() {
    let p = PastaTemporaria::nova("mes-sem-xml");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let sem_arquivo = guardar(&notas, 1, "2026-11-10T09:00:00-03:00", "2026-10-31");
    let ilegivel = guardar(&notas, 2, "2026-11-11T09:00:00-03:00", "2026-10-31");
    guardar(&notas, 3, "2026-11-12T09:00:00-03:00", "2026-11-12");
    std::fs::remove_file(
        notas
            .caminho_do_xml(&sem_arquivo.chave, &sem_arquivo.emissao)
            .unwrap(),
    )
    .unwrap();
    std::fs::write(
        notas
            .caminho_do_xml(&ilegivel.chave, &ilegivel.emissao)
            .unwrap(),
        "<NFSe>sem nada</NFSe>",
    )
    .unwrap();

    let nov = notas.do_mes("2026-11", Por::Competencia).unwrap();
    assert_eq!(numeros(&nov), ["1", "2", "3"]);
    assert_eq!(nov.por_emissao, 2);
    // fora do mes de emissao, a nota sem competencia lida nao entra
    let out = notas.do_mes("2026-10", Por::Competencia).unwrap();
    assert!(out.registros.is_empty(), "{out:?}");
    assert_eq!(out.por_emissao, 0);
    // a emissao nao le arquivo nenhum
    let emissao = notas.do_mes("2026-11", Por::Emissao).unwrap();
    assert_eq!((emissao.registros.len(), emissao.por_emissao), (3, 0));
}

#[test]
fn mes_mal_escrito_e_recusado() {
    let p = PastaTemporaria::nova("mes-invalido");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for ruim in ["2026-13", "11/2026", "", "2026-1", "2026-11-01"] {
        for por in [Por::Emissao, Por::Competencia] {
            assert_eq!(
                notas.do_mes(ruim, por).unwrap_err(),
                ErroNotas::DataInvalida,
                "{ruim:?}"
            );
        }
    }
}

#[test]
fn a_frase_diz_qual_data_vale() {
    assert_eq!(
        Por::Competencia.frase(),
        "notas de serviço pela competência; NF-e e NFC-e pela data de emissão"
    );
    assert_eq!(Por::default(), Por::Emissao);
}

/// Mede o que custa ler a competencia de mil notas (ele nao falha por lentidao: mostra o tempo com `--nocapture`).
#[test]
fn competencia_de_mil_notas_mede_o_tempo() {
    let p = PastaTemporaria::nova("mes-mil");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for n in 1..=1000_u64 {
        // um terco emitido em dezembro para servico de novembro
        let (proc, comp) = if n % 3 == 0 {
            ("2026-12-02T09:00:00-03:00", "2026-11-30")
        } else {
            ("2026-11-10T09:00:00-03:00", "2026-11-10")
        };
        let xml = xml_da_nota(n, proc, comp, "100.00");
        let r = Registro::da_nfse(&ler_nfse(&xml).unwrap());
        let caminho = notas.caminho_do_xml(&r.chave, &r.emissao).unwrap();
        std::fs::create_dir_all(caminho.parent().unwrap()).unwrap();
        std::fs::write(caminho, xml).unwrap();
    }
    assert_eq!(notas.reindexar().unwrap().notas, 1000);

    let t0 = Instant::now();
    let nov = notas.do_mes("2026-11", Por::Competencia).unwrap();
    let competencia = t0.elapsed();
    let t1 = Instant::now();
    let nov_emissao = notas.do_mes("2026-11", Por::Emissao).unwrap();
    let emissao = t1.elapsed();
    eprintln!("tempo com 1000 notas: competencia {competencia:?}, emissao {emissao:?}");
    assert_eq!(nov.registros.len(), 1000);
    assert_eq!(nov_emissao.registros.len(), 1000 - 333);
    assert!(competencia.as_secs() < 30, "{competencia:?}");
}

/// Valor absurdo em notas guardadas: o faturamento satura no maior valor, nunca da' a volta para um numero pequeno.
#[test]
fn faturamento_com_valor_absurdo_nao_da_a_volta() {
    let p = PastaTemporaria::nova("mei-absurdo");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for n in 1..=2 {
        let xml = xml_da_nota(
            n,
            "2026-01-05T09:00:00-03:00",
            "2026-01-05",
            "92233720368547758.07",
        );
        let registro = Registro::da_nfse(&ler_nfse(&xml).unwrap());
        notas.guardar(&registro, &xml).unwrap();
    }
    let f = notas.faturamento_do_ano(2026).unwrap();
    assert_eq!((f.total, f.por_mes[0], f.notas), (i64::MAX, i64::MAX, 2));
}

#[test]
fn faturamento_do_ano_soma_pela_competencia_e_tira_cancelada_e_substituida() {
    let p = PastaTemporaria::nova("mei-ano");
    let notas = Notas::abrir(p.caminho()).unwrap();
    // competencia de dezembro de 2025, emitida em janeiro de 2026: e' de 2025
    guardar(&notas, 1, "2026-01-05T09:00:00-03:00", "2025-12-30");
    guardar(&notas, 2, "2026-01-10T09:00:00-03:00", "2026-01-10");
    guardar(&notas, 3, "2026-03-10T09:00:00-03:00", "2026-03-10");
    let cancelada = guardar(&notas, 4, "2026-03-11T09:00:00-03:00", "2026-03-11");
    let substituida = guardar(&notas, 5, "2026-04-01T09:00:00-03:00", "2026-04-01");
    notas.marcar_cancelada(&cancelada.chave).unwrap();
    notas
        .definir_situacao(&substituida.chave, Situacao::Substituida)
        .unwrap();
    let f = notas.faturamento_do_ano(2026).unwrap();
    assert_eq!((f.total, f.notas, f.por_emissao), (20_000, 2, 0));
    assert_eq!(
        (f.por_mes[0], f.por_mes[2], f.por_mes[3]),
        (10_000, 10_000, 0)
    );
    let f = notas.faturamento_do_ano(2025).unwrap();
    assert_eq!((f.total, f.por_mes[11]), (10_000, 10_000));
    assert_eq!(notas.faturamento_do_ano(2024).unwrap().total, 0);
}

/// Valor ilegivel nao entra como zero calado: fica fora da soma e e' contado, para a tela avisar.
#[test]
fn faturamento_do_ano_conta_o_valor_ilegivel() {
    let p = PastaTemporaria::nova("mei-ilegivel");
    let notas = Notas::abrir(p.caminho()).unwrap();
    guardar(&notas, 1, "2026-01-10T09:00:00-03:00", "2026-01-10");
    let xml = xml_da_nota(2, "2026-01-11T09:00:00-03:00", "2026-01-11", "50.00");
    let mut registro = Registro::da_nfse(&ler_nfse(&xml).unwrap());
    registro.valor_servico = "abc".into();
    notas.guardar(&registro, &xml).unwrap();
    let f = notas.faturamento_do_ano(2026).unwrap();
    assert_eq!((f.total, f.notas, f.ilegiveis), (10_000, 1, 1));
}

/// O XML preso por outro programa (o antivirus, o visualizador) nao muda a nota de mes nem de ano, e o arquivo alheio que nao se
/// le nao para o indice.
#[test]
fn o_xml_que_nao_se_le_agora_nao_tira_a_nota_do_mes_e_o_alheio_nao_para_o_indice() {
    use crate::disco::falha::{desligar, ligar, Defeito};
    let p = PastaTemporaria::nova("mes-preso");
    let notas = Notas::abrir(p.caminho()).unwrap();
    guardar(&notas, 1, "2026-12-02T09:00:00-03:00", "2026-11-30");
    guardar(&notas, 2, "2027-01-04T09:00:00-03:00", "2026-11-28");
    let estranho = p.caminho().join("2026/12/x.xml");
    std::fs::create_dir(&estranho).unwrap();
    let feito = notas.reindexar().unwrap();
    assert_eq!((feito.notas, feito.ignorados), (2, 1), "{feito:?}");

    let leituras: [fn(&Notas) -> Option<usize>; 3] = [
        |n| (n.do_mes("2026-11", Por::Competencia).ok()).map(|d| d.registros.len()),
        |n| (n.faturamento_do_ano(2026).ok()).map(|f| f.notas),
        |n| {
            n.reindexar().ok()?;
            let pausa = crate::disco::falha::pausar();
            let quantas = n.listar().unwrap().len();
            crate::disco::falha::continuar(pausa);
            Some(quantas)
        },
    ];
    for (i, ler) in leituras.into_iter().enumerate() {
        for defeito in [Defeito::Preso, Defeito::Piscou, Defeito::Sumiu] {
            for n in 1..200 {
                ligar(defeito, n);
                let achou = ler(&notas);
                let onde = desligar();
                assert!(
                    matches!(achou, None | Some(2)),
                    "{i} {defeito:?} {n} {onde:?}: {achou:?}"
                );
                if onde.is_none() {
                    break;
                }
            }
        }
    }
}

/// A nota de antes do ano nem se abre. A Sefin nao aceita competencia depois da emissao, entao a daqui,
/// impossivel, so' entraria na soma se o XML fosse aberto.
#[test]
fn o_faturamento_nao_abre_a_nota_de_antes_do_ano() {
    let p = PastaTemporaria::nova("mei-antigas");
    let notas = Notas::abrir(p.caminho()).unwrap();
    guardar(&notas, 1, "2025-12-30T09:00:00-03:00", "2026-01-05");
    guardar(&notas, 2, "2026-01-10T09:00:00-03:00", "2026-01-10");
    assert_eq!(notas.faturamento_do_ano(2026).unwrap().notas, 1);
}
