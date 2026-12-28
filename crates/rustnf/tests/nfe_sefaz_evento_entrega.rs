// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os eventos de entrega da NF-e (NT 2021.001 v1.01 e NT 2023.005 v1.02): Comprovante de Entrega (110130) e o
//! cancelamento dele (110131), no Ambiente Nacional; Insucesso na Entrega (110192) e o cancelamento dele (110193), na
//! SVRS. A montagem campo a campo, cada regra do esquema e das datas, o hash e o cliente com transporte de teste.

mod nfe_sefaz_comum;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use nfe_sefaz_comum::eventos::*;
use nfe_sefaz_comum::*;
use rustnf::assinatura::cert_a1;
use rustnf::nfe::sefaz::evento::{
    autorizador_entrega, cancelamento_entrega, comprovante_entrega, hash_entrega,
    insucesso_entrega, CancelamentoEntrega, ComprovanteEntrega, InsucessoEntrega, MotivoInsucesso,
    Posicao, TipoEntrega, MAX_SEQ_ENTREGA,
};
use rustnf::nfe::sefaz::resposta_evento::ler_proc_evento;
use rustnf::nfe::sefaz::DesfechoEvento;
use rustnf::nfe::vigencias::Ambiente::Homologacao;

const URL_AN: &str = "https://hom1.nfe.fazenda.gov.br/NFeRecepcaoEvento4/NFeRecepcaoEvento4.asmx";
const URL_SVRS: &str =
    "https://nfe-homologacao.svrs.rs.gov.br/ws/recepcaoevento/recepcaoevento4.asmx";
const IMAGEM: &[u8] = b"\x89PNG assinatura do recebedor";
const JUST_OUTRO: &str = "Portaria fechada e ninguem atendeu o interfone";

/// O evento: 2026-10-03 10:00 em Sao Paulo.
fn quando() -> DateTime<FixedOffset> {
    Utc.with_ymd_and_hms(2026, 10, 3, 13, 0, 0)
        .unwrap()
        .fixed_offset()
}

fn hora(texto: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(texto).unwrap()
}

fn comprovante<'a>(chave: &'a str, hash: &'a str) -> ComprovanteEntrega<'a> {
    ComprovanteEntrega {
        chave,
        seq: 1,
        entregue_em: hora("2026-10-03T08:30:00-03:00"),
        documento_recebedor: "123456789",
        nome_recebedor: "Maria da Conceicao",
        posicao: None,
        hash,
        hash_em: None,
        ver_aplic: "rustnf 0.42",
        ambiente: Homologacao,
        quando: quando(),
    }
}

fn insucesso<'a>(chave: &'a str, hash: &'a str) -> InsucessoEntrega<'a> {
    InsucessoEntrega {
        chave,
        seq: 1,
        tentativa_em: hora("2026-10-03T08:30:00-03:00"),
        tentativa: None,
        motivo: MotivoInsucesso::RecebedorNaoEncontrado,
        justificativa: None,
        posicao: None,
        hash,
        hash_em: None,
        ver_aplic: "rustnf 0.42",
        ambiente: Homologacao,
        quando: quando(),
    }
}

fn cancelamento<'a>(chave: &'a str, tipo: TipoEntrega) -> CancelamentoEntrega<'a> {
    CancelamentoEntrega {
        chave,
        tipo,
        protocolo_evento: NPROT_EVT,
        seq: 1,
        ver_aplic: "rustnf 0.42",
        ambiente: Homologacao,
        quando: quando(),
    }
}

// ------------------------------------------------------------------------------------------------ hash

#[test]
fn hash_e_o_sha1_em_base64_da_chave_seguida_do_base64_da_imagem() {
    // conferido fora do rustnf: base64(sha1(chave + base64(imagem))) com o hashlib do Python
    let chave = "35261011222333000181550010000000011123456789";
    assert_eq!(hash_entrega(chave, IMAGEM), "JYTtApeeSkUqPvpa/uPAnt+cx5I=");
    assert_eq!(hash_entrega(chave, b""), "rnoq89qIs6H7H4A9MyHo602Wq6w=");
    assert_eq!(hash_entrega(chave, IMAGEM).len(), 28);
}

// ------------------------------------------------------------------------------------------------ comprovante

