// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os eventos de entrega da NF-e na janela: o Comprovante de Entrega (110130), o Insucesso na Entrega (110192) e o
//! cancelamento de cada um. O formulario confere o que a biblioteca conferiria (tamanhos, motivo, data) para o botao
//! explicar por que esta desligado; a regra fiscal continua na biblioteca, que confere de novo antes da rede.

use std::sync::Arc;

use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone as _};
use rustnf::nfe::sefaz::evento::{MotivoInsucesso, TipoEntrega};

use super::cancelamento::justificativa_normal;
use super::nfe_eventos::PedidoNfe;

/// A maior imagem que a janela le (a assinatura ou a foto da entrega; so' o hash dela vai a SEFAZ).
pub const IMAGEM_MAXIMA: usize = 20 * 1024 * 1024;
/// Documento de quem recebeu: de 2 a 20 caracteres.
pub const DOCUMENTO: (usize, usize) = (2, 20);
/// Nome de quem recebeu: de 2 a 60 caracteres.
pub const NOME: (usize, usize) = (2, 60);
/// Justificativa do insucesso (so' no motivo "outro"): de 25 a 250 caracteres.
pub const JUSTIFICATIVA: (usize, usize) = (25, 250);
/// A data e hora como a pessoa digita.
pub const FORMA_DA_DATA: &str = "%d/%m/%Y %H:%M";

/// Os motivos do insucesso, na ordem da tela.
pub const MOTIVOS: [(MotivoInsucesso, &str); 4] = [
    (
        MotivoInsucesso::RecebedorNaoEncontrado,
        "Ninguém para receber",
    ),
    (MotivoInsucesso::RecusaDoRecebedor, "Recusou"),
    (MotivoInsucesso::EnderecoInexistente, "Endereço não existe"),
    (MotivoInsucesso::Outro, "Outro motivo"),
];

/// A imagem escolhida: o nome do arquivo (so' para mostrar) e o conteudo.
#[derive(Clone, PartialEq, Eq)]
pub struct ImagemDaEntrega {
    /// O nome do arquivo, sem a pasta.
    pub nome: String,
    /// O conteudo.
    pub bytes: Arc<[u8]>,
}

impl std::fmt::Debug for ImagemDaEntrega {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ImagemDaEntrega({}, {} bytes)",
            self.nome,
            self.bytes.len()
        )
    }
}

impl ImagemDaEntrega {
    /// A imagem lida, ou o motivo de nao servir (vazia ou grande demais).
    ///
    /// # Errors
    ///
    /// A frase que diz o que fazer.
    pub fn nova(nome: String, bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("O arquivo escolhido está vazio. Escolha a imagem da entrega.".into());
        }
        if bytes.len() > IMAGEM_MAXIMA {
            return Err(format!(
                "O arquivo passa de {} MB. Escolha uma imagem menor.",
                IMAGEM_MAXIMA / (1024 * 1024)
            ));
        }
        Ok(Self {
            nome,
            bytes: bytes.into(),
        })
    }

    /// `assinatura.png, 42 KB`.
    #[must_use]
    pub fn descricao(&self) -> String {
        let n = self.bytes.len();
        let tamanho = if n < 1024 {
            format!("{n} bytes")
        } else if n < 1024 * 1024 {
            format!("{} KB", n.div_ceil(1024))
        } else {
            format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)).replace('.', ",")
        };
        format!("{}, {tamanho}", self.nome)
    }
}

/// O que vai a biblioteca, ja conferido.
#[derive(Debug, Clone, PartialEq)]
pub enum EnvioDeEntrega {
    /// Comprovante de Entrega.
    Comprovar {
        /// A imagem.
        imagem: Arc<[u8]>,
        /// Documento de quem recebeu.
        documento: String,
        /// Nome de quem recebeu.
        nome: String,
        /// Quando a entrega terminou.
        quando: DateTime<FixedOffset>,
    },
    /// Insucesso na Entrega.
    Insucesso {
        /// A imagem.
        imagem: Arc<[u8]>,
        /// O motivo.
        motivo: MotivoInsucesso,
        /// A justificativa (so' no motivo "outro").
        justificativa: Option<String>,
        /// O numero da tentativa.
        tentativa: Option<u32>,
        /// Quando a tentativa terminou.
        quando: DateTime<FixedOffset>,
    },
    /// Cancelar o evento que esta valendo.
    Cancelar(TipoEntrega),
}

