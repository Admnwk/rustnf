// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A retomada do que ficou sem resultado: a varredura do limbo da biblioteca sobre a pasta de notas.
//!
//! A nota pendente e' consultada pela MESMA chave; se a SEFAZ diz que nao a recebeu, a MESMA NF-e assinada, que esta na pasta,
//! e' reenviada. Em nenhum caminho nasce outra nota. A nota em EPEC e' transmitida a SEFAZ da UF (o MOC 7.00, Visao Geral,
//! 3.3.6, da 168 horas depois do EPEC).
//!
//! A pendente emitida em EPEC de que a SEFAZ nao sabe nada tem o EPEC registrado de novo, o da MESMA NF-e, antes de ser
//! transmitida: sem ele a SEFAZ a recusa (468), e a recusa nao prova que o EPEC nao existe, porque o Ambiente Nacional pode
//! te-lo sem a UF saber ainda. Tirada da pasta, a venda sairia de novo. O EPEC que ja existe volta como duplicidade (573).
//!
//! So' se retoma a nota do ambiente da configuracao: a SEFAZ de producao diz que nao tem a nota de teste, e vice-versa.
//!
//! A pendente SUBSTITUIDA (a venda dela saiu em outro EPEC, [`super::epec_substituindo`]) e' so' CONSULTADA, nunca reenviada:
//! reenvia-la poderia deixar duas notas autorizadas para uma venda. O Manual de Contingencia da NF-e (MOC 7.00, Anexo III,
//! item 2.3.3) manda, quando a operacao normal volta, CANCELAR a pendente que saiu autorizada e INUTILIZAR a numeracao da que
//! nao foi autorizada nem denegada; a retomada diz qual dos dois e' o caso.
//!
//! Em AC, BA e SP o pedido de inutilizacao nao se aplica mais (Ajuste SINIEF 40/2026, clausula segunda, II): la' a pendente
//! que a SEFAZ nao tem sai da pasta no segundo 217, [`ENTRE_OS_217`] depois do primeiro, e o numero fica pulado.

use rustnf::nfe::sefaz::limbo::{self, Acao, Estado, NotaLocal, Politica};
use rustnf::nfe::sefaz::{inutilizacao, Desfecho, Resultado, Transporte};
use serde_json::{json, Value};

use super::duas_notas::DuasNotas;
use super::emissao::{aplicar_e_ler, aplicar_resultado, numero_inutilizado};
use super::eventos::{epec_recusado, gastar_o_numero, guardar, numero_ja_usado, registrar_o_epec};
use super::guia::nome_do_ambiente;
use super::resposta::{json_do_evento, json_do_resultado, nome_do_desfecho};
use super::Contexto;
use crate::erro::Erro;
use crate::notas::nfe::{ambiente_de, NotasNfe, Registro, Situacao};
use crate::notas::ErroNotas;

/// O que a retomada fez com uma nota.
#[derive(Debug, Clone)]
pub struct Retomada {
    /// Chave da nota.
    pub chave: String,
    /// Serie.
    pub serie: String,
    /// Numero.
    pub numero: String,
    /// `consultou`, `reenviou`, `registrou` (o EPEC, de novo), `transmitiu` (a nota em EPEC) ou `nada` (nem chegou a rede).
    pub acao: &'static str,
    /// O resultado da SEFAZ, em JSON (`status`, `frase`, `cstat`...); `Null` se nao chegou a rede.
    pub resultado: Value,
    /// A situacao da nota na pasta depois da retomada; `None` = saiu da pasta (rejeitada, EPEC vencido, ou outra janela a tirou).
    pub situacao: Option<Situacao>,
    /// Aviso para a pessoa, se houver; o das duas notas da venda vai em `duas_notas` ([`Retomada::aviso_inteiro`] junta).
    pub aviso: Option<String>,
    /// A nota e' a do EPEC, e a que ela substituiu pede uma providencia que nenhuma outra linha desta retomada diz.
    pub duas_notas: Option<DuasNotas>,
    /// O nome do desfecho (`autorizada`, `sem_resposta`...); `outro_ambiente` na nota que nao e' do ambiente da
    /// configuracao, `epec_vencido` na de EPEC que nao se registrou a tempo, `numero_pulado` na substituida que a SEFAZ nao tem
    /// e que saiu da pasta na UF sem inutilizacao, `epec_sem_nota` na que tem EPEC na SEFAZ e saiu da
    /// pasta sem ser transmitida, `epec_sem_marca` na que tem EPEC e a pasta nao gravou isso, e vazio nas demais que nao
    /// chegaram a rede.
    pub status: &'static str,
}

impl Retomada {
    /// A nota que nao andou, so' com o aviso: a situacao fica a da pasta.
    fn so_aviso(r: &Registro, acao: &'static str, aviso: String) -> Self {
        Self {
            chave: r.chave.clone(),
            serie: r.serie.clone(),
            numero: r.numero.clone(),
            acao,
            resultado: Value::Null,
            situacao: Some(r.situacao),
            aviso: Some(aviso),
            duas_notas: None,
            status: "",
        }
    }

    /// Outra janela tirou a nota da pasta depois de a lista ser lida.
    fn tirada_da_pasta(r: &Registro) -> Self {
        let aviso = format!("Nota {}: outra janela a tirou da pasta", r.chave);
        Self {
            situacao: None,
            ..Self::so_aviso(r, "nada", aviso)
        }
    }

    /// A SEFAZ tem o EPEC da nota, e outra janela a tirou da pasta: nao ha' o que retomar, e o numero nao esta livre.
    fn epec_sem_nota(r: &Registro, acao: &'static str) -> Self {
        Self {
            situacao: None,
            status: "epec_sem_nota",
            ..Self::so_aviso(
                r,
                acao,
                format!("Nota {}: {}", r.chave, super::eventos::AVISO_EPEC_SEM_NOTA),
            )
        }
    }

    /// A SEFAZ tem o EPEC da nota, e a pasta nao gravou isso (`e`): falta transmitir a NF-e, entao aqui se manda retomar, e nao
    /// "nao repita". `anote` = o protocolo, se ele veio.
    fn epec_sem_marca(r: &Registro, acao: &'static str, e: ErroNotas, anote: &str) -> Self {
        let motivo = super::AvisoDaPasta::from(e).motivo;
        Self {
            status: "epec_sem_marca",
            ..Self::so_aviso(
                r,
                acao,
                format!(
                    "Nota {}: o EPEC esta registrado no Ambiente Nacional, mas a pasta de notas nao o marcou ({motivo}). A NF-e ainda NAO foi transmitida: acerte a pasta e retome de novo, dentro do prazo do EPEC (168 horas da emissao){anote}",
                    r.chave
                ),
            )
        }
    }

    /// O `cStat` da recusa; `None` = a nota nao foi recusada.
    fn cstat_da_recusa(&self) -> Option<&str> {
        self.resultado["cstat"]
            .as_str()
            .filter(|_| self.status == "rejeitada")
    }

    /// A recusa diz que o numero esta inutilizado: a venda nao saiu, e ele nao volta a ser o proximo livre.
    #[must_use]
    pub fn numero_inutilizado(&self) -> bool {
        self.cstat_da_recusa().is_some_and(numero_inutilizado)
    }

    /// A nota segue na pasta com o numero inutilizado, e nao troca de numero (a off-line e a do EPEC): corrigir nao adianta.
    #[must_use]
    pub fn segue_inutilizada(&self) -> bool {
        self.numero_inutilizado()
            && (self.situacao == Some(Situacao::Epec)
                || (self.situacao == Some(Situacao::Pendente) && self.off_line()))
    }

    /// A pasta nao gravou a recusa: a nota comum, que sairia dela, segue pendente, e a off-line e a do EPEC, que ficam, so' se
    /// corrigem com a recusa anotada. Na do EPEC (`registrou`), ela segue porque a recusa nao prova que nao ha' EPEC.
    #[must_use]
    pub fn recusa_sem_gravar(&self) -> bool {
        // com o numero de outra nota (539), a off-line tambem sairia
        let sairia = match self.status {
            "numero_ja_usado" => true,
            "rejeitada" => self.acao != "registrou" && !self.off_line(),
            _ => false,
        };
        self.resultado[NAO_GRAVADA] == true || (sairia && self.situacao == Some(Situacao::Pendente))
    }

