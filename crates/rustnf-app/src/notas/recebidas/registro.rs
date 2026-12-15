// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A linha do indice das NFS-e recebidas, o papel do titular nela e a situacao.

use rustnf::nfse::adn::{PapelTitular, TipoEventoAdn};
use rustnf::nfse::eventos::{CANCELAMENTO, SUBSTITUICAO, TIPOS};
use rustnf::nfse::leitura::Nfse;
use serde::{Deserialize, Serialize};

/// Cancelamento deferido pelo fisco depois do pedido de analise fiscal.
const CANCELAMENTO_DEFERIDO: &str = "105104";
/// Cancelamento por oficio (o fisco cancela a nota).
const CANCELAMENTO_POR_OFICIO: &str = "305101";

/// O papel do titular do certificado na nota: o que o fez aparecer na distribuicao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Papel {
    /// O titular e' o prestador: emitiu a nota (por este programa ou por outro meio).
    Emitente,
    /// O titular e' o tomador: recebeu o servico.
    Tomador,
    /// O titular e' o intermediario do servico.
    Intermediario,
    /// Nenhum dos tres bateu: confira antes de usar.
    #[default]
    Outro,
}

impl Papel {
    /// O texto do papel, o mesmo do JSON e da linha de comando.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Emitente => "emitente",
            Self::Tomador => "tomador",
            Self::Intermediario => "intermediario",
            Self::Outro => "outro",
        }
    }

    /// O papel em palavras, para a tela.
    #[must_use]
    pub fn em_palavras(self) -> &'static str {
        match self {
            Self::Emitente => "voce emitiu a nota",
            Self::Tomador => "voce e' o tomador do servico",
            Self::Intermediario => "voce e' o intermediario do servico",
            Self::Outro => "papel nao identificado",
        }
    }
}

impl From<PapelTitular> for Papel {
    fn from(p: PapelTitular) -> Self {
        match p {
            PapelTitular::Emitente => Self::Emitente,
            PapelTitular::Tomador => Self::Tomador,
            PapelTitular::Intermediario => Self::Intermediario,
            // `PapelTitular::Outro` e papel que a biblioteca ainda nao conhece
            _ => Self::Outro,
        }
    }
}

/// A situacao de uma NFS-e recebida. Uma vez cancelada ou substituida, nao volta a autorizada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoRecebida {
    /// A nota esta valida: nenhum evento de cancelamento chegou.
    #[default]
    Autorizada,
    /// Cancelada (evento 101101, 105104 ou 305101).
    Cancelada,
    /// Substituida por outra nota (evento 105102).
    Substituida,
}

impl SituacaoRecebida {
    /// O texto da situacao, o mesmo do JSON e da linha de comando.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Autorizada => "autorizada",
            Self::Cancelada => "cancelada",
            Self::Substituida => "substituida",
        }
    }

    /// A situacao em palavras, para a tela.
    #[must_use]
    pub fn em_palavras(self) -> &'static str {
        match self {
            Self::Autorizada => "valida (autorizada)",
            Self::Cancelada => "cancelada",
            Self::Substituida => "substituida por outra nota",
        }
    }

    /// A situacao que um evento da distribuicao impoe a nota, se ele cancela ou substitui. O codigo do evento (lido do XML)
    /// manda; sem ele, vale o `TipoEvento` que a API deu ao item.
    #[must_use]
    pub fn do_evento(codigo: &str, tipo: Option<&TipoEventoAdn>) -> Option<Self> {
        match codigo {
            CANCELAMENTO | CANCELAMENTO_DEFERIDO | CANCELAMENTO_POR_OFICIO => {
                return Some(Self::Cancelada)
            }
            SUBSTITUICAO => return Some(Self::Substituida),
            _ => {}
        }
        match tipo? {
            TipoEventoAdn::Cancelamento
            | TipoEventoAdn::CancelamentoDeferidoAnaliseFiscal
            | TipoEventoAdn::CancelamentoPorOficio => Some(Self::Cancelada),
            TipoEventoAdn::CancelamentoPorSubstituicao => Some(Self::Substituida),
            _ => None,
        }
    }
}

/// Um evento da nota que a distribuicao entregou.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EventoVisto {
    /// O `tpEvento`, 6 digitos (`101101` e' o cancelamento).
    pub codigo: String,
    /// A sequencia do evento do tipo na nota (a partir de 1).
    pub sequencia: u32,
    /// O NSU em que o evento chegou.
    pub nsu: u64,
}

