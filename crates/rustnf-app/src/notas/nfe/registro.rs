// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As linhas do indice da pasta de notas da NF-e.

use rustnf::nfe::Nfe;
use serde::{Deserialize, Serialize};

/// Situacao da NF-e (ou da faixa) na pasta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Situacao {
    /// Uso autorizado (100 ou 150).
    Autorizada,
    /// Uso denegado (110, 301, 302 ou 303): o numero esta consumido e a nota nao vale.
    Denegada,
    /// Cancelada por evento (110111).
    Cancelada,
    /// Assinada e gravada, enviada (ou a enviar) sem resultado: a SEFAZ pode ou nao ter autorizado.
    Pendente,
    /// Faixa de numeracao inutilizada (so' nas linhas de [`Inutilizacao`]).
    Inutilizada,
    /// EPEC registrado e a NF-e ainda por transmitir a SEFAZ da UF.
    Epec,
}

impl Situacao {
    /// O texto da situacao.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Autorizada => "autorizada",
            Self::Denegada => "denegada",
            Self::Cancelada => "cancelada",
            Self::Pendente => "pendente",
            Self::Inutilizada => "inutilizada",
            Self::Epec => "epec",
        }
    }

    /// A nota gastou o numero: a SEFAZ o tem na base (autorizada, denegada, cancelada, EPEC) ou pode te-lo (pendente).
    #[must_use]
    pub fn consome_numero(self) -> bool {
        !matches!(self, Self::Inutilizada)
    }
}

/// Um evento registrado da nota (o XML esta em `<chave>-<tipo>-<sequencia>-procEventoNFe.xml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventoGuardado {
    /// `tpEvento`: 110111 cancelamento, 110110 carta de correcao, 110140 EPEC.
    pub tipo: String,
    /// `nSeqEvento`.
    pub sequencia: u32,
    /// `nProt` do evento.
    pub protocolo: String,
}

/// Uma NF-e no indice (`nfe/indice.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    /// Chave de acesso, 44 posicoes.
    pub chave: String,
    /// Serie.
    pub serie: String,
    /// Numero da nota (`nNF`).
    pub numero: String,
    /// Data de emissao (`dhEmi`, `AAAA-MM-DD` e o resto).
    pub emissao: String,
    /// O total da nota, o que o cliente paga: o `vNFTot`, ou o `vNF` da nota sem ele.
    pub valor: String,
    /// `homologacao` ou `producao`.
    pub ambiente: String,
    /// Situacao.
    pub situacao: Situacao,
    /// `nProt` da autorizacao (vazio enquanto pendente).
    pub protocolo: String,
    /// `cStat` do ultimo resultado da SEFAZ (vazio sem resultado).
    pub cstat: String,
    /// CPF ou CNPJ do destinatario (vazio se nao houver).
    pub destinatario_documento: String,
    /// Nome do destinatario.
    pub destinatario_nome: String,
    /// Protocolo do EPEC como o DANFE o imprime (so' na nota em EPEC).
    pub protocolo_epec: String,
    /// Quando foi enviada pela primeira vez (segundos Unix; 0 = nao se sabe).
    pub desde: i64,
    /// Quantas consultas a retomada ja fez.
    pub tentativas: i64,
    /// Quando foi a ultima (segundos Unix).
    pub ultima: Option<i64>,
    /// Os eventos registrados.
    pub eventos: Vec<EventoGuardado>,
    /// NFC-e emitida em contingencia off-line (`tpEmis` 9): ainda precisa ser TRANSMITIDA a SEFAZ, com a mesma chave.
    #[serde(skip_serializing_if = "is_false")]
    pub offline: bool,
    /// Fim do prazo para transmitir a off-line (segundos Unix); `None` fora da off-line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prazo: Option<i64>,
    /// O que a SEFAZ recusou na ultima transmissao da off-line ou da nota em EPEC (`cStat` e motivo): a nota segue como estava
    /// ate ser corrigida; vazio = nada recusado.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub recusa: String,
    /// A NF-e em EPEC que a SEFAZ ja recusou uma vez: ate sair autorizada, pode ser recusada de novo, e a nota que o EPEC
    /// substituiu ainda nao se cancela.
    #[serde(skip_serializing_if = "is_false")]
    pub ja_recusada: bool,
    /// A SEFAZ tem esta chave com OUTRO conteudo: o XML da pasta e' o que se enviou, e nao o da nota. A pasta nao o entrega
    /// como o dela.
    #[serde(skip_serializing_if = "is_false")]
    pub outro_conteudo: bool,
    /// Na NF-e pendente: a chave do EPEC que registrou a MESMA operacao (a nota ficou sem resposta e a venda saiu em
    /// contingencia). Vazio = nao foi substituida.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub substituida_por: String,
    /// No EPEC: a chave da NF-e pendente que ele substitui. Vazio = nao substitui nenhuma.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub substitui: String,
    /// No EPEC com o prazo do registro vencido, e na nota que um EPEC substituiu na UF sem inutilizacao: quando a SEFAZ disse
    /// pela primeira vez que nao tem nada desta nota (segundos Unix). O segundo 217, uma hora depois, a tira da pasta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nao_consta_desde: Option<i64>,
    /// Na autorizada que um EPEC trocou: o EPEC ainda esta sem resposta, ou a SEFAZ ja recusou a NF-e dele. Nao se grava: a leitura do indice o acha.
    #[serde(skip)]
    pub epec_sem_resposta: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Default for Registro {
    fn default() -> Self {
        Self {
            chave: String::new(),
            serie: String::new(),
            numero: String::new(),
            emissao: String::new(),
            valor: String::new(),
            ambiente: String::new(),
            situacao: Situacao::Pendente,
            protocolo: String::new(),
            cstat: String::new(),
            destinatario_documento: String::new(),
            destinatario_nome: String::new(),
            protocolo_epec: String::new(),
            desde: 0,
            tentativas: 0,
            ultima: None,
            eventos: Vec::new(),
            offline: false,
            prazo: None,
            recusa: String::new(),
            ja_recusada: false,
            outro_conteudo: false,
            substituida_por: String::new(),
            substitui: String::new(),
            nao_consta_desde: None,
            epec_sem_resposta: false,
        }
    }
}

