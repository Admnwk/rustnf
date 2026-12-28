// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cliente da Sefin Nacional com transporte de teste: autorizada, rejeitada, resposta perdida com nota emitida ->
//! recuperada, sem nota -> mesmo XML, E0014, E1206/E1217 (transitorias), HTML de proxy, ambiente trocado, eventos e
//! Testar.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use rustnf::assinatura::cert_a1::{self, Certificado};
use rustnf::assinatura::xmldsig::{self, Algoritmo};
use rustnf::chave_dfe;
use rustnf::nfse::eventos::{self, DadosEvento};
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Status, Transporte};
use rustnf::nfse::{compactar, descompactar, Dps};
use serde_json::{json, Value};

const ID: &str = "DPS355030821122233300018100001000000000000042";

fn chave() -> String {
    chave_dfe::montar_nfse(3550308, "11222333000181", 42, "2610", Some(1), 2).unwrap()
}

fn casos() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/casos/nfse_nacional.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn dps() -> Dps {
    serde_json::from_value(casos()["dps"][0]["entrada"].clone()).unwrap()
}

/// O A1 de teste: vale de 2026 a 2036, cobrindo os relogios fixos daqui e o real (o cliente confere a validade).
fn a1() -> Certificado {
    let pfx = cert_a1::gerar_teste(
        "11222333000181",
        "OFICINA TESTE",
        "teste",
        3650,
        true,
        false,
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
    )
    .unwrap();
    cert_a1::carregar(&pfx, "teste").unwrap()
}

fn nfse_xml(ch: &str) -> String {
    format!("<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{ch}\"><nNFSe>77</nNFSe>\
             <cStat>100</cStat><dhProc>2026-11-25T10:00:00-03:00</dhProc><ambGer>2</ambGer><valores><vLiq>150.00</vLiq></valores><DPS versao=\"1.01\">\
             <infDPS Id=\"{ID}\"><tpAmb>2</tpAmb><serie>1</serie><nDPS>42</nDPS></infDPS></DPS></infNFSe></NFSe>")
}

#[derive(Clone)]
enum Resp {
    R(u16, Vec<u8>),
    F(FalhaRede),
    /// O evento de sequencia `n` que carrega o pedido enviado por ultimo, como o SEFIN o devolve.
    Eco(u32),
}

/// O XML de um evento registrado (`<evento>` com o pedRegEvento dentro).
fn evento_xml(ch: &str, tipo: &str, seq: u32, dh_evento: &str) -> String {
    format!(
        "<evento xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infEvento Id=\"EVT{ch}{tipo}\">\
         <nSeqEvento>{seq}</nSeqEvento><dhProc>2026-11-25T10:00:05-03:00</dhProc>\
         <pedRegEvento versao=\"1.01\"><infPedReg Id=\"PRE{ch}{tipo}\"><tpAmb>2</tpAmb>\
         <dhEvento>{dh_evento}</dhEvento><CNPJAutor>11222333000181</CNPJAutor><chNFSe>{ch}</chNFSe>\
         <e{tipo}><xDesc>evento</xDesc></e{tipo}></infPedReg></pedRegEvento></infEvento></evento>"
    )
}

fn evento_resp(ch: &str, tipo: &str, seq: u32, dh_evento: &str) -> Resp {
    j(
        200,
        json!({"eventoXmlGZipB64": compactar(&evento_xml(ch, tipo, seq, dh_evento))}),
    )
}

fn j(st: u16, v: Value) -> Resp {
    Resp::R(st, v.to_string().into_bytes())
}

type Roteiro = Vec<(&'static str, String, Resp)>;
type Pedidos = Vec<(String, String, Option<Value>)>;

#[derive(Clone, Default)]
struct Gravador {
    roteiro: Arc<Mutex<Roteiro>>,
    pedidos: Arc<Mutex<Pedidos>>,
}

impl Gravador {
    fn novo(r: Vec<(&'static str, String, Resp)>) -> Self {
        Gravador {
            roteiro: Arc::new(Mutex::new(r)),
            ..Default::default()
        }
    }
    fn pedidos(&self) -> Vec<(String, String, Option<Value>)> {
        self.pedidos.lock().unwrap().clone()
    }

    /// A resposta de consulta do evento de sequencia `seq` que carrega o ultimo pedido assinado enviado.
    fn eco(&self, seq: u32) -> Vec<u8> {
        let enviados = self.pedidos();
        let corpo = enviados
            .iter()
            .rev()
            .find_map(|(_, _, c)| c.as_ref()?["pedidoRegistroEventoXmlGZipB64"].as_str())
            .unwrap();
        let pedido = descompactar(corpo).unwrap();
        let interno = pedido.split_once("?>").unwrap().1;
        let xml = format!(
            "<evento xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infEvento Id=\"EVT\">\
             <nSeqEvento>{seq}</nSeqEvento><dhProc>2026-11-25T10:00:05-03:00</dhProc>{interno}</infEvento></evento>"
        );
        json!({"eventoXmlGZipB64": compactar(&xml)})
            .to_string()
            .into_bytes()
    }
}

#[async_trait]
impl Transporte for Gravador {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        self.pedidos.lock().unwrap().push((
            metodo.into(),
            url.into(),
            corpo.map(|c| serde_json::from_slice(&c).unwrap()),
        ));
        let mut r = self.roteiro.lock().unwrap();
        if let Some(i) = r
            .iter()
            .position(|(m, s, _)| *m == metodo && url.contains(s.as_str()))
        {
            return match r.remove(i).2 {
                Resp::R(st, b) => Ok((st, b)),
                Resp::F(f) => Err(f),
                Resp::Eco(seq) => Ok((200, self.eco(seq))),
            };
        }
        Ok((404, nao_ha(url).to_string().into_bytes()))
    }
}

/// O 404 da Sefin real para o que nao existe (medido na producao restrita em 26/12/2026, SefinNacional_1.8.0): cada rota
/// tem a sua forma, e nenhuma segue o contrato inteiro.
fn nao_ha(url: &str) -> Value {
    if url.contains("/eventos/") {
        json!({"tipoAmbiente": 2, "versaoAplicativo": "SefinNacional_1.8.0", "dataHoraProcessamento": "2026-12-26T10:00:00-03:00"})
    } else if url.contains("/dps/") {
        json!({"tipoAmbiente": 0, "dataHoraProcessamento": "2026-12-26T10:00:00-03:00",
               "erro": {"codigo": "E2404", "descricao": "Não foi gerada uma NFS-e com o identificador de DPS informado"}})
    } else {
        json!({"tipoAmbiente": 2, "versaoAplicativo": "SefinNacional_1.8.0",
               "erro": {"codigo": "E2401", "descricao": "Chave de acesso não encontrada."}})
    }
}

fn cli(r: Vec<(&'static str, String, Resp)>) -> (ClienteNfse<Gravador>, Gravador) {
    let f = Gravador::novo(r);
    (
        ClienteNfse::com_transporte(a1(), 2, None, f.clone()).unwrap(),
        f,
    )
}

fn ok_nfse(ch: &str) -> Resp {
    j(
        201,
        json!({"chaveAcesso": ch, "idDps": ID, "nfseXmlGZipB64": compactar(&nfse_xml(ch))}),
    )
}

/// A1 vencido, ou que ainda nao comecou a valer, nao assina a DPS: a emissao recusa sem ir a Sefin, com a frase do
/// que fazer. O reenvio do XML ja' assinado (pendente) segue, porque a Sefin pode ter a nota.
#[tokio::test]
async fn a1_fora_da_validade_nao_assina_a_dps_e_nada_sai() {
    fn depois_do_fim() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2040, 1, 1, 12, 0, 0).unwrap()
    }
    fn antes_do_inicio() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 1, 12, 0, 0).unwrap()
    }
    type Relogio = fn() -> chrono::DateTime<Utc>;
    let relogios: [(Relogio, &str); 2] = [
        (depois_do_fim, "esta vencido"),
        (antes_do_inicio, "ainda nao comecou a valer"),
    ];
    for (relogio, frase) in relogios {
        let (mut c, f) = cli(vec![]);
        c.relogio = relogio;
        let r = c.emitir(&dps()).await;
        assert!(
            r.status == Status::Erro && r.frase.contains(frase) && !r.pode_reenviar(),
            "{}",
            r.frase
        );
        assert!(f.pedidos().is_empty());
    }
    // o XML assinado com o A1 valendo sai de novo mesmo com o relogio depois do fim
    let (c, _) = cli(vec![]);
    let (assinado, _) = c.preparar_dps(&dps()).unwrap();
    let (mut c, f) = cli(vec![("POST", "/nfse".into(), ok_nfse(&chave()))]);
    c.relogio = depois_do_fim;
    c.reenviar(&assinado).await;
    assert_eq!(f.pedidos().len(), 1);
}

