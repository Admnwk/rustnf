// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As notas emitidas para a API e o MCP: a pagina que diz o que falta, o documento mascarado, o mes, o pacote e os pulados.

use rustnf::chave_dfe::{self, Montar};
use rustnf::nfe::vigencias::Ambiente;

use super::*;
use crate::notas::nfe::Registro as RegistroNfe;
use crate::notas::Registro;
use crate::testes_comuns::PastaTemporaria;

fn chave_nfse(n: u64) -> String {
    chave_dfe::montar_nfse(3_550_308, "11222333000181", n, "2611", Some(1), 2).unwrap()
}

/// Guarda a NFS-e `n`, com o `tpAmb` dado, processada no dia `dia` de novembro.
fn nfse(raiz: &Path, n: u64, dia: u8, tp_amb: u8) {
    let xml = format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{}\">\
         <nNFSe>{n}</nNFSe><dhProc>2026-11-{dia:02}T09:00:00-03:00</dhProc><cStat>100</cStat><ambGer>2</ambGer>\
         <valores><vLiq>100.00</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"DPS1\"><tpAmb>{tp_amb}</tpAmb>\
         <serie>1</serie><nDPS>{n}</nDPS><dCompet>2026-11-{dia:02}</dCompet>\
         <toma><CPF>52998224725</CPF><xNome>Cliente {n}</xNome></toma>\
         <valores><vServPrest><vServ>100.00</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>",
        chave_nfse(n)
    );
    let registro = Registro::da_nfse(&rustnf::nfse::leitura::ler_nfse(&xml).unwrap());
    Notas::abrir(raiz)
        .unwrap()
        .guardar(&registro, &xml)
        .unwrap();
}

fn nfe(raiz: &Path, numero: u64, ambiente: &str) -> String {
    let chave = chave_dfe::montar(&Montar {
        cuf: 35,
        aamm: "2611",
        emitente: "11222333000181",
        modelo: 55,
        serie: 1,
        numero,
        tp_emis: 1,
        codigo: Some(40_312_000 + numero),
    })
    .unwrap();
    let notas = NotasNfe::abrir(raiz).unwrap();
    let r = RegistroNfe {
        chave: chave.clone(),
        serie: "1".into(),
        numero: numero.to_string(),
        emissao: "2026-11-03T10:00:00-03:00".into(),
        valor: "150.00".into(),
        ambiente: ambiente.into(),
        destinatario_documento: "11222333000181".into(),
        ..RegistroNfe::default()
    };
    notas.guardar_pendente(&r, "<NFe>assinada</NFe>").unwrap();
    notas
        .concluir(
            &chave,
            nfe::Situacao::Autorizada,
            Some("<nfeProc>nota</nfeProc>"),
            "135260000000001",
            "100",
        )
        .unwrap();
    chave
}

fn pedido(v: Value) -> PedidoLista {
    serde_json::from_value(v).unwrap()
}

fn novembro() -> PedidoMes {
    PedidoMes {
        mes: Some("2026-11".into()),
        por: None,
    }
}

const PRODUCAO: EmTeste = EmTeste {
    nfse: false,
    nfe: false,
    nfce: false,
};

#[test]
fn a_pagina_diz_quantas_o_filtro_achou_e_quantas_faltam() {
    let p = PastaTemporaria::nova("emitidas-pagina");
    for n in 1..=5 {
        nfse(p.caminho(), n, u8::try_from(n).unwrap(), 1);
    }
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfse", "limite": 2}))).unwrap();
    assert_eq!((&v["total"], &v["faltam"]), (&json!(5), &json!(3)));
    assert_eq!(v["notas"][0]["numero"], "5", "a mais recente vem primeiro");
    let v = listar(
        p.caminho(),
        &pedido(json!({"modelo": "nfse", "limite": 2, "pular": 4})),
    )
    .unwrap();
    assert_eq!((&v["total"], &v["faltam"]), (&json!(5), &json!(0)));
    assert_eq!(v["notas"].as_array().unwrap().len(), 1);
    // pular alem do fim nao estoura
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfse", "pular": 99}))).unwrap();
    assert_eq!((&v["total"], &v["faltam"]), (&json!(5), &json!(0)));
    assert!(v["notas"].as_array().unwrap().is_empty());
}

