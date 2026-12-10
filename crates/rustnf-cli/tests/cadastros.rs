// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf clientes`, `rustnf servicos` e `rustnf produtos` pelo binario de verdade (codigos de saida, JSON, CSV, o texto de ajuda) e o pedido
//! por referencia em `rustnf dps conferir`, `dps montar` e `emitir` (que recusa antes de abrir o certificado). Nenhum teste
//! chama a Sefin.

mod comum;

use std::io::Write;
use std::process::{Command, Stdio};

use clap::{CommandFactory, Parser};
use comum::*;
use rustnf_cli::cli::Cli;
use serde_json::{json, Value};

struct Saida {
    codigo: i32,
    out: String,
    err: String,
}

struct Cenario {
    pasta: Pasta,
}

impl Cenario {
    fn novo() -> Self {
        let pasta = Pasta::nova();
        let texto = format!(
            "[emitente]\ncnpj = \"11222333000181\"\nnome = \"OFICINA TESTE\"\ninscricao_municipal = \"123456\"\n\
             municipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\nserie = \"1\"\n\
             [notas]\npasta = '{}'\n",
            pasta.caminho("notas").to_string_lossy()
        );
        pasta.escrever("rustnf.toml", texto.as_bytes());
        Self { pasta }
    }

    fn sem_pasta_de_notas() -> Self {
        let pasta = Pasta::nova();
        pasta.escrever("rustnf.toml", b"[emitente]\ncnpj = \"11222333000181\"\n");
        Self { pasta }
    }

    fn rodar(&self, args: &[&str], stdin: Option<&str>) -> Saida {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustnf"));
        isolar(&mut cmd, &self.pasta.0);
        cmd.args(["--config", &self.pasta.texto("rustnf.toml")])
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut filho = cmd.spawn().unwrap();
        if let Some(texto) = stdin {
            filho
                .stdin
                .take()
                .unwrap()
                .write_all(texto.as_bytes())
                .unwrap();
        }
        let s = filho.wait_with_output().unwrap();
        Saida {
            codigo: s.status.code().unwrap(),
            out: String::from_utf8_lossy(&s.stdout).into_owned(),
            err: String::from_utf8_lossy(&s.stderr).into_owned(),
        }
    }

    fn arquivo(&self, nome: &str, conteudo: &str) -> String {
        self.pasta.escrever(nome, conteudo.as_bytes())
    }

    fn cliente(&self, apelido: &str, documento: &str, nome: &str) {
        let f = self.arquivo(
            &format!("{apelido}.json"),
            &json!({"apelido": apelido, "documento": documento, "nome": nome}).to_string(),
        );
        let s = self.rodar(&["clientes", "gravar", "--arquivo", &f], None);
        assert_eq!(s.codigo, 0, "{}", s.err);
    }

    fn servico(&self) {
        let f = self.arquivo(
            "servico.json",
            &json!({"codigo": "revisao", "descricao": "Revisao", "ctribnac": "140101", "valor": "150,00"}).to_string(),
        );
        let s = self.rodar(&["servicos", "gravar", "--arquivo", &f], None);
        assert_eq!(s.codigo, 0, "{}", s.err);
    }
}

