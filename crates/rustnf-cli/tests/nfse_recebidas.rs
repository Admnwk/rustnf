// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf recebidas`: a definicao da linha de comando, o codigo de saida de cada desfecho com transporte de teste (por dentro
//! do processo) e `listar`, `mostrar`, `cursor` e `danfse` pelo binario de verdade. Nenhum teste chama o ADN.

mod comum;

use std::process::Command;

use clap::Parser;
use comum::adn_respostas::*;
use comum::*;
use rustnf::nfse::leitura::ler_nfse;
use rustnf_app::config::Config;
use rustnf_app::notas::Notas;
use rustnf_cli::cli::{recebidas_sincronizar_com, AcaoNfseRecebidas, Cli, Comando};
use rustnf_cli::erro::Erro;

struct Cenario {
    pasta: Pasta,
    config: Config,
    notas: Notas,
    gravador: Gravador,
}

fn cenario(respostas: Vec<Resp>) -> Cenario {
    let pasta = Pasta::nova();
    let texto = format!(
        "[emitente]\ncnpj = \"11222333000181\"\nnome = \"LOJA DE TESTE LTDA\"\nmunicipio = \"3550308\"\n\
         [notas]\npasta = '{}'\n",
        pasta.caminho("notas").to_string_lossy()
    );
    pasta.escrever("rustnf.toml", texto.as_bytes());
    let config = Config::de_texto(&texto).unwrap();
    let notas = Notas::abrir(pasta.caminho("notas")).unwrap();
    Cenario {
        pasta,
        config,
        notas,
        gravador: Gravador::novo(roteiro(respostas)),
    }
}

impl Cenario {
    /// Roda `rustnf recebidas sincronizar <args>` por dentro do processo.
    async fn sincronizar(&self, args: &[&str]) -> Result<(), Erro> {
        let mut v = vec!["rustnf", "recebidas", "sincronizar"];
        v.extend(args);
        let Comando::Recebidas {
            acao: AcaoNfseRecebidas::Sincronizar(a),
        } = Cli::try_parse_from(v).unwrap().comando
        else {
            panic!("nao e' recebidas sincronizar");
        };
        recebidas_sincronizar_com(
            &cliente(self.gravador.clone()),
            &a,
            &self.notas,
            &self.config.emitente,
        )
        .await
    }

    /// Roda o binario de verdade nos comandos que so' leem a pasta.
    fn binario(&self, args: &[&str]) -> (i32, String, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
        isolar(&mut cmd, &self.pasta.0);
        let cfg = self.pasta.texto("rustnf.toml");
        let s = cmd
            .args(["--config", &cfg, "recebidas"])
            .args(args)
            .output()
            .unwrap();
        (
            s.status.code().unwrap(),
            String::from_utf8_lossy(&s.stdout).into_owned(),
            String::from_utf8_lossy(&s.stderr).into_owned(),
        )
    }

    fn codigo(r: &Result<(), Erro>) -> u8 {
        r.as_ref().err().map_or(0, Erro::codigo_saida)
    }
}

/// Duas notas, um cancelamento e o fim da fila.
fn fila_de_exemplo() -> (Vec<Resp>, String, String) {
    let tomador = chave_nfse(TERCEIRO, 5);
    let emitente = chave_nfse(TITULAR, 6);
    let respostas = vec![
        lote(vec![
            item_nfse(
                1,
                &tomador,
                &nfse_do_adn(&tomador, TERCEIRO, TITULAR, "1", 5),
            ),
            item_nfse(
                2,
                &emitente,
                &nfse_do_adn(&emitente, TITULAR, TERCEIRO, "1", 6),
            ),
            item_cancelamento(3, &tomador),
        ]),
        nenhum(),
    ];
    (respostas, tomador, emitente)
}

