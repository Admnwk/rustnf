// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As linhas das listas de clientes e de servicos, e as frases de contagem. A lista mostra o documento MASCARADO
//! (`rustnf_app::cadastros::mascarar`): o documento inteiro so' aparece no formulario de edicao, onde a pessoa o conferiu
//! ao digitar. Plural certo, valor com milhar e virgula.

use rustnf_app::cadastros::{mascarar, Cliente, Importacao, Servico};

use super::mascara::{
    decimal_para_dinheiro, formatar_ctribnac, rotulo_do_municipio, RotuloMunicipio,
};
use super::nfe_resultados::contagem;

/// Uma linha da lista de clientes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDeCliente {
    /// O apelido: o que se fala ao assistente.
    pub apelido: String,
    /// O nome ou a razao social.
    pub nome: String,
    /// O documento mascarado; `Do exterior` para quem nao tem CPF nem CNPJ.
    pub documento: String,
    /// Municipio e UF (ou cidade e pais, no exterior); vazio se o cadastro nao tem endereco.
    pub local: String,
    /// O e-mail; vazio se nao tem.
    pub email: String,
}

/// A linha de um cliente.
#[must_use]
pub fn linha_do_cliente(c: &Cliente) -> LinhaDeCliente {
    let documento = if c.e_do_exterior() {
        "Do exterior".to_string()
    } else {
        mascarar(&c.documento)
    };
    let local = c.endereco.as_ref().map_or_else(String::new, |e| {
        if c.e_do_exterior() {
            [e.cidade.as_str(), e.pais.as_str()]
                .iter()
                .filter(|t| !t.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        } else if !e.municipio.is_empty() {
            if e.uf.is_empty() {
                e.municipio.clone()
            } else {
                format!("{} - {}", e.municipio, e.uf)
            }
        } else {
            match rotulo_do_municipio(&e.cmun) {
                RotuloMunicipio::Encontrado { nome, uf } => format!("{nome} - {uf}"),
                _ => String::new(),
            }
        }
    });
    LinhaDeCliente {
        apelido: c.apelido.clone(),
        nome: c.nome.clone(),
        documento,
        local,
        email: c.email.clone(),
    }
}

/// Uma linha da lista de servicos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDeServico {
    /// O codigo: o que se fala ao assistente.
    pub codigo: String,
    /// A descricao.
    pub descricao: String,
    /// O codigo de tributacao nacional, com mascara (`04.01.01`).
    pub ctribnac: String,
    /// O valor padrao (`R$ 1.234,50`); vazio se nao tem.
    pub valor: String,
}

/// A linha de um servico.
#[must_use]
pub fn linha_do_servico(s: &Servico) -> LinhaDeServico {
    LinhaDeServico {
        codigo: s.codigo.clone(),
        descricao: s.descricao.clone(),
        ctribnac: formatar_ctribnac(&s.ctribnac),
        valor: if s.valor.is_empty() {
            String::new()
        } else {
            format!("R$ {}", decimal_para_dinheiro(&s.valor))
        },
    }
}

/// "1 cliente" / "12 clientes".
#[must_use]
pub fn clientes(n: usize) -> String {
    contagem(n, "cliente", "clientes")
}

/// "1 serviço" / "12 serviços".
#[must_use]
pub fn servicos(n: usize) -> String {
    contagem(n, "serviço", "serviços")
}

/// O que uma importacao fez (ou faria), em palavras: `12 clientes novos, 3 trocados`.
#[must_use]
pub fn importacao_em_palavras(i: Importacao, de_clientes: bool) -> String {
    let (um, varios) = if de_clientes {
        ("cliente novo", "clientes novos")
    } else {
        ("serviço novo", "serviços novos")
    };
    let mut partes = Vec::new();
    if i.criados > 0 {
        partes.push(contagem(i.criados, um, varios));
    }
    if i.substituidos > 0 {
        partes.push(contagem(i.substituidos, "trocado", "trocados"));
    }
    if partes.is_empty() {
        "Nenhum cadastro para importar".to_string()
    } else {
        partes.join(", ")
    }
}

