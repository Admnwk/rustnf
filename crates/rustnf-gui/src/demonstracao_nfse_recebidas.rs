// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O Ambiente de Dados Nacional (ADN) de teste: o que ele responde quando a janela busca as NFS-e RECEBIDAS. Sem rede.
//!
//! Quem responde e' o cliente de verdade da biblioteca (`ClienteNfse`), sobre um transporte de teste: o cursor, o descarte de
//! NSU repetido, a espera de uma hora depois de uma busca em dia e a leitura de cada documento sao os de producao, e o
//! que o transporte devolve tem o formato da API (`LoteDFe` com o XML em GZip e Base64). As notas sao as que a
//! demonstracao da NFS-e ja sabe montar (`nfse_autorizada`).
//!
//! O ADN de teste tem uma lista fixa de documentos (o NSU e' a posicao na lista, de 1 em diante). A pasta de ensaio ganha
//! os primeiros (a SEMENTE); o resto so' aparece quando a janela busca de verdade, e e' o que a demonstracao chama de "notas
//! novas": uma nota que a empresa contratou, uma emitida em nome dela por outro sistema (com a DPS de numero acima do
//! proximo, para o aviso da numeracao) e o cancelamento de uma nota que a pasta ja tinha.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, FixedOffset, Offset as _, SecondsFormat, Utc};
use rustnf::assinatura::cert_a1;
use rustnf::nfse::adn::{CursorAdn, DesfechoAdn, DocAdn, ResultadoAdn};
use rustnf::nfse::compactar;
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Transporte};
use rustnf::nfse::Dps;
use rustnf_app::config::Config;
use rustnf_app::emissao::Emissor;
use rustnf_app::notas::{ErroNotas, Notas};
use rustnf_app::recebidas::{self as app};
use serde_json::{json, Value};

use crate::demonstracao::nfse_autorizada;

/// Um prestador de fora (CPF ficticio).
const PRESTADOR_A: (&str, &str) = ("12345678909", "ELETRICISTA AVULSO DE ENSAIO");
/// Outro prestador de fora (CPF ficticio).
const PRESTADOR_B: (&str, &str) = ("52998224725", "ENCANADOR AVULSO DE ENSAIO");

/// O que o ADN de teste responde a "buscar notas novas".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoteiroNfseRecebidas {
    /// Entrega as notas novas (o padrao): tres documentos, e depois a fila esta em dia.
    #[default]
    Normal,
    /// O ADN ja pediu para esperar uma hora (a pasta de ensaio nasce com a espera): o botao fica desligado ate la.
    Espera,
    /// Nao ha nada de novo.
    Vazio,
}

/// O roteiro de `--nfse-recebidas`.
#[must_use]
pub fn roteiro_nfse_recebidas_do_nome(nome: &str) -> Option<RoteiroNfseRecebidas> {
    match nome {
        "normal" => Some(RoteiroNfseRecebidas::Normal),
        "espera" => Some(RoteiroNfseRecebidas::Espera),
        "vazio" => Some(RoteiroNfseRecebidas::Vazio),
        _ => None,
    }
}

/// Um documento da fila do ADN de teste.
#[derive(Debug, Clone)]
struct DocDeTeste {
    chave: String,
    tipo: &'static str,
    tipo_evento: Option<&'static str>,
    xml: String,
}

impl DocDeTeste {
    fn item(&self, nsu: usize) -> Value {
        json!({
            "NSU": nsu,
            "ChaveAcesso": self.chave,
            "TipoDocumento": self.tipo,
            "TipoEvento": self.tipo_evento,
            "ArquivoXml": compactar(&self.xml),
            "DataHoraGeracao": "2026-11-28T09:30:00-03:00",
        })
    }
}

#[derive(Debug, Default)]
struct Fila {
    roteiro: RoteiroNfseRecebidas,
    docs: Vec<DocDeTeste>,
    /// Quantos documentos a pasta de ensaio recebe na semeadura (os NSU de 1 a `semente`).
    semente: usize,
    /// A semeadura esta em curso: so' a semente aparece.
    semeando: bool,
    /// As URLs chamadas, em ordem.
    chamadas: Vec<String>,
}

impl Fila {
    fn visiveis(&self) -> usize {
        if self.semeando || self.roteiro == RoteiroNfseRecebidas::Vazio {
            self.semente.min(self.docs.len())
        } else {
            self.docs.len()
        }
    }
}

