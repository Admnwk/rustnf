// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pacote do mes para o contador: UM arquivo `.zip` com os XML e a lista (`notas.csv`) das notas de um mes, dos tres
//! modelos que a pasta de notas guarda.
//!
//! ```text
//! nfse/<chave>.xml                       a NFS-e
//! nfse/<chave>-<tipo>-<sequencia>.xml    cada evento guardado da NFS-e (101101-1 = o cancelamento)
//! nfse/notas.csv                         a lista das NFS-e do mes (a mesma de `Notas::exportar`)
//! nfe/<chave>.xml                        o nfeProc da NF-e (com o protocolo)
//! nfe/<chave>-<tipo>-<sequencia>.xml     cada evento da NF-e (cancelamento, carta de correcao, EPEC)
//! nfe/notas.csv
//! nfce/...                               o mesmo da NFC-e
//! LEIA-ME.txt                            so' quando ha aviso: o que ficou fora e por que
//! ```
//!
//! So' aparece a pasta do modelo que tem nota no mes. Nota de HOMOLOGACAO (ambiente de testes, sem valor fiscal) nao
//! entra em lugar nenhum: nem XML, nem lista, nem totais; o aviso diz quantas ficaram fora.
//!
//! A nota cancelada entra, e o evento do cancelamento vai junto: quem le os XML ve o cancelamento e nao conta a nota
//! como receita. O XML da NFS-e nao muda quando ela e' cancelada, entao a NFS-e cancelada SEM o evento guardado na pasta
//! (cancelada antes de a pasta guardar eventos) fica so' na lista, marcada `cancelada`, sem o XML, e o aviso manda
//! buscar o evento na Sefin ("Atualizar situacao"). Nota sem o XML na pasta consta da lista, sem o arquivo. O CSV leva
//! o documento do tomador inteiro, como o de `Notas::exportar`.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::nfe::{self, NotasNfe};
use super::{csv, quantas, ErroNotas, Notas, Por, Registro, Situacao, Totais};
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
    /// Quantas notas do mes (dos tres modelos) sao de homologacao e ficaram fora.
    pub homologacao: usize,
    /// Quantas notas de homologacao entraram, porque o modelo delas esta configurado em teste ([`EmTeste`]).
    pub homologacao_dentro: usize,
    /// As NFS-e canceladas sem o evento do cancelamento guardado: entram so' na lista, sem o XML.
    pub nfse_canceladas_sem_evento: Vec<String>,
    /// Notas de servico que entraram sem se saber o ambiente (o XML nao esta' na pasta ou nao se le): contam como de producao.
    pub nfse_sem_ambiente: usize,
    /// DPS enviadas que a Sefin nao confirmou e que podem ser deste mes; `None` = as anotacoes nao se leem agora.
    pub nfse_sem_resposta: Option<usize>,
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
    /// Quantas notas de homologacao ficaram fora.
    pub homologacao: usize,
    /// Quantas notas de homologacao entraram (o modelo delas esta configurado em teste).
    pub homologacao_dentro: usize,
    /// As NFS-e canceladas que foram so' na lista, sem o XML (a pasta nao tem o evento do cancelamento).
    pub nfse_canceladas_sem_evento: Vec<String>,
    /// Quantos arquivos o `.zip` tem (XML, eventos, listas e o `LEIA-ME.txt`).
    pub arquivos: usize,
}

/// O `.zip` do mes ainda na memoria ([`SelecaoDoMes::montar_zip`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacoteMontado {
    /// Os bytes do `.zip`.
    pub bytes: Vec<u8>,
    /// As chaves das notas que constam da lista mas nao tem XML na pasta de notas.
    pub sem_xml: Vec<String>,
    /// Quantos arquivos o `.zip` tem.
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

/// Que modelos estao configurados no ambiente de testes. A nota de homologacao de um modelo em producao fica fora do
/// pacote (nao tem valor fiscal); a do modelo em teste entra, com aviso: quem esta testando ve o pacote como ele sera.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmTeste {
    /// A NFS-e (`[sefin].ambiente` diferente de `producao`).
    pub nfse: bool,
    /// A NF-e (`[nfe].ambiente` diferente de `producao`).
    pub nfe: bool,
    /// A NFC-e (`[nfce].ambiente` diferente de `producao`).
    pub nfce: bool,
}

impl EmTeste {
    /// O que a configuracao diz de cada modelo.
    #[must_use]
    pub fn da_config(c: &crate::config::Config) -> Self {
        let teste = |a: &str| a.trim() != "producao";
        Self {
            nfse: teste(&c.sefin.ambiente),
            nfe: teste(&c.nfe.ambiente),
            nfce: teste(&c.nfce.ambiente),
        }
    }
}