/// O formulario dos eventos de entrega. Os cancelamentos so' usam a marcacao de producao.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormularioDeEntrega {
    /// A imagem escolhida.
    pub imagem: Option<ImagemDaEntrega>,
    /// O problema do ultimo arquivo escolhido.
    pub erro_da_imagem: Option<String>,
    /// Documento de quem recebeu.
    pub documento: String,
    /// Nome de quem recebeu.
    pub nome: String,
    /// Quando, como digitado (`dd/mm/aaaa hh:mm`).
    pub quando: String,
    /// O motivo do insucesso.
    pub motivo: Option<MotivoInsucesso>,
    /// A justificativa do insucesso.
    pub justificativa: String,
    /// O numero da tentativa, como digitado.
    pub tentativa: String,
    /// Em producao: "Entendo que...".
    pub efeito_fiscal_entendido: bool,
    /// Quando o formulario abriu: a data digitada nao pode passar disso, e o fuso dela e' o da maquina.
    pub aberto_em: DateTime<FixedOffset>,
}

impl Default for FormularioDeEntrega {
    fn default() -> Self {
        Self::novo(DateTime::UNIX_EPOCH.fixed_offset())
    }
}

fn tamanho(texto: &str, (min, max): (usize, usize), o_que: &str) -> Option<String> {
    let n = justificativa_normal(texto).chars().count();
    if n < min {
        Some(format!("{o_que}: de {min} a {max} caracteres."))
    } else {
        (n > max).then(|| format!("{o_que}: passa de {max} caracteres (sobram {}).", n - max))
    }
}

impl FormularioDeEntrega {
    /// O formulario em branco, com a data de agora (no fuso de `agora`).
    #[must_use]
    pub fn novo(agora: DateTime<FixedOffset>) -> Self {
        Self {
            imagem: None,
            erro_da_imagem: None,
            documento: String::new(),
            nome: String::new(),
            quando: agora.format(FORMA_DA_DATA).to_string(),
            motivo: None,
            justificativa: String::new(),
            tentativa: String::new(),
            efeito_fiscal_entendido: false,
            aberto_em: agora,
        }
    }

    /// A data digitada, no fuso da maquina.
    ///
    /// # Errors
    ///
    /// A frase que diz o que corrigir.
    pub fn data(&self) -> Result<DateTime<FixedOffset>, String> {
        let t = NaiveDateTime::parse_from_str(self.quando.trim(), FORMA_DA_DATA)
            .ok()
            .and_then(|n| self.aberto_em.offset().from_local_datetime(&n).single())
            .ok_or_else(|| "Digite a data e a hora como 25/12/2026 14:30.".to_string())?;
        if t > self.aberto_em {
            return Err("A data e a hora não podem estar no futuro.".into());
        }
        Ok(t)
    }

    /// O numero da tentativa, se digitado.
    ///
    /// # Errors
    ///
    /// A frase que diz o que corrigir.
    pub fn numero_da_tentativa(&self) -> Result<Option<u32>, String> {
        let t = self.tentativa.trim();
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<u32>()
            .ok()
            .filter(|n| (1..=999).contains(n) && t.chars().all(|c| c.is_ascii_digit()))
            .map(Some)
            .ok_or_else(|| "A tentativa vai de 1 a 999 (ou deixe vazio).".into())
    }

    /// `30 caracteres (de 25 a 250)`.
    #[must_use]
    pub fn contador(&self) -> String {
        format!(
            "{} caracteres (de {} a {})",
            justificativa_normal(&self.justificativa).chars().count(),
            JUSTIFICATIVA.0,
            JUSTIFICATIVA.1
        )
    }

