// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A pasta de notas: arquivos, sem banco.
//!
//! ```text
//! <pasta>/<AAAA>/<MM>/<chave>.xml   o XML da NFS-e autorizada que a Sefin devolve
//! <pasta>/indice.json               uma linha por nota (chave, numero, serie, data, valor, situacao, tomador)
//! <pasta>/estado.json               o ultimo numero de DPS usado em cada serie
//! <pasta>/sem_resposta/<serie>-<numero>-<ambiente>.json  a DPS enviada sem resposta da Sefin: a nota pode existir (veja [`SemResposta`])
//! <pasta>/recebidas/...             as NFS-e RECEBIDAS pelo ADN, separadas das emitidas (veja [`recebidas`])
//! <pasta>/aguardando/<id>.json     pedidos de agente que esperam a confirmacao de uma pessoa (veja [`crate::aguardando`])
//! <pasta>/pacotes/notas-AAAA-MM.zip o pacote do mes que o agente pediu (veja [`crate::emitidas`]); e' copia, pode ser apagado
//! <pasta>/trilha/AAAA-MM.jsonl    o registro de quem pediu o que (veja [`crate::trilha`])
//! <pasta>/cadastros/...             os cadastros de clientes e de servicos, para pedir a nota por apelido (veja [`crate::cadastros`])
//! ```
//!
//! Toda gravacao e' atomica (arquivo temporario na mesma pasta e `rename`) e protegida por uma trava de arquivo. O
//! numero da DPS so' avanca em nota autorizada ou recuperada ([`Notas::confirmar_numero`]). O caminho de cada XML e'
//! montado so' com a chave conferida: nada vindo de fora vira pedaco de caminho.

mod eventos;
mod filtro;
mod manutencao;
mod mes;
pub mod nfe;
mod pacote;
pub mod recebidas;
mod registro;
mod sem_resposta;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_manutencao;
#[cfg(test)]
mod testes_mes;
#[cfg(test)]
mod testes_pacote;
#[cfg(test)]
mod testes_totais;
mod totais;
pub(crate) mod trava;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use rustnf::chave_dfe;
use rustnf::nfse::leitura::chave_substituida;
use serde::{Deserialize, Serialize};

pub use eventos::{EventoGuardado, EVENTOS_DE_CANCELAMENTO};
pub use filtro::{chave_da_busca, sem_acento, Filtro};
pub(crate) use manutencao::campo as campo_csv;
pub use manutencao::{csv, Exportadas, Reindexado, INDICE_ANTERIOR, INDICE_ILEGIVEL, LISTA_CSV};
pub use mes::{NotasDoMes, Por};
pub use pacote::{
    frase_sem_ambiente, modelos_em_palavras, selecionar_mes, selecionar_mes_em, EmTeste,
    PacoteMontado, ResumoDoPacote, SelecaoDoMes,
};
pub use registro::{Registro, Situacao};
pub use sem_resposta::{frase_sem_resposta, SemResposta};
pub use totais::{dinheiro, plural, quantas, Totais};
pub use trava::BuscaExclusiva;

use crate::atomico;
use crate::erro::Erro;
use trava::Trava;

const INDICE: &str = "indice.json";
const ESTADO: &str = "estado.json";
/// Teto de leitura do indice e do estado: 64 MiB.
pub(crate) const LIMITE_LEITURA: u64 = 64 * 1024 * 1024;
/// Teto dos arquivos que o PROPRIO programa grava sem teto (o indice, o estado): so' segura a memoria. Com 64 MiB, a pasta que
/// passava de umas cem mil notas gravava o indice e nao o lia mais.
const LIMITE_DO_INDICE: u64 = 1024 * 1024 * 1024;
/// O servico de nuvem em cuja pasta sincronizada `pasta` esta, pelo nome das pastas do caminho. A trava da pasta de notas e' do
/// sistema operacional, e vale para uma maquina (ou para a pasta de rede): dois computadores que emitem na mesma pasta de
/// nuvem usam o mesmo numero, e um apaga o indice do outro.
#[must_use]
pub fn nuvem_da_pasta(pasta: &str) -> Option<&'static str> {
    pasta.split(['/', '\\']).find_map(|p| {
        let p = p.trim().to_lowercase();
        [
            ("onedrive", "OneDrive"),
            ("dropbox", "Dropbox"),
            ("google drive", "Google Drive"),
            ("googledrive", "Google Drive"),
            ("meu drive", "Google Drive"),
            ("my drive", "Google Drive"),
            ("icloud", "iCloud"),
        ]
        .into_iter()
        .find_map(|(comeco, nome)| p.starts_with(comeco).then_some(nome))
    })
}

