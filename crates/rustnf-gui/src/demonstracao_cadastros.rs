// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os cadastros de ensaio: a pasta de ensaio ganha clientes e servicos criados pela PROPRIA aplicacao
//! (`Conjunto::gravar`, a mesma gravacao da linha de comando, do servidor e do `rustnf mcp`), nunca escritos a mao no
//! arquivo. Quatro clientes (um com CNPJ e endereco completo, um com CPF, um do exterior e um com inscricao estadual, para a
//! NF-e) e tres servicos (um com aliquota do ISS, um com IBS/CBS e um com valor padrao). Os documentos sao os ficticios da
//! casa. A pasta que ja tem cadastros fica como esta.

use rustnf_app::cadastros::{Cadastros, Cliente, Endereco, IbsCbsDoServico, Modo, Servico};
use rustnf_app::config::Config;

/// O que `--cadastros` pede.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoteiroCadastros {
    /// Os cadastros de ensaio (o padrao).
    #[default]
    Normal,
    /// Nenhum cadastro: a tela mostra o estado vazio.
    Vazio,
}

/// O roteiro de `--cadastros`.
#[must_use]
pub fn roteiro_cadastros_do_nome(nome: &str) -> Option<RoteiroCadastros> {
    match nome {
        "normal" => Some(RoteiroCadastros::Normal),
        "vazio" => Some(RoteiroCadastros::Vazio),
        _ => None,
    }
}

/// Quantos cadastros o ensaio semeou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CadastrosDoEnsaio {
    /// Clientes gravados.
    pub clientes: usize,
    /// Servicos gravados.
    pub servicos: usize,
}

/// Os clientes de ensaio.
fn clientes_de_ensaio() -> Vec<Cliente> {
    vec![
        Cliente {
            apelido: "padaria".into(),
            documento: "11222333000181".into(),
            nome: "Padaria Pao Quente LTDA".into(),
            inscricao_municipal: "445566".into(),
            email: "contato@paoquente.example".into(),
            telefone: "11988887777".into(),
            endereco: Some(Endereco {
                logradouro: "Rua das Flores".into(),
                numero: "100".into(),
                complemento: "Loja 2".into(),
                bairro: "Centro".into(),
                cmun: "3550308".into(),
                cep: "01001000".into(),
                municipio: "São Paulo".into(),
                uf: "SP".into(),
                ..Endereco::default()
            }),
            ..Cliente::default()
        },
        Cliente {
            apelido: "maria".into(),
            documento: "52998224725".into(),
            nome: "Maria de Ensaio".into(),
            email: "maria@exemplo.example".into(),
            ..Cliente::default()
        },
        Cliente {
            apelido: "acme".into(),
            nome: "Acme Imports Inc".into(),
            nif: "US-998877".into(),
            email: "compras@acme.example".into(),
            endereco: Some(Endereco {
                logradouro: "Example Street".into(),
                numero: "100".into(),
                pais: "US".into(),
                cod_postal: "10001".into(),
                cidade: "New York".into(),
                estado: "NY".into(),
                ..Endereco::default()
            }),
            ..Cliente::default()
        },
        Cliente {
            apelido: "mercado".into(),
            documento: "11222333000181".into(),
            nome: "Mercado Bom Preco LTDA".into(),
            inscricao_estadual: "111111111111".into(),
            indicador_ie: Some(1),
            email: "compras@bompreco.example".into(),
            endereco: Some(Endereco {
                logradouro: "Avenida Paulista".into(),
                numero: "1000".into(),
                bairro: "Bela Vista".into(),
                cmun: "3550308".into(),
                cep: "01310100".into(),
                municipio: "São Paulo".into(),
                uf: "SP".into(),
                ..Endereco::default()
            }),
            ..Cliente::default()
        },
    ]
}

/// Os servicos de ensaio.
fn servicos_de_ensaio() -> Vec<Servico> {
    vec![
        Servico {
            codigo: "consulta".into(),
            descricao: "Consulta de rotina".into(),
            ctribnac: "040101".into(),
            aliquota: "2.5".into(),
            ..Servico::default()
        },
        Servico {
            codigo: "revisao".into(),
            descricao: "Revisão geral do equipamento".into(),
            ctribnac: "140101".into(),
            valor: "450.00".into(),
            ..Servico::default()
        },
        Servico {
            codigo: "suporte".into(),
            descricao: "Suporte técnico mensal em informática".into(),
            ctribnac: "010301".into(),
            ibscbs: Some(IbsCbsDoServico {
                cind_op: "100301".into(),
                cst: "000".into(),
                cclass_trib: "000001".into(),
            }),
            ..Servico::default()
        },
    ]
}