#[test]
fn a_definicao_da_linha_de_comando_e_coerente_e_a_ajuda_fala_de_quem_presta_servico() {
    Cli::command().debug_assert();
    for args in [
        vec!["rustnf", "clientes", "listar", "--busca", "pao", "--json"],
        vec!["rustnf", "clientes", "mostrar", "padaria"],
        vec![
            "rustnf",
            "clientes",
            "gravar",
            "--arquivo",
            "c.json",
            "--trocar",
        ],
        vec!["rustnf", "clientes", "apagar", "padaria"],
        vec!["rustnf", "clientes", "importar", "c.csv", "--substituir"],
        vec![
            "rustnf", "clientes", "exportar", "--csv", "--saida", "c.csv",
        ],
        vec!["rustnf", "servicos", "listar"],
        vec!["rustnf", "servicos", "mostrar", "revisao"],
        vec!["rustnf", "servicos", "gravar", "--arquivo", "-"],
        vec!["rustnf", "servicos", "apagar", "revisao"],
        vec!["rustnf", "servicos", "importar", "s.json"],
        vec!["rustnf", "servicos", "exportar"],
        vec!["rustnf", "produtos", "listar", "--busca", "cafe"],
        vec!["rustnf", "produtos", "mostrar", "cafe"],
        vec!["rustnf", "produtos", "gravar", "--arquivo", "-", "--trocar"],
        vec!["rustnf", "produtos", "apagar", "cafe"],
        vec!["rustnf", "produtos", "importar", "p.csv"],
        vec!["rustnf", "produtos", "exportar", "--csv"],
    ] {
        assert!(Cli::try_parse_from(&args).is_ok(), "{args:?}");
    }
    assert!(Cli::try_parse_from(["rustnf", "clientes", "apagar"]).is_err());
    assert!(Cli::try_parse_from(["rustnf", "clientes", "gravar"]).is_err());
    let c = Cenario::novo();
    let s = c.rodar(&["clientes", "--help"], None);
    assert_eq!(s.codigo, 0);
    assert!(
        s.out.contains("so' pelo apelido") || s.out.contains("cliente\": \"padaria"),
        "{}",
        s.out
    );
    let s = c.rodar(&["servicos", "--help"], None);
    assert!(s.out.contains("\"servico\": \"consulta\""), "{}", s.out);
    let s = c.rodar(&["produtos", "--help"], None);
    assert!(s.out.contains("\"produto\": \"cafe\""), "{}", s.out);
    let s = c.rodar(&["--help"], None);
    assert!(
        s.out.contains("clientes") && s.out.contains("servicos") && s.out.contains("produtos"),
        "{}",
        s.out
    );
}

