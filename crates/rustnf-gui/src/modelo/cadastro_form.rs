// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O formulario dos cadastros de cliente e de servico: o TEXTO de cada campo, a mascara de digitacao e a conversao para
//! o cadastro da aplicacao. A janela nao confere nada alem da mascara: quem recusa o campo e' o `normalizar` do
//! `rustnf_app::cadastros`, e o erro dele cai ao lado do campo que ele nomeia ([`erro_do_cliente`], [`erro_do_servico`]).

use std::collections::BTreeMap;

use rustnf_app::cadastros::{Cliente, Endereco, IbsCbsDoServico, Item, Servico};

use super::mascara::{
    arrumar_dinheiro, decimal_para_dinheiro, dinheiro_para_decimal, filtrar_decimal,
    filtrar_dinheiro, formatar_cep, formatar_ctribnac, formatar_documento, formatar_nbs,
    formatar_telefone, rotulo_do_municipio, so_digitos, RotuloMunicipio,
};

pub use super::cadastro_erros::{erro_do_cliente, erro_do_servico, erro_geral, ErroDeCampo};

fn cortar(texto: &str, limite: usize) -> String {
    texto.chars().take(limite).collect()
}

// ---------------------------------------------------------------------------------------------------------- cliente

/// Um campo de texto do formulario do cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CampoCliente {
    /// Nome curto com que se pede a nota.
    Apelido,
    /// CPF ou CNPJ.
    Documento,
    /// Nome ou razao social.
    Nome,
    /// Inscricao municipal.
    InscricaoMunicipal,
    /// Inscricao estadual (ou `ISENTO`).
    InscricaoEstadual,
    /// E-mail.
    Email,
    /// Telefone.
    Telefone,
    /// CEP.
    Cep,
    /// Logradouro.
    Logradouro,
    /// Numero.
    Numero,
    /// Complemento.
    Complemento,
    /// Bairro.
    Bairro,
    /// Codigo IBGE do municipio.
    Municipio,
    /// NIF (cliente do exterior).
    Nif,
    /// Pais (cliente do exterior).
    Pais,
    /// Codigo postal (cliente do exterior).
    CodPostal,
    /// Cidade (cliente do exterior).
    Cidade,
    /// Estado ou provincia (cliente do exterior).
    Estado,
}

impl CampoCliente {
    /// Todos os campos.
    pub const TODOS: [CampoCliente; 18] = [
        Self::Apelido,
        Self::Documento,
        Self::Nome,
        Self::InscricaoMunicipal,
        Self::InscricaoEstadual,
        Self::Email,
        Self::Telefone,
        Self::Cep,
        Self::Logradouro,
        Self::Numero,
        Self::Complemento,
        Self::Bairro,
        Self::Municipio,
        Self::Nif,
        Self::Pais,
        Self::CodPostal,
        Self::Cidade,
        Self::Estado,
    ];

