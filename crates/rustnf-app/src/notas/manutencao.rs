// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que se faz com a pasta de notas alem de guardar e listar: a linha de uma nota, a lista em CSV, a copia dos XML
//! para outra pasta e o indice refeito a partir dos XML guardados.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rustnf::nfse::leitura::{chave_substituida, ler_nfse};

use super::eventos::nome_de_evento;
use super::trava::Trava;
use super::{
    chave_estrita, gravar_json, ErroNotas, Indice, Notas, Registro, Situacao,
    EVENTOS_DE_CANCELAMENTO, INDICE,
};
use crate::atomico;

/// O nome da copia do indice que [`Notas::reindexar`] deixa na pasta antes de gravar o novo.
pub const INDICE_ANTERIOR: &str = "indice.anterior.json";
/// O nome da copia do indice ilegivel que [`Notas::reindexar`] substituiu (a [`INDICE_ANTERIOR`] fica como estava).
pub const INDICE_ILEGIVEL: &str = "indice.ilegivel.json";
/// O nome da lista que [`Notas::exportar`] grava junto dos XML.
pub const LISTA_CSV: &str = "notas.csv";
/// Teto de leitura de um XML de nota ao refazer o indice: 16 MiB.
pub(super) const LIMITE_XML: u64 = 16 * 1024 * 1024;

const TITULOS: &str =
    "emissao;numero;serie;numero_dps;valor_servico;situacao;tomador_documento;tomador_nome;chave";

/// Um campo do CSV. Texto que comeca por `=`, `+`, `-` ou `@` ganha um apostrofo na frente, para a planilha nao o
/// ler como formula; campo com `;`, aspas ou quebra de linha vai entre aspas.
pub(crate) fn campo(texto: &str) -> String {
    let texto = if texto.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{texto}")
    } else {
        texto.to_string()
    };
    if texto.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", texto.replace('"', "\"\""))
    } else {
        texto
    }
}

