// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cliente do SEFIN Nacional (emissao, consultas e eventos). mTLS com o A1 EM MEMORIA
//! (OpenSSL embutido, `crate::https`: o IIS do SEFIN so' pede o certificado do cliente por renegociacao TLS 1.2
//! depois do pedido), verificacao do servidor sempre ligada: a cadeia do SEFIN (AC SERPRO AR46 OV TLS CA 2025 ->
//! GlobalSign Root R46) esta nas raizes da Mozilla; nao precisa embutir raiz ICP-Brasil.
//!
//! Timeout, queda ou 5xx no `POST /nfse` NAO quer dizer que a nota nao saiu. Aqui a
//! DPS e' assinada UMA vez; falha de transporte ou E0014 -> `GET /dps/{id}`: achou a chave = `Autorizada` com
//! `recuperada`; senao = `Pendente` com o MESMO XML para `reenviar` (o SEFIN deduplica pelo Id); nunca DPS nova.
//! So' o 404 da propria Sefin (`e_404_da_sefin`) prova que a DPS, a nota ou o evento nao existe: o de um proxy nao diz nada.
//! Transporte por trait (`Transporte`): o teste injeta um sem rede; `TransporteHttps` e' o real.

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use super::adn::{ADN_PRODUCAO, ADN_RESTRITA};
use super::base::VERSAO_NT009;
use super::base::{casa_id_dps, so_alnum, ErroNfse};
use super::dps::{montar, Dps, LEIAUTES, LEIAUTE_AUTO, LEIAUTE_NT009};
use super::eventos::{self, Pedido};
use super::leitura::{compactar, descompactar, ler_evento, ler_nfse, mensagens, Mensagem, Nfse};
use crate::assinatura::cert_a1::{Certificado, Situacao};
use crate::assinatura::xmldsig::{self, Algoritmo};

pub const SEFIN_PRODUCAO: &str = "https://sefin.nfse.gov.br/sefinnacional";
pub const SEFIN_RESTRITA: &str = "https://sefin.producaorestrita.nfse.gov.br/SefinNacional";
/// Sefin Nacional de producao no leiaute 1.02 (NT 009, Releases 1 a 3): o "Ambiente 2" da pagina "Documentacao Atual
/// (Producao)", publicada em 08/12/2026, que corre em paralelo aos endpoints 1.01 ([`SEFIN_PRODUCAO`]); OpenAPI
/// `basePath /v2/`, com as mesmas rotas (<https://sefin.nfse.gov.br/v2/docs/index>). A Producao Restrita tem um endereco
/// so', que recebe so' o 1.02 desde 08/12/2026. O ADN do contribuinte e' o mesmo nos dois leiautes.
pub const SEFIN_PRODUCAO_102: &str = "https://sefin.nfse.gov.br/v2";
/// Servico parado / LCR do certificado inacessivel: nao e' da nota, reenviar o mesmo XML depois resolve.
/// E1206 = Anexo I v1.01, aba RN_RECEPCAO_DPS. E1217 ("paralisado para manutencao") nao consta da aba conferida: e'
/// tratado como transitorio por prudencia (reenviar o mesmo XML e' sempre seguro).
pub const TRANSITORIAS: &[&str] = &["E1217", "E1206"];
/// Serie+numero+municipio+inscricao ja geraram NFS-e.
pub const JA_EXISTE: &str = "E0014";
/// `GET /dps/{id}`: nenhuma NFS-e gerada com o Id informado.
const DPS_SEM_NOTA: &str = "E2404";
/// `GET /nfse/{chave}`: chave de acesso nao encontrada.
const CHAVE_SEM_NOTA: &str = "E2401";
/// Quantas sequencias de um mesmo tipo de evento a recuperacao de um pedido sem resposta confere, no maximo.
const SEQUENCIAS_CONFERIDAS: u32 = 20;

pub use crate::https::FalhaRede;

/// Porta de transporte: (metodo, url, corpo JSON, Accept) -> (status, corpo).
#[async_trait]
pub trait Transporte: Send + Sync {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        corpo: Option<Vec<u8>>,
        aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede>;
}

/// HTTPS com mTLS pelo A1 em memoria (OpenSSL embutido: renegocia o TLS 1.2 quando o servidor pede o certificado
/// depois do pedido), sem redirecionamento (credencial nao segue redirect), proxy do ambiente (`HTTPS_PROXY`).
pub struct TransporteHttps {
    cliente: crate::https::ClienteMtls,
}

/// Nome antigo de [`TransporteHttps`] (o transporte nao usa mais o `reqwest`).
#[deprecated(since = "0.9.0", note = "use TransporteHttps")]
pub type TransporteReqwest = TransporteHttps;

impl TransporteHttps {
    /// `ca_pem` = raiz EXTRA de confianca (por exemplo, de um servidor de teste local), somada as da Mozilla.
    ///
    /// # Errors
    ///
    /// Texto para a tela: o certificado nao serve para TLS, a CA extra nao le ou o proxy do ambiente e' invalido.
    pub fn novo(
        cert: &Certificado,
        ca_pem: Option<&[u8]>,
        timeout: Duration,
        ver_aplic: &str,
    ) -> Result<Self, String> {
        let cliente = crate::https::ClienteMtls::novo(cert, ca_pem, &[], timeout, ver_aplic)?;
        Ok(TransporteHttps { cliente })
    }
}

#[async_trait]
impl Transporte for TransporteHttps {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        corpo: Option<Vec<u8>>,
        aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        let metodo = if metodo == "POST" { "POST" } else { "GET" };
        let mut cab = vec![("Accept", aceita)];
        if corpo.is_some() {
            cab.push(("Content-Type", "application/json"));
        }
        self.cliente.enviar(metodo, url, &cab, corpo).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Autorizada,
    Rejeitada,
    /// Sem confirmacao: reenviar o MESMO xml_assinado (nunca DPS nova).
    Pendente,
    /// O SEFIN disse que esta parado (E1217/E1206): mesmo XML, mais tarde.
    Indisponivel,
    Erro,
    Ok,
    NaoEncontrada,
    Registrado,
}

