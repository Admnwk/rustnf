// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os anexos da LC 214 pelo NCM (`reforma::anexos`): o item que cita o NCM, as excecoes escritas no item, o Anexo XIV
//! revogado fora, e as classificacoes do anexo pela tabela oficial de `cClassTrib`.

use rustnf::reforma::anexos::{self, anexo, classificacoes_do_anexo, itens_do_ncm, sugestoes};

fn itens(ncm: &str) -> Vec<(String, String)> {
    itens_do_ncm(ncm)
        .into_iter()
        .map(|i| (i.anexo.clone(), i.item.clone()))
        .collect()
}

fn par(a: &str, i: &str) -> (String, String) {
    (a.to_string(), i.to_string())
}

#[test]
fn os_anexos_que_citam_ncm_sem_o_xiv_revogado() {
    let romanos: Vec<&str> = anexos::anexos().iter().map(|a| a.romano.as_str()).collect();
    assert_eq!(
        romanos,
        ["I", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XV"]
    );
    assert!(anexo("XIV").is_none(), "revogado pela LC 227/2026");
    let i = anexo("I").unwrap();
    assert_eq!(i.numero, 1);
    assert!(i
        .titulo
        .starts_with("PRODUTOS DESTINADOS À ALIMENTAÇÃO HUMANA"));
    assert_eq!(anexo("XV").unwrap().numero, 15);
    // todo item tem codigo, e todo codigo e' de digitos
    assert!(anexos::itens().iter().all(|i| !i.ncm.is_empty()
        && i.ncm
            .iter()
            .chain(&i.exceto)
            .all(|c| (2..=8).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_digit()))));
}

#[test]
fn o_item_pelo_ncm_com_as_excecoes_do_texto() {
    // cafe torrado: Anexo I, item 8 ("Cafe da posicao 09.01 e da subposicao 2101.1")
    assert_eq!(itens("0901.21.00"), [par("I", "8")]);
    assert_eq!(itens("09012100"), [par("I", "8")]);
    let cafe = itens_do_ncm("09012100")[0];
    assert!(
        cafe.texto.starts_with("Café da posição 09.01"),
        "{}",
        cafe.texto
    );
    // leite: Anexo I, item 2, com a condicao no texto
    let leite = itens_do_ncm("04011010");
    assert_eq!(leite.len(), 1);
    assert!(leite[0].texto.contains("em conformidade com os requisitos"));
    // aves (0207) entram pelo item 19, mas o foie gras (0207.43) e' excecao escrita no item
    assert_eq!(itens("02071100"), [par("I", "19")]);
    assert!(itens("02074300").is_empty());
    // peixe: salmonideos fora pela excecao do item 20 (0302.1)
    assert!(itens("03021100").is_empty());
    assert_eq!(itens("03024100"), [par("I", "20")]);
    // capitulos: o tomate esta no XV (aliquota zero), no VII (capitulos 7 e 8, "ressalvados os do Anexo XV", que o
    // texto diz) e no IX (sementes, capitulo 7)
    assert_eq!(
        itens("07020000"),
        [par("VII", "14"), par("IX", "10"), par("XV", "2")]
    );
    // coluna de NCM e subitem
    assert_eq!(itens("87131000"), [par("XIII", "2.1")]);
    assert_eq!(itens("30069110"), [par("IV", "53")]);
    // seringas: so' o item 59 ("Seringas, mesmo com agulhas"); no item 68, "excluidas seringas e agulhas, das posicoes
    // 9018.31 e 9018.32" e' excecao, nao inclusao
    assert_eq!(itens("90183111"), [par("IV", "59")]);
    assert_eq!(
        itens("90183999"),
        [par("IV", "64"), par("IV", "68"), par("IV", "102")]
    );
    // o que a lei nao cita, e o que nao e' NCM de 8 digitos
    assert!(itens("22030000").is_empty());
    assert!(itens("0901").is_empty());
    assert!(itens("0901-21-00").is_empty());
    assert!(itens("").is_empty());
}

#[test]
fn as_classificacoes_do_anexo_pela_tabela_oficial() {
    let codigos = |n: u8, doc: &str| -> Vec<String> {
        classificacoes_do_anexo(n, doc, Some("2026-12-20"))
            .into_iter()
            .map(|c| c.codigo.clone())
            .collect()
    };
    assert_eq!(codigos(1, "nfe"), ["200003"]);
    assert_eq!(codigos(4, "nfe"), ["200005", "200030"]);
    assert_eq!(codigos(15, "nfe"), ["200014"]);
    // so' as do documento: o Anexo XI de servicos (200044) nao e' da NF-e
    assert_eq!(codigos(11, "nfe"), ["200043"]);
    assert!(codigos(11, "nfse").contains(&"200044".to_string()));
    // antes da tabela valer, nada
    assert!(classificacoes_do_anexo(1, "nfe", Some("2025-01-01")).is_empty());

    let s = sugestoes("0901.21.00", "nfe", Some("2026-12-20"));
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].anexo.romano, "I");
    assert_eq!(s[0].item.item, "8");
    assert_eq!(
        s[0].classificacoes
            .iter()
            .map(|c| c.codigo.as_str())
            .collect::<Vec<_>>(),
        ["200003"]
    );
    assert!(sugestoes("22030000", "nfe", Some("2026-12-20")).is_empty());
}