impl EventoVisto {
    /// O nome do evento, como o esquema da NFS-e o escreve; vazio se o codigo nao e' conhecido.
    #[must_use]
    pub fn descricao(&self) -> &'static str {
        TIPOS
            .iter()
            .find(|t| t.0 == self.codigo)
            .map_or("", |t| t.1)
    }
}

/// Uma NFS-e recebida no indice (`recebidas/indice.json`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recebida {
    /// Chave de acesso, 50 posicoes.
    pub chave: String,
    /// `producao` ou `restrita`.
    pub ambiente: String,
    /// O NSU em que a nota chegou.
    pub nsu: u64,
    /// O papel do titular do certificado na nota.
    pub papel: Papel,
    /// CPF ou CNPJ do emitente (prestador).
    pub emitente: String,
    /// Nome do emitente.
    pub emitente_nome: String,
    /// CPF, CNPJ ou NIF do tomador (vazio se nao houver).
    pub tomador: String,
    /// Nome do tomador.
    pub tomador_nome: String,
    /// CPF ou CNPJ do intermediario (vazio se nao houver).
    pub intermediario: String,
    /// Valor do servico (`vServ`), como a nota traz.
    pub valor: String,
    /// Competencia da DPS (`dCompet`), `AAAA-MM-DD`.
    pub competencia: String,
    /// Data e hora do processamento da nota (`dhProc`).
    pub emissao: String,
    /// Numero da NFS-e.
    pub numero: String,
    /// Serie da DPS.
    pub serie_dps: String,
    /// Numero da DPS (`nDPS`).
    pub numero_dps: String,
    /// O municipio emissor, pelo nome (`xLocEmi`).
    pub municipio: String,
    /// A situacao (veja [`SituacaoRecebida`]).
    pub situacao: SituacaoRecebida,
    /// Os eventos da nota que a distribuicao entregou.
    pub eventos: Vec<EventoVisto>,
}

impl Recebida {
    pub(super) fn nova(chave: &str, ambiente: &str) -> Self {
        Self {
            chave: chave.to_string(),
            ambiente: ambiente.to_string(),
            ..Self::default()
        }
    }

    /// Poe na linha o que a nota diz. A situacao e os eventos ficam como estao: so' evento muda a situacao.
    pub(super) fn da_nota(&mut self, n: &Nfse, papel: Papel, nsu: u64) {
        self.nsu = nsu;
        self.papel = papel;
        self.emitente.clone_from(&n.emitente_documento);
        self.emitente_nome.clone_from(&n.emitente_nome);
        self.tomador.clone_from(&n.tomador_documento);
        self.tomador_nome.clone_from(&n.tomador_nome);
        self.intermediario.clone_from(&n.intermediario_documento);
        self.valor.clone_from(&n.valor_servico);
        self.competencia.clone_from(&n.competencia);
        self.emissao.clone_from(&n.processada_em);
        self.numero.clone_from(&n.numero);
        self.serie_dps.clone_from(&n.serie_dps);
        self.numero_dps.clone_from(&n.numero_dps);
        self.municipio.clone_from(&n.local_emissao);
    }

    /// Guarda o evento (uma vez so': o mesmo tipo e sequencia nao se repete) e, se ele cancela ou substitui, muda a
    /// situacao. Nota cancelada ou substituida NUNCA volta a autorizada, nem troca uma pela outra.
    pub(super) fn aplicar_evento(&mut self, e: EventoVisto, efeito: Option<SituacaoRecebida>) {
        match self
            .eventos
            .iter_mut()
            .find(|x| x.codigo == e.codigo && x.sequencia == e.sequencia)
        {
            Some(x) => *x = e,
            None => self.eventos.push(e),
        }
        if let (Some(nova), SituacaoRecebida::Autorizada) = (efeito, self.situacao) {
            self.situacao = nova;
        }
    }

    /// O mes da nota, `AAAA-MM`: o da competencia; sem ela, o do processamento; sem ele, o da chave.
    #[must_use]
    pub fn mes(&self) -> String {
        let de = |data: &str| {
            let (a, m) = (data.get(0..4)?, data.get(5..7)?);
            let ok = data.get(4..5) == Some("-")
                && a.bytes().all(|b| b.is_ascii_digit())
                && m.bytes().all(|b| b.is_ascii_digit());
            ok.then(|| format!("{a}-{m}"))
        };
        de(&self.competencia)
            .or_else(|| de(&self.emissao))
            .or_else(|| {
                let aamm = self
                    .chave
                    .get(36..40)
                    .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))?;
                Some(format!("20{}-{}", &aamm[..2], &aamm[2..]))
            })
            .unwrap_or_default()
    }
}
