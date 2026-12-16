// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A pasta das NFS-e RECEBIDAS (distribuicao de DF-e do ADN), `recebidas/` dentro da pasta de notas e separada das
//! emitidas.
//!
//! ```text
//! <pasta>/recebidas/<AAAA>/<MM>/<chave>-nfse.xml                        a NFS-e
//! <pasta>/recebidas/<AAAA>/<MM>/<chave>-<codigo do evento>-<seq>-evento.xml   um evento da nota
//! <pasta>/recebidas/outros/<NSU>-<tipo>.<ext>                           o que nao tem chave valida ou nao abriu
//! <pasta>/recebidas/indice.json                                         uma linha por NFS-e
//! <pasta>/recebidas/cursor-<ambiente>-<documento>.json                  o cursor de NSU do titular do certificado
//! ```
//!
//! `AAAA/MM` sao o ano e o mes do `AAMM` da CHAVE (posicoes 37 a 40, leiaute `TSChaveNFSe`, `chave_dfe`). Escolhi a chave e
//! nao a competencia porque ela existe nos dois documentos: o evento que chega ANTES da nota cai na mesma pasta que a
//! nota, sem abrir XML, e uma nota reentregue nunca muda de lugar. A competencia (que pode ser outro mes) fica no indice,
//! e o periodo da lista usa ela. Toda gravacao e' atomica e protegida por uma trava de arquivo.
//!
//! # Quando o cursor anda
//!
//! [`PastaRecebidas::gravar_lote`] grava os documentos e o indice, poe o cancelamento nas notas da pasta de emitidas e SO'
//! ENTAO grava o cursor. Uma queda no meio deixa o cursor no lote anterior: o proximo `sincronizar` pede o mesmo lote e
//! regrava os mesmos arquivos (os nomes vem da chave, entao repetir nao duplica nada). O cursor nunca pula um NSU.
//!
//! # Evento antes da nota
//!
//! O evento cuja nota ainda nao chegou fica no indice (`soltos`) e e' aplicado quando a nota chegar. O arquivo dele ja
//! esta na pasta do mes da chave.

mod registro;
#[cfg(test)]
mod testes;

use std::path::{Path, PathBuf};

use rustnf::nfse::adn::{ConteudoAdn, CursorAdn, DocAdn};
use rustnf::nfse::leitura::Evento;
use serde::{Deserialize, Serialize};

pub use registro::{EventoVisto, Papel, Recebida, SituacaoRecebida};

use super::manutencao::campo;
use super::trava::{BuscaExclusiva, Trava};
use super::{chave_estrita, gravar_json, ler_json, ErroNotas, Notas, Situacao};
use crate::atomico;

const INDICE: &str = "indice.json";
const OUTROS: &str = "outros";
const ARQUIVO_DO_CURSOR: &str = "cursor-";

/// Um evento cuja nota ainda nao chegou.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Solto {
    chave: String,
    evento: EventoVisto,
    /// A situacao que o evento impoe a nota, se ele cancela ou substitui.
    efeito: Option<SituacaoRecebida>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Indice {
    versao: u32,
    recebidas: Vec<Recebida>,
    soltos: Vec<Solto>,
}

/// A pasta das NFS-e recebidas.
#[derive(Debug, Clone)]
pub struct PastaRecebidas {
    pasta: PathBuf,
    /// A pasta das notas emitidas: o cancelamento de uma nota que o proprio programa emitiu a acompanha.
    emitidas: Notas,
}

/// O documento do titular como pedaco de nome de arquivo: so' `0-9A-Z` (o CNPJ pode ter letra).
fn documento_valido(texto: &str) -> Result<&str, ErroNotas> {
    let ok = !texto.is_empty()
        && texto.len() <= 14
        && texto
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    if ok {
        Ok(texto)
    } else {
        Err(ErroNotas::Gravacao)
    }
}

fn ambiente_valido(ambiente: &str) -> Result<&str, ErroNotas> {
    match ambiente {
        "producao" | "restrita" => Ok(ambiente),
        _ => Err(ErroNotas::Gravacao),
    }
}

/// `tpEvento` e sequencia como pedaco de nome de arquivo.
fn nome_do_evento(codigo: &str, seq: u32) -> Result<String, ErroNotas> {
    if codigo.len() != 6 || !codigo.bytes().all(|b| b.is_ascii_digit()) || !(1..=999).contains(&seq)
    {
        return Err(ErroNotas::Gravacao);
    }
    Ok(format!("{codigo}-{seq}"))
}

