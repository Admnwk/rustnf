// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use chrono::NaiveDate;
use rustnf::nfe::montagem::{Mudanca, Recusa};
use rustnf::nfe::orientacao::Passo;
use rustnf::nfe::vigencias::{self, Ambiente};

use super::{avisos_da_previsao, rotulo_do_campo, sem_comando, GuiaSefaz};

#[test]
fn rejeicao_com_orientacao_propria_diz_o_que_fazer_e_onde() {
    let g = GuiaSefaz::de("778", "Rejeicao: Informado NCM inexistente [nItem:3]").unwrap();
    assert_eq!(g.passo, Passo::Corrigir);
    assert!(g.corrige());
    assert_eq!(g.onde, "produto 3, NCM do produto");
    assert!(g.o_que_houve.contains("NCM"), "{g:?}");
    assert!(g.o_que_fazer.contains("Corrija o NCM"), "{g:?}");
    assert!(!g.regra.is_empty());
}

#[test]
fn o_comando_da_linha_de_comando_nao_aparece_na_janela() {
    let g = GuiaSefaz::de("204", "Rejeicao: Duplicidade de NF-e").unwrap();
    assert_eq!(g.passo, Passo::Consultar);
    assert!(!g.corrige());
    assert!(!g.o_que_fazer.contains("no rustnf"), "{g:?}");
    assert!(g.o_que_fazer.ends_with("devolver."), "{g:?}");
    assert!(g.onde.is_empty());
}

#[test]
fn denegacao_do_emitente_aponta_a_inscricao_da_empresa() {
    let g = GuiaSefaz::de("301", "Uso Denegado: Irregularidade fiscal do emitente").unwrap();
    assert_eq!(g.passo, Passo::Encerrado);
    assert!(g.o_que_fazer.contains("Regularize"), "{g:?}");
}

#[test]
fn sem_orientacao_propria_so_o_produto_quando_o_motivo_aponta() {
    assert_eq!(
        GuiaSefaz::de("208", "Rejeicao: CNPJ do destinatario invalido"),
        None
    );
    let g = GuiaSefaz::de("208", "Rejeicao: CNPJ do destinatario invalido [nItem: 2]").unwrap();
    assert_eq!(g.onde, "produto 2");
    assert!(g.o_que_houve.is_empty() && g.o_que_fazer.is_empty() && g.regra.is_empty());
    assert!(g.corrige());
}

#[test]
fn campo_sem_produto_e_campo_desconhecido() {
    let g = GuiaSefaz::de(
        "703",
        "Rejeicao: Data-Hora de Emissao posterior ao horario de recebimento",
    )
    .unwrap();
    assert_eq!(g.onde, "data e hora de emissão");
    assert_eq!(
        rotulo_do_campo("CSC"),
        "código de segurança (CSC), nas Configurações da NFC-e"
    );
    assert_eq!(rotulo_do_campo("xPed"), "xPed");
}

#[test]
fn tira_o_comando_no_meio_e_no_fim() {
    assert_eq!(
        sem_comando("Transmita de novo (no rustnf: pendentes --retomar)."),
        "Transmita de novo."
    );
    assert_eq!(
        sem_comando("Confira (no rustnf: a ou b) antes."),
        "Confira antes."
    );
    assert_eq!(sem_comando("(no rustnf: x) resto"), "resto");
    assert_eq!(sem_comando("Nada a tirar."), "Nada a tirar.");
}

fn dia(a: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(a, m, d).unwrap()
}

fn mudanca(ambiente: Ambiente, novas: Vec<Recusa>, resolvidas: Vec<Recusa>) -> Mudanca {
    let v = vigencias::listar()[0];
    Mudanca {
        dia: dia(2026, 12, 14),
        ambiente,
        regras: vec![v, v],
        virada_do_ano: false,
        inicio_da_cobranca: false,
        novas,
        resolvidas,
        parcial: false,
    }
}

fn recusa(cstat: &str, texto: &str) -> Recusa {
    Recusa {
        cstat: cstat.into(),
        texto: texto.into(),
    }
}

#[test]
fn previsao_so_as_datas_que_recusam_com_data_ambiente_codigo_e_origem() {
    let nt = vigencias::listar()[0].nt;
    let m = vec![
        mudanca(Ambiente::Producao, vec![], vec![]),
        mudanca(Ambiente::Producao, vec![], vec![recusa("1", "resolvida")]),
        mudanca(
            Ambiente::Producao,
            vec![recusa("1289", "Total da NF difere")],
            vec![],
        ),
    ];
    let v = avisos_da_previsao(&m);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(
        v[0],
        format!(
            "A partir de 14/12/2026, em produção, esta nota passa a ser recusada: Total da NF difere (código 1289). Emita antes dessa data ou ajuste a nota. Origem: {nt}."
        )
    );
}

#[test]
fn previsao_parcial_sem_mudanca_e_dita_uma_vez_por_ambiente() {
    let parcial = |ambiente| Mudanca {
        parcial: true,
        ..mudanca(ambiente, vec![], vec![])
    };
    let v = avisos_da_previsao(&[
        parcial(Ambiente::Producao),
        parcial(Ambiente::Producao),
        mudanca(Ambiente::Homologacao, vec![], vec![]),
    ]);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        v[0].contains("em produção") && v[0].contains("parou antes do fim"),
        "{v:?}"
    );
    // a data que afeta a nota ja' diz a recusa que parou a conferencia
    let nova = Mudanca {
        parcial: true,
        ..mudanca(Ambiente::Producao, vec![recusa("1289", "x")], vec![])
    };
    assert_eq!(avisos_da_previsao(&[nova]).len(), 1);
}

#[test]
fn previsao_em_homologacao_na_virada_do_ano_e_recusa_sem_codigo() {
    let mut m = mudanca(
        Ambiente::Homologacao,
        vec![recusa("", "sem codigo"), recusa("865", "pagamento")],
        vec![],
    );
    m.dia = dia(2027, 1, 1);
    m.regras.clear();
    m.virada_do_ano = true;
    let v = avisos_da_previsao(&[m]);
    assert_eq!(v.len(), 2);
    assert!(
        v[0].starts_with("A partir de 01/01/2027, em homologação,"),
        "{v:?}"
    );
    assert!(v[0].contains("recusada: sem codigo. Emita"), "{v:?}");
    assert!(v[0].ends_with("Origem: virada do ano."), "{v:?}");
    assert!(v[1].contains("pagamento (código 865)"), "{v:?}");
}