fn agora_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn lote(itens: Vec<Value>) -> (u16, Vec<u8>) {
    let v = json!({
        "StatusProcessamento": "DOCUMENTOS_LOCALIZADOS",
        "LoteDFe": itens,
        "Alertas": [],
        "Erros": [],
        "VersaoAplicativo": "demonstracao",
        "DataHoraProcessamento": agora_iso(),
    });
    (200, v.to_string().into_bytes())
}

fn nenhum(codigo: &str) -> (u16, Vec<u8>) {
    let v = json!({
        "StatusProcessamento": "REJEICAO",
        "LoteDFe": null,
        "Alertas": [],
        "Erros": [{"Codigo": codigo, "Descricao": "Nenhum documento localizado."}],
        "DataHoraProcessamento": agora_iso(),
    });
    (404, v.to_string().into_bytes())
}

/// O transporte de teste do ADN: responde pela lista de documentos.
#[derive(Clone, Default)]
struct TransporteAdn {
    fila: Arc<Mutex<Fila>>,
}

#[async_trait]
impl Transporte for TransporteAdn {
    async fn enviar(
        &self,
        _metodo: &str,
        url: &str,
        _corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        let mut f = self
            .fila
            .lock()
            .map_err(|_| FalhaRede::Rede("a fila de ensaio travou".into()))?;
        f.chamadas.push(url.to_string());
        let nsu: usize = url
            .split("/DFe/")
            .nth(1)
            .map(|r| {
                r.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        let visiveis = f.visiveis();
        if url.contains("lote=false") {
            // um NSU so' (lacuna): nao ha lacuna nesta lista, mas a API responde
            return Ok(match nsu.checked_sub(1).and_then(|i| f.docs.get(i)) {
                Some(d) if nsu <= visiveis => lote(vec![d.item(nsu)]),
                _ => nenhum("E2230"),
            });
        }
        let itens: Vec<Value> = f
            .docs
            .iter()
            .enumerate()
            .map(|(i, d)| (i + 1, d))
            .filter(|(n, _)| *n > nsu && *n <= visiveis)
            .take(50)
            .map(|(n, d)| d.item(n))
            .collect();
        Ok(if itens.is_empty() {
            nenhum("E2220")
        } else {
            lote(itens)
        })
    }
}

/// O que grava cada lote e o cursor novo (a aplicacao grava os dois juntos).
pub(crate) type Gravar<'g> =
    &'g mut (dyn for<'a, 'b> FnMut(&'a [DocAdn], &'b CursorAdn) -> Result<(), ErroNotas> + Send);

/// O ADN de teste: o cliente real da biblioteca sobre o transporte de teste, para o `EmissorDemonstracao` responder as
/// buscas das NFS-e recebidas.
#[derive(Clone)]
pub struct AdnDemonstracao {
    cliente: Arc<ClienteNfse<TransporteAdn>>,
    fila: Arc<Mutex<Fila>>,
    titular: String,
}

impl std::fmt::Debug for AdnDemonstracao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdnDemonstracao")
            .field("titular", &self.titular)
            .finish_non_exhaustive()
    }
}

impl AdnDemonstracao {
    /// O ADN de teste do `titular` (o documento do certificado, que e' o do emitente da configuracao), no `ambiente` (1
    /// producao, 2 producao restrita), com o `roteiro`.
    ///
    /// # Errors
    ///
    /// A frase do que falhou (certificado de ensaio, cliente).
    pub fn novo(
        ambiente: u8,
        titular: &str,
        roteiro: RoteiroNfseRecebidas,
    ) -> Result<Self, String> {
        let pfx = cert_a1::gerar_teste(
            titular,
            "TITULAR DE ENSAIO",
            "ensaio",
            30,
            true,
            false,
            Utc::now(),
        )
        .map_err(|e| e.to_string())?;
        let certificado = cert_a1::carregar(&pfx, "ensaio").map_err(|e| e.to_string())?;
        let transporte = TransporteAdn::default();
        let fila = Arc::clone(&transporte.fila);
        if let Ok(mut f) = fila.lock() {
            f.roteiro = roteiro;
        }
        let cliente = ClienteNfse::com_transporte(certificado, ambiente, None, transporte)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cliente: Arc::new(cliente),
            fila,
            titular: titular.to_string(),
        })
    }

    /// O documento do titular do certificado.
    #[must_use]
    pub fn titular(&self) -> String {
        self.titular.clone()
    }

    /// Quantas vezes o ADN de teste foi chamado (nenhuma, se a janela respeitou a espera).
    #[must_use]
    pub fn chamadas(&self) -> usize {
        self.fila.lock().map_or(0, |f| f.chamadas.len())
    }

    /// Zera a conta das chamadas (os testes contam so' o que vem depois da semeadura).
    pub fn zerar_chamadas(&self) {
        if let Ok(mut f) = self.fila.lock() {
            f.chamadas.clear();
        }
    }

    /// Le do ADN de teste, como o `Emissor` de verdade faz.
    pub(crate) async fn sincronizar(
        &self,
        cursor: &mut CursorAdn,
        max_lotes: usize,
        gravar: Gravar<'_>,
    ) -> Result<ResultadoAdn, ErroNotas> {
        self.cliente
            .sincronizar_recebidas(cursor, max_lotes, gravar)
            .await
    }
}

