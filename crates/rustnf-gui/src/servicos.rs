// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a interface faz fora da tela, sem depender de janela: carregar e gravar o arquivo de configuracao, abrir o
//! certificado, guardar a senha no cofre e testar a conexao com a Sefin. Tudo aqui bloqueia (disco, cofre, calculo
//! do certificado): quem chama roda em segundo plano. A conexao com a Sefin e' uma chamada de rede que a pessoa
//! pede ao clicar; os testes usam um transporte de teste.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use rustnf::assinatura::cert_a1::Certificado;
use rustnf::assinatura::xmldsig::Algoritmo;
use rustnf_app::atualizacao::INTERVALO_PADRAO;
use rustnf_app::certificado::{self, Enderecos};
use rustnf_app::cofre::{
    chave_do_certificado, cofre_do_ambiente, Cofre, ErroCofre, VARIAVEL_COFRE,
};
use rustnf_app::config::{caminho_do_arquivo, Config, Efetiva, ErroConfig, Indicado};
use rustnf_app::erro::Erro;
use rustnf_app::notas::Notas;
use rustnf_app::segredo::Segredo;

use crate::modelo::ambiente::Ambiente;
use crate::modelo::campo::Campo;
use crate::modelo::certificado::{avaliar, testar, EstadoCertificado, InfoCertificado};
use crate::modelo::mascara::frase;
use crate::modelo::nota::DadosNota;
use crate::modelo::rascunho;

mod agente;
mod cadastros;
mod emitir;
mod eventos;
mod impresso;
mod nfce;
mod nfe;
mod nfe_emissao;
mod nfe_recebidas;
mod nfse_recebidas;
mod notas;
mod produtos;
mod stripe;

pub use agente::{confirmar_pedido, MotorDaJanela, DIAS_DOS_DECIDIDOS, PEDIDO_ESTRAGADO};
pub use cadastros::{ErroDoCadastro, PrevisaoDoArquivo};
pub use emitir::{emitir, FabricaDeEmissor, FabricaReal, FabricaSemEmissor};
pub use eventos::{
    conferir_evento, conferir_lote, consultar_dps_nota, historico_da_nota, registrar_evento_nota,
    ParadaDoLote,
};
pub use impresso::Gerado;
pub use nfce::{emitir_nfce, Documento, IdentidadeDoCupom};
pub use nfe::{
    cancelar_doc, cancelar_nfe, conferir_cancelamento_doc, conferir_cancelamento_nfe,
    consultar_doc, consultar_nfe, corrigir_nfe, entrega_nfe, inutilizar_nfe, retomar_doc,
    retomar_nfe, testar_sefaz, ClienteNfe, FabricaNfe, FabricaNfeReal, FabricaNfeSemTransporte,
    NotaNfeDaPasta, TransporteDin,
};
pub use nfe_emissao::{corrigir_nfe_em_epec, emitir_nfe, epec_nfe};
pub use nfe_recebidas::{baixar_nota, buscar_notas, responder_nota, RecebidaDaPasta};
pub use nfse_recebidas::{buscar_nfse_recebidas, NfseRecebidaDaPasta, NfseRecebidasDaPasta};
pub use notas::{
    cancelar_nota, conferir_cancelamento, consultar_nota, AbrirArquivos, Destino, DoSistema,
    NotaDaPasta, NotasExportadas,
};
pub use stripe::resultado_do_teste;

/// Leitura de variavel de ambiente (os testes trocam o ambiente).
pub type LerAmbiente = Arc<dyn Fn(&str) -> Option<OsString> + Send + Sync>;

/// O relogio (os testes fixam o instante).
pub type Relogio = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Quem troca o inicio da cobranca do IBS/CBS do processo (`None` = o da biblioteca). O de verdade e'
/// [`rustnf::reforma::calendario::definir_inicio_cobranca`]; os testes anotam o pedido sem mexer no processo, onde
/// outros testes montam notas de 2027 em paralelo.
pub type Calendario =
    Arc<dyn Fn(Option<NaiveDate>) -> rustnf::reforma::Resultado<()> + Send + Sync>;

/// Por que uma operacao nao deu certo, ja em frase para a tela. Nunca leva senha, caminho de arquivo nem XML.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErroTela {
    /// O arquivo de configuracao nao pode ser lido (ou esta com erro de sintaxe).
    Configuracao(String),
    /// Nao ha onde gravar o arquivo (sem `APPDATA` e sem `--config`).
    SemLocalDeConfiguracao,
    /// O arquivo nao pode ser gravado.
    Gravacao,
    /// A configuracao tem um valor que nao serve.
    Valor(String),
    /// Nenhum certificado escolhido.
    SemCertificado,
    /// Nao ha senha digitada nem guardada.
    SemSenha,
    /// O certificado nao abriu (arquivo ou senha).
    Certificado(String),
    /// A senha digitada nao abre o certificado.
    SenhaIncorreta,
    /// O cofre nao respondeu.
    Cofre(ErroCofre),
    /// Falta o CNPJ/CPF ou o arquivo do certificado para identificar o item do cofre.
    SemChaveDoCofre,
    /// A pasta das notas nao pode ser usada.
    Pasta,
    /// A chamada de rede nao pode ser feita.
    Rede(String),
    /// A pasta das notas nao pode ser lida (o indice esta ilegivel ou em uso).
    LeituraDaPasta,
    /// A nota nao consta da pasta de notas.
    NotaAusente,
    /// O arquivo XML da nota nao esta na pasta ou nao pode ser lido.
    XmlAusente,
    /// O DANFSe nao pode ser gerado: a frase diz por que.
    Danfse(String),
    /// O arquivo nao pode ser gravado.
    GravacaoDoArquivo,
}