#[test]
fn a_definicao_da_linha_de_comando_e_coerente() {
    use clap::CommandFactory;
    Cli::command().debug_assert();
    let ok = |a: &[&str]| {
        let mut v = vec!["rustnf", "recebidas"];
        v.extend(a);
        Cli::try_parse_from(v).is_ok()
    };
    assert!(ok(&["sincronizar", "--lotes", "3", "--json"]));
    assert!(ok(&[
        "listar",
        "--papel",
        "tomador",
        "--situacao",
        "cancelada",
        "--de",
        "2026-08",
        "--ate",
        "2026-10",
        "--busca",
        "loja",
        "--csv"
    ]));
    assert!(ok(&["mostrar", "123", "--json"]));
    assert!(ok(&["cursor", "--json"]));
    assert!(ok(&["danfse", "123", "-o", "nota.pdf", "--sem-canhoto"]));
    // papel ou situacao que nao existem, csv com json, senha por argumento e chave faltando: recusa
    assert!(!ok(&["listar", "--papel", "socio"]));
    assert!(!ok(&["listar", "--situacao", "denegada"]));
    assert!(!ok(&["listar", "--csv", "--json"]));
    assert!(!ok(&["sincronizar", "--senha", "x"]));
    assert!(!ok(&["mostrar"]));
}

#[test]
fn o_completar_e_a_ajuda_cobrem_os_comandos_novos() {
    let p = Pasta::nova();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &p.0);
    let s = cmd.args(["completar", "bash"]).output().unwrap();
    assert_eq!(s.status.code(), Some(0));
    let texto = String::from_utf8_lossy(&s.stdout);
    for palavra in ["recebidas", "sincronizar", "mostrar", "danfse"] {
        assert!(texto.contains(palavra), "{palavra}");
    }

    // a ajuda diz, em palavras de quem presta servico, o que o comando faz e que so' le
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &p.0);
    let s = cmd
        .args(["recebidas", "sincronizar", "--help"])
        .output()
        .unwrap();
    let ajuda = String::from_utf8_lossy(&s.stdout);
    assert!(ajuda.contains("So' le"), "{ajuda}");
    assert!(ajuda.contains("nenhum"), "{ajuda}");
    assert!(ajuda.contains("uma hora"), "{ajuda}");
    assert!(ajuda.contains("NAO muda a numeracao"), "{ajuda}");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &p.0);
    let s = cmd.args(["recebidas", "--help"]).output().unwrap();
    let ajuda = String::from_utf8_lossy(&s.stdout);
    for codigo in ["0 ok", "2 uso", "3 recusa", "4 sem resposta"] {
        assert!(ajuda.contains(codigo), "{codigo}: {ajuda}");
    }
}

#[tokio::test]
async fn sincronizar_e_a_espera_saem_com_zero_e_a_segunda_nao_vai_a_rede() {
    let (respostas, _, _) = fila_de_exemplo();
    let c = cenario(respostas);
    assert_eq!(Cenario::codigo(&c.sincronizar(&["--json"]).await), 0);
    assert_eq!(c.gravador.chamadas().len(), 2);
    // "ainda nao e' hora" e' sucesso (saida 0) e nao chama a rede
    assert_eq!(Cenario::codigo(&c.sincronizar(&[]).await), 0);
    assert_eq!(c.gravador.chamadas().len(), 2);
}

#[tokio::test]
async fn cada_desfecho_que_nao_e_sucesso_tem_seu_codigo_de_saida() {
    for (resposta, esperado) in [
        (recusa(400, "E2243", "consulta recusada"), 3),
        (recusa(403, "E2210", "certificado invalido"), 3),
        (Resp::R(500, Vec::new()), 4),
        (Resp::F(rustnf::nfse::sefin::FalhaRede::Tempo), 4),
    ] {
        let c = cenario(vec![resposta]);
        let r = c.sincronizar(&[]).await;
        assert_eq!(Cenario::codigo(&r), esperado, "{r:?}");
    }
    // lotes fora da faixa: uso, antes de qualquer chamada
    let c = cenario(vec![]);
    let r = c.sincronizar(&["--lotes", "0"]).await;
    assert_eq!(Cenario::codigo(&r), 2);
    assert!(c.gravador.chamadas().is_empty());
}