    /// O `tpEmis` esta na chave.
    fn off_line(&self) -> bool {
        self.chave.as_bytes().get(34) == Some(&b'9')
    }

    /// A recusa diz que o numero ja e' de outra nota, que pode ser a desta venda: ele nao volta a ser o proximo livre.
    #[must_use]
    pub fn numero_de_outra(&self) -> bool {
        let no_epec = self.acao == "registrou" && !self.numero_inutilizado();
        self.status == "numero_ja_usado"
            || (no_epec && self.cstat_da_recusa().is_some_and(numero_ja_usado))
    }

    /// A chave do EPEC que substituiu esta nota (vazio = nao foi substituida). Vai no `resultado` da consulta.
    #[must_use]
    pub fn substituida_por(&self) -> &str {
        self.resultado
            .get("substituida_por")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// O que a pessoa tem de fazer com a nota substituida, pela norma (MOC 7.00, Anexo III, item 2.3.3): `cancelar` (a SEFAZ
    /// a autorizou), `inutilizar` (a SEFAZ nao a tem, e a UF ainda inutiliza), `consultar` (retomar de novo) ou
    /// [`Registro::COM_O_CONTADOR`] (a SEFAZ tem o EPEC dela e o da nota que a substituiu); vazio = nada. Vai no `resultado` da
    /// consulta. No EPEC vencido, `inutilizar` ou vazio, conforme a UF.
    #[must_use]
    pub fn a_fazer(&self) -> &str {
        self.resultado
            .get("a_fazer")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// A SEFAZ respondeu que nao tem esta nota, e ela so' espera a segunda consulta, uma hora depois da primeira.
    #[must_use]
    pub fn espera_a_confirmacao(&self) -> bool {
        self.resultado[ESPERA] == "confirmacao"
    }

    /// A nota saiu com o numero pulado, e a do EPEC no lugar dela tambem nao vale (ou nao se leu).
    #[must_use]
    pub fn venda_sem_nota(&self) -> bool {
        self.resultado["sem_nota"] == true
    }

    /// O [`Retomada::aviso`] e o das duas notas da venda, num texto so'.
    #[must_use]
    pub fn aviso_inteiro(&self) -> Option<String> {
        let (n, s, c) = (&self.numero, &self.serie, &self.chave);
        let corrige = if self.segue_inutilizada() {
            Some(super::correcao::segue_inutilizada(n, s, c))
        } else {
            self.corrige_em_epec()
                .then(|| super::correcao::como_corrigir(n, s, c))
        };
        juntos(
            juntos(self.aviso.clone(), corrige),
            self.duas_notas.map(|d| d.texto().to_string()),
        )
    }

    /// A SEFAZ da UF recusou a transmissao da nota em EPEC: ela sai de novo, corrigida, com a mesma chave.
    #[must_use]
    pub fn corrige_em_epec(&self) -> bool {
        self.recusada_em_epec() && !self.recusa_sem_gravar()
    }

    /// A SEFAZ da UF recusou a transmissao da nota em EPEC, anotada ou nao na pasta.
    fn recusada_em_epec(&self) -> bool {
        self.acao == "transmitiu"
            && self.status == "rejeitada"
            && self.situacao == Some(Situacao::Epec)
    }

    /// O JSON: `chave`, `serie`, `numero`, `acao`, `status`, `situacao`, `aviso` e `resultado`; e, na nota substituida,
    /// `substituida_por` e `a_fazer`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json!({
            "chave": self.chave,
            "serie": self.serie,
            "numero": self.numero,
            "acao": self.acao,
            "status": self.status,
            "situacao": self.situacao.map(Situacao::texto),
            "aviso": self.aviso_inteiro(),
            "resultado": self.resultado,
        });
        if !self.substituida_por().is_empty() {
            v["substituida_por"] = json!(self.substituida_por());
        }
        if !self.a_fazer().is_empty() {
            v["a_fazer"] = json!(self.a_fazer());
        }
        v
    }
}

/// A pessoa pediu a retomada agora: a nota emitida ha menos de 1 segundo, ou com o relogio que depois voltou, tambem vai. Sem
/// isto ela ficava fora da resposta, como se nao houvesse nada pendente.
fn local(r: &Registro, nfe_assinada: String, agora: i64) -> NotaLocal {
    let antes = agora.saturating_sub(1);
    NotaLocal {
        chave: r.chave.clone(),
        estado: Estado::Pendente,
        desde: r.desde.min(antes),
        tentativas: r.tentativas,
        ultima: r.ultima.map(|u| u.min(antes)),
        nfe_assinada,
    }
}

