// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Respostas de teste da SEFAZ COM ESTADO: guarda as notas, os EPEC e as faixas inutilizadas de cada ambiente e responde pelas
//! regras de duplicidade do MOC 7.00 (Anexo I). O roteiro fixo dos outros testes diz o que a SEFAZ responde; aqui quem diz
//! e' a base dela, e a rede falha por sorteio: pedido que nao chega, resposta que se perde, pedido que chega atrasado,
//! servico parado, resposta ilegivel e o programa que morre no meio da chamada.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use rustnf::nfe::sefaz::{FalhaRede, Transporte};

use super::testes_ambiente_nacional::Nacional;
use super::testes_comuns::{entre, soap, AUT, CON, EVT, INU, NS, STA};
use super::testes_dfe::{no_envelope, DIST};

/// O texto que o pedido defeituoso leva: a SEFAZ o recusa sempre, ate' alguem corrigir o pedido.
pub(super) const DEFEITO: &str = "PEDIDO COM DEFEITO";

/// O sorteio: mesma semente, mesma sequencia (xorshift64*), sem depender de crate nem do relogio.
#[derive(Debug, Clone)]
pub(super) struct Sorteio(u64);

impl Sorteio {
    pub(super) fn novo(semente: u64) -> Self {
        // espalha as sementes vizinhas (splitmix64); zero prenderia o xorshift
        let mut z = semente.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Self((z ^ (z >> 31)) | 1)
    }

    /// De 0 a `n - 1`.
    pub(super) fn ate(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33;
        usize::try_from(x).unwrap() % n
    }

    /// Verdadeiro em `p` de cada 100.
    pub(super) fn chance(&mut self, p: usize) -> bool {
        self.ate(100) < p
    }
}

/// Uma nota que a SEFAZ autorizou.
#[derive(Debug, Clone)]
pub(super) struct NotaNaSefaz {
    /// `vNF`: no servidor de teste, cada venda tem o seu valor.
    pub(super) valor: String,
    pub(super) cancelada: bool,
    /// A NF-e assinada que ela recebeu.
    pub(super) xml: String,
    protocolo: String,
    pub(super) eventos: Vec<String>,
}

#[derive(Debug, Clone)]
struct EpecNaSefaz {
    proc_evento: String,
    /// O Ambiente Nacional e a SEFAZ da UF sincronizam em minutos: antes disso a UF nao sabe do EPEC.
    na_uf: bool,
}

/// `(tpAmb, chave)`.
type Id = (String, String);

/// A base de dados, a rede e o diario.
#[derive(Debug, Clone)]
pub(super) struct Base {
    pub(super) notas: BTreeMap<Id, NotaNaSefaz>,
    epecs: BTreeMap<Id, EpecNaSefaz>,
    /// `(tpAmb, modelo, serie, numero)` e o protocolo da faixa.
    inutilizados: BTreeMap<(String, String, u32, u64), String>,
    /// As rejeicoes que so' saem se o programa errou a numeracao ou transmitiu o que nao devia.
    pub(super) indevidas: Vec<String>,
    /// `true`: a rede nao falha.
    pub(super) saudavel: bool,
    /// O que acontece com os proximos pedidos, antes de qualquer sorteio.
    pub(super) a_seguir: VecDeque<Falha>,
    /// O pedido que a rede atrasou: chega depois da proxima resposta.
    atrasado: Option<String>,
    sorteio: Sorteio,
    protocolo: u64,
    pub(super) diario: Vec<String>,
    /// Os documentos de que a empresa e' a destinataria.
    pub(super) nacional: Nacional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Falha {
    Nenhuma,
    PedidoPerdido,
    RespostaPerdida,
    PedidoAtrasado,
    Parado,
    ForaDoAr,
    Ilegivel,
    /// Recusa do momento (656, 999), que nao olha a nota.
    Passageira,
    MorreAntes,
    MorreDepois,
}

/// Os pedacos da chave que as regras de duplicidade usam: modelo, serie, numero e `tpEmis`.
fn da_chave(chave: &str) -> (String, u32, u64, char) {
    (
        chave[20..22].to_string(),
        chave[22..25].parse().unwrap(),
        chave[25..34].parse().unwrap(),
        char::from(chave.as_bytes()[34]),
    )
}

/// O elemento `<nome ...>...</nome>` inteiro.
fn elemento<'a>(texto: &'a str, nome: &str) -> &'a str {
    let ini = texto.find(&format!("<{nome} ")).unwrap();
    let fecha = format!("</{nome}>");
    let fim = ini + texto[ini..].find(&fecha).unwrap() + fecha.len();
    &texto[ini..fim]
}