#[test]
fn comprovante_vai_ao_ambiente_nacional_com_o_emitente_como_autor_e_os_campos_na_ordem() {
    let (_, chave) = nfe(1, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let m = comprovante_entrega(&ComprovanteEntrega {
        posicao: Some(Posicao {
            latitude: -23.550_52,
            longitude: -46.633_308,
        }),
        hash_em: Some(hora("2026-10-03T08:31:00-03:00")),
        ..comprovante(&chave, &h)
    })
    .unwrap();
    assert_eq!(m.id, format!("ID110130{chave}01"));
    assert_eq!((m.tp_evento.as_str(), m.seq), ("110130", 1));
    assert!(m.xml.starts_with(&format!(
        "<evento xmlns=\"{NS}\" versao=\"1.00\"><infEvento Id=\"{}\"><cOrgao>91</cOrgao><tpAmb>2</tpAmb>\
         <CNPJ>11222333000181</CNPJ><chNFe>{chave}</chNFe><dhEvento>2026-10-03T10:00:00-03:00</dhEvento>\
         <tpEvento>110130</tpEvento><nSeqEvento>1</nSeqEvento><verEvento>1.00</verEvento>",
        m.id
    )));
    assert!(
        m.xml.ends_with(&format!(
            "<detEvento versao=\"1.00\"><descEvento>Comprovante de Entrega da NF-e</descEvento>\
             <cOrgaoAutor>35</cOrgaoAutor><tpAutor>1</tpAutor><verAplic>rustnf 0.42</verAplic>\
             <dhEntrega>2026-10-03T08:30:00-03:00</dhEntrega><nDoc>123456789</nDoc>\
             <xNome>Maria da Conceicao</xNome><latGPS>-23.550520</latGPS><longGPS>-46.633308</longGPS>\
             <hashComprovante>{h}</hashComprovante>\
             <dhHashComprovante>2026-10-03T08:31:00-03:00</dhHashComprovante></detEvento></infEvento></evento>"
        )),
        "{}",
        m.xml
    );
}

#[test]
fn comprovante_sem_posicao_e_sem_hora_do_hash_nao_leva_as_tags() {
    let (_, chave) = nfe(2, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let m = comprovante_entrega(&comprovante(&chave, &h)).unwrap();
    for tag in ["latGPS", "longGPS", "dhHashComprovante"] {
        assert!(!m.xml.contains(tag), "{tag}");
    }
    assert!(m.xml.contains(&format!(
        "<xNome>Maria da Conceicao</xNome><hashComprovante>{h}</hashComprovante></detEvento>"
    )));
}

#[test]
fn comprovante_a_data_da_entrega_sai_no_fuso_da_uf_da_chave() {
    let (_, chave) = nfe(3, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let m = comprovante_entrega(&ComprovanteEntrega {
        entregue_em: hora("2026-10-03T11:30:00Z"),
        ..comprovante(&chave, &h)
    })
    .unwrap();
    assert!(m
        .xml
        .contains("<dhEntrega>2026-10-03T08:30:00-03:00</dhEntrega>"));
}

#[test]
fn comprovante_o_nome_guarda_o_acento_e_e_escapado() {
    let (_, chave) = nfe(4, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let m = comprovante_entrega(&ComprovanteEntrega {
        nome_recebedor: "  Joao & Conceição  ",
        ..comprovante(&chave, &h)
    })
    .unwrap();
    assert!(
        m.xml.contains("<xNome>Joao &amp; Conceição</xNome>"),
        "{}",
        m.xml
    );
}

#[test]
fn comprovante_documento_e_nome_vao_de_2_a_20_e_de_2_a_60() {
    let (_, chave) = nfe(5, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let casos = [
        ("1", "Maria", "nDoc"),
        (&"1".repeat(21), "Maria", "nDoc"),
        ("12", "M", "xNome"),
        ("12", &"M".repeat(61), "xNome"),
    ];
    for (doc, nome, campo) in casos {
        let e = comprovante_entrega(&ComprovanteEntrega {
            documento_recebedor: doc,
            nome_recebedor: nome,
            ..comprovante(&chave, &h)
        })
        .unwrap_err();
        assert_eq!(e.campo, campo, "{doc} {nome}");
    }
    // as pontas aceitas
    let m = comprovante_entrega(&ComprovanteEntrega {
        documento_recebedor: &"1".repeat(20),
        nome_recebedor: &"M".repeat(60),
        ..comprovante(&chave, &h)
    });
    assert!(m.is_ok());
    let m = comprovante_entrega(&ComprovanteEntrega {
        documento_recebedor: "12",
        nome_recebedor: "Mo",
        ..comprovante(&chave, &h)
    });
    assert!(m.is_ok());
}

#[test]
fn comprovante_o_hash_tem_28_caracteres_de_20_bytes_em_base64() {
    let (_, chave) = nfe(6, 2);
    // 20 caracteres (o tamanho que o esquema recusa), base64 de 21 bytes, texto que nao e' base64
    for ruim in [
        "JYTtApeeSkUqPvpa/uPA",
        "JYTtApeeSkUqPvpa/uPAnt+cx5Ix",
        "JYTtApeeSkUqPvpa/uPAnt+cx5I!",
        "",
    ] {
        let e = comprovante_entrega(&comprovante(&chave, ruim)).unwrap_err();
        assert_eq!(e.campo, "hashComprovante", "{ruim}");
    }
    assert!(comprovante_entrega(&comprovante(&chave, " JYTtApeeSkUqPvpa/uPAnt+cx5I= ")).is_ok());
}

#[test]
fn comprovante_a_entrega_nao_pode_ser_depois_do_evento_nem_antes_do_mes_da_nota() {
    let (_, chave) = nfe(7, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let depois = comprovante_entrega(&ComprovanteEntrega {
        entregue_em: hora("2026-10-03T10:00:01-03:00"),
        ..comprovante(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(depois.campo, "dhEntrega");
    assert!(depois.mensagem.contains("821"), "{}", depois.mensagem);
    // o mesmo instante do evento passa
    assert!(comprovante_entrega(&ComprovanteEntrega {
        entregue_em: quando(),
        ..comprovante(&chave, &h)
    })
    .is_ok());
    // a nota e' de outubro de 2026: setembro nao, 1o de outubro no fuso da UF sim
    let antes = comprovante_entrega(&ComprovanteEntrega {
        entregue_em: hora("2026-09-30T23:59:59-03:00"),
        ..comprovante(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(antes.campo, "dhEntrega");
    assert!(antes.mensagem.contains("823"), "{}", antes.mensagem);
    // 02:30 UTC de 1/10 ainda e' 30/09 em Sao Paulo
    assert!(comprovante_entrega(&ComprovanteEntrega {
        entregue_em: hora("2026-10-01T02:30:00Z"),
        ..comprovante(&chave, &h)
    })
    .is_err());
    assert!(comprovante_entrega(&ComprovanteEntrega {
        entregue_em: hora("2026-10-01T00:00:00-03:00"),
        ..comprovante(&chave, &h)
    })
    .is_ok());
}

#[test]
fn comprovante_a_hora_do_hash_segue_as_mesmas_datas() {
    let (_, chave) = nfe(8, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let depois = comprovante_entrega(&ComprovanteEntrega {
        hash_em: Some(hora("2026-10-03T10:05:00-03:00")),
        ..comprovante(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(depois.campo, "dhHashComprovante");
    assert!(depois.mensagem.contains("822"));
    let antes = comprovante_entrega(&ComprovanteEntrega {
        hash_em: Some(hora("2026-09-01T10:05:00-03:00")),
        ..comprovante(&chave, &h)
    })
    .unwrap_err();
    assert!(antes.mensagem.contains("824"));
}

#[test]
fn comprovante_a_sequencia_vai_de_1_a_20() {
    let (_, chave) = nfe(9, 2);
    let h = hash_entrega(&chave, IMAGEM);
    for seq in [0, MAX_SEQ_ENTREGA + 1, 99] {
        let e = comprovante_entrega(&ComprovanteEntrega {
            seq,
            ..comprovante(&chave, &h)
        })
        .unwrap_err();
        assert_eq!(e.campo, "nSeqEvento", "{seq}");
    }
    let m = comprovante_entrega(&ComprovanteEntrega {
        seq: 20,
        ..comprovante(&chave, &h)
    })
    .unwrap();
    assert_eq!(m.id, format!("ID110130{chave}20"));
    assert!(m.xml.contains("<nSeqEvento>20</nSeqEvento>"));
}

#[test]
fn posicao_com_6_casas_dentro_dos_limites() {
    let (_, chave) = nfe(10, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let com = |latitude: f64, longitude: f64| {
        comprovante_entrega(&ComprovanteEntrega {
            posicao: Some(Posicao {
                latitude,
                longitude,
            }),
            ..comprovante(&chave, &h)
        })
    };
    let m = com(90.0, -180.0).unwrap();
    assert!(m
        .xml
        .contains("<latGPS>90.000000</latGPS><longGPS>-180.000000</longGPS>"));
    let m = com(0.0, 5.123_456_7).unwrap();
    assert!(m
        .xml
        .contains("<latGPS>0.000000</latGPS><longGPS>5.123457</longGPS>"));
    assert_eq!(com(90.000_001, 0.0).unwrap_err().campo, "latGPS");
    assert_eq!(com(-90.1, 0.0).unwrap_err().campo, "latGPS");
    assert_eq!(com(0.0, 180.000_001).unwrap_err().campo, "longGPS");
    assert_eq!(com(f64::NAN, 0.0).unwrap_err().campo, "latGPS");
    assert_eq!(com(0.0, f64::INFINITY).unwrap_err().campo, "longGPS");
}

#[test]
fn eventos_de_entrega_sao_so_da_nf_e_modelo_55() {
    let p = {
        let mut p = pedido(11, 2);
        p["modelo"] = serde_json::json!(65);
        p
    };
    let nfce = rustnf::nfe::montagem::montar(&rustnf::nfe::montagem::nota_de_json(&p).unwrap());
    let chave = match nfce {
        Ok(m) => m.chave,
        // a NFC-e de teste pode pedir campos que a NF-e nao pede: a chave basta, troca-se o modelo na mao
        Err(_) => {
            let (_, c) = nfe(11, 2);
            let mut c = c.into_bytes();
            c[20] = b'6';
            c[21] = b'5';
            String::from_utf8(c).unwrap()
        }
    };
    let h = hash_entrega(&chave, IMAGEM);
    assert_eq!(
        comprovante_entrega(&comprovante(&chave, &h))
            .unwrap_err()
            .campo,
        "chNFe"
    );
    assert_eq!(
        insucesso_entrega(&insucesso(&chave, &h)).unwrap_err().campo,
        "chNFe"
    );
    let canc = cancelamento_entrega(&cancelamento(&chave, TipoEntrega::Comprovante));
    assert_eq!(canc.unwrap_err().campo, "chNFe");
}

// ------------------------------------------------------------------------------------------------ insucesso

#[test]
fn insucesso_vai_a_svrs_sem_tp_autor_e_com_os_campos_na_ordem() {
    let (_, chave) = nfe(12, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let m = insucesso_entrega(&InsucessoEntrega {
        tentativa: Some(2),
        motivo: MotivoInsucesso::Outro,
        justificativa: Some(JUST_OUTRO),
        posicao: Some(Posicao {
            latitude: -30.034_647,
            longitude: -51.217_658,
        }),
        hash_em: Some(hora("2026-10-03T08:31:00-03:00")),
        ..insucesso(&chave, &h)
    })
    .unwrap();
    assert_eq!(m.id, format!("ID110192{chave}01"));
    assert!(m
        .xml
        .contains("<cOrgao>92</cOrgao><tpAmb>2</tpAmb><CNPJ>11222333000181</CNPJ>"));
    assert!(
        m.xml.ends_with(&format!(
            "<detEvento versao=\"1.00\"><descEvento>Insucesso na Entrega da NF-e</descEvento>\
             <cOrgaoAutor>35</cOrgaoAutor><verAplic>rustnf 0.42</verAplic>\
             <dhTentativaEntrega>2026-10-03T08:30:00-03:00</dhTentativaEntrega><nTentativa>2</nTentativa>\
             <tpMotivo>4</tpMotivo><xJustMotivo>{JUST_OUTRO}</xJustMotivo>\
             <latGPS>-30.034647</latGPS><longGPS>-51.217658</longGPS>\
             <hashTentativaEntrega>{h}</hashTentativaEntrega>\
             <dhHashTentativaEntrega>2026-10-03T08:31:00-03:00</dhHashTentativaEntrega></detEvento></infEvento></evento>"
        )),
        "{}",
        m.xml
    );
    assert!(!m.xml.contains("tpAutor"));
}

#[test]
fn insucesso_motivos_1_a_3_sem_justificativa_e_4_com_ela() {
    let (_, chave) = nfe(13, 2);
    let h = hash_entrega(&chave, IMAGEM);
    for (motivo, cod) in [
        (MotivoInsucesso::RecebedorNaoEncontrado, 1),
        (MotivoInsucesso::RecusaDoRecebedor, 2),
        (MotivoInsucesso::EnderecoInexistente, 3),
    ] {
        assert_eq!(MotivoInsucesso::de_codigo(cod), Some(motivo));
        let m = insucesso_entrega(&InsucessoEntrega {
            motivo,
            ..insucesso(&chave, &h)
        })
        .unwrap();
        assert!(m
            .xml
            .contains(&format!("<tpMotivo>{cod}</tpMotivo><hashTentativaEntrega>")));
        let e = insucesso_entrega(&InsucessoEntrega {
            motivo,
            justificativa: Some(JUST_OUTRO),
            ..insucesso(&chave, &h)
        })
        .unwrap_err();
        assert_eq!(e.campo, "xJustMotivo");
    }
    assert_eq!(MotivoInsucesso::de_codigo(5), None);
    assert_eq!(MotivoInsucesso::de_codigo(0), None);
    let sem = insucesso_entrega(&InsucessoEntrega {
        motivo: MotivoInsucesso::Outro,
        justificativa: Some("   "),
        ..insucesso(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(sem.campo, "xJustMotivo");
    // 25 a 250 caracteres
    for (j, ok) in [
        ("a".repeat(24), false),
        ("a".repeat(25), true),
        ("a".repeat(250), true),
        ("a".repeat(251), false),
    ] {
        let r = insucesso_entrega(&InsucessoEntrega {
            motivo: MotivoInsucesso::Outro,
            justificativa: Some(&j),
            ..insucesso(&chave, &h)
        });
        assert_eq!(r.is_ok(), ok, "{}", j.len());
    }
}

#[test]
fn insucesso_tentativa_de_1_a_999() {
    let (_, chave) = nfe(14, 2);
    let h = hash_entrega(&chave, IMAGEM);
    for n in [0, 1000] {
        let e = insucesso_entrega(&InsucessoEntrega {
            tentativa: Some(n),
            ..insucesso(&chave, &h)
        })
        .unwrap_err();
        assert_eq!(e.campo, "nTentativa", "{n}");
    }
    let m = insucesso_entrega(&InsucessoEntrega {
        tentativa: Some(999),
        ..insucesso(&chave, &h)
    })
    .unwrap();
    assert!(m.xml.contains("<nTentativa>999</nTentativa>"));
}

#[test]
fn insucesso_as_datas_da_tentativa_e_do_hash() {
    let (_, chave) = nfe(15, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let e = insucesso_entrega(&InsucessoEntrega {
        tentativa_em: hora("2026-10-03T11:00:00-03:00"),
        ..insucesso(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(e.campo, "dhTentativaEntrega");
    assert!(e.mensagem.contains("821"));
    let e = insucesso_entrega(&InsucessoEntrega {
        hash_em: Some(hora("2026-09-15T11:00:00-03:00")),
        ..insucesso(&chave, &h)
    })
    .unwrap_err();
    assert_eq!(e.campo, "dhHashTentativaEntrega");
    assert!(e.mensagem.contains("824"));
    assert_eq!(
        insucesso_entrega(&insucesso(&chave, "curto"))
            .unwrap_err()
            .campo,
        "hashTentativaEntrega"
    );
}

// ------------------------------------------------------------------------------------------------ cancelamentos

#[test]
fn cancelamento_do_comprovante_vai_ao_an_com_tp_autor_e_o_protocolo_do_evento() {
    let (_, chave) = nfe(16, 2);
    let m = cancelamento_entrega(&cancelamento(&chave, TipoEntrega::Comprovante)).unwrap();
    assert_eq!(m.id, format!("ID110131{chave}01"));
    assert!(m.xml.contains("<cOrgao>91</cOrgao>"));
    assert!(m.xml.ends_with(&format!(
        "<detEvento versao=\"1.00\"><descEvento>Cancelamento Comprovante de Entrega da NF-e</descEvento>\
         <cOrgaoAutor>35</cOrgaoAutor><tpAutor>1</tpAutor><verAplic>rustnf 0.42</verAplic>\
         <nProtEvento>{NPROT_EVT}</nProtEvento></detEvento></infEvento></evento>"
    )));
}

#[test]
fn cancelamento_do_insucesso_vai_a_svrs_sem_tp_autor() {
    let (_, chave) = nfe(17, 2);
    let m = cancelamento_entrega(&CancelamentoEntrega {
        seq: 3,
        ..cancelamento(&chave, TipoEntrega::Insucesso)
    })
    .unwrap();
    assert_eq!(m.id, format!("ID110193{chave}03"));
    assert!(m.xml.contains("<cOrgao>92</cOrgao>"));
    assert!(m.xml.ends_with(&format!(
        "<detEvento versao=\"1.00\"><descEvento>Cancelamento Insucesso na Entrega da NF-e</descEvento>\
         <cOrgaoAutor>35</cOrgaoAutor><verAplic>rustnf 0.42</verAplic>\
         <nProtEvento>{NPROT_EVT}</nProtEvento></detEvento></infEvento></evento>"
    )));
}

#[test]
fn cancelamento_protocolo_de_15_ou_17_digitos_e_sequencia_de_1_a_20() {
    let (_, chave) = nfe(18, 2);
    for prot in ["13526000000007", "1352600000000777", "13526000000007a", ""] {
        let e = cancelamento_entrega(&CancelamentoEntrega {
            protocolo_evento: prot,
            ..cancelamento(&chave, TipoEntrega::Comprovante)
        })
        .unwrap_err();
        assert_eq!(e.campo, "nProtEvento", "{prot}");
    }
    assert!(cancelamento_entrega(&CancelamentoEntrega {
        protocolo_evento: "13526000000007777",
        ..cancelamento(&chave, TipoEntrega::Comprovante)
    })
    .is_ok());
    let e = cancelamento_entrega(&CancelamentoEntrega {
        seq: 21,
        ..cancelamento(&chave, TipoEntrega::Insucesso)
    })
    .unwrap_err();
    assert_eq!(e.campo, "nSeqEvento");
}

#[test]
fn tipos_e_autorizadores() {
    assert_eq!(autorizador_entrega("110130"), Some("AN"));
    assert_eq!(autorizador_entrega("110131"), Some("AN"));
    assert_eq!(autorizador_entrega("110192"), Some("SVRS"));
    assert_eq!(autorizador_entrega("110193"), Some("SVRS"));
    assert_eq!(autorizador_entrega("110111"), None);
    assert_eq!(TipoEntrega::Comprovante.codigo_cancelamento(), "110131");
    assert_eq!(TipoEntrega::Insucesso.codigo_cancelamento(), "110193");
    assert_eq!(
        TipoEntrega::de_codigo("110193"),
        Some(TipoEntrega::Insucesso)
    );
}

#[test]
fn ver_aplic_obrigatorio_ate_20() {
    let (_, chave) = nfe(19, 2);
    let h = hash_entrega(&chave, IMAGEM);
    for v in ["", &"v".repeat(21)] {
        let e = comprovante_entrega(&ComprovanteEntrega {
            ver_aplic: v,
            ..comprovante(&chave, &h)
        })
        .unwrap_err();
        assert_eq!(e.campo, "verAplic");
    }
}

// ------------------------------------------------------------------------------------------------ cliente

#[tokio::test]
async fn cliente_comprovante_135_no_ambiente_nacional_guarda_o_proc_evento() {
    let (_, chave) = nfe(20, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let f = Gravador::novo(vec![(
        EVT,
        ok(
            EVT,
            &ret_lote(
                &chave,
                "110130",
                1,
                "135",
                "Evento registrado e vinculado a NF-e",
                NPROT_EVT,
            ),
        ),
    )]);
    let (c, _) = cliente(f.clone());
    // o ambiente e a hora do pedido sao trocados pelos do cliente
    let pedido = ComprovanteEntrega {
        ambiente: rustnf::nfe::vigencias::Ambiente::Producao,
        quando: hora("2030-01-01T00:00:00-03:00"),
        entregue_em: hora("2026-10-03T08:00:00-03:00"),
        ..comprovante(&chave, &h)
    };
    let r = c.comprovar_entrega(&certificado(), &pedido).await.unwrap();
    assert!(r.registrado());
    assert_eq!(r.autorizador, "AN");
    assert_eq!(
        r.frase,
        format!("Comprovante de entrega registrado: protocolo {NPROT_EVT}.")
    );
    let ch = f.chamadas();
    assert_eq!(ch.len(), 1);
    assert_eq!(ch[0].url, URL_AN);
    let enviado = &ch[0].corpo;
    assert!(enviado.contains("<tpAmb>2</tpAmb>"));
    assert!(enviado.contains("<dhEvento>2026-10-03T09:00:00-03:00</dhEvento>"));
    assert!(enviado.contains("<Signature "));
    let lido = ler_proc_evento(r.proc_evento.as_deref().unwrap()).unwrap();
    assert_eq!((lido.tp_evento.as_str(), lido.seq), ("110130", Some(1)));
}

#[tokio::test]
async fn cliente_insucesso_vai_a_svrs_e_o_136_fica_sem_vinculo() {
    let (_, chave) = nfe(21, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let f = Gravador::novo(vec![(
        EVT,
        ok(
            EVT,
            &ret_lote(
                &chave,
                "110192",
                1,
                "136",
                "Evento registrado, mas nao vinculado a NF-e",
                NPROT_EVT,
            ),
        ),
    )]);
    let (c, _) = cliente(f.clone());
    let r = c
        .registrar_insucesso_entrega(&certificado(), &insucesso(&chave, &h))
        .await
        .unwrap();
    assert!(matches!(r.desfecho, DesfechoEvento::SemVinculo { .. }));
    assert_eq!(r.autorizador, "SVRS");
    assert_eq!(f.chamadas()[0].url, URL_SVRS);
    assert!(
        r.frase
            .starts_with("Insucesso na entrega guardado SEM vinculo"),
        "{}",
        r.frase
    );
}

#[tokio::test]
async fn cliente_cancelamentos_vao_cada_um_ao_seu_autorizador() {
    let (_, chave) = nfe(22, 2);
    for (tipo, tp, url) in [
        (TipoEntrega::Comprovante, "110131", URL_AN),
        (TipoEntrega::Insucesso, "110193", URL_SVRS),
    ] {
        let f = Gravador::novo(vec![(
            EVT,
            ok(
                EVT,
                &ret_lote(
                    &chave,
                    tp,
                    1,
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    NPROT_EVT,
                ),
            ),
        )]);
        let (c, _) = cliente(f.clone());
        let r = c
            .cancelar_entrega(&certificado(), &cancelamento(&chave, tipo))
            .await
            .unwrap();
        assert!(r.registrado(), "{tp}");
        assert_eq!(r.tp_evento, tp);
        assert_eq!(f.chamadas()[0].url, url, "{tp}");
    }
}

#[tokio::test]
async fn cliente_825_e_rejeicao_com_o_motivo_da_sefaz() {
    let (_, chave) = nfe(23, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let motivo = "Rejeicao: Nao permitido mais de um Evento deste tipo para a NF-e";
    let f = Gravador::novo(vec![(
        EVT,
        ok(EVT, &ret_lote(&chave, "110130", 2, "825", motivo, "")),
    )]);
    let (c, _) = cliente(f);
    let r = c
        .comprovar_entrega(
            &certificado(),
            &ComprovanteEntrega {
                seq: 2,
                ..comprovante(&chave, &h)
            },
        )
        .await
        .unwrap();
    assert!(matches!(&r.desfecho, DesfechoEvento::Rejeitado { cstat, .. } if cstat == "825"));
    assert!(r.frase.contains(motivo), "{}", r.frase);
}

#[tokio::test]
async fn cliente_sem_resposta_a_consulta_acha_o_comprovante_e_devolve_o_registro() {
    let (_, chave) = nfe(24, 2);
    let h = hash_entrega(&chave, IMAGEM);
    // o detEvento registrado e' o mesmo que foi enviado (as folhas; descEvento nao conta)
    let det = format!(
        "<descEvento>Comprovante de Entrega da NF-e</descEvento><cOrgaoAutor>35</cOrgaoAutor><tpAutor>1</tpAutor>\
         <verAplic>rustnf 0.42</verAplic><dhEntrega>2026-10-03T08:30:00-03:00</dhEntrega><nDoc>123456789</nDoc>\
         <xNome>Maria da Conceicao</xNome><hashComprovante>{h}</hashComprovante>"
    );
    let miolo = format!(
        "{}{}",
        prot_ok(&chave),
        proc_na_consulta_com(&chave, "110130", 1, "135", NPROT_EVT, &det)
    );
    let f = Gravador::novo(vec![
        (EVT, tempo()),
        (
            CON,
            ok(
                CON,
                &ret_sit(&chave, "100", "Autorizado o uso da NF-e", &miolo),
            ),
        ),
    ]);
    let (c, _) = cliente(f.clone());
    let r = c
        .comprovar_entrega(&certificado(), &comprovante(&chave, &h))
        .await
        .unwrap();
    assert!(r.registrado() && r.recuperado, "{:?}", r.desfecho);
    assert_eq!(f.chamadas().len(), 2);
    assert_eq!(f.restantes(), 0);
}

#[tokio::test]
async fn cliente_recusa_certificado_de_outro_cnpj_base_sem_ir_a_rede() {
    let (_, chave) = nfe(25, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let pfx = cert_a1::gerar_teste(
        "52998224725",
        "PESSOA TESTE",
        "teste",
        365,
        true,
        false,
        Utc::now(),
    )
    .unwrap();
    let outro = cert_a1::carregar(&pfx, "teste").unwrap();
    let f = Gravador::novo(vec![]);
    let (c, _) = cliente(f.clone());
    let e = c
        .comprovar_entrega(&outro, &comprovante(&chave, &h))
        .await
        .unwrap_err();
    assert_eq!(e.campo, "certificado");
    let e = c
        .registrar_insucesso_entrega(&outro, &insucesso(&chave, &h))
        .await
        .unwrap_err();
    assert_eq!(e.campo, "certificado");
    let e = c
        .cancelar_entrega(&outro, &cancelamento(&chave, TipoEntrega::Insucesso))
        .await
        .unwrap_err();
    assert_eq!(e.campo, "certificado");
    assert!(f.chamadas().is_empty());
}

// ------------------------------------------------------------------------------------------------ esquema oficial

/// Com `RUSTNF_XSD_SAIDA`, grava o `envEvento` assinado para a conferencia no XSD oficial de cada evento (fora do
/// `cargo test`).
fn gravar(nome: &str, xml: &str) {
    if let Ok(d) = std::env::var("RUSTNF_XSD_SAIDA") {
        std::fs::write(std::path::Path::new(&d).join(format!("{nome}.xml")), xml).unwrap();
    }
}

#[test]
fn os_quatro_assinados_no_envevento_com_e_sem_os_opcionais() {
    let (_, chave) = nfe(26, 2);
    let h = hash_entrega(&chave, IMAGEM);
    let cert = certificado();
    let pos = Some(Posicao {
        latitude: -3.5,
        longitude: -60.123_456,
    });
    let hash_em = Some(hora("2026-10-03T08:31:00-03:00"));
    let montados = [
        (
            "110130_minimo",
            comprovante_entrega(&comprovante(&chave, &h)),
        ),
        (
            "110130_completo",
            comprovante_entrega(&ComprovanteEntrega {
                posicao: pos,
                hash_em,
                nome_recebedor: "José & Conceição",
                ..comprovante(&chave, &h)
            }),
        ),
        ("110192_minimo", insucesso_entrega(&insucesso(&chave, &h))),
        (
            "110192_completo",
            insucesso_entrega(&InsucessoEntrega {
                tentativa: Some(3),
                motivo: MotivoInsucesso::Outro,
                justificativa: Some(JUST_OUTRO),
                posicao: pos,
                hash_em,
                ..insucesso(&chave, &h)
            }),
        ),
        (
            "110131",
            cancelamento_entrega(&cancelamento(&chave, TipoEntrega::Comprovante)),
        ),
        (
            "110193",
            cancelamento_entrega(&cancelamento(&chave, TipoEntrega::Insucesso)),
        ),
    ];
    for (nome, m) in montados {
        let p = m.unwrap().assinar(&cert, "1").unwrap();
        assert!(p.env_evento.contains("<Signature "), "{nome}");
        gravar(nome, &p.env_evento);
    }
}