/// O pedido de evento segue a mesma regra: com o A1 fora da validade nada e' assinado nem enviado, a recusa e' local (sem
/// HTTP e sem detalhe de rede) e a frase lembra do pedido igual que tenha ficado sem resposta.
#[tokio::test]
async fn a1_fora_da_validade_nao_assina_o_evento_e_nada_sai() {
    fn depois_do_fim() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2040, 1, 1, 12, 0, 0).unwrap()
    }
    fn antes_do_inicio() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 1, 1, 12, 0, 0).unwrap()
    }
    type Relogio = fn() -> chrono::DateTime<Utc>;
    let relogios: [(Relogio, &str); 2] = [
        (depois_do_fim, "esta vencido"),
        (antes_do_inicio, "ainda nao comecou a valer"),
    ];
    let ch = chave();
    for (relogio, frase) in relogios {
        let (mut c, f) = cli(vec![]);
        c.relogio = relogio;
        let pedido = pedido_de_analise(&ch, "2026-11-25T10:00:00-03:00");
        for r in [
            c.cancelar(&ch, "1", "Valor digitado errado na nota").await,
            c.registrar_evento(&pedido).await,
        ] {
            assert!(
                r.status == Status::Erro
                    && r.frase.contains(frase)
                    && r.frase.contains("Nada foi enviado agora")
                    && r.frase.contains("consulte a nota"),
                "{}",
                r.frase
            );
            assert_eq!(
                (r.http, r.detalhe.as_str(), r.chave.as_str()),
                (0, "", ch.as_str())
            );
            assert!(r.xml_assinado.is_empty() && !r.pode_reenviar());
        }
        assert!(f.pedidos().is_empty());
    }
}

#[tokio::test]
async fn emitir_autorizada_e_documento_assinado() {
    let ch = chave();
    let (c, f) = cli(vec![("POST", "/nfse".into(), ok_nfse(&ch))]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Autorizada && r.ok() && r.chave == ch && !r.recuperada,
        "{}",
        r.frase
    );
    assert_eq!(r.nfse.unwrap().numero, "77");
    let p = f.pedidos();
    assert!(p[0].1.ends_with("/SefinNacional/nfse"));
    let enviado =
        descompactar(p[0].2.as_ref().unwrap()["dpsXmlGZipB64"].as_str().unwrap()).unwrap();
    assert!(xmldsig::conferido(&enviado));
}

const RSA_SHA1: &str = "http://www.w3.org/2000/09/xmldsig#rsa-sha1";
const RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";

