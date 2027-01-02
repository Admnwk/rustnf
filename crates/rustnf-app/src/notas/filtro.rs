// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O filtro das notas da pasta: periodo, situacao e busca por texto.

use super::{ErroNotas, Registro, Situacao};

/// Uma chave de acesso colada na busca tem pelo menos este tamanho (a chave inteira tem 50).
const MINIMO_DA_CHAVE: usize = 20;

/// Quais notas do indice interessam. Sem nada preenchido, todas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filtro {
    de: Option<String>,
    ate: Option<String>,
    situacao: Option<Situacao>,
    palavras: Vec<Palavra>,
    chave: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Palavra {
    texto: String,
    codigo: String,
}

/// Minusculas e sem acento (so' as letras do portugues): a busca nao distingue `Joao` de `JOÃO`, nem do `JOÃO` com o
/// acento separado da letra ([`rustnf::texto::composto`]).
#[must_use]
pub fn sem_acento(texto: &str) -> String {
    rustnf::texto::composto(texto)
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            outro => outro,
        })
        .collect()
}

fn so_digitos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_digit).collect()
}

/// A palavra da busca como documento, numero ou chave: sem pontuacao, em maiusculas e a partir do primeiro algarismo (`CNPJ12.ABC...`
/// e `NFe35...` perdem o rotulo). Vazia = nao tem algarismo. As letras do meio contam: sao as do CNPJ alfanumerico, e sem elas a busca
/// acharia a empresa errada, com os mesmos algarismos.
#[must_use]
pub fn codigo_da_busca(texto: &str) -> String {
    texto
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// O texto da busca a partir do primeiro algarismo: sem o rotulo da frente (`NFe`, `chave`, `CNPJ`).
#[must_use]
pub fn sem_rotulo(busca: &str) -> &str {
    busca.trim_start_matches(|c: char| !c.is_ascii_digit())
}

/// O trecho de chave vem numa palavra so' ou em grupos do mesmo tamanho, de ate' 10 posicoes (o ultimo pode ser menor). `CNPJ nome` e
/// `numero CNPJ` tambem passam do minimo, mas sao palavras a procurar, e nao chave.
fn em_grupos_de_chave(busca: &str) -> bool {
    let tamanhos: Vec<usize> = busca
        .split_whitespace()
        .map(|p| p.chars().filter(char::is_ascii_alphanumeric).count())
        .filter(|n| *n > 0)
        .collect();
    let Some((ultimo, antes)) = tamanhos.split_last() else {
        return false;
    };
    let Some(grupo) = antes.first() else {
        return true;
    };
    *grupo <= 10 && ultimo <= grupo && antes.iter().all(|n| n == grupo)
}

/// A busca como chave da NF-e ou da NFC-e, inteira ou um trecho de 20 posicoes ou mais: so' algarismos, ou o comeco dela com letra so' no
/// CNPJ (posicoes 7 a 18). Um nome comprido que comeca por numero nao vira chave, nem o CNPJ junto com o nome ou com o numero da nota.
#[must_use]
pub fn chave_dfe_da_busca(busca: &str) -> Option<String> {
    let c = codigo_da_busca(busca);
    let fora_do_cnpj = |(i, b): (usize, u8)| b.is_ascii_digit() || (6..18).contains(&i);
    (c.len() >= MINIMO_DA_CHAVE
        && (c.bytes().all(|b| b.is_ascii_digit()) || c.bytes().enumerate().all(fora_do_cnpj))
        && (c.len() == 44 || em_grupos_de_chave(sem_rotulo(busca))))
    .then_some(c)
}

/// `AAAA-MM-DD` com mes de 1 a 12 e dia de 1 a 31.
pub(super) fn dia_valido(data: &str) -> bool {
    let b = data.as_bytes();
    let numero = |de: usize, ate: usize| {
        data.get(de..ate)
            .filter(|t| t.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|t| t.parse::<u32>().ok())
    };
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && numero(0, 4).is_some_and(|a| a >= 2000)
        && numero(5, 7).is_some_and(|m| (1..=12).contains(&m))
        && numero(8, 10).is_some_and(|d| (1..=31).contains(&d))
}

pub(super) fn dia(data: Option<&str>) -> Result<Option<String>, ErroNotas> {
    match data.map(str::trim).filter(|d| !d.is_empty()) {
        None => Ok(None),
        Some(d) if dia_valido(d) => Ok(Some(d.to_string())),
        Some(_) => Err(ErroNotas::DataInvalida),
    }
}

/// A busca como parte de uma chave de acesso: so' letras e digitos (com espacos ou pontuacao de agrupamento),
/// comecando pelos 7 digitos do municipio, com pelo menos 20 posicoes. Devolve a chave limpa, em maiusculas. Um nome
/// comprido, mesmo com numero no meio, nao vira chave por engano, nem o CNPJ junto com o nome ou com o numero da nota.
#[must_use]
pub fn chave_da_busca(busca: &str) -> Option<String> {
    let limpa: String = busca
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let so_chave = busca
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '.' | '-' | '/'));
    (so_chave
        && limpa.len() >= MINIMO_DA_CHAVE
        && limpa.bytes().take(7).all(|b| b.is_ascii_digit())
        && (super::chave_estrita(&limpa).is_ok() || em_grupos_de_chave(busca)))
    .then_some(limpa)
}