impl Base {
    fn novo_protocolo(&mut self) -> String {
        self.protocolo += 1;
        texto_do_protocolo(self.protocolo)
    }

    /// Quantos protocolos a SEFAZ ja deu.
    pub(super) fn quantos_protocolos(&self) -> u64 {
        self.protocolo
    }

    /// Uma nota de outro emitente contra a empresa: a SEFAZ a autorizou e o resumo entra na fila do Ambiente Nacional.
    pub(super) fn receber(&mut self, proc: &str, chave: &str) {
        let protocolo = entre(proc, "<nProt>", "</nProt>").to_string();
        self.notas.insert(
            ("2".into(), chave.into()),
            NotaNaSefaz {
                valor: entre(proc, "<vNF>", "</vNF>").to_string(),
                cancelada: false,
                xml: elemento(proc, "NFe").to_string(),
                protocolo,
                eventos: Vec::new(),
            },
        );
        self.nacional.receber(proc, chave);
    }

    /// O que ela tem registrado, para comparar um estado com outro.
    pub(super) fn resumo(&self) -> String {
        let notas: Vec<_> = (self.notas.iter())
            .map(|((_, c), n)| (c, n.cancelada, &n.protocolo, n.eventos.len()))
            .collect();
        let epecs: Vec<_> = self.epecs.iter().map(|((_, c), e)| (c, e.na_uf)).collect();
        format!(
            "{notas:?} {epecs:?} {:?} {:?} {}",
            self.inutilizados,
            self.indevidas,
            self.nacional.resumo()
        )
    }

    /// Os protocolos dados depois dos `antes` primeiros.
    pub(super) fn protocolos_desde(&self, antes: u64) -> Vec<String> {
        (antes + 1..=self.protocolo)
            .map(texto_do_protocolo)
            .collect()
    }

    fn sortear_falha(&mut self, servico: &str) -> Falha {
        if let Some(f) = self.a_seguir.pop_front() {
            return f;
        }
        if self.saudavel || !self.sorteio.chance(45) {
            return Falha::Nenhuma;
        }
        match self.sorteio.ate(14) {
            0 | 1 => Falha::PedidoPerdido,
            2..=4 => Falha::RespostaPerdida,
            5 | 6 if servico != CON && servico != STA => Falha::PedidoAtrasado,
            5 | 6 => Falha::PedidoPerdido,
            7 => Falha::Parado,
            8 => Falha::ForaDoAr,
            9 => Falha::Ilegivel,
            10 => Falha::Passageira,
            _ if self.sorteio.chance(50) => Falha::MorreAntes,
            _ => Falha::MorreDepois,
        }
    }

    /// O pedido chega a SEFAZ: muda a base e devolve o retorno.
    fn processar(&mut self, servico: &str, corpo: &str) -> String {
        match servico {
            AUT => self.autorizar(corpo),
            CON => self.consultar(corpo),
            EVT => self.registrar_evento(corpo),
            INU => self.inutilizar(corpo),
            DIST => {
                let (ret, indevida) = self.nacional.distribuir(corpo);
                self.indevidas.extend(indevida);
                ret
            }
            _ => cabecalho("retConsStatServ", corpo, "107", "Servico em Operacao", ""),
        }
    }

