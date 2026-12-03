// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O "Pacote do mês para o contador": os meses que o diálogo oferece, o nome do arquivo e as frases do que vai entrar.
//! Sem janela: o diálogo só desenha o que sai daqui.

use rustnf_app::notas::{modelos_em_palavras, quantas, Por, ResumoDoPacote, SelecaoDoMes};

const MESES: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

/// Quantos meses fechados o diálogo oferece em botões.
pub const MESES_OFERECIDOS: usize = 3;

/// Os `quantos` últimos meses FECHADOS (`AAAA-MM`), do mais recente para o mais antigo, contados a partir de `hoje`
/// (`AAAA-MM-DD`): o mês de hoje ainda não fechou. `hoje` que não é uma data dá lista vazia.
#[must_use]
pub fn meses_fechados(hoje: &str, quantos: usize) -> Vec<String> {
    let ano = hoje.get(0..4).and_then(|a| a.parse::<i32>().ok());
    let mes = hoje
        .get(5..7)
        .and_then(|m| m.parse::<i32>().ok())
        .filter(|m| (1..=12).contains(m));
    let (Some(ano), Some(mes)) = (ano, mes) else {
        return Vec::new();
    };
    // meses corridos desde o ano 0: a conta de "um mes antes" nao tem virada de ano para tratar
    let corrido = ano * 12 + (mes - 1);
    (1..=quantos)
        .filter_map(|i| i32::try_from(i).ok())
        .map(|i| {
            let c = corrido - i;
            format!("{:04}-{:02}", c.div_euclid(12), c.rem_euclid(12) + 1)
        })
        .collect()
}

/// O mês por extenso: `novembro de 2026`. Texto que não é `AAAA-MM` volta como veio.
#[must_use]
pub fn rotulo_do_mes(mes: &str) -> String {
    let nome = mes
        .get(5..7)
        .and_then(|m| m.parse::<usize>().ok())
        .and_then(|m| m.checked_sub(1))
        .and_then(|m| MESES.get(m));
    match (mes.get(0..4), nome) {
        (Some(ano), Some(nome)) if mes.len() == 7 => format!("{nome} de {ano}"),
        _ => mes.to_string(),
    }
}

/// O nome que o "salvar como" sugere: `notas-2026-11.zip`.
#[must_use]
pub fn nome_do_arquivo(mes: &str) -> String {
    format!("notas-{mes}.zip")
}

/// O mês que a pessoa digitou em "outro mês", como `AAAA-MM`: aceita `11/2026`, `11-2026`, `11 2026` e `2026-11`. Mês
/// fora de 1 a 12 ou ano fora de 2000 a 2099 não vale.
#[must_use]
pub fn ler_outro_mes(texto: &str) -> Option<String> {
    let partes: Vec<&str> = texto
        .split(['/', '-', ' ', '.'])
        .filter(|p| !p.is_empty())
        .collect();
    let [a, b] = partes.as_slice() else {
        return None;
    };
    let numero = |t: &str| {
        t.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| t.parse::<u32>().ok())
            .flatten()
    };
    let (mes, ano) = if a.len() == 4 {
        (numero(b)?, numero(a)?)
    } else {
        (numero(a)?, numero(b)?)
    };
    ((1..=12).contains(&mes) && (2000..=2099).contains(&ano) && [a, b].iter().any(|p| p.len() == 4))
        .then(|| format!("{ano:04}-{mes:02}"))
}

/// A frase que diz qual data vale, com inicial maiúscula e ponto: para o diálogo.
#[must_use]
pub fn frase_da_data(por: Por) -> String {
    let f = por.frase();
    let mut letras = f.chars();
    let inicial: String = letras
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    format!("{inicial}{}.", letras.as_str())
}

