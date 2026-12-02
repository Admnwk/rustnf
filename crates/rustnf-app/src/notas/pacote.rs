// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pacote do mes para o contador: UM arquivo `.zip` com os XML e a lista (`notas.csv`) das notas de um mes, dos tres
//! modelos que a pasta de notas guarda.
//!
//! ```text
//! nfse/<chave>.xml                       a NFS-e autorizada
//! nfse/notas.csv                         a lista das NFS-e do mes (a mesma de `Notas::exportar`)
//! nfe/<chave>.xml                        o nfeProc da NF-e (com o protocolo)
//! nfe/<chave>-<tipo>-<sequencia>.xml     cada evento da NF-e (cancelamento, carta de correcao, EPEC)
//! nfe/notas.csv
//! nfce/...                               o mesmo da NFC-e
//! ```
//!
//! So' aparece a pasta do modelo que tem nota no mes. A nota cancelada ENTRA (o contador precisa dela). A NFS-e nao
//! guarda o XML do evento de cancelamento: a pasta so' marca a situacao no indice, e ela vai na lista. Nota sem o XML
//! na pasta consta da lista, sem o arquivo. O CSV leva o documento do tomador inteiro, como o de `Notas::exportar`.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::nfe::{self, NotasNfe};
use super::{csv, quantas, ErroNotas, Notas, Por, Registro, Totais};
use crate::atomico;

/// As notas de um mes, dos tres modelos, escolhidas para o pacote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelecaoDoMes {
    /// O mes, `AAAA-MM`.
    pub mes: String,
    /// Pela qual data as NFS-e foram escolhidas.
    pub por: Por,
    /// As NFS-e do mes.
    pub nfse: Vec<Registro>,
    /// As NF-e do mes (pela data de emissao).
    pub nfe: Vec<nfe::Registro>,
    /// As NFC-e do mes (pela data de emissao).
    pub nfce: Vec<nfe::Registro>,
    /// Quantas NFS-e entraram pela emissao porque a competencia delas nao se le (veja [`Notas::do_mes`]).
    pub por_emissao: usize,
}

/// O que o pacote gravado tem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumoDoPacote {
    /// Onde o `.zip` foi gravado.
    pub caminho: PathBuf,
    /// Quantas NFS-e, NF-e e NFC-e entraram na lista.
    pub nfse: usize,
    /// Quantas NF-e.
    pub nfe: usize,
    /// Quantas NFC-e.
    pub nfce: usize,
    /// Os totais das tres listas juntas.
    pub totais: Totais,
    /// As chaves das notas que constam da lista mas nao tem XML na pasta de notas.
    pub sem_xml: Vec<String>,
    /// Quantas NFS-e entraram pela emissao porque a competencia delas nao se le.
    pub por_emissao: usize,
    /// Quantos arquivos o `.zip` tem (XML, eventos e listas).
    pub arquivos: usize,
}

impl ResumoDoPacote {
    /// Quantas notas de cada modelo entraram, em palavras: `3 notas de serviço, 2 NF-e e 1 NFC-e`. O modelo sem nota
    /// no mes nao aparece.
    #[must_use]
    pub fn frase_dos_modelos(&self) -> String {
        modelos_em_palavras(self.nfse, self.nfe, self.nfce)
    }
}

/// Quantas notas de cada modelo, em palavras: `3 notas de serviço, 2 NF-e e 1 NFC-e`. O modelo sem nota nao aparece;
/// nenhum modelo da texto vazio. A previa do dialogo e o resumo do fim usam a mesma frase.
#[must_use]
pub fn modelos_em_palavras(nfse: usize, nfe: usize, nfce: usize) -> String {
    let mut partes = Vec::new();
    if nfse > 0 {
        partes.push(quantas(nfse, "nota de serviço", "notas de serviço"));
    }
    if nfe > 0 {
        partes.push(format!("{nfe} NF-e"));
    }
    if nfce > 0 {
        partes.push(format!("{nfce} NFC-e"));
    }
    match partes.pop() {
        Some(ultima) if partes.is_empty() => ultima,
        Some(ultima) => format!("{} e {ultima}", partes.join(", ")),
        None => String::new(),
    }
}

/// Escolhe as notas do mes `mes` (`AAAA-MM`) nas pastas de notas de `raiz` (a `[notas].pasta`).
///
/// # Errors
///
/// [`ErroNotas::DataInvalida`] se `mes` nao for `AAAA-MM`; erro da pasta ou do indice de cada modelo.
pub fn selecionar_mes(raiz: &Path, mes: &str, por: Por) -> Result<SelecaoDoMes, ErroNotas> {
    let do_mes = Notas::abrir(raiz)?.do_mes(mes, por)?;
    let filtro = nfe::Filtro::do_mes(mes)?;
    let nfe = filtro.aplicar(NotasNfe::abrir(raiz)?.listar()?);
    let nfce = filtro.aplicar(NotasNfe::abrir_nfce(raiz)?.listar()?);
    Ok(SelecaoDoMes {
        mes: mes.trim().to_string(),
        por,
        nfse: do_mes.registros,
        nfe,
        nfce,
        por_emissao: do_mes.por_emissao,
    })
}

/// A data do arquivo dentro do `.zip` a partir de `AAAA-MM-DD...`; sem data legivel, a padrao do formato.
fn data_do_arquivo(texto: &str) -> DateTime {
    let numero = |de: usize, ate: usize| texto.get(de..ate).and_then(|t| t.parse::<u16>().ok());
    match (numero(0, 4), numero(5, 7), numero(8, 10)) {
        (Some(a), Some(m), Some(d)) => u8::try_from(m)
            .ok()
            .zip(u8::try_from(d).ok())
            .and_then(|(m, d)| DateTime::from_date_and_time(a, m, d, 0, 0, 0).ok())
            .unwrap_or_default(),
        _ => DateTime::default(),
    }
}

