// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O CSV dos cadastros: ler (separador `;` ou `,` pelo cabecalho, UTF-8 com ou sem BOM, aspas no padrao das
//! planilhas) e escrever (separador `;`, fim de linha CRLF, a mesma protecao contra formula da lista de notas).

use serde_json::{json, Map, Value};

use super::item::Item;
use crate::notas::campo_csv;

/// Uma linha do arquivo ja separada em celulas, com o numero da linha onde ela comeca (a primeira e' a 1).
pub(super) struct Linha {
    pub(super) numero: usize,
    pub(super) celulas: Vec<String>,
}

/// O separador: `;` se o cabecalho o tem, senao `,`.
fn separador(texto: &str) -> char {
    let cabecalho = texto.lines().next().unwrap_or_default();
    if cabecalho.contains(';') {
        ';'
    } else {
        ','
    }
}

/// Separa o texto em linhas de celulas. Celula entre aspas pode ter o separador, quebra de linha e aspas dobradas.
fn separar(texto: &str) -> Result<Vec<Linha>, String> {
    let texto = texto.strip_prefix('\u{feff}').unwrap_or(texto);
    let sep = separador(texto);
    let mut linhas = Vec::new();
    let (mut celulas, mut atual) = (Vec::new(), String::new());
    let (mut entre_aspas, mut numero, mut inicio) = (false, 1usize, 1usize);
    let mut chars = texto.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if entre_aspas && chars.peek() == Some(&'"') => {
                atual.push('"');
                chars.next();
            }
            '"' if atual.is_empty() || entre_aspas => entre_aspas = !entre_aspas,
            c if c == sep && !entre_aspas => celulas.push(std::mem::take(&mut atual)),
            '\r' if !entre_aspas => {}
            '\n' if !entre_aspas => {
                celulas.push(std::mem::take(&mut atual));
                linhas.push(Linha {
                    numero: inicio,
                    celulas: std::mem::take(&mut celulas),
                });
                numero += 1;
                inicio = numero;
            }
            c => {
                if c == '\n' {
                    numero += 1;
                }
                atual.push(c);
            }
        }
    }
    if entre_aspas {
        return Err(format!("linha {inicio}: aspas sem fechar"));
    }
    if !atual.is_empty() || !celulas.is_empty() {
        celulas.push(atual);
        linhas.push(Linha {
            numero: inicio,
            celulas,
        });
    }
    linhas.retain(|l| l.celulas.iter().any(|c| !c.trim().is_empty()));
    Ok(linhas)
}

/// A celula como o texto que a pessoa escreveu: tira o apostrofo que a exportacao poe na frente do que comeca por
/// `=`, `+`, `-` ou `@` (para a planilha nao ler como formula).
fn sem_protecao(celula: &str) -> &str {
    match celula.strip_prefix('\'') {
        Some(resto) if resto.starts_with(['=', '+', '-', '@', '\t', '\r']) => resto,
        _ => celula,
    }
}

/// Poe o texto em `raiz` no caminho `a.b` (cria os objetos do caminho).
fn poe(raiz: &mut Map<String, Value>, caminho: &str, valor: Value) {
    match caminho.split_once('.') {
        None => {
            raiz.insert(caminho.to_string(), valor);
        }
        Some((grupo, resto)) => {
            let filho = raiz
                .entry(grupo.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(m) = filho {
                poe(m, resto, valor);
            }
        }
    }
}

/// Tira de `raiz` o que esta no caminho `a.b`.
fn tira(raiz: &mut Map<String, Value>, caminho: &str) {
    match caminho.split_once('.') {
        None => {
            raiz.remove(caminho);
        }
        Some((grupo, resto)) => {
            if let Some(Value::Object(m)) = raiz.get_mut(grupo) {
                tira(m, resto);
            }
        }
    }
}

/// Passa de `de` para `para` so' o que esta nas `colunas` (celula vazia apaga); o resto de `para` fica como estava.
pub(super) fn passar_as_colunas(para: &mut Map<String, Value>, de: &Value, colunas: &[&str]) {
    for coluna in colunas {
        let achado = coluna.split('.').try_fold(de, |v, parte| v.get(parte));
        match achado {
            Some(v) => poe(para, coluna, v.clone()),
            None => tira(para, coluna),
        }
    }
}

/// As colunas do cadastro que o cabecalho da planilha tem: quem troca um cadastro por ela nao disse nada sobre as outras.
pub(super) fn colunas_da_planilha<T: Item>(texto: &str) -> Result<Vec<&'static str>, String> {
    let cabecalho = separar(texto)?
        .into_iter()
        .next()
        .ok_or("o arquivo esta vazio: falta a linha de titulos")?;
    Ok(T::COLUNAS
        .iter()
        .copied()
        .filter(|c| cabecalho.celulas.iter().any(|t| t.trim() == *c))
        .collect())
}

/// Uma linha de dados lida: o numero dela no arquivo e o JSON do cadastro, ou o motivo de nao servir.
pub(super) type LinhaLida = Result<(usize, Value), String>;