/// A versao dos arquivos que este programa entende: a do arquivo de uma mais nova nao se regrava aqui, porque os campos que
/// esta nao conhece sumiriam calados ([`ler_versionado`]).
const VERSAO: u32 = 1;
/// Maior nDPS: 15 digitos.
pub(crate) const NUMERO_MAXIMO: u64 = 999_999_999_999_999;

/// Um numero de DPS reservado para uma emissao (ver [`Notas::reservar_numero`] e [`Notas::reservar_este`]): o arquivo
/// `reservas/<serie>-<numero>.reserva` travado pelo sistema. A reserva some ao sair do escopo, e tambem quando o
/// processo morre (o sistema solta a trava).
#[derive(Debug)]
pub struct NumeroReservado {
    arquivo: Option<(PathBuf, std::fs::File)>,
    pasta: PathBuf,
    serie: String,
    /// O numero.
    pub numero: u64,
}

tokio::task_local! {
    /// A reserva que quem chamou segura enquanto o futuro de [`NumeroReservado::valer_durante`] roda: `(pasta, serie,
    /// numero)`.
    static RESERVA_DO_CHAMADOR: (PathBuf, String, u64);
}

impl NumeroReservado {
    /// Roda `trabalho` com esta reserva valendo para ele: o [`Notas::reservar_este`] do mesmo numero, de dentro do
    /// `trabalho`, reconhece a reserva de quem chamou em vez de esbarrar nela. A reserva fica segura do comeco ao fim (antes
    /// ela era solta e reservada de novo, e outra emissao podia pegar o numero no meio).
    pub async fn valer_durante<F: std::future::Future>(&self, trabalho: F) -> F::Output {
        RESERVA_DO_CHAMADOR
            .scope(
                (self.pasta.clone(), self.serie.clone(), self.numero),
                trabalho,
            )
            .await
    }
}

impl Drop for NumeroReservado {
    fn drop(&mut self) {
        let Some((caminho, arquivo)) = self.arquivo.take() else {
            return;
        };
        // o arquivo so' se apaga sob a trava da pasta, onde toda reserva o abre: ninguem fica com o arquivo velho
        // aberto enquanto outro cria o novo no mesmo nome. Sem esperar por ela (o Drop roda dentro de tarefa assincrona
        // e segurava o fio ate' 5 s): ocupada, solta so' a reserva e o arquivo vazio fica, sem efeito (reservar o mesmo
        // numero reabre e trava o mesmo arquivo).
        let trava = Trava::se_livre(&self.pasta);
        drop(arquivo);
        if trava.is_some() {
            let _ = crate::disco::remove_file(caminho);
        }
    }
}

/// Por que a pasta de notas nao serviu. A mensagem nunca leva caminho de arquivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErroNotas {
    /// A chave de acesso nao e' uma chave valida de 50 posicoes (so' `0-9A-Z`).
    ChaveInvalida,
    /// A data de emissao nao comeca por `AAAA-MM`.
    DataInvalida,
    /// A serie nao tem de 1 a 5 digitos.
    SerieInvalida,
    /// O numero da DPS e' zero ou passa de 15 digitos.
    NumeroInvalido,
    /// Nao ha nota com essa chave.
    NaoEncontrada,
    /// A pasta e' vazia ou nao deu para cria-la.
    Pasta,
    /// Nao deu para ler um arquivo da pasta.
    Leitura,
    /// Nao deu para gravar.
    Gravacao,
    /// O indice ou o estado nao e' o JSON esperado.
    Corrompido,
    /// A pasta foi gravada por uma versao mais nova do programa.
    MaisNovo,
    /// O indice nao existe, e a pasta tem notas guardadas.
    IndiceSumiu,
    /// Outro processo segura a trava da pasta.
    Bloqueada,
    /// O proximo numero pedido ja foi usado nesta serie (confirmado ou guardado na pasta).
    NumeroJaUsado,
    /// O numero da NF-e ja esta com outra nota ou faixa inutilizada (ou a nota nao esta pendente).
    NumeroNfeOcupado,
    /// O numero de DPS pedido esta reservado agora por outra emissao (deste ou de outro processo).
    NumeroEmUso,
    /// O arquivo do cursor da distribuicao de DF-e nao e' um cursor.
    CursorIlegivel,
    /// O arquivo do cursor das NFS-e recebidas (`recebidas/cursor-*.json`) nao e' um cursor.
    CursorDaNfseIlegivel,
    /// Outra busca dos recebidos do mesmo interessado esta no ar (outra janela ou processo).
    BuscaEmAndamento,
    /// Outra carta de correcao desta pasta esta em envio (outra janela ou processo).
    CartaEmEnvio,
    /// Outro evento de entrega (ou um cancelamento de NF-e) desta pasta esta em envio (outra janela ou processo).
    EntregaEmEnvio,
    /// A SEFAZ tem esta nota com outro conteudo: o XML da pasta nao e' o dela.
    OutroConteudo,
}