    fn autorizar(&mut self, corpo: &str) -> String {
        let xml = elemento(corpo, "NFe").to_string();
        let amb = entre(&xml, "<tpAmb>", "</tpAmb>").to_string();
        let chave = entre(&xml, "Id=\"NFe", "\"").to_string();
        let (modelo, serie, numero, tp_emis) = da_chave(&chave);
        let id = (amb.clone(), chave.clone());
        let outra = self
            .notas
            .keys()
            .find(|(a, c)| *a == amb && *c != chave && mesmo_numero(c, &chave))
            .map(|(_, c)| c.clone());
        // 2AB08-10 a 2AB08-30: o numero e' de um EPEC, e esta nota nao e' a dele
        let outro_epec = self
            .epecs
            .iter()
            .any(|((a, c), e)| e.na_uf && *a == amb && *c != chave && mesmo_numero(c, &chave));
        let (cstat, motivo, indevida) = if let Some(n) = self.notas.get(&id) {
            if n.cancelada {
                ("218", "NF-e ja esta cancelada".to_string(), true)
            } else {
                ("204", "Duplicidade de NF-e".to_string(), false)
            }
        } else if let Some(o) = outra {
            (
                "539",
                format!("Duplicidade de NF-e com diferenca na Chave de Acesso [chNFe: {o}]"),
                true,
            )
        } else if outro_epec {
            let cstat = if tp_emis == '4' { "691" } else { "692" };
            (
                cstat,
                "Existe EPEC para esta Serie e Numero".to_string(),
                true,
            )
        } else if self
            .inutilizados
            .contains_key(&(amb.clone(), modelo, serie, numero))
        {
            ("206", "NF-e ja esta inutilizada".to_string(), true)
        } else if tp_emis == '4' && !self.epecs.get(&id).is_some_and(|e| e.na_uf) {
            (
                "468",
                "NF-e com Tipo Emissao = 4, sem EPEC correspondente".to_string(),
                false,
            )
        } else if xml.contains(DEFEITO) {
            ("611", "GTIN invalido".to_string(), false)
        } else {
            let protocolo = self.novo_protocolo();
            self.notas.insert(
                id,
                NotaNaSefaz {
                    valor: entre(&xml, "<vNF>", "</vNF>").to_string(),
                    cancelada: false,
                    xml,
                    protocolo: protocolo.clone(),
                    eventos: Vec::new(),
                },
            );
            return lote(
                &amb,
                &protocolo_xml(&amb, &chave, "100", AUTORIZADO, &protocolo),
            );
        };
        if indevida {
            self.indevidas.push(format!("{cstat} {motivo} ({chave})"));
        }
        lote(
            &amb,
            &protocolo_xml(&amb, &chave, cstat, &format!("Rejeicao: {motivo}"), ""),
        )
    }

    fn consultar(&mut self, corpo: &str) -> String {
        let amb = entre(corpo, "<tpAmb>", "</tpAmb>").to_string();
        let chave = entre(corpo, "<chNFe>", "</chNFe>").to_string();
        let id = (amb.clone(), chave.clone());
        let responder = |cstat: &str, motivo: &str, miolo: &str| {
            let miolo = format!("<chNFe>{chave}</chNFe>{miolo}");
            cabecalho("retConsSitNFe", corpo, cstat, motivo, &miolo)
        };
        if let Some(n) = self.notas.get(&id) {
            let miolo = format!(
                "{}{}",
                protocolo_xml(&amb, &chave, "100", AUTORIZADO, &n.protocolo),
                n.eventos.concat()
            );
            return if n.cancelada {
                responder("101", "Cancelamento de NF-e homologado", &miolo)
            } else {
                responder("100", AUTORIZADO, &miolo)
            };
        }
        match self.epecs.get(&id) {
            Some(e) if e.na_uf => responder("124", "EPEC Autorizado", &e.proc_evento),
            _ => responder(
                "217",
                "Rejeicao: NF-e nao consta na base de dados da SEFAZ",
                "",
            ),
        }
    }

