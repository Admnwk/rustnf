// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NT 2026.011 v1.00, 2o lote (homologacao 08/03/2027, producao 05/04/2027): os 10 eventos novos, o leiaute novo do
//! 112130, 211124 e 211110, o 112110 do destinatario, a janela do 112150, o 110001 restrito e a NFC-e nos estornos.
//! Cada regra com o caso que passa e o que a SEFAZ recusa; antes da data, o leiaute antigo continua igual.

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use rustnf::chave_dfe::{montar, Montar};
use rustnf::nfe::sefaz::evento::{
    evento_rtc, modelo_aceito, EstornoCred, EventoRtc, ItemRtc, Participacao, CANCELAVEIS_LOTE2,
    LOTE2_NT2026_011, X_DEC_PAG,
};
use rustnf::nfe::vigencias::Ambiente::{self, Homologacao, Producao};

const EMITENTE: &str = "11222333000181";
const DESTINATARIO: &str = "52998224725";

fn chave(modelo: u32, numero: u64) -> String {
    montar(&Montar {
        cuf: 35,
        aamm: "2702",
        emitente: EMITENTE,
        modelo,
        numero,
        codigo: Some(31415926),
        ..Montar::default()
    })
    .unwrap()
}

fn dia_utc(a: i32, m: u32, d: u32) -> DateTime<FixedOffset> {
    Utc.with_ymd_and_hms(a, m, d, 13, 0, 0)
        .unwrap()
        .fixed_offset()
}

fn dia(a: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(a, m, d).unwrap()
}

/// Evento no 1o dia do 2o lote em homologacao.
fn lote2<'a>(chave: &'a str, tipo: &'a str) -> EventoRtc<'a> {
    EventoRtc::novo(
        chave,
        tipo,
        1,
        Homologacao,
        dia_utc(2027, 3, 8),
        "rustnf 0.34",
    )
}