impl ErroTela {
    /// O erro de procurar a nota no indice da pasta. So' a chave que nao consta e' nota ausente: o indice que nao se le, nao.
    pub(crate) fn do_registro(e: rustnf_app::notas::ErroNotas) -> Self {
        use rustnf_app::notas::ErroNotas;
        if matches!(e, ErroNotas::NaoEncontrada | ErroNotas::ChaveInvalida) {
            Self::NotaAusente
        } else {
            Self::LeituraDaPasta
        }
    }

    /// A frase para a tela.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::Configuracao(t) | Self::Valor(t) | Self::Certificado(t) | Self::Rede(t) => {
                t.clone()
            }
            Self::SemLocalDeConfiguracao => {
                "Não achei a pasta de configuração do usuário. Abra o programa com --config <arquivo>."
                    .into()
            }
            Self::Gravacao => "Não foi possível gravar o arquivo de configuração.".into(),
            Self::SemCertificado => "Escolha o arquivo do certificado.".into(),
            Self::SemSenha => {
                "Digite a senha do certificado (ou guarde-a no cofre) para continuar.".into()
            }
            Self::SenhaIncorreta => "Senha do certificado incorreta.".into(),
            Self::Cofre(e) => texto_do_cofre(*e),
            Self::SemChaveDoCofre => {
                "Informe o CNPJ ou o CPF, ou escolha o certificado, para identificar a senha no cofre."
                    .into()
            }
            Self::Pasta => "Não foi possível usar essa pasta para guardar as notas.".into(),
            Self::LeituraDaPasta => {
                "Não foi possível ler a pasta de notas. O índice pode estar em uso por outro programa ou danificado."
                    .into()
            }
            Self::NotaAusente => "Esta nota não consta da pasta de notas.".into(),
            Self::XmlAusente => {
                "O arquivo XML desta nota não está na pasta de notas ou não pôde ser lido.".into()
            }
            Self::Danfse(t) => t.clone(),
            Self::GravacaoDoArquivo => "Não foi possível gravar o arquivo.".into(),
        }
    }

    /// O campo da tela que originou o erro, se houver um.
    #[must_use]
    pub fn campo(&self) -> Option<Campo> {
        match self {
            Self::SemCertificado | Self::Certificado(_) => Some(Campo::Pfx),
            Self::SemSenha | Self::SenhaIncorreta => Some(Campo::Senha),
            Self::Pasta => Some(Campo::NotasPasta),
            _ => None,
        }
    }
}

impl std::fmt::Display for ErroTela {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texto())
    }
}

impl std::error::Error for ErroTela {}

fn texto_do_cofre(e: ErroCofre) -> String {
    match e {
        ErroCofre::Desligado => {
            "O cofre de senhas está desligado (RUSTNF_COFRE=desligado): a senha não será guardada."
                .into()
        }
        ErroCofre::NaoSuportado => "Este sistema não tem cofre de senhas ligado ao rustnf.".into(),
        ErroCofre::ChaveInvalida => {
            "Informe o CNPJ ou o CPF, ou escolha o certificado, para identificar a senha no cofre."
                .into()
        }
        _ => "O cofre de senhas do Windows não respondeu.".into(),
    }
}

fn do_certificado(e: &Erro) -> ErroTela {
    let texto = e.to_string();
    if texto.starts_with("Senha do certificado incorreta") {
        ErroTela::SenhaIncorreta
    } else {
        ErroTela::Certificado(frase(&texto))
    }
}

/// O que foi lido do disco ao abrir a interface.
#[derive(Debug, Clone)]
pub struct Carga {
    /// A configuracao do arquivo (sem as variaveis de ambiente), o que a tela edita e grava. Pode ter valores que a
    /// conferencia recusa: a tela mostra o erro no campo.
    pub config: Config,
    /// O arquivo lido, se existia.
    pub arquivo: Option<PathBuf>,
    /// O arquivo ainda nao existe: sera criado ao salvar.
    pub arquivo_novo: bool,
    /// As variaveis `RUSTNF_*` que mudam algum valor em relacao ao arquivo.
    pub variaveis: Vec<&'static str>,
    /// O ambiente em vigor (arquivo com as variaveis por cima), o que a linha de comando usaria.
    pub ambiente: Ambiente,
    /// A tabela da NCM baixada para a pasta nao abre: a do programa (mais velha) e' a que vale.
    pub ncm_nao_abriu: bool,
}

/// Tudo para abrir o certificado e falar com a Sefin.
pub struct Preparo {
    certificado: Certificado,
    /// 1 producao, 2 producao restrita.
    pub ambiente: u8,
    /// Algoritmo da assinatura.
    pub algoritmo: Algoritmo,
    /// Tempo limite da chamada.
    pub tempo_limite: Duration,
    /// O `[sefin].leiaute` (`auto` ou `nt009`).
    pub leiaute: String,
    /// O `[notas].pasta`: em producao, a consulta e os eventos de cada nota dela vao pelo leiaute em que ela foi
    /// emitida. Vazio = tudo pelo `leiaute`.
    pub pasta_notas: PathBuf,
    /// O `[sefin].folga_relogio_s`: o `dhEvento` dos eventos recua essa folga, como o `dhEmi`.
    pub folga_relogio_s: u32,
    /// Os enderecos do `[sefin.urls]` e a raiz do `[sefin].ca_pem` (servidor de teste); o padrao e' o servico oficial.
    pub enderecos: Enderecos,
}

/// Futuro do teste de conexao.
pub type FuturoConexao = Pin<Box<dyn Future<Output = (bool, String)> + Send + 'static>>;

