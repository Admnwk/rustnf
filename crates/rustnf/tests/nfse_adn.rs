// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A distribuicao da NFS-e pelo ADN, uma chamada (`distribuir`), com transporte de teste: o pedido, cada desfecho (documentos,
//! nenhum documento, rejeicao, certificado, sem resposta) e a leitura dos documentos (papel do titular, evento, Base64
//! simples e duplo, acima do limite, tipos desconhecidos). Cursor, lacunas e espera estao em `nfse_adn_cursor.rs`.

mod nfse_adn_comum;

use base64::Engine as _;
use nfse_adn_comum::*;
use rustnf::nfse::adn::{
    ConteudoAdn, DesfechoAdn, PapelTitular, TipoDocumentoAdn, TipoEventoAdn, ADN_PRODUCAO,
    ADN_RESTRITA,
};
use rustnf::nfse::compactar;
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede};
use serde_json::json;

fn papel_de(d: &rustnf::nfse::adn::DocAdn) -> PapelTitular {
    match &d.conteudo {
        ConteudoAdn::Nfse { papel, .. } => *papel,
        outro => panic!("nao e' NFS-e: {outro:?}"),
    }
}

// ------------------------------------------------------------------------------------------------ o pedido

#[tokio::test]
async fn o_pedido_vai_ao_adn_com_o_documento_do_proprio_certificado() {
    // a producao restrita recusa a consulta sem `cnpjConsulta` (REJEICAO sem codigo) e a aceita com o do certificado
    let (c, f) = cliente(vec![nenhum_e2220(), nenhum_e2220()]);
    c.distribuir(41, true).await;
    c.distribuir(7, false).await;
    assert_eq!(
        f.urls(),
        vec![
            "https://adn.producaorestrita.nfse.gov.br/contribuintes/DFe/41?cnpjConsulta=11222333000181&lote=true",
            "https://adn.producaorestrita.nfse.gov.br/contribuintes/DFe/7?cnpjConsulta=11222333000181&lote=false",
        ]
    );
    // nunca outro documento que nao o do titular, nem os dois parametros juntos (E2244)
    assert!(f
        .urls()
        .iter()
        .all(|u| u.matches("Consulta=").count() == 1 && u.contains("Consulta=11222333000181&")));
}

#[test]
fn a_base_do_adn_segue_o_ambiente_e_a_sobreposicao_passa_pelo_conferidor() {
    let prod = ClienteNfse::com_transporte(certificado(), 1, None, Gravador::novo(vec![])).unwrap();
    assert_eq!(prod.adn, ADN_PRODUCAO);
    let rest = ClienteNfse::com_transporte(certificado(), 2, None, Gravador::novo(vec![])).unwrap();
    assert_eq!(rest.adn, ADN_RESTRITA);
    assert!(ADN_RESTRITA.ends_with("/contribuintes") && ADN_PRODUCAO.ends_with("/contribuintes"));

    let local = rest
        .com_adn("http://127.0.0.1:9000/contribuintes/")
        .unwrap();
    assert_eq!(local.adn, "http://127.0.0.1:9000/contribuintes");
    for ruim in [
        "http://adn.exemplo.gov.br/contribuintes",
        "adn.exemplo.gov.br",
        "https://",
        "ftp://localhost",
    ] {
        let c =
            ClienteNfse::com_transporte(certificado(), 2, None, Gravador::novo(vec![])).unwrap();
        assert!(c.com_adn(ruim).is_err(), "{ruim}");
    }
}

// ------------------------------------------------------------------------------------------------ documentos

#[tokio::test]
async fn duas_nfse_e_um_evento_de_cancelamento_sao_lidos_com_o_papel_do_titular() {
    let (c, _) = cliente(vec![lote(vec![
        item(10, "NFSE", None, &nfse_titular_emitente(10)),
        item(11, "NFSE", None, &nfse_titular_tomador(11)),
        item(12, "EVENTO", Some("CANCELAMENTO"), &evento_cancelamento()),
    ])]);
    let r = c.distribuir(9, true).await;
    assert_eq!(r.desfecho, DesfechoAdn::Localizados, "{}", r.frase);
    assert_eq!(r.http, 200);
    assert_eq!(r.documentos.len(), 3);

    let (a, b, ev) = (&r.documentos[0], &r.documentos[1], &r.documentos[2]);
    assert_eq!((a.nsu, b.nsu, ev.nsu), (10, 11, 12));
    assert_eq!(a.tipo, TipoDocumentoAdn::Nfse);
    assert_eq!(papel_de(a), PapelTitular::Emitente);
    assert_eq!(papel_de(b), PapelTitular::Tomador);
    let ConteudoAdn::Nfse { nota, .. } = &a.conteudo else {
        panic!()
    };
    assert_eq!(nota.numero, "10");
    assert_eq!(nota.emitente_documento, TITULAR);
    assert_eq!(a.gerado_em, "2026-11-28T09:30:00-03:00");
    assert_eq!(a.chave, CHAVE);
    assert!(a.xml.starts_with("<NFSe ") && !a.e_cru());

    assert_eq!(ev.tipo, TipoDocumentoAdn::Evento);
    assert_eq!(ev.tipo_evento, Some(TipoEventoAdn::Cancelamento));
    assert_eq!(ev.codigo_evento.as_deref(), Some("101101"));
    let ConteudoAdn::Evento(e) = &ev.conteudo else {
        panic!("{:?}", ev.conteudo)
    };
    assert_eq!(e.tipo, "101101");
    assert_eq!(e.chave, CHAVE);
    assert!(r.crus().is_empty());
}

