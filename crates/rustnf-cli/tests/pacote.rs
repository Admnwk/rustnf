// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf notas exportar` com o pacote do mes (`--zip`) e a data que vale (`--por`), por processo real. Nenhum teste
//! chama a Sefin, toca o cofre real do sistema ou le a pasta de configuracao do usuario.

mod comum;

use std::process::{Command, Stdio};

use comum::*;
use rustnf::chave_dfe::{self, Montar};
use rustnf::nfse::leitura::ler_nfse;
use rustnf_app::notas::nfe::{NotasNfe, Registro as RegistroNfe, Situacao as SituacaoNfe};
use rustnf_app::notas::{Notas, Registro, SemResposta};

struct Saida {
    codigo: i32,
    out: String,
    err: String,
}

fn rodar(vazia: &Pasta, args: &[&str]) -> Saida {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &vazia.0);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let s = cmd.spawn().unwrap().wait_with_output().unwrap();
    Saida {
        codigo: s.status.code().unwrap(),
        out: String::from_utf8_lossy(&s.stdout).into_owned(),
        err: String::from_utf8_lossy(&s.stderr).into_owned(),
    }
}

fn chave_nfse(n: u64) -> String {
    chave_dfe::montar_nfse(3_550_308, "11222333000181", n, "2611", Some(1), 2).unwrap()
}

fn chave_nfe(numero: u64) -> String {
    chave_dfe::montar(&Montar {
        cuf: 35,
        aamm: "2611",
        emitente: "11222333000181",
        modelo: 55,
        serie: 1,
        numero,
        tp_emis: 1,
        codigo: Some(12_345_670 + numero),
    })
    .unwrap()
}

fn xml_da_nfse(n: u64, processada: &str, competencia: &str, valor: &str) -> String {
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{}\">\
         <nNFSe>{n}</nNFSe><dhProc>{processada}</dhProc><cStat>100</cStat><ambGer>2</ambGer>\
         <valores><vLiq>{valor}</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"DPS1\"><tpAmb>2</tpAmb>\
         <serie>1</serie><nDPS>{n}</nDPS><dCompet>{competencia}</dCompet>\
         <toma><CNPJ>11222333000181</CNPJ><xNome>Cliente</xNome></toma>\
         <valores><vServPrest><vServ>{valor}</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>",
        chave_nfse(n)
    )
}

/// A pasta de notas com: NFS-e 1 (servico de 30/11 emitido em 02/12), NFS-e 2 (servico e emissao de novembro), NF-e 1
/// (novembro). Devolve o arquivo de configuracao.
fn pasta_de_novembro(p: &Pasta) -> String {
    let raiz = p.caminho("notas");
    let notas = Notas::abrir(&raiz).unwrap();
    for (n, processada, competencia, valor) in [
        (1, "2026-12-02T09:00:00-03:00", "2026-11-30", "100.00"),
        (2, "2026-11-10T09:00:00-03:00", "2026-11-10", "50.50"),
    ] {
        let xml = xml_da_nfse(n, processada, competencia, valor);
        let registro = Registro::da_nfse(&ler_nfse(&xml).unwrap());
        notas.guardar(&registro, &xml).unwrap();
    }
    let nfe = NotasNfe::abrir(&raiz).unwrap();
    let chave = chave_nfe(1);
    let r = RegistroNfe {
        chave: chave.clone(),
        serie: "1".into(),
        numero: "1".into(),
        emissao: "2026-11-03T10:00:00-03:00".into(),
        valor: "150.00".into(),
        ambiente: "homologacao".into(),
        ..RegistroNfe::default()
    };
    nfe.guardar_pendente(&r, "<NFe>assinada</NFe>").unwrap();
    nfe.concluir(
        &chave,
        SituacaoNfe::Autorizada,
        Some("<nfeProc>nota</nfeProc>"),
        "135260000000001",
        "100",
    )
    .unwrap();
    p.escrever(
        "notas.toml",
        format!("[notas]\npasta = '{}'\n", raiz.to_string_lossy()).as_bytes(),
    )
}

/// Os nomes de arquivo ficam sem compressao no `.zip`: a conferencia por programa, com o conteudo, e' a dos testes do
/// aplicativo; aqui basta ver que e' um `.zip` e que cada nome esta la.
fn tem(zip: &[u8], nome: &str) -> bool {
    zip.windows(nome.len()).any(|w| w == nome.as_bytes())
}