/// Quem testa a conexao com a Sefin Nacional. O real chama `ClienteNfse::testar` (rede de verdade); os testes
/// trocam por um com transporte de teste.
pub trait Conexao: Send + Sync {
    /// Confere o certificado e uma consulta de chave inexistente: resposta de negocio da Sefin vale como "ok".
    fn testar(&self, preparo: Preparo) -> FuturoConexao;
}

/// Futuro da busca de endereco pelo CEP.
pub type FuturoCep = Pin<
    Box<
        dyn Future<Output = Result<rustnf_app::cep::EnderecoDoCep, rustnf_app::cep::ErroCep>>
            + Send
            + 'static,
    >,
>;

/// Quem busca o endereco pelo CEP. O real chama o ViaCEP (e a BrasilAPI de reserva); os testes trocam por um de teste.
pub trait BuscaCep: Send + Sync {
    /// Busca o CEP (8 digitos).
    fn buscar(&self, cep: String) -> FuturoCep;
}

/// A busca de CEP real, pela rede.
#[derive(Debug, Clone, Copy, Default)]
pub struct CepReal;

impl BuscaCep for CepReal {
    fn buscar(&self, cep: String) -> FuturoCep {
        Box::pin(async move { rustnf_app::cep::buscar(&cep, Duration::from_secs(8)).await })
    }
}

/// Futuro do "Testar" da chave do Stripe.
pub type FuturoStripe =
    Pin<Box<dyn Future<Output = Result<(), rustnf_app::stripe::api::ErroApi>> + Send + 'static>>;

/// Quem confere a chave restrita no Stripe. O real le uma sessao do Checkout (`rustnf_app::stripe::api::Api::testar`,
/// rede de verdade); os testes trocam por um de teste.
pub trait PingStripe: Send + Sync {
    /// Confere a `chave` (com a versao da API, se dada) sem mudar nada no Stripe.
    fn testar(&self, chave: Segredo, versao: Option<String>) -> FuturoStripe;
}

/// O Stripe de verdade.
#[derive(Debug, Clone, Copy, Default)]
pub struct StripeReal;

impl PingStripe for StripeReal {
    fn testar(&self, chave: Segredo, versao: Option<String>) -> FuturoStripe {
        Box::pin(async move {
            rustnf_app::stripe::api::Api::nova(chave, versao)
                .testar()
                .await
        })
    }
}

/// O Stripe dos testes que nao o trocam: nunca vai a rede, responde que nao respondeu.
#[derive(Debug, Clone, Copy, Default)]
pub struct StripeSemRede;

impl PingStripe for StripeSemRede {
    fn testar(&self, _chave: Segredo, _versao: Option<String>) -> FuturoStripe {
        Box::pin(async { Err(rustnf_app::stripe::api::ErroApi::Indisponivel) })
    }
}

/// Futuro da atualizacao da tabela da NCM.
pub type FuturoNcm = Pin<
    Box<
        dyn Future<Output = Result<rustnf_app::ncm::Atualizacao, rustnf_app::ncm::ErroAtualizacao>>
            + Send
            + 'static,
    >,
>;

/// A tabela da NCM da pasta de notas: carregar a gravada e atualizar pelo portal. O real mexe na tabela do processo
/// (`rustnf::ncm::usar_mais_nova`) e vai a rede; os testes trocam por um que nao mexe em nada.
pub trait TabelaNcm: Send + Sync {
    /// Poe em uso a tabela gravada na `pasta` de notas, se for mais nova (veja `rustnf_app::ncm::carregar_da_pasta`).
    ///
    /// # Errors
    ///
    /// O arquivo existe e nao e' a tabela, ou nao abre.
    fn carregar(&self, pasta: &str) -> Result<bool, rustnf_app::ncm::ErroAtualizacao>;
    /// Baixa do portal e instala na `pasta` de notas (veja `rustnf_app::ncm::atualizar`).
    fn atualizar(&self, pasta: String) -> FuturoNcm;
}

/// A tabela da NCM real: o arquivo da pasta e o Portal Unico.
#[derive(Debug, Clone, Copy, Default)]
pub struct NcmReal;

impl TabelaNcm for NcmReal {
    fn carregar(&self, pasta: &str) -> Result<bool, rustnf_app::ncm::ErroAtualizacao> {
        rustnf_app::ncm::carregar_da_pasta(pasta)
    }

    fn atualizar(&self, pasta: String) -> FuturoNcm {
        Box::pin(async move {
            rustnf_app::ncm::atualizar(&pasta, rustnf_app::ncm::URL_NCM, Duration::from_secs(120))
                .await
        })
    }
}

/// A tabela da NCM dos testes que nao a trocam: nada a carregar, e atualizar nao vai a rede.
#[derive(Debug, Clone, Copy, Default)]
pub struct NcmSemRede;

impl TabelaNcm for NcmSemRede {
    fn carregar(&self, _pasta: &str) -> Result<bool, rustnf_app::ncm::ErroAtualizacao> {
        Ok(false)
    }

    fn atualizar(&self, _pasta: String) -> FuturoNcm {
        Box::pin(async { Err(rustnf_app::ncm::ErroAtualizacao::Rede) })
    }
}

/// O teste de conexao real, com TLS mutuo.
#[derive(Debug, Clone, Copy, Default)]
pub struct ConexaoReal;

impl Conexao for ConexaoReal {
    fn testar(&self, preparo: Preparo) -> FuturoConexao {
        Box::pin(async move {
            match certificado::cliente(
                preparo.certificado,
                preparo.ambiente,
                preparo.algoritmo,
                preparo.tempo_limite,
                &preparo.leiaute,
                preparo.folga_relogio_s,
                &preparo.enderecos,
            ) {
                Ok(cliente) => cliente.testar().await,
                Err(e) => (false, frase(&e.to_string())),
            }
        })
    }
}