#[cfg(test)]
thread_local! {
    /// O que outra janela faz entre a leitura da lista e a marca da tentativa.
    pub(super) static ANTES_DA_MARCA: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Retoma TODAS as notas pendentes e em EPEC da pasta, uma a uma: a pendente e' consultada (e reenviada, se a SEFAZ diz que
/// nao a recebeu; a emitida em EPEC tem o EPEC registrado de novo); a em EPEC e' transmitida, e tambem a pendente de que a
/// SEFAZ so' tem o EPEC (124). A nota do outro ambiente so' volta com o aviso. A pessoa pede a retomada, entao a espera entre
/// as consultas e' so' a de 1 segundo, o minimo que a biblioteca admite.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas, ou a pasta que nao le. Falha de uma nota (rede, erro de uso, a pasta que nao
/// grava o resultado dela) nao interrompe as outras: volta no `aviso` dela. O que a SEFAZ respondeu e a pasta nao
/// gravou se recupera na proxima retomada (a consulta devolve o mesmo resultado).
pub async fn retomar<T: Transporte>(ctx: &Contexto<'_, T>) -> Result<Vec<Retomada>, Erro> {
    let notas = ctx.pasta()?;
    // a correcao da off-line (NFC-e) e o EPEC no lugar de uma pendente (NF-e) mudam o que se vai mandar
    let _vez = notas.vez_de_enviar()?;
    let ambiente = ctx.cliente.ambiente();
    let (todas, do_outro): (Vec<Registro>, Vec<Registro>) = notas
        .a_resolver()?
        .into_iter()
        .partition(|r| ambiente_de(&r.ambiente) == ambiente);
    let agora = ctx.segundos();
    // a substituida so' e' consultada (abaixo): fora desta lista a biblioteca nunca a recebe, e so' ela reenvia
    // (em qualquer situacao: a que estivesse em EPEC, transmitida, seria a segunda nota da venda)
    let (substituidas, demais): (Vec<&Registro>, Vec<&Registro>) =
        todas.iter().partition(|r| !r.substituida_por.is_empty());
    // enviada com o certificado de outra empresa, a SEFAZ a recusaria (213): a pendente sairia da pasta, e a do EPEC voltaria com o
    // pedido de corrigir uma nota que esta certa
    let (demais, alheias): (Vec<&Registro>, Vec<&Registro>) = demais
        .into_iter()
        .partition(|r| e_do_certificado(ctx.certificado, &r.chave));
    let (comuns, em_epec): (Vec<&Registro>, Vec<&Registro>) = demais
        .into_iter()
        .partition(|r| r.situacao == Situacao::Pendente);
    let mut saida = Vec::new();
    let mut pendentes: Vec<NotaLocal> = Vec::new();
    for r in &comuns {
        let assinada = match notas.ler_assinada(&r.chave) {
            // CALADO-OK: sem a NF-e assinada na pasta a varredura so' consulta, e o aviso dela diz isso
            Ok(xml) => xml.unwrap_or_default(),
            // a que outra janela tirou da pasta se diz abaixo, na marca da tentativa
            Err(ErroNotas::NaoEncontrada) => String::new(),
            // ela esta la: tida como perdida, mandaria a pessoa ao fiscal, e a autorizada ficaria sem o arquivo
            Err(e) => {
                saida.push(Retomada::so_aviso(r, "nada", nao_leu(&r.chave, &e)));
                continue;
            }
        };
        pendentes.push(local(r, assinada, agora));
    }
    let politica = Politica {
        primeira_apos: 1,
        espera_inicial: 1,
        fator: 1,
        espera_max: 1,
        aviso_apos: 1800,
        max_por_rodada: pendentes.len().max(1),
    };
    for r in alheias {
        saida.push(so_consultar(ctx, r).await?);
    }
    // antes da rede: a emissao que ainda espera a resposta em outra janela ve que a nota ja tem quem cuide dela
    #[cfg(test)]
    ANTES_DA_MARCA.with(|f| {
        if let Some(mexe) = f.borrow_mut().take() {
            mexe();
        }
    });
    let vao: Vec<String> = limbo::devidas(&pendentes, agora, &politica)
        .iter()
        .map(|n| n.chave.clone())
        .collect();
    // a pasta que nao grava nao impede a consulta (o aviso vai com o que a SEFAZ responder), mas sem a marca nada se reenvia:
    // a nota que outra janela tirou da pasta sairia na SEFAZ sem estar aqui, com o numero livre
    let mut sem_gravar: Vec<(&str, String, bool)> = Vec::new();
    for r in comuns.iter().filter(|r| vao.contains(&r.chave)) {
        if let Err(e) = notas.marcar_tentativa(&r.chave, agora) {
            if e == ErroNotas::NaoEncontrada {
                pendentes.retain(|n| n.chave != r.chave);
                saida.push(Retomada::tirada_da_pasta(r));
                continue;
            }
            let mut tem_xml = false;
            for n in pendentes.iter_mut().filter(|n| n.chave == r.chave) {
                tem_xml = !n.nfe_assinada.is_empty();
                n.nfe_assinada.clear();
            }
            sem_gravar.push((&r.chave, nao_gravou(&r.chave, &e), tem_xml));
        }
    }
    // as em EPEC, mais a pendente cujo EPEC a SEFAZ tem e a pasta nao sabia: as duas so' falta transmitir
    let mut a_transmitir: Vec<Registro> = em_epec.into_iter().cloned().collect();
    // as emitidas em EPEC de que a SEFAZ nao sabe nada
    let mut a_registrar: Vec<&Registro> = Vec::new();
    for mut passo in limbo::varrer(ctx.cliente, &pendentes, agora, &politica).await {
        if let Some(res) = passo.resultado.take() {
            let recusada = matches!(res.desfecho, Desfecho::Rejeitada { .. });
            let res = sem_a_recusa_do_momento(res, "");
            if recusada && matches!(res.desfecho, Desfecho::Indisponivel { .. }) {
                // o aviso da varredura diz "recusada"
                passo.aviso = Some(format!("Nota {}: {}", passo.chave, res.frase));
            }
            passo.resultado = Some(res);
        }
        let Some(r) = todas.iter().find(|r| r.chave == passo.chave) else {
            continue;
        };
        if let Some(Desfecho::SoEpec { .. }) = passo.resultado.as_ref().map(|x| &x.desfecho) {
            match notas.marcar_epec(&r.chave) {
                Ok(r) if r.situacao == Situacao::Epec && r.substituida_por.is_empty() => {
                    a_transmitir.push(r);
                }
                // outra janela a resolveu (ou a trocou) enquanto a SEFAZ respondia: vale o que ela gravou
                Ok(r) => {
                    let aviso = format!(
                        "Nota {}: mudou enquanto a SEFAZ respondia; se ela ainda estiver na lista, retome de novo",
                        r.chave
                    );
                    saida.push(Retomada::so_aviso(&r, "consultou", aviso));
                }
                Err(e) => {
                    let mut feito = if matches!(e, ErroNotas::NaoEncontrada) {
                        Retomada::epec_sem_nota(r, "consultou")
                    } else {
                        Retomada::epec_sem_marca(r, "consultou", e, "")
                    };
                    if let Some(res) = &passo.resultado {
                        feito.resultado = json_do_resultado(res);
                    }
                    saida.push(feito);
                }
            }
            continue;
        }
        if limbo::e_de_epec(&r.chave)
            && passo.resultado.as_ref().map(|x| &x.desfecho) == Some(&Desfecho::NaoRecebida)
        {
            // sem a marca na pasta, a emissao em outra janela poderia tirar dela a nota deste EPEC
            if let Some((_, aviso, _)) = sem_gravar.iter().find(|(c, ..)| *c == r.chave) {
                saida.push(Retomada::so_aviso(r, "consultou", aviso.clone()));
                continue;
            }
            a_registrar.push(r);
            continue;
        }
        let mut aviso = passo.aviso;
        if passo.resultado.as_ref().is_some_and(|x| x.outro_conteudo) {
            aviso = juntos(aviso, Some(de_outro_conteudo(&r.chave)));
        }
        let (situacao, resultado, status) = match &passo.resultado {
            Some(res) => {
                let status = nome_do_desfecho(&res.desfecho);
                let mut resultado = json_do_resultado(res);
                let situacao = aplicar_resultado(notas, r, res, false).unwrap_or_else(|e| {
                    aviso = juntos(aviso.take(), Some(nao_gravou(&r.chave, &e)));
                    marcar_a_recusa(&mut resultado, status);
                    Some(r.situacao)
                });
                (situacao, resultado, status)
            }
            None => (Some(r.situacao), Value::Null, ""),
        };
        if let Some((_, a, tem_xml)) = sem_gravar.iter().find(|(c, ..)| *c == r.chave) {
            // no 217 o aviso da varredura e' o da nota sem XML: so' vale se o XML falta mesmo
            let nao_consta =
                passo.resultado.as_ref().map(|x| &x.desfecho) == Some(&Desfecho::NaoRecebida);
            if *tem_xml && nao_consta {
                aviso = None;
            }
            // a gravacao do resultado tambem falhou: e' o mesmo aviso
            if !aviso.as_deref().is_some_and(|x| x.contains(a.as_str())) {
                aviso = juntos(aviso, Some(a.clone()));
            }
        }
        if r.offline && status == "numero_ja_usado" && situacao.is_none() {
            aviso = juntos(
                aviso,
                Some(super::emissao::o_cupom_saiu_da_lista(
                    &r.chave,
                    notas.cupom_guardado(&r.chave)?,
                )),
            );
        }
        saida.push(Retomada {
            chave: r.chave.clone(),
            serie: r.serie.clone(),
            numero: r.numero.clone(),
            acao: match passo.acao {
                Acao::Consultou => "consultou",
                Acao::Reenviou => "reenviou",
                _ => "nada",
            },
            resultado,
            situacao,
            aviso,
            duas_notas: None,
            status,
        });
    }
    let mut avisos_do_epec: Vec<(String, String)> = Vec::new();
    for r in a_registrar {
        match registrar_de_novo(ctx, r, agora).await {
            Ok(Registrada::NoAmbienteNacional(r, aviso)) => {
                if let Some(aviso) = aviso {
                    avisos_do_epec.push((r.chave.clone(), aviso));
                }
                a_transmitir.push(*r);
            }
            Ok(Registrada::Ainda(feito)) => saida.push(*feito),
            Err(e) => saida.push(Retomada::so_aviso(r, "registrou", nao_gravou(&r.chave, &e))),
        }
    }
    for r in substituidas {
        // lida de novo: se o EPEC no lugar dela acabou de ser recusado, ela voltou a ser uma pendente comum
        let atual = match notas.registro(&r.chave) {
            Ok(atual) => atual,
            Err(e) => {
                let aviso = format!("Nota {}: a pasta de notas nao a le mais ({e})", r.chave);
                saida.push(Retomada {
                    // so' a que outra janela tirou da pasta deixou de estar pendente
                    situacao: (e != ErroNotas::NaoEncontrada).then_some(r.situacao),
                    ..Retomada::so_aviso(r, "nada", aviso)
                });
                continue;
            }
        };
        if atual.substituida_por.is_empty() {
            let aviso = format!(
                "Nota {}: o EPEC no lugar dela nao saiu, e a venda voltou para esta nota: retome de novo",
                r.chave
            );
            saida.push(Retomada::so_aviso(&atual, "nada", aviso));
            continue;
        }
        match consultar_substituida(ctx, r, agora, &politica).await {
            Ok(feito) => saida.extend(feito),
            Err(e) => saida.push(Retomada::so_aviso(r, "consultou", nao_gravou(&r.chave, &e))),
        }
    }
    // a linha que a pasta nao gravou traz a situacao de antes: ela nao manda cancelar nada
    let mut nao_gravadas: Vec<&str> = Vec::new();
    for r in &a_transmitir {
        // o EPEC se registrou e a pasta nao o guardou: nem a autorizacao da nota nem a falha da transmissao apagam isso
        let do_epec = avisos_do_epec
            .iter()
            .find(|(c, _)| *c == r.chave)
            .map(|(_, a)| a.clone());
        match transmitir(ctx, r).await {
            Ok((mut feito, gravou)) => {
                if !gravou {
                    nao_gravadas.push(&r.chave);
                }
                feito.aviso = juntos(feito.aviso, do_epec);
                saida.push(feito);
            }
            Err(e) => {
                nao_gravadas.push(&r.chave);
                let mut feito = Retomada::so_aviso(r, "transmitiu", nao_gravou(&r.chave, &e));
                feito.aviso = juntos(feito.aviso, do_epec);
                saida.push(feito);
            }
        }
    }
    for f in &mut saida {
        if f.status == "numero_pulado" {
            dizer_se_a_venda_ficou_sem_nota(notas, f);
        } else if f.a_fazer() == "inutilizar" && nunca_sera_autorizada(notas, f.substituida_por()) {
            f.aviso = juntos(f.aviso.take(), Some(SEM_NOTA_NENHUMA.into()));
            f.resultado["sem_nota"] = json!(true);
        }
    }
    // a NF-e do EPEC denegada agora mesmo faz da substituida a unica nota da venda: a ordem de cancela-la caiu
    let sem_valor: Vec<(String, String)> = saida
        .iter()
        .filter(|f| matches!(f.situacao, Some(Situacao::Denegada | Situacao::Cancelada)))
        .map(|f| (f.chave.clone(), f.numero.clone()))
        .collect();
    // a original pode ter sido autorizada numa retomada de antes, e nem estar nesta lista: quem lembra dela e' a linha do EPEC
    let ja_mandam_cancelar: Vec<String> = saida
        .iter()
        .filter(|f| f.a_fazer() == "cancelar")
        .map(|f| f.chave.clone())
        .collect();
    for f in &mut saida {
        let Some(situacao) = f
            .situacao
            // a recusa que nao se gravou deixa a nota em EPEC, como a pasta diz: a original segue na resposta
            .filter(|_| f.recusada_em_epec() || !nao_gravadas.contains(&f.chave.as_str()))
        else {
            continue;
        };
        let da_lista = todas.iter().find(|r| r.chave == f.chave);
        let Some(r) = da_lista.filter(|r| !r.substitui.is_empty()) else {
            continue;
        };
        // a linha e' a de antes da transmissao: a recusa de agora vai junto
        let mut antes = r.clone();
        if f.recusada_em_epec() {
            // CALADO-OK: sem o cStat, a nota so' consta como recusada
            let cstat = f.cstat_da_recusa().unwrap_or(f.status);
            // sem a anotacao na pasta, ela se retoma antes de corrigir
            antes.recusa = if f.recusa_sem_gravar() {
                String::new()
            } else {
                format!("cStat {cstat}")
            };
            antes.ja_recusada = true;
        }
        f.duas_notas = DuasNotas::depois_do_evento(notas, &antes, situacao).filter(|d| {
            *d != DuasNotas::CanceleAOriginal || !ja_mandam_cancelar.contains(&r.substitui)
        });
    }
    let recusadas: Vec<(String, String, bool, bool)> = saida
        .iter()
        .filter(|f| f.recusada_em_epec())
        .map(|f| {
            (
                f.chave.clone(),
                f.numero.clone(),
                f.segue_inutilizada(),
                f.recusa_sem_gravar(),
            )
        })
        .collect();
    for f in saida.iter_mut().filter(|f| f.a_fazer() == "cancelar") {
        if let Some((_, epec, inutilizada, sem_anotar)) =
            recusadas.iter().find(|(c, ..)| c == f.substituida_por())
        {
            f.aviso = Some(if *inutilizada {
                format!(
                    "a SEFAZ autorizou esta nota, e a NF-e {epec}, do EPEC no lugar dela, nao sera autorizada, com o numero \
                     inutilizado: nao cancele esta, e fale com o contador"
                )
            } else if *sem_anotar {
                format!(
                    "a SEFAZ autorizou esta nota e recusou a NF-e {epec}, do EPEC no lugar dela, e a pasta nao gravou a \
                     recusa: retome de novo antes de corrigir a {epec}, e so' cancele esta depois que ela for autorizada"
                )
            } else {
                format!(
                    "a SEFAZ autorizou esta nota e recusou a NF-e {epec}, do EPEC no lugar dela: corrija a {epec}, e so' \
                     cancele esta depois que ela for autorizada"
                )
            });
            f.resultado["a_fazer"] = json!("consultar");
        }
        if let Some((_, epec)) = sem_valor.iter().find(|(c, _)| c == f.substituida_por()) {
            f.aviso = Some(a_unica_da_venda(epec));
            f.resultado["a_fazer"] = Value::Null;
        }
    }
    for r in &do_outro {
        let aviso = format!(
            "Nota {}: ela e' de {}, e a configuracao esta em {}: volte ao ambiente dela para retoma-la",
            r.chave,
            nome_do_ambiente(ambiente_de(&r.ambiente)),
            nome_do_ambiente(ambiente)
        );
        saida.push(Retomada {
            status: "outro_ambiente",
            ..Retomada::so_aviso(r, "nada", aviso)
        });
    }
    Ok(saida)
}

/// O que o novo registro do EPEC deu.
enum Registrada {
    /// O Ambiente Nacional tem o EPEC: falta transmitir a NF-e. O aviso e' o da pasta que nao guardou o evento.
    NoAmbienteNacional(Box<Registro>, Option<String>),
    /// Recusado (a nota saiu da pasta, se a recusa prova que nao ha EPEC) ou ainda sem resposta.
    Ainda(Box<Retomada>),
}

/// A recusa do novo registro prova que o EPEC desta nota nao existe? O Ambiente Nacional procura outro EPEC do numero (485)
/// antes de olhar a NF-e do numero, a inutilizacao e o cadastro do destinatario (MOC 7.00, Visao Geral, tabela 5-45, 3P12-10
/// em diante): recusado por um destes, nao havia EPEC. As recusas de antes (certificado, schema, 142, 656...) nao dizem
/// nada, e a nota segue na pasta: nem o 228, que confere so' a data, antes de procurar o EPEC.
fn prova_que_nao_ha_epec(cstat: &str) -> bool {
    matches!(
        cstat,
        "232" | "233" | "234" | "302" | "303" | "305" | "306" | "624" | "661" | "662"
    )
}

/// O tempo entre os dois 217 que provam que o EPEC nao chegou, em segundos: o Ambiente Nacional o passa a UF em "poucos
/// minutos" (MOC 7.00, Visao Geral, 3.3.17.2).
const ENTRE_OS_217: i64 = 3600;

/// A SEFAZ da UF do emitente ainda recebe o pedido de inutilizacao? Em AC, BA e SP, nao.
fn a_uf_inutiliza<T: Transporte>(ctx: &Contexto<'_, T>) -> bool {
    let uf = ctx.cliente.uf();
    let dia = ctx
        .agora
        .with_timezone(&rustnf::nfse::base::fuso_da_sigla(uf))
        .date_naive();
    // CALADO-OK: a UF ja foi conferida ao montar o cliente
    inutilizacao::disponivel(uf, ctx.cliente.ambiente(), dia).unwrap_or(true)
}

/// O que se diz do numero que nao saiu na UF que nao inutiliza mais.
fn fica_pulado<T: Transporte>(ctx: &Contexto<'_, T>, r: &Registro) -> String {
    format!(
        "o numero {} fica pulado, sem nada a enviar: em {} o pedido de inutilizacao nao se aplica mais (Ajuste SINIEF 40/2026)",
        r.numero,
        ctx.cliente.uf()
    )
}

/// O que a linha da substituida espera, no `resultado`: a resposta do EPEC no lugar dela, ou o segundo 217.
const ESPERA: &str = "espera";

/// A substituida que a SEFAZ nao tem, na UF que nao inutiliza mais: `(o que ela ainda espera, aviso)`; `None` = saiu da
/// pasta. Ela so' sai no segundo 217, e com o EPEC no lugar dela ja respondido: recusado, ele devolveria a venda para esta
/// nota. O destino da venda quem diz e' [`dizer_se_a_venda_ficou_sem_nota`], depois de o EPEC ser transmitido.
fn encerrar_a_substituida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    notas: &NotasNfe,
    r: &Registro,
    epec: &str,
    agora: i64,
) -> Result<(Option<&'static str>, String), ErroNotas> {
    let sem_resposta = match notas.registro(&r.substituida_por) {
        Ok(e) => e.situacao == Situacao::Pendente,
        Err(ErroNotas::NaoEncontrada) => false,
        Err(e) => return Err(e),
    };
    let primeiro = r.nao_consta_desde.unwrap_or(agora);
    if !sem_resposta && agora.saturating_sub(primeiro) >= ENTRE_OS_217 {
        let guardou = notas.encerrar_a_substituida(&r.chave)?;
        return Ok((
            None,
            format!(
                "a SEFAZ nao tem esta nota: ela saiu da pasta{}; {}",
                if guardou { ", com o XML guardado" } else { "" },
                fica_pulado(ctx, r)
            ),
        ));
    }
    notas.anotar_nao_consta(&r.chave, agora)?;
    Ok(if sem_resposta {
        (
            Some("epec"),
            format!(
                "a SEFAZ nao tem esta nota, e o EPEC da NF-e {epec}, no lugar dela, ainda esta sem resposta: retome de novo"
            ),
        )
    } else {
        (
            Some("confirmacao"),
            format!(
                "a SEFAZ nao tem esta nota: retome de novo daqui a 1 hora, para confirmar, e ela sai da pasta; {}",
                fica_pulado(ctx, r)
            ),
        )
    })
}