/// A nota emitida entre duas paginas nao repete nenhuma quando se pede `depois_de`.
#[test]
fn a_pagina_depois_de_uma_nota_nao_repete_quando_sai_outra() {
    let p = PastaTemporaria::nova("emitidas-depois-de");
    for n in 1..=4 {
        nfse(p.caminho(), n, u8::try_from(n).unwrap(), 1);
    }
    let numeros = |v: &Value| -> Vec<String> {
        let notas = v["notas"].as_array().unwrap();
        (notas
            .iter()
            .map(|n| n["numero"].as_str().unwrap().to_string()))
        .collect()
    };
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfse", "limite": 2}))).unwrap();
    assert_eq!(numeros(&v), ["4", "3"]);
    let ultima = v["notas"][1]["chave"].clone();
    nfse(p.caminho(), 5, 5, 1);
    let v = listar(
        p.caminho(),
        &pedido(json!({"modelo": "nfse", "limite": 2, "depois_de": ultima})),
    )
    .unwrap();
    assert_eq!(numeros(&v), ["2", "1"]);
    assert_eq!((&v["pular"], &v["faltam"]), (&json!(3), &json!(0)));
    for torto in [
        json!({"modelo": "nfse", "depois_de": "nao-esta-aqui"}),
        json!({"modelo": "nfse", "depois_de": ultima, "pular": 1}),
    ] {
        assert!(listar(p.caminho(), &pedido(torto)).is_err());
    }
}

#[test]
fn o_documento_do_cliente_sai_mascarado_e_a_nota_diz_o_ambiente() {
    let p = PastaTemporaria::nova("emitidas-mascara");
    nfse(p.caminho(), 1, 1, 1);
    nfse(p.caminho(), 2, 2, 2);
    nfe(p.caminho(), 1, "producao");
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfse"}))).unwrap();
    assert_eq!(v["notas"][0]["ambiente"], "teste");
    assert_eq!(v["notas"][1]["ambiente"], "producao");
    assert!(!v.to_string().contains("52998224725"), "{v}");
    assert_eq!(v["notas"][0]["tomador_documento"], "529.***.***-25");
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfe"}))).unwrap();
    assert_eq!(
        v["notas"][0]["destinatario_documento"],
        "11.***.***/****-81"
    );
    // a busca acha pelo documento inteiro, que so' quem pergunta conhece
    let v = listar(
        p.caminho(),
        &pedido(json!({"modelo": "nfse", "busca": "529.982.247-25"})),
    )
    .unwrap();
    assert_eq!(v["total"], 2);
}

#[test]
fn filtro_que_nao_serve_e_recusado_em_palavras() {
    let p = PastaTemporaria::nova("emitidas-recusa");
    for (corpo, parte) in [
        (json!({}), "modelo"),
        (json!({"modelo": "nfs"}), "modelo"),
        (
            json!({"modelo": "nfse", "situacao": "denegada"}),
            "situacao",
        ),
        (
            json!({"modelo": "nfe", "situacao": "substituida"}),
            "situacao",
        ),
        (json!({"modelo": "nfe", "de": "11/2026"}), "AAAA-MM-DD"),
        (json!({"modelo": "nfse", "limite": 0}), "limite"),
        (json!({"modelo": "nfse", "limite": 1001}), "limite"),
        (
            json!({"modelo": "nfe", "situacao": "inutilizada", "busca": "Maria"}),
            "faixas",
        ),
    ] {
        let e = listar(p.caminho(), &pedido(corpo.clone())).unwrap_err();
        assert!(matches!(e, Erro::Entrada(_)), "{corpo}: {e:?}");
        assert!(e.to_string().contains(parte), "{corpo}: {e}");
    }
    for (mes, por) in [
        ("2026-13", None),
        ("11/2026", None),
        ("2026-11", Some("caixa")),
    ] {
        let ped = PedidoMes {
            mes: Some(mes.into()),
            por: por.map(Into::into),
        };
        assert!(matches!(
            totais(p.caminho(), &ped, PRODUCAO),
            Err(Erro::Entrada(_))
        ));
    }
}

#[test]
fn os_totais_e_o_pacote_deixam_a_nota_de_teste_fora() {
    let p = PastaTemporaria::nova("emitidas-mes");
    nfse(p.caminho(), 1, 1, 1);
    nfse(p.caminho(), 2, 2, 2);
    nfe(p.caminho(), 1, "producao");
    let v = totais(p.caminho(), &novembro(), PRODUCAO).unwrap();
    assert_eq!(v["total"]["valor_autorizado"], "250.00");
    assert_eq!(v["homologacao_fora"], 1);

    let (nome, pacote) = pacote(p.caminho(), &novembro(), PRODUCAO).unwrap();
    assert_eq!(nome, "notas-2026-11.zip");
    assert_eq!(pacote.bytes.get(..2), Some(b"PK".as_slice()));
    assert!(
        !p.caminho().join(PASTA_DOS_PACOTES).exists(),
        "so' na memoria"
    );

    let v = guardar_pacote(p.caminho(), &novembro(), PRODUCAO).unwrap();
    let gravado = std::fs::read(v["caminho"].as_str().unwrap()).unwrap();
    assert_eq!(gravado, pacote.bytes);
    assert_eq!(v["totais"]["total"]["valor_autorizado"], "250.00");
    assert_eq!(v["avisos"].as_array().unwrap().len(), 1, "{v}");
}

