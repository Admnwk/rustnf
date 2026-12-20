// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O resultado das buscas de codigo da janela (NCM em `ncm_busca`, classificacao do IBS/CBS em `class_trib_busca`):
//! a lista que o dialogo "Buscar ..." mostra e a frase embaixo dela. O programa nunca escolhe: a pessoa clica numa.

/// Uma opcao da lista de resultados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcaoBusca {
    /// O codigo como vai para o campo (so' digitos).
    pub codigo: String,
    /// O que a linha mostra em destaque (o codigo formatado, com o nome quando cabe).
    pub formatado: String,
    /// O texto embaixo, que explica o codigo.
    pub descricao: String,
}

/// O que a busca achou.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultadoBusca {
    /// As opcoes mostradas, em ordem de codigo.
    pub opcoes: Vec<OpcaoBusca>,
    /// Quantas casaram ao todo (pode passar do que a lista mostra).
    pub total: usize,
    /// A pessoa escreveu algo (para dizer "nada encontrado" so' depois de buscar).
    pub buscou: bool,
}

impl ResultadoBusca {
    /// A frase embaixo da lista: nada achado (com a `dica` de outra palavra), ou a lista cortada.
    #[must_use]
    pub fn rodape(&self, dica: &str) -> Option<String> {
        if !self.buscou {
            return None;
        }
        if self.total == 0 {
            return Some(format!("Nada encontrado. {dica}"));
        }
        (self.total > self.opcoes.len()).then(|| {
            format!(
                "Mostrando {} de {}: escreva mais palavras para estreitar.",
                self.opcoes.len(),
                self.total
            )
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn com(n: usize, total: usize) -> ResultadoBusca {
        ResultadoBusca {
            opcoes: (0..n)
                .map(|i| OpcaoBusca {
                    codigo: i.to_string(),
                    formatado: i.to_string(),
                    descricao: String::new(),
                })
                .collect(),
            total,
            buscou: true,
        }
    }

    #[test]
    fn o_rodape_conforme_o_que_achou() {
        assert_eq!(ResultadoBusca::default().rodape("x"), None);
        assert_eq!(
            com(0, 0).rodape("Tente outra.").as_deref(),
            Some("Nada encontrado. Tente outra.")
        );
        assert_eq!(com(3, 3).rodape("x"), None);
        assert_eq!(
            com(3, 4).rodape("x").as_deref(),
            Some("Mostrando 3 de 4: escreva mais palavras para estreitar.")
        );
    }
}