/// A chave do documento: a do item; se ela nao serve, a que a propria nota ou o evento traz.
fn chave_do_doc<'a>(d: &'a DocAdn, de_dentro: &'a str) -> Option<&'a str> {
    [d.chave.trim(), de_dentro.trim()]
        .into_iter()
        .find_map(|c| chave_estrita(c).ok())
}

/// Um cursor gravado na pasta: de quem e', em que ambiente e o que ele diz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorGravado {
    /// `producao` ou `restrita`.
    pub ambiente: String,
    /// O documento do titular do certificado.
    pub documento: String,
    /// O cursor.
    pub cursor: CursorAdn,
}

impl PastaRecebidas {
    /// Abre `<notas>/recebidas`, criando-a se faltar.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Pasta`] se a pasta nao puder ser criada.
    pub fn abrir(notas: &Notas) -> Result<Self, ErroNotas> {
        let pasta = notas.pasta().join("recebidas");
        std::fs::create_dir_all(&pasta).map_err(|_| ErroNotas::Pasta)?;
        Ok(Self {
            pasta,
            emitidas: notas.clone(),
        })
    }

    /// A pasta `recebidas`.
    #[must_use]
    pub fn pasta(&self) -> &Path {
        &self.pasta
    }

    fn indice(&self) -> Result<Indice, ErroNotas> {
        ler_json(&self.pasta.join(INDICE))
    }

    fn gravar_indice(&self, mut indice: Indice) -> Result<(), ErroNotas> {
        indice.versao = 1;
        indice
            .recebidas
            .sort_by(|a, b| (&a.emissao, &a.chave).cmp(&(&b.emissao, &b.chave)));
        indice.soltos.sort_by(|a, b| {
            (&a.chave, &a.evento.codigo, a.evento.sequencia).cmp(&(
                &b.chave,
                &b.evento.codigo,
                b.evento.sequencia,
            ))
        });
        gravar_json(&self.pasta.join(INDICE), &indice)
    }

    fn arquivo_do_cursor(&self, ambiente: &str, documento: &str) -> Result<PathBuf, ErroNotas> {
        Ok(self.pasta.join(format!(
            "{ARQUIVO_DO_CURSOR}{}-{}.json",
            ambiente_valido(ambiente)?,
            documento_valido(documento)?
        )))
    }

    /// A pasta do mes da chave: `<AAAA>/<MM>`, do `AAMM` da propria chave.
    fn do_mes(&self, chave: &str) -> Result<PathBuf, ErroNotas> {
        let chave = chave_estrita(chave)?;
        let aamm = chave.get(36..40).ok_or(ErroNotas::ChaveInvalida)?;
        let (aa, mm) = (&aamm[..2], &aamm[2..]);
        if !(1..=12).contains(&mm.parse::<u32>().unwrap_or(0)) {
            return Err(ErroNotas::ChaveInvalida);
        }
        Ok(self.pasta.join(format!("20{aa}")).join(mm))
    }

    // ------------------------------------------------------------------------------------------------- consulta