/// A SEFAZ nao tem a original, e a do EPEC no lugar dela tem o numero inutilizado.
const SEM_NOTA_NENHUMA: &str = "a NF-e do EPEC no lugar dela nao sera autorizada, com o numero inutilizado: a venda ficou sem nota, fale com o contador";

/// A NF-e do EPEC `chave` foi recusada com o numero inutilizado?
fn nunca_sera_autorizada(notas: &NotasNfe, chave: &str) -> bool {
    // CALADO-OK: a que nao se le agora fica com a linha dela, que diz por que
    !chave.is_empty()
        && notas
            .registro(chave)
            .is_ok_and(|e| e.situacao == Situacao::Epec && e.recusa_de_inutilizado())
}

/// A nota que saiu da pasta com o numero pulado: se a do EPEC, no lugar dela, foi cancelada ou denegada (ate' nesta mesma
/// retomada), a venda ficou sem nota nenhuma, e a linha o diz.
fn dizer_se_a_venda_ficou_sem_nota(notas: &NotasNfe, f: &mut Retomada) {
    let aviso = match notas.registro(f.substituida_por()).map(|e| e.situacao) {
        Ok(Situacao::Epec) if nunca_sera_autorizada(notas, f.substituida_por()) => SEM_NOTA_NENHUMA,
        Ok(Situacao::Epec | Situacao::Autorizada | Situacao::Pendente) => return,
        Ok(_) | Err(ErroNotas::NaoEncontrada) => {
            "a NF-e do EPEC no lugar dela tambem nao vale: a venda ficou sem nota"
        }
        Err(_) => "a pasta nao leu a NF-e do EPEC no lugar dela: confira se ela vale",
    };
    f.aviso = juntos(f.aviso.take(), Some(aviso.into()));
    f.resultado["sem_nota"] = json!(true);
}

