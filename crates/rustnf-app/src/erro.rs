// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O erro unico das operacoes: cada variante sabe seu codigo de saida e seu codigo de envelope. O status HTTP de cada
//! uma mora no binario, que e' quem serve HTTP.

use std::fmt;

use rustnf::danfe::ErroDanfe;
use rustnf::danfse::ErroDanfse;
use rustnf::nfe::montagem::ErroMontagem;
use rustnf::nfe::sefaz::ErroSefaz;
use rustnf::nfse::leitura::ErroLeitura;
use rustnf::nfse::ErroNfse;
use rustnf::reforma::previa::ErroPrevia;

/// Por que um comando ou uma chamada nao deu certo. A mensagem e' para o usuario: nunca leva caminho de arquivo,
/// senha, chave nem XML assinado.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Erro {
    /// Opcao ou combinacao de opcoes invalida (saida 2).
    Uso(String),
    /// Entrada que nao serve: JSON invalido, arquivo ilegivel, certificado que nao abre (saida 2).
    Entrada(String),
    /// A biblioteca recusou por regra fiscal ou de leiaute; `campo` e' o caminho no XML, quando ha (saida 3).
    Recusa {
        /// Caminho do campo recusado (pode ser vazio).
        campo: String,
        /// O motivo.
        mensagem: String,
    },
    /// Falha de rede ou resposta de erro da Sefin Nacional (saida 4).
    Rede(String),
    /// A Sefin Nacional nao conhece a nota (saida 4).
    NaoEncontrada(String),
    /// Token ausente ou errado (HTTP 401).
    NaoAutorizado,
    /// O token vale, mas o perfil dele nao alcanca o que foi pedido (HTTP 403).
    SemPermissao(String),
    /// Corpo maior que o limite, em bytes (HTTP 413).
    Grande(usize),
    /// O pedido esbarra em outro com a mesma chave de idempotencia: ela esta em uso por outra chamada, ou ja foi usada
    /// com outro pedido (saida 2, HTTP 409).
    Conflito(String),
    /// Falha do proprio programa (saida 1); o detalhe nao sai daqui.
    Interno,
}

impl Erro {
    /// Codigo de saida do processo: 0 ok (nao passa por aqui), 1 o resto, 2 uso/entrada, 3 recusa de regra,
    /// 4 rede/Sefin.
    #[must_use]
    pub fn codigo_saida(&self) -> u8 {
        match self {
            Self::Uso(_)
            | Self::Entrada(_)
            | Self::NaoAutorizado
            | Self::SemPermissao(_)
            | Self::Grande(_)
            | Self::Conflito(_) => 2,
            Self::Recusa { .. } => 3,
            Self::Rede(_) | Self::NaoEncontrada(_) => 4,
            Self::Interno => 1,
        }
    }