/// O mesmo evento na vespera do 2o lote.
fn vespera(e: EventoRtc<'_>) -> EventoRtc<'_> {
    EventoRtc {
        quando: dia_utc(2027, 3, 7),
        ..e
    }
}

fn do_destinatario(e: EventoRtc<'_>) -> EventoRtc<'_> {
    EventoRtc {
        autor: Some(DESTINATARIO),
        uf_autor: Some("SP"),
        ..e
    }
}

fn credito(n: u32, ibs: &str, cbs: &str) -> ItemRtc {
    ItemRtc {
        item: n,
        v_ibs: Some(ibs.into()),
        v_cbs: Some(cbs.into()),
        ..ItemRtc::default()
    }
}

fn id_de(tipo: &str, chave: &str, seq: u32) -> String {
    format!("ID{tipo}{chave}{seq:02}")
}

// ------------------------------------------------------------------------------------------------ datas e modelo

#[test]
fn os_dez_tipos_novos_so_existem_do_2o_lote_em_diante_em_cada_ambiente() {
    let ch = chave(55, 1);
    assert_eq!(LOTE2_NT2026_011.len(), 10);
    for tipo in LOTE2_NT2026_011 {
        let e = vespera(lote2(&ch, tipo));
        let x = evento_rtc(&e).unwrap_err();
        assert_eq!(x.campo, "tpEvento", "{tipo}: {x:?}");
        assert!(
            x.mensagem.contains("08/03/2027") && x.mensagem.contains("2o lote"),
            "{tipo}: {}",
            x.mensagem
        );
    }
    // producao: 05/04/2027
    let p = EventoRtc {
        ambiente: Producao,
        ..do_destinatario(lote2(&ch, "211190"))
    };
    let x = evento_rtc(&p).unwrap_err();
    assert!(x.mensagem.contains("05/04/2027"), "{}", x.mensagem);
    // o 110001 que cancela um tipo novo tambem espera a data
    let c = EventoRtc {
        evento_cancelado: "211190",
        protocolo_evento: "135270000000001",
        ..vespera(lote2(&ch, "110001"))
    };
    assert_eq!(evento_rtc(&c).unwrap_err().campo, "tpEventoAut");
    // e os do Fisco do 1o lote (412150/412154) antes de 11/01/2027
    let c = EventoRtc {
        evento_cancelado: "412150",
        protocolo_evento: "135270000000001",
        quando: dia_utc(2027, 1, 10),
        ..lote2(&ch, "110001")
    };
    assert_eq!(evento_rtc(&c).unwrap_err().campo, "tpEventoAut");
}

#[test]
fn a_nfce_so_nos_creditos_de_bens_e_servicos_e_so_do_2o_lote_em_diante() {
    assert_eq!(modelo_aceito("211154", ""), ["55", "65"]);
    assert_eq!(modelo_aceito("110001", "211158"), ["55", "65"]);
    assert_eq!(modelo_aceito("211110", ""), ["55"]);
    let ch = chave(65, 2);
    let e = EventoRtc {
        itens: vec![credito(1, "1", "2")],
        ..do_destinatario(lote2(&ch, "211158"))
    };
    let m = evento_rtc(&e).unwrap();
    assert!(m.xml.contains(&format!("<chNFe>{ch}</chNFe>")), "{}", m.xml);
    assert!(m.xml.contains("<cOrgao>35</cOrgao>"));
    // na vespera o 211158 nem existe
    assert_eq!(
        evento_rtc(&vespera(e.clone())).unwrap_err().campo,
        "tpEvento"
    );
    // o 211150 ja' existe, mas com NFC-e so' no 2o lote
    let e150 = EventoRtc {
        tipo: "211150",
        ..e.clone()
    };
    assert!(evento_rtc(&e150).is_ok());
    let x = evento_rtc(&vespera(e150)).unwrap_err();
    assert_eq!(x.campo, "chNFe");
    assert!(x.mensagem.contains("NFC-e"), "{}", x.mensagem);
    // os outros tipos, nunca
    let e140 = EventoRtc {
        tipo: "211130",
        ..e
    };
    assert_eq!(evento_rtc(&e140).unwrap_err().campo, "chNFe");
}

// ------------------------------------------------------------------------------------------------ 110001

#[test]
fn o_cancelamento_do_2o_lote_so_aceita_os_13_da_p23_10_e_o_110300() {
    let ch = chave(55, 3);
    // 13 da P23-10 e o 110300, que o e110001 do PL_010i v1.03 devolveu
    assert_eq!(CANCELAVEIS_LOTE2.len(), 14);
    assert!(CANCELAVEIS_LOTE2.contains(&"110300"));
    let c = |alvo: &'static str| EventoRtc {
        evento_cancelado: alvo,
        protocolo_evento: "135270000000001",
        ..lote2(&ch, "110001")
    };
    for alvo in CANCELAVEIS_LOTE2 {
        assert!(evento_rtc(&c(alvo)).is_ok(), "{alvo}");
    }
    // o 211110 se corrige pelo estorno do 2o lote em diante; antes, cancelava
    let x = evento_rtc(&c("211110")).unwrap_err();
    assert_eq!(x.campo, "tpEventoAut");
    assert!(x.mensagem.contains("P23-10"), "{}", x.mensagem);
    assert!(evento_rtc(&vespera(c("211110"))).is_ok());
    for fora in ["211140", "211150", "112110", "112150", "212110", "211128"] {
        assert_eq!(
            evento_rtc(&c(fora)).unwrap_err().campo,
            "tpEventoAut",
            "{fora}"
        );
    }
}

// ------------------------------------------------------------------------------------------------ 112110 e tpNF

#[test]
fn o_112110_passa_a_aceitar_o_destinatario_e_o_tp_nf_escolhe_e_confere_o_autor() {
    let ch = chave(55, 4);
    // nota de entrada (tpNF 0): o destinatario (tpAutor 2)
    let e = EventoRtc {
        tp_nf: Some("0"),
        ..do_destinatario(lote2(&ch, "112110"))
    };
    let m = evento_rtc(&e).unwrap();
    assert!(m.xml.contains("<tpAutor>2</tpAutor>"), "{}", m.xml);
    // antes do 2o lote: so' o emitente, e o tpNF nem existe
    assert_eq!(evento_rtc(&vespera(e.clone())).unwrap_err().campo, "tpNF");
    let sem_nf = EventoRtc {
        tp_nf: None,
        tp_autor: Some("2"),
        ..e.clone()
    };
    assert_eq!(evento_rtc(&vespera(sem_nf)).unwrap_err().campo, "tpAutor");
    // tpAutor 2 na nota de saida: 1347
    let saida = EventoRtc {
        tp_nf: Some("1"),
        tp_autor: Some("2"),
        ..e.clone()
    };
    let x = evento_rtc(&saida).unwrap_err();
    assert_eq!(x.campo, "tpAutor");
    assert!(x.mensagem.contains("1347"), "{}", x.mensagem);
    // tpNF so' 0 ou 1, e so' nos 4 tipos
    let ruim = EventoRtc {
        tp_nf: Some("2"),
        ..e.clone()
    };
    assert_eq!(evento_rtc(&ruim).unwrap_err().campo, "tpNF");
    let outro = EventoRtc {
        tp_nf: Some("1"),
        itens: vec![credito(1, "1", "1")],
        ..do_destinatario(lote2(&ch, "211150"))
    };
    assert_eq!(evento_rtc(&outro).unwrap_err().campo, "tpNF");
    // em producao, so' de 2028 em diante (P01-01, 1354)
    let prod = EventoRtc {
        ambiente: Producao,
        quando: dia_utc(2027, 4, 5),
        ..e.clone()
    };
    let x = evento_rtc(&prod).unwrap_err();
    assert!(x.mensagem.contains("1354"), "{}", x.mensagem);
    let em_2028 = EventoRtc {
        quando: dia_utc(2028, 1, 3),
        ..prod
    };
    assert!(evento_rtc(&em_2028).is_ok());
}

// ------------------------------------------------------------------------------------------------ 112130 e 211124

#[test]
fn o_112130_do_2o_lote_leva_dperda_vis_e_o_estorno_por_nota_de_aquisicao() {
    let ch = chave(55, 5);
    let aquisicao = chave(55, 900);
    let item = ItemRtc {
        item: 2,
        v_ibs: Some("10".into()),
        v_cbs: Some("5".into()),
        v_is: Some("1,5".into()),
        quantidade: Some("3".into()),
        unidade: Some("CX".into()),
        estornos: vec![EstornoCred {
            ref_nfe: aquisicao.clone(),
            v_ibs: Some("4".into()),
            v_cbs: Some("2".into()),
        }],
        ..ItemRtc::default()
    };
    let e = EventoRtc {
        itens: vec![item.clone()],
        data_perda: Some(dia(2027, 3, 1)),
        ..lote2(&ch, "112130")
    };
    let m = evento_rtc(&e).unwrap();
    assert!(
        m.xml.contains(&format!(
            "<verAplic>rustnf 0.34</verAplic><dPerda>2027-03-01</dPerda><gPerecimento nItem=\"2\"><vIBS>10.00</vIBS>\
             <vCBS>5.00</vCBS><vIS>1.50</vIS><gControleEstoque><qPerecimento>3.0000</qPerecimento>\
             <uPerecimento>CX</uPerecimento><gEstornoCred><refNFe>{aquisicao}</refNFe><vIBS>4.00</vIBS>\
             <vCBS>2.00</vCBS></gEstornoCred></gControleEstoque></gPerecimento></detEvento>"
        )),
        "{}",
        m.xml
    );
    // vIS e' opcional
    let sem_is = EventoRtc {
        itens: vec![ItemRtc {
            v_is: None,
            ..item.clone()
        }],
        ..e.clone()
    };
    assert!(!evento_rtc(&sem_is).unwrap().xml.contains("<vIS>"));
    // dPerda obrigatoria
    let sem_data = EventoRtc {
        data_perda: None,
        ..e.clone()
    };
    assert_eq!(evento_rtc(&sem_data).unwrap_err().campo, "dPerda");
    // estorno: 1 a 990, chave valida (1348)
    let sem_estorno = EventoRtc {
        itens: vec![ItemRtc {
            estornos: vec![],
            ..item.clone()
        }],
        ..e.clone()
    };
    assert_eq!(evento_rtc(&sem_estorno).unwrap_err().campo, "gEstornoCred");
    let chave_ruim = EventoRtc {
        itens: vec![ItemRtc {
            estornos: vec![EstornoCred {
                ref_nfe: "3527".into(),
                ..item.estornos[0].clone()
            }],
            ..item.clone()
        }],
        ..e.clone()
    };
    let x = evento_rtc(&chave_ruim).unwrap_err();
    assert_eq!(x.campo, "refNFe");
    assert!(x.mensagem.contains("1348"), "{}", x.mensagem);
    // o estorno antigo (vIBS/vCBS no gControleEstoque) nao existe mais
    let antigo = EventoRtc {
        itens: vec![ItemRtc {
            v_ibs_estorno: Some("1".into()),
            v_cbs_estorno: Some("1".into()),
            ..item.clone()
        }],
        ..e.clone()
    };
    let x = evento_rtc(&antigo).unwrap_err();
    assert!(x.mensagem.contains("v_ibs_estorno"), "{}", x.mensagem);
    // na vespera: dPerda, vIS e estornos nao existem; o leiaute antigo sai igual
    assert_eq!(evento_rtc(&vespera(e.clone())).unwrap_err().campo, "dPerda");
    let velho = EventoRtc {
        data_perda: None,
        itens: vec![ItemRtc {
            v_is: None,
            estornos: vec![],
            v_ibs_estorno: Some("4".into()),
            v_cbs_estorno: Some("2".into()),
            ..item
        }],
        ..vespera(e)
    };
    let m = evento_rtc(&velho).unwrap();
    assert!(
        m.xml.contains(
            "<verAplic>rustnf 0.34</verAplic><gPerecimento nItem=\"2\"><vIBS>10.00</vIBS><vCBS>5.00</vCBS>\
             <gControleEstoque><qPerecimento>3.0000</qPerecimento><uPerecimento>CX</uPerecimento><vIBS>4.00</vIBS>\
             <vCBS>2.00</vCBS></gControleEstoque>"
        ),
        "{}",
        m.xml
    );
}

#[test]
fn o_211124_do_2o_lote_leva_dperda() {
    let ch = chave(55, 6);
    let it = ItemRtc {
        quantidade: Some("1".into()),
        unidade: Some("UN".into()),
        ..credito(1, "1", "1")
    };
    let e = EventoRtc {
        itens: vec![it],
        data_perda: Some(dia(2027, 2, 27)),
        ..do_destinatario(lote2(&ch, "211124"))
    };
    let m = evento_rtc(&e).unwrap();
    assert!(m.xml.contains(
        "<verAplic>rustnf 0.34</verAplic><dPerda>2027-02-27</dPerda><gPerecimento nItem=\"1\">"
    ));
    let sem = EventoRtc {
        data_perda: None,
        ..e
    };
    assert_eq!(evento_rtc(&sem).unwrap_err().campo, "dPerda");
    // fora do 112130/211124 a data e' campo trocado
    let trocado = EventoRtc {
        data_perda: Some(dia(2027, 3, 1)),
        itens: vec![credito(1, "1", "1")],
        ..do_destinatario(lote2(&ch, "211150"))
    };
    assert_eq!(evento_rtc(&trocado).unwrap_err().campo, "dPerda");
}

// ------------------------------------------------------------------------------------------------ 211110 e estornos

fn cred_pres(n: u32, codigo: &str) -> ItemRtc {
    ItemRtc {
        item: n,
        v_bc: Some("100".into()),
        c_cred_pres: Some(codigo.into()),
        p_cred_ibs: Some("1".into()),
        v_cred_ibs: Some("1".into()),
        p_cred_cbs: Some("2".into()),
        v_cred_cbs: Some("2".into()),
        ..ItemRtc::default()
    }
}

#[test]
fn o_211110_do_2o_lote_leva_o_xdecpag_quando_o_ccredpres_exige() {
    let ch = chave(55, 7);
    // NT: 549 e 557 caracteres
    let mut tamanhos: Vec<usize> = X_DEC_PAG.iter().map(|s| s.chars().count()).collect();
    tamanhos.sort_unstable();
    assert_eq!(tamanhos, [549, 557]);
    // cCredPres 01: indDecPag 1
    let e = EventoRtc {
        itens: vec![cred_pres(1, "01")],
        declaracao_pagamento: true,
        ..lote2(&ch, "211110")
    };
    let m = evento_rtc(&e).unwrap();
    assert!(
        m.xml.contains(&format!(
            "</gCredPresOper><xDecPag>{}</xDecPag></detEvento>",
            X_DEC_PAG[0]
        )),
        "{}",
        m.xml
    );
    let sem_acento = EventoRtc {
        sem_acento: true,
        ..e.clone()
    };
    assert!(evento_rtc(&sem_acento)
        .unwrap()
        .xml
        .contains(&format!("<xDecPag>{}</xDecPag>", X_DEC_PAG[1])));
    // exige e nao veio: 1325
    let sem = EventoRtc {
        declaracao_pagamento: false,
        ..e.clone()
    };
    let x = evento_rtc(&sem).unwrap_err();
    assert_eq!(x.campo, "xDecPag");
    assert!(x.mensagem.contains("1325"), "{}", x.mensagem);
    // cCredPres 08: indDecPag 0 (gIBSCredPres so'), a declaracao e' recusada (1324)
    let it08 = ItemRtc {
        p_cred_cbs: None,
        v_cred_cbs: None,
        ..cred_pres(1, "08")
    };
    let e08 = EventoRtc {
        itens: vec![it08.clone()],
        ..e.clone()
    };
    let x = evento_rtc(&e08).unwrap_err();
    assert!(x.mensagem.contains("1324"), "{}", x.mensagem);
    let sem08 = EventoRtc {
        declaracao_pagamento: false,
        ..e08
    };
    assert!(!evento_rtc(&sem08).unwrap().xml.contains("xDecPag"));
    // misturar os dois no mesmo evento: separe
    let misto = EventoRtc {
        itens: vec![cred_pres(1, "01"), ItemRtc { item: 2, ..it08 }],
        ..e.clone()
    };
    let x = evento_rtc(&misto).unwrap_err();
    assert_eq!(x.campo, "xDecPag");
    assert!(x.mensagem.contains("separe"), "{}", x.mensagem);
    // antes do 2o lote o xDecPag nao existe
    assert_eq!(evento_rtc(&vespera(e)).unwrap_err().campo, "xDecPag");
}

#[test]
fn o_vcredpres_do_2o_lote_e_a_base_vezes_o_percentual_com_um_centavo_de_folga() {
    let ch = chave(55, 8);
    let com = |v: &str| EventoRtc {
        itens: vec![ItemRtc {
            v_bc: Some("333.33".into()),
            p_cred_ibs: Some("1.5".into()),
            v_cred_ibs: Some(v.into()),
            p_cred_cbs: None,
            v_cred_cbs: None,
            ..cred_pres(1, "08")
        }],
        ..lote2(&ch, "211110")
    };
    // 333,33 x 1,5% = 4,999950 -> 5,00
    assert!(evento_rtc(&com("5.00")).is_ok());
    assert!(evento_rtc(&com("5.01")).is_ok());
    assert!(evento_rtc(&com("4.99")).is_ok());
    let x = evento_rtc(&com("5.02")).unwrap_err();
    assert_eq!(x.campo, "vCredPres");
    assert!(x.mensagem.contains("1358"), "{}", x.mensagem);
    // antes do 2o lote a SEFAZ nao conferia
    assert!(evento_rtc(&vespera(com("5.02"))).is_ok());
}

#[test]
fn os_estornos_de_credito_presumido_pela_nota_e_pelo_evento() {
    let ch = chave(55, 9);
    let it = ItemRtc {
        item: 1,
        v_cred_ibs: Some("1".into()),
        v_cred_cbs: Some("2".into()),
        ..ItemRtc::default()
    };
    let e = EventoRtc {
        itens: vec![it.clone()],
        ..lote2(&ch, "211114")
    };
    let m = evento_rtc(&e).unwrap();
    assert!(
        m.xml.contains(
            "<descEvento>Solicitação de Estorno de Crédito presumido apropriado via nota</descEvento>\
             <cOrgaoAutor>35</cOrgaoAutor><tpAutor>1</tpAutor><verAplic>rustnf 0.34</verAplic>\
             <gCredPresOper nItem=\"1\"><vCredPresIBS>1.00</vCredPresIBS><vCredPresCBS>2.00</vCredPresCBS>\
             </gCredPresOper></detEvento>"
        ),
        "{}",
        m.xml
    );
    // o 211114 nao tem idEvento; o 211118 exige o do 211110 da mesma nota
    let com_id = EventoRtc {
        id_evento: "x",
        ..e.clone()
    };
    assert_eq!(evento_rtc(&com_id).unwrap_err().campo, "idEvento");
    let id = id_de("211110", &ch, 1);
    let e118 = EventoRtc {
        tipo: "211118",
        id_evento: &id,
        ..e.clone()
    };
    let m = evento_rtc(&e118).unwrap();
    assert!(
        m.xml.contains(&format!(
            "<verAplic>rustnf 0.34</verAplic><idEvento>{id}</idEvento><gCredPresOper nItem=\"1\">"
        )),
        "{}",
        m.xml
    );
    let sem_id = EventoRtc {
        id_evento: "",
        ..e118.clone()
    };
    assert_eq!(evento_rtc(&sem_id).unwrap_err().campo, "idEvento");
    // outra nota: 1350; outro tipo: 1351
    let outra = id_de("211110", &chave(55, 99), 1);
    let x = evento_rtc(&EventoRtc {
        id_evento: &outra,
        ..e118.clone()
    })
    .unwrap_err();
    assert!(x.mensagem.contains("1350"), "{}", x.mensagem);
    let tipo_errado = id_de("211140", &ch, 1);
    let x = evento_rtc(&EventoRtc {
        id_evento: &tipo_errado,
        ..e118.clone()
    })
    .unwrap_err();
    assert!(x.mensagem.contains("1351"), "{}", x.mensagem);
    let seq0 = id_de("211110", &ch, 0);
    assert_eq!(
        evento_rtc(&EventoRtc {
            id_evento: &seq0,
            ..e118.clone()
        })
        .unwrap_err()
        .campo,
        "idEvento"
    );
    // so' os valores do credito: a base e o codigo sao do 211110
    let trocado = EventoRtc {
        itens: vec![ItemRtc {
            v_bc: Some("1".into()),
            ..it
        }],
        ..e
    };
    let x = evento_rtc(&trocado).unwrap_err();
    assert!(x.mensagem.contains("v_bc"), "{}", x.mensagem);
}

#[test]
fn o_estorno_de_combustivel_tem_o_ibs_zero_ate_2028() {
    let ch = chave(55, 10);
    let id = id_de("211140", &ch, 2);
    let it = |ibs: &str| ItemRtc {
        quantidade: Some("50".into()),
        unidade: Some("L".into()),
        ..credito(1, ibs, "3")
    };
    let e = EventoRtc {
        id_evento: &id,
        itens: vec![it("0")],
        ..do_destinatario(lote2(&ch, "211144"))
    };
    let m = evento_rtc(&e).unwrap();
    assert!(
        m.xml.contains(&format!(
            "<idEvento>{id}</idEvento><gConsumoComb nItem=\"1\"><vIBS>0.00</vIBS><vCBS>3.00</vCBS>\
             <gControleEstoque><qComb>50.0000</qComb><uComb>L</uComb></gControleEstoque></gConsumoComb>"
        )),
        "{}",
        m.xml
    );
    let com_ibs = EventoRtc {
        itens: vec![it("0.01")],
        ..e.clone()
    };
    let x = evento_rtc(&com_ibs).unwrap_err();
    assert!(x.mensagem.contains("1357"), "{}", x.mensagem);
    assert!(evento_rtc(&EventoRtc {
        quando: dia_utc(2029, 1, 2),
        ..com_ibs
    })
    .is_ok());
    // a mesma regra vale no 211140 do 2o lote; antes dele, nao
    let ap = EventoRtc {
        tipo: "211140",
        id_evento: "",
        itens: vec![it("1")],
        ..e
    };
    assert!(evento_rtc(&ap).unwrap_err().mensagem.contains("1357"));
    assert!(evento_rtc(&vespera(ap)).is_ok());
}

#[test]
fn os_estornos_de_bens_e_servicos_e_o_generico() {
    let ch = chave(55, 11);
    let id = id_de("211150", &ch, 1);
    let e154 = EventoRtc {
        id_evento: &id,
        itens: vec![credito(1, "1", "2")],
        ..do_destinatario(lote2(&ch, "211154"))
    };
    let m = evento_rtc(&e154).unwrap();
    assert!(m.xml.contains(&format!(
        "<idEvento>{id}</idEvento><gCredito nItem=\"1\"><vCredIBS>1.00</vCredIBS><vCredCBS>2.00</vCredCBS></gCredito>"
    )));
    // o 211158 (apropriado automaticamente) nao tem idEvento
    let e158 = EventoRtc {
        tipo: "211158",
        id_evento: "",
        ..e154.clone()
    };
    assert!(!evento_rtc(&e158).unwrap().xml.contains("idEvento"));
    // 211190: cMotivo 1, 2 ou 9 e xMotivo de 1 a 500
    let g = |motivo: Option<&str>, texto: Option<String>| EventoRtc {
        itens: vec![ItemRtc {
            c_motivo: motivo.map(Into::into),
            x_motivo: texto,
            ..credito(3, "1", "2")
        }],
        ..do_destinatario(lote2(&ch, "211190"))
    };
    let m = evento_rtc(&g(Some("2"), Some("CNPJ base errado".into()))).unwrap();
    assert!(m.xml.contains(
        "<gCredito nItem=\"3\"><vCredIBS>1.00</vCredIBS><vCredCBS>2.00</vCredCBS><cMotivo>2</cMotivo>\
         <xMotivo>CNPJ base errado</xMotivo></gCredito>"
    ));
    assert_eq!(
        evento_rtc(&g(Some("3"), Some("x".into())))
            .unwrap_err()
            .campo,
        "cMotivo"
    );
    assert_eq!(
        evento_rtc(&g(Some("9"), None)).unwrap_err().campo,
        "xMotivo"
    );
    assert!(evento_rtc(&g(Some("9"), Some("a".repeat(500)))).is_ok());
    assert_eq!(
        evento_rtc(&g(Some("9"), Some("a".repeat(501))))
            .unwrap_err()
            .campo,
        "xMotivo"
    );
    // cMotivo fora do 211190 e' campo trocado
    let trocado = EventoRtc {
        itens: vec![ItemRtc {
            c_motivo: Some("1".into()),
            ..credito(1, "1", "2")
        }],
        ..e158
    };
    assert!(evento_rtc(&trocado)
        .unwrap_err()
        .mensagem
        .contains("c_motivo"));
}

// ------------------------------------------------------------------------------------------------ area incentivada

fn trib_item(n: u32) -> ItemRtc {
    ItemRtc {
        item: n,
        cst: Some("000".into()),
        c_class_trib: Some("000001".into()),
        p_ibs_uf: Some("0.1".into()),
        v_ibs_uf: Some("1".into()),
        p_ibs_mun: Some("0".into()),
        v_ibs_mun: Some("0".into()),
        ..ItemRtc::default()
    }
}

#[test]
fn o_112124_declara_o_bem_nao_internalizado_com_ou_sem_retificacao() {
    let ch = chave(55, 12);
    let e = lote2(&ch, "112124");
    // sem itens: so' a declaracao (gTribRegular 0-990)
    let m = evento_rtc(&e).unwrap();
    assert!(m.xml.ends_with(
        "<descEvento>Declaração de tributo de bem não internalizado em área incentivada</descEvento>\
         <cOrgaoAutor>35</cOrgaoAutor><tpAutor>1</tpAutor><verAplic>rustnf 0.34</verAplic>\
         <indInternalizacao>0</indInternalizacao></detEvento></infEvento></evento>"
    ));
    let ret = EventoRtc {
        itens: vec![ItemRtc {
            p_cbs: Some("0.9".into()),
            v_cbs: Some("9".into()),
            ..trib_item(1)
        }],
        ..e.clone()
    };
    let m = evento_rtc(&ret).unwrap();
    assert!(
        m.xml.contains(
            "<indInternalizacao>0</indInternalizacao><gTribRegular nItem=\"1\"><CSTReg>000</CSTReg>\
             <cClassTribReg>000001</cClassTribReg><pAliqEfetRegIBSUF>0.10</pAliqEfetRegIBSUF>\
             <vTribRegIBSUF>1.00</vTribRegIBSUF><pAliqEfetRegIBSMun>0.00</pAliqEfetRegIBSMun>\
             <vTribRegIBSMun>0.00</vTribRegIBSMun><pAliqEfetRegCBS>0.90</pAliqEfetRegCBS>\
             <vTribRegCBS>9.00</vTribRegCBS></gTribRegular></detEvento>"
        ),
        "{}",
        m.xml
    );
    // CST de 3 digitos, cClassTrib de 6, a CBS obrigatoria
    let cst = EventoRtc {
        itens: vec![ItemRtc {
            cst: Some("00".into()),
            ..ret.itens[0].clone()
        }],
        ..e.clone()
    };
    assert_eq!(evento_rtc(&cst).unwrap_err().campo, "CSTReg");
    let sem_cbs = EventoRtc {
        itens: vec![trib_item(1)],
        ..e
    };
    assert_eq!(evento_rtc(&sem_cbs).unwrap_err().campo, "pAliqEfetRegCBS");
}

#[test]
fn o_211170_declara_o_ibs_da_entrada_e_so_vale_em_producao_de_2029_em_diante() {
    let ch = chave(55, 13);
    let e = EventoRtc {
        itens: vec![ItemRtc {
            v_bc: Some("1000".into()),
            ..trib_item(1)
        }],
        ..do_destinatario(lote2(&ch, "211170"))
    };
    let m = evento_rtc(&e).unwrap();
    assert!(
        m.xml.contains(
            "<tpAutor>2</tpAutor><verAplic>rustnf 0.34</verAplic><indInternalizacao>0</indInternalizacao>\
             <gTribIBS nItem=\"1\"><vBC>1000.00</vBC><CST>000</CST><cClassTrib>000001</cClassTrib>\
             <pAliqEfetIBSUF>0.10</pAliqEfetIBSUF><vTribIBSUF>1.00</vTribIBSUF><pAliqEfetIBSMun>0.00</pAliqEfetIBSMun>\
             <vTribIBSMun>0.00</vTribIBSMun></gTribIBS></detEvento>"
        ),
        "{}",
        m.xml
    );
    // sem itens nao: o gTribIBS e' 1-990; a CBS nao existe no grupo
    let vazio = EventoRtc {
        itens: vec![],
        ..e.clone()
    };
    assert_eq!(evento_rtc(&vazio).unwrap_err().campo, "gTribIBS");
    let com_cbs = EventoRtc {
        itens: vec![ItemRtc {
            p_cbs: Some("1".into()),
            ..e.itens[0].clone()
        }],
        ..e.clone()
    };
    assert!(evento_rtc(&com_cbs).unwrap_err().mensagem.contains("p_cbs"));
    let prod = |a: i32| EventoRtc {
        ambiente: Producao,
        quando: dia_utc(a, 4, 5),
        ..e.clone()
    };
    assert!(evento_rtc(&prod(2028))
        .unwrap_err()
        .mensagem
        .contains("1354"));
    assert!(evento_rtc(&prod(2029)).is_ok());
}

// ------------------------------------------------------------------------------------------------ 112160 e 211180

#[test]
fn o_112160_referencia_as_notas_de_pagamento_antecipado() {
    let ch = chave(55, 14);
    let (a, b) = (chave(55, 800), chave(55, 801));
    let e = EventoRtc {
        itens: vec![ItemRtc {
            item: 1,
            refs_nfe: vec![a.clone(), b.clone()],
            ..ItemRtc::default()
        }],
        ..lote2(&ch, "112160")
    };
    let m = evento_rtc(&e).unwrap();
    assert!(m.xml.contains(&format!(
        "<gPagAntecipado nItem=\"1\"><gRefNFe><refNFe>{a}</refNFe></gRefNFe><gRefNFe><refNFe>{b}</refNFe></gRefNFe>\
         </gPagAntecipado></detEvento>"
    )));
    // a de pagamento antecipado e' NF-e 55; de 1 a 99
    let nfce = EventoRtc {
        itens: vec![ItemRtc {
            item: 1,
            refs_nfe: vec![chave(65, 802)],
            ..ItemRtc::default()
        }],
        ..e.clone()
    };
    assert_eq!(evento_rtc(&nfce).unwrap_err().campo, "refNFe");
    let muitas = EventoRtc {
        itens: vec![ItemRtc {
            item: 1,
            refs_nfe: vec![a; 100],
            ..ItemRtc::default()
        }],
        ..e.clone()
    };
    assert_eq!(evento_rtc(&muitas).unwrap_err().campo, "gRefNFe");
    let nenhuma = EventoRtc {
        itens: vec![ItemRtc {
            item: 1,
            ..ItemRtc::default()
        }],
        ..e
    };
    assert_eq!(evento_rtc(&nenhuma).unwrap_err().campo, "gRefNFe");
}

#[test]
fn o_211180_reparte_a_aquisicao_do_consorcio_em_100_por_cento() {
    let ch = chave(55, 15);
    let uf = |u: &str, p: &str| Participacao {
        uf: Some(u.into()),
        percentual: Some(p.into()),
        ..Participacao::default()
    };
    let mun = |m: &str, p: &str| Participacao {
        municipio: Some(m.into()),
        percentual: Some(p.into()),
        ..Participacao::default()
    };
    let uniao = |p: &str| Participacao {
        uniao: true,
        percentual: Some(p.into()),
        ..Participacao::default()
    };
    let e = |lista: Vec<Participacao>| EventoRtc {
        participacoes: lista,
        ..do_destinatario(lote2(&ch, "211180"))
    };
    let m = evento_rtc(&e(vec![
        uf("SP", "50"),
        mun("3550308", "25.5"),
        uniao("24.5"),
    ]))
    .unwrap();
    assert!(
        m.xml.contains(
            "<verAplic>rustnf 0.34</verAplic><gPercParticipacao nOcor=\"1\"><cUFEnteGov>35</cUFEnteGov>\
             <pParticipacao>50.00</pParticipacao></gPercParticipacao><gPercParticipacao nOcor=\"2\">\
             <cMunEnteGov>3550308</cMunEnteGov><pParticipacao>25.50</pParticipacao></gPercParticipacao>\
             <gPercParticipacao nOcor=\"3\"><cUniao>91</cUniao><pParticipacao>24.50</pParticipacao>\
             </gPercParticipacao></detEvento>"
        ),
        "{}",
        m.xml
    );
    // soma diferente de 100: 1365
    let x = evento_rtc(&e(vec![uf("SP", "50"), uniao("49.99")])).unwrap_err();
    assert!(x.mensagem.contains("1365"), "{}", x.mensagem);
    // ente repetido: 1362 (a UF pela sigla ou pelo codigo)
    let x = evento_rtc(&e(vec![uf("SP", "50"), uf("35", "50")])).unwrap_err();
    assert!(x.mensagem.contains("1362"), "{}", x.mensagem);
    // UM ente por ocorrencia
    let dois = Participacao {
        uniao: true,
        ..uf("SP", "100")
    };
    assert_eq!(
        evento_rtc(&e(vec![dois])).unwrap_err().campo,
        "gPercParticipacao"
    );
    // municipio de UF que nao existe
    assert_eq!(
        evento_rtc(&e(vec![mun("9950308", "100")]))
            .unwrap_err()
            .campo,
        "cMunEnteGov"
    );
    assert_eq!(
        evento_rtc(&e(vec![])).unwrap_err().campo,
        "gPercParticipacao"
    );
    // so' no 211180
    let trocado = EventoRtc {
        participacoes: vec![uniao("100")],
        itens: vec![credito(1, "1", "1")],
        ..do_destinatario(lote2(&ch, "211150"))
    };
    assert_eq!(evento_rtc(&trocado).unwrap_err().campo, "gPercParticipacao");
}

// ------------------------------------------------------------------------------------------------ 112150

#[test]
fn o_112150_do_2o_lote_fica_entre_a_emissao_e_3_meses_dela() {
    let ch = chave(55, 16);
    let e = |nova: NaiveDate, emissao: Option<NaiveDate>| EventoRtc {
        data_entrega: Some(nova),
        emissao_nota: emissao,
        ..lote2(&ch, "112150")
    };
    // sem a emissao: o mes da chave (02/2027) -> de 01/02/2027 a 28/05/2027 (3 meses do ultimo dia do mes)
    assert!(evento_rtc(&e(dia(2027, 5, 28), None)).is_ok());
    let x = evento_rtc(&e(dia(2027, 5, 29), None)).unwrap_err();
    assert!(x.mensagem.contains("1154"), "{}", x.mensagem);
    let x = evento_rtc(&e(dia(2027, 1, 31), None)).unwrap_err();
    assert!(x.mensagem.contains("1155"), "{}", x.mensagem);
    // com a emissao: de 10/02 a 10/05 (e o teto de 90 dias do decreto, 11/05, nao pesa)
    let emi = Some(dia(2027, 2, 10));
    assert!(evento_rtc(&e(dia(2027, 5, 10), emi)).is_ok());
    assert!(evento_rtc(&e(dia(2027, 5, 11), emi))
        .unwrap_err()
        .mensagem
        .contains("1154"));
    assert!(evento_rtc(&e(dia(2027, 2, 9), emi))
        .unwrap_err()
        .mensagem
        .contains("1155"));
    // na vespera do 2o lote a janela da NT nao existia (so' o decreto)
    assert!(evento_rtc(&vespera(e(dia(2027, 1, 31), None))).is_ok());
}

#[test]
fn producao_tambem_segue_a_data_do_ambiente() {
    let ch = chave(55, 17);
    let e = |amb: Ambiente, d: (i32, u32, u32)| EventoRtc {
        ambiente: amb,
        quando: dia_utc(d.0, d.1, d.2),
        itens: vec![credito(1, "1", "1")],
        ..do_destinatario(lote2(&ch, "211158"))
    };
    assert!(evento_rtc(&e(Producao, (2027, 4, 4))).is_err());
    assert!(evento_rtc(&e(Producao, (2027, 4, 5))).is_ok());
    assert!(evento_rtc(&e(Homologacao, (2027, 3, 8))).is_ok());
}