    /// O motivo pede justificativa.
    #[must_use]
    pub fn pede_justificativa(&self) -> bool {
        self.motivo == Some(MotivoInsucesso::Outro)
    }

    fn imagem(&self) -> Result<Arc<[u8]>, String> {
        self.imagem
            .as_ref()
            .map(|i| Arc::clone(&i.bytes))
            .ok_or_else(|| {
                self.erro_da_imagem.clone().unwrap_or_else(|| {
                    "Escolha a imagem da entrega (assinatura de quem recebeu ou foto).".into()
                })
            })
    }

    /// O que vai a biblioteca no pedido `pedido`, ou o motivo de nao poder enviar.
    ///
    /// # Errors
    ///
    /// A frase que diz o que falta, ou [`String`] vazia se `pedido` nao e' de entrega.
    pub fn para_enviar(&self, pedido: PedidoNfe) -> Result<EnvioDeEntrega, String> {
        match pedido {
            PedidoNfe::ComprovarEntrega => {
                let imagem = self.imagem()?;
                if let Some(e) = tamanho(&self.documento, DOCUMENTO, "Documento de quem recebeu") {
                    return Err(e);
                }
                if let Some(e) = tamanho(&self.nome, NOME, "Nome de quem recebeu") {
                    return Err(e);
                }
                Ok(EnvioDeEntrega::Comprovar {
                    imagem,
                    documento: justificativa_normal(&self.documento),
                    nome: justificativa_normal(&self.nome),
                    quando: self.data()?,
                })
            }
            PedidoNfe::InsucessoEntrega => {
                let imagem = self.imagem()?;
                let motivo = self.motivo.ok_or_else(|| {
                    "Escolha o motivo de a entrega não ter acontecido.".to_string()
                })?;
                let justificativa = if self.pede_justificativa() {
                    if let Some(e) = tamanho(&self.justificativa, JUSTIFICATIVA, "Justificativa") {
                        return Err(e);
                    }
                    Some(justificativa_normal(&self.justificativa))
                } else {
                    None
                };
                Ok(EnvioDeEntrega::Insucesso {
                    imagem,
                    motivo,
                    justificativa,
                    tentativa: self.numero_da_tentativa()?,
                    quando: self.data()?,
                })
            }
            PedidoNfe::CancelarComprovante => {
                Ok(EnvioDeEntrega::Cancelar(TipoEntrega::Comprovante))
            }
            PedidoNfe::CancelarInsucesso => Ok(EnvioDeEntrega::Cancelar(TipoEntrega::Insucesso)),
            _ => Err(String::new()),
        }
    }