    /// Codigo estavel do envelope `{"erro": {"codigo": ...}}`.
    #[must_use]
    pub fn codigo(&self) -> &'static str {
        match self {
            Self::Uso(_) => "uso",
            Self::Entrada(_) => "entrada_invalida",
            Self::Recusa { .. } => "recusa",
            Self::Rede(_) => "sefin",
            Self::NaoEncontrada(_) => "nao_encontrada",
            Self::NaoAutorizado => "nao_autorizado",
            Self::SemPermissao(_) => "sem_permissao",
            Self::Grande(_) => "corpo_grande",
            Self::Conflito(_) => "conflito",
            Self::Interno => "erro_interno",
        }
    }

    /// Recusa com campo.
    #[must_use]
    pub fn recusa(campo: impl Into<String>, mensagem: impl Into<String>) -> Self {
        Self::Recusa {
            campo: campo.into(),
            mensagem: mensagem.into(),
        }
    }

    /// JSON do envelope unico de erro.
    #[must_use]
    pub fn envelope(&self) -> serde_json::Value {
        let mut e = serde_json::json!({"codigo": self.codigo(), "mensagem": self.mensagem()});
        if let Self::Recusa { campo, .. } = self {
            if !campo.is_empty() {
                e["campo"] = serde_json::Value::String(campo.clone());
            }
        }
        serde_json::json!({ "erro": e })
    }

    /// Apenas a mensagem, sem o campo.
    #[must_use]
    pub fn mensagem(&self) -> String {
        match self {
            Self::Uso(m)
            | Self::Entrada(m)
            | Self::Rede(m)
            | Self::NaoEncontrada(m)
            | Self::SemPermissao(m)
            | Self::Conflito(m) => m.clone(),
            Self::Recusa { mensagem, .. } => mensagem.clone(),
            Self::NaoAutorizado => "token ausente ou invalido".into(),
            Self::Grande(limite) => format!("corpo maior que o limite de {limite} bytes"),
            Self::Interno => "falha interna do programa".into(),
        }
    }

    /// A pasta de notas nao se leu, nao gravou ou esta' presa por outro programa agora: o mesmo pedido, mais tarde, pode dar certo.
    #[must_use]
    pub fn da_pasta_agora(&self) -> bool {
        // ela vira `Entrada`, como o dado errado, e so' a frase separa os dois (o teste confere cada frase na origem)
        matches!(self, Self::Entrada(m) if m.contains("a pasta esta em uso por outro")
            || (m.contains("pasta de notas") && m.contains("nao foi possivel")))
    }

    /// O mesmo erro (mesmo codigo e saida) com `mais` acrescentado a mensagem; `NaoAutorizado`, `Grande` e `Interno`,
    /// que nao levam texto, ficam como estao.
    #[must_use]
    pub(crate) fn com_mais(self, mais: &str) -> Self {
        let junta = |m: String| format!("{m}; {mais}");
        match self {
            Self::Uso(m) => Self::Uso(junta(m)),
            Self::Entrada(m) => Self::Entrada(junta(m)),
            Self::Rede(m) => Self::Rede(junta(m)),
            Self::NaoEncontrada(m) => Self::NaoEncontrada(junta(m)),
            Self::SemPermissao(m) => Self::SemPermissao(junta(m)),
            Self::Conflito(m) => Self::Conflito(junta(m)),
            Self::Recusa { campo, mensagem } => Self::Recusa {
                campo,
                mensagem: junta(mensagem),
            },
            outro => outro,
        }
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recusa { campo, mensagem } if !campo.is_empty() => {
                write!(f, "{campo}: {mensagem}")
            }
            outro => f.write_str(&outro.mensagem()),
        }
    }
}

impl std::error::Error for Erro {}

impl From<ErroNfse> for Erro {
    fn from(e: ErroNfse) -> Self {
        Self::Recusa {
            campo: e.campo,
            mensagem: e.mensagem,
        }
    }
}

impl From<ErroPrevia> for Erro {
    fn from(e: ErroPrevia) -> Self {
        match e {
            ErroPrevia::Entrada { campo, motivo } => Self::recusa(campo, motivo),
            outro => Self::recusa("", outro.to_string()),
        }
    }
}

impl From<ErroDanfse> for Erro {
    fn from(e: ErroDanfse) -> Self {
        match e {
            ErroDanfse::Pdf(_) => Self::Interno,
            outro => Self::Entrada(outro.to_string()),
        }
    }
}

impl From<ErroMontagem> for Erro {
    fn from(e: ErroMontagem) -> Self {
        let mensagem = if e.regra.is_empty() {
            e.mensagem
        } else {
            format!("{} (rejeicao {})", e.mensagem, e.regra)
        };
        Self::recusa(e.campo, mensagem)
    }
}

impl From<ErroSefaz> for Erro {
    fn from(e: ErroSefaz) -> Self {
        Self::recusa(e.campo, e.mensagem)
    }
}

impl From<ErroDanfe> for Erro {
    fn from(e: ErroDanfe) -> Self {
        match e {
            ErroDanfe::Pdf(_) => Self::Interno,
            outro => Self::Entrada(outro.to_string()),
        }
    }
}

impl From<ErroLeitura> for Erro {
    fn from(e: ErroLeitura) -> Self {
        Self::Entrada(e.to_string())
    }
}

impl From<serde_json::Error> for Erro {
    fn from(e: serde_json::Error) -> Self {
        Self::Entrada(format!("JSON invalido: {}", sem_o_valor(&e.to_string())))
    }
}