/// O EPEC so' se registra ate' um dia depois da emissao (228): passado o prazo, a nota nao tem mais como sair.
fn epec_vencido(r: &Registro, agora: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::DateTime::parse_from_rfc3339(&r.emissao)
        .is_ok_and(|emissao| agora.signed_duration_since(emissao) > chrono::Duration::days(1))
}

/// A nota de EPEC com o prazo vencido de que a UF nao sabe nada. Um 217 so' nao basta: o relogio daqui pode estar errado, e a
/// UF que acabou de voltar ainda nao tem os EPEC. Com o segundo, [`ENTRE_OS_217`] depois, a nota sai da pasta; o numero nao
/// volta a ser o proximo livre, e se inutiliza como o de qualquer nota que nao saiu (onde a UF ainda inutiliza).
fn encerrar_o_vencido<T: Transporte>(
    ctx: &Contexto<'_, T>,
    notas: &NotasNfe,
    r: &Registro,
    agora: i64,
) -> Result<Retomada, ErroNotas> {
    let com_aviso =
        |aviso: String| Retomada::so_aviso(r, "consultou", format!("Nota {}: {aviso}", r.chave));
    // o relogio da espera e' o do primeiro 217: retomar de novo antes da hora nao o adia
    let primeiro = r.nao_consta_desde.unwrap_or(agora);
    if agora.saturating_sub(primeiro) >= ENTRE_OS_217 {
        gastar_o_numero(notas, r)?;
        notas.descartar_pendente(&r.chave)?;
        let (resultado, numero) = if a_uf_inutiliza(ctx) {
            (
                json!({"a_fazer": "inutilizar"}),
                format!("inutilize o numero {}", r.numero),
            )
        } else {
            (Value::Null, fica_pulado(ctx, r))
        };
        return Ok(Retomada {
            situacao: None,
            status: "epec_vencido",
            resultado,
            ..com_aviso(format!(
                "o EPEC dela nao chegou a ser registrado, e o prazo de 1 dia passou: a nota saiu da pasta; {numero}"
            ))
        });
    }
    notas.anotar_nao_consta(&r.chave, agora)?;
    Ok(com_aviso(
        "a SEFAZ nao tem o EPEC dela, e o prazo de 1 dia para registra-lo passou: retome de novo daqui a 1 hora, para confirmar"
            .to_string(),
    ))
}

/// O `cStat` da UF que ainda nao recebeu do Ambiente Nacional o EPEC, que existe.
pub(super) const EPEC_A_CAMINHO: &str = "468";

/// A recusa e' do pedido naquela hora (656, consumo indevido; 999, erro nao catalogado), e nao da nota?
fn recusa_do_momento(cstat: &str) -> bool {
    matches!(cstat, "656" | "999")
}

/// A nota recusada so' naquela hora fica na pasta para ir de novo mais tarde: o primeiro envio dela pode estar em andamento em
/// outra janela, e sair autorizado. `mais` e' o `cStat` que tambem passa com a espera (vazio = nenhum).
pub(super) fn sem_a_recusa_do_momento(mut res: Resultado, mais: &str) -> Resultado {
    if let Desfecho::Rejeitada { cstat, motivo, .. } = &res.desfecho {
        if recusa_do_momento(cstat) || cstat == mais {
            res.frase = format!(
                "A SEFAZ nao aceitou o pedido agora ({cstat}): {}. A nota segue como estava: retome de novo mais tarde, \
                 e nao emita outra no lugar.",
                motivo.trim_end().trim_end_matches('.')
            );
            res.desfecho = Desfecho::Indisponivel {
                cstat: cstat.clone(),
                motivo: motivo.clone(),
            };
        }
    }
    res
}

