// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A pasta de notas da NF-e (modelo 55): arquivos, sem banco, DENTRO da mesma `[notas].pasta` da NFS-e e separada dela.
//!
//! ```text
//! <pasta>/nfe/<AAAA>/<MM>/<chave>-procNFe.xml                  o nfeProc (NF-e mais o protocolo): autorizada, denegada
//! <pasta>/nfe/<AAAA>/<MM>/<chave>-NFe.xml                      a NF-e assinada, gravada ANTES de ir a rede (pendente)
//! <pasta>/nfe/<AAAA>/<MM>/<chave>-<tipo>-<seq>-procEventoNFe.xml   cada evento registrado (cancelamento, carta, EPEC)
//! <pasta>/nfe/inutilizacao/<AAAA>/<serie>-<inicio>-<fim>-procInutNFe.xml   cada faixa inutilizada
//! <pasta>/nfe/inutilizacao/<AAAA>/<serie>-<inicio>-<fim>-homologacao-procInutNFe.xml   a faixa inutilizada em teste
//! <pasta>/nfe/inutilizacao/<AAAA>/<serie>-<numero>-<chave>-NFe.xml         a NF-e assinada da substituida inutilizada
//! <pasta>/nfce/recusadas/<chave>-NFe.xml                       a NFC-e off-line como foi entregue, se saiu corrigida ou recusada (539)
//! <pasta>/nfe/indice.json                                      uma linha por nota e por faixa inutilizada
//! <pasta>/nfe/estado.json                                      o ultimo numero consumido em cada serie, por ambiente
//! <pasta>/nfe/recebidas/...                                    os documentos RECEBIDOS (distribuicao de DF-e), em [`recebidas`]
//! ```
//!
//! Toda gravacao e' atomica (arquivo temporario na mesma pasta e `rename`) e protegida por uma trava de arquivo. O nome
//! de cada arquivo vem so' da chave conferida: nada vindo de fora vira pedaco de caminho.
//!
//! # A numeracao
//!
//! * Nota AUTORIZADA, DENEGADA (e a cancelada, que foi autorizada antes) **gasta** o numero: a SEFAZ o guarda na base e
//!   recusa outro igual (MOC 7.00, Anexo I, regras 2B08-10 e 2B08-20, rejeicao 539 para o mesmo numero com outra chave; 2B08-40,
//!   rejeicao 205, para a denegada; 2B08-30, rejeicao 218, para a cancelada).
//! * Nota REJEITADA **nao gasta**: a regra de duplicidade so' olha a NF-e "ja cadastrada" e a Visao Geral (4.2, consumo
//!   indevido) manda corrigir a causa e reenviar. Por isso a rejeitada sai da pasta e o numero volta a estar livre (o MOC nao
//!   diz isso numa frase so': e' o que as duas regras juntas mostram).
//! * Numero PULADO, que nao vai mais ser usado, se INUTILIZA (MOC 7.00, Visao Geral, 5.3; rejeicao 206 se alguem tentar
//!   emiti-lo depois, regra 3B08-100).
//! * Homologacao e producao numeram SEPARADAS (`numeracao.rs`): a nota de teste nao gasta numero da producao.
//! * Nota PENDENTE (enviada sem resultado) conta como gasta ate se saber: ela pode ter sido autorizada.

mod arquivos;
mod manutencao;
mod numeracao;
pub mod recebidas;
mod registro;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_manutencao;
#[cfg(test)]
mod testes_numeracao;

use std::path::{Path, PathBuf};

use rustnf::chave_dfe;
use rustnf::nfe::vigencias::Ambiente;
use serde::{Deserialize, Serialize};

pub(crate) use manutencao::protocolo_epec;
pub use manutencao::{csv, Exportadas, Filtro, INDICE_ANTERIOR, INDICE_ILEGIVEL, LISTA_CSV};
pub use numeracao::{ambiente_de, faixas, Ocupante};
pub use recebidas::{NotasRecebidas, ParaReler, Recebida, SituacaoRecebida};
pub use registro::{EventoGuardado, Inutilizacao, Registro, Situacao};

use numeracao::{numero_da_serie, ocupante_em, Estado};

pub(crate) use super::trava::BuscaExclusiva as VezDeEnviar;
use super::{ano_e_mes, ler_versionado, ErroNotas, VERSAO};
use crate::atomico;
use crate::erro::Erro;

const INDICE: &str = "indice.json";
const INUTILIZACAO: &str = "inutilizacao";
/// Onde fica a NF-e assinada da nota cujo numero ficou pulado numa UF que nao inutiliza mais.
const PULADAS: &str = "puladas";
/// O que o nome do arquivo da faixa inutilizada em homologacao leva a mais.
const FAIXA_DE_TESTE: &str = "-homologacao";
/// Maior `nNF`: 9 digitos.
const NUMERO_MAXIMO: u64 = 999_999_999;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Indice {
    versao: u32,
    notas: Vec<Registro>,
    inutilizacoes: Vec<Inutilizacao>,
}

impl Indice {
    /// Acerta a nota autorizada que um EPEC trocou pelo que ha dele. Cancelado ou denegado, ela e' a unica da venda: solta-se, e
    /// nada mais manda cancela-la. Sem resposta, ou com a NF-e dele recusada, ela o diz ([`Registro::epec_sem_resposta`]). A que ainda esta pendente segue
    /// presa: solta, ela seria reenviada.
    fn acertar_as_trocadas(&mut self) {
        // a linha pode so' ter a recusa, sem a marca
        for r in &mut self.notas {
            r.ja_recusada |= r.situacao == Situacao::Epec && !r.recusa.is_empty();
        }
        let trocada =
            |r: &Registro| r.situacao == Situacao::Autorizada && !r.substituida_por.is_empty();
        if !self.notas.iter().any(trocada) {
            return;
        }
        let situacoes: std::collections::HashMap<String, (Situacao, bool)> = self
            .notas
            .iter()
            .map(|r| (r.chave.clone(), (r.situacao, r.ja_recusada)))
            .collect();
        for r in self.notas.iter_mut().filter(|r| trocada(r)) {
            let do_epec = situacoes.get(&r.substituida_por);
            r.epec_sem_resposta = matches!(do_epec, Some((Situacao::Pendente, _) | (_, true)));
            if matches!(do_epec, Some((Situacao::Cancelada | Situacao::Denegada, _))) {
                r.substituida_por.clear();
            }
        }
    }
}