/// O XML que o cliente assinou e enviou no campo `campo` do primeiro pedido.
fn enviado(f: &Gravador, campo: &str) -> String {
    descompactar(f.pedidos()[0].2.as_ref().unwrap()[campo].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn a_assinatura_padrao_e_sha256_e_o_sha1_fica_por_parametro() {
    let ch = chave();
    let (c, f) = cli(vec![("POST", "/nfse".into(), ok_nfse(&ch))]);
    assert_eq!(c.algoritmo, Algoritmo::Sha256);
    assert_eq!(Algoritmo::default(), Algoritmo::Sha256);
    assert!(c.emitir(&dps()).await.ok());
    let dps_xml = enviado(&f, "dpsXmlGZipB64");
    let conferencia = xmldsig::conferir(&dps_xml);
    assert!(conferencia.len() == 1 && conferencia[0].ok && conferencia[0].algoritmo == "sha256");
    assert!(dps_xml.contains(RSA_SHA256) && !dps_xml.contains(RSA_SHA1));

    // o evento de cancelamento segue o mesmo padrao
    let evento = j(201, json!({"eventoXmlGZipB64": compactar("<evento/>")}));
    let (c, f) = cli(vec![("POST", "/eventos".into(), evento.clone())]);
    c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    let pedido = enviado(&f, "pedidoRegistroEventoXmlGZipB64");
    assert!(pedido.contains(RSA_SHA256) && !pedido.contains(RSA_SHA1));

    // SHA-1 continua disponivel, na DPS e no evento
    let (mut c, f) = cli(vec![("POST", "/nfse".into(), ok_nfse(&ch))]);
    c.algoritmo = Algoritmo::Sha1;
    assert!(c.emitir(&dps()).await.ok());
    let dps_xml = enviado(&f, "dpsXmlGZipB64");
    assert!(xmldsig::conferido(&dps_xml));
    assert!(dps_xml.contains(RSA_SHA1) && !dps_xml.contains(RSA_SHA256));
    let (mut c, f) = cli(vec![("POST", "/eventos".into(), evento)]);
    c.algoritmo = Algoritmo::Sha1;
    c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    let pedido = enviado(&f, "pedidoRegistroEventoXmlGZipB64");
    assert!(pedido.contains(RSA_SHA1) && !pedido.contains(RSA_SHA256));

    assert_eq!(Algoritmo::de_nome("sha256"), Some(Algoritmo::Sha256));
    assert_eq!(Algoritmo::de_nome("sha1"), Some(Algoritmo::Sha1));
    assert_eq!(Algoritmo::de_nome("SHA256"), None);
    assert_eq!(Algoritmo::de_nome(""), None);
}

#[tokio::test]
async fn rejeicao_traz_o_motivo() {
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            400,
            json!({"erros": [{"codigo": "E0310", "descricao": "cTribNac"}]}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(r.status == Status::Rejeitada && r.frase.contains("E0310") && !r.pode_reenviar());
}

#[tokio::test]
async fn resposta_perdida_e_nota_emitida_vira_autorizada_recuperada() {
    let ch = chave();
    let (c, f) = cli(vec![
        ("POST", "/nfse".into(), Resp::F(FalhaRede::Tempo)),
        (
            "GET",
            format!("/dps/{}", &ID[3..]),
            j(200, json!({"idDps": ID, "chaveAcesso": ch})),
        ),
        (
            "GET",
            format!("/nfse/{ch}"),
            j(
                200,
                json!({"chaveAcesso": ch, "nfseXmlGZipB64": compactar(&nfse_xml(&ch))}),
            ),
        ),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Autorizada && r.recuperada && r.chave == ch,
        "{}",
        r.frase
    );
    assert_eq!(
        f.pedidos().iter().map(|p| p.0.clone()).collect::<Vec<_>>(),
        vec!["POST", "GET", "GET"]
    );
    // a Sefin real quer os 42 caracteres sem o prefixo `DPS`: com ele volta 400 E2400 (medido na producao restrita,
    // 16/12) e a nota emitida nao era recuperada
    let url = &f.pedidos()[1].1;
    assert!(
        url.ends_with(&format!("/dps/{}", &ID[3..])) && !url.contains("/dps/DPS"),
        "{url}"
    );
}

#[tokio::test]
async fn resposta_perdida_sem_nota_manda_reenviar_o_mesmo_xml() {
    let ch = chave();
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            Resp::F(FalhaRede::Rede("reset".into())),
        ),
        ("GET", format!("/dps/{}", &ID[3..]), j(404, nao_ha("/dps/"))),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Pendente
            && r.pode_reenviar()
            && r.frase.contains("MESMA")
            && r.id_dps == ID
    );
    let (c2, f2) = cli(vec![("POST", "/nfse".into(), ok_nfse(&ch))]);
    let r2 = c2.reenviar(&r.xml_assinado).await;
    assert_eq!(r2.status, Status::Autorizada);
    let enviado = descompactar(
        f2.pedidos()[0].2.as_ref().unwrap()["dpsXmlGZipB64"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(enviado, r.xml_assinado);
}

#[tokio::test]
async fn sem_resposta_nem_na_consulta_fica_pendente() {
    let (c, _) = cli(vec![
        ("POST", "/nfse".into(), Resp::F(FalhaRede::Tempo)),
        ("GET", "/dps/".into(), Resp::F(FalhaRede::Tempo)),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(r.status == Status::Pendente && r.frase.contains("nunca emita outra"));
}

#[tokio::test]
async fn e0014_com_nota_existente_recupera_e_e1217_e_indisponivel() {
    let ch = chave();
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            j(
                400,
                json!({"erros": [{"codigo": "E0014", "descricao": "ja existe"}]}),
            ),
        ),
        (
            "GET",
            format!("/dps/{}", &ID[3..]),
            j(200, json!({"chaveAcesso": ch})),
        ),
        (
            "GET",
            format!("/nfse/{ch}"),
            j(200, json!({"nfseXmlGZipB64": compactar(&nfse_xml(&ch))})),
        ),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(r.status == Status::Autorizada && r.recuperada);
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            400,
            json!({"erros": [{"codigo": "E1217", "descricao": "manutencao"}]}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(r.status == Status::Indisponivel && r.pode_reenviar());
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            400,
            json!({"erros": [{"codigo": "E1206", "descricao": "LCR inacessivel"}]}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Indisponivel && r.pode_reenviar(),
        "{}",
        r.frase
    );
}

#[tokio::test]
async fn certificado_recusado_na_emissao_e_recusa_e_nao_consulta() {
    for st in [401, 403] {
        let (c, f) = cli(vec![(
            "POST",
            "/nfse".into(),
            Resp::R(st, b"forbidden".to_vec()),
        )]);
        let r = c.emitir(&dps()).await;
        assert!(
            r.status == Status::Rejeitada
                && !r.pode_reenviar()
                && r.frase
                    .contains(&format!("recusou o certificado (HTTP {st})"))
                && r.frase.contains("nenhuma nota foi emitida")
                && r.http == st,
            "{}",
            r.frase
        );
        // a consulta da DPS com o mesmo certificado so' repetiria a recusa: nao sai
        assert_eq!(f.pedidos().len(), 1);
    }
    // 403 COM erro de negocio continua sendo a rejeicao da DPS, com o codigo
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            403,
            json!({"erros": [{"codigo": "E0004", "descricao": "emitente nao habilitado"}]}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Rejeitada && r.frase.contains("E0004") && r.erros.len() == 1,
        "{}",
        r.frase
    );
}

#[tokio::test]
async fn e0014_e_5xx_sem_confirmacao_levam_os_erros_do_envio() {
    // E0014 e a consulta da DPS falha (nem achou nem negou): pendente, com o E0014 na frase e nos erros
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            j(
                400,
                json!({"erros": [{"codigo": "E0014", "descricao": "Serie/Numero ja existe"}]}),
            ),
        ),
        (
            "GET",
            format!("/dps/{}", &ID[3..]),
            j(
                500,
                json!({"erros": [{"codigo": "E999", "descricao": "nao catalogado"}]}),
            ),
        ),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Pendente
            && r.pode_reenviar()
            && r.frase.contains("E0014")
            && r.frase.contains("ja foi usada")
            && r.frase.contains("E999")
            && r.erros.iter().any(|e| e.codigo == "E0014"),
        "{}",
        r.frase
    );

    // E0014 e a consulta diz que nao ha nota: continua a recusa de numeracao, agora com os erros
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            j(
                400,
                json!({"erros": [{"codigo": "E0014", "descricao": "ja existe"}]}),
            ),
        ),
        ("GET", format!("/dps/{}", &ID[3..]), j(404, nao_ha("/dps/"))),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Rejeitada && r.erros.iter().any(|e| e.codigo == "E0014"),
        "{}",
        r.frase
    );

    // 500 com E999 e consulta sem resposta: pendente, o motivo diz o codigo e os erros vao junto
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            j(
                500,
                json!({"erros": [{"codigo": "E999", "descricao": "Erro nao catalogado"}]}),
            ),
        ),
        ("GET", "/dps/".into(), Resp::F(FalhaRede::Tempo)),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Pendente
            && r.frase.contains("nao confirmou")
            && r.frase.contains("HTTP 500: E999")
            && r.frase.contains("nunca emita outra")
            && r.erros.len() == 1,
        "{}",
        r.frase
    );
}

