// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cliente dos webservices da NF-e: construcao, chamada SOAP e as operacoes `status`, `autorizar`, `retorno` e
//! `consultar`. A recuperacao da nota cuja resposta se perdeu esta em `fluxo`.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Utc};

use super::erro::ErroSefaz;
use super::fluxo::{rejeicao, Ctx};
use super::pedidos::{self, conferir_nfe, NfeConferida};
use super::resposta::{self, Retorno};
use super::resultado::{com_ponto, Desfecho, Resultado, SituacaoServico, StatusServico};
use super::svc::{self, Svc};
use super::tabela::{self, Servico};
use super::transporte::{Transporte, TransporteHttps};
use crate::assinatura::cert_a1::Certificado;
use crate::nfe::cstat;
use crate::nfe::vigencias::{self, Ambiente};

/// Quanto o cliente espera, no maximo, pelo tempo medio que a SEFAZ informa no recibo (a SEFAZ pode dizer qualquer
/// valor; o cliente nao dorme minutos por causa dele).
pub(super) const ESPERA_MAXIMA_RECIBO: Duration = Duration::from_secs(30);

/// Marca do destino que pede a tabela de enderecos da NFC-e em vez da da NF-e (`NFCE:SP`).
const PREFIXO_NFCE: &str = "NFCE:";

/// A SVRS na tabela da NFC-e: onde vao os eventos de apuracao do IBS/CBS da NFC-e (NT 2026.011 v1.00, item 2.1), seja
/// qual for o autorizador da NFC-e na UF.
pub(super) const NFCE_SVRS: &str = "NFCE:SVRS";

/// Parametros do cliente (um por emitente/UF/ambiente).
#[derive(Debug, Clone)]
pub struct Config {
    /// UF do emitente (sigla ou codigo IBGE): escolhe o autorizador e vai no `consStatServ`.
    pub uf: String,
    /// Producao ou homologacao.
    pub ambiente: Ambiente,
    /// Tempo limite de uma chamada (o transporte real o usa).
    pub timeout: Duration,
    /// Quantas vezes `retorno` consulta o recibo antes de devolver `EmProcessamento` (no minimo 1).
    pub tentativas: usize,
    /// Espera entre as consultas do recibo (no minimo 1 s: consulta em rajada leva a rejeicao 656).
    pub intervalo: Duration,
    /// Endereco que sobrepoe o da tabela para o servico (servidor de teste local): `https`, ou `http` so' em `127.0.0.1`,
    /// `localhost` ou `[::1]`.
    pub urls: BTreeMap<Servico, String>,
    /// Emitente SEM inscricao estadual (contribuinte exclusivo do IBS/CBS, NT 2026.007 v1.12): a NF-e 55 dele e' da
    /// SVRS (C17-11, rejeicao 166 em outra autorizadora) e os eventos dele tambem (1P10-40, rejeicao 188), salvo a
    /// serie 890-919. O do Rio Grande do Sul usa a SEFAZ-RS (nota do item 2 da v1.12). Status, consulta e inutilizacao a
    /// NT nao diz: vao aonde a nota esta. A nota que se conhece decide por ela: ver [`ClienteSefaz::lembrar_a_nota`].
    pub sem_ie: bool,
}

impl Config {
    /// Configuracao padrao: 60 s de tempo limite, 5 consultas do recibo a cada 3 s, enderecos da tabela.
    #[must_use]
    pub fn novo(uf: &str, ambiente: Ambiente) -> Self {
        Config {
            uf: uf.to_string(),
            ambiente,
            timeout: Duration::from_secs(60),
            tentativas: 5,
            intervalo: Duration::from_secs(3),
            urls: BTreeMap::new(),
            sem_ie: false,
        }
    }
}

/// Serie da NF-e avulsa (890 a 919): fica fora do 1P10-40 (NT 2026.007 v1.11, excecao 1) e da SVRS do emitente sem IE.
fn serie_avulsa(serie: u32) -> bool {
    (890..920).contains(&serie)
}

/// O `cUF` do Rio Grande do Sul, como a chave o traz.
const CUF_RS: &str = "43";

/// A autorizadora diz que o endereco nao e' o desta nota: a UF que ela nao atende (410), a nota (166) e o evento (188) do
/// emitente sem IE fora do lugar. Nada ficou registrado nela.
pub(super) fn endereco_errado(cstat: &str) -> bool {
    matches!(cstat, "166" | "188" | "410")
}

/// Endereco do governo (`.gov.br`), e nao um servidor de teste.
fn oficial(url: &str) -> bool {
    let resto = url.split_once("://").map_or(url, |(_, r)| r);
    let fim = resto.find(['/', ':', '?']).unwrap_or(resto.len());
    resto[..fim].to_ascii_lowercase().ends_with(".gov.br")
}