#[test]
fn zip_do_mes_vai_pela_competencia_e_diz_qual_data_valeu() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let destino = p.texto("notas-2026-11.zip");
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "2026-11", "--zip", &destino, "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    // a configuracao do ensaio esta em teste (o padrao): as notas de homologacao entram, com o aviso e o LEIA-ME
    assert!(
        s.out.contains("2 notas de serviço e 1 NF-e (6 arquivos)"),
        "{}",
        s.out
    );
    assert!(
        s.err.contains("aviso: 3 notas de homologação") && s.err.contains("estão no pacote"),
        "{}",
        s.err
    );
    assert!(
        s.out.contains(
            "Data do mês: notas de serviço pela competência; NF-e e NFC-e pela data de emissão"
        ),
        "{}",
        s.out
    );
    // a ultima linha e' a frase de totais: 100,00 + 50,50 + 150,00
    assert_eq!(
        s.out.lines().last().unwrap(),
        "3 notas · R$ 300,50 autorizadas",
        "{}",
        s.out
    );
    let zip = std::fs::read(p.caminho("notas-2026-11.zip")).unwrap();
    assert_eq!(&zip[..2], b"PK");
    for nome in [
        format!("nfse/{}.xml", chave_nfse(1)),
        format!("nfse/{}.xml", chave_nfse(2)),
        "nfse/notas.csv".into(),
        format!("nfe/{}.xml", chave_nfe(1)),
        "nfe/notas.csv".into(),
    ] {
        assert!(tem(&zip, &nome), "falta {nome}");
    }
    assert!(!tem(&zip, "nfce/"), "mes sem NFC-e nao tem a pasta");
}

#[test]
fn zip_por_emissao_deixa_a_nota_de_dezembro_de_fora() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let destino = p.texto("emissao.zip");
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "2026-11", "--zip", &destino, "--por", "emissao",
            "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(s.out.contains("1 nota de serviço e 1 NF-e"), "{}", s.out);
    assert!(
        s.out
            .contains("Data do mês: todas as notas pela data de emissão"),
        "{}",
        s.out
    );
    let zip = std::fs::read(p.caminho("emissao.zip")).unwrap();
    assert!(tem(&zip, &format!("nfse/{}.xml", chave_nfse(2))));
    assert!(!tem(&zip, &format!("nfse/{}.xml", chave_nfse(1))));
}

#[test]
fn mes_sem_nota_nao_cria_o_zip() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let destino = p.texto("vazio.zip");
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "2025-01", "--zip", &destino, "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(s.err.contains("nenhuma nota nesse mês"), "{}", s.err);
    assert!(!p.caminho("vazio.zip").exists());
}

#[test]
fn pasta_continua_igual_por_padrao_e_aceita_a_competencia() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    // sem --por: pela emissao, como sempre (so' a NFS-e 2)
    let pasta = p.texto("copia");
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "2026-11", "--para", &pasta, "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(
        s.out
            .starts_with("1 nota na lista (notas.csv), 1 XML copiado\n"),
        "{}",
        s.out
    );
    assert!(s
        .out
        .contains("Data do mês: todas as notas pela data de emissão"));
    assert_eq!(
        s.out.lines().last().unwrap(),
        "1 nota · R$ 50,50 autorizada"
    );
    assert!(p
        .caminho("copia")
        .join(format!("{}.xml", chave_nfse(2)))
        .is_file());
    assert!(!p
        .caminho("copia")
        .join(format!("{}.xml", chave_nfse(1)))
        .exists());

    // --por competencia: a nota de 30/11 entra
    let pasta = p.texto("copia2");
    let s = rodar(
        &p,
        &[
            "notas",
            "exportar",
            "--mes",
            "2026-11",
            "--para",
            &pasta,
            "--por",
            "competencia",
            "--config",
            &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(
        s.out
            .starts_with("2 notas na lista (notas.csv), 2 XML copiados\n"),
        "{}",
        s.out
    );
    assert!(p
        .caminho("copia2")
        .join(format!("{}.xml", chave_nfse(1)))
        .is_file());
}

#[test]
fn zip_ou_pasta_nunca_os_dois_nem_nenhum() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let (pasta, zip) = (p.texto("a"), p.texto("a.zip"));
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "2026-11", "--para", &pasta, "--zip", &zip, "--config",
            &cfg,
        ],
    );
    assert_eq!(s.codigo, 2, "{}", s.err);
    let s = rodar(
        &p,
        &["notas", "exportar", "--mes", "2026-11", "--config", &cfg],
    );
    assert_eq!(s.codigo, 2, "{}", s.err);
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", "11/2026", "--zip", &zip, "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 2, "{}", s.err);
    assert!(!p.caminho("a.zip").exists() && !p.caminho("a").exists());
}