/// O que vai entrar no pacote, antes de gravar: uma frase por linha (quantas de cada modelo, os totais e o aviso das
/// notas que entraram pela emissão). Mês sem nota: uma frase só.
#[must_use]
pub fn linhas_da_previa(sel: &SelecaoDoMes) -> Vec<String> {
    let mes = rotulo_do_mes(&sel.mes);
    let fora = sel
        .avisos_da_selecao()
        .into_iter()
        .map(|a| a.split("\r\n").next().unwrap_or_default().to_string());
    if sel.vazia() {
        let mut linhas = vec![format!("Não há nota em {mes}: nenhum arquivo será criado.")];
        linhas.extend(fora);
        return linhas;
    }
    let mut linhas = vec![
        format!(
            "Em {mes}: {}.",
            modelos_em_palavras(sel.nfse.len(), sel.nfe.len(), sel.nfce.len())
        ),
        sel.totais().frase(),
    ];
    if sel.por_emissao > 0 {
        linhas.push(format!(
            "{} pela data de emissão, porque a competência não pôde ser lida (sem o XML na pasta de notas).",
            quantas(
                sel.por_emissao,
                "nota de serviço entrou",
                "notas de serviço entraram"
            ),
        ));
    }
    linhas.extend(fora);
    linhas
}

/// A frase do fim: o que foi gravado.
#[must_use]
pub fn frase_do_resumo(r: &ResumoDoPacote) -> String {
    let nome = r
        .caminho
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut f = format!(
        "Pacote {nome} gravado: {} ({}). {}.",
        r.frase_dos_modelos(),
        quantas(r.arquivos, "arquivo", "arquivos"),
        r.totais.frase()
    );
    if !r.sem_xml.is_empty() {
        f.push_str(&format!(
            " {} sem o XML autorizado na pasta de notas: {} na lista, sem o arquivo.",
            quantas(r.sem_xml.len(), "nota", "notas"),
            if r.sem_xml.len() == 1 {
                "consta"
            } else {
                "constam"
            }
        ));
    }
    if r.homologacao + r.homologacao_dentro > 0 || !r.nfse_canceladas_sem_evento.is_empty() {
        f.push_str(" Veja o LEIA-ME.txt dentro do pacote: o que ficou fora e por quê.");
    }
    f
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn os_tres_ultimos_meses_fechados_de_hoje() {
        assert_eq!(
            meses_fechados("2026-12-02", 3),
            ["2026-11", "2026-10", "2026-09"]
        );
        // a virada de ano
        assert_eq!(
            meses_fechados("2027-01-15", 3),
            ["2026-12", "2026-11", "2026-10"]
        );
        assert_eq!(
            meses_fechados("2027-02-01", 3),
            ["2027-01", "2026-12", "2026-11"]
        );
        assert!(meses_fechados("sem data", 3).is_empty());
        assert!(meses_fechados("2026-13-01", 3).is_empty());
    }

    #[test]
    fn mes_por_extenso_e_nome_do_arquivo() {
        assert_eq!(rotulo_do_mes("2026-11"), "novembro de 2026");
        assert_eq!(rotulo_do_mes("2026-03"), "março de 2026");
        assert_eq!(rotulo_do_mes("lixo"), "lixo");
        assert_eq!(nome_do_arquivo("2026-11"), "notas-2026-11.zip");
    }

    #[test]
    fn outro_mes_aceita_as_formas_que_a_pessoa_digita() {
        for bom in [
            "11/2026",
            "11-2026",
            "11 2026",
            "2026-11",
            "2026/11",
            " 11/2026 ",
        ] {
            assert_eq!(ler_outro_mes(bom).as_deref(), Some("2026-11"), "{bom:?}");
        }
        assert_eq!(ler_outro_mes("1/2026").as_deref(), Some("2026-01"));
        for ruim in [
            "",
            "13/2026",
            "00/2026",
            "11/26",
            "11",
            "11/2026/1",
            "ab/2026",
            "11/1999",
            "2026-1-1",
        ] {
            assert_eq!(ler_outro_mes(ruim), None, "{ruim:?}");
        }
    }

    #[test]
    fn a_frase_da_data_comeca_em_maiuscula() {
        assert_eq!(
            frase_da_data(Por::Competencia),
            "Notas de serviço pela competência; NF-e e NFC-e pela data de emissão."
        );
    }
}