#[test]
fn mes_sem_nota_nao_tem_pacote_nem_arquivo() {
    let p = PastaTemporaria::nova("emitidas-vazio");
    nfse(p.caminho(), 1, 1, 2);
    let e = guardar_pacote(p.caminho(), &novembro(), PRODUCAO).unwrap_err();
    assert!(matches!(e, Erro::NaoEncontrada(_)), "{e:?}");
    assert!(e.to_string().contains("1 de homologacao"), "{e}");
    assert!(!p.caminho().join(PASTA_DOS_PACOTES).exists());
}

#[test]
fn os_numeros_pulados_vem_em_faixas_e_so_na_serie_e_no_ambiente_da_configuracao() {
    let p = PastaTemporaria::nova("emitidas-numeros");
    for n in [1, 2, 6, 8] {
        nfe(p.caminho(), n, "producao");
    }
    nfse(p.caminho(), 7, 1, 1);
    let mut c = Config::default();
    c.nfe.ambiente = "producao".into();
    let v = numeros(
        p.caminho(),
        &PedidoNumeros::default(),
        &Emitente::default(),
        &c,
        &c.como_nfce(),
    )
    .unwrap();
    assert_eq!(v["nfse"], json!({"serie": "1", "proximo": 8}));
    assert_eq!(v["nfe"]["proximo"], 9);
    assert_eq!(v["nfe"]["pulados"], 4);
    assert_eq!(
        v["nfe"]["faixas_puladas"],
        json!([{"de": 3, "ate": 5}, {"de": 7, "ate": 7}])
    );
    assert_eq!(v["nfce"]["proximo"], 1);
    // em homologacao a serie e' outra contagem
    let v = numeros(
        p.caminho(),
        &PedidoNumeros {
            modelo: Some("nfe".into()),
            serie: None,
        },
        &Emitente::default(),
        &Config::default(),
        &Config::default(),
    )
    .unwrap();
    assert_eq!(v["nfe"]["proximo"], 1);
    assert!(v.get("nfse").is_none() && v.get("nfce").is_none());
    // nada foi reservado
    let notas = NotasNfe::abrir(p.caminho()).unwrap();
    assert_eq!(notas.proximo_numero(Ambiente::Producao, "1").unwrap(), 9);
}

/// "Nenhuma nota" com uma DPS sem resposta esconderia a nota que pode ter saido.
#[test]
fn o_mes_vazio_diz_a_nota_que_pode_ter_saido() {
    let p = PastaTemporaria::nova("emitidas-vazio-em-duvida");
    Notas::abrir(p.caminho())
        .unwrap()
        .anotar_sem_resposta(&crate::notas::SemResposta {
            serie: "1".into(),
            numero: 90,
            ambiente: 1,
            enviada_em: 1_794_747_600, // 15/11/2026, 10h em Brasilia
            ..crate::notas::SemResposta::default()
        })
        .unwrap();
    let e = pacote(p.caminho(), &novembro(), PRODUCAO).unwrap_err();
    assert!(matches!(e, Erro::NaoEncontrada(_)), "{e:?}");
    assert!(e.to_string().contains("sem resposta da Sefin"), "{e}");
}

/// A anotacao que nao diz o ambiente entra na conta do mes como de producao: a lista nao pode chama-la de teste.
#[test]
fn a_nota_sem_resposta_diz_o_ambiente_so_quando_sabe() {
    let p = PastaTemporaria::nova("emitidas-sem-resposta-ambiente");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for (numero, ambiente) in [(1, 1), (2, 2), (3, 0)] {
        notas
            .anotar_sem_resposta(&crate::notas::SemResposta {
                serie: "1".into(),
                numero,
                ambiente,
                enviada_em: 1_794_747_600,
                ..crate::notas::SemResposta::default()
            })
            .unwrap();
    }
    let v = listar(p.caminho(), &pedido(json!({"modelo": "nfse"}))).unwrap();
    let ditos: Vec<_> = (v["sem_resposta"].as_array().unwrap().iter())
        .map(|s| &s["ambiente"])
        .collect();
    assert_eq!(ditos, [&json!("producao"), &json!("teste"), &Value::Null]);
}

/// A faixa inutilizada nao tem chave: `depois_de` nela dizia "esta nota nao esta (mais) nesta lista".
#[test]
fn a_pagina_das_faixas_manda_usar_pular() {
    let p = PastaTemporaria::nova("emitidas-faixas-depois-de");
    for modelo in ["nfe", "nfce"] {
        let p_de = pedido(json!({"modelo": modelo, "situacao": "inutilizada", "depois_de": "x"}));
        let e = listar(p.caminho(), &p_de).unwrap_err();
        assert!(e.mensagem().contains("use pular"), "{e:?}");
        let p_pular = pedido(json!({"modelo": modelo, "situacao": "inutilizada", "pular": 1}));
        assert!(listar(p.caminho(), &p_pular).is_ok());
    }
}
