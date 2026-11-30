// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Da referencia (o que se escreveu no pedido) ao cadastro. A regra de ouro: o programa NUNCA adivinha. Cada passo
//! so' vale se achar UM cadastro; achando mais de um, a referencia e' recusada com a lista de candidatos.

use super::item::Item;
use super::texto::{alfanumerico, chave_normal};
use crate::erro::Erro;

/// Quantas letras ou digitos a referencia precisa ter para valer como parte do nome (o apelido e o documento exatos valem
/// com qualquer tamanho).
const MINIMO_PARA_NOME: usize = 3;

/// O cadastro que a `referencia` aponta, tentando, nesta ordem: o apelido (ou codigo) exato, sem diferenca de
/// maiusculas e de acentos; o documento (so' digitos, nos cadastros que tem); o nome (ou a descricao) que contem o
/// texto. O primeiro passo que acha ALGUM decide: um achado e' usado, mais de um e' recusado (nunca se escolhe).
///
/// # Errors
///
/// [`Erro::NaoEncontrada`] se nada casa; [`Erro::Entrada`] se a referencia e' vazia ou se mais de um cadastro casa (a
/// mensagem lista os candidatos e pede o apelido).
pub fn resolver_em<'a, T: Item>(itens: &'a [T], referencia: &str) -> Result<&'a T, Erro> {
    let ref_normal = chave_normal(referencia);
    if ref_normal.is_empty() {
        return Err(Erro::Entrada(format!(
            "{}: informe o {}, o documento ou parte do nome",
            T::ROTULO,
            T::ROTULO_DA_CHAVE
        )));
    }
    let passos: [Vec<&T>; 3] = [
        itens
            .iter()
            .filter(|i| chave_normal(i.chave()) == ref_normal)
            .collect(),
        {
            let doc = alfanumerico(referencia);
            itens
                .iter()
                .filter(|i| !doc.is_empty() && i.documento() == Some(doc.as_str()))
                .collect()
        },
        // o nome so' vale com texto que nao se confunde com meia palavra: "a" casaria com quase todo nome
        if alfanumerico(&ref_normal).len() < MINIMO_PARA_NOME {
            Vec::new()
        } else {
            itens
                .iter()
                .filter(|i| chave_normal(i.nome()).contains(&ref_normal))
                .collect()
        },
    ];
    for achados in passos {
        match achados.as_slice() {
            [] => {}
            [um] => return Ok(um),
            varios => return Err(ambigua::<T>(referencia, varios)),
        }
    }
    let curta = if alfanumerico(&ref_normal).len() < MINIMO_PARA_NOME {
        format!(
            "; informe o {} exato, o documento ou ao menos {MINIMO_PARA_NOME} letras do nome",
            T::ROTULO_DA_CHAVE
        )
    } else {
        String::new()
    };
    Err(Erro::NaoEncontrada(format!(
        "{} '{}' nao cadastrado: confira a lista de {}s ou cadastre-o antes de pedir a nota{curta}",
        T::ROTULO,
        referencia.trim(),
        T::ROTULO
    )))
}

fn ambigua<T: Item>(referencia: &str, candidatos: &[&T]) -> Erro {
    let lista: Vec<String> = candidatos.iter().map(|c| c.descricao_curta()).collect();
    Erro::Entrada(format!(
        "{} '{}' casa com {} cadastros: {}; escolha um e informe o {} exato",
        T::ROTULO,
        referencia.trim(),
        candidatos.len(),
        lista.join("; "),
        T::ROTULO_DA_CHAVE
    ))
}

#[cfg(test)]
mod testes {
    use super::super::{Cliente, Servico};
    use super::*;

    fn cliente(apelido: &str, documento: &str, nome: &str) -> Cliente {
        let mut c = Cliente {
            apelido: apelido.into(),
            documento: documento.into(),
            nome: nome.into(),
            ..Cliente::default()
        };
        c.normalizar().unwrap();
        c
    }

    fn base() -> Vec<Cliente> {
        vec![
            cliente("padaria", "11222333000181", "Padaria Pao Quente LTDA"),
            cliente("Pao-Centro", "52998224725", "Pao Centro"),
            cliente("Mercado Sao Joao", "12345678909", "Mercado SAO JOAO ME"),
        ]
    }

    #[test]
    fn apelido_exato_sem_caixa_e_sem_acento() {
        let b = base();
        assert_eq!(resolver_em(&b, "PADARIA").unwrap().apelido, "padaria");
        assert_eq!(
            resolver_em(&b, " mercado são joão ").unwrap().apelido,
            "Mercado Sao Joao"
        );
    }

    #[test]
    fn por_documento_com_ou_sem_mascara() {
        let b = base();
        assert_eq!(
            resolver_em(&b, "529.982.247-25").unwrap().apelido,
            "Pao-Centro"
        );
        assert_eq!(
            resolver_em(&b, "11222333000181").unwrap().apelido,
            "padaria"
        );
    }