#[tokio::test]
async fn html_de_proxy_nao_vira_sucesso_e_ambiente_trocado_nao_sai() {
    let (c, _) = cli(vec![
        (
            "POST",
            "/nfse".into(),
            Resp::R(502, b"<html>bad gateway</html>".to_vec()),
        ),
        ("GET", "/dps/".into(), Resp::R(404, Vec::new())),
    ]);
    let r = c.emitir(&dps()).await;
    assert!(r.status == Status::Pendente && !r.ok());
    let (c, f) = cli(vec![]);
    let mut d = dps();
    d.ambiente = 1;
    let r = c.emitir(&d).await;
    assert!(r.status == Status::Erro && r.frase.contains("E0006") && f.pedidos().is_empty());
}

#[tokio::test]
async fn consultar_dps_200_sem_chave_nao_e_sucesso() {
    let (c, _) = cli(vec![(
        "GET",
        format!("/dps/{}", &ID[3..]),
        j(200, json!({"idDps": ID})),
    )]);
    // um 200 sem a chave nao e' a Sefin dizendo que nao ha nota (pode ser a pagina de um proxy)
    let r = c.consultar_dps(ID, true).await;
    assert_eq!(r.status, Status::Erro, "{}", r.frase);
    assert_eq!(r.http, 200, "a Sefin respondeu: nao e' recusa local");
}

/// 404 que nao e' da Sefin: pagina de proxy, corpo vazio, JSON de gateway, o codigo de outra rota.
fn quatrocentos_e_quatro_de_outro() -> Vec<Vec<u8>> {
    vec![
        b"<html>Not Found</html>".to_vec(),
        Vec::new(),
        br#"{"erro":"Not Found"}"#.to_vec(),
        br#"{"erro":{"codigo":"E404","descricao":"nao achado"}}"#.to_vec(),
        br#"{"tipoAmbiente":2,"erro":{"codigo":"E9999","descricao":"x"}}"#.to_vec(),
    ]
}

#[tokio::test]
async fn so_o_404_da_sefin_prova_que_a_dps_a_nota_ou_o_evento_nao_existe() {
    let ch = chave();
    let (c, _) = cli(vec![]);
    assert_eq!(
        c.consultar_dps(ID, true).await.status,
        Status::NaoEncontrada
    );
    assert_eq!(c.consultar_nfse(&ch).await.status, Status::NaoEncontrada);
    assert_eq!(
        c.consultar_evento(&ch, "101101", 1).await.status,
        Status::NaoEncontrada
    );
    // o corpo com todos os campos do contrato tambem vale, nas tres rotas
    let inteiro = json!({"tipoAmbiente": 1, "versaoAplicativo": "SefinNacional_1.8.0",
        "dataHoraProcessamento": "2026-12-26T10:00:00-03:00", "erro": {"codigo": "E1", "descricao": "x"}});
    let (c, _) = cli((0..3)
        .map(|_| ("GET", "/".into(), j(404, inteiro.clone())))
        .collect());
    assert_eq!(
        c.consultar_dps(ID, true).await.status,
        Status::NaoEncontrada
    );
    assert_eq!(c.consultar_nfse(&ch).await.status, Status::NaoEncontrada);
    assert_eq!(
        c.consultar_evento(&ch, "101101", 1).await.status,
        Status::NaoEncontrada
    );

    for corpo in quatrocentos_e_quatro_de_outro() {
        let dito = String::from_utf8_lossy(&corpo).into_owned();
        let (c, _) = cli((0..4)
            .map(|_| ("GET", "/".into(), Resp::R(404, corpo.clone())))
            .collect());
        for r in [
            c.consultar_dps(ID, true).await,
            c.consultar_nfse(&ch).await,
            c.consultar_evento(&ch, "101101", 1).await,
            c.cancelada(&ch).await,
        ] {
            assert_eq!(r.status, Status::Erro, "{dito}: {}", r.frase);
            assert!(r.frase.contains("nao confirma"), "{dito}: {}", r.frase);
        }
    }
}

/// O 404 de uma rota nao serve para outra: o corpo do evento (sem `erro`) nao prova nada sobre a DPS nem sobre a nota.
#[tokio::test]
async fn o_404_do_evento_nao_prova_a_falta_da_dps_nem_da_nota() {
    let evento = nao_ha("/eventos/");
    let (c, _) = cli((0..2)
        .map(|_| ("GET", "/".into(), j(404, evento.clone())))
        .collect());
    assert_eq!(c.consultar_dps(ID, true).await.status, Status::Erro);
    assert_eq!(c.consultar_nfse(&chave()).await.status, Status::Erro);
    let (c, _) = cli(vec![("GET", "/".into(), j(404, nao_ha("/dps/")))]);
    assert_eq!(
        c.consultar_evento(&chave(), "101101", 1).await.status,
        Status::Erro
    );
}