#[tokio::test]
async fn o_titular_intermediario_e_o_de_terceiros() {
    let (c, _) = cliente(vec![lote(vec![
        item(1, "NFSE", None, &nfse_titular_intermediario(1)),
        item(2, "NFSE", None, &nfse_de_terceiros(2)),
    ])]);
    let r = c.distribuir(0, true).await;
    assert_eq!(papel_de(&r.documentos[0]), PapelTitular::Intermediario);
    assert_eq!(papel_de(&r.documentos[1]), PapelTitular::Outro);
}

#[tokio::test]
async fn base64_simples_e_duplo_abrem_igual() {
    let xml = nfse_titular_emitente(5);
    let duplo = base64::engine::general_purpose::STANDARD.encode(compactar(&xml));
    let (c, _) = cliente(vec![lote(vec![
        item_com_arquivo(5, "NFSE", None, &compactar(&xml)),
        item_com_arquivo(6, "NFSE", None, &duplo),
    ])]);
    let r = c.distribuir(4, true).await;
    for d in &r.documentos {
        assert_eq!(d.xml, xml, "NSU {}", d.nsu);
        assert_eq!(papel_de(d), PapelTitular::Emitente);
        assert!(d.arquivo_original.is_none());
    }
}

#[tokio::test]
async fn gzip_acima_do_limite_volta_cru_com_o_texto_original() {
    // 21 MiB de um byte so': comprime para poucos KiB e passa do teto de 20 MiB na saida
    let enorme = "a".repeat(21 * 1024 * 1024);
    let arquivo = compactar(&enorme);
    assert!(arquivo.len() < 200_000);
    let (c, _) = cliente(vec![lote(vec![
        item_com_arquivo(3, "NFSE", None, &arquivo),
        nota(4),
    ])]);
    let r = c.distribuir(2, true).await;
    assert_eq!(r.documentos.len(), 2);
    let d = &r.documentos[0];
    assert!(d.e_cru() && d.xml.is_empty());
    assert_eq!(d.arquivo_original.as_deref(), Some(arquivo.as_str()));
    let ConteudoAdn::Cru { motivo } = &d.conteudo else {
        panic!()
    };
    assert!(motivo.contains("passa de"), "{motivo}");
    assert_eq!(r.crus(), vec![3]);
    // o vizinho abre normalmente
    assert!(!r.documentos[1].e_cru());
}

#[tokio::test]
async fn documento_que_nao_abre_ou_nao_le_volta_cru_sem_descartar() {
    let (c, _) = cliente(vec![lote(vec![
        item_com_arquivo(1, "NFSE", None, "isto nao e base64 !!"),
        item(2, "NFSE", None, "<outra coisa/>"),
        item(3, "EVENTO", Some("CANCELAMENTO"), "<NFSe/>"),
        item_com_arquivo(4, "NFSE", None, ""),
    ])]);
    let r = c.distribuir(0, true).await;
    assert_eq!(r.documentos.len(), 4);
    assert!(r.documentos.iter().all(|d| d.e_cru()));
    assert_eq!(r.crus(), vec![1, 2, 3, 4]);
    // o que abriu mas nao leu guarda o XML inteiro
    assert_eq!(r.documentos[1].xml, "<outra coisa/>");
    assert!(r.documentos[1].arquivo_original.is_none());
    // o que nao abriu guarda o texto como veio
    assert_eq!(
        r.documentos[0].arquivo_original.as_deref(),
        Some("isto nao e base64 !!")
    );
}