impl fmt::Display for ErroNotas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ChaveInvalida => "notas: chave de acesso invalida",
            Self::DataInvalida => "notas: data de emissao invalida (esperado AAAA-MM-DD)",
            Self::SerieInvalida => "notas: serie invalida (1 a 5 digitos)",
            Self::NumeroInvalido => "notas: numero da DPS invalido (1 a 15 digitos)",
            Self::NaoEncontrada => "notas: nota nao encontrada na pasta",
            Self::Pasta => "notas: a pasta de notas nao existe e nao foi possivel cria-la",
            Self::Leitura => "notas: nao foi possivel ler a pasta de notas",
            Self::Gravacao => "notas: nao foi possivel gravar na pasta de notas",
            Self::Corrompido => {
                "notas: indice.json, estado.json ou uma anotacao de sem_resposta ilegivel; confira os arquivos da pasta"
            }
            Self::MaisNovo => {
                "notas: esta pasta foi gravada por uma versao mais nova do rustnf; atualize este programa antes de usa-la"
            }
            Self::IndiceSumiu => {
                "notas: a lista (indice.json) sumiu, e ha notas na pasta. Nada se perdeu: refaca a lista com `rustnf notas reindexar` \
                 (NFS-e), `rustnf nfe notas reindexar` ou `rustnf nfce notas reindexar`"
            }
            Self::Bloqueada => "notas: a pasta esta em uso por outro processo; tente de novo",
            Self::NumeroJaUsado => {
                "notas: esse numero de DPS ja foi usado nesta serie; o proximo so' pode ir para a frente"
            }
            Self::NumeroEmUso => {
                "notas: esse numero de DPS esta sendo emitido agora por outra emissao; espere ela terminar e confira a lista antes de tentar de novo"
            }
            Self::NumeroNfeOcupado => {
                "notas: esse numero de NF-e ja esta com uma nota (autorizada, denegada, cancelada, pendente ou em EPEC) ou inutilizado nesta serie"
            }
            Self::CursorIlegivel => {
                "notas: o cursor dos documentos recebidos (nfe/recebidas/cursor-*.json) esta ilegivel; nao o apague (recomecar do NSU zero pode bloquear o CNPJ por uma hora, cStat 656): restaure a copia ou peca ajuda"
            }
            Self::CursorDaNfseIlegivel => {
                "notas: o cursor das NFS-e recebidas (recebidas/cursor-*.json) esta ilegivel; nao o apague (recomecar do NSU zero rele tudo o que ja foi gravado): restaure a copia ou peca ajuda"
            }
            Self::CartaEmEnvio => {
                "notas: outra carta de correcao esta sendo enviada agora (outra janela ou processo); espere ela terminar e tente de novo"
            }
            Self::EntregaEmEnvio => {
                "notas: outro evento de entrega ou cancelamento de NF-e esta sendo enviado agora (outra janela ou processo); espere ele terminar e tente de novo"
            }
            Self::OutroConteudo => {
                "notas: a SEFAZ tem esta nota com outro conteudo, e o XML da pasta nao e' o que vale: baixe o autorizado no portal da SEFAZ com o certificado"
            }
            Self::BuscaEmAndamento => {
                "notas: outra busca dos documentos recebidos deste certificado esta em andamento (outra janela ou processo); espere ela terminar e tente de novo"
            }
        })
    }
}

impl std::error::Error for ErroNotas {}

impl ErroNotas {
    /// A lista da pasta sumiu, estragou ou nao se le agora. Quem ja' tem na mao o XML que a Sefin ou a SEFAZ registrou o guarda
    /// assim mesmo: refazer a lista o acha, e sem ele a nota cancelada voltava como autorizada.
    pub(crate) fn a_lista_nao_abre(self) -> bool {
        matches!(self, Self::IndiceSumiu | Self::Corrompido | Self::Leitura)
    }