/// Registra de novo o EPEC da MESMA NF-e assinada, que a SEFAZ diz nao ter.
async fn registrar_de_novo<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &Registro,
    agora: i64,
) -> Result<Registrada, Erro> {
    let notas = ctx.pasta()?;
    let ainda = |acao, aviso| {
        Registrada::Ainda(Box::new(Retomada::so_aviso(
            r,
            acao,
            format!("Nota {}: {aviso}", r.chave),
        )))
    };
    if epec_vencido(r, ctx.agora) {
        return Ok(Registrada::Ainda(Box::new(encerrar_o_vencido(
            ctx, notas, r, agora,
        )?)));
    }
    let Some(assinada) = notas.ler_assinada(&r.chave)? else {
        return Ok(ainda(
            "consultou",
            "a SEFAZ nao a tem, e a NF-e assinada nao esta na pasta: confira no fiscal antes de emitir outra".to_string(),
        ));
    };
    let res = match registrar_o_epec(ctx, &assinada).await {
        Ok(res) => res,
        Err(e) => return Ok(ainda("nada", e.to_string())),
    };
    let (_, situacao, aviso) = guardar(ctx, &r.chave, &res);
    if situacao == Some(Situacao::Epec) || res.registrado() || res.ja_registrado {
        // o 573 prova que o Ambiente Nacional tem o EPEC desta nota, ainda que a UF nao saiba: ela nunca mais se descarta
        let resultado = json_do_evento(&res);
        // CALADO-OK: o 573 nao traz o protocolo, e o aviso sai sem ele
        let protocolo = resultado["protocolo"].as_str().unwrap_or("");
        // a pasta que nao guardou o evento nao tem o protocolo: ele vai no aviso
        let anote = if protocolo.is_empty() {
            String::new()
        } else {
            format!(". Anote o protocolo do EPEC: {protocolo}")
        };
        let e = match notas.marcar_epec(&r.chave) {
            Ok(marcada) => {
                let aviso = aviso.map(|a| format!("{a}{anote}"));
                return Ok(Registrada::NoAmbienteNacional(Box::new(marcada), aviso));
            }
            Err(e) => e,
        };
        if matches!(e, ErroNotas::NaoEncontrada) {
            return Ok(Registrada::Ainda(Box::new(Retomada {
                resultado,
                ..Retomada::epec_sem_nota(r, "registrou")
            })));
        }
        return Ok(Registrada::Ainda(Box::new(Retomada {
            resultado,
            ..Retomada::epec_sem_marca(r, "registrou", e, &anote)
        })));
    }
    let recusado = epec_recusado(&res.desfecho).filter(|(cstat, _)| !recusa_do_momento(cstat));
    if let Some((cstat, motivo)) = recusado {
        let mut feito = Retomada {
            resultado: json_do_evento(&res),
            status: "rejeitada",
            ..Retomada::so_aviso(
                r,
                "registrou",
                format!("Nota {}: EPEC recusado ({cstat}): {motivo}", r.chave),
            )
        };
        if prova_que_nao_ha_epec(cstat) {
            if numero_ja_usado(cstat) {
                gastar_o_numero(notas, r)?;
            }
            notas.descartar_pendente(&r.chave)?;
            feito.situacao = None;
        }
        return Ok(Registrada::Ainda(Box::new(feito)));
    }
    Ok(Registrada::Ainda(Box::new(Retomada {
        resultado: json_do_evento(&res),
        status: "sem_resposta",
        ..Retomada::so_aviso(
            r,
            "registrou",
            aviso.map_or_else(|| res.frase.clone(), |a| a.to_string()),
        )
    })))
}

/// O aviso da nota com EPEC na SEFAZ cuja venda ja saiu em outro EPEC.
fn dois_epec(notas: &NotasNfe, r: &Registro) -> String {
    let outra = notas
        .registro(&r.substituida_por)
        .map_or_else(|_| r.substituida_por.clone(), |e| e.numero);
    format!(
        "a SEFAZ tem um EPEC desta nota, e a venda tambem saiu na NF-e {outra}: so' uma das duas pode ser transmitida. Fale \
         com o contador"
    )
}

/// O aviso da nota autorizada cujo EPEC substituto, de numero `epec`, foi cancelado ou denegado.
fn a_unica_da_venda(epec: &str) -> String {
    format!(
        "a SEFAZ autorizou esta nota, e a NF-e {epec}, que estava no lugar dela, nao vale mais: se a venda foi desfeita, \
         cancele esta tambem"
    )
}

/// Os dois avisos num so': nenhum toma o lugar do outro.
fn juntos(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{}. {b}", a.trim_end_matches('.'))),
        (a, b) => a.or(b),
    }
}

/// O certificado e' do emitente da nota (o documento esta na chave de acesso)? Vale a raiz do CNPJ.
pub(super) fn e_do_certificado(c: &rustnf::assinatura::cert_a1::Certificado, chave: &str) -> bool {
    // CALADO-OK: a chave que nao se le segue o caminho de sempre, e a SEFAZ responde
    let Some(emitente) = chave.get(6..20) else {
        return true;
    };
    // o CPF do produtor rural vem na chave com 3 zeros a' frente
    c.assina_por(emitente)
        || emitente
            .strip_prefix("000")
            .is_some_and(|d| c.assina_por(d))
}

/// A pendente, ou em EPEC, de outra empresa: a consulta diz se a SEFAZ a autorizou, e ela nao e' enviada.
async fn so_consultar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &Registro,
) -> Result<Retomada, Erro> {
    let notas = ctx.pasta()?;
    let segue = |acao, mais: &str| {
        Retomada::so_aviso(
            r,
            acao,
            format!(
                "Nota {}: ela e' de outra empresa, e nao da do certificado configurado; {mais}",
                r.chave
            ),
        )
    };
    let assinada = match notas.ler_assinada(&r.chave) {
        Ok(xml) => xml,
        Err(ErroNotas::NaoEncontrada) => return Ok(Retomada::tirada_da_pasta(r)),
        Err(e) => return Ok(segue("nada", &nao_leu(&r.chave, &e))),
    };
    let res = match ctx.cliente.consultar(&r.chave, assinada.as_deref()).await {
        Ok(res) => res,
        Err(e) => return Ok(segue("nada", &e.to_string())),
    };
    if !matches!(
        res.desfecho,
        Desfecho::Autorizada { .. } | Desfecho::Denegada { .. } | Desfecho::Cancelada { .. }
    ) {
        return Ok(segue(
            "consultou",
            "volte o certificado dela e retome de novo para reenvia-la",
        ));
    }
    let outro = res.outro_conteudo.then(|| de_outro_conteudo(&r.chave));
    let (situacao, aviso) = match aplicar_resultado(notas, r, &res, false) {
        Ok(s) => (s, outro),
        Err(e) => (
            Some(r.situacao),
            juntos(outro, Some(nao_gravou(&r.chave, &e))),
        ),
    };
    Ok(Retomada {
        situacao,
        aviso,
        status: nome_do_desfecho(&res.desfecho),
        resultado: json_do_resultado(&res),
        ..Retomada::so_aviso(r, "consultou", String::new())
    })
}

fn de_outro_conteudo(chave: &str) -> String {
    format!("Nota {chave}: {}", ErroNotas::OutroConteudo).replace(": notas: ", ": ")
}

fn nao_leu(chave: &str, e: &ErroNotas) -> String {
    format!("Nota {chave}: a pasta de notas nao leu a NF-e assinada ({e}); nada foi enviado, retome de novo")
}

/// O aviso da nota cujo resultado a pasta nao gravou.
fn nao_gravou(chave: &str, e: &dyn std::fmt::Display) -> String {
    format!(
        "Nota {chave}: a pasta de notas nao gravou o resultado ({e}); a nota segue como estava, retome de novo"
    )
}