#[test]
fn totais_do_mes_por_modelo_sem_gravar_nada_com_a_mesma_selecao_do_pacote() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let s = rodar(
        &p,
        &["notas", "totais", "--mes", "2026-11", "--config", &cfg],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert_eq!(
        s.out.lines().collect::<Vec<_>>(),
        [
            "mês 2026-11",
            "Data do mês: notas de serviço pela competência; NF-e e NFC-e pela data de emissão",
            "notas de serviço: 2 notas · R$ 150,50 autorizadas",
            "NF-e: 1 nota · R$ 150,00 autorizada",
            "total: 3 notas · R$ 300,50 autorizadas",
        ],
        "{}",
        s.out
    );
    // a mesma selecao do pacote: os mesmos avisos
    assert!(s.err.contains("aviso: 3 notas de homologação"), "{}", s.err);
    // pela emissao, a NFS-e de 30/11 emitida em 02/12 sai do mes
    let j = rodar(
        &p,
        &[
            "notas", "totais", "--mes", "2026-11", "--por", "emissao", "--json", "--config", &cfg,
        ],
    );
    assert_eq!(j.codigo, 0, "{}", j.err);
    let v: serde_json::Value = serde_json::from_str(&j.out).unwrap();
    assert_eq!(v["por"], "emissao");
    assert_eq!(v["nfse"]["notas"], 1);
    assert_eq!(v["nfse"]["valor_autorizado"], "50.50");
    assert_eq!(v["nfce"]["notas"], 0);
    assert_eq!(v["total"]["valor_autorizado"], "200.50");
    assert_eq!(v["total"]["frase"], "2 notas · R$ 200,50 autorizadas");
    // nada foi gravado: so' a pasta de notas e a configuracao
    let mut nomes: Vec<String> = std::fs::read_dir(&p.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    nomes.sort();
    assert!(nomes.iter().all(|n| !n.ends_with(".zip")), "{nomes:?}");
    // mes sem nota
    let vazio = rodar(
        &p,
        &["notas", "totais", "--mes", "2026-01", "--config", &cfg],
    );
    assert_eq!(vazio.codigo, 0, "{}", vazio.err);
    assert!(
        vazio.out.ends_with("nenhuma nota nesse mês\n"),
        "{}",
        vazio.out
    );
}

/// A DPS que ficou sem resposta pode ter virado nota: toda saida do mes a cita, inclusive a do mes sem nota nenhuma.
#[test]
fn a_dps_sem_resposta_aparece_em_toda_saida_do_mes() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let raiz = p.texto("notas");
    let anotar = |raiz: &str| {
        Notas::abrir(raiz)
            .unwrap()
            .anotar_sem_resposta(&SemResposta {
                serie: "1".into(),
                numero: 90,
                ambiente: 2,
                enviada_em: 1_794_747_600, // 15/11/2026, 10h em Brasilia
                ..SemResposta::default()
            })
            .unwrap();
    };
    anotar(&raiz);
    let vazia = p.texto("vazia");
    anotar(&vazia);
    let cfg_vazia = p.escrever(
        "vazia.toml",
        format!("[notas]\npasta = '{vazia}'\n").as_bytes(),
    );
    let (zip, pasta) = (p.texto("saida.zip"), p.texto("saida"));
    for cfg in [&cfg, &cfg_vazia] {
        for resto in [
            vec!["notas", "totais", "--mes", "2026-11"],
            vec!["notas", "exportar", "--mes", "2026-11", "--zip", &zip],
            vec!["notas", "exportar", "--mes", "2026-11", "--para", &pasta],
        ] {
            let mut args = resto.clone();
            args.extend(["--config", cfg.as_str()]);
            let s = rodar(&p, &args);
            assert_eq!(s.codigo, 0, "{resto:?}: {}", s.err);
            assert_eq!(
                s.err.matches("sem resposta da Sefin").count(),
                1,
                "{resto:?}: {}",
                s.err
            );
        }
    }
}

/// O XML estragado nao diz se a nota e' de teste: ela sai na pasta do contador como de producao, e o aviso diz isso.
#[test]
fn a_nota_de_xml_ilegivel_nao_passa_calada_por_producao() {
    let p = Pasta::nova();
    let cfg = pasta_de_novembro(&p);
    let notas = Notas::abrir(p.texto("notas")).unwrap();
    let r = notas.listar().unwrap().remove(0);
    let xml = notas.caminho_do_xml_guardado(&r.chave).unwrap();
    std::fs::write(xml, "<lixo").unwrap();
    let (mes, pasta) = (&r.emissao[..7], p.texto("saida"));
    let s = rodar(
        &p,
        &[
            "notas", "exportar", "--mes", mes, "--para", &pasta, "--config", &cfg,
        ],
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(s.err.contains("na conta como de produção"), "{}", s.err);
}