    /// O rotulo do campo.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Apelido => "Apelido",
            Self::Documento => "CPF ou CNPJ",
            Self::Nome => "Nome ou razão social",
            Self::InscricaoMunicipal => "Inscrição municipal",
            Self::InscricaoEstadual => "Inscrição estadual",
            Self::Email => "E-mail",
            Self::Telefone => "Telefone",
            Self::Cep => "CEP",
            Self::Logradouro => "Logradouro",
            Self::Numero => "Número",
            Self::Complemento => "Complemento",
            Self::Bairro => "Bairro",
            Self::Municipio => "Município (código IBGE)",
            Self::Nif => "NIF",
            Self::Pais => "País (sigla de 2 letras)",
            Self::CodPostal => "Código postal",
            Self::Cidade => "Cidade",
            Self::Estado => "Estado ou província",
        }
    }

    /// A dica do campo vazio.
    #[must_use]
    pub fn dica(self) -> &'static str {
        match self {
            Self::Apelido => "Ex.: padaria",
            Self::Documento => "CPF ou CNPJ",
            Self::Nome => "Nome ou razão social",
            Self::InscricaoMunicipal | Self::Complemento => "Opcional",
            Self::InscricaoEstadual => "Só os números, ou ISENTO",
            Self::Email => "nome@exemplo.com.br",
            Self::Telefone => "(11) 98888-7777",
            Self::Cep => "00000-000",
            Self::Logradouro => "Rua, avenida...",
            Self::Numero => "S/N se não houver",
            Self::Bairro => "Bairro",
            Self::Municipio => "Ex.: 3550308",
            Self::Nif => "Número de identificação fiscal",
            Self::Pais => "Ex.: US",
            Self::CodPostal => "Ex.: 10001",
            Self::Cidade => "Cidade",
            Self::Estado => "Estado ou província",
        }
    }

    /// O texto como a tela o mostra depois de digitado (a mascara de cada campo).
    #[must_use]
    pub fn normalizar(self, texto: &str) -> String {
        match self {
            Self::Apelido => cortar(texto, 60),
            Self::Documento => formatar_documento(texto),
            Self::Nome => cortar(texto, 150),
            Self::InscricaoMunicipal => cortar(texto, 15),
            Self::InscricaoEstadual => texto
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|c| c.to_ascii_uppercase())
                .take(14)
                .collect(),
            Self::Email => cortar(texto, 80),
            Self::Telefone => formatar_telefone(texto),
            Self::Cep => formatar_cep(texto),
            Self::Logradouro => cortar(texto, 125),
            Self::Numero | Self::Bairro | Self::Cidade | Self::Estado => cortar(texto, 60),
            Self::Complemento => cortar(texto, 156),
            Self::Municipio => so_digitos(texto, 7),
            Self::Nif => cortar(texto, 40),
            Self::Pais => texto
                .chars()
                .filter(char::is_ascii_alphabetic)
                .map(|c| c.to_ascii_uppercase())
                .take(2)
                .collect(),
            Self::CodPostal => cortar(texto, 20),
        }
    }

    /// O campo da tela que o nome do campo da aplicacao (`documento`, `endereco.cep`, ...) designa.
    #[must_use]
    pub fn do_nome_da_aplicacao(nome: &str) -> Option<Self> {
        Some(match nome {
            "apelido" => Self::Apelido,
            "documento" => Self::Documento,
            "nome" => Self::Nome,
            "inscricao_municipal" => Self::InscricaoMunicipal,
            // o indicador mora ao lado da inscricao estadual
            "inscricao_estadual" | "indicador_ie" => Self::InscricaoEstadual,
            "email" => Self::Email,
            "telefone" => Self::Telefone,
            "nif" | "sem_nif" => Self::Nif,
            "endereco.cep" => Self::Cep,
            "endereco.logradouro" => Self::Logradouro,
            "endereco.numero" => Self::Numero,
            "endereco.complemento" => Self::Complemento,
            "endereco.bairro" => Self::Bairro,
            // a UF e o nome saem do codigo: o erro de um deles e' do campo do municipio
            "endereco.cmun" | "endereco.uf" | "endereco.municipio" => Self::Municipio,
            "endereco.pais" => Self::Pais,
            "endereco.cod_postal" => Self::CodPostal,
            "endereco.cidade" => Self::Cidade,
            "endereco.estado" => Self::Estado,
            _ => return None,
        })
    }
}

/// O formulario de um cliente.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormCliente {
    textos: BTreeMap<CampoCliente, String>,
    /// O cliente e' do exterior: NIF no lugar do CPF/CNPJ e endereco de la.
    pub exterior: bool,
    /// `indIEDest`: 1 contribuinte, 2 isento, 9 nao contribuinte; `None` = o programa decide pela inscricao.
    pub indicador_ie: Option<u8>,
    /// Motivo de nao ter NIF (0, 1 ou 2), so' no cliente do exterior sem NIF.
    pub sem_nif: Option<u8>,
    municipio: String,
    uf: String,
}

impl FormCliente {
    /// Formulario vazio.
    #[must_use]
    pub fn novo() -> Self {
        Self::default()
    }