/// Os bytes do arquivo de configuracao como foram lidos: `None` = nunca lido; `Some(None)` = nao havia arquivo.
type Bytes = Option<Option<Vec<u8>>>;

/// O arquivo de configuracao lido, antes de valer.
struct Leitura {
    config: Config,
    arquivo: Option<PathBuf>,
    novo: bool,
    bytes: Bytes,
    inicio: Option<NaiveDate>,
}

/// O arquivo de configuracao lido de novo, que so' vale depois de [`Servicos::aceitar`].
pub struct Releitura {
    /// O que a tela mostraria.
    pub carga: Carga,
    antes: Bytes,
    bytes: Bytes,
    inicio: Option<NaiveDate>,
}

impl Preparo {
    /// Monta o preparo com o transporte que o chamador quiser (os testes usam um proprio).
    #[must_use]
    pub fn novo(
        certificado: Certificado,
        ambiente: u8,
        algoritmo: Algoritmo,
        tempo_limite: Duration,
    ) -> Self {
        Self {
            certificado,
            ambiente,
            algoritmo,
            tempo_limite,
            leiaute: rustnf::nfse::dps::LEIAUTE_AUTO.into(),
            pasta_notas: PathBuf::new(),
            folga_relogio_s: 60,
            enderecos: Enderecos::default(),
        }
    }

    /// O certificado aberto.
    #[must_use]
    pub fn certificado(&self) -> &Certificado {
        &self.certificado
    }

    /// Entrega o certificado a quem vai montar o cliente.
    #[must_use]
    pub fn into_certificado(self) -> Certificado {
        self.certificado
    }
}

/// O arquivo de configuracao mudou fora da janela depois que ela o leu (antes a janela gravava por cima, calada).
pub const AVISO_CONFIG_MUDOU: &str = "O arquivo de configuração foi mudado por outro programa depois que o rustnf o leu. Para não apagar essa mudança, nada foi gravado: feche e abra o rustnf (ou descarte as alterações) e faça de novo.";

/// Os servicos da interface.
pub struct Servicos {
    explicito: Option<PathBuf>,
    env: LerAmbiente,
    cofre: Arc<dyn Cofre>,
    cofre_desligado: bool,
    conexao: Arc<dyn Conexao>,
    relogio: Relogio,
    fabrica: Arc<dyn FabricaDeEmissor>,
    fabrica_nfe: Arc<dyn FabricaNfe>,
    abridor: Arc<dyn AbrirArquivos>,
    cep: Arc<dyn BuscaCep>,
    ncm: Arc<dyn TabelaNcm>,
    stripe: Arc<dyn PingStripe>,
    intervalo: Duration,
    calendario: Calendario,
    /// O arquivo de configuracao como estava na ultima leitura ou gravacao desta janela (`None` dentro = nao existia):
    /// salvar por cima de um arquivo que outro programa mudou depois disso perderia a mudanca dele.
    lido: Arc<std::sync::Mutex<Bytes>>,
    /// As NFS-e cujo XML esta janela ja leu: a chave e se ela e' de teste (`Servicos::notas_de_teste`).
    ambiente_das_notas: Arc<std::sync::Mutex<std::collections::HashMap<String, bool>>>,
}

/// A configuracao `b` grava noutra pasta de notas: outra empresa, ou outro arquivo da mesma.
#[cfg(windows)]
pub(crate) fn outra_pasta(a: &Config, b: &Config) -> bool {
    a.notas.pasta.trim() != b.notas.pasta.trim()
}

/// A configuracao `b` e' de outra empresa, com a pasta dela. A mesma empresa que muda so' a pasta (renomeou, a rede caiu) segue com o
/// que estava digitado na tela.
#[cfg(windows)]
pub(crate) fn outra_empresa(a: &Config, b: &Config) -> bool {
    outra_pasta(a, b) && (a.emitente.cnpj != b.emitente.cnpj || a.emitente.cpf != b.emitente.cpf)
}

/// A configuracao ja' diz de quem e' (a de fabrica, de antes da primeira leitura, nao).
#[cfg(windows)]
pub(crate) fn tem_empresa(c: &Config) -> bool {
    !c.emitente.cnpj.trim().is_empty() || !c.emitente.cpf.trim().is_empty()
}

/// Ha' alguma coisa em `nome`, na pasta de notas, mesmo que agora nao se leia (preso por outro programa, rede que piscou)?
pub(crate) fn ha_arquivo(c: &Config, nome: &str) -> bool {
    let pasta = c.notas.pasta.trim();
    !pasta.is_empty() && ha_em(Path::new(pasta), nome, |p| std::fs::metadata(p))
}

/// [`ha_arquivo`], com a consulta ao disco trocavel.
pub(crate) fn ha_em(
    pasta: &Path,
    nome: &str,
    ver: impl Fn(&Path) -> std::io::Result<std::fs::Metadata>,
) -> bool {
    use std::io::ErrorKind::NotFound;
    let arquivo = pasta.join(nome);
    // a rede que pisca responde "nao existe" uma vez: so' vale na segunda, com a pasta respondendo entre elas
    for _ in 0..2 {
        match ver(&arquivo) {
            Ok(m) => return m.is_dir() || m.len() > 0,
            Err(e) if e.kind() != NotFound => return true,
            Err(_) => {}
        }
        // a pasta que ainda nao nasceu: vale a primeira acima dela que existe. A juncao existe mesmo com o destino fora do ar, e sem
        // nenhuma a unidade ou o servidor esta' fora: "nao achei" nao quer dizer que nao ha'
        let acima = pasta
            .ancestors()
            .filter(|p| !p.as_os_str().is_empty())
            .find(|p| std::fs::symlink_metadata(p).is_ok());
        let responde = match acima {
            Some(p) => ver(p).is_ok(),
            None => pasta.is_relative(),
        };
        if !responde {
            return true;
        }
    }
    false
}