/// O corpo que so' parece da Sefin: um campo fora do lugar e o 404 deixa de provar.
#[tokio::test]
async fn um_campo_fora_do_lugar_e_o_404_nao_prova_mais() {
    let muda = |rota: &str, campo: &str, valor: Value| {
        let mut v = nao_ha(rota);
        v[campo] = valor;
        v
    };
    let ch = chave();
    for corpo in [
        muda("/dps/", "tipoAmbiente", json!(3)),
        muda("/dps/", "tipoAmbiente", json!("0")),
        muda("/dps/", "erro", json!([{"codigo": "E2404"}])),
        muda("/dps/", "erro", json!({"codigo": "E2400"})),
    ] {
        let (c, _) = cli(vec![("GET", "/dps/".into(), j(404, corpo.clone()))]);
        assert_eq!(
            c.consultar_dps(ID, false).await.status,
            Status::Erro,
            "{corpo}"
        );
    }
    for corpo in [
        muda("/eventos/", "tipoAmbiente", json!(0)),
        muda("/eventos/", "versaoAplicativo", Value::Null),
        muda("/eventos/", "dataHoraProcessamento", Value::Null),
        muda("/eventos/", "erro", json!("Not Found")),
        muda("/eventos/", "erros", json!([{"codigo": "E1"}])),
    ] {
        let (c, _) = cli(vec![("GET", "/eventos/".into(), j(404, corpo.clone()))]);
        let r = c.consultar_evento(&ch, "101101", 1).await;
        assert_eq!(r.status, Status::Erro, "{corpo}");
    }
    // vazio ou nulo e' o mesmo que ausente, e o nome da versao pode mudar
    for corpo in [
        muda("/eventos/", "versaoAplicativo", json!("Outro_2.0")),
        muda("/eventos/", "erro", Value::Null),
        muda("/eventos/", "erros", json!([])),
    ] {
        let (c, _) = cli(vec![("GET", "/eventos/".into(), j(404, corpo.clone()))]);
        let r = c.consultar_evento(&ch, "101101", 1).await;
        assert_eq!(r.status, Status::NaoEncontrada, "{corpo}");
    }
}

/// E0014 (o numero ja gerou nota) e um 404 de proxy na consulta: a nota pode ser desta DPS. Dizer "recusada, confira a
/// numeracao" levaria a emitir outra.
#[tokio::test]
async fn e0014_com_404_de_proxy_fica_pendente_e_nunca_recusada() {
    for corpo in quatrocentos_e_quatro_de_outro() {
        let dito = String::from_utf8_lossy(&corpo).into_owned();
        let (c, _) = cli(vec![
            (
                "POST",
                "/nfse".into(),
                j(
                    400,
                    json!({"erros": [{"codigo": "E0014", "descricao": "ja existe"}]}),
                ),
            ),
            ("GET", "/dps/".into(), Resp::R(404, corpo.clone())),
        ]);
        let r = c.emitir(&dps()).await;
        assert!(
            r.status == Status::Pendente
                && r.pode_reenviar()
                && r.frase.contains("nunca emita outra")
                && r.erros.iter().any(|e| e.codigo == "E0014"),
            "{dito}: {}",
            r.frase
        );
        // sem resposta do envio: tambem nao se diz que a DPS nao chegou
        let (c, _) = cli(vec![
            ("POST", "/nfse".into(), Resp::F(FalhaRede::Tempo)),
            ("GET", "/dps/".into(), Resp::R(404, corpo)),
        ]);
        let r = c.emitir(&dps()).await;
        assert!(
            r.status == Status::Pendente
                && r.frase.contains("pode ter sido emitida")
                && !r.frase.contains("nao chegou"),
            "{dito}: {}",
            r.frase
        );
    }
}

#[tokio::test]
async fn cancelar_assina_e_sem_resposta_consulta_o_evento() {
    let ch = chave();
    let (c, f) = cli(vec![(
        "POST",
        "/eventos".into(),
        j(201, json!({"eventoXmlGZipB64": compactar("<evento/>")})),
    )]);
    let r = c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    assert_eq!(r.status, Status::Registrado);
    let pedido = descompactar(
        f.pedidos()[0].2.as_ref().unwrap()["pedidoRegistroEventoXmlGZipB64"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert!(
        xmldsig::conferido(&pedido) && pedido.contains("<CNPJAutor>11222333000181</CNPJAutor>")
    );
    let (c, _) = cli(vec![
        ("POST", "/eventos".into(), Resp::F(FalhaRede::Tempo)),
        ("GET", format!("/nfse/{ch}/eventos/101101/1"), Resp::Eco(1)),
    ]);
    let r = c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    assert!(r.status == Status::Registrado && r.recuperada);
}

#[tokio::test]
async fn testar_aceita_resposta_de_negocio_e_acusa_recusa_do_certificado() {
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{}", "0".repeat(50)),
        j(
            400,
            json!({"tipoAmbiente": 2, "versaoAplicativo": "SefinNacional_1.8.0",
                   "erro": {"codigo": "E2406", "descricao": "chave"}}),
        ),
    )]);
    let (ok, frase) = c.testar().await;
    assert!(ok && frase.contains("certificado aceito"), "{frase}");
    // o 404 da Sefin para a chave que nao existe tambem prova que ela atendeu
    let (c, _) = cli(vec![]);
    assert!(c.testar().await.0);
    // o de um proxy, em pagina ou em JSON, nao prova nada
    for corpo in ["<html>Not Found</html>", "", r#"{"erro":"Not Found"}"#] {
        let (c, _) = cli(vec![(
            "GET",
            "/nfse/".into(),
            Resp::R(404, corpo.as_bytes().to_vec()),
        )]);
        let (ok, frase) = c.testar().await;
        assert!(
            !ok && frase.contains("Resposta inesperada"),
            "{corpo}: {frase}"
        );
    }
    let (c, _) = cli(vec![(
        "GET",
        "/nfse/".into(),
        Resp::R(403, b"forbidden".to_vec()),
    )]);
    assert_eq!(
        c.testar().await,
        (
            false,
            "O SEFIN recusou o certificado (HTTP 403).".to_string()
        )
    );
}

#[tokio::test]
async fn consultar_nfse_e_cancelada() {
    let ch = chave();
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{ch}"),
        j(
            200,
            json!({"chaveAcesso": ch, "nfseXmlGZipB64": compactar(&nfse_xml(&ch))}),
        ),
    )]);
    let r = c.consultar_nfse(&ch).await;
    assert!(
        r.status == Status::Autorizada && r.nfse.is_some(),
        "{}",
        r.frase
    );
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/101101/1"),
        evento_resp(&ch, "101101", 1, "2026-11-25T09:00:00-03:00"),
    )]);
    assert_eq!(c.cancelada(&ch).await.status, Status::Ok);
}