    /// O formulario de um cliente do cadastro: cada texto ja com a mascara da tela.
    #[must_use]
    pub fn do_cliente(c: &Cliente) -> Self {
        let mut f = Self {
            exterior: c.e_do_exterior(),
            indicador_ie: c.indicador_ie,
            sem_nif: c.sem_nif,
            ..Self::default()
        };
        let mut poe = |campo: CampoCliente, texto: &str| {
            f.textos.insert(campo, campo.normalizar(texto));
        };
        poe(CampoCliente::Apelido, &c.apelido);
        poe(CampoCliente::Documento, &c.documento);
        poe(CampoCliente::Nome, &c.nome);
        poe(CampoCliente::InscricaoMunicipal, &c.inscricao_municipal);
        poe(CampoCliente::InscricaoEstadual, &c.inscricao_estadual);
        poe(CampoCliente::Email, &c.email);
        // o telefone com codigo do pais (12 a 14 digitos) nao cabe na mascara: cortado, virava outro numero ao guardar
        let com_o_pais = c.telefone.chars().filter(char::is_ascii_digit).count() > 11;
        if !com_o_pais {
            poe(CampoCliente::Telefone, &c.telefone);
        }
        poe(CampoCliente::Nif, &c.nif);
        if let Some(e) = &c.endereco {
            poe(CampoCliente::Cep, &e.cep);
            poe(CampoCliente::Logradouro, &e.logradouro);
            poe(CampoCliente::Numero, &e.numero);
            poe(CampoCliente::Complemento, &e.complemento);
            poe(CampoCliente::Bairro, &e.bairro);
            poe(CampoCliente::Municipio, &e.cmun);
            poe(CampoCliente::Pais, &e.pais);
            poe(CampoCliente::CodPostal, &e.cod_postal);
            poe(CampoCliente::Cidade, &e.cidade);
            poe(CampoCliente::Estado, &e.estado);
            f.municipio.clone_from(&e.municipio);
            f.uf.clone_from(&e.uf);
        }
        if com_o_pais {
            f.textos.insert(CampoCliente::Telefone, c.telefone.clone());
        }
        f
    }

    /// O texto de um campo.
    #[must_use]
    pub fn texto(&self, campo: CampoCliente) -> String {
        self.textos.get(&campo).cloned().unwrap_or_default()
    }

    /// Guarda o texto digitado, ja com a mascara, e o devolve (a tela troca o que mostra se for diferente). Com o codigo do
    /// municipio completo e achado na tabela, o nome e a UF dele vem junto para o cadastro.
    pub fn definir(&mut self, campo: CampoCliente, texto: &str) -> String {
        let normal = campo.normalizar(texto);
        if campo == CampoCliente::Municipio {
            match rotulo_do_municipio(&normal) {
                RotuloMunicipio::Encontrado { nome, uf } => {
                    self.municipio = nome;
                    self.uf = uf;
                }
                _ => {
                    self.municipio.clear();
                    self.uf.clear();
                }
            }
        }
        self.textos.insert(campo, normal.clone());
        normal
    }

    /// Nada foi preenchido.
    #[must_use]
    pub fn vazio(&self) -> bool {
        self.textos.values().all(|t| t.trim().is_empty())
            && !self.exterior
            && self.indicador_ie.is_none()
            && self.sem_nif.is_none()
    }