/// Apaga o rascunho `nome` da pasta de notas. Preso por outro programa, ele fica vazio: assim nao volta como rascunho de uma nota que
/// ja' saiu. Nao e' erro se ele nao existe.
///
/// # Errors
///
/// [`ErroTela::Pasta`]: o rascunho continua la', e volta quando a tela reabrir.
pub(crate) fn apagar_o_arquivo_do_rascunho(c: &Config, nome: &str) -> Result<(), ErroTela> {
    let pasta = c.notas.pasta.trim();
    if pasta.is_empty() {
        return Ok(());
    }
    let arquivo = Path::new(pasta).join(nome);
    if std::fs::remove_file(&arquivo).is_ok() || !ha_arquivo(c, nome) {
        return Ok(());
    }
    std::fs::write(&arquivo, b"").map_err(|_| ErroTela::Pasta)
}

/// O que um envio em andamento nao pode trocar no meio: quem emite e o ambiente da NFS-e, da NF-e e da NFC-e. A pasta sozinha nao
/// conta: a empresa que a renomeou refaz a tentativa ja' na pasta nova.
#[cfg(windows)]
pub(crate) fn outro_emissor(a: &Config, b: &Config) -> bool {
    a.emitente.cnpj != b.emitente.cnpj
        || a.emitente.cpf != b.emitente.cpf
        || a.sefin.ambiente != b.sefin.ambiente
        || a.nfe.ambiente != b.nfe.ambiente
        || a.nfce.ambiente != b.nfce.ambiente
}

impl Servicos {
    /// Os servicos de verdade: ambiente do processo, cofre do sistema (ou nenhum, com `RUSTNF_COFRE=desligado`),
    /// relogio do sistema e conexao real.
    #[must_use]
    pub fn do_sistema(config: Option<PathBuf>) -> Self {
        // o mesmo criterio de `cofre_conforme`: so' sem a variavel (ou vazia, ou `sistema`) o cofre esta ligado
        let desligado =
            std::env::var(VARIAVEL_COFRE).is_ok_and(|v| !matches!(v.trim(), "" | "sistema"));
        Self {
            explicito: config,
            env: Arc::new(|nome| std::env::var_os(nome)),
            cofre: Arc::from(cofre_do_ambiente()),
            cofre_desligado: desligado,
            conexao: Arc::new(ConexaoReal),
            relogio: Arc::new(Utc::now),
            fabrica: Arc::new(FabricaReal),
            fabrica_nfe: Arc::new(FabricaNfeReal),
            abridor: Arc::new(DoSistema),
            cep: Arc::new(CepReal),
            ncm: Arc::new(NcmReal),
            stripe: Arc::new(StripeReal),
            intervalo: INTERVALO_PADRAO,
            calendario: Arc::new(rustnf::reforma::calendario::definir_inicio_cobranca),
            lido: Arc::default(),
            ambiente_das_notas: Arc::default(),
        }
    }

    /// Troca quem aplica o inicio da cobranca (os testes anotam, sem mexer no processo).
    #[must_use]
    pub fn com_calendario(mut self, calendario: Calendario) -> Self {
        self.calendario = calendario;
        self
    }

    /// Troca a busca de CEP (os testes usam uma propria, sem rede).
    #[must_use]
    pub fn com_busca_cep(mut self, cep: Arc<dyn BuscaCep>) -> Self {
        self.cep = cep;
        self
    }

    /// Quem busca o endereco pelo CEP.
    #[must_use]
    pub fn busca_cep(&self) -> Arc<dyn BuscaCep> {
        Arc::clone(&self.cep)
    }

    /// Troca quem carrega e atualiza a tabela da NCM (os testes usam uma que nao mexe no processo nem vai a rede).
    #[must_use]
    pub fn com_tabela_ncm(mut self, ncm: Arc<dyn TabelaNcm>) -> Self {
        self.ncm = ncm;
        self
    }

    /// Quem carrega e atualiza a tabela da NCM.
    #[must_use]
    pub fn tabela_ncm(&self) -> Arc<dyn TabelaNcm> {
        Arc::clone(&self.ncm)
    }

    /// Troca quem confere a chave do Stripe (os testes usam um proprio, sem rede).
    #[must_use]
    pub fn com_stripe(mut self, stripe: Arc<dyn PingStripe>) -> Self {
        self.stripe = stripe;
        self
    }

    /// Quem confere a chave do Stripe.
    #[must_use]
    pub fn stripe(&self) -> Arc<dyn PingStripe> {
        Arc::clone(&self.stripe)
    }

    /// Os servicos com tudo trocavel, para os testes.
    #[must_use]
    pub fn com(
        config: Option<PathBuf>,
        env: LerAmbiente,
        cofre: Arc<dyn Cofre>,
        cofre_desligado: bool,
        conexao: Arc<dyn Conexao>,
        relogio: Relogio,
    ) -> Self {
        Self {
            explicito: config,
            env,
            cofre,
            cofre_desligado,
            conexao,
            relogio,
            fabrica: Arc::new(FabricaSemEmissor),
            fabrica_nfe: Arc::new(FabricaNfeSemTransporte),
            abridor: Arc::new(DoSistema),
            cep: Arc::new(CepReal),
            // os testes rodam em paralelo no mesmo processo: a tabela da NCM so' muda com `com_tabela_ncm`
            ncm: Arc::new(NcmSemRede),
            // os testes nunca vao a rede: o Stripe so' responde com `com_stripe`
            stripe: Arc::new(StripeSemRede),
            intervalo: INTERVALO_PADRAO,
            // os testes rodam em paralelo no mesmo processo: o inicio da cobranca so' muda com `com_calendario`
            calendario: Arc::new(|_| Ok(())),
            lido: Arc::default(),
            ambiente_das_notas: Arc::default(),
        }
    }