#[tokio::test]
async fn tipo_documento_e_tipo_evento_desconhecidos_nao_derrubam_o_lote() {
    let (c, _) = cliente(vec![lote(vec![
        item(1, "DPS", None, "<DPS/>"),
        item(2, "TIPO_DO_FUTURO", None, "<x/>"),
        item(
            3,
            "EVENTO",
            Some("EVENTO_DO_FUTURO"),
            &evento_cancelamento(),
        ),
        item(
            4,
            "EVENTO",
            Some("CONFIRMACAO_TOMADOR"),
            &evento_cancelamento(),
        ),
        item(5, "NENHUM", None, "<x/>"),
    ])]);
    let r = c.distribuir(0, true).await;
    assert_eq!(r.desfecho, DesfechoAdn::Localizados);
    assert_eq!(r.documentos[0].tipo, TipoDocumentoAdn::Dps);
    assert_eq!(r.documentos[0].conteudo, ConteudoAdn::Outro);
    assert_eq!(r.documentos[0].xml, "<DPS/>");
    assert_eq!(
        r.documentos[1].tipo,
        TipoDocumentoAdn::Outro("TIPO_DO_FUTURO".into())
    );
    assert_eq!(r.documentos[1].conteudo, ConteudoAdn::Outro);
    assert_eq!(
        r.documentos[2].tipo_evento,
        Some(TipoEventoAdn::Outro("EVENTO_DO_FUTURO".into()))
    );
    assert_eq!(
        r.documentos[3].tipo_evento,
        Some(TipoEventoAdn::ConfirmacaoTomador)
    );
    assert_eq!(r.documentos[4].tipo, TipoDocumentoAdn::Nenhum);
}

// ------------------------------------------------------------------------------------------------ desfechos

#[tokio::test]
async fn nenhum_documento_e2220_e2215_e2230_e_o_status_sem_codigo() {
    let casos = [
        (nenhum_e2220(), "E2220", 404),
        (recusa(404, "E2215", "Nenhum documento"), "E2215", 404),
        (
            recusa(404, "E2230", "Nenhum documento com o NSU"),
            "E2230",
            404,
        ),
        (
            Resp::json(
                404,
                json!({"StatusProcessamento": "NENHUM_DOCUMENTO_LOCALIZADO", "LoteDFe": null}),
            ),
            "",
            404,
        ),
        (
            Resp::json(
                200,
                json!({"StatusProcessamento": "NENHUM_DOCUMENTO_LOCALIZADO"}),
            ),
            "",
            200,
        ),
    ];
    for (resp, codigo, http) in casos {
        let (c, _) = cliente(vec![resp]);
        let r = c.distribuir(5, true).await;
        assert_eq!(
            r.desfecho,
            DesfechoAdn::NenhumDocumento {
                codigo: codigo.into()
            },
            "{codigo}"
        );
        assert_eq!(r.http, http);
        assert!(r.ok() && r.documentos.is_empty());
    }
}

#[tokio::test]
async fn rejeicao_400_e2245_e_certificado_e2212_dito_como_tal() {
    let (c, _) = cliente(vec![
        recusa(
            400,
            "E2245",
            "Nao ha procuracao da inscricao A para a inscricao B.",
        ),
        recusa(
            400,
            "E2212",
            "Certificado de transmissao - erro na cadeia de certificacao.",
        ),
        recusa(400, "E999", "Falha nao tratada. Identificador 123."),
    ]);
    let r = c.distribuir(0, true).await;
    let DesfechoAdn::Rejeitada { codigo, motivo } = &r.desfecho else {
        panic!("{:?}", r.desfecho)
    };
    assert_eq!(codigo, "E2245");
    assert!(motivo.contains("procuracao"), "{motivo}");
    assert_eq!(r.erros.len(), 1);
    assert!(!r.ok());

    let r = c.distribuir(0, true).await;
    let DesfechoAdn::Certificado { codigo, .. } = &r.desfecho else {
        panic!("{:?}", r.desfecho)
    };
    assert_eq!(codigo, "E2212");
    assert!(r.frase.contains("certificado"), "{}", r.frase);

    let r = c.distribuir(0, true).await;
    assert!(matches!(r.desfecho, DesfechoAdn::Rejeitada { ref codigo, .. } if codigo == "E999"));
}

#[tokio::test]
async fn tipo_consulta_e_alertas_da_resposta_voltam() {
    let (c, _) = cliente(vec![Resp::json(
        200,
        json!({
            "StatusProcessamento": "DOCUMENTOS_LOCALIZADOS",
            "TipoConsulta": "InscricaoCertificado",
            "LoteDFe": [item(1, "DPS", None, "<DPS/>")],
            "Alertas": [{"Codigo": "A1", "Descricao": "aviso"}],
        }),
    )]);
    let r = c.distribuir(0, true).await;
    assert_eq!(r.tipo_consulta, "InscricaoCertificado");
    assert_eq!(r.alertas.len(), 1);
}