/// Escolhe as notas do mes `mes` (`AAAA-MM`) nas pastas de notas de `raiz` (a `[notas].pasta`), com todos os modelos
/// em producao: nota de homologacao fica fora (veja [`selecionar_mes_em`]).
///
/// # Errors
///
/// [`ErroNotas::DataInvalida`] se `mes` nao for `AAAA-MM`; erro da pasta ou do indice de cada modelo.
pub fn selecionar_mes(raiz: &Path, mes: &str, por: Por) -> Result<SelecaoDoMes, ErroNotas> {
    selecionar_mes_em(raiz, mes, por, EmTeste::default())
}

/// Como [`selecionar_mes`], com a nota de homologacao dos modelos `em_teste` dentro do pacote.
///
/// # Errors
///
/// Os de [`selecionar_mes`].
pub fn selecionar_mes_em(
    raiz: &Path,
    mes: &str,
    por: Por,
    em_teste: EmTeste,
) -> Result<SelecaoDoMes, ErroNotas> {
    let notas = Notas::abrir(raiz)?;
    let do_mes = notas.do_mes(mes, por)?;
    let filtro = nfe::Filtro::do_mes(mes)?;
    let mut de_teste_dentro = 0;
    let mut nfse_sem_ambiente = 0;
    let (nfse, teste_nfse): (Vec<Registro>, Vec<Registro>) =
        do_mes.registros.into_iter().partition(|r| {
            // CALADO-OK: a nota sem XML conta como de producao, e o aviso dos totais e do pacote diz quantas sao
            let teste = notas.ambiente_de_teste(r).unwrap_or_else(|| {
                nfse_sem_ambiente += 1;
                false
            });
            de_teste_dentro += usize::from(teste && em_teste.nfse);
            !teste || em_teste.nfse
        });
    let mut de_producao =
        |lista: Vec<nfe::Registro>, aceita: bool| -> (Vec<nfe::Registro>, usize) {
            let (boas, teste): (Vec<_>, Vec<_>) = lista
                .into_iter()
                .partition(|r| r.ambiente != "homologacao" || aceita);
            de_teste_dentro += boas.iter().filter(|r| r.ambiente == "homologacao").count();
            (boas, teste.len())
        };
    let (nfe, teste_nfe) = de_producao(
        filtro.aplicar(NotasNfe::abrir(raiz)?.listar()?),
        em_teste.nfe,
    );
    let (nfce, teste_nfce) = de_producao(
        filtro.aplicar(NotasNfe::abrir_nfce(raiz)?.listar()?),
        em_teste.nfce,
    );
    let nfse_canceladas_sem_evento = nfse
        .iter()
        .filter(|r| r.situacao == Situacao::Cancelada && !notas.tem_evento_de_cancelamento(r))
        .map(|r| r.chave.clone())
        .collect();
    Ok(SelecaoDoMes {
        mes: mes.trim().to_string(),
        por,
        nfse,
        nfe,
        nfce,
        por_emissao: do_mes.por_emissao,
        homologacao: teste_nfse.len() + teste_nfe + teste_nfce,
        homologacao_dentro: de_teste_dentro,
        nfse_canceladas_sem_evento,
        nfse_sem_ambiente,
        nfse_sem_resposta: sem_resposta_do_mes(&notas, mes.trim(), por, em_teste.nfse),
    })
}