#[derive(Debug, Clone)]
pub struct Resultado {
    pub status: Status,
    /// Para a tela.
    pub frase: String,
    pub chave: String,
    pub id_dps: String,
    pub nfse: Option<Nfse>,
    pub xml_assinado: String,
    pub xml_retorno: String,
    pub erros: Vec<Mensagem>,
    pub alertas: Vec<Mensagem>,
    pub http: u16,
    pub recuperada: bool,
    pub corpo: Option<Value>,
    /// So' LOG.
    pub detalhe: String,
}

impl Resultado {
    fn novo(status: Status, frase: impl Into<String>) -> Self {
        Resultado {
            status,
            frase: frase.into(),
            chave: String::new(),
            id_dps: String::new(),
            nfse: None,
            xml_assinado: String::new(),
            xml_retorno: String::new(),
            erros: vec![],
            alertas: vec![],
            http: 0,
            recuperada: false,
            corpo: None,
            detalhe: String::new(),
        }
    }
    pub fn ok(&self) -> bool {
        matches!(
            self.status,
            Status::Autorizada | Status::Ok | Status::Registrado
        )
    }
    /// True = reenviar o MESMO `xml_assinado` e' seguro.
    pub fn pode_reenviar(&self) -> bool {
        matches!(self.status, Status::Pendente | Status::Indisponivel)
            && !self.xml_assinado.is_empty()
    }
}

/// O XML (GZip + Base64) do evento na resposta do `GET /nfse/{chave}/eventos/{tipo}/{seq}`. A Sefin devolve
/// `{"eventos": [{"tipoEvento", "numeroPedidoRegistroEvento", "arquivoXml", ...}]}` (resposta real da producao
/// restrita, versao SefinNacional_1.6.0): vale o item do tipo e da sequencia pedidos, com o XML desembrulhado. `eventoXmlGZipB64` na raiz
/// continua aceito.
fn xml_do_evento(corpo: &Value, tipo: &str, sequencia: u32) -> String {
    if let Some(b) = corpo.get("eventoXmlGZipB64").and_then(Value::as_str) {
        return b.to_string();
    }
    let numero = |v: Option<&Value>| match v {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    };
    corpo
        .get("eventos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|e| {
            numero(e.get("tipoEvento")) == tipo.parse().ok()
                && numero(e.get("numeroPedidoRegistroEvento"))
                    .is_none_or(|n| n == u64::from(sequencia))
        })
        .and_then(|e| e.get("arquivoXml"))
        .and_then(Value::as_str)
        .map(desembrulhar)
        .unwrap_or_default()
}

/// O `arquivoXml` da lista de eventos vem com o GZip + Base64 dentro de MAIS um Base64 (a primeira decodificacao da
/// o texto `H4sI...`, o comeco do GZip em Base64). Tira essa camada; texto que ja e' o GZip + Base64 passa igual.
fn desembrulhar(b: &str) -> String {
    use base64::Engine as _;
    match base64::engine::general_purpose::STANDARD.decode(b.trim()) {
        Ok(v) if v.starts_with(b"H4sI") => String::from_utf8(v).unwrap_or_default(),
        _ => b.to_string(),
    }
}

/// Situacoes da NFS-e gerada (`TStat` de `tiposSimples_v1.01.xsd` e `_v1.02.xsd`): 100 gerada, 102 decisao judicial,
/// 103 avulsa, 107 MEI.
const SITUACOES_NFSE: [&str; 4] = ["100", "102", "103", "107"];
/// O `TStat` do leiaute 1.00 (`tiposSimples_v1.00.xsd`): 100, 101 substituicao, 102, 103; o 101 saiu a partir da 1.01 e
/// o 107 ainda nao existia. Vale so' para a NFS-e com `versao="1.00"` (nota antiga lida pela consulta).
const SITUACOES_NFSE_100: [&str; 4] = ["100", "101", "102", "103"];

/// O que falta na NFS-e que o SEFIN devolveu como autorizada, em palavras; `None` = completa. O XSD da NFS-e exige o
/// `Id` (50 posicoes), o `nNFSe` (1 a 13 digitos, sem zero a esquerda), o `cStat` (`TStat`) e o `dhProc`; a chave do
/// XML tem de ser a `chaveAcesso` da resposta, quando ela vem. `leiaute_100` = a raiz `<NFSe>` diz `versao="1.00"`.
fn nfse_incompleta(n: &Nfse, chave_acesso: &str, leiaute_100: bool) -> Option<String> {
    let chave = so_alnum(&n.chave);
    let numero = n.numero.trim();
    let mut falta = Vec::new();
    if chave.len() != 50 {
        falta.push("sem a chave".to_string());
    } else if !chave_acesso.is_empty() && chave != chave_acesso {
        falta.push("com outra chave".to_string());
    }
    if !(1..=13).contains(&numero.len())
        || numero.starts_with('0')
        || !numero.bytes().all(|b| b.is_ascii_digit())
    {
        falta.push("sem o numero".to_string());
    }
    let situacoes = if leiaute_100 {
        SITUACOES_NFSE_100
    } else {
        SITUACOES_NFSE
    };
    if !situacoes.contains(&n.situacao.trim()) {
        let s: String = n.situacao.trim().chars().take(8).collect();
        falta.push(format!("situacao '{s}'"));
    }
    if DateTime::parse_from_rfc3339(n.processada_em.trim()).is_err() {
        falta.push("sem a data de processamento".to_string());
    }
    (!falta.is_empty()).then(|| falta.join(", "))
}

/// A raiz do XML diz `versao="1.00"`?
fn leiaute_100(xml: &str) -> bool {
    roxmltree::Document::parse(xml)
        .is_ok_and(|d| d.root_element().attribute("versao") == Some("1.00"))
}

/// O que se consulta na Sefin: cada rota diz "nao existe" de um jeito.
#[derive(Clone, Copy)]
enum Consulta {
    Dps,
    Nota,
    Evento,
}

impl Consulta {
    fn o_que(self) -> &'static str {
        match self {
            Consulta::Dps => "consultar a DPS",
            Consulta::Nota => "consultar a NFS-e",
            Consulta::Evento => "consultar o evento",
        }
    }
}