/// O que o emissor de demonstracao responde quando nao ha ADN de teste: o mesmo que o padrao do `Emissor`.
pub(crate) fn sem_adn() -> ResultadoAdn {
    ResultadoAdn {
        desfecho: DesfechoAdn::Indisponivel,
        documentos: Vec::new(),
        frase: "Esta demonstracao nao le as NFS-e recebidas do ADN: nada foi consultado.".into(),
        http: 0,
        erros: Vec::new(),
        alertas: Vec::new(),
        tipo_consulta: String::new(),
        lotes: 0,
        repetidos: Vec::new(),
        irrecuperaveis: Vec::new(),
        ha_mais: false,
        detalhe: String::new(),
    }
}

/// O que a semeadura deixou: as chaves das notas de ensaio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NfseRecebidasDoEnsaio {
    /// Um servico que a empresa contratou (ja na pasta).
    pub contratada: String,
    /// Outro servico contratado, que a pasta ja tem como CANCELADO.
    pub cancelada: String,
    /// A nota emitida em nome da empresa por outro sistema (so' chega quando a janela busca).
    pub emitida_fora: String,
    /// O numero da DPS dela: acima do proximo da serie, para o aviso da numeracao.
    pub numero_fora: u64,
    /// Um servico novo que a empresa contratou (so' chega quando a janela busca).
    pub nova_contratada: String,
    /// Quantos documentos esperam a janela buscar.
    pub novos: usize,
}

fn brasilia() -> FixedOffset {
    FixedOffset::west_opt(3 * 3600).unwrap_or_else(|| Utc.fix())
}

/// A DPS de uma nota de ensaio: quem prestou, quem contratou, o numero, a serie e quantos dias atras.
fn dps_de(
    (prestador, nome_p): (&str, &str),
    (tomador, nome_t): (&str, &str),
    numero: u64,
    serie: &str,
    dias: i64,
    (descricao, valor): (&str, &str),
) -> Result<Dps, String> {
    let quando: DateTime<FixedOffset> =
        (Utc::now() - Duration::days(dias) - Duration::minutes(5)).with_timezone(&brasilia());
    serde_json::from_value(json!({
        "prestador": {"documento": prestador, "nome": nome_p, "im": "1", "op_simples": 1},
        "cmun_emissor": "3550308",
        "numero": numero,
        "serie": serie,
        "emissao": quando.to_rfc3339_opts(SecondsFormat::Secs, false),
        "competencia": quando.format("%Y-%m-%d").to_string(),
        "tomador": {"documento": tomador, "nome": nome_t},
        "servico": {"ctribnac": "140101", "descricao": descricao},
        "valores": {"servico": valor},
    }))
    .map_err(|e| e.to_string())
}

fn nota(dps: &Dps, ambiente: u8) -> Result<DocDeTeste, String> {
    let (chave, xml) = nfse_autorizada(dps, ambiente).ok_or("a nota de ensaio nao monta")?;
    Ok(DocDeTeste {
        chave,
        tipo: "NFSE",
        tipo_evento: None,
        xml,
    })
}