/// O grupo `emit` da NF-e nao tem `IE` (contribuinte exclusivo do IBS/CBS). `IEST` nao conta.
/// Le o XML (antes procurava o texto `<IE>`, e o XML com prefixo de namespace, `<ns:IE>`, saia "sem IE").
fn emit_sem_ie(nfe: &str) -> Result<bool, ErroSefaz> {
    let falta = || ErroSefaz::novo("XML da NF-e sem o grupo emit", "emit");
    let doc = roxmltree::Document::parse(nfe).map_err(|_| falta())?;
    let emit = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "emit")
        .ok_or_else(falta)?;
    Ok(!emit
        .children()
        .any(|n| n.is_element() && n.tag_name().name() == "IE"))
}

/// O `resNFe` da nota recebida diz a IE do emitente na raiz; `None` = nao e' um `resNFe`.
fn resumo_sem_ie(xml: &str) -> Option<bool> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let raiz = doc.root_element();
    (raiz.tag_name().name() == "resNFe").then(|| {
        !raiz
            .children()
            .any(|n| n.is_element() && n.tag_name().name() == "IE")
    })
}

// O relogio do cliente (troca-se no teste).
type Relogio = Box<dyn Fn() -> DateTime<Utc> + Send + Sync>;
// O "dormir" do cliente: recebe quanto esperar (troca-se no teste).
type Dormir = Box<dyn Fn(Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// A chamada que nao voltou com um retorno legivel.
pub(super) struct SemResposta {
    /// So' para o registro.
    pub(super) detalhe: String,
    /// O status HTTP, quando houve resposta HTTP (sem ela, a falha de rede): a decisao olha o numero, nao o texto.
    pub(super) http: Option<u16>,
}

pub(super) enum Resp {
    Ok(Retorno),
    Sem(SemResposta),
}

/// Cliente dos webservices da SEFAZ para a NF-e modelo 55.
pub struct ClienteSefaz<T: Transporte> {
    pub(super) uf: &'static str,
    pub(super) ambiente: Ambiente,
    pub(super) tentativas: usize,
    pub(super) intervalo: Duration,
    pub(super) sem_ie: bool,
    /// As chaves das notas em que a IE do emitente e' o contrario de `sem_ie` (a empresa tirou ou perdeu a inscricao).
    da_outra_situacao: Mutex<BTreeSet<String>>,
    urls: BTreeMap<Servico, String>,
    transporte: T,
    pub(super) dormir: Dormir,
    relogio: Relogio,
    lote: AtomicU32,
}

impl ClienteSefaz<TransporteHttps> {
    /// Cliente real: `reqwest` com mTLS pelo A1, raizes ICP-Brasil e `webpki-roots`. `ca_extra_pem` e' a raiz do
    /// servidor de teste local, se for o caso.
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se a configuracao e' invalida ou o certificado/CA nao serve para TLS.
    pub fn real(
        certificado: &Certificado,
        config: Config,
        ca_extra_pem: Option<&[u8]>,
    ) -> Result<Self, ErroSefaz> {
        let t = TransporteHttps::novo(certificado, ca_extra_pem, config.timeout)
            .map_err(|e| ErroSefaz::novo(e, "certificado"))?;
        Self::com_transporte(config, t)
    }
}

impl<T: Transporte> ClienteSefaz<T> {
    /// Cliente sobre um transporte qualquer (nos testes, um sem rede).
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se a UF e' desconhecida ou algum endereco de `urls` nao e' seguro.
    pub fn com_transporte(config: Config, transporte: T) -> Result<Self, ErroSefaz> {
        let uf = tabela::uf_valida(&config.uf)?;
        let mut urls = BTreeMap::new();
        for (s, u) in config.urls {
            urls.insert(s, base_segura(&u)?);
        }
        Ok(ClienteSefaz {
            uf,
            ambiente: config.ambiente,
            tentativas: config.tentativas.max(1),
            intervalo: config.intervalo.max(Duration::from_secs(1)),
            sem_ie: config.sem_ie,
            da_outra_situacao: Mutex::default(),
            urls,
            transporte,
            dormir: Box::new(|d| Box::pin(tokio::time::sleep(d))),
            relogio: Box::new(Utc::now),
            // dois processos no mesmo segundo nao comecam no mesmo lote (o idLote so' tem 15 digitos: nao cabe o pid)
            lote: AtomicU32::new(std::process::id() % 1000),
        })
    }

    /// Troca o relogio (teste).
    #[must_use]
    pub fn com_relogio(mut self, f: impl Fn() -> DateTime<Utc> + Send + Sync + 'static) -> Self {
        self.relogio = Box::new(f);
        self
    }

    /// Troca o "dormir" (teste): recebe a espera de cada pausa.
    #[must_use]
    pub fn com_dormir(
        mut self,
        f: impl Fn(Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync + 'static,
    ) -> Self {
        self.dormir = Box::new(f);
        self
    }

    /// A UF do emitente (sigla).
    #[must_use]
    pub fn uf(&self) -> &str {
        self.uf
    }

    /// O ambiente do cliente.
    #[must_use]
    pub fn ambiente(&self) -> Ambiente {
        self.ambiente
    }

    /// Hoje no horario de Brasilia: as datas das Notas Tecnicas sao do calendario nacional.
    pub(super) fn hoje(&self) -> NaiveDate {
        // Brasilia = UTC-3, sem horario de verao
        ((self.relogio)() - chrono::Duration::hours(3)).date_naive()
    }

    /// Agora, com o fuso de Greenwich (o `dhEvento` sai no fuso da UF da chave).
    pub(super) fn agora(&self) -> DateTime<FixedOffset> {
        (self.relogio)().fixed_offset()
    }

    /// A quem se pergunta ou se envia sobre a NF-e dessa chave: a SVC se a chave tem `tpEmis` 6 ou 7, senao o
    /// autorizador da UF. Devolve o nome que `chamar` entende (sigla da UF ou nome do autorizador).
    pub(super) fn destino_da_chave(&self, chave: &str, uf: &str) -> String {
        // a NFC-e (modelo 65, posicoes 20 e 21 da chave) tem tabela de enderecos propria e nao passa pela SVC
        if chave.get(20..22) == Some("65") {
            return format!("{PREFIXO_NFCE}{uf}");
        }
        if let Some(aut) = self.autorizador_sem_ie(chave) {
            return aut.to_string();
        }
        let tp = chave
            .as_bytes()
            .get(34)
            .and_then(|b| char::from(*b).to_digit(10));
        match tp.and_then(Svc::do_tp_emis) {
            Some(svc) => svc.autorizador().to_string(),
            None => uf.to_string(),
        }
    }

    /// Guarda se a nota dessa chave foi emitida sem a IE do emitente, pelo XML dela (a NF-e assinada ou o `nfeProc`). A nota
    /// mora onde foi autorizada: quem emitiu sem IE e depois tirou a inscricao consulta e cancela a nota antiga na SVRS, e nao na
    /// SEFAZ da UF, que diria que ela nao existe. Serve tambem o resumo da nota recebida (`resNFe`). Falso = o XML nao se le, e nada
    /// muda: vale o `sem_ie` da configuracao.
    pub fn lembrar_a_nota(&self, chave: &str, nfe: &str) -> bool {
        let sem_ie = emit_sem_ie(nfe).or_else(|e| resumo_sem_ie(nfe).ok_or(e));
        if let Ok(sem_ie) = sem_ie {
            self.lembrar_a_ie(chave, sem_ie);
        }
        sem_ie.is_ok()
    }

    /// Diz se a nota dessa chave foi emitida sem a IE do emitente, para quem o sabe sem o XML: a nota de um fornecedor, por
    /// exemplo, nao segue a situacao da empresa da configuracao.
    pub fn lembrar_a_ie(&self, chave: &str, sem_ie: bool) {
        let mut outras = self
            .da_outra_situacao
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if sem_ie == self.sem_ie {
            outras.remove(chave);
        } else {
            outras.insert(chave.to_string());
        }
    }

    /// Quem autoriza a NF-e 55 do emitente sem IE dessa chave: a SEFAZ-RS para o do Rio Grande do Sul (NT 2026.007 v1.12, item
    /// 2), a SVRS para os outros (C17-11 e 1P10-40). `None` = a nota tem IE, e' da serie avulsa ou nao e' 55.
    pub(super) fn autorizador_sem_ie(&self, chave: &str) -> Option<&'static str> {
        let outra = self
            .da_outra_situacao
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(chave);
        let avulsa = chave
            .get(22..25)
            .and_then(|s| s.parse().ok())
            .is_some_and(serie_avulsa);
        if self.sem_ie == outra || chave.get(20..22) != Some("55") || avulsa {
            return None;
        }
        Some(if chave.starts_with(CUF_RS) {
            "RS"
        } else {
            "SVRS"
        })
    }

    /// A nota do emitente gaucho sem IE que a SEFAZ-RS diz estar no endereco errado se tenta uma vez na SVRS: a NT 2026.007 v1.12
    /// manda usar a SEFAZ-RS numa nota e exige a SVRS nas regras (C17-11 e 1P10-40). Falso com um servidor de teste
    /// na configuracao, que recebe tudo.
    pub(super) fn tem_outro_endereco(&self, chave: &str, destino: &str, servico: Servico) -> bool {
        destino == "RS"
            && self.autorizador_sem_ie(chave) == Some("RS")
            && self.sem_servidor_de_teste(servico)
    }

    /// O mesmo, para o pedido que nao leva chave (a inutilizacao da serie dada).
    pub(super) fn emitente_tem_outro_endereco(&self, serie: u32, servico: Servico) -> bool {
        self.sem_ie
            && self.uf == "RS"
            && !serie_avulsa(serie)
            && self.sem_servidor_de_teste(servico)
    }

    fn sem_servidor_de_teste(&self, servico: Servico) -> bool {
        self.urls.get(&servico).is_none_or(|u| oficial(u))
    }

    /// Para onde vai o pedido do emitente (status e inutilizacao): aonde vao as notas dele.
    pub(super) fn destino_do_emitente(&self, serie: Option<u32>) -> &'static str {
        if self.sem_ie && self.uf != "RS" && !serie.is_some_and(serie_avulsa) {
            "SVRS"
        } else {
            self.uf
        }
    }

    /// O endereco trocado na configuracao vale para este destino? O servidor de teste vale para todos: nada do teste sai para o
    /// governo. O endereco oficial e' o do autorizador do emitente, e nao desvia o que e' do Ambiente Nacional, da SVC ou da SVRS.
    fn troca_vale(&self, servico: Servico, destino: &str, url: &str) -> bool {
        let do_emitente = destino.strip_prefix(PREFIXO_NFCE).map_or_else(
            || destino == self.destino_do_emitente(None),
            |uf| uf == self.uf,
        );
        do_emitente || servico == Servico::DistribuicaoDfe || !oficial(url)
    }

    /// 15 digitos no maximo: relogio (AAMMDDhhmmss) + contador. Unico dentro do processo; entre processos o contador
    /// comeca num ponto que depende do processo (o idLote e' so' controle do contribuinte: a SEFAZ o devolve, nao o
    /// confere).
    pub(super) fn id_lote(&self) -> String {
        let n = (self.lote.fetch_add(1, Ordering::SeqCst) + 1) % 1000;
        let base: u64 = (self.relogio)()
            .format("%y%m%d%H%M%S")
            .to_string()
            .parse()
            .unwrap_or(0);
        (base * 1000 + u64::from(n)).to_string()
    }

    fn url_do(&self, servico: Servico, destino: &str) -> Result<String, ErroSefaz> {
        match self.urls.get(&servico) {
            Some(u) if self.troca_vale(servico, destino, u) => Ok(u.clone()),
            _ if destino.starts_with(PREFIXO_NFCE) => {
                tabela::url_nfce(&destino[PREFIXO_NFCE.len()..], self.ambiente, servico)
            }
            // `SVC-AN`, `SVC-RS`, `AN` e `SVRS` sao autorizadores; o resto e' sigla de UF
            _ if matches!(destino, "SVC-AN" | "SVC-RS" | "AN" | "SVRS") => {
                tabela::url_do_autorizador(destino, self.ambiente, servico)
            }
            _ => tabela::url(destino, self.ambiente, servico),
        }
    }

    /// Uma chamada SOAP. `uf` e' a UF cujo autorizador atende (a do emitente, ou a da chave na consulta) ou o nome de
    /// um autorizador (`SVC-AN`, `SVC-RS`, `AN`, `SVRS`).
    pub(super) async fn chamar(
        &self,
        servico: Servico,
        dados: &str,
        uf: &str,
    ) -> Result<Resp, ErroSefaz> {
        let url = self.url_do(servico, uf)?;
        let env = pedidos::envelope(dados, servico);
        let (st, corpo) = match self
            .transporte
            .enviar(&url, env.corpo, &env.content_type)
            .await
        {
            Ok(x) => x,
            Err(f) => {
                return Ok(Resp::Sem(SemResposta {
                    detalhe: f.to_string(),
                    http: None,
                }))
            }
        };
        // 200 a 299 e o 500 do SOAP Fault; o resto (proxy, balanceador, pagina de manutencao) nao e' resposta da SEFAZ
        if !(200..300).contains(&st) && st != 500 {
            return Ok(Resp::Sem(SemResposta {
                detalhe: format!("HTTP {st}: {}", http_em_palavras(st)),
                http: Some(st),
            }));
        }
        Ok(match resposta::desembrulhar(&corpo) {
            Ok(r) => Resp::Ok(r),
            Err(e) => Resp::Sem(SemResposta {
                detalhe: format!("HTTP {st}: {e}"),
                http: Some(st),
            }),
        })
    }

    // ----------------------------------------------------------------------------------------------- servicos

    /// O status do servico de autorizacao da UF (`NfeStatusServico`).
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] so' se o pedido nao monta; falha de rede volta como [`SituacaoServico::SemResposta`].
    pub async fn status(&self) -> Result<StatusServico, ErroSefaz> {
        self.status_em(self.destino_do_emitente(None)).await
    }

    /// O status da SVC que atende a UF do cliente (`NfeStatusServico` da SVC-AN ou da SVC-RS). Consulte-o so' quando o
    /// ambiente normal da SEFAZ estiver fora: a SVC so' serve quando responde 107; 113 e 114 dizem que ela esta sendo
    /// desativada ou foi desabilitada pela SEFAZ de origem (MOC 7.00, Anexo III, 2.1.3.4, item g).
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] so' se o pedido nao monta; falha de rede volta como [`SituacaoServico::SemResposta`].
    pub async fn status_svc(&self) -> Result<StatusServico, ErroSefaz> {
        if self.sem_ie {
            return Err(ErroSefaz::novo(
                "emitente sem inscricao estadual nao usa a SVC: quem autoriza a nota dele e' a SVRS, ou a SEFAZ-RS no RS (NT 2026.007 v1.12,                  C17-11, rejeicao 166)",
                "tpEmis",
            ));
        }
        let svc = svc::svc_da_uf(self.uf)?;
        self.status_em(svc.autorizador()).await
    }

    /// O status do servico de autorizacao da NFC-e da UF (`NfeStatusServico`, endereco da tabela da NFC-e). A NFC-e
    /// nao tem SVC: se o servico nao responde, a saida e' a contingencia off-line (`tpEmis` 9).
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] so' se o pedido nao monta; falha de rede volta como [`SituacaoServico::SemResposta`].
    pub async fn status_nfce(&self) -> Result<StatusServico, ErroSefaz> {
        self.status_em(&format!("{PREFIXO_NFCE}{}", self.uf)).await
    }

    async fn status_em(&self, destino: &str) -> Result<StatusServico, ErroSefaz> {
        let pedido = pedidos::cons_stat(self.ambiente, self.uf)?;
        let sem = |detalhe: String| StatusServico {
            situacao: SituacaoServico::SemResposta,
            cstat: String::new(),
            motivo: String::new(),
            tempo_medio: None,
            retorno_previsto: String::new(),
            frase: "A SEFAZ nao respondeu agora.".to_string(),
            detalhe,
        };
        let r = match self
            .chamar(Servico::StatusServico, &pedido, destino)
            .await?
        {
            Resp::Ok(r) => r,
            Resp::Sem(s) => return Ok(sem(s.detalhe)),
        };
        let ret = match resposta::ler_status(&r.texto) {
            Ok(x) => x,
            Err(e) => return Ok(sem(e.to_string())),
        };
        let situacao = match ret.cab.cstat.as_str() {
            "107" => SituacaoServico::EmOperacao,
            "108" | "109" => SituacaoServico::Paralisado,
            // a SVRS autoriza a nota do emitente sem IE da outra UF, mas nao lhe responde o status (medido em 30/12/2026)
            "410" if destino == "SVRS" => SituacaoServico::NaoInformado,
            _ => SituacaoServico::Outra,
        };
        let motivo = if ret.cab.motivo.is_empty() {
            cstat::mensagem(&ret.cab.cstat).unwrap_or("").to_string()
        } else {
            ret.cab.motivo.clone()
        };
        let frase = match situacao {
            SituacaoServico::EmOperacao => "Servico da SEFAZ em operacao.".to_string(),
            SituacaoServico::Paralisado => {
                format!("Servico da SEFAZ paralisado: {}", com_ponto(&motivo))
            }
            SituacaoServico::NaoInformado => format!(
                "A SVRS nao informa o status para o emitente sem inscricao estadual de {} (410). Isso nao impede o envio da nota.",
                self.uf
            ),
            SituacaoServico::SemResposta | SituacaoServico::Outra => {
                format!(
                    "A SEFAZ respondeu {}: {}",
                    ret.cab.cstat,
                    com_ponto(&motivo)
                )
            }
        };
        Ok(StatusServico {
            situacao,
            cstat: ret.cab.cstat,
            motivo,
            tempo_medio: ret.tempo_medio,
            retorno_previsto: ret.retorno_previsto,
            frase,
            detalhe: String::new(),
        })
    }

    /// Envia UMA NF-e assinada em lote sincrono (`indSinc` 1, o padrao) e diz o que aconteceu com ela. A resposta que
    /// se perde nao vira nota nova: ver a documentacao do modulo.
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se a NF-e nao passa na conferencia (sem assinatura, de outra UF ou ambiente, chave invalida...).
    pub async fn autorizar(&self, nfe_assinada: &str) -> Result<Resultado, ErroSefaz> {
        self.enviar(nfe_assinada, true).await
    }

    /// Envia a NF-e em lote assincrono (`indSinc` 0): a SEFAZ devolve o recibo e o cliente consulta o resultado.
    /// So' enquanto a NT 2023.002 v1.02 permite: depois da data de corte do ambiente a SEFAZ rejeita com 129 e este
    /// metodo recusa antes de chamar a rede.
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se a NF-e nao passa na conferencia ou se o ambiente ja passou do corte do assincrono.
    pub async fn autorizar_assincrono(&self, nfe_assinada: &str) -> Result<Resultado, ErroSefaz> {
        if conferir_nfe(nfe_assinada).is_ok_and(|c| c.chave.modelo == "65") {
            return Err(ErroSefaz::novo(
                "a NFC-e nao tem lote assincrono: o envio e' sempre sincrono (NT 2025.001, item 02.3)",
                "indSinc",
            ));
        }
        let hoje = self.hoje();
        if vigencias::vigente("nt2023_002.assincrono", hoje, self.ambiente).unwrap_or(false) {
            let corte = vigencias::inicio("nt2023_002.assincrono", self.ambiente)
                .map(|d| d.format("%d/%m/%Y").to_string())
                .unwrap_or_default();
            return Err(ErroSefaz::novo(
                format!(
                    "o envio assincrono acabou em {corte} neste ambiente (rejeicao 129, NT 2023.002 v1.02): \
                     envie em lote sincrono"
                ),
                "indSinc",
            ));
        }
        self.enviar(nfe_assinada, false).await
    }

    /// O resultado do lote assincrono pelo recibo (`NfeRetAutorizacao`), com a espera e as tentativas da
    /// configuracao. Precisa da NF-e para achar o protocolo dela no lote e montar o `nfeProc`.
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se o recibo nao tem 15 digitos ou a NF-e nao passa na conferencia.
    pub async fn retorno(&self, recibo: &str, nfe_assinada: &str) -> Result<Resultado, ErroSefaz> {
        let nfe = self.conferir(nfe_assinada)?;
        pedidos::cons_reci(self.ambiente, recibo)?;
        let chave = nfe.chave.chave.clone();
        let destino = self.destino_da_chave(&chave, self.uf);
        let ctx = Ctx {
            chave: &chave,
            nfe: nfe.texto,
            pedido: "",
            destino: &destino,
        };
        let r = self.aguardar_recibo(recibo.trim(), &ctx, None).await?;
        // o recibo pode ser da SVRS, para onde a nota do RS foi depois da recusa por endereco errado
        let nao_e_dela = r.desfecho == Desfecho::NaoRecebida
            || rejeicao(&r.desfecho).is_some_and(endereco_errado);
        if !nao_e_dela || !self.tem_outro_endereco(&chave, &destino, Servico::RetAutorizacao) {
            return Ok(r);
        }
        let ctx = Ctx {
            destino: "SVRS",
            ..ctx
        };
        let na_svrs = self.aguardar_recibo(recibo.trim(), &ctx, None).await?;
        let nada_la = na_svrs.desfecho == Desfecho::NaoRecebida
            || rejeicao(&na_svrs.desfecho).is_some_and(endereco_errado);
        Ok(if nada_la { r } else { na_svrs })
    }

    /// A situacao da NF-e pela chave (`NfeConsultaProtocolo`), no autorizador da UF da chave. Com a NF-e assinada, a
    /// nota autorizada ou denegada volta com o `nfeProc` montado, e a IE dela decide a quem se pergunta.
    ///
    /// A consulta so' alcanca as notas dos ultimos 180 dias (MOC 7.00, Visao Geral, 5.4.3).
    ///
    /// # Errors
    ///
    /// [`ErroSefaz`] se a chave nao e' de uma NF-e valida, ou a NF-e dada e' de outra chave.
    pub async fn consultar(
        &self,
        chave: &str,
        nfe_assinada: Option<&str>,
    ) -> Result<Resultado, ErroSefaz> {
        let ch = pedidos::chave_valida_qualquer(chave)?;
        let nfe = match nfe_assinada {
            Some(n) => {
                let c = conferir_nfe(n)?;
                if c.chave.chave != ch.chave {
                    return Err(ErroSefaz::novo(
                        "a NF-e dada e' de outra chave que a consultada",
                        "chNFe",
                    ));
                }
                Some(c.texto)
            }
            None => None,
        };
        if let Some(n) = nfe {
            self.lembrar_a_nota(&ch.chave, n);
        }
        let destino = self.destino_da_chave(&ch.chave, ch.uf);
        self.consultar_onde_estiver(&ch.chave, &destino, nfe).await
    }

    /// `consultar_chave` em `destino` e, na nota do emitente gaucho sem IE que nao esta na SEFAZ-RS (ou que ela diz nao ser dela),
    /// tambem na SVRS.
    pub(super) async fn consultar_onde_estiver(
        &self,
        chave: &str,
        destino: &str,
        nfe: Option<&str>,
    ) -> Result<Resultado, ErroSefaz> {
        let nao_esta = |d: &Desfecho| {
            *d == Desfecho::NaoRecebida
                || matches!(d, Desfecho::ConsultaRecusada { cstat, .. } if endereco_errado(cstat))
        };
        let r = self.consultar_chave(chave, destino, nfe).await?;
        if !nao_esta(&r.desfecho)
            || !self.tem_outro_endereco(chave, destino, Servico::ConsultaProtocolo)
        {
            return Ok(r);
        }
        // a SEFAZ-RS nao a tem: so' "nao chegou" se a SVRS, para onde ela pode ter ido, tambem nao a tem ou nao atende o RS
        let na_svrs = self.consultar_chave(chave, "SVRS", nfe).await?;
        // "nao chegou", de qualquer das duas, diz mais que a recusa por endereco errado
        let so_a_svrs_disse =
            r.desfecho != Desfecho::NaoRecebida && na_svrs.desfecho == Desfecho::NaoRecebida;
        Ok(if nao_esta(&na_svrs.desfecho) && !so_a_svrs_disse {
            r
        } else {
            na_svrs
        })
    }

    /// Confere a NF-e contra o cliente: UF, ambiente e forma de emissao.
    pub(super) fn conferir<'a>(&self, nfe: &'a str) -> Result<NfeConferida<'a>, ErroSefaz> {
        let c = conferir_nfe(nfe)?;
        if c.chave.uf != self.uf {
            return Err(ErroSefaz::novo(
                format!(
                    "a nota e' da UF {} e este cliente e' da UF {}",
                    c.chave.uf, self.uf
                ),
                "cUF",
            ));
        }
        if c.tp_amb != pedidos::tp_amb(self.ambiente).to_string() {
            return Err(ErroSefaz::novo(
                format!(
                    "a nota e' do ambiente {} e este cliente e' do ambiente {}",
                    c.tp_amb,
                    pedidos::tp_amb(self.ambiente)
                ),
                "tpAmb",
            ));
        }
        // NT 2026.007 v1.11: emitente sem IE so' na SVRS (C17-11), sem SVC; NFC-e dele so' a partir de 2033 (C17-42)
        let nota_sem_ie = emit_sem_ie(c.texto)?;
        if c.chave.modelo == "55" && nota_sem_ie != self.sem_ie {
            return Err(ErroSefaz::novo(
                if nota_sem_ie {
                    "a nota nao tem a inscricao estadual do emitente (contribuinte exclusivo do IBS/CBS): so' a SVRS a                      autoriza (NT 2026.007 v1.11, C17-11, rejeicao 166); configure o cliente com sem_ie"
                } else {
                    "a nota tem a inscricao estadual do emitente e este cliente e' de emitente sem IE (SVRS): ela e' da                      SEFAZ da UF"
                },
                "IE",
            ));
        }
        if c.chave.modelo == "55" && nota_sem_ie && matches!(c.chave.tp_emis, 6 | 7) {
            return Err(ErroSefaz::novo(
                "emitente sem inscricao estadual nao usa a SVC: quem autoriza a nota dele e' a SVRS, ou a SEFAZ-RS no RS (NT 2026.007 v1.12,                  C17-11, rejeicao 166)",
                "tpEmis",
            ));
        }
        if c.chave.modelo == "65" && nota_sem_ie && self.hoje().year() < 2033 {
            return Err(ErroSefaz::novo(
                "NFC-e sem a inscricao estadual do emitente: rejeicao 156 ate 2032 (NT 2026.007 v1.11, C17-42)",
                "IE",
            ));
        }
        // a NFC-e nao e' autorizada pela SVC (rejeicao 783, MOC 7.00, Anexo I, grupo B)
        if c.chave.modelo == "65" && matches!(c.chave.tp_emis, 6 | 7) {
            return Err(ErroSefaz::novo(
                "a NFC-e nao tem SVC: o tpEmis 6 ou 7 e' rejeitado (783); sem o servico use a contingencia off-line (tpEmis 9)",
                "tpEmis",
            ));
        }
        // na SVC a nota leva o tpEmis da SVC da UF (rejeicao 713, MOC 7.00, Anexo I, B25-40)
        if matches!(c.chave.tp_emis, 6 | 7) {
            let esperado = svc::svc_da_uf(self.uf)?;
            if c.chave.tp_emis != esperado.tp_emis()
                && !svc::homologacao_diverge_do_ato(self.uf, self.ambiente, c.chave.tp_emis)
            {
                return Err(ErroSefaz::novo(
                    format!(
                        "a UF {} e' atendida pela {} (tpEmis {}), e a nota tem tpEmis {} (rejeicao 713; {})",
                        self.uf,
                        esperado.autorizador(),
                        esperado.tp_emis(),
                        c.chave.tp_emis,
                        svc::ATO_COTEPE
                    ),
                    "tpEmis",
                ));
            }
        }
        Ok(c)
    }

    /// Monta o desfecho da consulta a partir do retorno (`retConsSitNFe`).
    pub(super) fn desfecho_da_consulta(
        &self,
        ret: &resposta::RetConsulta,
        chave: &str,
        nfe: Option<&str>,
    ) -> Desfecho {
        let cs = ret.cab.cstat.as_str();
        let (cstat_, motivo) = (ret.cab.cstat.clone(), ret.cab.motivo.clone());
        // a resposta sobre outra chave nao diz nada desta: nem autorizada, nem cancelada
        if !ret.chave.is_empty() && ret.chave != chave {
            return Desfecho::SemResposta;
        }
        // so' vale o protocolo que e' DESTA chave e deste ambiente: o de outra nota nao autoriza esta
        let ambiente = super::pedidos::tp_amb(self.ambiente).to_string();
        let prot = ret
            .protocolo
            .as_ref()
            .filter(|p| p.chave == chave && (p.tp_amb.is_empty() || p.tp_amb == ambiente));
        let proc_ = |p: &resposta::ProtNfe| {
            nfe.filter(|_| {
                cstat::AUTORIZADA.contains(&p.cstat.as_str())
                    || cstat::DENEGADA.contains(&p.cstat.as_str())
            })
            .filter(|n| resposta::cobre_a_nota(p, n))
            .map(|n| resposta::nfe_proc(n, &p.cru))
        };
        if cstat::AUTORIZADA.contains(&cs) {
            return match prot {
                Some(p)
                    if !p.numero.is_empty() && cstat::AUTORIZADA.contains(&p.cstat.as_str()) =>
                {
                    Desfecho::Autorizada {
                        cstat: cstat_,
                        motivo,
                        protocolo: p.numero.clone(),
                        nfe_proc: proc_(p),
                    }
                }
                _ => Desfecho::SemResposta,
            };
        }
        if cstat::CANCELADA.contains(&cs) {
            return Desfecho::Cancelada {
                cstat: cstat_,
                motivo,
                protocolo: prot.map(|p| p.numero.clone()).unwrap_or_default(),
                nfe_proc: prot.and_then(proc_),
            };
        }
        if cstat::DENEGADA.contains(&cs) {
            return Desfecho::Denegada {
                cstat: cstat_,
                motivo,
                protocolo: prot.map(|p| p.numero.clone()).unwrap_or_default(),
                nfe_proc: prot.filter(|p| !p.numero.is_empty()).and_then(proc_),
            };
        }
        match cs {
            "217" => Desfecho::NaoRecebida,
            "124" => Desfecho::SoEpec { motivo },
            "108" | "109" => Desfecho::Indisponivel {
                cstat: cstat_,
                motivo,
            },
            // a consulta so' le a situacao: a recusa e' do pedido, nunca da nota
            _ => Desfecho::ConsultaRecusada {
                cstat: cstat_,
                motivo,
            },
        }
    }
}