/// A pasta de notas da NF-e.
#[derive(Debug, Clone)]
pub struct NotasNfe {
    pasta: PathBuf,
    /// O modelo da pasta: `"55"` (`nfe/`) ou `"65"` (`nfce/`). Cada modelo tem indice, estado e numeracao proprios.
    modelo: &'static str,
}

/// 44 posicoes (letra so' no CNPJ alfanumerico), digito verificador e emitente certos e modelo 55: a chave vira nome de arquivo.
pub(crate) fn chave_estrita(chave: &str) -> Result<&str, ErroNotas> {
    chave_do_modelo(chave, "55")
}

/// Como [`chave_estrita`], para o modelo dado (`"55"` ou `"65"`).
pub(crate) fn chave_do_modelo<'a>(chave: &'a str, modelo: &str) -> Result<&'a str, ErroNotas> {
    // a biblioteca ignora pontuacao, prefixo e minuscula; aqui a chave tem de estar limpa
    let forma = chave.len() == 44 && chave_dfe::limpar(chave) == chave;
    let valida = forma
        && chave_dfe::decompor(chave, true)
            .map(|c| c.valida() && c.modelo == modelo)
            .unwrap_or(false);
    if valida {
        Ok(chave)
    } else {
        Err(ErroNotas::ChaveInvalida)
    }
}

/// Serie da NF-e: de 0 a 999, sem zeros a esquerda.
pub(crate) fn serie_nfe(serie: &str) -> Result<String, ErroNotas> {
    if serie.is_empty() || serie.len() > 3 || !serie.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroNotas::SerieInvalida);
    }
    Ok(serie
        .parse::<u32>()
        .map_err(|_| ErroNotas::SerieInvalida)?
        .to_string())
}

/// O fim do nome do arquivo de um evento da nota.
fn sufixo_do_evento(tipo: &str, seq: u32) -> Result<String, ErroNotas> {
    if tipo.len() != 6 || !tipo.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErroNotas::Gravacao);
    }
    Ok(format!("{tipo}-{seq}-procEventoNFe.xml"))
}

fn gravar_json<T: Serialize>(caminho: &Path, valor: &T) -> Result<(), ErroNotas> {
    let texto = serde_json::to_string_pretty(valor).map_err(|_| ErroNotas::Gravacao)?;
    atomico::gravar(caminho, format!("{texto}\n").as_bytes()).map_err(|_| ErroNotas::Gravacao)
}

/// O protocolo do `nfeProc` traz o resumo (`digVal`) da nota? So' ele prova, na nota marcada com outro conteudo, que o XML daqui e' o
/// dela; o vazio nao prova nada.
fn tem_resumo(nfe_proc: &str) -> bool {
    nfe_proc
        .split_once("digVal>")
        .is_some_and(|(_, resto)| !resto.trim_start().starts_with('<'))
}

impl NotasNfe {
    /// Abre `<raiz>/nfe`, criando-a se faltar. `raiz` e' a `[notas].pasta`.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Pasta`] se o caminho for vazio ou a pasta nao puder ser criada.
    pub fn abrir(raiz: impl AsRef<Path>) -> Result<Self, ErroNotas> {
        Self::abrir_modelo(raiz.as_ref(), "nfe", "55")
    }

    /// Abre `<raiz>/nfce`, a pasta da NFC-e (modelo 65): indice, estado e numeracao PROPRIOS, sem tocar o que a NF-e
    /// (modelo 55) guardou em `<raiz>/nfe`. A serie 1 do 65 e a serie 1 do 55 sao sequencias distintas.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Pasta`] se o caminho for vazio ou a pasta nao puder ser criada.
    pub fn abrir_nfce(raiz: impl AsRef<Path>) -> Result<Self, ErroNotas> {
        Self::abrir_modelo(raiz.as_ref(), "nfce", "65")
    }

    fn abrir_modelo(raiz: &Path, nome: &str, modelo: &'static str) -> Result<Self, ErroNotas> {
        if raiz.as_os_str().is_empty() {
            return Err(ErroNotas::Pasta);
        }
        let pasta = raiz.join(nome);
        crate::disco::create_dir_all(&pasta).map_err(|_| ErroNotas::Pasta)?;
        Ok(Self { pasta, modelo })
    }