impl Registro {
    /// O registro de uma NF-e lida do XML, na `situacao` dada (os campos do resultado ficam vazios).
    #[must_use]
    pub fn da_nfe(n: &Nfe, situacao: Situacao) -> Self {
        let (documento, nome) = n
            .dest
            .as_ref()
            .map(|d| (d.documento.clone(), d.nome.clone()))
            .unwrap_or_default();
        Self {
            chave: n.chave.clone(),
            serie: n.ide.serie.to_string(),
            numero: n.ide.numero.to_string(),
            emissao: n
                .ide
                .emissao
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            valor: n.total.da_nota().to_string(),
            ambiente: if n.ide.ambiente == "1" {
                "producao".into()
            } else {
                "homologacao".into()
            },
            situacao,
            offline: n.ide.tipo_emissao == "9",
            destinatario_documento: documento,
            destinatario_nome: nome,
            ..Self::default()
        }
    }

    /// A SEFAZ confirmou, na ultima consulta, que nao tem esta nota (`cStat` 217, MOC 7.00, Anexo I, "NF-e nao consta na base
    /// de dados da SEFAZ").
    pub const CSTAT_NAO_CONSTA: &'static str = "217";

    /// A nota e' uma pendente cuja venda ja saiu em EPEC e que a SEFAZ nao tem: o numero dela se inutiliza (MOC 7.00,
    /// Anexo III, Manual de Contingencia, item 2.3.3). Qualquer outra pendente pode ter sido autorizada e NAO se inutiliza.
    #[must_use]
    pub fn inutilizavel_por_substituicao(&self) -> bool {
        self.situacao == Situacao::Pendente
            && !self.substituida_por.is_empty()
            && self.cstat == Self::CSTAT_NAO_CONSTA
    }

    /// A nota que a SEFAZ recusou e que sai de novo, corrigida, com a mesma chave: a NFC-e emitida sem internet e a NF-e em
    /// EPEC (a que tem outro EPEC no lugar dela nao se transmite).
    #[must_use]
    pub fn corrigivel(&self) -> bool {
        let espera = match self.situacao {
            Situacao::Pendente => self.offline,
            Situacao::Epec => self.substituida_por.is_empty(),
            Situacao::Autorizada
            | Situacao::Denegada
            | Situacao::Cancelada
            | Situacao::Inutilizada => false,
        };
        espera && !self.recusa.is_empty()
    }

    /// A SEFAZ recusou esta nota porque o numero dela esta inutilizado: corrigir nao adianta.
    #[must_use]
    pub fn recusa_de_inutilizado(&self) -> bool {
        self.recusa
            .strip_prefix("cStat ")
            .and_then(|t| t.get(..3))
            .is_some_and(crate::nfe::numero_inutilizado)
    }

    /// O `a_fazer` da nota de que a SEFAZ tem o EPEC, com a venda tambem em outro EPEC.
    pub const COM_O_CONTADOR: &'static str = "falar_com_o_contador";

    /// O que falta fazer com a nota que um EPEC substituiu: `consultar` (a retomada ainda nao confirmou o que a SEFAZ fez com
    /// ela), `inutilizar` (a SEFAZ confirmou que nao a tem), `cancelar` (a SEFAZ a autorizou e ela segue autorizada) ou
    /// [`Registro::COM_O_CONTADOR`] (a SEFAZ tem o EPEC dela). Vazio
    /// nas demais notas.
    #[must_use]
    pub fn a_fazer(&self) -> &'static str {
        match self.situacao {
            _ if self.substituida_por.is_empty() => "",
            // recusado o EPEC, esta e' a unica nota da venda: so' se cancela depois de a SEFAZ dizer que ele existe
            Situacao::Autorizada if self.epec_sem_resposta => "consultar",
            Situacao::Autorizada => "cancelar",
            Situacao::Pendente if self.inutilizavel_por_substituicao() => "inutilizar",
            Situacao::Pendente => "consultar",
            Situacao::Epec => Self::COM_O_CONTADOR,
            _ => "",
        }
    }

    /// O numero e' um inteiro (0 se o indice o trouxer torto).
    #[must_use]
    pub fn numero_inteiro(&self) -> u64 {
        self.numero.parse().unwrap_or(0)
    }
}

/// Uma faixa inutilizada (`nfe/indice.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inutilizacao {
    /// `Id` do `infInut` (43 posicoes).
    pub id: String,
    /// Serie.
    pub serie: String,
    /// Primeiro numero da faixa.
    pub inicio: u64,
    /// Ultimo numero da faixa.
    pub fim: u64,
    /// Ano do pedido, 4 digitos.
    pub ano: String,
    /// `homologacao` ou `producao`. O indice de antes nao o guardava: a leitura o tira do XML da faixa.
    #[serde(default)]
    pub ambiente: String,
    /// `nProt` da inutilizacao.
    pub protocolo: String,
    /// Sempre [`Situacao::Inutilizada`].
    pub situacao: Situacao,
}