    fn registrar_evento(&mut self, corpo: &str) -> String {
        let evento = elemento(corpo, "evento").to_string();
        let amb = entre(&evento, "<tpAmb>", "</tpAmb>").to_string();
        let chave = entre(&evento, "<chNFe>", "</chNFe>").to_string();
        let tipo = entre(&evento, "<tpEvento>", "</tpEvento>").to_string();
        let seq = entre(&evento, "<nSeqEvento>", "</nSeqEvento>").to_string();
        let id = (amb.clone(), chave.clone());
        let ret = |cstat: &str, motivo: &str, protocolo: &str| {
            let np = tag_do_protocolo(protocolo);
            format!(
                "<retEvento versao=\"1.00\"><infEvento><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic>\
                 <cOrgao>35</cOrgao><cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo><chNFe>{chave}</chNFe>\
                 <tpEvento>{tipo}</tpEvento><xEvento>Evento</xEvento><nSeqEvento>{seq}</nSeqEvento>\
                 <dhRegEvento>2026-10-03T09:00:03-03:00</dhRegEvento>{np}</infEvento></retEvento>"
            )
        };
        let registro = if tipo == "110140" {
            let com_o_numero = |(a, c): &Id| *a == amb && *c != chave && mesmo_numero(c, &chave);
            let (modelo, serie, numero, _) = da_chave(&chave);
            let numero_usado = if self.epecs.keys().any(com_o_numero) {
                Some(("485", "Duplicidade de numeracao do EPEC"))
            } else if self.notas.keys().any(com_o_numero) {
                Some(("661", "NF-e ja existente para o numero do EPEC"))
            } else if self
                .inutilizados
                .contains_key(&(amb.clone(), modelo, serie, numero))
            {
                Some(("662", "Numeracao do EPEC esta inutilizada"))
            } else {
                None
            };
            // 5.12.3 da Visao Geral: emitida ha' mais de um dia (vem antes de olhar o que ja esta registrado)
            let hora = |tag: &str| {
                let texto = entre(&evento, &format!("<{tag}>"), &format!("</{tag}>"));
                chrono::DateTime::parse_from_rfc3339(texto).unwrap()
            };
            if hora("dhEvento") - hora("dhEmi") > chrono::Duration::days(1) {
                ret("228", "Rejeicao: Data de Emissao muito atrasada", "")
            } else if self.epecs.contains_key(&id) {
                ret("573", "Rejeicao: Duplicidade de Evento", "")
            } else if let Some((cstat, motivo)) = numero_usado {
                self.indevidas.push(format!("{cstat} {motivo} ({chave})"));
                ret(cstat, &format!("Rejeicao: {motivo}"), "")
            } else {
                let protocolo = self.novo_protocolo();
                let r = ret(
                    "136",
                    "Evento registrado, mas nao vinculado a NF-e",
                    &protocolo,
                );
                let na_uf = self.saudavel || !self.sorteio.chance(30);
                self.epecs.insert(
                    id,
                    EpecNaSefaz {
                        proc_evento: proc_evento(&evento, &r),
                        na_uf,
                    },
                );
                r
            }
        } else {
            let este = format!("Id=\"ID{tipo}{chave}{seq:0>2}\"");
            let repetido = |n: &NotaNaSefaz| n.eventos.iter().any(|e| e.contains(&este));
            let recusa = match self.notas.get(&id) {
                None => Some(("494", "Rejeicao: Chave de Acesso inexistente")),
                Some(n) if n.cancelada || repetido(n) => {
                    Some(("573", "Rejeicao: Duplicidade de Evento"))
                }
                Some(_) => None,
            };
            if let Some((cstat, motivo)) = recusa {
                ret(cstat, motivo, "")
            } else {
                let protocolo = self.novo_protocolo();
                let r = ret("135", "Evento registrado e vinculado a NF-e", &protocolo);
                if let Some(n) = self.notas.get_mut(&id) {
                    n.cancelada |= tipo == "110111";
                    n.eventos.push(proc_evento(&evento, &r));
                    self.nacional.manifestada(&chave, &tipo);
                }
                r
            }
        };
        lote_de_evento(&amb, "128", "Lote de Evento Processado", &registro)
    }

    fn inutilizar(&mut self, corpo: &str) -> String {
        let campo = |t: &str| entre(corpo, &format!("<{t}>"), &format!("</{t}>")).to_string();
        let (amb, modelo) = (campo("tpAmb"), campo("mod"));
        let serie: u32 = campo("serie").parse().unwrap();
        let (ini, fim): (u64, u64) = (
            campo("nNFIni").parse().unwrap(),
            campo("nNFFin").parse().unwrap(),
        );
        let usado = |chaves: &mut dyn Iterator<Item = &Id>| {
            chaves
                .filter(|(a, _)| *a == amb)
                .map(|(_, c)| da_chave(c))
                .any(|(m, s, n, _)| m == modelo && s == serie && (ini..=fim).contains(&n))
        };
        let com_nota = usado(&mut self.notas.keys());
        let com_epec = usado(&mut self.epecs.keys());
        let de_antes = self
            .inutilizados
            .get(&(amb.clone(), modelo.clone(), serie, ini))
            .cloned();
        let (cstat, motivo, protocolo) = if com_nota || com_epec {
            self.indevidas.push(format!(
                "241 inutilizar numero usado ({modelo} {serie} {ini})"
            ));
            (
                "241",
                "Rejeicao: Um numero da faixa ja foi utilizado",
                String::new(),
            )
        } else if let Some(p) = de_antes {
            (
                "563",
                "Rejeicao: Ja existe pedido de Inutilizacao com a mesma faixa",
                p,
            )
        } else {
            let p = self.novo_protocolo();
            for n in ini..=fim {
                self.inutilizados
                    .insert((amb.clone(), modelo.clone(), serie, n), p.clone());
            }
            ("102", "Inutilizacao de numero homologado", p)
        };
        let np = tag_do_protocolo(&protocolo);
        format!(
            "<retInutNFe versao=\"4.00\" xmlns=\"{NS}\"><infInut><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic>\
             <cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo><cUF>35</cUF><ano>26</ano><CNPJ>11222333000181</CNPJ>\
             <mod>{modelo}</mod><serie>{serie}</serie><nNFIni>{ini}</nNFIni><nNFFin>{fim}</nNFFin>\
             <dhRecbto>2026-10-03T09:00:03-03:00</dhRecbto>{np}</infInut></retInutNFe>"
        )
    }