/// Le o CSV: um JSON por linha de dados, com o numero da linha do arquivo. O cabecalho tem de usar so' as colunas do
/// cadastro (sem repetir) e a chave. A linha com mais celulas que o cabecalho e' recusada por inteiro.
///
/// # Errors
///
/// O motivo do cabecalho que nao serve ou das aspas sem fechar.
pub(super) fn ler<T: Item>(texto: &str) -> Result<Vec<LinhaLida>, String> {
    let mut linhas = separar(texto)?.into_iter();
    let cabecalho = linhas
        .next()
        .ok_or("o arquivo esta vazio: falta a linha de titulos")?;
    let colunas: Vec<String> = cabecalho
        .celulas
        .iter()
        .map(|c| c.trim().to_string())
        .collect();
    let desconhecidas: Vec<&str> = colunas
        .iter()
        .map(String::as_str)
        .filter(|c| !T::COLUNAS.contains(c))
        .collect();
    if !desconhecidas.is_empty() {
        return Err(format!(
            "coluna desconhecida no cabecalho: {} (as colunas sao: {})",
            desconhecidas.join(", "),
            T::COLUNAS.join(", ")
        ));
    }
    for (i, c) in colunas.iter().enumerate() {
        if colunas[..i].contains(c) {
            return Err(format!("coluna repetida no cabecalho: {c}"));
        }
    }
    if !colunas.iter().any(|c| c == T::COLUNAS[0]) {
        return Err(format!("falta a coluna {} no cabecalho", T::COLUNAS[0]));
    }
    Ok(linhas
        .map(|l| {
            if l.celulas.len() > colunas.len() {
                return Err(format!(
                    "linha {}: tem {} celulas e o cabecalho {}",
                    l.numero,
                    l.celulas.len(),
                    colunas.len()
                ));
            }
            let mut v = Map::new();
            for (coluna, celula) in colunas.iter().zip(&l.celulas) {
                let celula = sem_protecao(celula.trim());
                if celula.is_empty() {
                    continue;
                }
                if coluna == PRECO && e_milhar(celula) {
                    return Err(format!(
                        "linha {}: coluna {coluna}: {celula} pode ser {} ou {}: escreva sem o ponto do milhar, ou com virgula",
                        l.numero,
                        celula.replace('.', ""),
                        celula.replacen('.', ",", 1)
                    ));
                }
                let valor = if T::NUMERICAS.contains(&coluna.as_str()) {
                    let n: u8 = celula.parse().map_err(|_| {
                        format!("linha {}: coluna {coluna}: informe um numero", l.numero)
                    })?;
                    json!(n)
                } else {
                    json!(celula)
                };
                poe(&mut v, coluna, valor);
            }
            Ok((l.numero, Value::Object(v)))
        })
        .collect())
}

/// A coluna do preco, que tem mais de 2 casas.
const PRECO: &str = "valor_unitario";

/// `1.500`: na planilha brasileira e' mil e quinhentos, e no programa era um e meio.
fn e_milhar(celula: &str) -> bool {
    celula.split_once('.').is_some_and(|(a, b)| {
        (1..=3).contains(&a.len())
            && !a.starts_with('0')
            && b.len() == 3
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
    })
}

/// O valor de `a.b` dentro do JSON, como texto da celula.
fn celula(v: &Value, coluna: &str) -> String {
    let mut atual = v;
    for parte in coluna.split('.') {
        match atual.get(parte) {
            Some(filho) => atual = filho,
            None => return String::new(),
        }
    }
    match atual {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        outro => outro.to_string(),
    }
}

/// Os cadastros em CSV: a linha de titulos e uma linha por cadastro, na ordem dada. Separador `;`, CRLF.
pub(super) fn escrever<T: Item>(itens: &[T]) -> Result<String, serde_json::Error> {
    let mut saida = format!("{}\r\n", T::COLUNAS.join(";"));
    for item in itens {
        let v = serde_json::to_value(item)?;
        let linha = T::COLUNAS
            .iter()
            .map(|c| {
                let texto = celula(&v, c);
                // o que saisse como `1.500` nao entraria de volta
                campo_csv(&if *c == PRECO && e_milhar(&texto) {
                    texto.replace('.', ",")
                } else {
                    texto
                })
            })
            .collect::<Vec<_>>()
            .join(";");
        saida.push_str(&linha);
        saida.push_str("\r\n");
    }
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn separa_com_ponto_e_virgula_e_com_virgula() {
        let a = separar("a;b;c\r\n1;2;3\r\n").unwrap();
        assert_eq!(a[1].celulas, ["1", "2", "3"]);
        let b = separar("a,b,c\n1,2,3").unwrap();
        assert_eq!(b[1].celulas, ["1", "2", "3"]);
    }

    #[test]
    fn bom_aspas_e_quebra_dentro_da_celula() {
        let l = separar("\u{feff}a;b\n\"x;y\";\"dois \"\"z\"\"\nlinhas\"\nfim;1\n").unwrap();
        assert_eq!(l[0].celulas, ["a", "b"]);
        assert_eq!(l[1].celulas, ["x;y", "dois \"z\"\nlinhas"]);
        assert_eq!(l[1].numero, 2);
        // a linha seguinte conta a quebra de dentro da celula
        assert_eq!(
            (l[2].numero, l[2].celulas.as_slice()),
            (4, &["fim".to_string(), "1".to_string()][..])
        );
    }

    #[test]
    fn aspas_sem_fechar_e_linha_em_branco() {
        assert!(separar("a;b\n\"x;y\n").is_err());
        assert_eq!(separar("a;b\n\n  ;  \n1;2\n").unwrap().len(), 2);
    }

    #[test]
    fn apostrofo_de_protecao_sai_so_antes_de_formula() {
        assert_eq!(sem_protecao("'=1+1"), "=1+1");
        assert_eq!(sem_protecao("'+5511"), "+5511");
        assert_eq!(sem_protecao("'normal"), "'normal");
        assert_eq!(sem_protecao("D'Avila"), "D'Avila");
    }
}