    /// O cliente que o formulario descreve, ainda sem conferir (quem confere e' o cadastro).
    #[must_use]
    pub fn para_cliente(&self) -> Cliente {
        let t = |c: CampoCliente| self.texto(c).trim().to_string();
        let exterior = self.exterior;
        let nif = if exterior {
            t(CampoCliente::Nif)
        } else {
            String::new()
        };
        let endereco = if exterior {
            Endereco {
                logradouro: t(CampoCliente::Logradouro),
                numero: t(CampoCliente::Numero),
                bairro: t(CampoCliente::Bairro),
                complemento: t(CampoCliente::Complemento),
                pais: t(CampoCliente::Pais),
                cod_postal: t(CampoCliente::CodPostal),
                cidade: t(CampoCliente::Cidade),
                estado: t(CampoCliente::Estado),
                ..Endereco::default()
            }
        } else {
            Endereco {
                logradouro: t(CampoCliente::Logradouro),
                numero: t(CampoCliente::Numero),
                bairro: t(CampoCliente::Bairro),
                complemento: t(CampoCliente::Complemento),
                cep: t(CampoCliente::Cep),
                cmun: t(CampoCliente::Municipio),
                municipio: self.municipio.clone(),
                uf: self.uf.clone(),
                ..Endereco::default()
            }
        };
        Cliente {
            apelido: t(CampoCliente::Apelido),
            documento: if exterior {
                String::new()
            } else {
                t(CampoCliente::Documento)
            },
            nome: t(CampoCliente::Nome),
            inscricao_municipal: t(CampoCliente::InscricaoMunicipal),
            inscricao_estadual: if exterior {
                String::new()
            } else {
                t(CampoCliente::InscricaoEstadual)
            },
            indicador_ie: if exterior { None } else { self.indicador_ie },
            sem_nif: if exterior && nif.is_empty() {
                self.sem_nif
            } else {
                None
            },
            nif,
            endereco: Some(endereco),
            email: t(CampoCliente::Email),
            telefone: t(CampoCliente::Telefone),
        }
    }

    /// A conferencia de UM campo, isolado dos outros: o `normalizar` do cadastro roda sobre um cliente neutro que so' tem
    /// o campo digitado. Devolve a frase do erro dele, ou nada. Serve para mostrar o erro ao sair do campo, sem que o erro
    /// de outro campo ainda vazio apareca no lugar.
    #[must_use]
    pub fn conferir_campo(&self, campo: CampoCliente) -> Option<String> {
        if self.texto(campo).trim().is_empty() && campo != CampoCliente::Documento {
            return None;
        }
        let mut sonda = Self::neutro();
        sonda.exterior = self.exterior;
        if self.exterior {
            sonda.sem_nif = Some(0);
        }
        sonda.textos.insert(campo, self.texto(campo));
        if campo == CampoCliente::Municipio {
            sonda.municipio.clone_from(&self.municipio);
            sonda.uf.clone_from(&self.uf);
        }
        let mut c = sonda.para_cliente();
        let Err(erro) = c.normalizar() else {
            return self.aviso_da_ie(campo);
        };
        let e = erro_do_cliente(&erro);
        (e.campo == Some(campo)).then_some(e.texto)
    }

    /// A inscricao que passa no cadastro mas nao confere com a regra da UF do municipio escolhido: aviso que nao
    /// impede salvar (a SEFAZ recusa a NF-e com ela).
    fn aviso_da_ie(&self, campo: CampoCliente) -> Option<String> {
        if campo != CampoCliente::InscricaoEstadual || self.exterior {
            return None;
        }
        super::nfe_config::aviso_da_ie(&self.texto(campo), &self.uf)
    }

    /// Um formulario em que nada erra: serve de base para conferir um campo so'.
    fn neutro() -> Self {
        let mut f = Self::default();
        f.textos.insert(CampoCliente::Apelido, "x".into());
        f.textos.insert(CampoCliente::Nome, "x".into());
        f.textos
            .insert(CampoCliente::Documento, "52998224725".into());
        f
    }
}

/// O apelido que a tela sugere para um nome: as primeiras palavras, sem a forma juridica (`LTDA`, `ME`, `S/A`...).
/// Vazio se o nome nao der nada.
#[must_use]
pub fn apelido_sugerido(nome: &str) -> String {
    const SUFIXOS: [&str; 9] = [
        "ltda", "me", "epp", "eireli", "mei", "sa", "s/a", "s.a.", "ltda.",
    ];
    let mut palavras: Vec<&str> = Vec::new();
    for p in nome.split_whitespace() {
        let baixa = p.to_lowercase();
        if SUFIXOS.contains(&baixa.as_str()) || baixa == "-" {
            continue;
        }
        palavras.push(p);
        if palavras.len() == 3 {
            break;
        }
    }
    // o apelido nao termina em "de", "da", "e"...: sobra de corte no meio do nome
    while palavras.last().is_some_and(|p| {
        matches!(
            p.to_lowercase().as_str(),
            "de" | "da" | "do" | "das" | "dos" | "e" | "a" | "o" | "para" | "com"
        )
    }) {
        palavras.pop();
    }
    let junto = palavras.join(" ");
    let limpo: String = junto
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .collect();
    cortar(limpo.trim(), 40).trim().to_string()
}