/// As notas em CSV para planilha: separador `;`, valor com virgula decimal, data `AAAA-MM-DD`, uma linha de titulos
/// e fim de linha CRLF. O CPF/CNPJ do tomador vai inteiro: e' a lista de quem emitiu, para a contabilidade.
#[must_use]
pub fn csv(registros: &[Registro]) -> String {
    let mut saida = format!("{TITULOS}\r\n");
    for r in registros {
        let linha = [
            r.emissao.get(..10).unwrap_or(&r.emissao).to_string(),
            r.numero.clone(),
            r.serie.clone(),
            r.numero_dps.clone(),
            r.valor_servico.replace('.', ","),
            r.situacao.texto().to_string(),
            r.tomador_documento.clone(),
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

/// Cria, vazia, a primeira lista que ainda nao existe em `destino` (`notas.csv`, `notas-2.csv`, `notas-3.csv`...) e devolve o
/// nome dela. Criar e' a pergunta: a pasta que nao responde e' erro, e nao "nome livre", e duas exportacoes ao mesmo tempo
/// nao ficam com o mesmo nome.
pub(super) fn reservar_a_lista(destino: &Path) -> Result<String, ErroNotas> {
    let mut nova = std::fs::OpenOptions::new();
    nova.write(true).create_new(true);
    for n in 1_u32.. {
        let nome = match n {
            1 => LISTA_CSV.to_string(),
            n => format!("notas-{n}.csv"),
        };
        match crate::disco::abrir_com(&nova, &destino.join(&nome)) {
            Ok(_) => return Ok(nome),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    Err(ErroNotas::Gravacao)
}

/// O que [`Notas::exportar`] fez.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Exportadas {
    /// Quantos XML foram copiados.
    pub copiadas: usize,
    /// As chaves das notas do indice cujo XML nao esta na pasta (constam da lista, sem o arquivo).
    pub sem_xml: Vec<String>,
}

/// O que [`Notas::reindexar`] fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reindexado {
    /// Quantas notas o indice novo tem.
    pub notas: usize,
    /// Quantos arquivos `.xml` da pasta ficaram de fora (nao sao uma NFS-e legivel, ou estao fora do lugar).
    pub ignorados: usize,
    /// Quantas notas ficaram como canceladas: a marca do indice anterior (o XML da nota nao a traz) ou o evento de
    /// cancelamento guardado ao lado dela.
    pub canceladas: usize,
    /// O indice anterior nao pode ser lido: nenhuma marca de cancelamento foi aproveitada.
    pub indice_ilegivel: bool,
    /// So' na NF-e: nem a lista anterior nem o arquivo ao lado dela dizem quais notas um EPEC substituiu, e uma pendente pode
    /// ser a de uma venda que ja' tem nota.
    pub substituicoes_perdidas: bool,
    /// So' na NF-e: nem a lista anterior nem o arquivo ao lado dela dizem quais notas foram canceladas sem o evento na pasta, e
    /// uma delas pode ter voltado como autorizada.
    pub canceladas_perdidas: bool,
}

/// As notas de `chaves` perderam o valor: a substituta de cada uma esta' na pasta, e a Sefin so' a autoriza cancelando a outra. So'
/// muda a que ainda valia.
pub(super) fn tirar_as_substituidas(notas: &mut [Registro], chaves: &BTreeSet<String>) {
    for r in notas.iter_mut().filter(|r| chaves.contains(&r.chave)) {
        if matches!(r.situacao, Situacao::Autorizada | Situacao::AnaliseFiscal) {
            r.situacao = Situacao::Substituida;
        }
    }
}

/// As subpastas de `pasta` cujo nome tem exatamente `digitos` digitos (`AAAA` ou `MM`).
pub(super) fn subpastas(pasta: &Path, digitos: usize) -> Result<Vec<PathBuf>, ErroNotas> {
    let mut saida = Vec::new();
    for entrada in crate::disco::read_dir(pasta).map_err(|_| ErroNotas::Leitura)? {
        let entrada = entrada.map_err(|_| ErroNotas::Leitura)?;
        let nome = entrada.file_name();
        let nome = nome.to_string_lossy();
        if nome.len() == digitos
            && nome.bytes().all(|b| b.is_ascii_digit())
            // a pasta que nao se le agora nao some da conta: levaria o mes inteiro
            && crate::disco::se_ha(&entrada.path(), |c| crate::disco::metadata(c))
                .map_err(|_| ErroNotas::Leitura)?
                .is_some_and(|m| m.is_dir())
        {
            saida.push(entrada.path());
        }
    }
    saida.sort();
    Ok(saida)
}

/// A lista vazia porque o arquivo `indice` sumiu, com notas na pasta, nao e' "nenhuma nota": e' erro, e diz como refazer.
pub(super) fn conferir_se_o_indice_sumiu(pasta: &Path, indice: &str) -> Result<(), ErroNotas> {
    let ha = |c: &Path| crate::disco::ha(c).map_err(|_| ErroNotas::Leitura);
    if ha(&pasta.join(indice))? || !ha(pasta)? {
        return Ok(());
    }
    for ano in subpastas(pasta, 4)? {
        for mes in subpastas(&ano, 2)? {
            for e in crate::disco::read_dir(&mes).map_err(|_| ErroNotas::Leitura)? {
                let e = e.map_err(|_| ErroNotas::Leitura)?;
                let nome = e.file_name();
                let nome = nome.to_string_lossy();
                // sem saber o que e', conta como nota: na duvida, a lista sumiu
                let pasta = e.file_type().is_ok_and(|t| t.is_dir());
                if nome.ends_with(".xml") && !nome.starts_with('.') && !pasta {
                    return Err(ErroNotas::IndiceSumiu);
                }
            }
        }
    }
    Ok(())
}

/// Grava a lista vazia antes do primeiro XML da pasta. Sem ela, a gravacao que falha entre o XML e a lista deixaria a primeira
/// nota com cara de lista sumida, e nem a retomada rodaria.
pub(super) fn a_lista_nasce_antes(
    indice: &Path,
    vazia: &impl serde::Serialize,
) -> Result<(), ErroNotas> {
    if crate::disco::ha(indice).map_err(|_| ErroNotas::Leitura)? {
        return Ok(());
    }
    super::gravar_json(indice, vazia)
}

impl Notas {
    /// A linha do indice de uma nota.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::ChaveInvalida`] ou [`ErroNotas::NaoEncontrada`].
    pub fn registro(&self, chave: &str) -> Result<Registro, ErroNotas> {
        let chave = chave_estrita(chave)?;
        self.indice()?
            .notas
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroNotas::NaoEncontrada)
    }

    /// Copia para `destino` o XML de cada nota de `registros` (`<chave>.xml`) e grava la a lista delas em CSV
    /// ([`LISTA_CSV`]). Nada sai da pasta de notas: sao copias. Nota do indice sem o XML na pasta entra na lista e
    /// volta em [`Exportadas::sem_xml`].
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Gravacao`] se nao der para criar a pasta de destino ou gravar nela; [`ErroNotas::Leitura`] se um XML existe e
    /// nao se le.
    pub fn exportar(
        &self,
        registros: &[Registro],
        destino: &Path,
    ) -> Result<Exportadas, ErroNotas> {
        self.exportar_com_a_lista(registros, destino, LISTA_CSV)
    }

    /// [`Notas::exportar`] sem trocar a lista de outro mes que ja' esta' em `destino`: a nova sai com o primeiro nome livre
    /// (`notas.csv`, `notas-2.csv`...), que volta com a conta.
    ///
    /// # Errors
    ///
    /// Os de [`Notas::exportar`].
    pub fn exportar_sem_trocar_a_lista(
        &self,
        registros: &[Registro],
        destino: &Path,
    ) -> Result<(Exportadas, String), ErroNotas> {
        crate::disco::create_dir_all(destino).map_err(|_| ErroNotas::Gravacao)?;
        let lista = reservar_a_lista(destino)?;
        let feito = self.exportar_com_a_lista(registros, destino, &lista);
        if feito.is_err() {
            // CALADO-OK: a pessoa ja' recebe o erro da exportacao; a lista vazia que sobrar nao toma o lugar de nenhuma
            let _ = crate::disco::remove_file(destino.join(&lista));
        }
        feito.map(|feito| (feito, lista))
    }

    fn exportar_com_a_lista(
        &self,
        registros: &[Registro],
        destino: &Path,
        lista: &str,
    ) -> Result<Exportadas, ErroNotas> {
        crate::disco::create_dir_all(destino).map_err(|_| ErroNotas::Gravacao)?;
        let mut saida = Exportadas::default();
        for r in registros {
            let origem = self.caminho_do_xml(&r.chave, &r.emissao)?;
            match crate::disco::bytes_se_ha(&origem).map_err(|_| ErroNotas::Leitura)? {
                Some(xml) => {
                    atomico::gravar(&destino.join(format!("{}.xml", r.chave)), &xml)
                        .map_err(|_| ErroNotas::Gravacao)?;
                    saida.copiadas += 1;
                }
                None => saida.sem_xml.push(r.chave.clone()),
            }
        }
        atomico::gravar(&destino.join(lista), csv(registros).as_bytes())
            .map_err(|_| ErroNotas::Gravacao)?;
        Ok(saida)
    }

    /// A linha do indice de um `xml` guardado em `caminho`, se ele for uma NFS-e legivel, com a chave do nome do
    /// arquivo e na pasta do mes dela.
    fn registro_do_xml(&self, caminho: &Path, xml: &str) -> Option<Registro> {
        let nome = caminho.file_stem()?.to_str()?;
        let chave = chave_estrita(nome).ok()?;
        let mut registro = Registro::da_nfse(&ler_nfse(xml).ok()?);
        if registro.chave.is_empty() {
            registro.chave = chave.to_string();
        }
        let no_lugar = self
            .caminho_do_xml(&registro.chave, &registro.emissao)
            .is_ok_and(|esperado| esperado == caminho);
        (registro.chave == chave && no_lugar).then_some(registro)
    }

    /// Refaz o `indice.json` a partir dos XML guardados em `<AAAA>/<MM>/<chave>.xml`: serve quando o indice se
    /// perdeu ou ficou ilegivel. O indice que havia fica copiado ao lado ([`INDICE_ANTERIOR`]). O XML da nota nao
    /// diz se ela foi cancelada: a situacao que nao e' autorizada (cancelada, substituida, em analise fiscal) e'
    /// aproveitada do indice anterior, quando ele ainda e' legivel, e a nota com o evento de cancelamento guardado ao
    /// lado ([`Notas::guardar_evento`]) volta como cancelada mesmo sem ele; a que outra nota da pasta substituiu volta como
    /// substituida (o XML da substituta diz qual); o resto volta como autorizada e a situacao se confere na Sefin (`notas atualizar`). A numeracao da DPS
    /// (`estado.json`) nao muda.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::Leitura`], [`ErroNotas::Gravacao`] ou [`ErroNotas::Bloqueada`].
    pub fn reindexar(&self) -> Result<Reindexado, ErroNotas> {
        let _trava = Trava::obter(&self.pasta)?;
        let anterior = self.indice_do_arquivo();
        // o que nao se le' agora pode estar bom: refazer sem ele perderia o que so' ele sabe
        if let Err(e @ (ErroNotas::Leitura | ErroNotas::MaisNovo)) = anterior {
            return Err(e);
        }
        let mut feito = Reindexado {
            indice_ilegivel: anterior.is_err(),
            ..Reindexado::default()
        };
        let marcadas: BTreeMap<String, Situacao> = anterior
            .map(|i| i.notas)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.situacao != Situacao::Autorizada)
            .map(|r| (r.chave, r.situacao))
            .collect();

        let mut notas = Vec::new();
        let mut com_cancelamento = BTreeSet::new();
        let mut substituidas = BTreeSet::new();
        for ano in subpastas(&self.pasta, 4)? {
            for mes in subpastas(&ano, 2)? {
                for entrada in crate::disco::read_dir(&mes).map_err(|_| ErroNotas::Leitura)? {
                    let caminho = entrada.map_err(|_| ErroNotas::Leitura)?.path();
                    let oculto = caminho
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
                    if oculto || caminho.extension().is_none_or(|e| e != "xml") {
                        continue;
                    }
                    let nome = caminho.file_name().map(|n| n.to_string_lossy().to_string());
                    if let Some((chave, tipo, _)) = nome.as_deref().and_then(nome_de_evento) {
                        if EVENTOS_DE_CANCELAMENTO.contains(&tipo) {
                            com_cancelamento.insert(chave.to_string());
                        }
                        continue;
                    }
                    // o arquivo alheio nem se abre: preso, ele pararia o indice inteiro
                    let e_nota = caminho
                        .file_stem()
                        .is_some_and(|n| chave_estrita(&n.to_string_lossy()).is_ok());
                    if !e_nota {
                        feito.ignorados += 1;
                        continue;
                    }
                    let xml = super::xml_se_ha(&caminho, LIMITE_XML)?;
                    let lida = xml.and_then(|xml| {
                        let r = self.registro_do_xml(&caminho, &xml)?;
                        Some((r, chave_substituida(&xml)))
                    });
                    match lida {
                        Some((mut registro, substituida)) => {
                            substituidas.extend(substituida);
                            if let Some(situacao) = marcadas.get(&registro.chave) {
                                registro.situacao = *situacao;
                            }
                            notas.push(registro);
                        }
                        None => feito.ignorados += 1,
                    }
                }
            }
        }
        // o evento de cancelamento guardado e' prova: vale mesmo sem o indice anterior
        for r in &mut notas {
            if r.situacao == Situacao::Autorizada && com_cancelamento.contains(&r.chave) {
                r.situacao = Situacao::Cancelada;
            }
        }
        tirar_as_substituidas(&mut notas, &substituidas);
        feito.canceladas = notas
            .iter()
            .filter(|r| r.situacao == Situacao::Cancelada)
            .count();
        notas.sort_by(|a, b| (&a.emissao, &a.chave).cmp(&(&b.emissao, &b.chave)));
        feito.notas = notas.len();

        let caminho_do_indice = self.pasta.join(INDICE);
        let bytes =
            crate::disco::bytes_se_ha(&caminho_do_indice).map_err(|_| ErroNotas::Leitura)?;
        if let Some(bytes) = bytes {
            // o ilegivel vai para outro nome: nao apaga a copia boa da vez anterior
            let copia = if feito.indice_ilegivel {
                INDICE_ILEGIVEL
            } else {
                INDICE_ANTERIOR
            };
            atomico::gravar(&self.pasta.join(copia), &bytes).map_err(|_| ErroNotas::Gravacao)?;
        }
        gravar_json(
            &caminho_do_indice,
            &Indice {
                versao: 1,
                notas,
                substituidas: Some(substituidas),
                falta_ler: false,
            },
        )?;
        Ok(feito)
    }
}