impl Filtro {
    /// O filtro de um periodo (`de` e `ate` em `AAAA-MM-DD`, os dois inclusive), de uma situacao e de uma busca. A
    /// busca acha todas as palavras, em qualquer ordem, no nome do tomador (sem acento), no CPF/CNPJ dele, no numero
    /// da NFS-e ou no da DPS; uma chave de acesso colada (inteira ou um trecho do comeco) acha a nota por ela.
    ///
    /// # Errors
    ///
    /// [`ErroNotas::DataInvalida`] se `de` ou `ate` nao for `AAAA-MM-DD`.
    pub fn novo(
        de: Option<&str>,
        ate: Option<&str>,
        situacao: Option<Situacao>,
        busca: &str,
    ) -> Result<Self, ErroNotas> {
        Ok(Self {
            de: dia(de)?,
            ate: dia(ate)?,
            situacao,
            palavras: sem_acento(busca)
                .split_whitespace()
                .map(|p| Palavra {
                    codigo: codigo_da_busca(p),
                    texto: p.to_string(),
                })
                .collect(),
            chave: chave_da_busca(busca),
        })
    }

    /// O filtro das notas de um mes (`AAAA-MM`).
    ///
    /// # Errors
    ///
    /// [`ErroNotas::DataInvalida`] se `mes` nao for `AAAA-MM`.
    pub fn do_mes(mes: &str) -> Result<Self, ErroNotas> {
        let mes = mes.trim();
        let primeiro = format!("{mes}-01");
        if mes.len() != 7 || !dia_valido(&primeiro) {
            return Err(ErroNotas::DataInvalida);
        }
        Ok(Self {
            de: Some(primeiro),
            ate: Some(format!("{mes}-31")),
            ..Self::default()
        })
    }

    /// A nota passa no filtro.
    #[must_use]
    pub fn aceita(&self, r: &Registro) -> bool {
        let dia = r.emissao.get(..10).unwrap_or(&r.emissao);
        if self.de.as_deref().is_some_and(|de| dia < de)
            || self.ate.as_deref().is_some_and(|ate| dia > ate)
            || self.situacao.is_some_and(|s| s != r.situacao)
        {
            return false;
        }
        if let Some(chave) = &self.chave {
            return r.chave.contains(chave.as_str());
        }
        if self.palavras.is_empty() {
            return true;
        }
        let nome = sem_acento(&r.tomador_nome);
        let documento = codigo_da_busca(&r.tomador_documento);
        let numeros = format!("{} {}", so_digitos(&r.numero), so_digitos(&r.numero_dps));
        self.palavras.iter().all(|p| {
            nome.contains(p.texto.as_str())
                || (!p.codigo.is_empty()
                    && (documento.contains(&p.codigo) || numeros.contains(&p.codigo)))
        })
    }

    /// As notas da lista que passam no filtro, na ordem em que vieram.
    #[must_use]
    pub fn aplicar(&self, notas: Vec<Registro>) -> Vec<Registro> {
        notas.into_iter().filter(|r| self.aceita(r)).collect()
    }
}

#[cfg(test)]
mod testes {
    use super::{chave_da_busca, chave_dfe_da_busca, codigo_da_busca, sem_acento};

    #[test]
    fn a_palavra_da_busca_perde_o_rotulo_e_a_pontuacao_e_guarda_as_letras_do_cnpj() {
        for (digitado, codigo) in [
            ("11.222.333/0001-81", "11222333000181"),
            ("12.abc.345/01de-35", "12ABC34501DE35"),
            ("CNPJ12ABC345", "12ABC345"),
            ("padaria", ""),
            ("", ""),
        ] {
            assert_eq!(codigo_da_busca(digitado), codigo, "{digitado}");
        }
    }

    #[test]
    fn a_chave_colada_se_reconhece_com_letra_so_no_cnpj_e_o_nome_comprido_nao_vira_chave() {
        let chave = "35261012ABC34501DE35550010000000041000000044";
        for busca in [
            chave,
            &format!("NFe{chave}"),
            &format!("chave {chave}"),
            &chave[..20],
            &"1".repeat(30),
            // em grupos de 4, inteira e so' o comeco, e quebrada em duas linhas
            &rustnf::chave_dfe::formatar(chave),
            "3526 1012 ABC3 4501 DE35 55",
            "3526101 2ABC34501DE35550010000000041000000044",
        ] {
            assert!(chave_dfe_da_busca(busca).is_some(), "{busca}");
        }
        for busca in [
            "24 horas sao paulo centro ltda",
            "3M do Brasil Comercio Ltda 2026",
            "352610 Empresa Brasileira de Testes 2",
            &chave[..19],
            "Maria da Conceicao",
        ] {
            assert_eq!(chave_dfe_da_busca(busca), None, "{busca}");
        }
    }

    #[test]
    fn o_cnpj_junto_com_o_nome_ou_com_o_numero_da_nota_nao_vira_chave() {
        for busca in [
            "11.222.333/0001-81 padaria",
            "11222333000181 000000123",
            "000000123 11222333000181",
            "11.222.333/0001-81 52998224725",
        ] {
            assert_eq!(chave_dfe_da_busca(busca), None, "{busca}");
            assert_eq!(chave_da_busca(busca), None, "{busca}");
        }
    }

    #[test]
    fn busca_sem_acento_iguala_o_acento_separado_da_letra() {
        assert_eq!(sem_acento("JOA\u{303}O"), "joao");
        assert_eq!(sem_acento("JOÃO"), "joao");
        assert_eq!(sem_acento("Conceic\u{327}a\u{303}o"), "conceicao");
    }
}