    /// O cursor do titular no ambiente; sem arquivo, o de quem nunca consultou. Cursor ilegivel NAO vira "recomece do
    /// zero": recomecar rele tudo o que ja foi gravado.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::CursorDaNfseIlegivel`] se o arquivo nao e' o cursor; [`ErroNotas::Leitura`] se nao abre.
    pub fn cursor(&self, ambiente: &str, documento: &str) -> Result<CursorAdn, ErroNotas> {
        let caminho = self.arquivo_do_cursor(ambiente, documento)?;
        match std::fs::read_to_string(&caminho) {
            Ok(texto) => CursorAdn::de_json(&texto).map_err(|_| ErroNotas::CursorDaNfseIlegivel),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CursorAdn::novo()),
            Err(_) => Err(ErroNotas::Leitura),
        }
    }

    /// Todos os cursores que ha na pasta (um por titular e ambiente), em ordem. So' le a pasta: nao precisa do certificado.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::CursorDaNfseIlegivel`] se algum arquivo nao e' um cursor; [`ErroNotas::Leitura`] se a pasta nao abre.
    pub fn cursores(&self) -> Result<Vec<CursorGravado>, ErroNotas> {
        let mut saida = Vec::new();
        for entrada in std::fs::read_dir(&self.pasta).map_err(|_| ErroNotas::Leitura)? {
            let nome = entrada.map_err(|_| ErroNotas::Leitura)?.file_name();
            let nome = nome.to_string_lossy();
            let Some(resto) = nome
                .strip_prefix(ARQUIVO_DO_CURSOR)
                .and_then(|r| r.strip_suffix(".json"))
            else {
                continue;
            };
            if let Some((ambiente, documento)) = resto.split_once('-') {
                if ambiente_valido(ambiente).is_ok() && documento_valido(documento).is_ok() {
                    saida.push(CursorGravado {
                        ambiente: ambiente.to_string(),
                        documento: documento.to_string(),
                        cursor: self.cursor(ambiente, documento)?,
                    });
                }
            }
        }
        saida.sort_by(|a, b| (&a.ambiente, &a.documento).cmp(&(&b.ambiente, &b.documento)));
        Ok(saida)
    }

    /// As NFS-e recebidas, da mais recente para a mais antiga.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`].
    pub fn listar(&self) -> Result<Vec<Recebida>, ErroNotas> {
        let mut v = self.indice()?.recebidas;
        v.sort_by(|a, b| (&b.emissao, &b.chave).cmp(&(&a.emissao, &a.chave)));
        Ok(v)
    }

    /// A linha de uma NFS-e recebida.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn registro(&self, chave: &str) -> Result<Recebida, ErroNotas> {
        let chave = chave_estrita(chave)?;
        self.indice()?
            .recebidas
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)
    }

    /// Quantos eventos esperam a nota deles chegar.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Corrompido`] ou [`ErroNotas::Leitura`].
    pub fn eventos_soltos(&self) -> Result<usize, ErroNotas> {
        Ok(self.indice()?.soltos.len())
    }

    /// Onde esta o XML da NFS-e recebida: montado so' com a chave conferida e o `AAMM` dela.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`] (a nota nao consta do indice).
    pub fn caminho_do_xml(&self, chave: &str) -> Result<PathBuf, ErroNotas> {
        let r = self.registro(chave)?;
        Ok(self.do_mes(&r.chave)?.join(format!("{}-nfse.xml", r.chave)))
    }

    /// O XML da NFS-e recebida.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Leitura`].
    pub fn ler_xml(&self, chave: &str) -> Result<String, ErroNotas> {
        std::fs::read_to_string(self.caminho_do_xml(chave)?).map_err(|_| ErroNotas::Leitura)
    }

    /// Guarda o DANFSe em PDF ao lado do XML da nota recebida (gravacao atomica).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`], [`ErroNotas::NaoEncontrada`] ou [`ErroNotas::Gravacao`].
    pub fn guardar_danfse(&self, chave: &str, pdf: &[u8]) -> Result<PathBuf, ErroNotas> {
        let destino = self.caminho_do_xml(chave)?.with_extension("pdf");
        atomico::gravar(&destino, pdf).map_err(|_| ErroNotas::Gravacao)?;
        Ok(destino)
    }

    /// A trava da busca deste titular neste ambiente (veja [`BuscaExclusiva`]): segure-a do ler do cursor ate' o ultimo
    /// lote gravado.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::BuscaEmAndamento`] se outra busca esta no ar; [`ErroNotas::Gravacao`] se a pasta nao grava.
    pub fn busca_exclusiva(
        &self,
        ambiente: &str,
        documento: &str,
    ) -> Result<BuscaExclusiva, ErroNotas> {
        let cursor = self.arquivo_do_cursor(ambiente, documento)?;
        BuscaExclusiva::obter(&cursor.with_extension("busca"))
    }

    // ------------------------------------------------------------------------------------------------- gravacao

    /// Poe o cursor que ainda nao recebeu nada logo antes do NSU `primeiro` (o primeiro NSU de uma data, lido do ADN):
    /// a distribuicao comeca nele, sem baixar o historico de antes. Sob a trava da pasta: se o cursor ja andou (ou tem
    /// lacunas), nada muda e volta `false` -- o cursor nunca volta.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Gravacao`], [`ErroNotas::Bloqueada`], [`ErroNotas::CursorDaNfseIlegivel`] ou [`ErroNotas::Leitura`].
    pub fn comecar_em(
        &self,
        ambiente: &str,
        documento: &str,
        primeiro: u64,
    ) -> Result<bool, ErroNotas> {
        let alvo = self.arquivo_do_cursor(ambiente, documento)?;
        let _trava = Trava::obter(&self.pasta)?;
        let atual = self.cursor(ambiente, documento)?;
        if atual.ult_nsu != 0 || !atual.lacunas.is_empty() {
            return Ok(false);
        }
        let mut novo = CursorAdn::novo();
        novo.ult_nsu = primeiro.saturating_sub(1);
        atomico::gravar(&alvo, novo.para_json().as_bytes()).map_err(|_| ErroNotas::Gravacao)?;
        Ok(true)
    }

    /// Grava os documentos do lote e o indice, acompanha nas notas emitidas o cancelamento do que e' delas e, so' depois,
    /// o cursor (veja o inicio deste modulo). Chamar de novo com o mesmo lote regrava os mesmos arquivos e nao duplica
    /// nada.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Gravacao`], [`ErroNotas::Bloqueada`] ou os de leitura do indice. Com erro, o cursor NAO foi gravado.
    pub fn gravar_lote(
        &self,
        ambiente: &str,
        documento: &str,
        docs: &[DocAdn],
        cursor: &CursorAdn,
    ) -> Result<(), ErroNotas> {
        let alvo = self.arquivo_do_cursor(ambiente, documento)?;
        let _trava = Trava::obter(&self.pasta)?;
        self.gravar_docs(ambiente, docs)?;
        self.acompanhar_emitidas(docs)?;
        // o cursor nunca volta: se o da pasta ja esta adiante (outra busca gravou depois desta ler), fica o da pasta
        if self.cursor(ambiente, documento)?.ult_nsu > cursor.ult_nsu {
            return Ok(());
        }
        atomico::gravar(&alvo, cursor.para_json().as_bytes()).map_err(|_| ErroNotas::Gravacao)
    }

    fn gravar_docs(&self, ambiente: &str, docs: &[DocAdn]) -> Result<(), ErroNotas> {
        ambiente_valido(ambiente)?;
        if docs.is_empty() {
            return Ok(());
        }
        let mut indice = self.indice()?;
        for d in docs {
            self.gravar_um(&mut indice, ambiente, d)?;
        }
        self.gravar_indice(indice)
    }

    /// Um documento: o arquivo e a linha do indice. O arquivo vai antes da linha.
    fn gravar_um(&self, indice: &mut Indice, ambiente: &str, d: &DocAdn) -> Result<(), ErroNotas> {
        match &d.conteudo {
            ConteudoAdn::Nfse { nota, papel } => {
                let chave = chave_do_doc(d, &nota.chave);
                let Some((chave, mes)) = chave.and_then(|c| Some((c, self.do_mes(c).ok()?))) else {
                    return self.guardar_a_parte(d, "nfse");
                };
                guardar(&mes.join(format!("{chave}-nfse.xml")), &d.xml)?;
                let i = posicao_da_linha(indice, chave, ambiente);
                indice.recebidas[i].da_nota(nota, Papel::from(*papel), d.nsu);
                // os eventos que chegaram antes da nota passam a ser dela
                let (dela, resto): (Vec<Solto>, Vec<Solto>) = std::mem::take(&mut indice.soltos)
                    .into_iter()
                    .partition(|s| s.chave == chave);
                indice.soltos = resto;
                for s in dela {
                    indice.recebidas[i].aplicar_evento(s.evento, s.efeito);
                }
            }
            ConteudoAdn::Evento(e) => self.gravar_evento(indice, d, e)?,
            _ => return self.guardar_a_parte(d, "outro"),
        }
        Ok(())
    }

    fn gravar_evento(&self, indice: &mut Indice, d: &DocAdn, e: &Evento) -> Result<(), ErroNotas> {
        let codigo = d.codigo_evento.as_deref().unwrap_or("");
        let seq = e.sequencia.trim().parse::<u32>().unwrap_or(1);
        let chave = chave_do_doc(d, &e.chave);
        let alvo =
            chave.and_then(|c| Some((c, self.do_mes(c).ok()?, nome_do_evento(codigo, seq).ok()?)));
        let Some((chave, mes, nome)) = alvo else {
            return self.guardar_a_parte(d, "evento");
        };
        guardar(&mes.join(format!("{chave}-{nome}-evento.xml")), &d.xml)?;
        let visto = EventoVisto {
            codigo: codigo.to_string(),
            sequencia: seq,
            nsu: d.nsu,
        };
        let efeito = SituacaoRecebida::do_evento(codigo, d.tipo_evento.as_ref());
        match indice.recebidas.iter().position(|r| r.chave == chave) {
            Some(i) => indice.recebidas[i].aplicar_evento(visto, efeito),
            None => {
                let solto = Solto {
                    chave: chave.to_string(),
                    evento: visto,
                    efeito,
                };
                match indice.soltos.iter_mut().find(|s| {
                    s.chave == solto.chave
                        && s.evento.codigo == solto.evento.codigo
                        && s.evento.sequencia == solto.evento.sequencia
                }) {
                    Some(s) => *s = solto,
                    None => indice.soltos.push(solto),
                }
            }
        }
        Ok(())
    }

    /// O documento sem lugar no indice vai inteiro para `outros/<NSU>-...`: o que nao abriu, como veio; o resto, o XML.
    fn guardar_a_parte(&self, d: &DocAdn, tipo: &str) -> Result<(), ErroNotas> {
        let (nome, texto) = match (&d.conteudo, &d.arquivo_original) {
            (ConteudoAdn::Cru { .. }, Some(original)) => {
                (format!("{}-cru.b64", d.nsu), original.as_str())
            }
            (ConteudoAdn::Cru { .. }, None) => (format!("{}-cru.xml", d.nsu), d.xml.as_str()),
            _ => (format!("{}-{tipo}.xml", d.nsu), d.xml.as_str()),
        };
        guardar(&self.pasta.join(OUTROS).join(nome), texto)
    }

    /// O cancelamento ou a substituicao de uma nota que o proprio programa emitiu passa para a pasta de emitidas, pelo
    /// mesmo caminho do `notas atualizar` (`Notas::definir_situacao`). Nunca desfaz: a nota que la ja esta cancelada ou
    /// substituida fica como esta. A nota que nao e' da pasta de emitidas (de outro emissor, ou em que o titular e' o
    /// tomador) nao e' tocada.
    fn acompanhar_emitidas(&self, docs: &[DocAdn]) -> Result<(), ErroNotas> {
        for d in docs {
            let ConteudoAdn::Evento(e) = &d.conteudo else {
                continue;
            };
            let codigo = d.codigo_evento.as_deref().unwrap_or("");
            let efeito = SituacaoRecebida::do_evento(codigo, d.tipo_evento.as_ref());
            let (Some(efeito), Some(chave)) = (efeito, chave_do_doc(d, &e.chave)) else {
                continue;
            };
            let nova = match efeito {
                SituacaoRecebida::Cancelada => Situacao::Cancelada,
                SituacaoRecebida::Substituida => Situacao::Substituida,
                SituacaoRecebida::Autorizada => continue,
            };
            // conferido e gravado sob a mesma trava: a nota que outro programa cancelou ou substituiu no meio fica como esta
            match self.emitidas.trocar_situacao(
                chave,
                &[Situacao::Autorizada, Situacao::AnaliseFiscal],
                nova,
            ) {
                Ok(_) | Err(ErroNotas::NaoEncontrada) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

fn guardar(caminho: &Path, texto: &str) -> Result<(), ErroNotas> {
    atomico::gravar(caminho, texto.as_bytes()).map_err(|_| ErroNotas::Gravacao)
}

/// A posicao da linha da chave no indice; cria a linha se ela ainda nao existe.
fn posicao_da_linha(indice: &mut Indice, chave: &str, ambiente: &str) -> usize {
    match indice.recebidas.iter().position(|r| r.chave == chave) {
        Some(i) => i,
        None => {
            indice.recebidas.push(Recebida::nova(chave, ambiente));
            indice.recebidas.len() - 1
        }
    }
}

const TITULOS: &str = "competencia;emissao;papel;situacao;numero;valor_servico;emitente_documento;emitente_nome;tomador_documento;tomador_nome;chave";

/// As notas recebidas em CSV para planilha: separador `;`, valor com virgula decimal, data `AAAA-MM-DD`, uma linha de
/// titulos e fim de linha CRLF.
#[must_use]
pub fn csv(notas: &[Recebida]) -> String {
    let mut saida = format!("{TITULOS}\r\n");
    for r in notas {
        let linha = [
            r.competencia
                .get(..10)
                .unwrap_or(&r.competencia)
                .to_string(),
            r.emissao.get(..10).unwrap_or(&r.emissao).to_string(),
            r.papel.texto().to_string(),
            r.situacao.texto().to_string(),
            r.numero.clone(),
            r.valor.replace('.', ","),
            r.emitente.clone(),
            r.emitente_nome.clone(),
            r.tomador.clone(),
            r.tomador_nome.clone(),
            r.chave.clone(),
        ]
        .map(|c| campo(&c))
        .join(";");
        saida.push_str(&linha);
        saida.push_str("\r\n");
    }
    saida
}