    /// O retorno de quem recusa sem olhar a nota: servico parado (108) ou recusa do momento.
    fn sem_olhar(servico: &str, corpo: &str, cstat: &str, motivo: &str) -> String {
        let amb = entre(corpo, "<tpAmb>", "</tpAmb>");
        match servico {
            AUT => cabecalho("retEnviNFe", corpo, cstat, motivo, ""),
            CON => cabecalho("retConsSitNFe", corpo, cstat, motivo, ""),
            EVT => lote_de_evento(amb, cstat, motivo, ""),
            INU => format!(
                "<retInutNFe versao=\"4.00\" xmlns=\"{NS}\"><infInut><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic>\
                 <cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo><cUF>35</cUF></infInut></retInutNFe>"
            ),
            _ => cabecalho("retConsStatServ", corpo, cstat, motivo, ""),
        }
    }

    /// Entre uma acao e outra passa o tempo: a UF fica sabendo dos EPEC do Ambiente Nacional.
    pub(super) fn sincronizar(&mut self, um_dia: bool) {
        if um_dia {
            // nenhum pedido passa um dia na rede
            self.atrasado = None;
        }
        for e in self.epecs.values_mut() {
            e.na_uf = e.na_uf || self.saudavel || um_dia || self.sorteio.chance(50);
        }
    }

    /// As chaves das notas que valem (autorizadas, nao canceladas), por `(tpAmb, modelo, valor)`: a venda.
    pub(super) fn por_venda(&self) -> BTreeMap<(String, String, String), BTreeSet<String>> {
        let mut v: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
        // as que a empresa recebeu nao sao vendas dela
        for ((amb, chave), n) in
            (self.notas.iter()).filter(|((_, c), n)| !n.cancelada && !self.nacional.e_recebida(c))
        {
            v.entry((amb.clone(), da_chave(chave).0, n.valor.clone()))
                .or_default()
                .insert(chave.clone());
        }
        v
    }
}

fn texto_do_protocolo(n: u64) -> String {
    format!("1352600{n:08}")
}

const AUTORIZADO: &str = "Autorizado o uso da NF-e";

fn mesmo_numero(a: &str, b: &str) -> bool {
    a[6..34] == b[6..34]
}

fn tag_do_protocolo(p: &str) -> String {
    if p.is_empty() {
        String::new()
    } else {
        format!("<nProt>{p}</nProt>")
    }
}

fn protocolo_xml(amb: &str, chave: &str, cstat: &str, motivo: &str, protocolo: &str) -> String {
    let np = tag_do_protocolo(protocolo);
    format!(
        "<protNFe versao=\"4.00\"><infProt><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic><chNFe>{chave}</chNFe>\
         <dhRecbto>2026-10-03T09:00:05-03:00</dhRecbto>{np}<cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo>\
         </infProt></protNFe>"
    )
}

/// Um retorno com o cabecalho comum (`tpAmb` do pedido).
fn cabecalho(raiz: &str, corpo: &str, cstat: &str, motivo: &str, miolo: &str) -> String {
    let amb = entre(corpo, "<tpAmb>", "</tpAmb>");
    format!(
        "<{raiz} versao=\"4.00\" xmlns=\"{NS}\"><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic><cStat>{cstat}</cStat>\
         <xMotivo>{motivo}</xMotivo><cUF>35</cUF><dhRecbto>2026-10-03T09:00:05-03:00</dhRecbto>{miolo}</{raiz}>"
    )
}

fn lote(amb: &str, protocolo: &str) -> String {
    let corpo = format!("<tpAmb>{amb}</tpAmb>");
    cabecalho("retEnviNFe", &corpo, "104", "Lote processado", protocolo)
}