    /// O cofre esta desligado por `RUSTNF_COFRE=desligado`: a senha nao e' guardada.
    #[must_use]
    pub fn cofre_desligado(&self) -> bool {
        self.cofre_desligado
    }

    /// O instante de agora.
    #[must_use]
    pub fn agora(&self) -> DateTime<Utc> {
        (self.relogio)()
    }

    /// Quem testa a conexao.
    #[must_use]
    pub fn conexao(&self) -> Arc<dyn Conexao> {
        Arc::clone(&self.conexao)
    }

    /// O arquivo de configuracao em uso: `--config`, `RUSTNF_CONFIG` ou o local padrao.
    #[must_use]
    pub fn local_do_arquivo(&self) -> Option<PathBuf> {
        caminho_do_arquivo(self.explicito.as_deref(), &*self.env)
    }

    /// Le o arquivo de configuracao. Arquivo indicado que ainda nao existe nao e' erro: a tela comeca vazia e o
    /// cria ao salvar. Sintaxe errada e arquivo ilegivel sao erro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Configuracao`] se o arquivo existe e nao pode ser lido.
    pub fn carregar(&self) -> Result<Carga, ErroTela> {
        // ler, lembrar e aplicar o inicio da cobranca sob a MESMA trava de `salvar`: uma carga que leu o arquivo antes
        // de uma gravacao nao aplica o inicio velho por cima do novo
        let mut lido = self
            .lido
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let l = self.ler_o_arquivo()?;
        self.aplicar_calendario(l.inicio)?;
        *lido = l.bytes.clone();
        drop(lido);
        Ok(self.carga(l))
    }

    /// Le o arquivo de configuracao de novo SEM conta-lo como visto: entre a leitura e a hora em que a tela a mostra, um Salvar ainda
    /// recusa a mudanca de outro programa. Quem mostra a leitura chama [`Self::aceitar`] antes.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Configuracao`], como [`Self::carregar`].
    pub fn reler(&self) -> Result<Releitura, ErroTela> {
        let antes = (self.lido.lock())
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let l = self.ler_o_arquivo()?;
        let (bytes, inicio) = (l.bytes.clone(), l.inicio);
        Ok(Releitura {
            carga: self.carga(l),
            antes,
            bytes,
            inicio,
        })
    }

    /// A tela vai mostrar `r`: o arquivo passa a contar como visto, e o inicio da cobranca dele vale. `false` = esta janela gravou ou
    /// leu o arquivo depois daquela leitura, que ja' e' velha: nada muda.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Configuracao`] se o inicio da cobranca nao pode valer: o arquivo segue por ver.
    pub fn aceitar(&self, r: &Releitura) -> Result<bool, ErroTela> {
        let mut lido = self
            .lido
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *lido != r.antes {
            return Ok(false);
        }
        self.aplicar_calendario(r.inicio)?;
        *lido = r.bytes.clone();
        Ok(true)
    }

    fn ler_o_arquivo(&self) -> Result<Leitura, ErroTela> {
        let env = &*self.env;
        // os bytes ANTES da leitura: se outro programa grava entre as duas, o Salvar seguinte recusa
        let bytes = self.local_do_arquivo().map(|c| std::fs::read(c).ok());
        let (config, arquivo, novo) = match Config::carregar_com(self.explicito.as_deref(), env) {
            Ok((c, a)) => {
                let novo = a.is_none();
                (c, a, novo)
            }
            Err(ErroConfig::NaoEncontrado(Indicado::Opcao | Indicado::Variavel)) => {
                (Config::default(), None, true)
            }
            Err(e) => return Err(ErroTela::Configuracao(texto_da_configuracao(&e))),
        };
        // `[reforma]` nao tem campo na tela para mostrar o erro: o inicio da cobranca que nao serve (do arquivo ou da
        // variavel) impede a carga, em vez de as notas seguirem outro inicio caladas. Ele vale sozinho: outra variavel
        // ruim nao tira a dele
        let inicio = self
            .inicio_cobranca(&config)
            .map_err(|e| ErroTela::Configuracao(texto_da_configuracao(&e)))?;
        Ok(Leitura {
            config,
            arquivo,
            novo,
            bytes,
            inicio,
        })
    }

    /// O que a tela precisa da leitura, com a tabela da NCM da pasta dela.
    fn carga(&self, l: Leitura) -> Carga {
        let env = &*self.env;
        let (config, arquivo, novo) = (l.config, l.arquivo, l.novo);
        let (ambiente, variaveis, pasta) = match Efetiva::de(config.clone(), arquivo.clone(), env) {
            Ok(e) => (
                Ambiente::de_config(&e.config.sefin.ambiente),
                e.variaveis,
                e.config.notas.pasta,
            ),
            Err(_) => (
                Ambiente::de_config(&config.sefin.ambiente),
                Vec::new(),
                config.notas.pasta.clone(),
            ),
        };
        // a tabela da NCM gravada na pasta que nao abre deixa a embutida em uso; "Atualizar a tabela" grava outra por cima
        let ncm_nao_abriu = self.ncm.carregar(&pasta).is_err();
        Carga {
            config,
            arquivo,
            arquivo_novo: novo,
            variaveis,
            ambiente,
            ncm_nao_abriu,
        }
    }