#[test]
fn cliente_gravado_listado_mostrado_e_apagado_pelo_binario() {
    let c = Cenario::novo();
    c.cliente("padaria", "11.222.333/0001-81", "Padaria Pao Quente LTDA");
    c.cliente("mercado", "52998224725", "Mercado Sao Joao");
    // listar: ordem de apelido, documento mascarado
    let s = c.rodar(&["clientes", "listar"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let linhas: Vec<&str> = s.out.lines().collect();
    assert_eq!(linhas.len(), 2, "{}", s.out);
    assert!(
        linhas[0].starts_with("mercado\t") && linhas[0].contains("529.***.***-25"),
        "{}",
        s.out
    );
    assert!(
        !s.out.contains("52998224725") && !s.out.contains("11222333000181"),
        "{}",
        s.out
    );
    let s = c.rodar(
        &["clientes", "listar", "--json", "--busca", "SAO JOAO"],
        None,
    );
    let v: Value = serde_json::from_str(&s.out).unwrap();
    assert_eq!(v["clientes"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["clientes"][0]["apelido"], "mercado");
    // mostrar traz o cadastro inteiro, por apelido, documento ou nome
    for ref_ in ["padaria", "11222333000181", "quente"] {
        let s = c.rodar(&["clientes", "mostrar", ref_], None);
        assert_eq!(s.codigo, 0, "{ref_}: {}", s.err);
        let v: Value = serde_json::from_str(&s.out).unwrap();
        assert_eq!(v["documento"], "11222333000181");
    }
    // o arquivo guardado e' o JSON esperado, ao lado das notas
    let guardado = std::fs::read_to_string(
        c.pasta
            .caminho("notas")
            .join("cadastros")
            .join("clientes.json"),
    )
    .unwrap();
    assert!(
        guardado.contains("\"versao\": 1") && guardado.contains("\"clientes\""),
        "{guardado}"
    );
    // apagar: exato
    let s = c.rodar(&["clientes", "apagar", "PADARIA"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let s = c.rodar(&["clientes", "apagar", "padaria"], None);
    assert_eq!(s.codigo, 2, "{}", s.out);
    let s = c.rodar(&["clientes", "apagar", "mercad"], None);
    assert_eq!(s.codigo, 2, "nunca apaga por aproximacao");
}

#[test]
fn recusas_saem_com_2_e_em_palavras() {
    let c = Cenario::novo();
    c.cliente("padaria", "11222333000181", "Padaria Pao Quente LTDA");
    c.cliente("pao-centro", "52998224725", "Pao Centro");
    // apelido repetido, com outra caixa
    let f = c.arquivo(
        "outra.json",
        r#"{"apelido": "PADARIA", "documento": "12345678909", "nome": "Padaria Pao Nova"}"#,
    );
    let s = c.rodar(&["clientes", "gravar", "--arquivo", &f], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("ja existe um cliente"), "{}", s.err);
    let s = c.rodar(&["clientes", "gravar", "--arquivo", &f, "--trocar"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    // trocar o que nao existe
    let f = c.arquivo(
        "nao.json",
        r#"{"apelido": "fantasma", "documento": "12345678909", "nome": "X"}"#,
    );
    let s = c.rodar(&["clientes", "gravar", "--arquivo", &f, "--trocar"], None);
    assert_eq!(s.codigo, 2);
    // documento com digito errado e JSON torto
    let f = c.arquivo(
        "ruim.json",
        r#"{"apelido": "ruim", "documento": "11222333000182", "nome": "X"}"#,
    );
    let s = c.rodar(&["clientes", "gravar", "--arquivo", &f], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("digito verificador"), "{}", s.err);
    let s = c.rodar(&["clientes", "gravar", "--arquivo", "-"], Some("{ torto"));
    assert_eq!(s.codigo, 2);
    // referencia ambigua e inexistente
    let s = c.rodar(&["clientes", "mostrar", "pao"], None);
    assert_eq!(s.codigo, 2);
    assert!(
        s.err.contains("casa com 2 cadastros")
            && s.err.contains("529.***.***-25")
            && s.err.contains("123.***.***-09"),
        "{}",
        s.err
    );
    assert!(
        !s.err.contains("52998224725") && !s.err.contains("12345678909"),
        "{}",
        s.err
    );
    let s = c.rodar(&["clientes", "mostrar", "ninguem"], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("nao cadastrado"), "{}", s.err);
}

#[test]
fn sem_pasta_de_notas_diz_para_configurar() {
    let c = Cenario::sem_pasta_de_notas();
    for args in [["clientes", "listar"], ["servicos", "listar"]] {
        let s = c.rodar(&args, None);
        assert_eq!(s.codigo, 2, "{args:?}");
        assert!(
            s.err
                .contains("configure a pasta de notas para usar cadastros"),
            "{}",
            s.err
        );
    }
}

#[test]
fn arquivo_torto_e_erro_e_nao_e_sobrescrito() {
    let c = Cenario::novo();
    c.cliente("padaria", "11222333000181", "Padaria LTDA");
    let arquivo = c
        .pasta
        .caminho("notas")
        .join("cadastros")
        .join("clientes.json");
    std::fs::write(&arquivo, "isto nao e json").unwrap();
    let s = c.rodar(&["clientes", "listar"], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("ilegivel"), "{}", s.err);
    let f = c.arquivo(
        "outro.json",
        r#"{"apelido": "outro", "documento": "52998224725", "nome": "Outro"}"#,
    );
    let s = c.rodar(&["clientes", "gravar", "--arquivo", &f], None);
    assert_eq!(s.codigo, 2);
    assert_eq!(
        std::fs::read_to_string(&arquivo).unwrap(),
        "isto nao e json"
    );
}

#[test]
fn importar_csv_exportar_e_voltar_da_igual() {
    let c = Cenario::novo();
    let csv = c.arquivo(
        "clientes.csv",
        "\u{feff}apelido;documento;nome;email;endereco.cmun\r\nana;52998224725;Ana Souza;ana@exemplo.com.br;3550308\r\nbia;12345678909;Bia, a dona;;\r\n",
    );
    let s = c.rodar(&["clientes", "importar", &csv], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(s.out.contains("2 clientes novos"), "{}", s.out);
    // de novo: o apelido que existe recusa; --substituir troca
    let s = c.rodar(&["clientes", "importar", &csv], None);
    assert_eq!(s.codigo, 2);
    let s = c.rodar(&["clientes", "importar", &csv, "--substituir"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(
        s.out.contains("0 clientes novos, 2 substituidos"),
        "{}",
        s.out
    );
    // exportar em CSV e em JSON
    let saida_csv = c.pasta.texto("saida.csv");
    let s = c.rodar(
        &["clientes", "exportar", "--csv", "--saida", &saida_csv],
        None,
    );
    assert_eq!(s.codigo, 0, "{}", s.err);
    let exportado = std::fs::read_to_string(&saida_csv).unwrap();
    assert!(
        exportado.starts_with("apelido;documento;nome;"),
        "{exportado}"
    );
    let json = c.rodar(&["clientes", "exportar"], None);
    assert_eq!(json.codigo, 0);
    let lista: Value = serde_json::from_str(&json.out).unwrap();
    assert_eq!(lista.as_array().unwrap().len(), 2);
    // importar de volta, numa pasta nova, da a mesma exportacao
    let outra = Cenario::novo();
    let s = outra.rodar(&["clientes", "importar", &saida_csv], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let de_volta = outra.rodar(&["clientes", "exportar", "--csv"], None);
    assert_eq!(de_volta.out, exportado);
    let s = outra.rodar(&["clientes", "exportar"], None);
    assert_eq!(s.out, json.out);
    // JSON pelo stdin, com a importacao recusada por uma linha ruim: nada entra
    let s = outra.rodar(
        &["clientes", "importar", "-"],
        Some(r#"[{"apelido": "novo", "documento": "52998224725", "nome": "N"}, {"apelido": "ruim", "documento": "1", "nome": "R"}]"#),
    );
    assert_eq!(s.codigo, 2);
    assert!(
        s.err.contains("item 2") && s.err.contains("nada foi gravado"),
        "{}",
        s.err
    );
    assert_eq!(
        outra
            .rodar(&["clientes", "listar", "--busca", "novo"], None)
            .out,
        ""
    );
}

#[test]
fn servicos_pelo_binario() {
    let c = Cenario::novo();
    c.servico();
    let s = c.rodar(&["servicos", "listar"], None);
    assert_eq!(s.out.trim(), "revisao\tRevisao\t140101\t150.00");
    let s = c.rodar(&["servicos", "mostrar", "revi"], None);
    let v: Value = serde_json::from_str(&s.out).unwrap();
    assert_eq!(v["ctribnac"], "140101");
    let f = c.arquivo(
        "s2.json",
        r#"{"codigo": "x", "descricao": "X", "ctribnac": "1"}"#,
    );
    let s = c.rodar(&["servicos", "gravar", "--arquivo", &f], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("ctribnac"), "{}", s.err);
    let s = c.rodar(&["servicos", "apagar", "revisao"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let s = c.rodar(&["servicos", "listar"], None);
    assert_eq!(s.codigo, 0);
    assert!(
        s.out.is_empty() && s.err.contains("nenhum servico cadastrado"),
        "{}",
        s.err
    );
}

#[test]
fn dps_conferir_e_montar_por_referencia() {
    let c = Cenario::novo();
    c.cliente("padaria", "52998224725", "Padaria Pao Quente");
    c.servico();
    let pedido = c.arquivo(
        "pedido.json",
        &json!({
            "cliente": "padaria", "servico": "revisao",
            "valores": {"total": {"percentual_sn": "4.50"}},
            "emissao": "2026-10-02T10:00:00", "competencia": "2026-10-01"
        })
        .to_string(),
    );
    let s = c.rodar(&["dps", "conferir", &pedido, "--json"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let v: Value = serde_json::from_str(&s.out).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["cliente"]["documento"], "529.***.***-25");
    assert_eq!(v["servico"]["codigo"], "revisao");
    let s = c.rodar(&["dps", "conferir", &pedido], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert_eq!(s.out, "ok\n");
    assert!(
        s.err.contains("cliente: padaria (Padaria Pao Quente)")
            && s.err.contains("servico: revisao (Revisao)"),
        "{}",
        s.err
    );
    let s = c.rodar(&["dps", "montar", &pedido], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    assert!(
        s.out.contains("<CNPJ>11222333000181</CNPJ>")
            && s.out.contains("<CPF>52998224725</CPF>")
            && s.out.contains("<xNome>Padaria Pao Quente</xNome>"),
        "{}",
        s.out
    );
    assert!(
        s.out.contains("<xDescServ>Revisao</xDescServ>") && s.out.contains("<vServ>150"),
        "{}",
        s.out
    );
    // sem pasta de notas: recusa em palavras
    let sem = Cenario::sem_pasta_de_notas();
    let p2 = sem.arquivo("p.json", r#"{"cliente": "x", "servico": "y"}"#);
    let s = sem.rodar(&["dps", "conferir", &p2], None);
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("configure a pasta de notas"), "{}", s.err);
    // o pedido sem referencia nao precisa de configuracao nenhuma
    let completo = c.arquivo("completo.json", &dps_valida().to_string());
    assert_eq!(c.rodar(&["dps", "conferir", &completo], None).codigo, 0);
}

#[test]
fn emitir_por_referencia_recusa_antes_de_abrir_o_certificado() {
    let c = Cenario::novo();
    c.cliente("pao-quente", "11222333000181", "Padaria Pao Quente LTDA");
    c.cliente("pao-centro", "52998224725", "Pao Centro");
    c.servico();
    let emitir = |pedido: Value| {
        let f = c.arquivo("e.json", &pedido.to_string());
        // sem certificado nenhum: o que recusar aqui recusou antes dele
        c.rodar(&["emitir", &f], None)
    };
    let s = emitir(json!({"cliente": "pao", "servico": "revisao"}));
    assert_eq!(s.codigo, 2, "{}", s.err);
    assert!(
        s.err.contains("casa com 2 cadastros") && s.err.contains("apelido exato"),
        "{}",
        s.err
    );
    assert!(!s.err.contains("11222333000181"), "{}", s.err);
    let s = emitir(json!({"cliente": "ninguem", "servico": "revisao"}));
    assert_eq!(s.codigo, 2);
    assert!(s.err.contains("'ninguem' nao cadastrado"), "{}", s.err);
    let s = emitir(
        json!({"cliente": "pao-quente", "servico": "revisao", "tomador": {"nome": "Outro"}}),
    );
    assert_eq!(s.codigo, 2);
    assert!(
        s.err.contains("use cliente ou tomador, nao os dois"),
        "{}",
        s.err
    );
    // campo desconhecido segue recusado (saida 3), mesmo com o cadastro completando o resto
    let s = emitir(json!({"cliente": "pao-quente", "servico": "revisao", "valorez": "10"}));
    assert_eq!(s.codigo, 3, "{}", s.err);
    assert!(s.err.contains("valorez"), "{}", s.err);
}

#[test]
fn produtos_pelo_binario_e_o_item_da_nfe_pelo_cadastro() {
    let p = Pasta::nova();
    p.escrever(
        "rustnf.toml",
        format!(
            "[emitente]
cnpj = \"11222333000181\"
nome = \"LOJA DE TESTE LTDA\"
municipio = \"3550308\"
             [notas]
pasta = '{}'
[nfe]
uf = \"SP\"
ie = \"111111111111\"
crt = 1
             [nfe.endereco]
logradouro = \"Rua das Flores\"
numero = \"100\"
bairro = \"Centro\"
             municipio = \"Sao Paulo\"
cep = \"01001000\"
",
            p.caminho("notas").to_string_lossy()
        )
        .as_bytes(),
    );
    let c = Cenario { pasta: p };
    // a planilha de quem cadastra: virgula decimal, NCM com pontos; tudo ou nada
    let ruim = c.arquivo(
        "ruim.csv",
        "codigo;descricao;ncm;unidade
1;Cafe;09012100;UN
2;Sem NCM;;UN
",
    );
    let s = c.rodar(&["produtos", "importar", &ruim], None);
    assert_eq!(s.codigo, 2, "{}", s.err);
    assert!(
        s.err.contains("linha 3") && s.err.contains("ncm"),
        "{}",
        s.err
    );
    let bom = c.arquivo(
        "produtos.csv",
        "codigo;descricao;ncm;cfop;unidade;valor_unitario;icms.codigo;pis.cst;cofins.cst
         1;Cafe torrado 500g;0901.21.00;5102;un;15,90;102;49;49
",
    );
    let s = c.rodar(&["produtos", "importar", &bom], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
    let s = c.rodar(&["produtos", "listar"], None);
    assert_eq!(s.out.trim(), "1	Cafe torrado 500g	09012100	UN	15.90");
    let s = c.rodar(&["produtos", "mostrar", "torrado"], None);
    let v: Value = serde_json::from_str(&s.out).unwrap();
    assert_eq!(v["icms"], json!({"codigo": "102"}));
    // o XML pelo cadastro e' o mesmo do item escrito por inteiro
    let inteiro = json!({
        "emissao": "2026-10-03T09:00:00-03:00", "nat_op": "VENDA", "codigo": 12_345_670,
        "ind_final": 1, "ind_pres": 1,
        "dest": {"documento": "52998224725", "nome": "CLIENTE TESTE", "ind_ie_dest": 9,
                 "endereco": {"logradouro": "Rua A", "numero": "1", "bairro": "Centro",
                              "cod_municipio": "3550308", "municipio": "Sao Paulo", "uf": "SP"}},
        "itens": [{"codigo": "1", "descricao": "Cafe torrado 500g", "ncm": "09012100", "cfop": "5102",
                   "unidade": "UN", "quantidade": "2", "valor_unitario": "15.90",
                   "icms": {"codigo": "102"}, "pis": {"cst": "49"}, "cofins": {"cst": "49"}}],
        "pagamentos": [{"t_pag": "01", "valor": "31.80"}]
    });
    let mut pelo_cadastro = inteiro.clone();
    pelo_cadastro["itens"] = json!([{"produto": "1", "quantidade": "2"}]);
    let a = c.arquivo("inteiro.json", &inteiro.to_string());
    let b = c.arquivo("cadastro.json", &pelo_cadastro.to_string());
    let s1 = c.rodar(&["nfe", "montar", &a], None);
    assert_eq!(s1.codigo, 0, "{}", s1.err);
    let s2 = c.rodar(&["nfe", "montar", &b], None);
    assert_eq!(s2.codigo, 0, "{}", s2.err);
    assert_eq!(s1.out, s2.out);
    // produto que nao existe: 2, em palavras, com o numero do item
    pelo_cadastro["itens"][0]["produto"] = json!("acucar");
    let b = c.arquivo("cadastro.json", &pelo_cadastro.to_string());
    let s = c.rodar(&["nfe", "conferir", &b], None);
    assert_eq!(s.codigo, 2, "{}", s.err);
    assert!(s.err.contains("itens[1].produto"), "{}", s.err);
    let s = c.rodar(&["produtos", "exportar", "--csv"], None);
    assert!(
        s.out
            .starts_with("codigo;descricao;ncm;cfop;unidade;valor_unitario;"),
        "{}",
        s.out
    );
    let s = c.rodar(&["produtos", "apagar", "1"], None);
    assert_eq!(s.codigo, 0, "{}", s.err);
}
