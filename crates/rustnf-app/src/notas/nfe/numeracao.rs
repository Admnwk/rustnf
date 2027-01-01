// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A numeracao da pasta: uma sequencia por serie E por ambiente. Homologacao e producao sao bases separadas na SEFAZ, e a
//! nota de teste nao gasta numero da producao: sem a separacao, a primeira nota de producao de quem testou antes saia com
//! um numero adiante, e os de tras viravam numeros pulados, a inutilizar.
//!
//! O `estado.json` de antes guardava uma sequencia so' para os dois ambientes. [`Estado::separado`] a divide uma vez, na
//! primeira gravacao: a homologacao continua de onde estava; a producao volta, um a um, os numeros que sao comprovadamente
//! de nota ou faixa de homologacao, e para no primeiro que nao e' (nota de producao, numero que a SEFAZ disse ja ter, ou o
//! proximo que a pessoa definiu). Na duvida o numero fica gasto: pular se inutiliza, repetir a SEFAZ recusa.

use std::collections::{BTreeMap, BTreeSet};

use rustnf::nfe::vigencias::Ambiente;
use serde::{Deserialize, Serialize};

use super::super::{ler_versionado, trava::Trava, ErroNotas};
use super::{gravar_json, serie_nfe, Indice, NotasNfe, Registro, Situacao, NUMERO_MAXIMO};

const ESTADO: &str = "estado.json";
/// A versao do `estado.json` com uma sequencia por ambiente.
const VERSAO: u32 = 2;

type Series = BTreeMap<String, u64>;

/// O ambiente do texto da configuracao e do indice (`homologacao` ou `producao`). O que nao diz homologacao conta como
/// producao: na duvida, o numero fica gasto onde ele vale.
#[must_use]
pub fn ambiente_de(texto: &str) -> Ambiente {
    if texto == "homologacao" {
        Ambiente::Homologacao
    } else {
        Ambiente::Producao
    }
}