#[test]
fn base_http_so_no_loopback() {
    assert!(
        ClienteNfse::com_transporte(a1(), 2, Some("http://127.0.0.1:9"), Gravador::default())
            .is_ok()
    );
    assert!(ClienteNfse::com_transporte(
        a1(),
        2,
        Some("http://exemplo.com.br"),
        Gravador::default()
    )
    .is_err());
}

/// O pedido de analise fiscal com a data do evento fixa, para o teste saber o que o SEFIN deve devolver.
fn pedido_de_analise(ch: &str, dh_evento: &str) -> eventos::Pedido {
    eventos::montar(&DadosEvento {
        tipo: eventos::ANALISE_FISCAL,
        chave: ch,
        autor: "11222333000181",
        motivo: "1",
        justificativa: "Valor digitado errado na nota",
        dh_evento: Some(dh_evento),
        ..Default::default()
    })
    .unwrap()
}

#[tokio::test]
async fn resposta_perdida_nao_toma_o_evento_antigo_da_sequencia_1_pelo_pedido() {
    let ch = chave();
    let pedido = pedido_de_analise(&ch, "2026-11-25T10:00:00-03:00");
    // o SEFIN ja tinha um 101103 (sequencia 1, de outro dia) e nada na sequencia 2: o pedido de agora nao esta la
    let (c, f) = cli(vec![
        ("POST", "/eventos".into(), Resp::F(FalhaRede::Tempo)),
        (
            "GET",
            format!("/nfse/{ch}/eventos/101103/1"),
            evento_resp(&ch, "101103", 1, "2026-11-10T08:00:00-03:00"),
        ),
    ]);
    let r = c.registrar_evento(&pedido).await;
    assert_eq!(r.status, Status::Pendente, "{}", r.frase);
    assert!(!r.recuperada);
    assert!(
        r.pode_reenviar(),
        "o mesmo pedido assinado volta para reenvio"
    );
    let consultas: Vec<_> = f.pedidos().into_iter().filter(|p| p.0 == "GET").collect();
    assert_eq!(
        consultas.len(),
        2,
        "consulta a sequencia 1 e a 2: {consultas:?}"
    );
}

#[tokio::test]
async fn resposta_perdida_acha_o_proprio_pedido_na_sequencia_maior() {
    let ch = chave();
    let pedido = pedido_de_analise(&ch, "2026-11-25T10:00:00-03:00");
    let (c, _) = cli(vec![
        ("POST", "/eventos".into(), Resp::F(FalhaRede::Tempo)),
        (
            "GET",
            format!("/nfse/{ch}/eventos/101103/1"),
            evento_resp(&ch, "101103", 1, "2026-11-10T08:00:00-03:00"),
        ),
        ("GET", format!("/nfse/{ch}/eventos/101103/2"), Resp::Eco(2)),
    ]);
    let r = c.registrar_evento(&pedido).await;
    assert!(
        r.status == Status::Registrado && r.recuperada,
        "{}",
        r.frase
    );
    assert!(r.xml_retorno.contains("<nSeqEvento>2</nSeqEvento>"));
}

#[tokio::test]
async fn consultar_evento_confere_chave_e_tipo_da_resposta() {
    let ch = chave();
    let outra = chave_dfe::montar_nfse(3550308, "11222333000181", 43, "2610", Some(1), 2).unwrap();
    let url = format!("/nfse/{ch}/eventos/101103/1");
    let antigo = "2026-11-10T08:00:00-03:00";
    let (c, _) = cli(vec![(
        "GET",
        url.clone(),
        evento_resp(&ch, "101103", 1, antigo),
    )]);
    let r = c.consultar_evento(&ch, "101103", 1).await;
    assert_eq!(r.status, Status::Ok, "{}", r.frase);
    // resposta de outra nota
    let (c, _) = cli(vec![(
        "GET",
        url.clone(),
        evento_resp(&outra, "101103", 1, antigo),
    )]);
    assert_eq!(
        c.consultar_evento(&ch, "101103", 1).await.status,
        Status::Erro
    );
    // resposta de outro tipo de evento
    let (c, _) = cli(vec![("GET", url, evento_resp(&ch, "101101", 1, antigo))]);
    assert_eq!(
        c.consultar_evento(&ch, "101103", 1).await.status,
        Status::Erro
    );
    // corpo que nao e' um evento
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/101103/1"),
        j(200, json!({"eventoXmlGZipB64": compactar("<e/>")})),
    )]);
    assert_eq!(
        c.consultar_evento(&ch, "101103", 1).await.status,
        Status::Erro
    );
}

/// A forma que a Sefin devolve de verdade: o evento numa lista `eventos`, o XML em `arquivoXml` com o GZip + Base64
/// dentro de mais um Base64.
fn eventos_resp(ch: &str, itens: &[(&str, u32)]) -> Resp {
    eventos_resp_com(ch, itens, |x| {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(compactar(x))
    })
}

fn eventos_resp_com(ch: &str, itens: &[(&str, u32)], embrulhar: fn(&str) -> String) -> Resp {
    let v: Vec<Value> = itens
        .iter()
        .map(|(tipo, seq)| {
            json!({
                "chaveAcesso": ch,
                "tipoEvento": tipo.parse::<u32>().unwrap(),
                "numeroPedidoRegistroEvento": seq,
                "dataHoraRecebimento": "2026-11-29T09:55:19.537",
                "arquivoXml": embrulhar(&evento_xml(ch, tipo, *seq, "2026-11-29T09:55:00-03:00")),
            })
        })
        .collect();
    j(
        200,
        json!({"tipoAmbiente": 2, "versaoAplicativo": "SefinNacional_1.6.0", "eventos": v}),
    )
}