/// O corpo deste 404 e' da Sefin, e portanto o que se consultou NAO existe? As respostas reais nao seguem o contrato (o
/// `ResponseErro` da OpenAPI, com `tipoAmbiente`, `versaoAplicativo`, `dataHoraProcessamento` e `erro`). Medido na producao
/// restrita em 26/12/2026 (SefinNacional_1.8.0): a DPS sem nota vem com `tipoAmbiente` 0, sem `versaoAplicativo`, e o E2404; a
/// chave sem nota, com o E2401; o evento que nao ha, sem `erro` nenhum (os outros tres campos bastam: o nome em
/// `versaoAplicativo` nao se confere, porque o da producao nao foi medido). O contrato inteiro tambem vale. O resto (pagina de
/// proxy, corpo vazio, JSON de gateway) = `false`: a nota PODE existir.
fn e_404_da_sefin(consulta: Consulta, corpo: &Value) -> bool {
    let ambiente = corpo.get("tipoAmbiente").and_then(Value::as_u64);
    let versao = corpo.get("versaoAplicativo").and_then(Value::as_str);
    let com_hora = corpo
        .get("dataHoraProcessamento")
        .is_some_and(Value::is_string);
    let do_contrato = matches!(ambiente, Some(1 | 2)) && versao.is_some() && com_hora;
    if do_contrato && corpo.get("erro").is_some_and(Value::is_object) {
        return true;
    }
    let com_codigo = |codigo: &str| {
        matches!(ambiente, Some(0..=2))
            && corpo.pointer("/erro/codigo").and_then(Value::as_str) == Some(codigo)
    };
    match consulta {
        Consulta::Dps => com_codigo(DPS_SEM_NOTA),
        Consulta::Nota => com_codigo(CHAVE_SEM_NOTA),
        Consulta::Evento => {
            do_contrato
                && ["erro", "erros"].iter().all(|c| {
                    corpo
                        .get(c)
                        .is_none_or(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty))
                })
        }
    }
}