/// Numeros em ordem crescente como faixas seguidas: `[2, 3, 4, 7]` vira `[(2, 4), (7, 7)]`.
#[must_use]
pub fn faixas(numeros: &[u64]) -> Vec<(u64, u64)> {
    let mut saida: Vec<(u64, u64)> = Vec::new();
    for n in numeros {
        match saida.last_mut() {
            Some((_, ate)) if ate.checked_add(1) == Some(*n) => *ate = *n,
            _ => saida.push((*n, *n)),
        }
    }
    saida
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Estado {
    versao: u32,
    /// Ultimo numero consumido em producao, por serie.
    series: Series,
    /// Ate onde a numeracao da producao veio de outro sistema (`definir_proximo`): o que esta ate aqui nao e' numero pulado.
    bases: Series,
    /// O mesmo que `series`, da homologacao.
    #[serde(skip_serializing_if = "Series::is_empty")]
    series_homologacao: Series,
    /// O mesmo que `bases`, da homologacao.
    #[serde(skip_serializing_if = "Series::is_empty")]
    bases_homologacao: Series,
}

/// Poe `numero` na serie, so' para a frente. Devolve se mudou.
fn avancar(series: &mut Series, serie: String, numero: u64) -> bool {
    let atual = series.entry(serie).or_insert(0);
    let anda = numero > *atual;
    if anda {
        *atual = numero;
    }
    anda
}

impl Estado {
    fn series(&self, ambiente: Ambiente) -> &Series {
        match ambiente {
            Ambiente::Producao => &self.series,
            Ambiente::Homologacao => &self.series_homologacao,
        }
    }

    fn bases(&self, ambiente: Ambiente) -> &Series {
        match ambiente {
            Ambiente::Producao => &self.bases,
            Ambiente::Homologacao => &self.bases_homologacao,
        }
    }

    /// Consome o numero na serie do ambiente. Devolve se mudou.
    fn consumir(&mut self, ambiente: Ambiente, serie: String, numero: u64) -> bool {
        let series = match ambiente {
            Ambiente::Producao => &mut self.series,
            Ambiente::Homologacao => &mut self.series_homologacao,
        };
        avancar(series, serie, numero)
    }

    /// Consome o numero da nota, no ambiente dela. Devolve se mudou.
    pub(super) fn consumir_da_nota(&mut self, r: &Registro) -> bool {
        serie_nfe(&r.serie)
            .is_ok_and(|serie| self.consumir(ambiente_de(&r.ambiente), serie, r.numero_inteiro()))
    }

    /// Uma sequencia so' para os dois ambientes: o formato de antes.
    fn junto(&self) -> bool {
        self.versao < VERSAO && !(self.series.is_empty() && self.bases.is_empty())
    }

    /// O estado de antes com as sequencias separadas (veja o modulo). O que ja esta separado volta igual.
    fn separado(self, indice: &Indice) -> Self {
        if !self.junto() {
            return self;
        }
        let mut novo = Self {
            versao: VERSAO,
            bases: self.bases.clone(),
            // a homologacao segue de onde a pasta estava, e o que ficou para tras nao e' numero pulado dela
            series_homologacao: self.series.clone(),
            bases_homologacao: self.series.clone(),
            ..Self::default()
        };
        for (serie, ultimo) in self.series {
            // CALADO-OK: serie sem base = a numeracao dela comecou aqui, no 1
            let base = self.bases.get(&serie).copied().unwrap_or(0);
            let mut fica = ultimo;
            while fica > base && so_de_teste(indice, &serie, fica) {
                fica -= 1;
            }
            novo.series.insert(serie, fica);
        }
        novo
    }
}

/// Os numeros que as notas e as faixas do ambiente gastam na serie (de uma faixa, o ultimo).
fn gastos<'a>(
    indice: &'a Indice,
    ambiente: Ambiente,
    serie: &'a str,
) -> impl Iterator<Item = u64> + 'a {
    let das_notas = indice
        .notas
        .iter()
        .filter(move |r| r.situacao.consome_numero() && ambiente_de(&r.ambiente) == ambiente)
        .filter_map(move |r| numero_da_serie(r, serie));
    let das_faixas = indice
        .inutilizacoes
        .iter()
        .filter(move |i| {
            ambiente_de(&i.ambiente) == ambiente && serie_nfe(&i.serie).as_deref() == Ok(serie)
        })
        .map(|i| i.fim);
    das_notas.chain(das_faixas)
}

fn maior_do_indice(indice: &Indice, ambiente: Ambiente, serie: &str) -> u64 {
    // CALADO-OK: nenhuma nota nem faixa na serie = nenhum numero gasto
    gastos(indice, ambiente, serie).max().unwrap_or(0)
}

/// O numero e' de uma nota ou faixa de homologacao, e de nenhuma de producao.
fn so_de_teste(indice: &Indice, serie: &str, numero: u64) -> bool {
    ocupante_em(indice, Ambiente::Homologacao, serie, numero).is_some()
        && ocupante_em(indice, Ambiente::Producao, serie, numero).is_none()
}

pub(super) fn numero_da_serie(r: &Registro, serie: &str) -> Option<u64> {
    (serie_nfe(&r.serie).as_deref() == Ok(serie)).then(|| r.numero_inteiro())
}

/// Quem esta com um numero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ocupante {
    /// Uma nota da pasta (a chave e a situacao).
    Nota(String, Situacao),
    /// Uma faixa inutilizada.
    Inutilizada,
}

pub(super) fn ocupante_em(
    indice: &Indice,
    ambiente: Ambiente,
    serie: &str,
    numero: u64,
) -> Option<Ocupante> {
    if let Some(r) = indice
        .notas
        .iter()
        .filter(|r| r.situacao.consome_numero() && ambiente_de(&r.ambiente) == ambiente)
        .find(|r| numero_da_serie(r, serie) == Some(numero))
    {
        return Some(Ocupante::Nota(r.chave.clone(), r.situacao));
    }
    indice
        .inutilizacoes
        .iter()
        .any(|i| {
            ambiente_de(&i.ambiente) == ambiente
                && serie_nfe(&i.serie).as_deref() == Ok(serie)
                && (i.inicio..=i.fim).contains(&numero)
        })
        .then_some(Ocupante::Inutilizada)
}