/// Quantas DPS sem resposta podem ser do mes: na emissao, as enviadas nele; na competencia, as enviadas dele em diante,
/// porque a anotacao nao guarda a competencia, que pode ser anterior ao envio. A de teste so' conta com a NFS-e em teste.
fn sem_resposta_do_mes(notas: &Notas, mes: &str, por: Por, em_teste: bool) -> Option<usize> {
    let lista = notas.sem_resposta().ok()?;
    let de_brasilia = chrono::FixedOffset::west_opt(3 * 3600)?;
    let conta = lista
        .iter()
        .filter(|s| s.ambiente == 1 || em_teste)
        .filter(|s| {
            // a data que nao se le entra na conta: a duvida e' dita, nao escondida
            chrono::DateTime::from_timestamp(s.enviada_em, 0).is_none_or(|d| {
                let enviada = d.with_timezone(&de_brasilia).format("%Y-%m").to_string();
                match por {
                    Por::Emissao => enviada == mes,
                    Por::Competencia => enviada.as_str() >= mes,
                }
            })
        })
        .count();
    Some(conta)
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

    /// Os totais do mes, por modelo e juntos, com a data que valeu e os avisos da selecao, sem gravar nada (o
    /// `rustnf notas totais`): `mes`, `por`, `data_do_mes`, `nfse`, `nfe`, `nfce`, `total` (cada um como
    /// [`Totais::para_json`]), `por_emissao`, `homologacao_fora`, `homologacao_dentro` e `avisos`.
    #[must_use]
    pub fn totais_para_json(&self) -> serde_json::Value {
        serde_json::json!({
            "mes": self.mes,
            "por": match self.por {
                Por::Competencia => "competencia",
                Por::Emissao => "emissao",
            },
            "data_do_mes": self.por.frase(),
            "nfse": Totais::da_nfse(&self.nfse).para_json(),
            "nfe": Totais::da_nfe(&self.nfe).para_json(),
            "nfce": Totais::da_nfe(&self.nfce).para_json(),
            "total": self.totais().para_json(),
            "por_emissao": self.por_emissao,
            "homologacao_fora": self.homologacao,
            "homologacao_dentro": self.homologacao_dentro,
            "avisos": self.avisos_dos_totais(),
        })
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
        let Some(pacote) = self.montar_zip(raiz)? else {
            return Ok(None);
        };
        atomico::gravar(destino, &pacote.bytes).map_err(|_| ErroNotas::Gravacao)?;
        Ok(Some(ResumoDoPacote {
            caminho: destino.to_path_buf(),
            nfse: self.nfse.len(),
            nfe: self.nfe.len(),
            nfce: self.nfce.len(),
            totais: self.totais(),
            sem_xml: pacote.sem_xml,
            por_emissao: self.por_emissao,
            homologacao: self.homologacao,
            homologacao_dentro: self.homologacao_dentro,
            nfse_canceladas_sem_evento: self.nfse_canceladas_sem_evento.clone(),
            arquivos: pacote.arquivos,
        }))
    }

    /// Monta o `.zip` do mes na memoria, sem gravar nada. `raiz` e' a `[notas].pasta`. Mes sem nota: `None`.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`] se um arquivo da pasta existe e nao se le; [`ErroNotas::Gravacao`] se o `.zip` nao se monta.
    pub fn montar_zip(&self, raiz: &Path) -> Result<Option<PacoteMontado>, ErroNotas> {
        if self.vazia() {
            return Ok(None);
        }
        let mut montagem = Montagem::novo();
        let mut sem_xml = Vec::new();
        let data_da_lista = format!("{}-01", self.mes);

        let notas = Notas::abrir(raiz)?;
        for r in &self.nfse {
            if self.nfse_canceladas_sem_evento.contains(&r.chave) {
                continue;
            }
            let origem = notas.caminho_do_xml(&r.chave, &r.emissao)?;
            match std::fs::read(&origem) {
                Ok(xml) => {
                    montagem.adicionar(&format!("nfse/{}.xml", r.chave), &xml, &r.emissao)?;
                }
                Err(_) => sem_xml.push(r.chave.clone()),
            }
            for e in notas.eventos_guardados(r) {
                let nome = format!("nfse/{}-{}-{}.xml", r.chave, e.tipo, e.sequencia);
                montagem.adicionar(&nome, &e.xml, &r.emissao)?;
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

        let avisos = self.avisos(&sem_xml);
        if !avisos.is_empty() {
            let texto = format!(
                "Pacote do mes {}: o que ficou fora ou incompleto.\r\n\r\n{}\r\n",
                self.mes,
                avisos.join("\r\n\r\n")
            );
            montagem.adicionar("LEIA-ME.txt", texto.as_bytes(), &data_da_lista)?;
        }
        let arquivos = montagem.arquivos;
        Ok(Some(PacoteMontado {
            bytes: montagem.terminar()?,
            sem_xml,
            arquivos,
        }))
    }

    /// Os avisos do pacote, uma frase cada (vao no `LEIA-ME.txt`): os de [`SelecaoDoMes::avisos_da_selecao`],
    /// nota sem XML na pasta e NFS-e escolhida pela emissao.
    #[must_use]
    pub fn avisos(&self, sem_xml: &[String]) -> Vec<String> {
        let mut v = self.avisos_da_selecao();
        v.extend(self.avisos_da_conta());
        if !sem_xml.is_empty() {
            v.push(format!(
                "{} sem o XML na pasta de notas (constam da lista):\r\n{}",
                quantas(sem_xml.len(), "nota", "notas"),
                sem_xml.join("\r\n")
            ));
        }
        if self.por_emissao > 0 {
            v.push(self.aviso_de_por_emissao());
        }
        v
    }

    /// Os avisos de quem so' quer os totais, sem arquivo nenhum: as notas de homologacao que entraram ou ficaram fora da
    /// conta e o que a deixa em duvida. A cancelada sem o evento nao entra aqui: a conta ja' a tem como cancelada.
    #[must_use]
    pub fn avisos_dos_totais(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.homologacao_dentro > 0 {
            v.push(format!(
                "{} de homologação (ambiente de testes, sem valor fiscal) {} na conta: a configuração está em teste. Estes totais não são movimento real.",
                quantas(self.homologacao_dentro, "nota", "notas"),
                if self.homologacao_dentro == 1 { "entrou" } else { "entraram" }
            ));
        }
        if self.homologacao > 0 {
            v.push(format!(
                "{} de homologação (ambiente de testes, sem valor fiscal) {} fora da conta.",
                quantas(self.homologacao, "nota", "notas"),
                if self.homologacao == 1 {
                    "ficou"
                } else {
                    "ficaram"
                }
            ));
        }
        v.extend(self.avisos_da_conta());
        if self.por_emissao > 0 {
            v.push(self.aviso_de_por_emissao());
        }
        v
    }

    /// O que deixa a soma do mes em duvida: a nota que pode existir e nao esta' nela, a que esta' nela sem se saber se vale e a
    /// que tem o valor ilegivel. Vai nos totais e no `LEIA-ME.txt`: um total que parece certo e nao e' engana mais que a falta dele.
    fn avisos_da_conta(&self) -> Vec<String> {
        let mut v = Vec::new();
        match self.nfse_sem_resposta {
            Some(0) => {}
            Some(n) => v.push(format!(
                "{} sem resposta da Sefin {} fora da conta e {} ter sido {}: confira a situação antes de fechar o mês.",
                quantas(n, "nota de serviço enviada", "notas de serviço enviadas"),
                if n == 1 { "está" } else { "estão" },
                if n == 1 { "pode" } else { "podem" },
                if n == 1 { "emitida" } else { "emitidas" }
            )),
            None => v.push(
                "Não deu para ler agora as notas de serviço sem resposta da Sefin: pode haver nota fora da conta. Tente de novo.".into(),
            ),
        }
        let totais = self.totais();
        if totais.sem_resposta > 0 {
            v.push(format!(
                "{} sem a autorização da SEFAZ {} fora da soma: confira a situação antes de fechar o mês.",
                quantas(totais.sem_resposta, "NF-e ou NFC-e", "NF-e ou NFC-e"),
                if totais.sem_resposta == 1 { "está" } else { "estão" }
            ));
        }
        if totais.ilegiveis > 0 {
            v.push(format!(
                "{} com o valor ilegível {} fora da soma.",
                quantas(totais.ilegiveis, "nota", "notas"),
                if totais.ilegiveis == 1 {
                    "está"
                } else {
                    "estão"
                }
            ));
        }
        if self.nfse_sem_ambiente > 0 {
            v.push(format!(
                "{} na conta como de produção: o XML não está na pasta, ou não se lê, e pode ser de teste.",
                quantas(
                    self.nfse_sem_ambiente,
                    "nota de serviço entrou",
                    "notas de serviço entraram"
                )
            ));
        }
        v
    }

    fn aviso_de_por_emissao(&self) -> String {
        format!(
            "{} pela data de emissão: a competência não se lê do XML guardado.",
            quantas(
                self.por_emissao,
                "nota de serviço entrou",
                "notas de serviço entraram"
            )
        )
    }

    /// O que fica fora do pacote ou entra so' por teste, uma frase cada (linhas separadas por `\r\n`): notas de
    /// homologacao (fora, ou dentro com o modelo em teste) e NFS-e cancelada sem o evento do cancelamento (vai so' na
    /// lista).
    #[must_use]
    pub fn avisos_da_selecao(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.homologacao_dentro > 0 {
            v.push(format!(
                "{} de homologação (ambiente de testes, sem valor fiscal) {} no pacote: a configuração está em teste. Não mande este pacote ao contador como movimento real.",
                quantas(self.homologacao_dentro, "nota", "notas"),
                if self.homologacao_dentro == 1 { "está" } else { "estão" }
            ));
        }
        if self.homologacao > 0 {
            v.push(format!(
                "{} de homologação (ambiente de testes, sem valor fiscal) {} fora do pacote.",
                quantas(self.homologacao, "nota", "notas"),
                if self.homologacao == 1 {
                    "ficou"
                } else {
                    "ficaram"
                }
            ));
        }
        if !self.nfse_canceladas_sem_evento.is_empty() {
            v.push(format!(
                "{} sem o evento do cancelamento na pasta: {} só na lista (nfse/notas.csv, situação cancelada), sem o XML, para não contar como receita. Para buscar o evento na Sefin, use \"Conferir situação na Sefin\" na tela Notas (ou `rustnf notas atualizar`) e gere o pacote de novo.\r\n{}",
                quantas(self.nfse_canceladas_sem_evento.len(), "nota de serviço cancelada", "notas de serviço canceladas"),
                if self.nfse_canceladas_sem_evento.len() == 1 { "vai" } else { "vão" },
                self.nfse_canceladas_sem_evento.join("\r\n")
            ));
        }
        v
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