#[tokio::test]
async fn sem_resposta_que_sirva_e_indisponivel() {
    let (c, _) = cliente(vec![
        // HTML de proxy, em 200 e em 404 (404 sem o esquema nao e' "nenhum documento")
        Resp::texto(200, "<html><body>Bad gateway</body></html>"),
        Resp::texto(404, "<html><body>Not found</body></html>"),
        // 5xx e 429, mesmo com corpo no esquema
        recusa(503, "E999", "indisponivel"),
        recusa(429, "E999", "muitas requisicoes"),
        Resp::R(500, Vec::new()),
        // rede
        Resp::F(FalhaRede::Tempo),
        // corpo JSON que nao e' o esquema
        Resp::json(200, json!({"qualquer": "coisa"})),
        Resp::json(200, json!([1, 2])),
        // status sem lote, lote vazio, item sem NSU, status novo
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS"}),
        ),
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS", "LoteDFe": []}),
        ),
        lote(vec![json!({"ChaveAcesso": CHAVE, "TipoDocumento": "NFSE"})]),
        Resp::json(200, json!({"StatusProcessamento": "STATUS_DO_FUTURO"})),
    ]);
    for i in 0..12 {
        let r = c.distribuir(5, true).await;
        assert_eq!(
            r.desfecho,
            DesfechoAdn::Indisponivel,
            "caso {i}: {}",
            r.frase
        );
        assert!(r.documentos.is_empty() && !r.ok());
    }
}

#[tokio::test]
async fn a_rede_que_falhou_deixa_o_motivo_no_detalhe_sem_url() {
    let (c, _) = cliente(vec![Resp::F(FalhaRede::Rede("reset".into()))]);
    let r = c.distribuir(5, true).await;
    assert_eq!(r.desfecho, DesfechoAdn::Indisponivel);
    assert!(r.detalhe.contains("reset"));
    assert!(!r.frase.contains("http"), "{}", r.frase);
}

// ------------------------------------------------------------------------------------------------ primeiro NSU da data

#[tokio::test]
async fn primeiro_nsu_da_data_vai_sem_parametro_de_consulta_e_le_cada_desfecho() {
    let dia = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let (c, f) = cliente(vec![
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS", "PrimeiroNSU": 123456, "Alertas": [], "Erros": []}),
        ),
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS", "PrimeiroNSU": "77"}),
        ),
        Resp::json(
            404,
            json!({"StatusProcessamento": "NENHUM_DOCUMENTO_LOCALIZADO", "Alertas": [], "Erros": []}),
        ),
        recusa(400, "E2210", "Certificado de transmissao invalido."),
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS"}),
        ),
        Resp::json(
            200,
            json!({"StatusProcessamento": "DOCUMENTOS_LOCALIZADOS", "PrimeiroNSU": 0}),
        ),
        Resp::texto(502, "<html>proxy</html>"),
    ]);
    let r = c.primeiro_nsu(dia).await;
    assert_eq!(r.nsu, Some(123_456));
    assert_eq!(r.resultado.desfecho, DesfechoAdn::Localizados);
    assert!(
        r.resultado.frase.contains("01/12/2026"),
        "{}",
        r.resultado.frase
    );
    assert!(r.resultado.documentos.is_empty());
    assert_eq!(
        f.urls(),
        vec!["https://adn.producaorestrita.nfse.gov.br/contribuintes/DFe/PrimeiroNSU/2026-12-01"],
        "a rota nao tem cnpjConsulta: o titular e' o do certificado"
    );
    assert_eq!(c.primeiro_nsu(dia).await.nsu, Some(77));

    let r = c.primeiro_nsu(dia).await;
    assert_eq!(r.nsu, None);
    assert_eq!(
        r.resultado.desfecho,
        DesfechoAdn::NenhumDocumento {
            codigo: String::new()
        }
    );
    assert!(
        r.resultado.frase.contains("outro dia"),
        "{}",
        r.resultado.frase
    );

    let r = c.primeiro_nsu(dia).await;
    assert!(matches!(
        r.resultado.desfecho,
        DesfechoAdn::Certificado { .. }
    ));
    assert_eq!(r.nsu, None);
    // sem o PrimeiroNSU, NSU zero ou proxy: nada a concluir, e nenhum NSU inventado
    for _ in 0..3 {
        let r = c.primeiro_nsu(dia).await;
        assert_eq!(r.resultado.desfecho, DesfechoAdn::Indisponivel);
        assert_eq!(r.nsu, None);
    }
}