#[tokio::test]
async fn listar_mostrar_e_cursor_pelo_binario() {
    let (respostas, tomador, emitente) = fila_de_exemplo();
    let c = cenario(respostas);
    c.sincronizar(&[]).await.unwrap();

    let (cod, saida, _) = c.binario(&["listar"]);
    assert_eq!(cod, 0);
    assert_eq!(saida.lines().count(), 2, "{saida}");
    assert!(saida.contains(&tomador) && saida.contains(&emitente));
    assert!(saida.contains("cancelada"), "{saida}");

    let (_, saida, _) = c.binario(&["listar", "--json", "--papel", "emitente"]);
    let v: serde_json::Value = serde_json::from_str(&saida).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["chave"], emitente.as_str());
    assert_eq!(v[0]["situacao"], "autorizada");

    let (_, saida, _) = c.binario(&["listar", "--situacao", "cancelada", "--csv"]);
    assert!(saida.starts_with("competencia;emissao;papel;situacao"));
    assert!(saida.contains(&tomador) && !saida.contains(&emitente));
    assert!(saida.contains(";150,00;"), "{saida}");

    let (cod, _, erro) = c.binario(&["listar", "--de", "10/2026"]);
    assert_eq!(cod, 2, "{erro}");

    let (cod, saida, _) = c.binario(&["mostrar", &tomador]);
    assert_eq!(cod, 0);
    assert!(saida.contains("cancelada"), "{saida}");
    assert!(
        saida.contains("evento: 101101 Cancelamento de NFS-e"),
        "{saida}"
    );
    assert!(saida.contains("voce e' o tomador"), "{saida}");
    let (_, saida, _) = c.binario(&["mostrar", &tomador, "--json"]);
    let v: serde_json::Value = serde_json::from_str(&saida).unwrap();
    assert_eq!(v["nota"]["chave"], tomador.as_str());
    assert_eq!(v["eventos"][0]["codigo"], "101101");

    // nota que nao esta na pasta: 4 (nao encontrada); chave torta: 2
    let (cod, _, _) = c.binario(&["mostrar", &chave_nfse(TERCEIRO, 99)]);
    assert_eq!(cod, 4);
    let (cod, _, _) = c.binario(&["mostrar", "123"]);
    assert_eq!(cod, 2);

    let (cod, saida, _) = c.binario(&["cursor"]);
    assert_eq!(cod, 0);
    assert!(saida.contains("ultimo NSU baixado: 3"), "{saida}");
    assert!(saida.contains("2026-11-29T10:00:00-03:00"), "{saida}");
    let (_, saida, _) = c.binario(&["cursor", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&saida).unwrap();
    assert_eq!(v["cursores"][0]["documento"], TITULAR);
}

#[test]
fn sem_pasta_ou_sem_certificado_o_que_falta_e_dito() {
    let p = Pasta::nova();
    let cfg = p.escrever("rustnf.toml", b"[emitente]\ncnpj = \"11222333000181\"\n");
    let rodar = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
        isolar(&mut cmd, &p.0);
        let s = cmd
            .args(["--config", &cfg, "recebidas"])
            .args(args)
            .output()
            .unwrap();
        (
            s.status.code().unwrap(),
            String::from_utf8_lossy(&s.stderr).into_owned(),
        )
    };
    let (cod, erro) = rodar(&["listar"]);
    assert_eq!(cod, 2);
    assert!(erro.contains("[notas].pasta"), "{erro}");

    let pasta = p.caminho("notas");
    let cfg = p.escrever(
        "com_pasta.toml",
        format!("[notas]\npasta = '{}'\n", pasta.to_string_lossy()).as_bytes(),
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
    isolar(&mut cmd, &p.0);
    let s = cmd
        .args(["--config", &cfg, "recebidas", "sincronizar"])
        .output()
        .unwrap();
    assert_eq!(s.status.code(), Some(2), "sem certificado e' erro de uso");
}

#[tokio::test]
async fn o_danfse_da_recebida_sai_em_pdf() {
    let ch = chave_nfse(TITULAR, 7);
    let original = nfse_xml_para_danfse();
    let xml = original.replace(&ler_nfse(&original).unwrap().chave, &ch);
    let c = cenario(vec![lote(vec![item_nfse(1, &ch, &xml)]), nenhum()]);
    c.sincronizar(&[]).await.unwrap();

    let pdf = c.pasta.texto("nota.pdf");
    let (cod, _, erro) = c.binario(&["danfse", &ch, "-o", &pdf]);
    assert_eq!(cod, 0, "{erro}");
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    // sem -o, o PDF fica ao lado do XML e o caminho sai no stdout
    let (cod, saida, _) = c.binario(&["danfse", &ch]);
    assert_eq!(cod, 0);
    assert!(saida.trim().ends_with("-nfse.pdf"), "{saida}");
    assert!(std::path::Path::new(saida.trim()).is_file());
}
