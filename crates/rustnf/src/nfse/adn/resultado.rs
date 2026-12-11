// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a distribuicao devolve: o desfecho em palavras e os documentos.

use chrono::{DateTime, Utc};

use super::super::leitura::Mensagem;
use super::cursor::FaixaNsuAdn;
use super::documento::DocAdn;

/// O desfecho de uma chamada da distribuicao.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DesfechoAdn {
    /// `DOCUMENTOS_LOCALIZADOS`: os documentos novos estao em `documentos`.
    Localizados,
    /// Nenhum documento: E2220 (Manual dos Contribuintes), E2215 (Anexo IV) ou E2230 (um NSU so'), ou o status
    /// `NENHUM_DOCUMENTO_LOCALIZADO` sem codigo. Na distribuicao o cursor ja traz a espera de uma hora.
    NenhumDocumento {
        /// O codigo que a API deu (vazio se nao deu).
        codigo: String,
    },
    /// A API recusou a consulta (por exemplo E2243 a E2247, E999). O cursor nao mexe.
    Rejeitada {
        /// O primeiro codigo.
        codigo: String,
        /// O motivo, como a API o escreveu.
        motivo: String,
    },
    /// A API recusou o CERTIFICADO de transmissao (E2210 a E2214: invalido, revogado, cadeia, expirado, LCR). O cursor
    /// nao mexe; o conserto e' do certificado, nao da consulta.
    Certificado {
        /// O codigo.
        codigo: String,
        /// O motivo, como a API o escreveu.
        motivo: String,
    },
    /// Nenhuma chamada saiu: o cursor diz que ainda e' cedo.
    Aguarde {
        /// Instante a partir do qual se pode chamar.
        ate: DateTime<Utc>,
    },
    /// Sem resposta que sirva (rede, 5xx, HTML de proxy, corpo que nao e' o esquema, NSU torto). O cursor nao mexe e nada
    /// foi entregue: repita depois.
    Indisponivel,
}

/// O resultado de `ClienteNfse::primeiro_nsu`: o NSU (so' com o desfecho `Localizados`) e o resultado da chamada, com a
/// frase, o codigo HTTP, os erros e os alertas (sem documentos).
#[derive(Debug, Clone, PartialEq)]
pub struct PrimeiroNsuAdn {
    /// O primeiro NSU gerado na data; `None` em qualquer outro desfecho.
    pub nsu: Option<u64>,
    /// O desfecho e o resto da resposta.
    pub resultado: ResultadoAdn,
}

/// O resultado de `distribuir`, `sincronizar` e `sincronizar_gravando`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultadoAdn {
    /// O que aconteceu (na ultima chamada de rede, em `sincronizar`).
    pub desfecho: DesfechoAdn,
    /// Os documentos. Em `distribuir`: o lote como a API o mandou, em ordem de NSU. Em `sincronizar`: so' os NOVOS (o que
    /// o cursor ja cobria nao entra), de todos os lotes.
    pub documentos: Vec<DocAdn>,
    /// Frase para a tela: sem URL, sem corpo da resposta, com o que fazer.
    pub frase: String,
    /// O codigo HTTP da ultima resposta (0 se nao houve).
    pub http: u16,
    /// `Erros` da ultima resposta.
    pub erros: Vec<Mensagem>,
    /// `Alertas` da ultima resposta.
    pub alertas: Vec<Mensagem>,
    /// `TipoConsulta` da ultima resposta (vazio se nao veio): sem `cnpjConsulta`, `InscricaoCertificado`.
    pub tipo_consulta: String,
    /// Quantos lotes `sincronizar` leu (0 em `distribuir`).
    pub lotes: usize,
    /// NSU que vieram repetidos (ja cobertos pelo cursor) e por isso nao estao em `documentos`.
    pub repetidos: Vec<u64>,
    /// Faixas de NSU maiores que [`LACUNA_MAXIMA`](super::LACUNA_MAXIMA): ficaram FORA do cursor. Confira com quem usa o
    /// mesmo certificado.
    pub irrecuperaveis: Vec<FaixaNsuAdn>,
    /// `sincronizar` parou em `max_lotes` com a fila ainda andando: chame de novo.
    pub ha_mais: bool,
    /// So' para o registro (rede, o que a leitura achou de estranho...).
    pub detalhe: String,
}

impl ResultadoAdn {
    pub(super) fn novo(desfecho: DesfechoAdn, frase: impl Into<String>) -> Self {
        ResultadoAdn {
            desfecho,
            documentos: Vec::new(),
            frase: frase.into(),
            http: 0,
            erros: Vec::new(),
            alertas: Vec::new(),
            tipo_consulta: String::new(),
            lotes: 0,
            repetidos: Vec::new(),
            irrecuperaveis: Vec::new(),
            ha_mais: false,
            detalhe: String::new(),
        }
    }

    /// A API respondeu com documentos ou disse que nao ha: o cursor devolvido vale.
    #[must_use]
    pub fn ok(&self) -> bool {
        matches!(
            self.desfecho,
            DesfechoAdn::Localizados | DesfechoAdn::NenhumDocumento { .. }
        )
    }

    /// Os NSU dos documentos que nao abriram ou nao foram lidos: guarde-os e releia com `distribuir(nsu, false)`.
    #[must_use]
    pub fn crus(&self) -> Vec<u64> {
        self.documentos
            .iter()
            .filter(|d| d.e_cru())
            .map(|d| d.nsu)
            .collect()
    }
}