/// Consulta a pendente substituida pela chave, SEM reenvia-la, e diz o que a norma manda fazer com ela. A NF-e assinada so'
/// vai para a consulta montar o `nfeProc` se a SEFAZ a autorizou. `None` = ainda nao e' a hora da proxima consulta.
async fn consultar_substituida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &Registro,
    agora: i64,
    politica: &Politica,
) -> Result<Option<Retomada>, Erro> {
    let notas = ctx.pasta()?;
    if limbo::devidas(&[local(r, String::new(), agora)], agora, politica).is_empty() {
        return Ok(None);
    }
    let base = Retomada {
        chave: r.chave.clone(),
        serie: r.serie.clone(),
        numero: r.numero.clone(),
        acao: "consultou",
        resultado: Value::Null,
        situacao: Some(r.situacao),
        aviso: None,
        duas_notas: None,
        status: "",
    };
    let assinada = match notas.ler_assinada(&r.chave) {
        Ok(xml) => xml,
        Err(ErroNotas::NaoEncontrada) => return Ok(Some(Retomada::tirada_da_pasta(r))),
        Err(e) => {
            let aviso = nao_leu(&r.chave, &e);
            return Ok(Some(Retomada::so_aviso(r, "nada", aviso)));
        }
    };
    let res = match ctx.cliente.consultar(&r.chave, assinada.as_deref()).await {
        Ok(res) => res,
        Err(e) => {
            notas.marcar_tentativa(&r.chave, agora)?;
            return Ok(Some(Retomada {
                acao: "nada",
                aviso: Some(format!("Nota {}: {e}", r.chave)),
                ..base
            }));
        }
    };
    let epec = notas
        .registro(&r.substituida_por)
        .map_or_else(|_| r.substituida_por.clone(), |e| e.numero);
    let nao_consta = res.desfecho == Desfecho::NaoRecebida;
    let inutiliza = a_uf_inutiliza(ctx);
    let ficou = if nao_consta {
        Some(r.clone())
    } else {
        match aplicar_e_ler(notas, r, &res, false) {
            Ok(ficou) => ficou,
            Err(e) => {
                let mut feito = sem_gravar(base, &res, &e);
                feito.resultado["substituida_por"] = json!(r.substituida_por);
                return Ok(Some(feito));
            }
        }
    };
    let situacao = ficou.as_ref().map(|n| n.situacao);
    // o EPEC cancelado ou denegado soltou a nota que a SEFAZ autorizou
    let solta = ficou.as_ref().is_some_and(|n| n.substituida_por.is_empty());
    let epec_sem_resposta = ficou.is_some_and(|n| n.epec_sem_resposta);
    if matches!(situacao, Some(Situacao::Pendente | Situacao::Epec)) {
        // o 217 anotado e' o que libera a inutilizacao, onde ela existe; qualquer outra resposta o desfaz
        let cstat = if nao_consta && inutiliza {
            Registro::CSTAT_NAO_CONSTA
        } else {
            ""
        };
        notas.anotar_consulta(&r.chave, cstat)?;
        notas.marcar_tentativa(&r.chave, agora)?;
    }
    if nao_consta && !inutiliza && situacao == Some(Situacao::Pendente) {
        let (espera, aviso) = encerrar_a_substituida(ctx, notas, r, &epec, agora)?;
        let saiu = espera.is_none();
        let mut resultado = json_do_resultado(&res);
        resultado["substituida_por"] = json!(r.substituida_por);
        if let Some(espera) = espera {
            resultado["a_fazer"] = json!("consultar");
            resultado[ESPERA] = json!(espera);
        }
        return Ok(Some(Retomada {
            resultado,
            situacao: situacao.filter(|_| !saiu),
            aviso: Some(aviso),
            status: if saiu {
                "numero_pulado"
            } else {
                nome_do_desfecho(&res.desfecho)
            },
            ..base
        }));
    }
    let (a_fazer, aviso) = match (&res.desfecho, situacao) {
        (_, Some(Situacao::Autorizada)) if solta => (
            "",
            Some(a_unica_da_venda(&epec)),
        ),
        (_, Some(Situacao::Autorizada)) if epec_sem_resposta => {
            // CALADO-OK: a linha que nao se le agora fica com o aviso do EPEC sem resposta, que tambem nao manda cancelar
            let do_epec = notas.registro(&r.substituida_por).ok();
            let recusada = do_epec.as_ref().is_some_and(|e| e.ja_recusada);
            let falta = if do_epec.is_some_and(|e| e.recusa_de_inutilizado()) {
                format!(
                    "a NF-e {epec}, do EPEC no lugar dela, nao sera autorizada, com o numero inutilizado: nao cancele esta, e fale \
                     com o contador"
                )
            } else if recusada {
                format!(
                    "a NF-e {epec}, do EPEC no lugar dela, a SEFAZ ja recusou uma vez: retome de novo ou corrija a {epec}, e so' \
                     cancele esta depois que ela for autorizada"
                )
            } else {
                format!(
                    "o EPEC da NF-e {epec}, no lugar dela, ainda esta sem resposta: retome de novo, e so' cancele esta depois \
                     que ele estiver registrado"
                )
            };
            (
                "consultar",
                Some(format!("a SEFAZ autorizou esta nota, e {falta}")),
            )
        }
        (_, Some(Situacao::Autorizada)) => (
            "cancelar",
            Some(format!(
                "a venda ja esta na NF-e {epec}: cancele esta nota (MOC 7.00, Anexo III, item 2.3.3)"
            )),
        ),
        (_, Some(Situacao::Denegada)) => (
            "",
            Some(format!(
                "a SEFAZ denegou esta nota: o numero {} fica consumido e a venda esta na NF-e {epec}",
                r.numero
            )),
        ),
        // o EPEC desta nota existe: o numero nao se inutiliza, e transmiti-la seria a segunda nota da venda
        (Desfecho::SoEpec { .. }, _) | (Desfecho::NaoRecebida, Some(Situacao::Epec)) => {
            (Registro::COM_O_CONTADOR, Some(dois_epec(notas, r)))
        }
        (Desfecho::NaoRecebida, _) => (
            "inutilizar",
            Some(format!(
                "a SEFAZ nao tem esta nota: inutilize o numero {} (MOC 7.00, Anexo III, item 2.3.3)",
                r.numero
            )),
        ),
        // a recusa e' do pedido de consulta: ainda nao se sabe se a SEFAZ tem a nota, entao nem cancelar nem inutilizar
        (Desfecho::ConsultaRecusada { cstat, motivo }, _) => (
            "",
            Some(limbo::aviso_da_consulta_recusada(&r.chave, cstat, motivo)),
        ),
        _ => ("", None),
    };
    let aviso = juntos(
        aviso,
        res.outro_conteudo.then(|| de_outro_conteudo(&r.chave)),
    );
    let mut resultado = json_do_resultado(&res);
    resultado["substituida_por"] = json!(r.substituida_por);
    if !a_fazer.is_empty() {
        resultado["a_fazer"] = json!(a_fazer);
    }
    Ok(Some(Retomada {
        resultado,
        situacao,
        aviso,
        status: nome_do_desfecho(&res.desfecho),
        ..base
    }))
}

/// A linha da nota cuja resposta a pasta nao gravou: o que a SEFAZ disse, com a situacao de antes.
fn sem_gravar(base: Retomada, res: &Resultado, e: &ErroNotas) -> Retomada {
    let status = nome_do_desfecho(&res.desfecho);
    let mut resultado = json_do_resultado(res);
    marcar_a_recusa(&mut resultado, status);
    Retomada {
        aviso: juntos(
            Some(nao_gravou(&base.chave, e)),
            res.outro_conteudo.then(|| de_outro_conteudo(&base.chave)),
        ),
        resultado,
        status,
        ..base
    }
}

/// O campo do `resultado` da recusa que a pasta nao gravou ([`Retomada::recusa_sem_gravar`]).
const NAO_GRAVADA: &str = "recusa_nao_gravada";

fn marcar_a_recusa(resultado: &mut Value, status: &str) {
    if matches!(status, "rejeitada" | "numero_ja_usado") {
        resultado[NAO_GRAVADA] = json!(true);
    }
}