/// Em palavras, o que um HTTP fora do 200 a 299 (e do 500 do Fault) quer dizer.
fn http_em_palavras(st: u16) -> &'static str {
    match st {
        301 | 302 | 303 | 307 | 308 => "redirecionamento (o cliente nao segue redirecionamento)",
        400 => "pedido recusado pelo servidor",
        401 | 403 => "certificado ou acesso recusado",
        404 => "endereco nao encontrado",
        408 | 504 => "tempo esgotado no servidor",
        502 | 503 => "servico indisponivel",
        s if s >= 500 => "erro no servidor",
        _ => "resposta que nao e' da SEFAZ",
    }
}

/// `https` sempre; `http` so' no proprio computador (servidor de teste).
fn base_segura(url: &str) -> Result<String, ErroSefaz> {
    let u = url.trim();
    let erro = || {
        ErroSefaz::novo(
            "endereco do servico invalido: use https (http so' no proprio computador, para servidor de teste)",
            "urls",
        )
    };
    let host = |resto: &str| {
        resto
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .rsplit('@')
            .next()
            .unwrap_or("")
            .to_string()
    };
    if let Some(r) = u.strip_prefix("https://") {
        return if host(r).is_empty() {
            Err(erro())
        } else {
            Ok(u.to_string())
        };
    }
    if let Some(r) = u.strip_prefix("http://") {
        let h = host(r);
        let nome = match h.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or("").to_string(),
            None => h.split(':').next().unwrap_or("").to_string(),
        };
        if matches!(nome.as_str(), "127.0.0.1" | "localhost" | "::1") && !r.contains('@') {
            return Ok(u.to_string());
        }
    }
    Err(erro())
}

