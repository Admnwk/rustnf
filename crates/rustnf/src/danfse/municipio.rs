// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Codigo IBGE de 7 digitos -> (nome, UF), pela tabela embutida em `dados/municipios.csv`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const TABELA: &str = include_str!("../../dados/municipios.csv");

type Tabela = BTreeMap<&'static str, (&'static str, &'static str)>;

/// codigo IBGE -> (nome como a ANATEL grava, UF)
fn tabela() -> &'static Tabela {
    static T: OnceLock<Tabela> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tabela::new();
        for l in TABELA
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .skip(1)
        {
            let c: Vec<&'static str> = l.trim_end_matches('\r').split(';').collect();
            if c.len() >= 3 {
                t.insert(c[0], (c[2], c[1]));
            }
        }
        t
    })
}

/// Nome (em maiusculas, como a tabela grava) e UF do municipio de codigo IBGE `ibge` (7 digitos, sem espaco), se
/// constar da tabela embutida. E' a mesma tabela que o DANFSe usa para escrever o municipio na nota.
///
/// ```ignore
/// assert_eq!(rustnf::danfse::municipio::buscar("4106902"), Some(("CURITIBA".into(), "PR".into())));
/// ```
#[must_use]
pub fn buscar(ibge: &str) -> Option<(String, String)> {
    tabela()
        .get(ibge)
        .map(|(nome, uf)| ((*nome).to_string(), (*uf).to_string()))
}

/// Um municipio da tabela embutida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Municipio {
    /// Codigo IBGE de 7 digitos.
    pub ibge: &'static str,
    /// Nome em maiusculas, como a tabela grava (`nome_proprio` o deixa para a tela).
    pub nome: &'static str,
    /// Sigla da UF.
    pub uf: &'static str,
}

/// (municipio, nome sem acento e em minusculas), na ordem do codigo IBGE.
fn para_busca() -> &'static [(Municipio, String)] {
    static L: OnceLock<Vec<(Municipio, String)>> = OnceLock::new();
    L.get_or_init(|| {
        tabela()
            .iter()
            .map(|(ibge, (nome, uf))| {
                (Municipio { ibge, nome, uf }, crate::texto::sem_acento(nome))
            })
            .collect()
    })
}

/// Procura municipios pelo nome, para quem nao sabe o codigo IBGE: cada palavra do termo (sem acento, sem caixa)
/// tem de estar no nome, ou ser a sigla da UF (`uberaba mg`); so' digitos procuram pelo inicio do codigo. Primeiro
/// os nomes que comecam pelo termo, depois os que o contem; dentro de cada grupo, em ordem alfabetica. No maximo
/// `limite`; termo vazio nao acha nada.
#[must_use]
pub fn procurar(termo: &str, limite: usize) -> Vec<Municipio> {
    let termo = crate::texto::sem_acento(termo.trim());
    if termo.is_empty() {
        return Vec::new();
    }
    if termo.bytes().all(|b| b.is_ascii_digit()) {
        return para_busca()
            .iter()
            .filter(|(m, _)| m.ibge.starts_with(&termo))
            .take(limite)
            .map(|(m, _)| *m)
            .collect();
    }
    let palavras: Vec<&str> = termo.split_whitespace().collect();
    // a palavra de 2 letras que e' uma UF filtra pela UF, mas tambem vale como pedaco do nome (`sao jose do rio`)
    let casa = |m: &Municipio, nome: &str| {
        palavras
            .iter()
            .all(|p| nome.contains(p) || m.uf.eq_ignore_ascii_case(p))
    };
    // o termo sem as siglas de UF, para saber se o nome comeca por ele
    let inicio: String = palavras
        .iter()
        .filter(|p| !(p.len() == 2 && UFS.contains(&p.to_ascii_uppercase().as_str())))
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    let mut achados: Vec<&(Municipio, String)> =
        para_busca().iter().filter(|(m, n)| casa(m, n)).collect();
    achados.sort_by(|(_, a), (_, b)| {
        let ia = !a.starts_with(&inicio);
        let ib = !b.starts_with(&inicio);
        ia.cmp(&ib).then_with(|| a.cmp(b))
    });
    achados.into_iter().take(limite).map(|(m, _)| *m).collect()
}