impl NotasNfe {
    /// O estado da numeracao, ja com uma sequencia por ambiente (o arquivo de antes e' separado na leitura e gravado
    /// assim na primeira gravacao, em [`NotasNfe::travar`]).
    pub(super) fn estado(&self, indice: &Indice) -> Result<Estado, ErroNotas> {
        Ok(self.estado_gravado()?.separado(indice))
    }

    /// O `estado.json` como esta'. O de uma versao mais nova se recusa: regravado aqui, o que esta nao conhece sumiria.
    fn estado_gravado(&self) -> Result<Estado, ErroNotas> {
        ler_versionado(&self.pasta.join(ESTADO), VERSAO)
    }

    pub(super) fn gravar_estado(&self, mut estado: Estado) -> Result<(), ErroNotas> {
        estado.versao = VERSAO;
        gravar_json(&self.pasta.join(ESTADO), &estado)
    }

    /// A trava da pasta para gravar. O `estado.json` de uma sequencia so' e' separado e gravado AQUI, antes de qualquer
    /// mudanca no indice: a separacao olha o indice, e olhar depois de uma nota nova mudaria a conta.
    pub(super) fn travar(&self) -> Result<Trava, ErroNotas> {
        let trava = Trava::obter(&self.pasta)?;
        self.separar_a_numeracao()?;
        Ok(trava)
    }

    /// Separa por ambiente o `estado.json` de uma versao que os juntava. So' com a trava na mao.
    pub(super) fn separar_a_numeracao(&self) -> Result<(), ErroNotas> {
        let estado = self.estado_gravado()?;
        if estado.junto() {
            self.gravar_estado(estado.separado(&self.indice()?))?;
        }
        Ok(())
    }

    /// Quem esta com o numero da serie no ambiente, se alguem esta.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`] ou erro de leitura.
    pub fn ocupante(
        &self,
        ambiente: Ambiente,
        serie: &str,
        numero: u64,
    ) -> Result<Option<Ocupante>, ErroNotas> {
        let serie = serie_nfe(serie)?;
        Ok(ocupante_em(&self.indice()?, ambiente, &serie, numero))
    }

    /// Os numeros da faixa que ja estao com uma nota ou com uma faixa inutilizada do ambiente, em ordem: o que impede de
    /// inutiliza-la.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`] ou erro de leitura.
    pub fn ocupados_na_faixa(
        &self,
        ambiente: Ambiente,
        serie: &str,
        inicio: u64,
        fim: u64,
    ) -> Result<Vec<(u64, Ocupante)>, ErroNotas> {
        let serie = serie_nfe(serie)?;
        let indice = self.indice()?;
        let mut v: Vec<(u64, Ocupante)> = indice
            .notas
            .iter()
            .filter(|r| r.situacao.consome_numero() && !r.inutilizavel_por_substituicao())
            .filter(|r| ambiente_de(&r.ambiente) == ambiente)
            .filter_map(|r| {
                numero_da_serie(r, &serie)
                    .filter(|n| (inicio..=fim).contains(n))
                    .map(|n| (n, Ocupante::Nota(r.chave.clone(), r.situacao)))
            })
            .collect();
        for i in &indice.inutilizacoes {
            if ambiente_de(&i.ambiente) == ambiente
                && serie_nfe(&i.serie).as_deref() == Ok(serie.as_str())
                && i.inicio <= fim
                && i.fim >= inicio
            {
                v.push((i.inicio.max(inicio), Ocupante::Inutilizada));
            }
        }
        v.sort_by_key(|(n, _)| *n);
        Ok(v)
    }

