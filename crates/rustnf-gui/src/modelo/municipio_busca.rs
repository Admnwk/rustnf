// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca do municipio pelo nome, para quem nao sabe o codigo IBGE.

use rustnf::danfse::municipio::{nome_proprio, procurar};

use super::busca_codigo::{OpcaoBusca, ResultadoBusca};

/// Quantas opcoes a lista mostra.
const LIMITE: usize = 30;

/// A dica do rodape quando nada casa.
pub const DICA_NADA_MUNICIPIO: &str =
    "Confira a escrita ou escreva só uma parte do nome, com a UF (\"joao da barra rj\").";

/// Busca na tabela embutida pelo nome (com a UF, se quiser: `uberaba mg`) ou pelo inicio do codigo.
#[must_use]
pub fn buscar_municipio(termo: &str) -> ResultadoBusca {
    if termo.trim().is_empty() {
        return ResultadoBusca::default();
    }
    let mut achados = procurar(termo, usize::MAX);
    let total = achados.len();
    achados.truncate(LIMITE);
    ResultadoBusca {
        opcoes: achados
            .into_iter()
            .map(|m| OpcaoBusca {
                codigo: m.ibge.to_string(),
                formatado: format!("{} - {}", nome_proprio(m.nome), m.uf),
                descricao: format!("Código IBGE {}", m.ibge),
            })
            .collect(),
        total,
        buscou: true,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_pelo_nome_com_a_uf_e_diz_quantos_sobraram() {
        let r = buscar_municipio("uberaba mg");
        assert_eq!((r.total, r.opcoes[0].codigo.as_str()), (1, "3170107"));
        assert_eq!(r.opcoes[0].formatado, "Uberaba - MG");
        let r = buscar_municipio("santa");
        assert!(r.total > r.opcoes.len() && r.opcoes.len() == LIMITE);
        assert_eq!(buscar_municipio("  "), ResultadoBusca::default());
        assert_eq!(buscar_municipio("zzzzz").total, 0);
    }
}
