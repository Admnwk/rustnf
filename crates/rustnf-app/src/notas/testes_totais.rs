// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os totais das listas de notas: a soma em decimal exato, a cancelada separada e a frase.

use rustnf::nfe::Decimal;

use super::nfe::{Registro as RegistroNfe, Situacao as SituacaoNfe};
use super::testes::registro;
use super::*;

fn nfse(n: u64, valor: &str, situacao: Situacao) -> Registro {
    Registro {
        valor_servico: valor.into(),
        situacao,
        ..registro(n)
    }
}

fn nfe(valor: &str, situacao: SituacaoNfe) -> RegistroNfe {
    RegistroNfe {
        valor: valor.into(),
        situacao,
        ..RegistroNfe::default()
    }
}

fn d(texto: &str) -> Decimal {
    Decimal::ler(texto).unwrap()
}

#[test]
fn lista_vazia_tem_tudo_zerado() {
    let t = Totais::da_nfse(&[]);
    assert_eq!(t, Totais::default());
    assert_eq!(t.frase(), "0 notas");
    assert_eq!(Totais::da_nfe(&[]).frase(), "0 notas");
}

#[test]
fn a_cancelada_nunca_entra_na_soma_da_autorizada() {
    let t = Totais::da_nfse(&[
        nfse(1, "100.00", Situacao::Autorizada),
        nfse(2, "120.00", Situacao::Cancelada),
        nfse(3, "50.40", Situacao::Autorizada),
    ]);
    assert_eq!(t.notas, 3);
    assert_eq!((t.autorizadas, t.valor_autorizado), (2, d("150.40")));
    assert_eq!((t.canceladas, t.valor_cancelado), (1, d("120.00")));
    assert_eq!(
        t.frase(),
        "3 notas · R$ 150,40 autorizadas · 1 cancelada (R$ 120,00)"
    );
}

#[test]
fn so_canceladas_nao_falam_de_valor_autorizado() {
    let t = Totais::da_nfse(&[
        nfse(1, "10.00", Situacao::Cancelada),
        nfse(2, "20.00", Situacao::Cancelada),
    ]);
    assert_eq!(t.autorizadas, 0);
    assert_eq!(t.valor_autorizado, Decimal::ZERO);
    assert_eq!(t.frase(), "2 notas · 2 canceladas (R$ 30,00)");
}

#[test]
fn centavos_que_nao_fecham_em_ponto_flutuante_fecham_aqui() {
    // 0,1 + 0,2 em f64 da 0,30000000000000004
    let t = Totais::da_nfse(&[
        nfse(1, "0.10", Situacao::Autorizada),
        nfse(2, "0.20", Situacao::Autorizada),
    ]);
    assert_eq!(t.valor_autorizado.to_string(), "0.30");
    assert_eq!(t.frase(), "2 notas · R$ 0,30 autorizadas");
    let t = Totais::da_nfse(&[
        nfse(1, "0.1", Situacao::Autorizada),
        nfse(2, "0.20", Situacao::Autorizada),
        nfse(3, "1234567.89", Situacao::Autorizada),
    ]);
    assert_eq!(dinheiro(t.valor_autorizado), "1.234.568,19");
}

#[test]
fn valor_ilegivel_e_contado_e_fica_fora_da_soma() {
    let t = Totais::da_nfse(&[
        nfse(1, "100.00", Situacao::Autorizada),
        nfse(2, "", Situacao::Autorizada),
        nfse(3, "abc", Situacao::Cancelada),
        nfse(4, "1,50", Situacao::Autorizada),
    ]);
    assert_eq!(t.ilegiveis, 3);
    assert_eq!(t.autorizadas, 3, "a nota conta, so' o valor fica de fora");
    assert_eq!(t.valor_autorizado, d("100.00"));
    assert_eq!((t.canceladas, t.valor_cancelado), (1, Decimal::ZERO));
    assert!(
        t.frase().ends_with("3 com valor ilegível, fora das somas"),
        "{}",
        t.frase()
    );
}

#[test]
fn analise_fiscal_vale_e_substituida_fica_fora() {
    let t = Totais::da_nfse(&[
        nfse(1, "10.00", Situacao::AnaliseFiscal),
        nfse(2, "20.00", Situacao::Substituida),
        nfse(3, "30.00", Situacao::Autorizada),
    ]);
    assert_eq!((t.autorizadas, t.valor_autorizado), (2, d("40.00")));
    assert_eq!(t.fora_da_soma, 1);
    assert!(
        t.frase().ends_with(" · 1 substituída fora da soma"),
        "{}",
        t.frase()
    );
}

#[test]
fn nfe_so_autorizada_e_cancelada_somam() {
    let t = Totais::da_nfe(&[
        nfe("100.10", SituacaoNfe::Autorizada),
        nfe("5.00", SituacaoNfe::Cancelada),
        nfe("7.00", SituacaoNfe::Denegada),
        nfe("9.00", SituacaoNfe::Pendente),
        nfe("11.00", SituacaoNfe::Epec),
    ]);
    assert_eq!(t.notas, 5);
    assert_eq!((t.autorizadas, t.valor_autorizado), (1, d("100.10")));
    assert_eq!((t.canceladas, t.valor_cancelado), (1, d("5.00")));
    assert_eq!(t.fora_da_soma, 3);
    assert!(
        t.frase()
            .ends_with(" · 1 denegada e 2 sem resposta fora da soma"),
        "{}",
        t.frase()
    );
}

#[test]
fn a_soma_de_dois_totais_soma_cada_campo() {
    let a = Totais::da_nfse(&[nfse(1, "10.05", Situacao::Autorizada)]);
    let b = Totais::da_nfe(&[
        nfe("20.10", SituacaoNfe::Autorizada),
        nfe("3.00", SituacaoNfe::Cancelada),
    ]);
    let t = a.mais(b);
    assert_eq!(t.notas, 3);
    assert_eq!(t.valor_autorizado, d("30.15"));
    assert_eq!(t.valor_cancelado, d("3.00"));
}

#[test]
fn plural_e_dinheiro() {
    assert_eq!(quantas(1, "nota", "notas"), "1 nota");
    assert_eq!(quantas(0, "nota", "notas"), "0 notas");
    assert_eq!(quantas(2, "nota", "notas"), "2 notas");
    assert_eq!(dinheiro(d("0")), "0,00");
    assert_eq!(dinheiro(d("5")), "5,00");
    assert_eq!(dinheiro(d("999.9")), "999,90");
    assert_eq!(dinheiro(d("1000")), "1.000,00");
    assert_eq!(dinheiro(d("1234567.5")), "1.234.567,50");
    assert_eq!(
        Totais::da_nfse(&[nfse(1, "1.00", Situacao::Autorizada)]).frase(),
        "1 nota · R$ 1,00 autorizada"
    );
}

/// A nota de teste nunca entra na soma das que valem.
#[test]
fn a_frase_poe_as_de_teste_a_parte() {
    let (vazio, uma) = (
        Totais::default(),
        Totais {
            notas: 1,
            canceladas: 1,
            ..Totais::default()
        },
    );
    assert_eq!(uma.frase_com_teste(&vazio), uma.frase());
    assert_eq!(
        uma.frase_com_teste(&uma),
        format!("{} · 1 de teste fora da soma", uma.frase())
    );
    assert_eq!(
        vazio.frase_com_teste(&uma),
        format!("De teste, sem valor fiscal: {}", uma.frase())
    );
}