    /// O proximo numero da serie no ambiente: um acima do maior ja consumido, pendente ou inutilizado NELE; 1 numa serie
    /// nova. Nao reserva nada: quem reserva e' [`NotasNfe::guardar_pendente`].
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`] ou erro de leitura.
    pub fn proximo_numero(&self, ambiente: Ambiente, serie: &str) -> Result<u64, ErroNotas> {
        let serie = serie_nfe(serie)?;
        let indice = self.indice()?;
        let estado = self.estado(&indice)?;
        Ok(ultimo_numero(&indice, &estado, ambiente, &serie).saturating_add(1))
    }

    /// Os numeros PULADOS da serie no ambiente: abaixo do ultimo consumido e sem nota nem faixa inutilizada. Sao os que se
    /// inutilizam.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`] ou erro de leitura.
    pub fn pulados(&self, ambiente: Ambiente, serie: &str) -> Result<Vec<u64>, ErroNotas> {
        let serie = serie_nfe(serie)?;
        let indice = self.indice()?;
        let estado = self.estado(&indice)?;
        let ultimo = ultimo_numero(&indice, &estado, ambiente, &serie);
        // CALADO-OK: serie sem base = a numeracao dela comecou aqui, no 1
        let base = estado.bases(ambiente).get(&serie).copied().unwrap_or(0);
        // uma passada no indice: perguntar numero a numero custava notas x numeros
        let mut ocupados: BTreeSet<u64> = (indice.notas.iter())
            .filter(|r| r.situacao.consome_numero() && ambiente_de(&r.ambiente) == ambiente)
            .filter_map(|r| numero_da_serie(r, &serie))
            .collect();
        for i in &indice.inutilizacoes {
            if ambiente_de(&i.ambiente) == ambiente
                && serie_nfe(&i.serie).as_deref() == Ok(serie.as_str())
            {
                ocupados.extend(i.inicio.max(base + 1)..=i.fim.min(ultimo));
            }
        }
        Ok((base + 1..=ultimo)
            .filter(|n| !ocupados.contains(n))
            .collect())
    }

    /// O numero ficou com outra chave na SEFAZ (rejeicao 539): consome o numero da serie sem nota nesta pasta.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::NumeroInvalido`] ou erro de gravacao.
    pub fn consumir_numero(
        &self,
        ambiente: Ambiente,
        serie: &str,
        numero: u64,
    ) -> Result<(), ErroNotas> {
        if numero == 0 || numero > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let _trava = self.travar()?;
        self.consumir_sob_trava(ambiente, serie, numero)
    }

    /// Faz a serie continuar em `proximo` no ambiente: para quem ja emitia por outro sistema. So' anda para a frente:
    /// `proximo` abaixo do [`NotasNfe::proximo_numero`] de agora seria um numero ja gasto.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::SerieInvalida`], [`ErroNotas::NumeroInvalido`], [`ErroNotas::NumeroNfeOcupado`] ou erro de pasta.
    pub fn definir_proximo(
        &self,
        ambiente: Ambiente,
        serie: &str,
        proximo: u64,
    ) -> Result<(), ErroNotas> {
        let normal = serie_nfe(serie)?;
        if proximo == 0 || proximo > NUMERO_MAXIMO {
            return Err(ErroNotas::NumeroInvalido);
        }
        let _trava = self.travar()?;
        if proximo < self.proximo_numero(ambiente, &normal)? {
            return Err(ErroNotas::NumeroNfeOcupado);
        }
        let mut estado = self.estado(&self.indice()?)?;
        estado.consumir(ambiente, normal.clone(), proximo - 1);
        let bases = match ambiente {
            Ambiente::Producao => &mut estado.bases,
            Ambiente::Homologacao => &mut estado.bases_homologacao,
        };
        avancar(bases, normal, proximo - 1);
        self.gravar_estado(estado)
    }

    pub(super) fn consumir_sob_trava(
        &self,
        ambiente: Ambiente,
        serie: &str,
        numero: u64,
    ) -> Result<(), ErroNotas> {
        let mut estado = self.estado(&self.indice()?)?;
        if estado.consumir(ambiente, serie_nfe(serie)?, numero) {
            self.gravar_estado(estado)?;
        }
        Ok(())
    }
}

fn ultimo_numero(indice: &Indice, estado: &Estado, ambiente: Ambiente, serie: &str) -> u64 {
    // CALADO-OK: serie sem registro no estado = so' o indice diz o que se gastou (a linha de baixo)
    let confirmado = estado.series(ambiente).get(serie).copied().unwrap_or(0);
    confirmado.max(maior_do_indice(indice, ambiente, serie))
}