#[cfg(test)]
mod testes {
    use rustnf_app::cadastros::Endereco;

    use super::*;

    fn cliente() -> Cliente {
        Cliente {
            apelido: "padaria".into(),
            documento: "11222333000181".into(),
            nome: "Padaria Exemplo LTDA".into(),
            email: "contato@exemplo.com.br".into(),
            endereco: Some(Endereco {
                cmun: "3550308".into(),
                ..Endereco::default()
            }),
            ..Cliente::default()
        }
    }

    #[test]
    fn a_linha_do_cliente_mascara_o_documento_e_diz_o_local() {
        let l = linha_do_cliente(&cliente());
        assert_eq!(l.documento, "11.***.***/****-81");
        assert!(!l.documento.contains("222"), "{}", l.documento);
        assert_eq!(l.local, "São Paulo - SP");
        assert_eq!(l.email, "contato@exemplo.com.br");
        let cpf = Cliente {
            documento: "52998224725".into(),
            ..cliente()
        };
        assert_eq!(linha_do_cliente(&cpf).documento, "529.***.***-25");
        // com o nome e a UF no cadastro, valem eles
        let mut c = cliente();
        c.endereco = Some(Endereco {
            municipio: "Campinas".into(),
            uf: "SP".into(),
            ..Endereco::default()
        });
        assert_eq!(linha_do_cliente(&c).local, "Campinas - SP");
        // sem endereco, sem local
        c.endereco = None;
        assert_eq!(linha_do_cliente(&c).local, "");
    }

    #[test]
    fn o_cliente_do_exterior_nao_mostra_nif_na_lista() {
        let c = Cliente {
            apelido: "acme".into(),
            nome: "Acme Inc".into(),
            nif: "US-123456".into(),
            endereco: Some(Endereco {
                cidade: "New York".into(),
                pais: "US".into(),
                ..Endereco::default()
            }),
            ..Cliente::default()
        };
        let l = linha_do_cliente(&c);
        assert_eq!(l.documento, "Do exterior");
        assert_eq!(l.local, "New York, US");
        assert!(!format!("{l:?}").contains("123456"));
    }

    #[test]
    fn a_linha_do_servico_tem_mascara_e_valor_com_milhar() {
        let s = Servico {
            codigo: "consulta".into(),
            descricao: "Consulta de rotina".into(),
            ctribnac: "040101".into(),
            valor: "1234.50".into(),
            ..Servico::default()
        };
        let l = linha_do_servico(&s);
        assert_eq!(l.ctribnac, "04.01.01");
        assert_eq!(l.valor, "R$ 1.234,50");
        let sem_valor = Servico {
            valor: String::new(),
            ..s
        };
        assert_eq!(linha_do_servico(&sem_valor).valor, "");
    }

    #[test]
    fn plural_certo_e_sem_parenteses() {
        assert_eq!(clientes(1), "1 cliente");
        assert_eq!(clientes(0), "0 clientes");
        assert_eq!(clientes(12), "12 clientes");
        assert_eq!(servicos(1), "1 serviço");
        assert_eq!(servicos(3), "3 serviços");
        let i = |c, s| Importacao {
            criados: c,
            substituidos: s,
        };
        assert_eq!(
            importacao_em_palavras(i(12, 3), true),
            "12 clientes novos, 3 trocados"
        );
        assert_eq!(
            importacao_em_palavras(i(1, 1), true),
            "1 cliente novo, 1 trocado"
        );
        assert_eq!(importacao_em_palavras(i(2, 0), false), "2 serviços novos");
        assert_eq!(importacao_em_palavras(i(0, 1), false), "1 trocado");
        assert_eq!(
            importacao_em_palavras(i(0, 0), true),
            "Nenhum cadastro para importar"
        );
        for n in [0, 1, 2] {
            assert!(!importacao_em_palavras(i(n, n), true).contains('('));
        }
    }
}