    /// O `erro` e' da pasta ocupada por outro programa, ou que nao se le nem grava agora: o mesmo pedido, mais tarde, pode dar certo.
    #[must_use]
    pub fn passa_sozinho(erro: &Erro) -> bool {
        // a pasta vira `Erro::Entrada` com a frase dela, e so' a frase a separa do dado que esta' errado
        matches!(erro, Erro::Entrada(t)
            if [Self::Bloqueada, Self::Pasta, Self::Leitura, Self::Gravacao].iter().any(|e| *t == e.to_string()))
    }
}

impl From<ErroNotas> for Erro {
    fn from(e: ErroNotas) -> Self {
        match e {
            ErroNotas::NaoEncontrada => Self::NaoEncontrada(e.to_string()),
            _ => Self::Entrada(e.to_string()),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Indice {
    versao: u32,
    notas: Vec<Registro>,
    /// As chaves que notas desta pasta substituiram, estejam ou nao na lista. `None` = a lista e' de uma versao que nao anotava.
    #[serde(skip_serializing_if = "Option::is_none")]
    substituidas: Option<BTreeSet<String>>,
    /// A leitura das substituicoes falhou com uma nota velha entrando: a proxima nota, velha ou nova, tenta de novo.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    falta_ler: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Estado {
    versao: u32,
    /// Ultimo numero de DPS usado, por serie.
    series: BTreeMap<String, u64>,
}

/// A pasta de notas.
#[derive(Debug, Clone)]
pub struct Notas {
    pasta: PathBuf,
}

/// So' `0-9A-Z`, 50 posicoes e digitos verificadores certos. A conferencia da biblioteca ignora pontuacao; aqui nao,
/// porque a chave vira nome de arquivo.
fn chave_estrita(chave: &str) -> Result<&str, ErroNotas> {
    let forma = chave.len() == 50
        && chave
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    if !forma || chave_dfe::conferir(chave).is_err() {
        return Err(ErroNotas::ChaveInvalida);
    }
    Ok(chave)
}

/// `AAAA` e `MM` de uma data que comeca por `AAAA-MM`.
fn ano_e_mes(data: &str) -> Result<(&str, &str), ErroNotas> {
    let (ano, mes) = (data.get(0..4), data.get(5..7));
    match (ano, mes, data.get(4..5)) {
        (Some(a), Some(m), Some("-"))
            if a.bytes().all(|b| b.is_ascii_digit())
                && m.bytes().all(|b| b.is_ascii_digit())
                && (1..=12).contains(&m.parse::<u32>().unwrap_or(0))
                && a >= "2000" =>
        {
            Ok((a, m))
        }
        _ => Err(ErroNotas::DataInvalida),
    }
}

/// Serie sem zeros a esquerda, de 1 a 5 digitos.
fn serie_normal(serie: &str) -> Result<String, ErroNotas> {
    if serie.is_empty() || serie.len() > 5 || !serie.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroNotas::SerieInvalida);
    }
    Ok(serie
        .parse::<u32>()
        .map_err(|_| ErroNotas::SerieInvalida)?
        .to_string())
}

fn ler_json<T: for<'de> Deserialize<'de> + Default>(caminho: &Path) -> Result<T, ErroNotas> {
    match bytes_do_json(caminho)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| ErroNotas::Corrompido),
        None => Ok(T::default()),
    }
}

/// Como [`ler_json`], para o arquivo que leva a `versao`: a mais nova que `conhecida` e' [`ErroNotas::MaisNovo`], ainda que
/// o resto nao se entenda (uma situacao que so' ela tem, por exemplo). Lida so' depois do arquivo inteiro, a versao nao
/// era vista, e o arquivo passava por estragado: refeito aqui, perdia o que so' a mais nova sabe.
fn ler_versionado<T: for<'de> Deserialize<'de> + Default>(
    caminho: &Path,
    conhecida: u32,
) -> Result<T, ErroNotas> {
    #[derive(Deserialize)]
    struct SoAVersao {
        #[serde(default)]
        versao: u64,
    }
    let Some(bytes) = bytes_do_json(caminho)? else {
        return Ok(T::default());
    };
    let versao = serde_json::from_slice::<SoAVersao>(&bytes);
    if versao.is_ok_and(|v| v.versao > u64::from(conhecida)) {
        return Err(ErroNotas::MaisNovo);
    }
    serde_json::from_slice(&bytes).map_err(|_| ErroNotas::Corrompido)
}

