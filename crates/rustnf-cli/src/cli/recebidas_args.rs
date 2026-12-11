// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As definicoes do `clap` de `rustnf recebidas`: as NFS-e recebidas pelo Ambiente de Dados Nacional (ADN). A execucao esta
//! em `recebidas`.

use clap::{Args, Subcommand, ValueEnum};

use super::ArgSefin;

/// `rustnf recebidas ...`: as NFS-e em que a sua empresa (o titular do certificado) aparece como prestador, tomador ou
/// intermediario, baixadas do Ambiente de Dados Nacional. So' `sincronizar` fala com o ADN, e so' LE: nenhum evento e'
/// registrado. Codigos de saida: 0 ok (inclusive "ainda nao e' hora de consultar"), 2 uso ou entrada, 3 recusa do ADN ou do
/// certificado, 4 sem resposta do ADN, 1 o resto.
#[derive(Debug, Subcommand)]
pub enum AcaoNfseRecebidas {
    /// Baixa o que ha de novo: as NFS-e e os eventos (como o cancelamento) dos quais voce faz parte, do ultimo ponto que
    /// ja foi baixado ate o fim da fila, e guarda na pasta `recebidas` da pasta de notas. So' le: nao registra nenhum
    /// evento nem emite nada. O ADN manda esperar uma hora depois que a fila esta em dia: antes da hora o comando diz
    /// quando tentar e nao chama a rede. Se uma nota sua foi emitida por outro meio com um numero de DPS que este
    /// programa ainda nao conhece, ele avisa e NAO muda a numeracao.
    Sincronizar(ArgSincronizarNfse),
    /// Lista as NFS-e recebidas da pasta (so' le a pasta), da mais recente para a mais antiga.
    Listar(ArgListarNfse),
    /// Mostra uma NFS-e recebida: quem emitiu, o valor, a situacao, os eventos e onde esta o XML. So' le a pasta.
    Mostrar(ArgMostrarNfse),
    /// Mostra ate onde a fila ja foi baixada e quando se pode consultar de novo. So' le a pasta.
    Cursor {
        /// Saida em JSON.
        #[arg(long)]
        json: bool,
    },
    /// Gera o DANFSe em PDF de uma NFS-e recebida, a partir do XML guardado (com a marca de cancelada quando for o caso). So'
    /// le a pasta.
    Danfse(ArgDanfseNfse),
}

/// `rustnf recebidas sincronizar`.
#[derive(Debug, Args)]
pub struct ArgSincronizarNfse {
    /// No maximo quantos lotes ler nesta chamada, de 1 a 200. O padrao e' 20.
    #[arg(long, value_name = "N")]
    pub lotes: Option<usize>,
    /// Na PRIMEIRA sincronizacao: comeca no primeiro documento que o ADN gerou para voce nesta data, sem baixar o
    /// historico de antes. A data e' a de chegada ao ADN (quase sempre a da emissao). Depois que o cursor andou, e'
    /// recusada: o cursor nunca volta.
    #[arg(long, value_name = "AAAA-MM-DD")]
    pub desde: Option<String>,
    /// Certificado, senha e ambiente.
    #[command(flatten)]
    pub sefin: ArgSefin,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// O papel do titular do certificado na nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PapelArg {
    /// Voce emitiu a nota.
    Emitente,
    /// Voce e' o tomador do servico.
    Tomador,
    /// Voce e' o intermediario do servico.
    Intermediario,
}

/// A situacao de uma NFS-e recebida.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SituacaoNfseArg {
    /// Valida: nenhum cancelamento chegou.
    Autorizada,
    /// Cancelada.
    Cancelada,
    /// Substituida por outra nota.
    Substituida,
}

/// `rustnf recebidas listar`.
#[derive(Debug, Args)]
pub struct ArgListarNfse {
    /// So' as notas em que voce tem este papel.
    #[arg(long, value_enum)]
    pub papel: Option<PapelArg>,
    /// So' as notas nesta situacao.
    #[arg(long, value_enum)]
    pub situacao: Option<SituacaoNfseArg>,
    /// So' as notas de competencia a partir deste mes (inclusive).
    #[arg(long, value_name = "AAAA-MM")]
    pub de: Option<String>,
    /// So' as notas de competencia ate este mes (inclusive).
    #[arg(long, value_name = "AAAA-MM")]
    pub ate: Option<String>,
    /// So' as que casam com o texto: nome do emitente ou do tomador (sem acento), CPF/CNPJ ou chave.
    #[arg(long, value_name = "TEXTO")]
    pub busca: Option<String>,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
    /// Saida em CSV para planilha: separador `;`, valor com virgula decimal e uma linha de titulos.
    #[arg(long, conflicts_with = "json")]
    pub csv: bool,
}

/// `rustnf recebidas mostrar`.
#[derive(Debug, Args)]
pub struct ArgMostrarNfse {
    /// Chave de acesso da NFS-e (50 posicoes).
    pub chave: String,
    /// Saida em JSON.
    #[arg(long)]
    pub json: bool,
}

/// `rustnf recebidas danfse`.
#[derive(Debug, Args)]
pub struct ArgDanfseNfse {
    /// Chave de acesso da NFS-e (50 posicoes).
    pub chave: String,
    /// PDF de saida; `-` escreve no stdout. Sem esta opcao, o PDF fica ao lado do XML, na pasta de notas, e o caminho dele
    /// sai no stdout.
    #[arg(short = 'o', long = "saida", value_name = "ARQUIVO.pdf")]
    pub saida: Option<String>,
    /// Sem o canhoto de cientificacao no rodape (sem a opcao vale `[danfse].canhoto`).
    #[arg(long)]
    pub sem_canhoto: bool,
}