/// O cancelamento (evento 101101) de uma nota, como o ADN o entrega.
fn cancelamento(chave: &str, titular: &str) -> DocDeTeste {
    let autor = if titular.len() == 11 {
        "CPFAutor"
    } else {
        "CNPJAutor"
    };
    let xml = format!(
        "<evento xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infEvento Id=\"EVT{chave}101101\">\
         <nSeqEvento>1</nSeqEvento><dhProc>{agora}</dhProc>\
         <pedRegEvento versao=\"1.01\"><infPedReg Id=\"PRE{chave}101101\"><dhEvento>{agora}</dhEvento>\
         <{autor}>{titular}</{autor}><chNFSe>{chave}</chNFSe><e101101><xDesc>Cancelamento de NFS-e</xDesc></e101101>\
         </infPedReg></pedRegEvento></infEvento></evento>",
        agora = Utc::now()
            .with_timezone(&brasilia())
            .to_rfc3339_opts(SecondsFormat::Secs, false),
    );
    DocDeTeste {
        chave: chave.to_string(),
        tipo: "EVENTO",
        tipo_evento: Some("CANCELAMENTO"),
        xml,
    }
}

/// Semeia a pasta de ensaio com as NFS-e RECEBIDAS, pela mesma camada de aplicacao que a janela usa (as respostas do ADN sao de teste e
/// o certificado, um de teste gerado na hora): um servico contratado e outro contratado e cancelado. Tres documentos ficam
/// para a janela buscar ("notas novas"): um servico contratado, uma nota emitida em nome da empresa por outro sistema (com a DPS
/// de numero acima do proximo, para o aviso da numeracao) e o cancelamento do primeiro servico. Com o roteiro `espera`, a
/// pasta nasce com a espera de uma hora do ADN. Pasta que ja tem recebidas fica como esta; o ADN de teste aprende os
/// documentos de qualquer jeito.
///
/// # Errors
///
/// A frase do que falhou (configuracao incompleta, pasta que nao abre...).
pub fn semear_nfse_recebidas(
    config: &Config,
    adn: &AdnDemonstracao,
) -> Result<NfseRecebidasDoEnsaio, String> {
    let ambiente = Emissor::ambiente(&*adn.cliente);
    let titular = adn.titular();
    let pasta = config.notas.pasta.trim();
    let notas = Notas::abrir(pasta).map_err(|_| "a pasta de notas nao abre")?;
    let ja_semeada = !app::listar(&notas, &app::FiltroRecebidas::default())
        .map_err(|e| e.mensagem())?
        .is_empty();
    let serie = Some(config.emitente.serie.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("1");
    let numero_fora = notas
        .proximo_numero(serie)
        .map_err(|_| "a numeracao nao le")?
        + 12;
    let eu = (titular.as_str(), config.emitente.nome.as_str());
    let a = nota(
        &dps_de(
            PRESTADOR_A,
            eu,
            4001,
            "1",
            6,
            ("Manutencao eletrica do escritorio", "480.00"),
        )?,
        ambiente,
    )?;
    let b = nota(
        &dps_de(
            PRESTADOR_B,
            eu,
            4002,
            "1",
            4,
            ("Conserto da tubulacao do banheiro", "250.00"),
        )?,
        ambiente,
    )?;
    let nova = nota(
        &dps_de(
            PRESTADOR_A,
            eu,
            4003,
            "1",
            0,
            ("Instalacao de tomadas e luminarias", "1200.00"),
        )?,
        ambiente,
    )?;
    let fora = nota(
        &dps_de(
            eu,
            ("52998224725", "CLIENTE DE ENSAIO"),
            numero_fora,
            serie,
            1,
            ("Servico emitido por outro sistema", "900.00"),
        )?,
        ambiente,
    )?;
    let achado = NfseRecebidasDoEnsaio {
        contratada: a.chave.clone(),
        cancelada: b.chave.clone(),
        emitida_fora: fora.chave.clone(),
        numero_fora,
        nova_contratada: nova.chave.clone(),
        novos: 3,
    };
    let docs: VecDeque<DocDeTeste> = VecDeque::from([
        a.clone(),
        b.clone(),
        cancelamento(&b.chave, &titular),
        nova,
        fora,
        cancelamento(&a.chave, &titular),
    ]);
    if let Ok(mut f) = adn.fila.lock() {
        f.docs = docs.into();
        f.semente = 3;
        f.semeando = true;
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let feito = rt.block_on(async {
        if ja_semeada {
            return Ok(());
        }
        let emissor: &dyn Emissor = &*adn.cliente;
        // um lote so': a fila "tem mais" e a pasta fica sem espera; o resto e' para a janela buscar
        app::sincronizar(emissor, &notas, &config.emitente, Some(1))
            .await
            .map_err(|e| e.mensagem())?;
        if adn.roteiro() == RoteiroNfseRecebidas::Espera {
            // na segunda chamada o ADN diz "nenhum documento": o cursor ganha a espera de uma hora
            app::sincronizar(emissor, &notas, &config.emitente, Some(1))
                .await
                .map_err(|e| e.mensagem())?;
        }
        Ok::<(), String>(())
    });
    adn.com_fila(|f| f.semeando = false);
    adn.zerar_chamadas();
    feito.map(|()| achado)
}

impl AdnDemonstracao {
    fn roteiro(&self) -> RoteiroNfseRecebidas {
        self.fila
            .lock()
            .map_or(RoteiroNfseRecebidas::Normal, |f| f.roteiro)
    }

    fn com_fila(&self, f: impl FnOnce(&mut Fila)) {
        if let Ok(mut fila) = self.fila.lock() {
            f(&mut fila);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido(url_nsu: usize, lote: bool) -> String {
        format!("/contribuintes/DFe/{url_nsu}?cnpjConsulta=11222333000181&lote={lote}")
    }

    fn doc(chave: &str) -> DocDeTeste {
        DocDeTeste {
            chave: chave.into(),
            tipo: "NFSE",
            tipo_evento: None,
            xml: "<a/>".into(),
        }
    }

    fn rodar(f: impl std::future::Future<Output = ()>) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f);
    }

    async fn pedir(t: &TransporteAdn, url: &str) -> (u16, String) {
        let (st, corpo) = t
            .enviar("GET", url, None, "application/json")
            .await
            .unwrap();
        (st, String::from_utf8(corpo).unwrap())
    }

    fn transporte(roteiro: RoteiroNfseRecebidas, semeando: bool) -> TransporteAdn {
        let t = TransporteAdn::default();
        {
            let mut f = t.fila.lock().unwrap();
            f.roteiro = roteiro;
            f.docs = vec![doc("A"), doc("B"), doc("C"), doc("D")];
            f.semente = 2;
            f.semeando = semeando;
        }
        t
    }

    #[test]
    fn na_semeadura_so_aparece_a_semente_e_depois_o_resto() {
        rodar(na_semeadura());
    }

    async fn na_semeadura() {
        let t = transporte(RoteiroNfseRecebidas::Normal, true);
        let (st, corpo) = pedir(&t, &pedido(0, true)).await;
        assert_eq!(st, 200);
        assert!(
            corpo.contains("\"NSU\":2") && !corpo.contains("\"NSU\":3"),
            "{corpo}"
        );
        // depois da semeadura, a fila inteira; passado o ultimo, "nenhum documento"
        t.fila.lock().unwrap().semeando = false;
        let (_, corpo) = pedir(&t, &pedido(2, true)).await;
        assert!(
            corpo.contains("\"NSU\":3") && corpo.contains("\"NSU\":4"),
            "{corpo}"
        );
        let (st, corpo) = pedir(&t, &pedido(4, true)).await;
        assert_eq!(st, 404);
        assert!(corpo.contains("E2220"), "{corpo}");
        assert_eq!(t.fila.lock().unwrap().chamadas.len(), 3);
    }

    #[test]
    fn o_roteiro_vazio_nunca_passa_da_semente_e_a_lacuna_responde_um_nsu() {
        rodar(vazio_e_lacuna());
    }

    async fn vazio_e_lacuna() {
        let t = transporte(RoteiroNfseRecebidas::Vazio, false);
        let (st, _) = pedir(&t, &pedido(2, true)).await;
        assert_eq!(st, 404);
        let (st, corpo) = pedir(&t, &pedido(1, false)).await;
        assert_eq!(st, 200);
        assert!(corpo.contains("\"NSU\":1"), "{corpo}");
        let (st, corpo) = pedir(&t, &pedido(3, false)).await;
        assert_eq!(st, 404);
        assert!(corpo.contains("E2230"), "{corpo}");
    }

    #[test]
    fn os_nomes_dos_roteiros() {
        assert_eq!(
            roteiro_nfse_recebidas_do_nome("espera"),
            Some(RoteiroNfseRecebidas::Espera)
        );
        assert_eq!(
            roteiro_nfse_recebidas_do_nome("vazio"),
            Some(RoteiroNfseRecebidas::Vazio)
        );
        assert_eq!(
            roteiro_nfse_recebidas_do_nome("normal"),
            Some(RoteiroNfseRecebidas::Normal)
        );
        assert_eq!(roteiro_nfse_recebidas_do_nome("x"), None);
    }
}
