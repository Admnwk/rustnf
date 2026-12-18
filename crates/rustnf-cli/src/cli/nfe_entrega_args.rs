// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As definicoes do `clap` de `rustnf nfe entrega`: o Comprovante de Entrega (110130), o Insucesso na Entrega (110192)
//! e o cancelamento de cada um. A execucao esta em `nfe_entrega`.

use clap::{Args, Subcommand, ValueEnum};

use super::ArgCertNfe;

/// `rustnf nfe entrega ...`: eventos FACULTATIVOS do emitente sobre a entrega da mercadoria (NT 2021.001 e NT 2023.005).
/// A imagem (assinatura de quem recebeu, foto da fachada) NAO vai a SEFAZ: vai so' o hash dela, e quem guarda a imagem
/// e' a empresa. Codigos de saida: 0 registrado, 2 uso ou entrada, 3 recusa ou rejeicao, 4 sem resposta ou servico
/// parado, 1 o resto.
#[derive(Debug, Subcommand)]
pub enum AcaoEntrega {
    /// Registra o Comprovante de Entrega (110130) no Ambiente Nacional. A sequencia sai da pasta de notas; um segundo
    /// comprovante so' depois de cancelar o primeiro.
    Comprovar(ArgComprovarEntrega),
    /// Registra o Insucesso na Entrega (110192) na SVRS: a mercadoria nao foi entregue (recebedor nao encontrado, recusa,
    /// endereco inexistente ou outro motivo).
    Insucesso(ArgInsucessoEntrega),
    /// Cancela o comprovante (110131) ou o insucesso (110193) que esta valendo. A NF-e com um deles valendo nao se
    /// cancela (rejeicao 826): cancele o evento de entrega antes.
    Cancelar(ArgCancelarEntrega),
}

impl AcaoEntrega {
    /// O certificado e o ambiente da acao (todas falam com a SEFAZ).
    #[must_use]
    pub fn cert(&self) -> &ArgCertNfe {
        match self {
            Self::Comprovar(a) => &a.cert,
            Self::Insucesso(a) => &a.cert,
            Self::Cancelar(a) => &a.cert,
        }
    }
}

/// O ponto da entrega (as duas juntas, em graus decimais).
#[derive(Debug, Args)]
pub struct ArgPosicao {
    /// Latitude do ponto, de -90 a 90 (sai com 6 casas).
    #[arg(
        long,
        value_name = "GRAUS",
        requires = "longitude",
        allow_hyphen_values = true
    )]
    pub latitude: Option<f64>,
    /// Longitude do ponto, de -180 a 180 (sai com 6 casas).
    #[arg(
        long,
        value_name = "GRAUS",
        requires = "latitude",
        allow_hyphen_values = true
    )]
    pub longitude: Option<f64>,
}

/// `rustnf nfe entrega comprovar`.
#[derive(Debug, Args)]
pub struct ArgComprovarEntrega {
    /// Chave de acesso da NF-e (44 posicoes).
    #[arg(long)]
    pub chave: String,
    /// Arquivo da imagem capturada na entrega (assinatura de quem recebeu, foto): so' o hash dela vai a SEFAZ. GUARDE
    /// o arquivo.
    #[arg(long, value_name = "ARQUIVO")]
    pub imagem: String,
    /// Documento de identificacao de quem recebeu (2 a 20 caracteres).
    #[arg(long)]
    pub documento: String,
    /// Nome de quem recebeu (2 a 60 caracteres).
    #[arg(long)]
    pub nome: String,
    /// Quando a entrega terminou (`AAAA-MM-DDThh:mm:ss-03:00`). Sem a opcao, agora.
    #[arg(long, value_name = "DATA_HORA")]
    pub entregue_em: Option<String>,
    /// Onde a entrega foi feita.
    #[command(flatten)]
    pub posicao: ArgPosicao,
    /// Sequencia do comprovante (1 a 20): so' para a nota que nao esta na pasta de notas.
    #[arg(long, value_name = "N")]
    pub sequencia: Option<u32>,
    /// Certificado, senha e ambiente.
    #[command(flatten)]
    pub cert: ArgCertNfe,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// O motivo do insucesso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MotivoInsucessoArg {
    /// 1: recebedor nao encontrado.
    RecebedorNaoEncontrado,
    /// 2: recusa do recebedor.
    Recusa,
    /// 3: endereco inexistente.
    EnderecoInexistente,
    /// 4: outro motivo (exige `--justificativa`).
    Outro,
}

/// `rustnf nfe entrega insucesso`.
#[derive(Debug, Args)]
pub struct ArgInsucessoEntrega {
    /// Chave de acesso da NF-e (44 posicoes).
    #[arg(long)]
    pub chave: String,
    /// Arquivo da imagem capturada na tentativa (foto da fachada, por exemplo): so' o hash dela vai a SEFAZ. GUARDE o
    /// arquivo.
    #[arg(long, value_name = "ARQUIVO")]
    pub imagem: String,
    /// Por que a entrega nao aconteceu.
    #[arg(long, value_enum)]
    pub motivo: MotivoInsucessoArg,
    /// Justificativa, de 25 a 250 caracteres: so' e sempre com `--motivo outro`.
    #[arg(long)]
    pub justificativa: Option<String>,
    /// Numero da tentativa que nao deu certo (1 a 999).
    #[arg(long, value_name = "N")]
    pub tentativa: Option<u32>,
    /// Quando a tentativa terminou (`AAAA-MM-DDThh:mm:ss-03:00`). Sem a opcao, agora.
    #[arg(long, value_name = "DATA_HORA")]
    pub tentativa_em: Option<String>,
    /// Onde a tentativa foi feita.
    #[command(flatten)]
    pub posicao: ArgPosicao,
    /// Sequencia do insucesso (1 a 20): so' para a nota que nao esta na pasta de notas.
    #[arg(long, value_name = "N")]
    pub sequencia: Option<u32>,
    /// Certificado, senha e ambiente.
    #[command(flatten)]
    pub cert: ArgCertNfe,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// Qual evento de entrega se cancela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TipoEntregaArg {
    /// O Comprovante de Entrega (cancelamento 110131).
    Comprovante,
    /// O Insucesso na Entrega (cancelamento 110193).
    Insucesso,
}

/// `rustnf nfe entrega cancelar`.
#[derive(Debug, Args)]
pub struct ArgCancelarEntrega {
    /// Chave de acesso da NF-e (44 posicoes).
    #[arg(long)]
    pub chave: String,
    /// Qual evento se cancela.
    #[arg(long, value_enum)]
    pub tipo: TipoEntregaArg,
    /// Protocolo do REGISTRO do evento que se cancela: so' para a nota que nao esta na pasta de notas.
    #[arg(long, value_name = "NPROT")]
    pub protocolo: Option<String>,
    /// Sequencia do evento que se cancela: so' para a nota que nao esta na pasta de notas.
    #[arg(long, value_name = "N")]
    pub sequencia: Option<u32>,
    /// Certificado, senha e ambiente.
    #[command(flatten)]
    pub cert: ArgCertNfe,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}
