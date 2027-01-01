// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a tela preencheu sozinha para um CPF/CNPJ (da nota anterior, do cadastro, do rascunho ou do modelo). Trocado o
//! documento por outro, isso sai junto: o nome e o endereco de um cliente nao podem ir na nota de outro.

/// Os campos preenchidos e o documento a que pertencem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preenchido<C> {
    titular: String,
    campos: Vec<(C, String)>,
}

impl<C: Copy> Preenchido<C> {
    /// Anota os `campos` (com o texto que ficou neles) como do documento `titular`. `None` = nada a anotar.
    #[must_use]
    pub fn novo(titular: Option<String>, campos: Vec<(C, String)>) -> Option<Self> {
        let campos: Vec<_> = campos
            .into_iter()
            .filter(|(_, t)| !t.trim().is_empty())
            .collect();
        titular
            .filter(|_| !campos.is_empty())
            .map(|titular| Self { titular, campos })
    }

    /// Junta aos de `antes`, se eram do mesmo documento, os `campos` que a tela acabou de preencher.
    #[must_use]
    pub fn com_mais(
        antes: Option<Self>,
        titular: String,
        campos: Vec<(C, String)>,
    ) -> Option<Self> {
        let mut todos = match antes {
            Some(a) if a.titular == titular => a.campos,
            _ => Vec::new(),
        };
        todos.extend(campos);
        Self::novo(Some(titular), todos)
    }

    /// Os campos a esvaziar porque o documento passou a ser `documento`: os que ainda estao como a tela os deixou. O que a
    /// pessoa escreveu por cima fica.
    #[must_use]
    pub fn a_largar(&self, documento: &str, texto: impl Fn(C) -> String) -> Vec<C> {
        if documento == self.titular {
            return Vec::new();
        }
        self.campos
            .iter()
            .filter(|(c, t)| texto(*c) == *t)
            .map(|(c, _)| *c)
            .collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_sai_o_que_a_tela_pos_e_so_com_outro_documento() {
        let p = Preenchido::novo(
            Some("1".into()),
            vec![
                ('n', "Ana".into()),
                ('r', "Rua A".into()),
                ('v', " ".into()),
            ],
        )
        .unwrap();
        let agora = |c: char| match c {
            'n' => "Ana".to_string(),
            _ => "Rua que digitei".to_string(),
        };
        assert!(p.a_largar("1", agora).is_empty());
        assert_eq!(p.a_largar("2", agora), ['n']);
        let mais = |titular: &str| {
            Preenchido::com_mais(Some(p.clone()), titular.into(), vec![('e', "e@x".into())])
        };
        let tudo = |c: char| {
            if c == 'e' {
                "e@x".to_string()
            } else {
                agora(c)
            }
        };
        assert_eq!(mais("1").unwrap().a_largar("2", tudo), ['n', 'e']);
        assert_eq!(mais("3").unwrap().a_largar("2", tudo), ['e']);
        assert!(Preenchido::<char>::novo(None, vec![('n', "Ana".into())]).is_none());
        assert!(Preenchido::<char>::novo(Some("1".into()), Vec::new()).is_none());
    }
}