/// A mensagem do `serde_json` sem o valor que veio no pedido: `invalid type: string "123.456.789-09", expected u32`
/// vira `invalid type: string, expected u32`. O valor pode ser um CPF ou outro dado do pedido, e a mensagem de erro
/// pode parar num log ou num proxy; o tipo, o campo e a posicao bastam para corrigir.
pub fn sem_o_valor(mensagem: &str) -> String {
    let mut saida = mensagem.to_string();
    for inicio in ["invalid type: ", "invalid value: ", "unknown variant "] {
        let Some(p) = saida.find(inicio) else {
            continue;
        };
        let de = p + inicio.len();
        let resto = &saida[de..];
        let fim = resto.find(", expected").unwrap_or(resto.len());
        let tipo = resto[..fim]
            .split(['"', '`'])
            .next()
            .unwrap_or("")
            .trim_end()
            .to_string();
        saida.replace_range(de..de + fim, &tipo);
    }
    saida.replace("unknown variant ,", "unknown variant,")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn codigos_de_saida() {
        assert_eq!(Erro::Uso("x".into()).codigo_saida(), 2);
        assert_eq!(Erro::recusa("a", "b").codigo_saida(), 3);
        assert_eq!(Erro::Rede("x".into()).codigo_saida(), 4);
        assert_eq!(Erro::Interno.codigo_saida(), 1);
    }

    /// Cada falha de pasta que passa sozinha se reconhece na frase que a origem escreve, e o dado errado nao se confunde com ela.
    #[test]
    fn a_pasta_que_falha_agora_se_distingue_do_dado_errado() {
        use crate::cadastros::{Cadastros, Cliente, Modo};
        use crate::notas::ErroNotas;
        for e in [
            ErroNotas::Bloqueada,
            ErroNotas::Pasta,
            ErroNotas::Leitura,
            ErroNotas::Gravacao,
        ] {
            assert!(Erro::from(e).da_pasta_agora(), "{e}");
        }
        for e in [ErroNotas::SerieInvalida, ErroNotas::Corrompido] {
            assert!(!Erro::from(e).da_pasta_agora(), "{e}");
        }
        assert!(!Erro::Entrada("valor: invalido".into()).da_pasta_agora());
        assert!(!Erro::Interno.da_pasta_agora());
        // um arquivo no lugar da pasta de dentro: o cadastro e a chave de idempotencia nao gravam
        let p = crate::testes_comuns::PastaTemporaria::nova("erro-da-pasta");
        for nome in ["cadastros", "idempotencia"] {
            std::fs::write(p.caminho().join(nome), b"").unwrap();
        }
        let cliente = Cliente {
            apelido: "maria".into(),
            documento: "52998224725".into(),
            nome: "Maria de Ensaio".into(),
            ..Cliente::default()
        };
        let do_cadastro = Cadastros::abrir(p.caminho())
            .and_then(|c| c.clientes().gravar(cliente, Modo::Criar))
            .unwrap_err();
        let da_chave = crate::idempotencia::Idempotencia::tomar(
            Some(p.caminho()),
            "chave-de-ensaio-1",
            "nfse",
            &serde_json::json!({}),
        )
        .expect_err("a pasta das chaves e' um arquivo");
        for e in [do_cadastro, da_chave] {
            assert!(e.da_pasta_agora(), "{e}");
        }
    }

    /// O erro de JSON diz o tipo, o campo e a posicao, nunca o valor que veio (pode ser um CPF).
    #[test]
    fn json_invalido_nao_repete_o_valor() {
        #[derive(Debug, serde::Deserialize)]
        #[allow(dead_code)]
        struct Pedido {
            numero: u32,
            #[serde(default)]
            tipo: Option<Tipo>,
        }
        #[derive(Debug, serde::Deserialize)]
        enum Tipo {
            A,
        }
        for (corpo, deve_ter) in [
            (
                r#"{"numero": "52998224725"}"#,
                "invalid type: string, expected u32",
            ),
            (
                r#"{"numero": 52998224725}"#,
                "invalid value: integer, expected u32",
            ),
            (
                r#"{"numero": 1, "tipo": "52998224725"}"#,
                "unknown variant, expected",
            ),
            (
                r#"{"numero": -52998224725}"#,
                "invalid value: integer, expected u32",
            ),
        ] {
            let e: Erro = serde_json::from_str::<Pedido>(corpo).unwrap_err().into();
            let texto = e.to_string();
            assert!(!texto.contains("52998224725"), "{corpo}: {texto}");
            assert!(texto.contains(deve_ter), "{corpo}: {texto}");
        }
        // sem valor no erro, a mensagem fica como veio
        let e: Erro = serde_json::from_str::<Pedido>("{}").unwrap_err().into();
        assert!(e.to_string().contains("missing field `numero`"), "{e}");
    }

    #[test]
    fn envelope_tem_codigo_e_mensagem() {
        let v = Erro::recusa("infDPS/serie", "serie invalida").envelope();
        assert_eq!(v["erro"]["codigo"], "recusa");
        assert_eq!(v["erro"]["campo"], "infDPS/serie");
        assert_eq!(v["erro"]["mensagem"], "serie invalida");
    }
}