#[tokio::test]
async fn consultar_evento_le_a_lista_eventos_da_sefin() {
    let ch = chave();
    let url = format!("/nfse/{ch}/eventos/101101/1");
    let (c, _) = cli(vec![(
        "GET",
        url.clone(),
        eventos_resp(&ch, &[("101101", 1)]),
    )]);
    let r = c.consultar_evento(&ch, "101101", 1).await;
    assert_eq!(r.status, Status::Ok, "{}", r.frase);
    assert!(r.xml_retorno.contains("<e101101>"));
    // sem a camada a mais (so' o GZip + Base64) tambem le
    let (c, _) = cli(vec![(
        "GET",
        url.clone(),
        eventos_resp_com(&ch, &[("101101", 1)], compactar),
    )]);
    assert_eq!(
        c.consultar_evento(&ch, "101101", 1).await.status,
        Status::Ok
    );
    // na lista, so' vale o item do tipo e da sequencia pedidos
    let (c, _) = cli(vec![(
        "GET",
        url.clone(),
        eventos_resp(&ch, &[("101103", 1), ("101101", 2)]),
    )]);
    assert_eq!(
        c.consultar_evento(&ch, "101101", 1).await.status,
        Status::Erro
    );
    // lista vazia: nao e' evento
    let (c, _) = cli(vec![("GET", url, eventos_resp(&ch, &[]))]);
    assert_eq!(
        c.consultar_evento(&ch, "101101", 1).await.status,
        Status::Erro
    );
}

#[tokio::test]
async fn cancelada_le_o_cancelamento_na_lista_eventos() {
    let ch = chave();
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{ch}/eventos/101101/1"),
        eventos_resp(&ch, &[("101101", 1)]),
    )]);
    assert_eq!(c.cancelada(&ch).await.status, Status::Ok);
}

#[tokio::test]
async fn cancelada_procura_todo_evento_que_tira_a_nota_de_valor() {
    let ch = chave();
    let evento = |tipo: &str| format!("/nfse/{ch}/eventos/{tipo}/1");
    for tipo in ["101101", "105102", "105104", "305101"] {
        let (c, _) = cli(vec![(
            "GET",
            evento(tipo),
            evento_resp(&ch, tipo, 1, "2026-11-25T09:00:00-03:00"),
        )]);
        let r = c.cancelada(&ch).await;
        assert_eq!(r.status, Status::Ok, "{tipo}: {}", r.frase);
        // sem resposta sobre um deles nao da' para dizer que a nota vale
        let (c, _) = cli(vec![("GET", evento(tipo), j(500, json!({})))]);
        assert_eq!(c.cancelada(&ch).await.status, Status::Erro, "{tipo}");
    }
    let (c, f) = cli(vec![]);
    assert_eq!(c.cancelada(&ch).await.status, Status::NaoEncontrada);
    assert_eq!(f.pedidos().len(), 4);
}

#[tokio::test]
async fn consultas_com_identificador_ruim_nao_chegam_a_rede() {
    let ch = chave();
    let (c, f) = cli(vec![]);
    for id in ["", "DPS1", "../nfse", &format!("{ID}/x")] {
        assert_eq!(
            c.consultar_dps(id, false).await.status,
            Status::Erro,
            "{id}"
        );
    }
    for (chave, tipo, seq) in [
        ("123", "101103", 1),
        (ch.as_str(), "10110", 1),
        (ch.as_str(), "../1011", 1),
        (ch.as_str(), "101103", 0),
    ] {
        let r = c.consultar_evento(chave, tipo, seq).await;
        assert_eq!(r.status, Status::Erro, "{chave} {tipo} {seq}");
    }
    assert!(f.pedidos().is_empty(), "nada saiu para a rede");
}

#[tokio::test]
async fn registrar_recusa_antes_da_rede_o_evento_de_outro_autor() {
    let ch = chave();
    let (c, f) = cli(vec![]);
    for tipo in ["105102", "105104", "305101", "999999"] {
        let r = c.registrar(tipo, &ch, "", "").await;
        assert_eq!(r.status, Status::Erro, "{tipo}");
    }
    assert!(f.pedidos().is_empty(), "nada saiu para a rede");
}

/// E1843 (Anexo II v1.02): o `dhEvento` nao pode passar do recebimento na Sefin. O evento recua a folga do relogio
/// (padrao 60 s, como o `dhEmi`); antes saia com o relogio cru e um relogio adiantado de segundos era recusado.
#[tokio::test]
async fn o_dhevento_recua_a_folga_do_relogio() {
    fn meio_dia() -> chrono::DateTime<chrono::Utc> {
        chrono::Utc
            .with_ymd_and_hms(2026, 12, 16, 12, 0, 0)
            .unwrap()
    }
    let ch = chave();
    let evento = j(201, json!({"eventoXmlGZipB64": compactar("<evento/>")}));
    let (mut c, f) = cli(vec![("POST", "/eventos".into(), evento.clone())]);
    c.relogio = meio_dia;
    assert_eq!(c.folga_relogio_s, 60);
    c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    let pedido = enviado(&f, "pedidoRegistroEventoXmlGZipB64");
    assert!(
        pedido.contains("<dhEvento>2026-12-16T08:59:00-03:00</dhEvento>"),
        "{pedido}"
    );

    let (mut c, f) = cli(vec![("POST", "/eventos".into(), evento)]);
    c.relogio = meio_dia;
    c.folga_relogio_s = 300;
    c.cancelar(&ch, "1", "Valor digitado errado na nota").await;
    let pedido = enviado(&f, "pedidoRegistroEventoXmlGZipB64");
    assert!(
        pedido.contains("<dhEvento>2026-12-16T08:55:00-03:00</dhEvento>"),
        "{pedido}"
    );
}

/// A NFS-e devolvida com cada parte opcional: `id` (sem o `NFS`), `numero`, `cstat` e `dh_proc`; `None` = sem a tag.
fn nfse_com(
    id: Option<&str>,
    numero: Option<&str>,
    cstat: Option<&str>,
    dh_proc: Option<&str>,
) -> String {
    let id = id.map(|i| format!(" Id=\"NFS{i}\"")).unwrap_or_default();
    let tag = |t: &str, v: Option<&str>| v.map(|v| format!("<{t}>{v}</{t}>")).unwrap_or_default();
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe{id}>{}{}{}<ambGer>2</ambGer>\
         <valores><vLiq>150.00</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"{ID}\"><tpAmb>2</tpAmb>\
         <serie>1</serie><nDPS>42</nDPS></infDPS></DPS></infNFSe></NFSe>",
        tag("nNFSe", numero),
        tag("cStat", cstat),
        tag("dhProc", dh_proc),
    )
}

/// Emite com a resposta 201 trazendo `xml` e a `chaveAcesso` da chave de teste.
async fn emitir_com(xml: &str) -> rustnf::nfse::sefin::Resultado {
    let ch = chave();
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            201,
            json!({"chaveAcesso": ch, "idDps": ID, "nfseXmlGZipB64": compactar(xml)}),
        ),
    )]);
    c.emitir(&dps()).await
}