/// Os bytes do arquivo; `None` = ele nao existe.
fn bytes_do_json(caminho: &Path) -> Result<Option<Vec<u8>>, ErroNotas> {
    let Some(f) = crate::disco::abrir_na_pasta(caminho).map_err(|_| ErroNotas::Leitura)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    f.take(LIMITE_DO_INDICE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ErroNotas::Leitura)?;
    if bytes.len() as u64 > LIMITE_DO_INDICE {
        return Err(ErroNotas::Corrompido);
    }
    Ok(Some(bytes))
}

/// O XML guardado em `caminho`. `None` = ele nao esta la, e' uma pasta, passa de `limite` bytes ou nem texto e'; o que existe e nao se le agora
/// e' erro: a nota dele nao pode sumir do indice que se refaz.
fn xml_se_ha(caminho: &Path, limite: u64) -> Result<Option<String>, ErroNotas> {
    let m = crate::disco::se_ha(caminho, |c| crate::disco::metadata(c));
    if m.map_err(|_| ErroNotas::Leitura)?
        .is_none_or(|m| m.is_dir() || m.len() > limite)
    {
        return Ok(None);
    }
    let bytes = crate::disco::bytes_se_ha(caminho).map_err(|_| ErroNotas::Leitura)?;
    Ok(bytes.and_then(|b| String::from_utf8(b).ok()))
}

fn gravar_json<T: Serialize>(caminho: &Path, valor: &T) -> Result<(), ErroNotas> {
    let texto = serde_json::to_string_pretty(valor).map_err(|_| ErroNotas::Gravacao)?;
    atomico::gravar(caminho, format!("{texto}\n").as_bytes()).map_err(|_| ErroNotas::Gravacao)
}

impl Notas {
    /// Abre a pasta, criando-a se faltar.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Pasta`] se o caminho for vazio ou a pasta nao puder ser criada.
    pub fn abrir(pasta: impl AsRef<Path>) -> Result<Self, ErroNotas> {
        let pasta = pasta.as_ref();
        if pasta.as_os_str().is_empty() {
            return Err(ErroNotas::Pasta);
        }
        crate::disco::create_dir_all(pasta).map_err(|_| ErroNotas::Pasta)?;
        Ok(Self {
            pasta: pasta.to_path_buf(),
        })
    }

    /// A pasta.
    #[must_use]
    pub fn pasta(&self) -> &Path {
        &self.pasta
    }

    /// O indice, com a conferencia do arquivo sumido: emitir com a lista sumida criava outra so' com a nota do momento, e as
    /// antigas (e os numeros delas) deixavam de aparecer.
    fn indice(&self) -> Result<Indice, ErroNotas> {
        let indice = self.indice_do_arquivo()?;
        if indice.notas.is_empty() {
            manutencao::conferir_se_o_indice_sumiu(&self.pasta, INDICE)?;
        }
        Ok(indice)
    }

    /// O indice como esta no arquivo; sem o arquivo, vazio.
    fn indice_do_arquivo(&self) -> Result<Indice, ErroNotas> {
        ler_versionado(&self.pasta.join(INDICE), VERSAO)
    }

    fn estado(&self) -> Result<Estado, ErroNotas> {
        ler_versionado(&self.pasta.join(ESTADO), VERSAO)
    }