// ---------------------------------------------------------------------------------------------------------- servico

/// Um campo de texto do formulario do servico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CampoServico {
    /// O codigo com que se pede a nota.
    Codigo,
    /// Descricao do servico.
    Descricao,
    /// Codigo de tributacao nacional.
    Ctribnac,
    /// NBS.
    Nbs,
    /// Indicador da operacao (IBS/CBS).
    CindOp,
    /// Classificacao tributaria (IBS/CBS).
    ClassTrib,
    /// Codigo de tributacao municipal.
    CtribMun,
    /// Aliquota do ISS.
    Aliquota,
    /// Valor padrao.
    Valor,
}

impl CampoServico {
    /// Todos os campos.
    pub const TODOS: [CampoServico; 9] = [
        Self::Codigo,
        Self::Descricao,
        Self::Ctribnac,
        Self::Nbs,
        Self::CindOp,
        Self::ClassTrib,
        Self::CtribMun,
        Self::Aliquota,
        Self::Valor,
    ];

    /// O rotulo do campo.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Codigo => "Código",
            Self::Descricao => "Descrição do serviço",
            Self::Ctribnac => "Código de tributação nacional",
            Self::Nbs => "NBS",
            Self::CindOp => "Indicador da operação (cIndOp)",
            Self::ClassTrib => "Classificação tributária (cClassTrib)",
            Self::CtribMun => "Código de tributação municipal",
            Self::Aliquota => "Alíquota do ISS (%)",
            Self::Valor => "Valor padrão (R$)",
        }
    }

    /// A dica do campo vazio.
    #[must_use]
    pub fn dica(self) -> &'static str {
        match self {
            Self::Codigo => "Ex.: consulta",
            Self::Descricao => "O que foi feito",
            Self::Ctribnac => "00.00.00",
            Self::Nbs => "0.0000.00.00",
            Self::CindOp | Self::ClassTrib => "6 dígitos",
            Self::CtribMun => "Opcional",
            Self::Aliquota => "Ex.: 2,5",
            Self::Valor => "0,00",
        }
    }

    /// O texto como a tela o mostra depois de digitado.
    #[must_use]
    pub fn normalizar(self, texto: &str) -> String {
        match self {
            Self::Codigo => cortar(texto, 60),
            Self::Descricao => cortar(texto, 2000),
            Self::Ctribnac => formatar_ctribnac(texto),
            Self::Nbs => formatar_nbs(texto),
            Self::CindOp | Self::ClassTrib => so_digitos(texto, 6),
            Self::CtribMun => cortar(texto, 20),
            Self::Aliquota => filtrar_decimal(texto),
            Self::Valor => filtrar_dinheiro(texto),
        }
    }

    /// O campo da tela que o nome do campo da aplicacao designa.
    #[must_use]
    pub fn do_nome_da_aplicacao(nome: &str) -> Option<Self> {
        Some(match nome {
            "codigo" => Self::Codigo,
            "descricao" => Self::Descricao,
            "ctribnac" => Self::Ctribnac,
            "cnbs" => Self::Nbs,
            "ctribmun" => Self::CtribMun,
            "aliquota" => Self::Aliquota,
            "valor" => Self::Valor,
            "ibscbs.cind_op" => Self::CindOp,
            // o CST sai da classificacao: o erro dele e' do campo dela
            "ibscbs.cclass_trib" | "ibscbs.cst" => Self::ClassTrib,
            _ => return None,
        })
    }
}

/// O formulario de um servico.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormServico {
    textos: BTreeMap<CampoServico, String>,
}