    /// Por que o botao esta desligado, ou `None`.
    #[must_use]
    pub fn motivo_de_nao_enviar(&self, pedido: PedidoNfe, producao: bool) -> Option<String> {
        if let Err(e) = self.para_enviar(pedido) {
            return Some(e);
        }
        (producao && !self.efeito_fiscal_entendido).then(|| pedido.falta_marcar().to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agora() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-18T15:00:00-03:00").unwrap()
    }

    fn comprovante() -> FormularioDeEntrega {
        let mut f = FormularioDeEntrega::novo(agora());
        f.imagem = Some(ImagemDaEntrega::nova("a.png".into(), b"png".to_vec()).unwrap());
        f.documento = "123456789".into();
        f.nome = "Maria da Conceição".into();
        f
    }

    #[test]
    fn a_data_comeca_em_agora_e_nao_aceita_futuro_nem_forma_errada() {
        let mut f = comprovante();
        assert_eq!(f.quando, "18/12/2026 15:00");
        assert_eq!(f.data().unwrap(), agora());
        f.quando = "18/12/2026 15:01".into();
        assert!(f.data().unwrap_err().contains("futuro"));
        f.quando = "2026-12-18 14:00".into();
        assert!(f.data().unwrap_err().contains("25/12/2026"));
        f.quando = " 17/12/2026 08:30 ".into();
        assert_eq!(f.data().unwrap().to_rfc3339(), "2026-12-17T08:30:00-03:00");
    }

    #[test]
    fn comprovante_pede_imagem_documento_e_nome_nos_limites() {
        let mut f = comprovante();
        assert!(matches!(
            f.para_enviar(PedidoNfe::ComprovarEntrega),
            Ok(EnvioDeEntrega::Comprovar { .. })
        ));
        f.documento = "1".into();
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false)
            .unwrap()
            .contains("Documento"));
        f.documento = "1".repeat(21);
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false)
            .unwrap()
            .contains("passa de 20"));
        f.documento = "12".into();
        f.nome = "M".into();
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false)
            .unwrap()
            .contains("Nome"));
        f.nome = "Ma".into();
        assert_eq!(
            f.motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false),
            None
        );
        f.imagem = None;
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false)
            .unwrap()
            .contains("imagem"));
    }

    #[test]
    fn producao_exige_a_marcacao() {
        let mut f = comprovante();
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, true)
            .is_some());
        f.efeito_fiscal_entendido = true;
        assert_eq!(
            f.motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, true),
            None
        );
        let c = FormularioDeEntrega::novo(agora());
        assert!(c
            .motivo_de_nao_enviar(PedidoNfe::CancelarInsucesso, true)
            .is_some());
        assert_eq!(
            c.motivo_de_nao_enviar(PedidoNfe::CancelarInsucesso, false),
            None
        );
        assert_eq!(
            c.para_enviar(PedidoNfe::CancelarComprovante),
            Ok(EnvioDeEntrega::Cancelar(TipoEntrega::Comprovante))
        );
    }

    #[test]
    fn insucesso_pede_motivo_e_so_o_outro_leva_justificativa() {
        let mut f = comprovante();
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::InsucessoEntrega, false)
            .unwrap()
            .contains("motivo"));
        f.motivo = Some(MotivoInsucesso::RecusaDoRecebedor);
        f.justificativa = "nao vai".into();
        match f.para_enviar(PedidoNfe::InsucessoEntrega).unwrap() {
            EnvioDeEntrega::Insucesso {
                justificativa,
                tentativa,
                ..
            } => {
                assert_eq!((justificativa, tentativa), (None, None));
            }
            outro => panic!("{outro:?}"),
        }
        f.motivo = Some(MotivoInsucesso::Outro);
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::InsucessoEntrega, false)
            .unwrap()
            .contains("25"));
        f.justificativa = "a".repeat(25);
        f.tentativa = "1000".into();
        assert!(f
            .motivo_de_nao_enviar(PedidoNfe::InsucessoEntrega, false)
            .unwrap()
            .contains("999"));
        f.tentativa = " 3 ".into();
        match f.para_enviar(PedidoNfe::InsucessoEntrega).unwrap() {
            EnvioDeEntrega::Insucesso {
                justificativa,
                tentativa,
                ..
            } => {
                assert_eq!(
                    (justificativa.as_deref(), tentativa),
                    (Some("a".repeat(25).as_str()), Some(3))
                );
            }
            outro => panic!("{outro:?}"),
        }
    }

    #[test]
    fn imagem_vazia_ou_grande_nao_serve_e_o_motivo_aparece() {
        assert!(ImagemDaEntrega::nova("v.png".into(), vec![])
            .unwrap_err()
            .contains("vazio"));
        assert!(
            ImagemDaEntrega::nova("g.png".into(), vec![0; IMAGEM_MAXIMA + 1])
                .unwrap_err()
                .contains("20 MB")
        );
        let mut f = comprovante();
        f.imagem = None;
        f.erro_da_imagem = Some("O arquivo escolhido está vazio.".into());
        assert_eq!(
            f.motivo_de_nao_enviar(PedidoNfe::ComprovarEntrega, false)
                .as_deref(),
            Some("O arquivo escolhido está vazio.")
        );
        let i = ImagemDaEntrega::nova("a.png".into(), vec![0; 2048]).unwrap();
        assert_eq!(i.descricao(), "a.png, 2 KB");
        assert!(
            !format!("{i:?}").contains("[0"),
            "o Debug nao despeja os bytes"
        );
    }
}