    /// O modelo da pasta: `"55"` ou `"65"`.
    #[must_use]
    pub fn modelo(&self) -> &'static str {
        self.modelo
    }

    /// A chave conferida (so' digitos, 44 posicoes, DV, emitente e o modelo DESTA pasta).
    pub(crate) fn chave<'a>(&self, chave: &'a str) -> Result<&'a str, ErroNotas> {
        chave_do_modelo(chave, self.modelo)
    }

    /// A pasta `nfe`.
    #[must_use]
    pub fn pasta(&self) -> &Path {
        &self.pasta
    }

    /// A pasta dos documentos RECEBIDOS (`nfe/recebidas`), separada das notas emitidas.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Pasta`] se ela nao puder ser criada.
    pub fn recebidas(&self) -> Result<NotasRecebidas, ErroNotas> {
        if self.modelo != "55" {
            return Err(ErroNotas::Pasta);
        }
        NotasRecebidas::abrir(&self.pasta)
    }

    /// O indice, com a conferencia do arquivo sumido: emitir com a lista sumida criava outra so' com a nota do momento, e as
    /// antigas (e os numeros delas) deixavam de aparecer.
    fn indice(&self) -> Result<Indice, ErroNotas> {
        let indice = self.indice_do_arquivo()?;
        if indice.notas.is_empty() {
            super::manutencao::conferir_se_o_indice_sumiu(&self.pasta, INDICE)?;
        }
        Ok(indice)
    }

    /// O indice como esta no arquivo; sem o arquivo, vazio.
    fn indice_do_arquivo(&self) -> Result<Indice, ErroNotas> {
        let mut indice: Indice = ler_versionado(&self.pasta.join(INDICE), VERSAO)?;
        for f in indice
            .inutilizacoes
            .iter_mut()
            .filter(|f| f.ambiente.is_empty())
        {
            // a linha de antes nao dizia o ambiente: quem diz e' o XML guardado
            f.ambiente = self.ambiente_da_faixa(f).into();
        }
        indice.acertar_as_trocadas();
        Ok(indice)
    }

    fn gravar_indice(&self, mut indice: Indice) -> Result<(), ErroNotas> {
        indice.versao = 1;
        indice
            .notas
            .sort_by(|a, b| (&a.emissao, &a.chave).cmp(&(&b.emissao, &b.chave)));
        indice
            .inutilizacoes
            .sort_by(|a, b| (&a.serie, a.inicio).cmp(&(&b.serie, b.inicio)));
        self.gravar_as_substituicoes(&indice)?;
        self.gravar_as_canceladas_sem_evento(&indice)?;
        gravar_json(&self.pasta.join(INDICE), &indice)
    }

    fn dos_arquivos(&self, r: &Registro) -> Result<PathBuf, ErroNotas> {
        self.chave(&r.chave)?;
        let (ano, mes) = ano_e_mes(&r.emissao)?;
        Ok(self.pasta.join(ano).join(mes))
    }

    fn caminho(&self, r: &Registro, sufixo: &str) -> Result<PathBuf, ErroNotas> {
        Ok(self
            .dos_arquivos(r)?
            .join(format!("{}-{sufixo}", self.chave(&r.chave)?)))
    }

    /// Onde esta (ou estaria) o `nfeProc` da nota.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::DataInvalida`].
    pub fn caminho_do_proc(&self, chave: &str) -> Result<PathBuf, ErroNotas> {
        self.caminho(&self.registro(chave)?, "procNFe.xml")
    }

    fn caminho_da_assinada(&self, r: &Registro) -> Result<PathBuf, ErroNotas> {
        self.caminho(r, "NFe.xml")
    }

    fn caminho_do_evento(&self, r: &Registro, tipo: &str, seq: u32) -> Result<PathBuf, ErroNotas> {
        self.caminho(r, &sufixo_do_evento(tipo, seq)?)
    }

    /// Guarda o XML que a SEFAZ ja' registrou quando a lista nao abre ([`ErroNotas::a_lista_nao_abre`]): ao lado do XML da nota,
    /// procurado nas pastas dos meses, porque so' a lista diria em qual ele esta. Refazer a lista o acha. A nota que nao esta na pasta
    /// nao tem onde guardar.
    fn guardar_sem_a_lista(&self, chave: &str, sufixo: &str, xml: &str) -> Result<(), ErroNotas> {
        let chave = self.chave(chave)?;
        for ano in super::manutencao::subpastas(&self.pasta, 4)? {
            for mes in super::manutencao::subpastas(&ano, 2)? {
                for da_nota in ["NFe.xml", "procNFe.xml"] {
                    let da_nota = mes.join(format!("{chave}-{da_nota}"));
                    if crate::disco::ha(&da_nota).map_err(|_| ErroNotas::Leitura)? {
                        return atomico::gravar(
                            &mes.join(format!("{chave}-{sufixo}")),
                            xml.as_bytes(),
                        )
                        .map_err(|_| ErroNotas::Gravacao);
                    }
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------------------------------------- consulta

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

    /// As faixas inutilizadas, da serie e da faixa menores para as maiores.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`].
    pub fn inutilizacoes(&self) -> Result<Vec<Inutilizacao>, ErroNotas> {
        Ok(self.indice()?.inutilizacoes)
    }

    /// A linha do indice de uma nota.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn registro(&self, chave: &str) -> Result<Registro, ErroNotas> {
        let chave = self.chave(chave)?;
        self.indice()?
            .notas
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)
    }

    /// As notas pendentes (enviadas sem resultado) e as em EPEC (a transmitir), da mais antiga para a mais nova.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`].
    pub fn a_resolver(&self) -> Result<Vec<Registro>, ErroNotas> {
        let mut v: Vec<Registro> = self
            .indice()?
            .notas
            .into_iter()
            .filter(|r| matches!(r.situacao, Situacao::Pendente | Situacao::Epec))
            .collect();
        v.sort_by(|a, b| (a.desde, &a.chave).cmp(&(b.desde, &b.chave)));
        Ok(v)
    }

    /// O XML que ha da nota: o `nfeProc` se ja existe, senao a NF-e assinada guardada (a pendente).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Leitura`].
    pub fn ler_xml(&self, chave: &str) -> Result<String, ErroNotas> {
        let r = self.registro(chave)?;
        let proc = self.caminho(&r, "procNFe.xml")?;
        let caminho = if crate::disco::ha(&proc).map_err(|_| ErroNotas::Leitura)? {
            proc
        } else if r.outro_conteudo {
            return Err(ErroNotas::OutroConteudo);
        } else {
            self.caminho_da_assinada(&r)?
        };
        crate::disco::read_to_string(caminho).map_err(|_| ErroNotas::Leitura)
    }

    /// A NF-e assinada guardada (a que se reenvia), ou `None` se a nota ja tem o `nfeProc` e ela foi apagada.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou, no arquivo que existe e nao se le', [`ErroNotas::Leitura`].
    pub fn ler_assinada(&self, chave: &str) -> Result<Option<String>, ErroNotas> {
        let r = self.registro(chave)?;
        // CALADO-OK: o arquivo estragado, que nem texto e', nao serve para reenviar: e' como se nao estivesse la, e a consulta segue
        Ok((self.bytes_da_assinada(&r)?).and_then(|b| String::from_utf8(b).ok()))
    }

    /// O XML que ha da nota, a assinada ou o `nfeProc`: `None` = nenhum dos dois esta na pasta.
    pub(crate) fn xml_da_nota(&self, r: &Registro) -> Result<Option<String>, ErroNotas> {
        // CALADO-OK: a assinada estragada nao diz nada, e o `nfeProc` pode estar bom
        let assinada = (self.bytes_da_assinada(r)?).and_then(|b| String::from_utf8(b).ok());
        if assinada.is_some() {
            return Ok(assinada);
        }
        let proc = crate::disco::bytes_se_ha(&self.caminho(r, "procNFe.xml")?);
        Ok(proc
            .map_err(|_| ErroNotas::Leitura)?
            .and_then(|b| String::from_utf8(b).ok()))
    }

    fn bytes_da_assinada(&self, r: &Registro) -> Result<Option<Vec<u8>>, ErroNotas> {
        let caminho = self.caminho_da_assinada(r)?;
        crate::disco::se_ha(&caminho, |c| crate::disco::read(c)).map_err(|_| ErroNotas::Leitura)
    }

    /// O `nfeProc` guardado (so' autorizada, denegada, cancelada ou EPEC ja transmitida).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Leitura`].
    pub fn ler_proc(&self, chave: &str) -> Result<String, ErroNotas> {
        let caminho = self.caminho_do_proc(chave)?;
        crate::disco::read_to_string(caminho).map_err(|_| ErroNotas::Leitura)
    }

    /// A vez das cartas de correcao da pasta, do ler a sequencia ate guardar o evento: duas cartas ao mesmo tempo (a
    /// janela e a linha de comando) pegariam a mesma sequencia e a SEFAZ recusaria a segunda. Sem esperar: a outra
    /// recebe [`ErroNotas::CartaEmEnvio`] na hora.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::CartaEmEnvio`] se outra carta segura a vez; [`ErroNotas::Gravacao`] se a trava nao abre.
    pub(crate) fn vez_da_carta(&self) -> Result<super::trava::BuscaExclusiva, ErroNotas> {
        super::trava::BuscaExclusiva::obter(&self.pasta.join(".carta.trava")).map_err(|e| {
            if e == ErroNotas::BuscaEmAndamento {
                ErroNotas::CartaEmEnvio
            } else {
                e
            }
        })
    }

    /// A vez dos eventos de entrega e do cancelamento da NF-e, do ler a pasta ate guardar o evento: dois comprovantes ao
    /// mesmo tempo pegariam a mesma sequencia, e o cancelamento da nota conferiria a entrega valendo antes de o comprovante
    /// em envio ser guardado. Sem esperar: o outro recebe [`ErroNotas::EntregaEmEnvio`] na hora.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::EntregaEmEnvio`] se outro envio segura a vez; [`ErroNotas::Gravacao`] se a trava nao abre.
    pub(crate) fn vez_da_entrega(&self) -> Result<super::trava::BuscaExclusiva, ErroNotas> {
        super::trava::BuscaExclusiva::obter(&self.pasta.join(".entrega.trava")).map_err(|e| {
            if e == ErroNotas::BuscaEmAndamento {
                ErroNotas::EntregaEmEnvio
            } else {
                e
            }
        })
    }

    /// A vez de reenviar as notas desta pasta. Na NFC-e, a correcao de uma off-line recusada troca o XML com a mesma chave, e
    /// a retomada (ou outra correcao) ao mesmo tempo mandaria o de antes. Na NF-e, a retomada reenviaria a pendente que o
    /// EPEC esta trocando: duas notas da venda. Quem chega depois nao espera: recebe a recusa.
    pub(crate) fn vez_de_enviar(&self) -> Result<VezDeEnviar, Erro> {
        super::trava::BuscaExclusiva::obter(&self.pasta.join(".offline.trava")).map_err(|e| {
            if e == ErroNotas::BuscaEmAndamento {
                Erro::Conflito(
                    if self.modelo() == "65" {
                        "as notas emitidas sem internet estao sendo enviadas ou corrigidas agora: espere terminar e tente de novo"
                    } else {
                        "as notas sem resposta estao sendo retomadas, ou uma delas trocada por EPEC, agora: espere terminar e \
                         tente de novo"
                    }
                    .into(),
                )
            } else {
                e.into()
            }
        })
    }

    /// A proxima sequencia do evento (`nSeqEvento`) do tipo na nota: 1 mais a maior ja registrada.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn proxima_sequencia(&self, chave: &str, tipo: &str) -> Result<u32, ErroNotas> {
        Ok(self
            .registro(chave)?
            .eventos
            .iter()
            .filter(|e| e.tipo == tipo)
            .map(|e| e.sequencia)
            .max()
            .unwrap_or(0)
            + 1)
    }

    // ------------------------------------------------------------------------------------------------- gravacao

    /// Grava a NF-e ASSINADA como pendente ANTES de ela ir a rede, e com isso reserva o numero: uma queda no meio do
    /// envio nunca perde a chave. A nota que ja esta pendente (mesma chave) e' regravada igual.
    ///
    /// O EPEC com `substitui` toma o lugar daquela pendente, na MESMA gravacao: ela passa a ser a SUBSTITUIDA
    /// (`substituida_por`), que a retomada so' consulta. Gravado depois, o programa que fechasse no meio deixaria as duas
    /// soltas, e a retomada as mandaria: duas notas da mesma venda.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NumeroNfeOcupado`] se outra nota ou faixa inutilizada tem o numero, ou se a que o EPEC substitui nao e'
    /// mais pendente ou ja foi substituida; [`ErroNotas::NaoEncontrada`] se ela nao esta na pasta; chave, data ou serie
    /// invalidas; erro de pasta.
    pub fn guardar_pendente(
        &self,
        registro: &Registro,
        nfe_assinada: &str,
    ) -> Result<(), ErroNotas> {
        let serie = serie_nfe(&registro.serie)?;
        let numero = registro.numero_inteiro();
        if numero == 0 || numero > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let caminho = self.caminho_da_assinada(registro)?;
        let _trava = self.travar()?;
        let mut indice = self.indice()?;
        let ambiente = ambiente_de(&registro.ambiente);
        // a chave nao leva o ambiente: a mesma chave no outro ambiente seria trocada por esta
        if indice
            .notas
            .iter()
            .any(|r| r.chave == registro.chave && ambiente_de(&r.ambiente) != ambiente)
        {
            return Err(ErroNotas::NumeroNfeOcupado);
        }
        match ocupante_em(&indice, ambiente, &serie, numero) {
            Some(Ocupante::Nota(chave, Situacao::Pendente)) if chave == registro.chave => {}
            Some(_) => return Err(ErroNotas::NumeroNfeOcupado),
            None => {}
        }
        if !registro.substitui.is_empty() {
            let pendente = indice
                .notas
                .iter_mut()
                .find(|r| r.chave == registro.substitui)
                .ok_or(ErroNotas::NaoEncontrada)?;
            if pendente.situacao != Situacao::Pendente || !pendente.substituida_por.is_empty() {
                return Err(ErroNotas::NumeroNfeOcupado);
            }
            pendente.substituida_por.clone_from(&registro.chave);
            // o que uma consulta de antes disse nao libera a inutilizacao: ela pode ter sido reenviada depois
            pendente.cstat.clear();
            // nem vale para a hora de espera da UF que nao inutiliza
            pendente.nao_consta_desde = None;
        }
        let nova = !crate::disco::ha(&caminho).map_err(|_| ErroNotas::Leitura)?;
        super::manutencao::a_lista_nasce_antes(&self.pasta.join(INDICE), &Indice::default())?;
        atomico::gravar(&caminho, nfe_assinada.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        indice.notas.retain(|r| r.chave != registro.chave);
        indice.notas.push(Registro {
            situacao: Situacao::Pendente,
            ..registro.clone()
        });
        let gravado = self.gravar_indice(indice);
        if gravado.is_err() && nova {
            // o indice que nao gravou nao sabe da nota, e ela nao vai a rede: refeito dos arquivos, ele a traria como
            // pendente. O arquivo que nem se apaga so' volta assim se o indice se perder depois
            // CALADO-OK: a pessoa ja' recebe o erro do indice, e nada foi enviado
            let _ = crate::disco::remove_file(&caminho);
        }
        gravado
    }

    /// Muda a linha de uma nota sob a trava; `f` recebe a linha e devolve `true` para gravar.
    fn alterar(
        &self,
        chave: &str,
        f: impl FnOnce(&mut Registro) -> Result<(), ErroNotas>,
    ) -> Result<(), ErroNotas> {
        self.alterar_e_ler(chave, f).map(|_| ())
    }

    /// O [`NotasNfe::alterar`] que devolve a linha como ficou gravada, sem ler a pasta de novo.
    fn alterar_e_ler(
        &self,
        chave: &str,
        f: impl FnOnce(&mut Registro) -> Result<(), ErroNotas>,
    ) -> Result<Registro, ErroNotas> {
        let chave = self.chave(chave)?;
        let _trava = self.travar()?;
        let mut indice = self.indice()?;
        let mut estado: Estado = self.estado(&indice)?;
        let r = indice
            .notas
            .iter_mut()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)?;
        f(r)?;
        // a pendente so' reserva: quem poe o numero no estado e' a nota que a SEFAZ tem
        if r.situacao.consome_numero()
            && r.situacao != Situacao::Pendente
            && estado.consumir_da_nota(r)
        {
            self.gravar_estado(estado)?;
        }
        indice.acertar_as_trocadas();
        let ficou = indice
            .notas
            .iter()
            .find(|r| r.chave == chave)
            .cloned()
            .ok_or(ErroNotas::NaoEncontrada)?;
        self.gravar_indice(indice)?;
        Ok(ficou)
    }

    /// Fecha a nota com o resultado da SEFAZ: guarda o `nfeProc` (se veio), anota situacao, protocolo e `cStat` e, quando
    /// a SEFAZ tem o numero (autorizada, denegada, cancelada, EPEC), o consome.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn concluir(
        &self,
        chave: &str,
        situacao: Situacao,
        nfe_proc: Option<&str>,
        protocolo: &str,
        cstat: &str,
    ) -> Result<Registro, ErroNotas> {
        self.concluir_com(chave, situacao, nfe_proc, protocolo, cstat, false)
    }

    /// O [`NotasNfe::concluir`] que diz se a SEFAZ tem a chave com `outro_conteudo` ([`Registro::outro_conteudo`]).
    pub(crate) fn concluir_com(
        &self,
        chave: &str,
        situacao: Situacao,
        nfe_proc: Option<&str>,
        protocolo: &str,
        cstat: &str,
        outro_conteudo: bool,
    ) -> Result<Registro, ErroNotas> {
        let feito =
            self.concluir_na_lista(chave, situacao, nfe_proc, protocolo, cstat, outro_conteudo);
        if let (Err(e), Some(proc)) = (&feito, nfe_proc) {
            // sem o resumo da nota, nao se sabe se o XML daqui e' o dela (a marca esta na lista), e o `nfeProc` da cancelada diz
            // que ela vale: nos dois casos ela volta pendente, e a retomada pergunta de novo
            if e.a_lista_nao_abre() && situacao != Situacao::Cancelada && tem_resumo(proc) {
                self.guardar_sem_a_lista(chave, "procNFe.xml", proc)?;
            }
        }
        feito
    }

    fn concluir_na_lista(
        &self,
        chave: &str,
        situacao: Situacao,
        nfe_proc: Option<&str>,
        protocolo: &str,
        cstat: &str,
        outro_conteudo: bool,
    ) -> Result<Registro, ErroNotas> {
        let atual = self.registro(chave)?;
        let mut gravou = false;
        let ficou = self.alterar_e_ler(chave, |r| {
            // decidido e gravado sob a trava: outro programa pode ter marcado a nota agora
            if let Some(proc) = nfe_proc.filter(|p| !r.outro_conteudo || tem_resumo(p)) {
                let caminho = self.caminho(r, "procNFe.xml")?;
                atomico::gravar(&caminho, proc.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
                gravou = true;
            }
            // conferido sob a trava: um cancelamento gravado por outro processo no meio nao se desfaz
            if r.situacao == Situacao::Cancelada && situacao == Situacao::Autorizada {
                return Ok(());
            }
            r.situacao = situacao;
            r.recusa.clear();
            r.ja_recusada = false;
            // a marca so' sai com o `nfeProc` da nota: a consulta sem o XML para comparar nao diz que ele e' o certo
            r.outro_conteudo = !gravou && (outro_conteudo || r.outro_conteudo);
            r.cstat = cstat.to_string();
            if !protocolo.is_empty() {
                r.protocolo = protocolo.to_string();
            }
            Ok(())
        })?;
        if gravou && situacao != Situacao::Epec {
            // o nfeProc contem a NF-e: a copia assinada de antes nao faz mais falta. A nota ja esta concluida: sem o
            // caminho, a copia fica (a reindexacao a acha), e o concluir nao vira erro depois de gravado
            if let Ok(assinada) = self.caminho_da_assinada(&atual) {
                let _ = crate::disco::remove_file(assinada);
            }
        }
        Ok(ficou)
    }

    /// Desfaz a pendente: a SEFAZ REJEITOU a nota, nada foi gasto e o numero volta a ficar livre. Se ela e' o EPEC que
    /// substituia outra pendente, a outra volta a ser uma pendente comum: a venda nao saiu em lugar nenhum.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`], os de gravacao, ou [`ErroNotas::NumeroNfeOcupado`] se a nota nao e' pendente
    /// (autorizada nao se descarta).
    pub fn descartar_pendente(&self, chave: &str) -> Result<(), ErroNotas> {
        self.descartar(chave, false).map(|_| ())
    }

    /// Como [`NotasNfe::descartar_pendente`], mas so' se nenhuma retomada ja cuida da nota: outra janela pode estar mandando
    /// de novo o que esta mandou, e a recusa daqui (656, por exemplo) nao vale para o pedido de la. Vale o mesmo para a que
    /// outra janela trocou por um EPEC: a venda segue nele. `false` = a nota ficou,
    /// como a outra janela a deixou.
    pub(crate) fn descartar_se_ninguem_retomou(&self, chave: &str) -> Result<bool, ErroNotas> {
        match self.descartar(chave, true) {
            // a outra janela ja a tirou da pasta
            Err(ErroNotas::NaoEncontrada) => Ok(true),
            outro => outro,
        }
    }

    fn descartar(&self, chave: &str, so_sem_retomada: bool) -> Result<bool, ErroNotas> {
        let chave = self.chave(chave)?;
        let _trava = self.travar()?;
        let mut indice = self.indice()?;
        // conferido sob a trava: a nota que outro processo concluiu no meio nao se descarta
        let atual = indice
            .notas
            .iter()
            .find(|r| r.chave == chave)
            .cloned()
            .ok_or(ErroNotas::NaoEncontrada)?;
        let de_outra_janela = atual.tentativas > 0
            || atual.situacao != Situacao::Pendente
            || !atual.substituida_por.is_empty();
        if so_sem_retomada && de_outra_janela {
            return Ok(false);
        }
        if atual.situacao != Situacao::Pendente {
            return Err(ErroNotas::NumeroNfeOcupado);
        }
        indice.notas.retain(|r| r.chave != atual.chave);
        for r in &mut indice.notas {
            if r.substituida_por == atual.chave {
                r.substituida_por.clear();
                r.nao_consta_desde = None;
            }
        }
        self.gravar_indice(indice)?;
        let _ = crate::disco::remove_file(self.caminho_da_assinada(&atual)?);
        Ok(true)
    }

    /// Guarda, fora do indice, o XML da NFC-e off-line como o consumidor a levou: a nota vai sair corrigida, ou a SEFAZ a recusou
    /// porque o numero ja e' de outra (539). A primeira versao e' a do cupom: a que ja esta la nao se troca.
    pub(crate) fn guardar_cupom_entregue(&self, chave: &str, xml: &[u8]) -> Result<(), ErroNotas> {
        if self.cupom_guardado(chave)? {
            return Ok(());
        }
        atomico::gravar(&self.caminho_do_cupom(chave)?, xml).map_err(|_| ErroNotas::Gravacao)
    }

    /// [`NotasNfe::guardar_cupom_entregue`] com o XML que esta na pasta. O arquivo que existe e nao se le e' erro: a nota nao sai
    /// da lista sem a copia.
    pub(crate) fn guardar_cupom_da_pasta(&self, r: &Registro) -> Result<(), ErroNotas> {
        match self.bytes_da_assinada(r)? {
            Some(xml) => self.guardar_cupom_entregue(&r.chave, &xml),
            None => Ok(()),
        }
    }

    /// O XML do cupom entregue esta em `recusadas/`?
    pub(crate) fn cupom_guardado(&self, chave: &str) -> Result<bool, ErroNotas> {
        crate::disco::ha(&self.caminho_do_cupom(chave)?).map_err(|_| ErroNotas::Leitura)
    }

    fn caminho_do_cupom(&self, chave: &str) -> Result<PathBuf, ErroNotas> {
        let nome = format!("{}-NFe.xml", self.chave(chave)?);
        Ok(self.pasta.join("recusadas").join(nome))
    }

    /// Conta uma consulta da retomada: `tentativas` mais uma e `ultima` no instante dado.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn marcar_tentativa(&self, chave: &str, agora: i64) -> Result<(), ErroNotas> {
        self.alterar(chave, |r| {
            r.tentativas = r.tentativas.saturating_add(1);
            r.ultima = Some(agora);
            Ok(())
        })
    }

    /// A SEFAZ diz que da nota pendente so' consta o EPEC (`cStat` 124): a resposta do registro se perdeu, mas ele existe, e o
    /// que falta e' transmitir a NF-e. A que ja foi trocada por outro EPEC (a venda saiu nele) tambem
    /// fica em EPEC, para o numero dela nunca se inutilizar, mas a retomada so' a consulta. Devolve a linha como ficou.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn marcar_epec(&self, chave: &str) -> Result<Registro, ErroNotas> {
        self.alterar(chave, |r| {
            if r.situacao == Situacao::Pendente {
                r.situacao = Situacao::Epec;
            }
            Ok(())
        })?;
        self.registro(chave)
    }

    /// Anota o `cStat` da ultima consulta da nota (vazio limpa): e' o que mostra que a SEFAZ nao tem a substituida.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn anotar_consulta(&self, chave: &str, cstat: &str) -> Result<(), ErroNotas> {
        self.alterar(chave, |r| {
            r.cstat = cstat.to_string();
            Ok(())
        })
    }

    /// Tira da pasta a pendente que um EPEC substituiu e que a SEFAZ nao tem, na UF que nao recebe mais o pedido de
    /// inutilizacao: o numero fica gasto, sem nota, e a NF-e assinada vai para `puladas/`, fora das pastas por mes que o
    /// indice refaz. `false` = a NF-e assinada nao estava na pasta, e nao ha' o que guardar.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`], [`ErroNotas::NumeroNfeOcupado`] se a nota nao e' mais uma pendente substituida, e os de
    /// leitura e gravacao (a nota fica).
    pub(crate) fn encerrar_a_substituida(&self, chave: &str) -> Result<bool, ErroNotas> {
        let chave = self.chave(chave)?;
        let _trava = self.travar()?;
        let mut indice = self.indice()?;
        // conferido sob a trava: outra janela pode te-la resolvido enquanto a SEFAZ respondia
        let atual = indice
            .notas
            .iter()
            .find(|r| r.chave == chave)
            .cloned()
            .ok_or(ErroNotas::NaoEncontrada)?;
        if atual.situacao != Situacao::Pendente || atual.substituida_por.is_empty() {
            return Err(ErroNotas::NumeroNfeOcupado);
        }
        // antes de ela sair do indice: no meio, o numero dela pareceria livre
        self.consumir_sob_trava(
            ambiente_de(&atual.ambiente),
            &atual.serie,
            atual.numero_inteiro(),
        )?;
        let original = self.caminho_da_assinada(&atual)?;
        let guardada = self.pasta.join(PULADAS).join(format!("{chave}-NFe.xml"));
        crate::disco::create_dir_all(self.pasta.join(PULADAS)).map_err(|_| ErroNotas::Gravacao)?;
        // movida, e nao copiada: a que sobrasse na pasta do mes voltaria como pendente ao refazer o indice
        let movida = match crate::disco::rename(&original, &guardada) {
            Ok(()) => true,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && crate::disco::ha(&original).is_ok_and(|ha| !ha) =>
            {
                false
            }
            Err(_) => return Err(ErroNotas::Gravacao),
        };
        indice.notas.retain(|r| r.chave != atual.chave);
        let gravado = self.gravar_indice(indice);
        if gravado.is_err() && movida {
            crate::disco::rename(&guardada, &original).map_err(|_| ErroNotas::Gravacao)?;
        }
        gravado.map(|()| movida)
    }

    /// Anota quando a SEFAZ disse pela primeira vez que nao tem nada da nota de EPEC vencida, ou da substituida na UF sem
    /// inutilizacao ([`Registro::nao_consta_desde`]).
    pub(crate) fn anotar_nao_consta(&self, chave: &str, agora: i64) -> Result<(), ErroNotas> {
        self.alterar(chave, |r| {
            r.nao_consta_desde.get_or_insert(agora);
            Ok(())
        })
    }

    /// Troca a NF-e assinada de uma nota em EPEC pela corrigida, de MESMA chave: a linha segue em EPEC, com o protocolo e os
    /// eventos, e fica com o destinatario e a recusa de `nova`. Se o indice nao grava, o XML de antes volta.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`], [`ErroNotas::NumeroNfeOcupado`] se a nota nao esta mais em EPEC, e os de gravacao.
    pub(crate) fn trocar_a_do_epec(
        &self,
        nova: &Registro,
        nfe_assinada: &str,
    ) -> Result<(), ErroNotas> {
        let caminho = self.caminho_da_assinada(&self.registro(&nova.chave)?)?;
        let mut antes = None;
        let trocada = self.alterar(&nova.chave, |r| {
            if r.situacao != Situacao::Epec {
                return Err(ErroNotas::NumeroNfeOcupado);
            }
            let de_antes = crate::disco::read(&caminho).map_err(|_| ErroNotas::Leitura)?;
            atomico::gravar(&caminho, nfe_assinada.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
            antes = Some(de_antes);
            r.destinatario_nome.clone_from(&nova.destinatario_nome);
            r.recusa.clone_from(&nova.recusa);
            Ok(())
        });
        if let (Err(_), Some(de_antes)) = (&trocada, antes) {
            atomico::gravar(&caminho, &de_antes).map_err(|_| ErroNotas::Gravacao)?;
        }
        trocada
    }

    /// Anota o que a SEFAZ recusou na transmissao da NFC-e off-line ou da nota em EPEC (vazio limpa a anotacao). A nota segue
    /// como estava.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn anotar_recusa(&self, chave: &str, recusa: &str) -> Result<(), ErroNotas> {
        self.alterar(chave, |r| {
            r.recusa = recusa.to_string();
            Ok(())
        })
    }

    /// Guarda o evento registrado (`procEventoNFe`) e o anota na nota. O cancelamento (110111) a poe como cancelada; o
    /// EPEC (110140) a poe como EPEC se ela ainda nao tem o `nfeProc`. Guardar o mesmo evento de novo troca o arquivo. Com a
    /// lista sumida ou ilegivel, o arquivo vai para o lado do XML da nota e a falha da lista volta assim mesmo.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NaoEncontrada`] e os de gravacao.
    pub fn guardar_evento(
        &self,
        chave: &str,
        evento: &EventoGuardado,
        proc_evento: &str,
        protocolo_epec: &str,
    ) -> Result<(), ErroNotas> {
        let atual = match self.registro(chave) {
            Err(e) if e.a_lista_nao_abre() => {
                let sufixo = sufixo_do_evento(&evento.tipo, evento.sequencia)?;
                self.guardar_sem_a_lista(chave, &sufixo, proc_evento)?;
                return Err(e);
            }
            lido => lido?,
        };
        let caminho = self.caminho_do_evento(&atual, &evento.tipo, evento.sequencia)?;
        atomico::gravar(&caminho, proc_evento.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        self.alterar(chave, |r| {
            r.eventos
                .retain(|e| !(e.tipo == evento.tipo && e.sequencia == evento.sequencia));
            r.eventos.push(evento.clone());
            match evento.tipo.as_str() {
                "110111" => r.situacao = Situacao::Cancelada,
                "110140" => {
                    if r.situacao == Situacao::Pendente {
                        r.situacao = Situacao::Epec;
                    }
                    r.protocolo_epec = protocolo_epec.to_string();
                }
                _ => {}
            }
            Ok(())
        })
    }

    /// Guarda a faixa inutilizada (`ProcInutNFe`) e consome os numeros dela. A unica nota que pode estar na faixa e' a
    /// pendente substituida por um EPEC que a SEFAZ nao tem ([`Registro::inutilizavel_por_substituicao`]): ela sai do
    /// indice (o numero passa a ser o da faixa) e a NF-e assinada dela fica guardada ao lado da faixa, nunca apagada.
    /// Devolve as chaves das notas que sairam assim.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::NumeroNfeOcupado`] se algum numero da faixa e' de outra nota; [`ErroNotas::SerieInvalida`],
    /// [`ErroNotas::NumeroInvalido`] e os de gravacao.
    pub fn guardar_inutilizacao(
        &self,
        faixa: &Inutilizacao,
        proc_inut: &str,
    ) -> Result<Vec<String>, ErroNotas> {
        let serie = serie_nfe(&faixa.serie)?;
        if faixa.inicio == 0 || faixa.fim < faixa.inicio || faixa.fim > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let ano = faixa.ano.as_str();
        if ano.len() != 4 || !ano.bytes().all(|b| b.is_ascii_digit()) || faixa.id.len() > 60 {
            return Err(ErroNotas::DataInvalida);
        }
        let ambiente = ambiente_de(&faixa.ambiente);
        let caminho = self.caminho_da_faixa(ano, &serie, faixa.inicio, faixa.fim, ambiente);
        let _trava = super::trava::Trava::obter(&self.pasta)?;
        // separar a numeracao de antes tambem le a lista
        let mut indice = match self.separar_a_numeracao().and_then(|()| self.indice()) {
            // a lista sumiu com o pedido no ar: a faixa que a SEFAZ registrou fica guardada, e o `reindexar` a acha
            Err(e) if e.a_lista_nao_abre() => {
                self.abrir_lugar_para_a_faixa(&caminho, ano, &serie, faixa)?;
                atomico::gravar(&caminho, proc_inut.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
                return Err(e);
            }
            lido => lido?,
        };
        let na_faixa = |r: &Registro| {
            ambiente_de(&r.ambiente) == ambiente
                && numero_da_serie(r, &serie)
                    .is_some_and(|n| (faixa.inicio..=faixa.fim).contains(&n))
        };
        // so' a pendente substituida que a SEFAZ nao tem pode estar na faixa: ela sai da pasta com o numero inutilizado
        if indice
            .notas
            .iter()
            .any(|r| na_faixa(r) && !r.inutilizavel_por_substituicao())
        {
            return Err(ErroNotas::NumeroNfeOcupado);
        }
        let saem: Vec<Registro> = indice
            .notas
            .iter()
            .filter(|r| na_faixa(r))
            .cloned()
            .collect();
        let mut originais = Vec::new();
        for r in &saem {
            let original = self.caminho_da_assinada(r)?;
            if let Some(xml) = self.bytes_da_assinada(r)? {
                // o XML assinado fica guardado ao lado da faixa, fora das pastas por mes que o indice refaz
                let guardado = self.pasta.join(INUTILIZACAO).join(ano).join(format!(
                    "{serie}-{}-{}-NFe.xml",
                    r.numero_inteiro(),
                    self.chave(&r.chave)?
                ));
                atomico::gravar(&guardado, &xml).map_err(|_| ErroNotas::Gravacao)?;
                originais.push(original);
            }
        }
        self.abrir_lugar_para_a_faixa(&caminho, ano, &serie, faixa)?;
        atomico::gravar(&caminho, proc_inut.as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        indice.notas.retain(|r| !na_faixa(r));
        // o Id da faixa nao leva o ambiente: a mesma faixa no outro ambiente fica
        indice
            .inutilizacoes
            .retain(|i| i.id != faixa.id || ambiente_de(&i.ambiente) != ambiente);
        indice.inutilizacoes.push(Inutilizacao {
            situacao: Situacao::Inutilizada,
            serie: serie.clone(),
            ..faixa.clone()
        });
        self.gravar_indice(indice)?;
        for original in originais {
            let _ = crate::disco::remove_file(original);
        }
        // a faixa ja esta na pasta, e e' ela que segura os numeros ([`numeracao`]): o estado que nao gravou nao desfaz isso
        // CALADO-OK: a pessoa ve a faixa guardada, e e' verdade
        let _ = self.consumir_sob_trava(ambiente, &faixa.serie, faixa.fim);
        Ok(saem.into_iter().map(|r| r.chave).collect())
    }

    /// Onde fica o `ProcInutNFe` da faixa. A de homologacao tem nome proprio: a mesma faixa pode ser inutilizada nos dois
    /// ambientes, e a de teste nao pode tomar o lugar da que vale.
    fn caminho_da_faixa(
        &self,
        ano: &str,
        serie: &str,
        inicio: u64,
        fim: u64,
        ambiente: Ambiente,
    ) -> PathBuf {
        let marca = match ambiente {
            Ambiente::Producao => "",
            Ambiente::Homologacao => FAIXA_DE_TESTE,
        };
        self.pasta
            .join(INUTILIZACAO)
            .join(ano)
            .join(format!("{serie}-{inicio}-{fim}{marca}-procInutNFe.xml"))
    }

    /// O ambiente da faixa que o indice de antes guardou sem ele: o `tpAmb` do XML dela. Sem o XML, producao.
    fn ambiente_da_faixa(&self, f: &Inutilizacao) -> &'static str {
        let caminho = self.caminho_da_faixa(&f.ano, &f.serie, f.inicio, f.fim, Ambiente::Producao);
        // CALADO-OK: o que nao se le agora conta como producao, o indice nao guarda isso, e a proxima leitura pergunta de novo
        manutencao::ambiente_do_xml(&caminho).unwrap_or("")
    }

    /// A faixa de homologacao que uma versao anterior guardou com o nome da de producao passa para o nome dela, antes de a
    /// de producao ser gravada no lugar.
    fn abrir_lugar_para_a_faixa(
        &self,
        caminho: &Path,
        ano: &str,
        serie: &str,
        faixa: &Inutilizacao,
    ) -> Result<(), ErroNotas> {
        if ambiente_de(&faixa.ambiente) == Ambiente::Producao
            && manutencao::ambiente_do_xml(caminho)? == "homologacao"
        {
            let novo =
                self.caminho_da_faixa(ano, serie, faixa.inicio, faixa.fim, Ambiente::Homologacao);
            match self.indice() {
                // sem a lista nao ha linha a acertar: o nome novo e o `tpAmb` do arquivo dizem o ambiente a quem a refizer
                Err(e) if e.a_lista_nao_abre() => {}
                // a linha de antes nao diz o ambiente, e quem o dizia era este arquivo: vai ao disco antes de ele sair do nome
                lido => self.gravar_indice(lido?)?,
            }
            crate::disco::rename(caminho, novo).map_err(|_| ErroNotas::Gravacao)?;
        }
        Ok(())
    }

    /// Guarda o DANFE (PDF) ao lado do XML (`<chave>-procNFe.pdf`, ou `<chave>-NFe.pdf` se a nota so' tem a assinada) e
    /// devolve o caminho. O PDF nao entra no indice.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Gravacao`].
    pub fn guardar_danfe(&self, chave: &str, pdf: &[u8]) -> Result<PathBuf, ErroNotas> {
        let r = self.registro(chave)?;
        let proc = self.caminho(&r, "procNFe.xml")?;
        let base = if crate::disco::ha(&proc).map_err(|_| ErroNotas::Leitura)? {
            proc
        } else {
            self.caminho_da_assinada(&r)?
        };
        let destino = base.with_extension("pdf");
        atomico::gravar(&destino, pdf).map_err(|_| ErroNotas::Gravacao)?;
        Ok(destino)
    }
}