/// Semeia a pasta de notas da configuracao com os cadastros de ensaio, pelo `Conjunto::gravar` da aplicacao. Cadastros que
/// ja existem ficam como estao (nada e' semeado por cima).
///
/// # Errors
///
/// A frase de quem nao pode gravar: sem pasta de notas, ou a gravacao recusada.
pub fn semear_cadastros(
    config: &Config,
    roteiro: RoteiroCadastros,
) -> Result<CadastrosDoEnsaio, String> {
    let mut feitos = CadastrosDoEnsaio::default();
    if roteiro == RoteiroCadastros::Vazio {
        return Ok(feitos);
    }
    let cadastros = Cadastros::abrir(config.notas.pasta.trim()).map_err(|e| e.mensagem())?;
    let clientes = cadastros.clientes();
    if clientes.listar("").map_err(|e| e.mensagem())?.is_empty() {
        for c in clientes_de_ensaio() {
            clientes.gravar(c, Modo::Criar).map_err(|e| e.mensagem())?;
            feitos.clientes += 1;
        }
    }
    let servicos = cadastros.servicos();
    if servicos.listar("").map_err(|e| e.mensagem())?.is_empty() {
        for s in servicos_de_ensaio() {
            servicos.gravar(s, Modo::Criar).map_err(|e| e.mensagem())?;
            feitos.servicos += 1;
        }
    }
    Ok(feitos)
}

#[cfg(test)]
mod testes {
    use rustnf_app::cadastros::referencias::resolver_nfse;
    use serde_json::json;

    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    fn config(pasta: &PastaTemporaria) -> Config {
        let mut c = Config::default();
        c.notas.pasta = pasta.caminho().to_string_lossy().into_owned();
        c
    }

    #[test]
    fn semeia_pela_aplicacao_e_a_aplicacao_resolve() {
        let pasta = PastaTemporaria::nova("demo-cadastros");
        let c = config(&pasta);
        let n = semear_cadastros(&c, RoteiroCadastros::Normal).unwrap();
        assert_eq!(
            n,
            CadastrosDoEnsaio {
                clientes: 4,
                servicos: 3
            }
        );
        let cad = Cadastros::abrir(pasta.caminho()).unwrap();
        // os quatro tipos de cliente que o ensaio promete
        let padaria = cad.clientes().resolver("padaria").unwrap();
        assert!(padaria
            .endereco
            .as_ref()
            .is_some_and(|e| !e.cmun.is_empty()));
        assert_eq!(
            cad.clientes().resolver("maria").unwrap().documento.len(),
            11
        );
        assert!(cad.clientes().resolver("acme").unwrap().e_do_exterior());
        assert_eq!(
            cad.clientes().resolver("mercado").unwrap().indicador_ie,
            Some(1)
        );
        // os tres tipos de servico
        assert!(!cad
            .servicos()
            .resolver("consulta")
            .unwrap()
            .aliquota
            .is_empty());
        assert!(!cad.servicos().resolver("revisao").unwrap().valor.is_empty());
        assert!(cad.servicos().resolver("suporte").unwrap().ibscbs.is_some());
        // o pedido por referencia resolve os dois
        let mut pedido = json!({"cliente": "padaria", "servico": "consulta"});
        resolver_nfse(&mut pedido, Some(pasta.caminho()), &config_emitente()).unwrap();
        assert_eq!(pedido["tomador"]["nome"], "Padaria Pao Quente LTDA");
    }

    fn config_emitente() -> rustnf_app::config::Emitente {
        rustnf_app::config::Emitente::default()
    }

    #[test]
    fn nao_semeia_por_cima_e_vazio_nao_semeia() {
        let pasta = PastaTemporaria::nova("demo-cadastros-2");
        let c = config(&pasta);
        assert_eq!(
            semear_cadastros(&c, RoteiroCadastros::Vazio).unwrap(),
            CadastrosDoEnsaio::default()
        );
        assert!(!pasta.caminho().join("cadastros").exists());
        semear_cadastros(&c, RoteiroCadastros::Normal).unwrap();
        assert_eq!(
            semear_cadastros(&c, RoteiroCadastros::Normal).unwrap(),
            CadastrosDoEnsaio::default()
        );
        assert!(semear_cadastros(&Config::default(), RoteiroCadastros::Normal).is_err());
        assert_eq!(
            roteiro_cadastros_do_nome("vazio"),
            Some(RoteiroCadastros::Vazio)
        );
        assert_eq!(roteiro_cadastros_do_nome("x"), None);
    }
}