    /// Confere e grava a configuracao (de forma atomica) no arquivo em uso.
    ///
    /// # Errors
    ///
    /// [`ErroTela::SemLocalDeConfiguracao`], [`ErroTela::Valor`] ou [`ErroTela::Gravacao`].
    pub fn salvar(&self, config: &Config) -> Result<(), ErroTela> {
        let destino = self
            .local_do_arquivo()
            .ok_or(ErroTela::SemLocalDeConfiguracao)?;
        // o inicio da cobranca e' conferido ANTES de gravar (com a variavel por cima): valor que nao serve nao chega ao
        // arquivo
        let inicio = self
            .inicio_cobranca(config)
            .map_err(|e| ErroTela::Valor(texto_da_configuracao(&e)))?;
        // conferir, gravar e lembrar sob a MESMA trava: duas gravacoes desta janela nao passam juntas pela conferencia
        // (antes a trava saia antes de gravar e a segunda sobrescrevia a primeira)
        let mut lido = self
            .lido
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(antes) = lido.as_ref() {
            // arquivo que nao le NAO e' arquivo ausente: antes os dois viravam `None` e a gravacao passava
            let agora = match std::fs::read(&destino) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return Err(ErroTela::Gravacao),
            };
            if agora != *antes {
                return Err(ErroTela::Valor(AVISO_CONFIG_MUDOU.into()));
            }
        }
        config.salvar(&destino).map_err(|e| match e {
            ErroConfig::Invalido { .. } => ErroTela::Valor(texto_da_configuracao(&e)),
            _ => ErroTela::Gravacao,
        })?;
        *lido = Some(std::fs::read(&destino).ok());
        // o inicio da cobranca gravado vale ja'; se nao der, a tela diz que o arquivo FOI gravado
        self.aplicar_calendario(inicio).map_err(|e| {
            ErroTela::Configuracao(format!(
                "A configuração foi gravada, mas o início da cobrança não pôde valer agora ({}). Feche e abra o programa.",
                e.texto()
            ))
        })
    }

    /// O inicio da cobranca que vale para `c`: a variavel `RUSTNF_INICIO_COBRANCA` por cima do arquivo.
    fn inicio_cobranca(&self, c: &Config) -> Result<Option<NaiveDate>, ErroConfig> {
        Efetiva::inicio_cobranca_com(c, &*self.env)
    }

    /// Troca o inicio da cobranca do processo (ja' conferido).
    fn aplicar_calendario(&self, inicio: Option<NaiveDate>) -> Result<(), ErroTela> {
        (self.calendario)(inicio).map_err(|e| {
            ErroTela::Configuracao(format!(
                "Valor inválido em [reforma] inicio_cobranca: {}.",
                e.mensagem
            ))
        })
    }

    /// A configuracao que vale de verdade: o arquivo com as variaveis `RUSTNF_*` por cima, como a linha de comando a
    /// usaria. Se alguma variavel nao serve, vale o arquivo.
    #[must_use]
    pub fn efetiva(&self, config: &Config) -> Config {
        Efetiva::de(config.clone(), self.local_do_arquivo(), &*self.env)
            .map_or_else(|_| config.clone(), |e| e.config)
    }

    /// Confere que a pasta das notas serve (cria se faltar).
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`].
    pub fn conferir_pasta(&self, pasta: &str) -> Result<(), ErroTela> {
        Notas::abrir(pasta).map(|_| ()).map_err(|_| ErroTela::Pasta)
    }

    fn chave(config: &Config) -> Option<String> {
        chave_do_certificado(&config.emitente, &config.sefin.pfx)
    }

    /// `Some(true)` se ha senha no cofre para o certificado, `Some(false)` se nao ha, `None` se o cofre nao
    /// respondeu (ou esta desligado).
    #[must_use]
    pub fn senha_guardada(&self, config: &Config) -> Option<bool> {
        let chave = Self::chave(config)?;
        match self.cofre.ler(&chave) {
            Ok(s) => Some(s.is_some()),
            Err(_) => None,
        }
    }

    /// A senha para abrir o certificado: a digitada, ou a do cofre.
    fn senha(&self, config: &Config, digitada: Option<&Segredo>) -> Result<Segredo, ErroTela> {
        if let Some(s) = digitada.filter(|s| !s.expor().is_empty()) {
            return Ok(Segredo::novo(s.expor().to_string()));
        }
        Self::chave(config)
            .and_then(|chave| self.cofre.ler(&chave).ok().flatten())
            .ok_or(ErroTela::SemSenha)
    }

    fn abrir(&self, config: &Config, digitada: Option<&Segredo>) -> Result<Certificado, ErroTela> {
        let pfx = config.sefin.pfx.trim();
        if pfx.is_empty() {
            return Err(ErroTela::SemCertificado);
        }
        let senha = self.senha(config, digitada)?;
        certificado::abrir(Path::new(pfx), &senha).map_err(|e| do_certificado(&e))
    }

    /// O estado do certificado configurado, para o rodape: arquivo, senha no cofre e validade.
    #[must_use]
    pub fn estado_do_certificado(&self, config: &Config) -> EstadoCertificado {
        let pfx = config.sefin.pfx.trim();
        if pfx.is_empty() {
            return EstadoCertificado::SemCertificado;
        }
        if !Path::new(pfx).is_file() {
            return EstadoCertificado::ArquivoNaoEncontrado;
        }
        match self.abrir(config, None) {
            Ok(c) => avaliar(&c, self.agora()),
            Err(ErroTela::SemSenha) => EstadoCertificado::SenhaNaoGuardada,
            Err(ErroTela::SenhaIncorreta) => EstadoCertificado::SenhaNaoConfere,
            Err(_) => EstadoCertificado::Ilegivel,
        }
    }

    /// O botao "Testar certificado": abre o `.pfx` com a senha digitada (ou a do cofre) e diz titular, documento e
    /// validade. Nao fala com a rede.
    ///
    /// # Errors
    ///
    /// [`ErroTela::SemCertificado`], [`ErroTela::SemSenha`], [`ErroTela::SenhaIncorreta`] ou
    /// [`ErroTela::Certificado`].
    pub fn testar_certificado(
        &self,
        config: &Config,
        digitada: Option<&Segredo>,
    ) -> Result<InfoCertificado, ErroTela> {
        let c = self.abrir(config, digitada)?;
        let doc = if config.emitente.cnpj.is_empty() {
            config.emitente.cpf.as_str()
        } else {
            config.emitente.cnpj.as_str()
        };
        Ok(testar(
            &c,
            Some(doc).filter(|d| !d.is_empty()),
            self.agora(),
        ))
    }

    /// Confere que a senha abre o certificado e a guarda no cofre.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Cofre`] se o cofre estiver desligado ou nao responder; os de [`Servicos::testar_certificado`].
    pub fn guardar_senha(&self, config: &Config, senha: &Segredo) -> Result<(), ErroTela> {
        if self.cofre_desligado {
            return Err(ErroTela::Cofre(ErroCofre::Desligado));
        }
        let chave = Self::chave(config).ok_or(ErroTela::SemChaveDoCofre)?;
        if senha.expor().is_empty() {
            return Err(ErroTela::SemSenha);
        }
        self.abrir(config, Some(senha))?;
        self.cofre.guardar(&chave, senha).map_err(ErroTela::Cofre)
    }

    /// Apaga a senha do cofre.
    ///
    /// # Errors
    ///
    /// [`ErroTela::SemChaveDoCofre`] ou [`ErroTela::Cofre`].
    pub fn apagar_senha(&self, config: &Config) -> Result<(), ErroTela> {
        let chave = Self::chave(config).ok_or(ErroTela::SemChaveDoCofre)?;
        self.cofre.apagar(&chave).map_err(ErroTela::Cofre)
    }

    /// Le o rascunho da Nova nota, na pasta de notas. Sem pasta, sem arquivo, arquivo ilegivel ou de versao
    /// desconhecida: `None` (a tela comeca vazia, sem erro).
    #[must_use]
    pub fn ler_rascunho(&self, config: &Config) -> Option<DadosNota> {
        use std::io::Read as _;
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return None;
        }
        let arquivo = std::fs::File::open(Path::new(pasta).join(rascunho::ARQUIVO)).ok()?;
        let mut bytes = Vec::new();
        arquivo
            .take(rascunho::LIMITE + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > rascunho::LIMITE {
            return None;
        }
        rascunho::decodificar(&bytes)
    }

    /// Grava o rascunho da Nova nota na pasta de notas, de forma atomica.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] se nao ha pasta ou nao foi possivel gravar.
    pub fn gravar_rascunho(&self, config: &Config, dados: &DadosNota) -> Result<(), ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        rustnf_app::atomico::gravar(
            &Path::new(pasta).join(rascunho::ARQUIVO),
            &rascunho::codificar(dados),
        )
        .map_err(|_| ErroTela::Pasta)
    }

    /// Apaga o rascunho (nao e' erro se ele nao existe).
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`]: o rascunho continua na pasta.
    pub fn apagar_rascunho(&self, config: &Config) -> Result<(), ErroTela> {
        apagar_o_arquivo_do_rascunho(config, rascunho::ARQUIVO)
    }

    /// Abre o certificado e reune o que o teste de conexao precisa.
    ///
    /// # Errors
    ///
    /// Os de [`Servicos::testar_certificado`].
    pub fn preparar_conexao(
        &self,
        config: &Config,
        digitada: Option<&Segredo>,
    ) -> Result<Preparo, ErroTela> {
        let c = self.abrir(config, digitada)?;
        let mut p = Preparo::novo(
            c,
            Ambiente::de_config(&config.sefin.ambiente).codigo(),
            config.sefin.algoritmo(),
            Duration::from_secs(config.sefin.tempo_limite_s),
        );
        p.leiaute = config.sefin.leiaute.clone();
        p.pasta_notas = PathBuf::from(&config.notas.pasta);
        p.folga_relogio_s = config.sefin.folga_relogio_s;
        p.enderecos = Enderecos::da_config(&config.sefin)
            .map_err(|e| ErroTela::Rede(frase(&e.to_string())))?;
        Ok(p)
    }
}

/// Texto da configuracao para a tela, sem o prefixo "configuracao:" das mensagens da biblioteca.
fn texto_da_configuracao(e: &ErroConfig) -> String {
    match e {
        ErroConfig::Leitura => {
            "Não foi possível ler o arquivo de configuração (ou ele passa de 1 MiB).".into()
        }
        ErroConfig::Sintaxe {
            linha: Some(l),
            mensagem,
        } => format!("O arquivo de configuração tem um erro na linha {l}: {mensagem}."),
        ErroConfig::Sintaxe {
            linha: None,
            mensagem,
        } => format!("O arquivo de configuração tem um erro: {mensagem}."),
        ErroConfig::Invalido {
            secao,
            campo,
            motivo,
        } => format!("Valor inválido em [{secao}] {campo}: {motivo}."),
        ErroConfig::Variavel { nome, motivo } => format!("Variável {nome}: {motivo}."),
        ErroConfig::Gravacao => "Não foi possível gravar o arquivo de configuração.".into(),
        _ => frase(&e.to_string()),
    }
}

#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_emissao;
#[cfg(test)]
mod testes_nfse_recebidas;
#[cfg(test)]
mod testes_produtos;
#[cfg(test)]
mod testes_recebidas;