fn lote_de_evento(amb: &str, cstat: &str, motivo: &str, registro: &str) -> String {
    format!(
        "<retEnvEvento versao=\"1.00\" xmlns=\"{NS}\"><idLote>1</idLote><tpAmb>{amb}</tpAmb><verAplic>TESTE</verAplic>\
         <cOrgao>35</cOrgao><cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo>{registro}</retEnvEvento>"
    )
}

fn proc_evento(evento: &str, registro: &str) -> String {
    format!("<procEventoNFe versao=\"1.00\">{evento}{registro}</procEventoNFe>")
}

/// O transporte sobre a [`Base`]: todos os clientes (os dois modelos, os dois ambientes) falam com a mesma.
#[derive(Clone)]
pub(super) struct Simulada(Arc<Mutex<Base>>);

impl Simulada {
    pub(super) fn nova(semente: u64) -> Self {
        Self(Arc::new(Mutex::new(Base {
            notas: BTreeMap::new(),
            epecs: BTreeMap::new(),
            inutilizados: BTreeMap::new(),
            indevidas: Vec::new(),
            saudavel: false,
            a_seguir: VecDeque::new(),
            atrasado: None,
            sorteio: Sorteio::novo(semente),
            protocolo: 0,
            diario: Vec::new(),
            nacional: Nacional::default(),
        })))
    }

    pub(super) fn base(&self) -> MutexGuard<'_, Base> {
        self.0.lock().unwrap()
    }
}

#[async_trait]
impl Transporte for Simulada {
    async fn enviar(
        &self,
        url: &str,
        corpo: Vec<u8>,
        _content_type: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        let corpo = String::from_utf8(corpo).unwrap();
        let servico = [AUT, CON, EVT, INU, STA, DIST]
            .into_iter()
            .find(|s| corpo.contains(&format!("wsdl/{s}\"")))
            .unwrap_or_else(|| panic!("servico que o servidor de teste nao tem: {url}"));
        let feito = {
            let mut b = self.base();
            let falha = b.sortear_falha(servico);
            let chegou = b.atrasado.take();
            let r = match falha {
                Falha::Nenhuma => Some(Ok((200, b.processar(servico, &corpo)))),
                Falha::PedidoPerdido => Some(Err(FalhaRede::Tempo)),
                Falha::PedidoAtrasado => {
                    b.atrasado = Some(corpo.clone());
                    Some(Err(FalhaRede::Tempo))
                }
                Falha::RespostaPerdida => {
                    b.processar(servico, &corpo);
                    Some(Err(FalhaRede::Tempo))
                }
                Falha::Ilegivel => {
                    b.processar(servico, &corpo);
                    Some(Ok((200, "<html>manutencao".to_string())))
                }
                Falha::ForaDoAr => Some(Ok((503, String::new()))),
                Falha::Parado => {
                    let m = "Servico Paralisado Momentaneamente";
                    Some(Ok((200, Base::sem_olhar(servico, &corpo, "108", m))))
                }
                Falha::Passageira => {
                    let (c, m) = if b.sorteio.chance(50) {
                        ("656", "Rejeicao: Consumo Indevido")
                    } else {
                        ("999", "Rejeicao: Erro nao catalogado")
                    };
                    Some(Ok((200, Base::sem_olhar(servico, &corpo, c, m))))
                }
                Falha::MorreAntes => None,
                Falha::MorreDepois => {
                    b.processar(servico, &corpo);
                    None
                }
            };
            let saiu = match &r {
                Some(Ok((_, x))) => entre(x, "<cStat>", "</cStat>").to_string(),
                _ => String::new(),
            };
            b.diario.push(format!("    {servico} {falha:?} {saiu}"));
            if let Some(antes) = chegou {
                let s = if antes.contains(&format!("wsdl/{AUT}\"")) {
                    AUT
                } else if antes.contains(&format!("wsdl/{EVT}\"")) {
                    EVT
                } else {
                    INU
                };
                b.processar(s, &antes);
                b.diario.push(format!("    {s} (o atrasado chegou)"));
            }
            r
        };
        match feito {
            Some(Ok((st, ret))) if ret.starts_with("<html") || ret.is_empty() => {
                Ok((st, ret.into_bytes()))
            }
            Some(Ok((st, ret))) if servico == DIST => Ok((st, no_envelope(&ret))),
            Some(Ok((st, ret))) => Ok((st, soap(servico, &ret))),
            Some(Err(f)) => Err(f),
            // o programa fechou no meio da chamada: quem esperava a resposta nao existe mais
            None => std::future::pending().await,
        }
    }
}