const DH: &str = "2026-11-25T10:00:00-03:00";

/// Cada parte que o XSD exige e falta (ou vem fora da forma) deixa a emissao pendente, com a chave para consultar,
/// sem nota guardada e dizendo o que faltou.
#[tokio::test]
async fn nfse_incompleta_na_emissao_fica_pendente_com_a_chave() {
    let ch = chave();
    let outra = chave_dfe::montar_nfse(3550308, "11222333000181", 43, "2610", Some(1), 2).unwrap();
    let casos: Vec<(String, &str)> = vec![
        (
            nfse_com(Some(&ch), Some("77"), Some("100"), None),
            "sem a data de processamento",
        ),
        (
            nfse_com(Some(&ch), Some("77"), Some("100"), Some("ontem")),
            "sem a data de processamento",
        ),
        (
            nfse_com(Some(&ch), None, Some("100"), Some(DH)),
            "sem o numero",
        ),
        (
            nfse_com(Some(&ch), Some("0"), Some("100"), Some(DH)),
            "sem o numero",
        ),
        (
            nfse_com(Some(&ch), Some("077"), Some("100"), Some(DH)),
            "sem o numero",
        ),
        (
            nfse_com(Some(&ch), Some("12345678901234"), Some("100"), Some(DH)),
            "sem o numero",
        ),
        (
            nfse_com(Some(&ch), Some("7a"), Some("100"), Some(DH)),
            "sem o numero",
        ),
        (
            nfse_com(Some(&ch), Some("77"), Some("101"), Some(DH)),
            "situacao '101'",
        ),
        (
            nfse_com(Some(&ch), Some("77"), None, Some(DH)),
            "situacao ''",
        ),
        (
            nfse_com(None, Some("77"), Some("100"), Some(DH)),
            "sem a chave",
        ),
        (
            nfse_com(Some(&outra), Some("77"), Some("100"), Some(DH)),
            "com outra chave",
        ),
    ];
    for (xml, falta) in casos {
        let r = emitir_com(&xml).await;
        assert!(
            r.status == Status::Pendente && !r.ok() && r.nfse.is_none() && r.xml_retorno.is_empty(),
            "{falta}: {:?} {}",
            r.status,
            r.frase
        );
        assert!(r.frase.contains(falta), "{falta}: {}", r.frase);
        assert_eq!(r.chave, ch, "{falta}");
        assert_eq!(r.id_dps, ID, "{falta}");
        assert!(!r.xml_assinado.is_empty(), "{falta}");
    }
}

/// As 4 situacoes do `TStat` e o numero de 13 digitos passam; sem `chaveAcesso`, vale a chave do XML.
#[tokio::test]
async fn nfse_completa_em_cada_situacao_e_autorizada() {
    let ch = chave();
    for cstat in ["100", "102", "103", "107"] {
        let r = emitir_com(&nfse_com(
            Some(&ch),
            Some("1234567890123"),
            Some(cstat),
            Some(DH),
        ))
        .await;
        assert!(r.status == Status::Autorizada, "{cstat}: {}", r.frase);
        assert_eq!(r.nfse.unwrap().numero, "1234567890123");
    }
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            201,
            json!({"idDps": ID, "nfseXmlGZipB64": compactar(&nfse_com(Some(&ch), Some("77"), Some("100"), Some(DH)))}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Autorizada && r.chave == ch,
        "{}",
        r.frase
    );
}

/// Sem `chaveAcesso` na resposta, a emissao pendente leva a chave do XML incompleto.
#[tokio::test]
async fn nfse_incompleta_sem_chave_de_acesso_leva_a_chave_do_xml() {
    let ch = chave();
    let (c, _) = cli(vec![(
        "POST",
        "/nfse".into(),
        j(
            201,
            json!({"idDps": ID, "nfseXmlGZipB64": compactar(&nfse_com(Some(&ch), Some("77"), Some("100"), None))}),
        ),
    )]);
    let r = c.emitir(&dps()).await;
    assert!(
        r.status == Status::Pendente && r.chave == ch,
        "{:?} {} {}",
        r.status,
        r.chave,
        r.frase
    );
}

/// A consulta pela chave que devolve a NFS-e incompleta nao a da' como autorizada.
#[tokio::test]
async fn consulta_com_nfse_incompleta_nao_e_autorizada() {
    let ch = chave();
    let (c, _) = cli(vec![(
        "GET",
        format!("/nfse/{ch}"),
        j(
            200,
            json!({"nfseXmlGZipB64": compactar(&nfse_com(Some(&ch), Some("77"), Some("100"), None))}),
        ),
    )]);
    let r = c.consultar_nfse(&ch).await;
    assert!(
        r.status == Status::Pendente && r.nfse.is_none() && r.chave == ch,
        "{:?} {}",
        r.status,
        r.frase
    );
}

/// O leiaute 1.00 tinha o 101 (substituicao) e nao o 107 (`tiposSimples_v1.00.xsd`): a nota antiga com 101 passa so'
/// com `versao="1.00"` na raiz; a 1.00 com 107 nao.
#[tokio::test]
async fn situacao_101_so_no_leiaute_100() {
    let ch = chave();
    let na_100 = |cstat: &str| {
        nfse_com(Some(&ch), Some("77"), Some(cstat), Some(DH)).replacen(
            "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\">",
            "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.00\">",
            1,
        )
    };
    let r = emitir_com(&na_100("101")).await;
    assert!(r.status == Status::Autorizada, "{}", r.frase);
    let r = emitir_com(&na_100("107")).await;
    assert!(
        r.status == Status::Pendente && r.frase.contains("situacao '107'"),
        "{}",
        r.frase
    );
}

/// A Sefin respondeu com a nota de outra chave: isso nao diz nada da que se perguntou.
#[tokio::test]
async fn a_consulta_respondida_com_outra_nota_e_recusada() {
    let pedida = chave();
    let outra =
        chave_dfe::montar_nfse(3_550_308, "11222333000181", 43, "2610", Some(2), 2).unwrap();
    let (c, _) = cli(vec![(
        "GET",
        "/nfse/".into(),
        j(
            200,
            json!({"chaveAcesso": outra, "nfseXmlGZipB64": compactar(&nfse_xml(&outra))}),
        ),
    )]);
    let r = c.consultar_nfse(&pedida).await;
    assert_eq!(r.status, Status::Erro, "{r:?}");
    assert_eq!(r.chave, pedida);
    assert!(r.frase.contains("outra chave"), "{}", r.frase);
}