/// Quem monta o `.zip` na memoria: o arquivo so' toca o disco inteiro e de uma vez ([`atomico::gravar`]).
struct Montagem {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    arquivos: usize,
}

impl Montagem {
    fn novo() -> Self {
        Self {
            zip: ZipWriter::new(Cursor::new(Vec::new())),
            arquivos: 0,
        }
    }

    fn adicionar(&mut self, nome: &str, bytes: &[u8], data: &str) -> Result<(), ErroNotas> {
        let opcoes = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(data_do_arquivo(data));
        self.zip
            .start_file(nome, opcoes)
            .map_err(|_| ErroNotas::Gravacao)?;
        self.zip.write_all(bytes).map_err(|_| ErroNotas::Gravacao)?;
        self.arquivos += 1;
        Ok(())
    }

    fn terminar(self) -> Result<Vec<u8>, ErroNotas> {
        Ok(self
            .zip
            .finish()
            .map_err(|_| ErroNotas::Gravacao)?
            .into_inner())
    }
}

impl SelecaoDoMes {
    /// Nao ha nota nenhuma no mes (nenhum modelo).
    #[must_use]
    pub fn vazia(&self) -> bool {
        self.nfse.is_empty() && self.nfe.is_empty() && self.nfce.is_empty()
    }

    /// Os totais das tres listas juntas.
    #[must_use]
    pub fn totais(&self) -> Totais {
        Totais::da_nfse(&self.nfse)
            .mais(Totais::da_nfe(&self.nfe))
            .mais(Totais::da_nfe(&self.nfce))
    }

    /// Grava em `destino` o `.zip` do mes, de forma atomica: monta tudo na memoria e troca o arquivo de uma vez, entao
    /// uma falha no meio nao deixa `.zip` pela metade nem estraga o que ja estava la. `raiz` e' a `[notas].pasta`.
    /// Mes sem nota: nao cria arquivo e devolve `None`. Nada sai da pasta de notas: sao copias.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`] se um arquivo da pasta existe e nao se le; [`ErroNotas::Gravacao`] se o `.zip` nao se grava.
    pub fn gravar_zip(
        &self,
        raiz: &Path,
        destino: &Path,
    ) -> Result<Option<ResumoDoPacote>, ErroNotas> {
        if self.vazia() {
            return Ok(None);
        }
        let mut montagem = Montagem::novo();
        let mut sem_xml = Vec::new();
        let data_da_lista = format!("{}-01", self.mes);

        let notas = Notas::abrir(raiz)?;
        for r in &self.nfse {
            let origem = notas.caminho_do_xml(&r.chave, &r.emissao)?;
            match std::fs::read(&origem) {
                Ok(xml) => {
                    montagem.adicionar(&format!("nfse/{}.xml", r.chave), &xml, &r.emissao)?;
                }
                Err(_) => sem_xml.push(r.chave.clone()),
            }
        }
        if !self.nfse.is_empty() {
            montagem.adicionar("nfse/notas.csv", csv(&self.nfse).as_bytes(), &data_da_lista)?;
        }
        for (pasta, nome, lista) in [
            (NotasNfe::abrir(raiz)?, "nfe", &self.nfe),
            (NotasNfe::abrir_nfce(raiz)?, "nfce", &self.nfce),
        ] {
            Self::juntar_nfe(
                &mut montagem,
                &pasta,
                nome,
                lista,
                &data_da_lista,
                &mut sem_xml,
            )?;
        }

        let arquivos = montagem.arquivos;
        let bytes = montagem.terminar()?;
        atomico::gravar(destino, &bytes).map_err(|_| ErroNotas::Gravacao)?;
        Ok(Some(ResumoDoPacote {
            caminho: destino.to_path_buf(),
            nfse: self.nfse.len(),
            nfe: self.nfe.len(),
            nfce: self.nfce.len(),
            totais: self.totais(),
            sem_xml,
            por_emissao: self.por_emissao,
            arquivos,
        }))
    }

    /// Poe no pacote os XML (e eventos) das NF-e ou NFC-e de `lista`, na pasta `nome`, e a lista delas.
    fn juntar_nfe(
        montagem: &mut Montagem,
        pasta: &NotasNfe,
        nome: &str,
        lista: &[nfe::Registro],
        data_da_lista: &str,
        sem_xml: &mut Vec<String>,
    ) -> Result<(), ErroNotas> {
        if lista.is_empty() {
            return Ok(());
        }
        for nota in lista {
            let arquivos = pasta.arquivos_da_nota(nota)?;
            match &arquivos.proc {
                Some(xml) => {
                    montagem.adicionar(
                        &format!("{nome}/{}.xml", nota.chave),
                        xml,
                        &nota.emissao,
                    )?;
                }
                None => sem_xml.push(nota.chave.clone()),
            }
            for e in &arquivos.eventos {
                let arquivo = format!("{nome}/{}-{}-{}.xml", nota.chave, e.tipo, e.sequencia);
                montagem.adicionar(&arquivo, &e.xml, &nota.emissao)?;
            }
        }
        montagem.adicionar(
            &format!("{nome}/notas.csv"),
            nfe::csv(lista).as_bytes(),
            data_da_lista,
        )
    }
}