impl FormServico {
    /// Formulario vazio.
    #[must_use]
    pub fn novo() -> Self {
        Self::default()
    }

    /// O formulario de um servico do cadastro.
    #[must_use]
    pub fn do_servico(s: &Servico) -> Self {
        let mut f = Self::default();
        let mut poe = |campo: CampoServico, texto: &str| {
            f.textos.insert(campo, campo.normalizar(texto));
        };
        poe(CampoServico::Codigo, &s.codigo);
        poe(CampoServico::Descricao, &s.descricao);
        poe(CampoServico::Ctribnac, &s.ctribnac);
        poe(CampoServico::Nbs, &s.cnbs);
        poe(CampoServico::CtribMun, &s.ctribmun);
        poe(CampoServico::Aliquota, &s.aliquota.replace('.', ","));
        if !s.valor.is_empty() {
            poe(
                CampoServico::Valor,
                &arrumar_dinheiro(&decimal_para_dinheiro(&s.valor)),
            );
        }
        if let Some(g) = &s.ibscbs {
            poe(CampoServico::CindOp, &g.cind_op);
            poe(CampoServico::ClassTrib, &g.cclass_trib);
        }
        f
    }

    /// O texto de um campo.
    #[must_use]
    pub fn texto(&self, campo: CampoServico) -> String {
        self.textos.get(&campo).cloned().unwrap_or_default()
    }

    /// Guarda o texto digitado, ja com a mascara, e o devolve.
    pub fn definir(&mut self, campo: CampoServico, texto: &str) -> String {
        let normal = campo.normalizar(texto);
        self.textos.insert(campo, normal.clone());
        normal
    }

    /// Nada foi preenchido.
    #[must_use]
    pub fn vazio(&self) -> bool {
        self.textos.values().all(|t| t.trim().is_empty())
    }

    /// O servico que o formulario descreve, ainda sem conferir. O CST do IBS/CBS sai da classificacao (os 3 primeiros
    /// digitos), como na Nova nota.
    #[must_use]
    pub fn para_servico(&self) -> Servico {
        let t = |c: CampoServico| self.texto(c).trim().to_string();
        let (cind_op, cclass_trib) = (t(CampoServico::CindOp), t(CampoServico::ClassTrib));
        let cst = cclass_trib.chars().take(3).collect::<String>();
        let ibscbs = (!cind_op.is_empty() || !cclass_trib.is_empty()).then_some(IbsCbsDoServico {
            cind_op,
            cst: if cclass_trib.len() == 6 {
                cst
            } else {
                String::new()
            },
            cclass_trib,
        });
        let valor = t(CampoServico::Valor);
        Servico {
            codigo: t(CampoServico::Codigo),
            descricao: t(CampoServico::Descricao),
            ctribnac: t(CampoServico::Ctribnac),
            cnbs: t(CampoServico::Nbs),
            ctribmun: t(CampoServico::CtribMun),
            aliquota: t(CampoServico::Aliquota),
            ibscbs,
            // o valor em dinheiro (`1.234,56`) vira o decimal do cadastro (`1234.56`); texto sem digito segue para o cadastro
            // recusar
            valor: dinheiro_para_decimal(&valor).unwrap_or(valor),
        }
    }

    /// A conferencia de UM campo, isolada dos outros (veja [`FormCliente::conferir_campo`]).
    #[must_use]
    pub fn conferir_campo(&self, campo: CampoServico) -> Option<String> {
        if self.texto(campo).trim().is_empty() {
            return None;
        }
        let mut sonda = Self::default();
        for (c, t) in [
            (CampoServico::Codigo, "x"),
            (CampoServico::Descricao, "x"),
            (CampoServico::Ctribnac, "040101"),
        ] {
            sonda.textos.insert(c, t.into());
        }
        sonda.textos.insert(campo, self.texto(campo));
        let mut s = sonda.para_servico();
        let erro = s.normalizar().err()?;
        let e = erro_do_servico(&erro);
        (e.campo == Some(campo)).then_some(e.texto)
    }
}

#[cfg(test)]
#[path = "cadastro_form_testes.rs"]
mod testes;