/// Transmite a NF-e em EPEC a SEFAZ da UF, a MESMA que o EPEC registrou. `false` = a pasta nao gravou a resposta.
async fn transmitir<T: Transporte>(
    ctx: &Contexto<'_, T>,
    r: &Registro,
) -> Result<(Retomada, bool), Erro> {
    let notas = ctx.pasta()?;
    let base = Retomada {
        chave: r.chave.clone(),
        serie: r.serie.clone(),
        numero: r.numero.clone(),
        acao: "transmitiu",
        resultado: Value::Null,
        situacao: Some(r.situacao),
        aviso: None,
        duas_notas: None,
        status: "",
    };
    let Some(assinada) = notas.ler_assinada(&r.chave)? else {
        let aviso = "a NF-e assinada do EPEC nao esta na pasta: nao ha o que transmitir";
        return Ok((
            Retomada {
                aviso: Some(aviso.into()),
                ..base
            },
            true,
        ));
    };
    match ctx.cliente.autorizar(&assinada).await {
        Ok(res) => {
            // 468: a SEFAZ da UF ainda nao recebeu do Ambiente Nacional o EPEC, que existe
            let recusada = matches!(res.desfecho, Desfecho::Rejeitada { .. });
            let res = sem_a_recusa_do_momento(res, EPEC_A_CAMINHO);
            let do_momento = (recusada && matches!(res.desfecho, Desfecho::Indisponivel { .. }))
                .then(|| format!("Nota {}: {}", r.chave, res.frase));
            let situacao = match aplicar_resultado(notas, r, &res, false) {
                Ok(situacao) => situacao,
                // a SEFAZ respondeu: o que ela disse vai na linha, com o protocolo
                Err(e) => return Ok((sem_gravar(base, &res, &e), false)),
            };
            let protocolo_perdido = (situacao == Some(Situacao::Epec)
                    && r.protocolo_epec.is_empty()
                    && !matches!(
                        res.desfecho,
                        Desfecho::Rejeitada { .. } | Desfecho::NumeroJaUsado { .. }
                    ))
                .then(
                    || {
                        format!(
                            "Nota {}: a SEFAZ tem o EPEC dela, mas o protocolo do EPEC se perdeu com a resposta, e o \
                             DANFE desta nota nao sai sem ele. Retome de novo ate' ela ser autorizada",
                            r.chave
                        )
                    },
                );
            let feito = Retomada {
                aviso: juntos(
                    juntos(do_momento, protocolo_perdido),
                    res.outro_conteudo.then(|| de_outro_conteudo(&r.chave)),
                ),
                situacao,
                resultado: json_do_resultado(&res),
                status: nome_do_desfecho(&res.desfecho),
                ..base
            };
            Ok((feito, true))
        }
        Err(e) => {
            let feito = Retomada {
                aviso: Some(e.to_string()),
                acao: "nada",
                ..base
            };
            Ok((feito, true))
        }
    }
}

/// Uma lista de notas em JSON: a linha do indice de cada nota e, na pendente substituida, o que falta fazer (`a_fazer`).
///
/// # Errors
///
/// Erro de serializacao da linha do indice.
pub fn pendentes_json(lista: &[Registro]) -> Result<Value, Erro> {
    let mut saida = Vec::with_capacity(lista.len());
    for r in lista {
        let mut v = serde_json::to_value(r)?;
        if !r.a_fazer().is_empty() {
            v["a_fazer"] = json!(r.a_fazer());
        }
        saida.push(v);
    }
    Ok(Value::Array(saida))
}

/// O erro do lote retomado, ou `None` se tudo se resolveu: notas que seguem sem resultado sao falha de rede (nao emita outra
/// no lugar); notas que a SEFAZ recusou ou denegou sao recusa de regra.
#[must_use]
pub fn erro_da_retomada(feitos: &[Retomada]) -> Option<Erro> {
    // a substituida que a SEFAZ nao tem espera a inutilizacao (ou a segunda consulta, dali a 1 hora), a que tem dois EPEC, o
    // contador, e a do outro ambiente, a volta a ele: nao outra tentativa agora
    let sem = feitos
        .iter()
        .filter(|f| matches!(f.situacao, Some(Situacao::Pendente | Situacao::Epec)))
        .filter(|f| !matches!(f.a_fazer(), "inutilizar" | Registro::COM_O_CONTADOR))
        .filter(|f| !f.espera_a_confirmacao())
        .filter(|f| !matches!(f.status, "outro_ambiente" | "rejeitada" | "epec_sem_marca"))
        .filter(|f| !f.recusa_sem_gravar())
        .count();
    let recusadas = feitos
        .iter()
        .filter(|f| matches!(f.status, "rejeitada" | "denegada" | "numero_ja_usado"))
        .count();
    let vencidas = feitos.iter().filter(|f| f.status == "epec_vencido").count();
    // a UF e' a mesma no lote todo
    let inutiliza = feitos
        .iter()
        .any(|f| f.status == "epec_vencido" && f.a_fazer() == "inutilizar");
    let venceu = (vencidas > 0).then(|| {
        format!(
            "{} da pasta: o prazo de registro do EPEC passou sem ele chegar a SEFAZ{}",
            rustnf::texto::quantas(vencidas, "nota saiu", "notas sairam"),
            if inutiliza {
                "; inutilize o numero"
            } else {
                ""
            }
        )
    });
    let quantas = |status: &str| feitos.iter().filter(|f| f.status == status).count();
    let (sem_nota, sem_marca) = (quantas("epec_sem_nota"), quantas("epec_sem_marca"));
    let sem_nota = (sem_nota > 0).then(|| {
        format!(
            "{} da pasta com o EPEC registrado e sem ser transmitida: fale com o contador antes de emitir outra",
            rustnf::texto::quantas(sem_nota, "nota saiu", "notas sairam")
        )
    });
    let sem_marca = (sem_marca > 0).then(|| {
        format!(
            "{} o EPEC registrado, e a pasta de notas nao gravou isso: acerte a pasta e retome de novo",
            rustnf::texto::quantas(sem_marca, "nota tem", "notas tem")
        )
    });
    // o que se perdeu e o que falta aparecem juntos, nenhum no lugar do outro
    let mais: Vec<String> = [venceu, sem_nota, sem_marca]
        .into_iter()
        .flatten()
        .collect();
    let venceu = (!mais.is_empty()).then(|| mais.join("; "));
    let as_recusadas = rustnf::texto::quantas(
        recusadas,
        "nota foi recusada ou denegada",
        "notas foram recusadas ou denegadas",
    );
    let sem_anotar = feitos.iter().any(Retomada::recusa_sem_gravar).then_some(
        "a pasta nao gravou a recusa, e a que segue nela ainda pode valer: acerte a pasta, retome de novo e so' entao corrija o \
         que a SEFAZ apontou, sem emitir outra no lugar",
    );
    let inutilizada = feitos.iter().any(Retomada::segue_inutilizada).then_some(
        "a que tem o numero inutilizado nao sera autorizada com ele: fale com o contador antes de emitir outra",
    );
    if sem > 0 {
        let recusas = (recusadas > 0).then(|| format!("{as_recusadas} pela SEFAZ"));
        let resto: String = [
            recusas,
            sem_anotar.map(Into::into),
            inutilizada.map(Into::into),
            venceu,
        ]
        .into_iter()
        .flatten()
        .map(|v| format!("; {v}"))
        .collect();
        return Some(Erro::Rede(format!(
            "{} sem resultado: tente de novo mais tarde e nao emita outra no lugar{resto}",
            rustnf::texto::quantas(sem, "nota segue", "notas seguem")
        )));
    }
    if recusadas == 0 {
        return venceu.map(|v| Erro::recusa("", v));
    }
    // a que segue na pasta (em EPEC, off-line, ou recusada sem prova de que nao saiu) ainda pode valer
    let ficou = feitos.iter().any(|f| {
        f.status == "rejeitada"
            && matches!(f.situacao, Some(Situacao::Pendente | Situacao::Epec))
            && !f.segue_inutilizada()
    });
    Some(Erro::recusa(
        "",
        format!(
            "{as_recusadas} pela SEFAZ{}{}",
            if sem_anotar.is_some() {
                ""
            } else if ficou {
                "; a que segue na pasta ainda pode valer: corrija o que a SEFAZ apontou, retome, e nao emita outra no lugar"
            } else {
                ""
            },
            [
                sem_anotar.map(String::from),
                inutilizada.map(String::from),
                venceu
            ]
            .into_iter()
            .flatten()
            .map(|v| format!("; {v}"))
            .collect::<String>()
        ),
    ))
}