    #[test]
    fn por_nome_unico() {
        let b = base();
        assert_eq!(resolver_em(&b, "quente").unwrap().apelido, "padaria");
        assert_eq!(
            resolver_em(&b, "sao joao me").unwrap().apelido,
            "Mercado Sao Joao"
        );
    }

    #[test]
    fn nome_ambiguo_lista_os_candidatos_com_documento_mascarado_e_nao_escolhe() {
        let b = base();
        // "pao" esta no nome de dois clientes
        let e = resolver_em(&b, "pao").unwrap_err();
        let Erro::Entrada(m) = &e else {
            panic!("{e:?}")
        };
        assert!(m.contains("casa com 2 cadastros"), "{m}");
        assert!(
            m.contains("padaria (Padaria Pao Quente LTDA, 11.***.***/****-81)"),
            "{m}"
        );
        assert!(m.contains("Pao-Centro (Pao Centro, 529.***.***-25)"), "{m}");
        assert!(m.contains("apelido exato"), "{m}");
        // o documento inteiro nunca aparece na mensagem
        assert!(
            !m.contains("52998224725") && !m.contains("11222333000181"),
            "{m}"
        );
    }

    #[test]
    fn o_apelido_exato_vence_o_nome_que_o_contem() {
        // "Pao-Centro" e' apelido exato mesmo que "pao" esteja em varios nomes
        let b = base();
        assert_eq!(resolver_em(&b, "pao-centro").unwrap().apelido, "Pao-Centro");
    }

    #[test]
    fn documento_repetido_em_dois_apelidos_e_ambiguo() {
        let mut b = base();
        b.push(cliente(
            "padaria-filial",
            "11222333000181",
            "Padaria Filial",
        ));
        let e = resolver_em(&b, "11.222.333/0001-81").unwrap_err();
        assert!(matches!(&e, Erro::Entrada(m) if m.contains("casa com 2 cadastros")));
    }

    #[test]
    fn inexistente_e_referencia_vazia() {
        let b = base();
        let e = resolver_em(&b, "ninguem").unwrap_err();
        assert!(matches!(&e, Erro::NaoEncontrada(m) if m.contains("'ninguem' nao cadastrado")));
        assert!(matches!(resolver_em(&b, "  "), Err(Erro::Entrada(_))));
        assert!(matches!(
            resolver_em::<Cliente>(&[], "x"),
            Err(Erro::NaoEncontrada(_))
        ));
    }

    #[test]
    fn servico_por_codigo_e_por_descricao() {
        let mut a = Servico {
            codigo: "consulta".into(),
            descricao: "Consulta de rotina".into(),
            ctribnac: "040101".into(),
            ..Servico::default()
        };
        a.normalizar().unwrap();
        let mut b = Servico {
            codigo: "retorno".into(),
            descricao: "Consulta de retorno".into(),
            ctribnac: "040101".into(),
            ..Servico::default()
        };
        b.normalizar().unwrap();
        let v = vec![a, b];
        assert_eq!(resolver_em(&v, "Consulta").unwrap().codigo, "consulta");
        assert_eq!(resolver_em(&v, "de retorno").unwrap().codigo, "retorno");
        assert!(matches!(resolver_em(&v, "de rotina"), Ok(s) if s.codigo == "consulta"));
        // "consulta de" esta nas duas descricoes
        assert!(matches!(
            resolver_em(&v, "consulta de"),
            Err(Erro::Entrada(_))
        ));
    }

    #[test]
    fn referencia_curta_nao_casa_por_nome_nem_com_um_cadastro_so() {
        let um = vec![cliente(
            "padaria",
            "11222333000181",
            "Padaria Pao Quente LTDA",
        )];
        for curta in ["a", "pa", " P ", "--"] {
            let e = resolver_em(&um, curta).unwrap_err();
            assert!(
                matches!(&e, Erro::NaoEncontrada(m) if m.contains("informe o apelido exato, o documento ou ao menos 3 letras do nome")),
                "{curta}: {e:?}"
            );
        }
        assert_eq!(resolver_em(&um, "pad").unwrap().apelido, "padaria");
        assert_eq!(resolver_em(&um, "Pão").unwrap().apelido, "padaria");
        // o apelido exato de 1 ou 2 letras continua valendo (passo 1)
        let curtos = vec![
            cliente("x", "52998224725", "Xavier Silva"),
            cliente("jo", "12345678909", "Joana"),
        ];
        assert_eq!(resolver_em(&curtos, "X").unwrap().apelido, "x");
        assert_eq!(resolver_em(&curtos, "JO").unwrap().apelido, "jo");
        assert!(resolver_em(&curtos, "j").is_err());
        // e o documento tambem
        assert_eq!(resolver_em(&curtos, "529.982.247-25").unwrap().apelido, "x");
    }
}