#[cfg(test)]
mod testes {
    use super::*;

    /// P3 (varredura de 15/12): a IE do emitente se acha com ou sem prefixo de namespace.
    #[test]
    fn ie_do_emitente_com_prefixo() {
        let com = r#"<n:NFe xmlns:n="http://www.portalfiscal.inf.br/nfe"><n:emit><n:CNPJ>1</n:CNPJ><n:IE>2</n:IE></n:emit></n:NFe>"#;
        assert_eq!(emit_sem_ie(com).ok(), Some(false));
        let sem = r#"<NFe><emit><CNPJ>1</CNPJ><IEST>3</IEST></emit><dest><IE>4</IE></dest></NFe>"#;
        assert_eq!(emit_sem_ie(sem).ok(), Some(true));
        assert!(emit_sem_ie("<NFe/>").is_err());
    }

    #[test]
    fn http_so_no_proprio_computador() {
        let h = "http";
        assert!(base_segura("https://nfe.exemplo.gov.br/ws").is_ok());
        assert!(base_segura("http://127.0.0.1:4050/x").is_ok());
        assert!(base_segura("http://localhost/x").is_ok());
        assert!(base_segura("http://[::1]:8080/x").is_ok());
        assert!(base_segura(&format!("{h}://127.0.0.1.exemplo.com.br/x")).is_err());
        assert!(base_segura(&format!("{h}://localhost@exemplo.com.br/x")).is_err());
        assert!(base_segura(&format!("{h}://exemplo.com.br/x")).is_err());
        assert!(base_segura("ftp://127.0.0.1/x").is_err());
        assert!(base_segura("https://").is_err());
    }
}