    fn caminho_do_xml(&self, chave: &str, emissao: &str) -> Result<PathBuf, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let (ano, mes) = ano_e_mes(emissao)?;
        Ok(self.pasta.join(ano).join(mes).join(format!("{chave}.xml")))
    }

    /// Guarda o XML da NFS-e autorizada e poe (ou troca) a linha no indice. Guardar de novo a mesma chave troca o
    /// XML e a linha, mas uma nota que ja saiu de autorizada (cancelada, substituida, em analise fiscal) continua
    /// como estava. A nota que esta substituiu, se estiver no indice, passa a substituida.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::DataInvalida`], [`ErroNotas::SerieInvalida`] ou erro de pasta.
    pub fn guardar(&self, registro: &Registro, xml: &str) -> Result<(), ErroNotas> {
        let caminho = self.caminho_do_xml(&registro.chave, &registro.emissao)?;
        if !registro.serie.is_empty() {
            serie_normal(&registro.serie)?;
        }
        let _trava = Trava::obter(&self.pasta)?;
        let mut indice = match self.indice() {
            Err(e) if e.a_lista_nao_abre() => {
                // a lista sumiu com a nota no ar: o XML autorizado se guarda, e refazer a lista o acha com os outros
                atomico::gravar(&caminho, xml.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
                return Err(e);
            }
            r => r?,
        };
        // CALADO-OK: sem gravar a lista vazia agora, o XML autorizado ainda se tenta guardar, e a gravacao dela no fim da' o erro
        let _ = manutencao::a_lista_nasce_antes(&self.pasta.join(INDICE), &Indice::default());
        let mut novo = registro.clone();
        if let Some(i) = indice.notas.iter().position(|r| r.chave == novo.chave) {
            if indice.notas[i].situacao != Situacao::Autorizada {
                novo.situacao = indice.notas[i].situacao;
            }
            indice.notas.remove(i);
        }
        atomico::gravar(&caminho, xml.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        let lidas_agora = self.anotar_as_substituidas(&mut indice, &novo.emissao);
        let substituida = chave_substituida(xml);
        if let Some(anotadas) = &mut indice.substituidas {
            anotadas.extend(substituida.clone());
        }
        // a que esta substituiu, e esta mesma, se a substituta dela chegou antes
        let ja_substituida = (indice.substituidas.iter().flatten()).find(|c| **c == novo.chave);
        let perdem: BTreeSet<String> = substituida
            .into_iter()
            .chain(ja_substituida.cloned())
            .chain(lidas_agora)
            .collect();
        indice.versao = 1;
        indice.notas.push(novo);
        manutencao::tirar_as_substituidas(&mut indice.notas, &perdem);
        indice
            .notas
            .sort_by(|a, b| (&a.emissao, &a.chave).cmp(&(&b.emissao, &b.chave)));
        gravar_json(&self.pasta.join(INDICE), &indice)
    }

    /// Poe na lista que nao as tem (a de uma versao anterior) as chaves que as notas da pasta substituiram, lidas dos XML. So' quando
    /// entra uma nota mais velha que outra da lista: a emitida agora ninguem substituiu ainda, e nao espera por isso. Devolve as que
    /// acabou de ler: uma delas pode ter entrado na lista, como valida, quando a leitura falhou.
    fn anotar_as_substituidas(&self, indice: &mut Indice, emissao: &str) -> BTreeSet<String> {
        if indice.substituidas.is_some() {
            return BTreeSet::new();
        }
        if indice.notas.is_empty() {
            indice.substituidas = Some(BTreeSet::new());
            return BTreeSet::new();
        }
        if !indice.falta_ler && indice.notas.iter().all(|r| r.emissao.as_str() < emissao) {
            return BTreeSet::new();
        }
        let lidas: Result<Vec<Option<String>>, ErroNotas> = (indice.notas.iter())
            .map(|r| {
                let caminho = self.caminho_do_xml(&r.chave, &r.emissao)?;
                let xml = xml_se_ha(&caminho, manutencao::LIMITE_XML)?;
                Ok(xml.and_then(|xml| chave_substituida(&xml)))
            })
            .collect();
        match lidas {
            Ok(l) => {
                let todas: BTreeSet<String> = l.into_iter().flatten().collect();
                indice.substituidas = Some(todas.clone());
                indice.falta_ler = false;
                todas
            }
            // CALADO-OK: o XML que nao se leu agora nao impede de guardar a nota que a Sefin autorizou; a lista anota que falta
            // ler, e a proxima nota, ou refazer a lista, acerta a que entrou sem isso
            Err(_) => {
                indice.falta_ler = true;
                BTreeSet::new()
            }
        }
    }

    /// As notas do indice, da mais recente para a mais antiga.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`].
    pub fn listar(&self) -> Result<Vec<Registro>, ErroNotas> {
        let mut notas = self.indice()?.notas;
        notas.sort_by(|a, b| (&b.emissao, &b.chave).cmp(&(&a.emissao, &a.chave)));
        Ok(notas)
    }

    /// O XML guardado de uma nota.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] se a chave nao for uma chave valida (nada chega ao sistema de arquivos);
    /// [`ErroNotas::NaoEncontrada`] se nao estiver no indice.
    pub fn ler_xml(&self, chave: &str) -> Result<String, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let indice = self.indice()?;
        let registro = indice
            .notas
            .iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)?;
        let caminho = self.caminho_do_xml(&registro.chave, &registro.emissao)?;
        crate::disco::read_to_string(caminho).map_err(|_| ErroNotas::Leitura)
    }

    /// Onde esta o XML guardado de uma nota que consta do indice. O caminho e' montado so' com a chave conferida e a
    /// data do indice, nunca com texto vindo de fora.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`] (a nota nao consta do indice).
    pub fn caminho_do_xml_guardado(&self, chave: &str) -> Result<PathBuf, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let indice = self.indice()?;
        let registro = indice
            .notas
            .iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)?;
        self.caminho_do_xml(&registro.chave, &registro.emissao)
    }

    /// Guarda o DANFSe (PDF) de uma nota do indice ao lado do XML dela (`<chave>.pdf`), de forma atomica, e devolve o
    /// caminho. O PDF nao entra no indice nem na numeracao: [`Notas::listar`] nao o ve.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Gravacao`].
    pub fn guardar_danfse(&self, chave: &str, pdf: &[u8]) -> Result<PathBuf, ErroNotas> {
        let xml = self.caminho_do_xml_guardado(chave)?;
        let destino = xml.with_extension("pdf");
        atomico::gravar(&destino, pdf).map_err(|_| ErroNotas::Gravacao)?;
        Ok(destino)
    }

    /// Marca a nota como cancelada no indice.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn marcar_cancelada(&self, chave: &str) -> Result<(), ErroNotas> {
        self.definir_situacao(chave, Situacao::Cancelada)
    }

    /// Poe a situacao da nota no indice, sob a trava da pasta. Nao confere a transicao: quem chama decide (a
    /// atualizacao em lote nunca devolve a autorizada uma nota cancelada ou substituida).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn definir_situacao(&self, chave: &str, situacao: Situacao) -> Result<(), ErroNotas> {
        let chave = chave_estrita(chave)?;
        let _trava = Trava::obter(&self.pasta)?;
        let mut indice = self.indice()?;
        let registro = indice
            .notas
            .iter_mut()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)?;
        registro.situacao = situacao;
        gravar_json(&self.pasta.join(INDICE), &indice)
    }

    /// Troca a situacao da nota para `para` so' se a de AGORA, lida sob a trava da pasta, esta em `de` (ou ja e' `para`).
    /// E' o que usa quem leu a situacao antes e decidiu por ela: entre a leitura e a gravacao outro programa pode ter
    /// cancelado a nota, e a gravacao cega a devolvia a valer. Diz se a nota ficou em `para`.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] e os de leitura e gravacao.
    pub fn trocar_situacao(
        &self,
        chave: &str,
        de: &[Situacao],
        para: Situacao,
    ) -> Result<bool, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let _trava = Trava::obter(&self.pasta)?;
        let mut indice = self.indice()?;
        let registro = indice
            .notas
            .iter_mut()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)?;
        if registro.situacao == para {
            return Ok(true);
        }
        if !de.contains(&registro.situacao) {
            return Ok(false);
        }
        registro.situacao = para;
        gravar_json(&self.pasta.join(INDICE), &indice)?;
        Ok(true)
    }

    /// O proximo numero de DPS da serie: um acima do maior ja confirmado ou guardado; 1 numa serie nova. Nao
    /// reserva nada: o numero so' avanca em [`Notas::confirmar_numero`].
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`] ou erro de leitura.
    pub fn proximo_numero(&self, serie: &str) -> Result<u64, ErroNotas> {
        let serie = serie_normal(serie)?;
        let confirmado = self.estado()?.series.get(&serie).copied().unwrap_or(0);
        let guardado = self
            .indice()?
            .notas
            .iter()
            .filter(|r| serie_normal(&r.serie).is_ok_and(|s| s == serie))
            .filter_map(|r| r.numero_dps.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        Ok(confirmado.max(guardado).saturating_add(1))
    }

    /// O proximo numero de DPS da serie, RESERVADO para esta emissao: duas emissoes ao mesmo tempo, deste ou de outro
    /// processo, nunca pegam o mesmo numero (a Sefin devolveria a segunda como a nota da primeira). A escolha e a
    /// reserva sao feitas sob a trava da pasta, a mesma do [`Notas::confirmar_numero`]: o numero que outra emissao
    /// acabou de confirmar ja' conta. A reserva some quando o [`NumeroReservado`] sai do escopo (ou o processo morre);
    /// o numero so' avanca de vez em [`Notas::confirmar_numero`].
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::NumeroInvalido`], [`ErroNotas::Bloqueada`] ou erro de pasta.
    pub fn reservar_numero(&self, serie: &str) -> Result<NumeroReservado, ErroNotas> {
        self.reservar_numero_do_pedido(serie, None)
    }

    /// Como [`Notas::reservar_numero`]; com `do_pedido` (o ambiente e o resumo da chave de idempotencia), pula o numero que
    /// outra chave enviou e ainda nao sabe se virou nota.
    pub(crate) fn reservar_numero_do_pedido(
        &self,
        serie: &str,
        do_pedido: Option<(u8, &str)>,
    ) -> Result<NumeroReservado, ErroNotas> {
        let s = serie_normal(serie)?;
        let _trava = Trava::obter(&self.pasta)?;
        let inicio = self.proximo_numero(&s)?;
        for n in (inicio..=NUMERO_MAXIMO).take(10_000) {
            if let Some((ambiente, pedido)) = do_pedido {
                if self.e_de_outro_pedido(&s, n, ambiente, pedido)? {
                    continue;
                }
            }
            if let Some(r) = self.tentar_reservar(&s, n)? {
                return Ok(r);
            }
        }
        Err(ErroNotas::NumeroInvalido)
    }

    /// Reserva o `numero` de DPS dado (o do pedido que ja' traz numero, ou o de uma nova tentativa da mesma DPS).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NumeroEmUso`] se outra emissao o segura agora; [`ErroNotas::SerieInvalida`],
    /// [`ErroNotas::NumeroInvalido`], [`ErroNotas::Bloqueada`] ou erro de pasta.
    pub fn reservar_este(&self, serie: &str, numero: u64) -> Result<NumeroReservado, ErroNotas> {
        let s = serie_normal(serie)?;
        if numero == 0 || numero > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let do_chamador = RESERVA_DO_CHAMADOR
            .try_with(|(pasta, serie, n)| *pasta == self.pasta && *serie == s && *n == numero)
            .unwrap_or(false);
        if do_chamador {
            // quem chamou ja' segura este numero (ver `NumeroReservado::valer_durante`): nada a travar de novo
            return Ok(NumeroReservado {
                arquivo: None,
                pasta: self.pasta.clone(),
                serie: s,
                numero,
            });
        }
        let _trava = Trava::obter(&self.pasta)?;
        self.tentar_reservar(&s, numero)?
            .ok_or(ErroNotas::NumeroEmUso)
    }

    /// Com a trava da pasta segura: trava o arquivo de reserva do numero, ou `None` se outra emissao o segura.
    fn tentar_reservar(&self, serie: &str, n: u64) -> Result<Option<NumeroReservado>, ErroNotas> {
        let pasta = self.pasta.join("reservas");
        crate::disco::create_dir_all(&pasta).map_err(|_| ErroNotas::Gravacao)?;
        let caminho = pasta.join(format!("{serie}-{n}.reserva"));
        let arquivo = trava::abrir(&caminho)?;
        match arquivo.try_lock() {
            Ok(()) => Ok(Some(NumeroReservado {
                arquivo: Some((caminho, arquivo)),
                pasta: self.pasta.clone(),
                serie: serie.to_string(),
                numero: n,
            })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(_)) => Err(ErroNotas::Gravacao),
        }
    }

    /// Registra que o `numero` de DPS foi usado numa nota autorizada ou recuperada. Nunca volta atras: numero menor
    /// ou igual ao ja confirmado nao muda nada.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::NumeroInvalido`] ou erro de pasta.
    pub fn confirmar_numero(&self, serie: &str, numero: u64) -> Result<(), ErroNotas> {
        let serie = serie_normal(serie)?;
        if numero == 0 || numero > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let _trava = Trava::obter(&self.pasta)?;
        let mut estado = self.estado()?;
        let atual = estado.series.entry(serie).or_insert(0);
        if numero > *atual {
            *atual = numero;
            estado.versao = 1;
            gravar_json(&self.pasta.join(ESTADO), &estado)?;
        }
        Ok(())
    }

    /// Faz a serie continuar em `proximo`: para quem ja emitia por outro sistema, o numero seguinte a ultima DPS de
    /// la. So' anda para a frente: `proximo` abaixo do [`Notas::proximo_numero`] de agora seria um numero ja usado, e
    /// a Sefin devolveria a nota antiga em vez de autorizar uma nova.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::NumeroInvalido`], [`ErroNotas::NumeroJaUsado`] ou erro de pasta.
    pub fn definir_proximo(&self, serie: &str, proximo: u64) -> Result<(), ErroNotas> {
        let normal = serie_normal(serie)?;
        if proximo == 0 || proximo > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let _trava = Trava::obter(&self.pasta)?;
        if proximo < self.proximo_numero(serie)? {
            return Err(ErroNotas::NumeroJaUsado);
        }
        let mut estado = self.estado()?;
        let atual = estado.series.entry(normal).or_insert(0);
        if proximo - 1 > *atual {
            *atual = proximo - 1;
            estado.versao = 1;
            gravar_json(&self.pasta.join(ESTADO), &estado)?;
        }
        Ok(())
    }
}