const UFS: [&str; 27] = [
    "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO", "MA", "MG", "MS", "MT", "PA", "PB", "PE",
    "PI", "PR", "RJ", "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
];

/// `SAO JOSE DO RIO PRETO` -> `Sao Jose do Rio Preto` (preposicoes em minuscula, apos apostrofo ou hifen em
/// maiuscula): o nome da tabela como a tela o mostra.
#[must_use]
pub fn nome_proprio(maiusculas: &str) -> String {
    const MINUSCULAS: [&str; 6] = ["de", "da", "do", "das", "dos", "e"];
    let mut palavras = Vec::new();
    for (i, palavra) in maiusculas.split_whitespace().enumerate() {
        let baixa = palavra.to_lowercase();
        if i > 0 && MINUSCULAS.contains(&baixa.as_str()) {
            palavras.push(baixa);
            continue;
        }
        let mut saida = String::new();
        let mut inicio = true;
        for c in baixa.chars() {
            if inicio {
                saida.extend(c.to_uppercase());
            } else {
                saida.push(c);
            }
            inicio = c == '\'' || c == '-';
        }
        palavras.push(saida);
    }
    palavras.join(" ")
}

#[cfg(test)]
mod testes {
    use super::*;

    fn codigos(v: &[Municipio]) -> Vec<&'static str> {
        v.iter().map(|m| m.ibge).collect()
    }

    #[test]
    fn procura_pelo_nome_sem_acento_nem_caixa() {
        let r = procurar("uberaba", 10);
        assert_eq!(codigos(&r), ["3170107"]);
        assert_eq!(r[0].nome, "UBERABA");
        assert_eq!(r[0].uf, "MG");
        // acento e caixa nao importam; o nome que comeca pelo termo vem antes do que so' o contem
        let r = procurar("sao paulo", 50);
        assert_eq!(r[0].ibge, "3550308");
        assert!(r.iter().all(|m| sem(m.nome).contains("sao paulo")));
        let r = procurar("SÃO PAULO", 50);
        assert_eq!(r[0].ibge, "3550308");
    }

    fn sem(t: &str) -> String {
        crate::texto::sem_acento(t)
    }

    #[test]
    fn sigla_da_uf_filtra_e_varias_palavras_valem_juntas() {
        // ha Santa Rita em varias UF: a sigla escolhe
        let todos = procurar("santa rita", 100);
        assert!(todos.iter().any(|m| m.uf == "PB") && todos.iter().any(|m| m.uf == "MA"));
        let pb = procurar("santa rita pb", 100);
        assert!(!pb.is_empty() && pb.iter().all(|m| m.uf == "PB"));
        assert_eq!(pb[0].nome, "SANTA RITA");
        // palavras fora de ordem tambem acham
        assert_eq!(procurar("preto rio jose", 5)[0].ibge, "3549805");
    }

    #[test]
    fn digitos_procuram_pelo_inicio_do_codigo_e_vazio_nao_acha() {
        assert_eq!(codigos(&procurar("3170107", 5)), ["3170107"]);
        assert!(procurar("317", 500)
            .iter()
            .all(|m| m.ibge.starts_with("317")));
        assert!(procurar("", 5).is_empty());
        assert!(procurar("   ", 5).is_empty());
        assert!(procurar("xyzwq", 5).is_empty());
        assert_eq!(procurar("a", 3).len(), 3);
    }

    #[test]
    fn nome_proprio_trata_preposicao_e_apostrofo() {
        assert_eq!(
            nome_proprio("SÃO JOSÉ DO RIO PRETO"),
            "São José do Rio Preto"
        );
        assert_eq!(
            nome_proprio("ALTA FLORESTA D'OESTE"),
            "Alta Floresta D'Oeste"
        );
    }
}