fn juntar(m: &[Mensagem]) -> String {
    m.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn base_segura(url: &str) -> Result<String, ErroNfse> {
    let u = url.trim().trim_end_matches('/');
    let local = |h: &str| matches!(h, "127.0.0.1" | "localhost" | "[::1]");
    if let Some(r) = u.strip_prefix("https://") {
        if !r.is_empty() {
            return Ok(u.into());
        }
    } else if let Some(r) = u.strip_prefix("http://") {
        let host = r.split(['/', ':']).next().unwrap_or("");
        if local(host) {
            return Ok(u.into());
        }
    }
    Err(ErroNfse::novo(
        "",
        "endereco do servico invalido: use https (http so' no proprio computador, para servidor de teste)",
    ))
}

pub struct ClienteNfse<T: Transporte> {
    pub certificado: Certificado,
    pub ambiente: u8,
    pub sefin: String,
    /// Base do Ambiente de Dados Nacional (distribuicao de DF-e ao contribuinte, `nfse::adn`), escolhida pelo ambiente.
    /// `com_adn` a sobrepoe (servidor de teste local).
    pub adn: String,
    /// O relogio das esperas da distribuicao (uma hora depois do "nenhum documento"), do `dhEvento` de
    /// [`ClienteNfse::registrar`] e da validade do A1 ao assinar a DPS. Padrao: o do sistema; o teste troca por um
    /// instante fixo.
    pub relogio: fn() -> DateTime<Utc>,
    /// Algoritmo da assinatura da DPS e dos eventos. Padrao: SHA-256; troque o campo para usar SHA-1.
    pub algoritmo: Algoritmo,
    pub ver_aplic: String,
    /// Leiaute dos documentos deste cliente em producao: `auto` (o padrao) = 1.01, nos endpoints em uso; `nt009` =
    /// 1.02, na Sefin [`SEFIN_PRODUCAO_102`]. Troque por [`ClienteNfse::no_leiaute`]. Na Producao Restrita nao muda nada.
    pub leiaute: String,
    /// Segundos que o `dhEvento` dos eventos pedidos por [`ClienteNfse::registrar`] recua do relogio local (padrao 60,
    /// o mesmo do `dhEmi`): a Sefin recusa o evento com data POSTERIOR ao recebimento (Anexo II v1.02, E1843), e um
    /// relogio adiantado de poucos segundos basta para isso.
    pub folga_relogio_s: u32,
    /// `true` quando a base da Sefin veio de fora (servidor de teste): `no_leiaute` nao a troca.
    sefin_proprio: bool,
    transporte: T,
}

impl ClienteNfse<TransporteHttps> {
    /// Cliente real (`ambiente` 1 producao, 2 producao restrita). `sefin` sobrepoe a base (servidor de teste local).
    pub fn real(
        certificado: Certificado,
        ambiente: u8,
        sefin: Option<&str>,
        ca_pem: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Self, ErroNfse> {
        let t = TransporteHttps::novo(&certificado, ca_pem, timeout, "rustnf")
            .map_err(|e| ErroNfse::novo("", e))?;
        Self::com_transporte(certificado, ambiente, sefin, t)
    }
}

impl<T: Transporte> ClienteNfse<T> {
    pub fn com_transporte(
        certificado: Certificado,
        ambiente: u8,
        sefin: Option<&str>,
        transporte: T,
    ) -> Result<Self, ErroNfse> {
        let (s, adn) = match ambiente {
            1 => (SEFIN_PRODUCAO, ADN_PRODUCAO),
            2 => (SEFIN_RESTRITA, ADN_RESTRITA),
            _ => {
                return Err(ErroNfse::novo(
                    "tpAmb",
                    "ambiente 1 (producao) ou 2 (producao restrita)",
                ))
            }
        };
        Ok(ClienteNfse {
            certificado,
            ambiente,
            sefin: base_segura(sefin.unwrap_or(s))?,
            adn: adn.into(),
            relogio: Utc::now,
            algoritmo: Algoritmo::default(),
            ver_aplic: "rustnf".into(),
            leiaute: LEIAUTE_AUTO.into(),
            folga_relogio_s: 60,
            sefin_proprio: sefin.is_some(),
            transporte,
        })
    }

    /// Escolhe o leiaute dos documentos em producao: `nt009` passa a Sefin a [`SEFIN_PRODUCAO_102`] (salvo base passada
    /// em `sefin`), a DPS em `auto` a sair no 1.02 e os eventos tambem; `auto` ou `producao` = 1.01 (o padrao). Uma
    /// nota segue no leiaute em que foi emitida: consulta e evento de nota 1.01 por cliente 1.01, de nota 1.02 por
    /// cliente 1.02. Na Producao Restrita so' guarda o nome (ela recebe so' o 1.02).
    ///
    /// # Errors
    ///
    /// [`ErroNfse`] com leiaute desconhecido.
    pub fn no_leiaute(mut self, leiaute: &str) -> Result<Self, ErroNfse> {
        let l = leiaute.trim();
        if !LEIAUTES.contains(&l) {
            return Err(ErroNfse::novo(
                "leiaute",
                format!("leiaute desconhecido: {l} (use {})", LEIAUTES.join(", ")),
            ));
        }
        let nt009 = l == LEIAUTE_NT009;
        self.leiaute = if nt009 { LEIAUTE_NT009 } else { LEIAUTE_AUTO }.into();
        if self.ambiente == 1 && !self.sefin_proprio {
            self.sefin = if nt009 {
                SEFIN_PRODUCAO_102
            } else {
                SEFIN_PRODUCAO
            }
            .into();
        }
        Ok(self)
    }

    /// Em producao, o leiaute 1.02 so' vai aos endpoints 1.02, e o 1.01 aos em uso.
    fn producao_102(&self) -> bool {
        self.ambiente == 1 && self.leiaute == LEIAUTE_NT009
    }

    /// Sobrepoe a base do ADN (servidor de teste local). Passa pelo mesmo conferidor da base da Sefin: `https`, ou `http` so' no
    /// proprio computador.
    ///
    /// # Errors
    ///
    /// [`ErroNfse`] se o endereco nao serve.
    pub fn com_adn(mut self, base: &str) -> Result<Self, ErroNfse> {
        self.adn = base_segura(base)?;
        Ok(self)
    }

    pub(super) async fn chamar(
        &self,
        metodo: &str,
        url: &str,
        corpo: Option<Value>,
        aceita: &str,
    ) -> (u16, Vec<u8>, Option<Value>, String) {
        let dados = corpo.map(|c| c.to_string().into_bytes());
        match self.transporte.enviar(metodo, url, dados, aceita).await {
            Ok((st, b)) => {
                let j = serde_json::from_slice::<Value>(&b)
                    .ok()
                    .filter(Value::is_object);
                (st, b, j, String::new())
            }
            Err(f) => (0, Vec::new(), None, f.to_string()),
        }
    }

    pub fn assinar_dps(&self, xml: &str) -> Result<String, xmldsig::ErroAssinatura> {
        xmldsig::assinar(
            xml,
            &self.certificado.chave,
            &self.certificado.cert_der,
            "infDPS",
            self.algoritmo,
            None,
        )
    }

    /// O A1 vale agora, pelo [`Self::relogio`]? Vencido (ou antes do inicio) ele nao assina a DPS nem o pedido de
    /// evento: a Sefin recusaria o certificado e nada sairia. O XML ja' assinado (reenvio de pendente) nao passa por aqui: foi assinado com
    /// o A1 valendo e a Sefin pode ter a nota.
    fn conferir_validade(&self) -> Result<(), ErroNfse> {
        match self.certificado.situacao((self.relogio)(), 0) {
            Situacao::Vencido => Err(ErroNfse::novo(
                "certificado",
                "o certificado A1 esta vencido: renove-o com a certificadora",
            )),
            Situacao::AindaNaoValido => Err(ErroNfse::novo(
                "certificado",
                "o certificado A1 ainda nao comecou a valer: confira a data e a hora do computador",
            )),
            Situacao::Valido | Situacao::VenceEmBreve => Ok(()),
        }
    }

    /// (xml_assinado, id_dps): do modelo, do XML montado ou do XML ja assinado (reenvio).
    pub fn preparar_dps(&self, dps: &Dps) -> Result<(String, String), ErroNfse> {
        let mut d = dps.clone();
        if d.ver_aplic == "rustnf" {
            d.ver_aplic = self.ver_aplic.clone();
        }
        if self.producao_102() && d.leiaute.trim() == LEIAUTE_AUTO {
            d.leiaute = LEIAUTE_NT009.into();
        }
        self.preparar_xml(&montar(&d)?)
    }

    pub fn preparar_xml(&self, xml: &str) -> Result<(String, String), ErroNfse> {
        let (id, amb, assinado, versao) = {
            let doc = xmldsig::ler(xml).map_err(|e| ErroNfse::novo("", e.0))?;
            let inf = xmldsig::achar(&doc, "infDPS")
                .filter(|n| n.attribute("Id").is_some())
                .ok_or_else(|| ErroNfse::novo("infDPS/@Id", "XML sem DPS/infDPS com Id"))?;
            let amb = inf
                .children()
                .find(|c| c.tag_name().name() == "tpAmb")
                .and_then(|c| c.text())
                .unwrap_or("")
                .to_string();
            let assinado = doc
                .descendants()
                .any(|n| n.tag_name().name() == "Signature");
            let versao = doc
                .root_element()
                .attribute("versao")
                .unwrap_or("")
                .to_string();
            (
                inf.attribute("Id").unwrap_or("").to_string(),
                amb,
                assinado,
                versao,
            )
        };
        if amb != self.ambiente.to_string() {
            return Err(ErroNfse::novo(
                "infDPS/tpAmb",
                "a DPS e' de outro ambiente que o deste cliente (E0006)",
            ));
        }
        if self.ambiente == 1 && (versao == VERSAO_NT009) != self.producao_102() {
            return Err(ErroNfse::novo(
                "DPS/@versao",
                if self.producao_102() {
                    "a DPS e' do leiaute 1.01 e este cliente usa os endpoints 1.02 de producao: monte a DPS no leiaute nt009 (ou use o leiaute auto)"
                } else {
                    "a DPS e' do leiaute 1.02 e este cliente usa os endpoints 1.01 de producao: escolha o leiaute nt009 no cliente (sefin.leiaute) ou monte a DPS no leiaute producao"
                },
            ));
        }
        let xml = if assinado {
            xml.to_string()
        } else {
            self.conferir_validade()?;
            self.assinar_dps(xml)
                .map_err(|e| ErroNfse::novo("", format!("Nao foi possivel assinar a DPS: {e}")))?
        };
        Ok((xml, id))
    }

    /// Monta, assina UMA vez, envia e, se a resposta se perder, descobre se a nota saiu.
    pub async fn emitir(&self, dps: &Dps) -> Resultado {
        match self.preparar_dps(dps) {
            Ok((x, id)) => self.enviar_dps(x, id).await,
            Err(e) => Resultado::novo(Status::Erro, e.to_string()),
        }
    }

    /// Reenvio do MESMO XML (Pendente/Indisponivel). Idempotente: o SEFIN deduplica pelo Id.
    pub async fn reenviar(&self, xml_assinado: &str) -> Resultado {
        match self.preparar_xml(xml_assinado) {
            Ok((x, id)) => self.enviar_dps(x, id).await,
            Err(e) => Resultado::novo(Status::Erro, e.to_string()),
        }
    }

    async fn enviar_dps(&self, xml: String, id: String) -> Resultado {
        let (st, _, corpo, rede) = self
            .chamar(
                "POST",
                &format!("{}/nfse", self.sefin),
                Some(json!({"dpsXmlGZipB64": compactar(&xml)})),
                "application/json",
            )
            .await;
        if (st == 200 || st == 201)
            && corpo.as_ref().is_some_and(|c| {
                c.get("chaveAcesso").is_some() || c.get("nfseXmlGZipB64").is_some()
            })
        {
            return self.autorizada(corpo.expect("conferido"), xml, id, st);
        }
        let (erros, alertas) = corpo.as_ref().map(mensagens).unwrap_or_default();
        let codigos: Vec<&str> = erros.iter().map(|e| e.codigo.as_str()).collect();
        let transitoria = codigos.iter().any(|c| TRANSITORIAS.contains(c));
        let ja_existe = codigos.contains(&JA_EXISTE);
        let base = |mut r: Resultado| {
            r.id_dps = id.clone();
            r.xml_assinado = xml.clone();
            r.http = st;
            r.corpo = corpo.clone();
            r
        };
        if corpo.is_some() && !erros.is_empty() && !transitoria && !ja_existe && st < 500 {
            let mut r = base(Resultado::novo(
                Status::Rejeitada,
                format!("O SEFIN recusou a DPS: {}", juntar(&erros)),
            ));
            r.erros = erros;
            r.alertas = alertas;
            return r;
        }
        if transitoria {
            let mut r = base(Resultado::novo(
                Status::Indisponivel,
                format!(
                    "O SEFIN esta indisponivel agora ({}). A mesma DPS pode ser reenviada depois.",
                    juntar(&erros)
                ),
            ));
            r.erros = erros;
            return r;
        }
        // 401/403 sem erro de negocio = o gateway barrou o certificado no mTLS: a DPS nao entrou, nada foi
        // emitido (o mesmo diagnostico do `testar`). Consultar a DPS com o mesmo certificado so' repetiria a recusa.
        if erros.is_empty() && (st == 401 || st == 403) {
            let mut r = base(Resultado::novo(
                Status::Rejeitada,
                format!(
                    "O SEFIN recusou o certificado (HTTP {st}): a DPS nao foi recebida e nenhuma nota foi \
                emitida. Confira o certificado (validade, CNPJ da empresa) com o teste de conexao."
                ),
            ));
            r.alertas = alertas;
            return r;
        }
        let motivo = if !rede.is_empty() {
            rede
        } else if !erros.is_empty() {
            format!("HTTP {st}: {}", juntar(&erros))
        } else {
            format!(
                "HTTP {st}{}",
                if corpo.is_some() { "" } else { " sem JSON" }
            )
        };
        let mut achou = self.consultar_dps(&id, true).await;
        if achou.status == Status::Autorizada {
            achou.xml_assinado = xml;
            achou.recuperada = true;
            achou.detalhe = format!("recuperada pela consulta da DPS depois de: {motivo}");
            achou.frase = "NFS-e autorizada (a resposta do envio se perdeu; a nota foi achada pela consulta).".into();
            return achou;
        }
        // daqui em diante a resposta do envio (erros e alertas) acompanha o desfecho: a tela mostra o motivo
        let mut r = if achou.status == Status::NaoEncontrada && ja_existe {
            Resultado::novo(
                Status::Rejeitada,
                format!(
                    "O SEFIN diz que esta serie/numero ja foi usada, mas a \
                consulta pela DPS nao achou a nota: confira a numeracao ({}).",
                    juntar(&erros)
                ),
            )
        } else if ja_existe {
            Resultado::novo(
                Status::Pendente,
                format!(
                    "O SEFIN diz que esta serie/numero ja foi usada ({}), e a consulta pela DPS nao \
                confirmou agora ({}). Consulte de novo: se a nota for desta DPS, ela e' recuperada. Reenvie a \
                MESMA DPS -- nunca emita outra com este numero.",
                    juntar(&erros),
                    achou.frase
                ),
            )
        } else if achou.status == Status::NaoEncontrada {
            Resultado::novo(
                Status::Pendente,
                format!(
                    "A DPS nao chegou ao SEFIN ({motivo}). Reenvie a MESMA DPS -- nao emita outra."
                ),
            )
        } else {
            Resultado::novo(
                Status::Pendente,
                format!(
                    "{} ({motivo}) e sem como confirmar agora. A nota pode \
                ter sido emitida: consulte de novo ou reenvie a MESMA DPS -- nunca emita outra.",
                    if st == 0 {
                        "Sem resposta do SEFIN"
                    } else {
                        "O SEFIN nao confirmou a emissao"
                    }
                ),
            )
        };
        r.erros = erros;
        r.alertas = alertas;
        r.detalhe = motivo;
        base(r)
    }

    fn autorizada(&self, corpo: Value, xml_assinado: String, id: String, st: u16) -> Resultado {
        let (_, alertas) = mensagens(&corpo);
        let mut chave = so_alnum(
            corpo
                .get("chaveAcesso")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let b64 = corpo
            .get("nfseXmlGZipB64")
            .or_else(|| corpo.get("nfseXmlGzipB64"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut nota = None;
        let mut xml_nota = String::new();
        if !b64.is_empty() {
            match descompactar(b64)
                .ok()
                .and_then(|x| ler_nfse(&x).ok().map(|n| (x, n)))
            {
                Some((x, n)) => {
                    if let Some(falta) = nfse_incompleta(&n, &chave, leiaute_100(&x)) {
                        let mut r = Resultado::novo(
                            Status::Pendente,
                            format!(
                                "O SEFIN respondeu autorizado, mas a NFS-e veio incompleta ({falta}): \
                                a nota nao foi guardada; consulte a nota pela chave."
                            ),
                        );
                        r.chave = if chave.is_empty() {
                            so_alnum(&n.chave)
                        } else {
                            chave
                        };
                        r.id_dps = id;
                        r.xml_assinado = xml_assinado;
                        r.http = st;
                        r.corpo = Some(corpo);
                        return r;
                    }
                    if chave.is_empty() {
                        chave = n.chave.clone();
                    }
                    xml_nota = x;
                    nota = Some(n);
                }
                None => {
                    let mut r = Resultado::novo(
                        Status::Pendente,
                        "O SEFIN respondeu autorizado, mas a NFS-e veio ilegivel: \
                        consulte a nota pela chave.",
                    );
                    r.chave = chave;
                    r.id_dps = id;
                    r.xml_assinado = xml_assinado;
                    r.http = st;
                    r.corpo = Some(corpo);
                    return r;
                }
            }
        }
        let num = nota
            .as_ref()
            .map(|n| n.numero.clone())
            .filter(|n| !n.is_empty());
        let mut r = Resultado::novo(
            Status::Autorizada,
            match num {
                Some(n) => format!("NFS-e autorizada: numero {n}."),
                None => "NFS-e autorizada.".into(),
            },
        );
        r.chave = chave;
        r.id_dps = corpo
            .get("idDps")
            .or_else(|| corpo.get("idDPS"))
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or(id);
        r.nfse = nota;
        r.xml_assinado = xml_assinado;
        r.xml_retorno = xml_nota;
        r.alertas = alertas;
        r.http = st;
        r.corpo = Some(corpo);
        r
    }

    fn falha_consulta(
        st: u16,
        corpo: Option<Value>,
        rede: String,
        consulta: Consulta,
    ) -> Resultado {
        let o_que = consulta.o_que();
        let (erros, _) = corpo.as_ref().map(mensagens).unwrap_or_default();
        let mut r = if st == 0 {
            Resultado::novo(
                Status::Pendente,
                format!("Sem resposta do SEFIN ao {o_que} ({rede})."),
            )
        } else if st == 404 && corpo.as_ref().is_some_and(|c| e_404_da_sefin(consulta, c)) {
            Resultado::novo(Status::NaoEncontrada, format!("Nao encontrado ao {o_que}."))
        } else if st == 404 {
            Resultado::novo(
                Status::Erro,
                format!(
                    "Falha ao {o_que}: veio um HTTP 404 que nao e' da Sefin (pode ser de um proxy ou antivirus da rede), e ele \
                nao confirma que nao existe. Confira a internet e consulte de novo."
                ),
            )
        } else {
            let m = if erros.is_empty() {
                format!("HTTP {st}")
            } else {
                juntar(&erros)
            };
            Resultado::novo(Status::Erro, format!("Falha ao {o_que}: {m}"))
        };
        r.erros = erros;
        r.http = st;
        r.corpo = corpo;
        r.detalhe = rede;
        r
    }

    /// `GET /dps/{id}` devolve SO' a chave; com `com_nota` busca a NFS-e pela chave.
    ///
    /// O `id_dps` precisa ter a forma do Id da DPS (45 posicoes); fora dela volta `Erro` sem tocar a rede.
    pub async fn consultar_dps(&self, id_dps: &str, com_nota: bool) -> Resultado {
        let id = id_dps.trim();
        if !casa_id_dps(id) {
            let mut r = Resultado::novo(
                Status::Erro,
                "O Id da DPS tem 45 posicoes: DPS + municipio(7) + tipo de inscricao(1) + inscricao(14) + serie(5) + numero(15).",
            );
            r.id_dps = id.into();
            return r;
        }
        // a rota quer os 42 caracteres SEM o prefixo `DPS` (o Id inteiro volta 400 E2400 "O ID da DPS deve conter 42
        // numeros" na Sefin real); `casa_id_dps` garante o prefixo
        let (st, _, corpo, rede) = self
            .chamar(
                "GET",
                &format!("{}/dps/{}", self.sefin, &id[3..]),
                None,
                "application/json",
            )
            .await;
        let chave = if st == 200 {
            so_alnum(
                corpo
                    .as_ref()
                    .and_then(|c| c.get("chaveAcesso"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            )
        } else {
            String::new()
        };
        if chave.is_empty() {
            let mut r = if st == 200 {
                let mut r = Resultado::novo(
                    Status::Erro,
                    "Falha ao consultar a DPS: a resposta (HTTP 200) veio sem a chave da nota, e isso nao confirma que ela nao \
                    existe. Consulte de novo.",
                );
                // sem o HTTP, o erro passaria por recusa local, de quem nem saiu para a rede
                r.http = st;
                r.corpo = corpo;
                r
            } else {
                Self::falha_consulta(st, corpo, rede, Consulta::Dps)
            };
            r.id_dps = id.into();
            return r;
        }
        if !com_nota {
            let mut r = Resultado::novo(Status::Autorizada, "Ha NFS-e para esta DPS.");
            r.chave = chave;
            r.id_dps = id.into();
            return r;
        }
        let mut nota = self.consultar_nfse(&chave).await;
        nota.id_dps = id.into();
        if nota.status != Status::Autorizada {
            let mut r = Resultado::novo(
                Status::Autorizada,
                "Ha NFS-e para esta DPS (o XML da nota nao veio agora; consulte pela chave).",
            );
            r.chave = chave;
            r.id_dps = id.into();
            r.detalhe = nota.detalhe;
            return r;
        }
        nota
    }

    /// `GET /nfse/{chave}`.
    pub async fn consultar_nfse(&self, chave: &str) -> Resultado {
        let ch = so_alnum(chave);
        if ch.len() != 50 {
            return Resultado::novo(Status::Erro, "Chave da NFS-e Nacional tem 50 posicoes.");
        }
        let (st, _, corpo, rede) = self
            .chamar(
                "GET",
                &format!("{}/nfse/{ch}", self.sefin),
                None,
                "application/json",
            )
            .await;
        if st == 200
            && corpo
                .as_ref()
                .is_some_and(|c| c.get("nfseXmlGZipB64").is_some())
        {
            let mut r =
                self.autorizada(corpo.expect("conferido"), String::new(), String::new(), st);
            if r.chave.is_empty() {
                r.chave = ch;
            } else if so_alnum(&r.chave) != ch {
                // a nota de outra chave nao diz nada da que se perguntou
                let mut e = Resultado::novo(
                    Status::Erro,
                    format!(
                        "A Sefin respondeu com a nota de outra chave ({}): consulte de novo.",
                        r.chave
                    ),
                );
                e.chave = ch;
                return e;
            }
            return r;
        }
        let mut r = Self::falha_consulta(st, corpo, rede, Consulta::Nota);
        r.chave = ch;
        r
    }

    /// Assina o pedRegEvento e manda em `POST /nfse/{chave}/eventos`; sem resposta, consulta o evento antes. Com o A1
    /// fora da validade volta `Erro` sem assinar nem tocar a rede, e a frase manda consultar a nota se um pedido igual
    /// ficou sem resposta antes.
    pub async fn registrar_evento(&self, pedido: &Pedido) -> Resultado {
        if self.ambiente == 1 {
            let v102 = pedido.xml.contains(&format!("versao=\"{VERSAO_NT009}\""));
            if v102 != self.producao_102() {
                let mut r = Resultado::novo(
                    Status::Erro,
                    if self.producao_102() {
                        "o pedido de evento e' do leiaute 1.01 e este cliente usa os endpoints 1.02 de producao"
                    } else {
                        "o pedido de evento e' do leiaute 1.02 e este cliente usa os endpoints 1.01 de producao"
                    }
                    .to_string(),
                );
                r.chave = pedido.chave.clone();
                return r;
            }
        }
        if let Err(e) = self.conferir_validade() {
            let mut r = Resultado::novo(
                Status::Erro,
                format!(
                    "{e}. Nada foi enviado agora; se um pedido igual ficou sem resposta antes, consulte a nota: ele pode ter sido registrado"
                ),
            );
            r.chave = pedido.chave.clone();
            return r;
        }
        let xml = match xmldsig::assinar(
            &pedido.xml,
            &self.certificado.chave,
            &self.certificado.cert_der,
            "infPedReg",
            self.algoritmo,
            None,
        ) {
            Ok(x) => x,
            Err(e) => {
                let mut r = Resultado::novo(
                    Status::Erro,
                    format!("Nao foi possivel assinar o pedido: {e}"),
                );
                r.chave = pedido.chave.clone();
                return r;
            }
        };
        let (st, _, corpo, rede) = self
            .chamar(
                "POST",
                &format!("{}/nfse/{}/eventos", self.sefin, pedido.chave),
                Some(json!({"pedidoRegistroEventoXmlGZipB64": compactar(&xml)})),
                "application/json",
            )
            .await;
        let b64 = corpo
            .as_ref()
            .and_then(|c| {
                c.get("eventoXmlGZipB64")
                    .or_else(|| c.get("eventoXmlGzipB64"))
            })
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if (st == 200 || st == 201) && !b64.is_empty() {
            let mut r = Resultado::novo(
                Status::Registrado,
                format!("Evento {} registrado.", pedido.tipo),
            );
            r.chave = pedido.chave.clone();
            r.xml_assinado = xml;
            // registrado e' registrado; mas o XML do evento que nao abre nao some calado: a frase manda busca-lo de novo
            match descompactar(&b64) {
                Ok(x) => r.xml_retorno = x,
                Err(_) => r.frase.push_str(
                    " O XML do evento veio ilegivel na resposta: consulte o evento para guardar a prova.",
                ),
            }
            r.http = st;
            r.corpo = corpo;
            return r;
        }
        let (erros, alertas) = corpo.as_ref().map(mensagens).unwrap_or_default();
        if corpo.is_some()
            && !erros.is_empty()
            && st < 500
            && !erros
                .iter()
                .any(|e| TRANSITORIAS.contains(&e.codigo.as_str()))
        {
            let mut r = Resultado::novo(
                Status::Rejeitada,
                format!("O SEFIN recusou o evento: {}", juntar(&erros)),
            );
            r.chave = pedido.chave.clone();
            r.xml_assinado = xml;
            r.erros = erros;
            r.alertas = alertas;
            r.http = st;
            r.corpo = corpo;
            return r;
        }
        if let Some(mut achou) = self.achar_registrado(pedido).await {
            achou.status = Status::Registrado;
            achou.recuperada = true;
            achou.xml_assinado = xml;
            achou.frase = format!(
                "Evento {} registrado (achado pela consulta depois de a resposta se perder).",
                pedido.tipo
            );
            return achou;
        }
        let motivo = if rede.is_empty() {
            format!("HTTP {st}")
        } else {
            rede
        };
        let mut r = Resultado::novo(
            Status::Pendente,
            format!(
                "Sem confirmacao do evento ({motivo}). Consulte a nota ou reenvie o MESMO pedido."
            ),
        );
        r.chave = pedido.chave.clone();
        r.xml_assinado = xml;
        r.http = st;
        r.detalhe = motivo;
        r
    }

    /// O pedido ja esta registrado? O SEFIN numera os eventos de um mesmo tipo (um 101103 pode vir depois de outro
    /// ja decidido), entao o evento da sequencia 1 pode ser de um pedido anterior. Percorre as sequencias do tipo
    /// ate a primeira que nao existe e so' aceita o evento que traz o mesmo `dhEvento` do pedido (o pedido assinado
    /// segue dentro do evento registrado).
    async fn achar_registrado(&self, pedido: &Pedido) -> Option<Resultado> {
        let enviado = ler_evento(&pedido.xml).ok()?.data_evento;
        if enviado.is_empty() {
            return None;
        }
        for sequencia in 1..=SEQUENCIAS_CONFERIDAS {
            let r = self
                .consultar_evento(&pedido.chave, &pedido.tipo, sequencia)
                .await;
            if r.status != Status::Ok {
                return None;
            }
            if ler_evento(&r.xml_retorno).is_ok_and(|e| e.data_evento == enviado) {
                return Some(r);
            }
        }
        None
    }

    /// 101101. Autor = documento do A1 (E0812/E0815: tem de ser o mesmo).
    pub async fn cancelar(&self, chave: &str, motivo: &str, justificativa: &str) -> Resultado {
        self.registrar(eventos::CANCELAMENTO, chave, motivo, justificativa)
            .await
    }

    /// Monta, assina e registra um evento que o contribuinte pode pedir (`tipo` e' o `tpEvento`). Autor = documento
    /// do A1. Tipo desconhecido, de outro autor ou com motivo fora da regra volta `Erro` sem tocar a rede.
    pub async fn registrar(
        &self,
        tipo: &str,
        chave: &str,
        motivo: &str,
        justificativa: &str,
    ) -> Resultado {
        // E1843: o dhEvento nao pode passar do recebimento na Sefin; recua a folga, como o dhEmi
        let dh_evento = super::base::folga_de(
            (self.relogio)(),
            self.folga_relogio_s,
            super::base::brasilia(),
        );
        match eventos::montar(&eventos::DadosEvento {
            tipo,
            chave,
            autor: self.certificado.documento(),
            motivo,
            justificativa,
            ambiente: self.ambiente,
            ver_aplic: &self.ver_aplic,
            leiaute: &self.leiaute,
            dh_evento: Some(&dh_evento),
        }) {
            Ok(p) => self.registrar_evento(&p).await,
            Err(e) => {
                let mut r = Resultado::novo(Status::Erro, e.to_string());
                r.chave = so_alnum(chave);
                r
            }
        }
    }

    /// `GET /nfse/{chave}/eventos/{tipo}/{seq}`.
    ///
    /// `Ok` so' quando o evento devolvido e' mesmo o da chave e do tipo pedidos; outro evento, ou um corpo que nao e'
    /// um evento, volta `Erro`. Chave, tipo (6 digitos) ou sequencia (a partir de 1) fora da forma voltam `Erro` sem
    /// tocar a rede.
    pub async fn consultar_evento(&self, chave: &str, tipo: &str, sequencia: u32) -> Resultado {
        let ch = so_alnum(chave);
        if ch.len() != 50
            || tipo.len() != 6
            || !tipo.bytes().all(|b| b.is_ascii_digit())
            || sequencia == 0
        {
            let mut r = Resultado::novo(
                Status::Erro,
                "Consulta de evento: a chave tem 50 posicoes, o tipo 6 digitos e a sequencia comeca em 1.",
            );
            r.chave = ch;
            return r;
        }
        let (st, _, corpo, rede) = self
            .chamar(
                "GET",
                &format!("{}/nfse/{ch}/eventos/{tipo}/{sequencia}", self.sefin),
                None,
                "application/json",
            )
            .await;
        let b64 = corpo
            .as_ref()
            .map(|c| xml_do_evento(c, tipo, sequencia))
            .unwrap_or_default();
        if st == 200 && b64.is_empty() {
            // antes caia na falha da consulta: "Falha ao consultar o evento: HTTP 200"
            let mut r = Resultado::novo(
                Status::Erro,
                "O SEFIN respondeu sem o evento pedido (corpo ilegivel ou sem o XML do evento).",
            );
            r.chave = ch;
            r.http = st;
            r.corpo = corpo;
            return r;
        }
        if st == 200 {
            let xml = descompactar(&b64).unwrap_or_default();
            let confere =
                ler_evento(&xml).is_ok_and(|e| so_alnum(&e.chave) == ch && e.tipo == tipo);
            let mut r = if confere {
                Resultado::novo(Status::Ok, format!("Evento {tipo} registrado na nota."))
            } else {
                Resultado::novo(
                    Status::Erro,
                    "O SEFIN respondeu com um evento que nao e' o pedido (outra nota, outro tipo ou ilegivel).",
                )
            };
            r.chave = ch;
            r.xml_retorno = xml;
            r.http = st;
            r.corpo = corpo;
            return r;
        }
        let mut r = Self::falha_consulta(st, corpo, rede, Consulta::Evento);
        r.chave = ch;
        r
    }

    /// A nota perdeu o valor ([`eventos::TIRAM_DE_VALOR`])? Ok = sim, com o evento; NaoEncontrada = a Sefin respondeu que
    /// nenhum deles existe; outro status = nao deu para saber.
    pub async fn cancelada(&self, chave: &str) -> Resultado {
        let [primeiro, outros @ ..] = eventos::TIRAM_DE_VALOR;
        let mut r = self.consultar_evento(chave, primeiro, 1).await;
        for tipo in outros {
            if r.status != Status::NaoEncontrada {
                break;
            }
            r = self.consultar_evento(chave, tipo, 1).await;
        }
        r
    }

    /// Botao Testar: A1 valido + SEFIN aceita o mTLS (consulta de chave inexistente: resposta de NEGOCIO = ok). Toda resposta
    /// da Sefin traz o `tipoAmbiente` em numero; o JSON sem ele e' de um proxy, e nao diz nada do certificado.
    pub async fn testar(&self) -> (bool, String) {
        let t = self.certificado.testar(
            None,
            chrono::Utc::now(),
            crate::assinatura::cert_a1::AVISO_DIAS,
        );
        if !t.ok {
            return (false, t.frase);
        }
        let (st, _, corpo, rede) = self
            .chamar(
                "GET",
                &format!("{}/nfse/{}", self.sefin, "0".repeat(50)),
                None,
                "application/json",
            )
            .await;
        if st == 0 {
            return (false, format!("Sem conexao com o SEFIN ({rede})."));
        }
        if st == 401 || st == 403 {
            return (false, format!("O SEFIN recusou o certificado (HTTP {st})."));
        }
        let da_sefin = corpo
            .as_ref()
            .and_then(|c| c.get("tipoAmbiente"))
            .is_some_and(Value::is_u64);
        if !da_sefin {
            return (false, format!("Resposta inesperada do SEFIN (HTTP {st})."));
        }
        let mut frase = "Conexao com o SEFIN ok, certificado aceito.".to_string();
        if !t.avisos.is_empty() {
            frase.push(' ');
            frase.push_str(&t.avisos.join(" "));
        }
        (true, frase)
    }
}
