// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cancelamento, carta de correcao, EPEC e inutilizacao: o evento sai pelo cliente da biblioteca e, registrado, e'
//! guardado na pasta ao lado da nota.

use chrono::Datelike;
use rustnf::chave_dfe;
use rustnf::nfe::montagem::{self, Aviso};
use rustnf::nfe::sefaz::evento::{CARTA_CORRECAO, EPEC, MAX_SEQ_CARTA};
use rustnf::nfe::sefaz::{
    DesfechoEvento, DesfechoInutilizacao, PedidoInutilizar, ResultadoEvento, ResultadoInutilizacao,
    Transporte,
};
use rustnf::nfe::vigencias::Ambiente;
use serde_json::{json, Value};

use super::duas_notas::DuasNotas;
use super::emissao::{em_outra_janela, preparar_e_gravar};
use super::pedido::avisos_json;
use super::perdidos::{escondido, no_limite, resolver, Anterior, SEQUENCIAS_TENTADAS};
use super::resposta::{erro_da_inutilizacao, erro_do_evento, json_da_inutilizacao, json_do_evento};
use super::{chave_limpa, Contexto};
use crate::erro::Erro;
use crate::notas::nfe::{
    ambiente_de, EventoGuardado, Inutilizacao, NotasNfe, Ocupante, Registro, Situacao,
};
use crate::notas::ErroNotas;

/// O `verAplic` do evento do EPEC.
const VER_APLIC: &str = concat!("rustnf ", env!("CARGO_PKG_VERSION"));

/// O resultado de um evento e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Registrado {
    /// A chave da nota.
    pub chave: String,
    /// O resultado da biblioteca (com o `procEventoNFe`, se registrado).
    pub resultado: ResultadoEvento,
    /// O `procEventoNFe` foi guardado na pasta de notas.
    pub guardado: bool,
    /// A situacao da nota na pasta depois do evento; `None` se a nota nao esta na pasta.
    pub situacao: Option<Situacao>,
    /// Os avisos da montagem (so' no EPEC).
    pub avisos: Vec<Aviso>,
    /// Com `guardado` falso, a SEFAZ registrou o evento mas a pasta de notas nao gravou: a nota na pasta ainda mostra a
    /// situacao de antes.
    pub aviso: Option<AvisoDaPasta>,
    /// Com `guardado`, no cancelamento e no EPEC: a venda desta nota tem outra, e o que fazer com as duas.
    pub duas_notas: Option<DuasNotas>,
    /// Na carta de correcao e na entrega: a SEFAZ ja tinha um evento na sequencia deste pedido, que a pasta nao conhecia.
    pub anterior: Option<Anterior>,
}

/// O evento registrado que a pasta nao gravou. Nao vira erro: o evento EXISTE na SEFAZ, e quem recebe erro repete o pedido
/// (o cancelamento repetido e' recusado; a carta repetida gasta outra sequencia) ou acha que nada aconteceu.
pub(crate) const AVISO_EVENTO_SEM_PASTA: &str = "a SEFAZ registrou o evento, mas a pasta de notas nao pode ser atualizada: \
     NAO repita o pedido; a nota na pasta ainda mostra a situacao de antes, consulte-a na SEFAZ para a pasta acertar";

/// O EPEC existe e a nota dele nao esta mais na pasta: nao ha' o que retomar, e o numero nao esta livre.
pub(super) const AVISO_EPEC_SEM_NOTA: &str = "o EPEC esta registrado no Ambiente Nacional, mas a nota saiu da pasta de notas \
     durante o envio, e a NF-e NAO foi transmitida: anote a chave e o protocolo do EPEC, e fale com o contador antes de emitir outra";

/// A SEFAZ registrou o evento e a pasta de notas nao o gravou: o que dizer, e por que ela nao gravou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoDaPasta {
    texto: &'static str,
    /// O que impediu a gravacao (a pasta em uso, o indice ilegivel, o disco).
    pub motivo: String,
}

impl AvisoDaPasta {
    pub(super) fn novo(texto: &'static str, e: &ErroNotas) -> Self {
        // so' a causa: o que o erro manda fazer ("; tente de novo") contradiz o "NAO repita o pedido"
        let erro = e.to_string();
        let causa = erro.split(';').next().map_or("", str::trim);
        Self {
            texto,
            motivo: causa.trim_start_matches("notas: ").to_string(),
        }
    }
}

impl From<ErroNotas> for AvisoDaPasta {
    fn from(e: ErroNotas) -> Self {
        Self::novo(AVISO_EVENTO_SEM_PASTA, &e)
    }
}

impl AvisoDaPasta {
    /// O EPEC registrado cuja nota saiu da pasta durante o envio.
    #[must_use]
    pub fn epec_sem_nota() -> Self {
        Self::novo(AVISO_EPEC_SEM_NOTA, &ErroNotas::NaoEncontrada)
    }

    /// A nota nem esta na pasta: nao se manda retomar.
    #[must_use]
    pub fn sem_a_nota(&self) -> bool {
        self.texto == AVISO_EPEC_SEM_NOTA
    }
}

impl std::fmt::Display for AvisoDaPasta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}. Motivo: {}", self.texto, self.motivo)
    }
}

impl Registrado {
    /// O JSON do evento: o do resultado mais `guardado`, `situacao`, `aviso` e `avisos`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json_do_evento(&self.resultado);
        v["guardado"] = json!(self.guardado);
        v["situacao"] = json!(self.situacao.map(Situacao::texto));
        let avisos: Vec<String> = (self.aviso.as_ref().map(ToString::to_string))
            .or_else(|| self.duas_notas.map(|d| d.texto().to_string()))
            .into_iter()
            .chain(self.anterior.as_ref().and_then(Anterior::aviso))
            .collect();
        if !avisos.is_empty() {
            v["aviso"] = json!(avisos.join(". "));
        }
        if !self.avisos.is_empty() {
            v["avisos"] = avisos_json(&self.avisos);
        }
        v
    }

    /// O erro do resultado (`None` = registrado).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        erro_do_evento(&self.resultado)
    }
}

/// O EPEC de [`epec_substituindo`]: o que o evento registrou e a NF-e pendente que ele substituiu.
#[derive(Debug, Clone)]
pub struct EpecRegistrado {
    /// O resultado do EPEC e o que ficou na pasta.
    pub registrado: Registrado,
    /// A chave da NF-e pendente que o EPEC substituiu e ficou ligada a ele; vazio se o pedido nao substituia nenhuma ou se o
    /// EPEC foi recusado (nesse caso nao ha vinculo).
    pub substitui: String,
}

impl EpecRegistrado {
    /// O JSON do EPEC ([`Registrado::para_json`]) mais `substitui`, se houve vinculo.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = self.registrado.para_json();
        if !self.substitui.is_empty() {
            v["substitui"] = json!(self.substitui);
        }
        v
    }

    /// O erro do resultado (`None` = registrado).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        self.registrado.erro()
    }
}

/// O resultado da inutilizacao e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Inutilizada {
    /// O resultado da biblioteca (com o `ProcInutNFe`, se inutilizada).
    pub resultado: ResultadoInutilizacao,
    /// A faixa foi guardada na pasta de notas.
    pub guardada: bool,
    /// As chaves das NF-e substituidas que sairam da pasta com a faixa (a NF-e assinada de cada uma fica guardada ao lado
    /// da faixa, em `inutilizacao/<ano>/`).
    pub substituidas: Vec<String>,
}

impl Inutilizada {
    /// O JSON da inutilizacao: o do resultado mais `guardada`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json_da_inutilizacao(&self.resultado);
        v["guardada"] = json!(self.guardada);
        if !self.guardada && self.erro().is_none() {
            v["aviso"] = json!("a SEFAZ inutilizou a faixa, mas ela nao ficou na pasta de notas: guarde o protocolo, e nao use estes numeros");
        }
        if !self.substituidas.is_empty() {
            v["substituidas"] = json!(self.substituidas);
        }
        v
    }

    /// O erro do resultado (`None` = faixa inutilizada).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        erro_da_inutilizacao(&self.resultado)
    }
}

/// A nota da pasta, se a pasta existe e a nota consta dela. O indice que nao se le e' erro: a nota pode estar nele.
pub(super) fn local<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
) -> Result<Option<Registro>, ErroNotas> {
    match ctx.notas.map(|n| n.registro(chave)) {
        None | Some(Err(ErroNotas::NaoEncontrada | ErroNotas::ChaveInvalida)) => Ok(None),
        Some(r) => r.map(Some),
    }
}

/// [`local`] para o evento cujo dado (`informado`) veio no pedido: com ele, o indice que nao se le nao prende o evento, que tem
/// prazo na SEFAZ. Quem avisa que a pasta nao guardou e' o [`guardar`].
pub(super) fn local_sem_prender<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    informado: bool,
) -> Result<Option<Registro>, ErroNotas> {
    match local(ctx, chave) {
        Err(_) if informado => Ok(None),
        r => r,
    }
}

/// Guarda o evento registrado ao lado da nota (se ela esta na pasta) e devolve a situacao dela.
pub(super) fn guardar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    r: &ResultadoEvento,
) -> (bool, Option<Situacao>, Option<AvisoDaPasta>) {
    let (Some(notas), Some(proc), DesfechoEvento::Registrado { protocolo, .. }) =
        (ctx.notas, r.proc_evento.as_deref(), &r.desfecho)
    else {
        // CALADO-OK: o evento nao foi registrado, nada havia a guardar, e a situacao que nao se le sai sem ser dita
        let situacao = local(ctx, chave).ok().flatten().map(|x| x.situacao);
        return (false, situacao, None);
    };
    match notas.registro(chave) {
        Ok(_) => {}
        Err(ErroNotas::NaoEncontrada | ErroNotas::ChaveInvalida) => return (false, None, None),
        // o indice que nao le: a nota pode estar la; o evento existe na SEFAZ e a pasta nao sabe
        Err(e) => return (false, None, Some(e.into())),
    }
    let epec = if r.tp_evento == EPEC {
        crate::notas::nfe::protocolo_epec(proc).unwrap_or_default()
    } else {
        String::new()
    };
    let evento = EventoGuardado {
        tipo: r.tp_evento.clone(),
        sequencia: r.seq,
        protocolo: protocolo.clone(),
    };
    let situacao = |n: &crate::notas::nfe::NotasNfe| n.registro(chave).ok().map(|x| x.situacao);
    match notas.guardar_evento(chave, &evento, proc, &epec) {
        Ok(()) => (true, situacao(notas), None),
        // outra janela tirou a nota depois da leitura acima
        Err(ErroNotas::NaoEncontrada) => (false, None, None),
        Err(e) => (false, situacao(notas), Some(e.into())),
    }
}

/// Cancela a NF-e (evento 110111). O protocolo da AUTORIZACAO vem da pasta; para a nota que nao esta nela,
/// `protocolo` e' obrigatorio.
///
/// # Errors
///
/// [`Erro::Uso`] sem o protocolo; [`Erro::Recusa`] se a nota da pasta e' do outro ambiente, nao esta autorizada ou o pedido nao monta
/// (justificativa de 15 a 255 caracteres). O que a SEFAZ responde, inclusive o prazo vencido (501), volta em
/// [`Registrado`].
pub async fn cancelar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    justificativa: &str,
    protocolo: Option<&str>,
) -> Result<Registrado, Erro> {
    let chave = chave_limpa(chave);
    // a vez dos eventos de entrega: um comprovante em envio ainda nao esta na pasta que se confere abaixo (826)
    let _vez = super::entrega::vez(ctx)?;
    let na_pasta = local_sem_prender(ctx, &chave, protocolo.is_some())?;
    if let Some(r) = &na_pasta {
        ctx.no_ambiente_da_nota(r, "cancela-la")?;
    }
    let nprot = match &na_pasta {
        Some(r) if r.situacao == Situacao::Autorizada => {
            let ativas = super::entrega::entregas_ativas(r);
            if !ativas.is_empty() {
                return Err(Erro::recusa(
                    "tpEvento",
                    format!(
                        "a nota tem {} registrado: cancele esse evento antes de cancelar a nota (rejeicao 826)",
                        ativas.join(" e ")
                    ),
                ));
            }
            r.protocolo.clone()
        }
        Some(r) => {
            return Err(Erro::recusa(
                "chNFe",
                format!(
                    "so' se cancela nota autorizada, e esta esta {}",
                    r.situacao.texto()
                ),
            ))
        }
        None => protocolo.map(str::to_string).ok_or_else(|| {
            Erro::Uso(
                "a nota nao esta na pasta de notas: informe o protocolo da autorizacao (nProt)"
                    .into(),
            )
        })?,
    };
    let r = ctx
        .cliente
        .cancelar(ctx.certificado, &chave, &nprot, justificativa)
        .await?;
    let (guardado, situacao, aviso) = guardar(ctx, &chave, &r);
    // o indice que nao se lia antes do envio e se le agora: a guarda acabou de achar a nota nele
    // CALADO-OK: o que segue nao se lendo ja' saiu no aviso da guarda
    let na_pasta = na_pasta.or_else(|| local(ctx, &chave).ok().flatten());
    let duas_notas = (ctx.notas.zip(na_pasta.as_ref()))
        .filter(|_| guardado)
        .and_then(|(n, r)| DuasNotas::depois_do_evento(n, r, Situacao::Cancelada));
    Ok(Registrado {
        chave,
        resultado: r,
        guardado,
        situacao,
        avisos: Vec::new(),
        aviso,
        duas_notas,
        anterior: None,
    })
}

/// Registra uma carta de correcao (evento 110110). A sequencia (1, 2, 3...) sai da pasta; `sequencia` so' e' preciso
/// para a nota que nao esta nela. **A carta nova substitui as anteriores**: o texto leva TODAS as correcoes que ainda
/// valem.
///
/// A carta que a SEFAZ registrou e a pasta nao conhece (a resposta do envio se perdeu) nao prende a nova: se a consulta a
/// mostra, ela vai para a pasta e o pedido volta recusado, com o texto dela, para a pessoa juntar as correcoes; se a consulta
/// nao a mostra, a nova sai com a sequencia seguinte (so' quando `sequencia` nao veio) e [`Registrado::anterior`] diz isso.
///
/// # Errors
///
/// [`Erro::Uso`] se a nota nao esta na pasta e nao veio a sequencia; [`Erro::Recusa`] se a nota nao esta autorizada, ja
/// tem as 20 cartas ou o texto nao serve (15 a 1000 caracteres).
pub async fn corrigir<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
    correcao: &str,
    sequencia: Option<u32>,
) -> Result<Registrado, Erro> {
    let chave = chave_limpa(chave);
    // a vez das cartas da pasta, ate o evento ficar guardado (a sequencia sai da pasta)
    let _vez = ctx
        .notas
        .map(crate::notas::nfe::NotasNfe::vez_da_carta)
        .transpose()?;
    let na_pasta = local_sem_prender(ctx, &chave, sequencia.is_some())?;
    if let Some(r) = &na_pasta {
        ctx.no_ambiente_da_nota(r, "corrigi-la")?;
    }
    let mut seq = match (na_pasta, ctx.notas, sequencia) {
        (Some(r), Some(notas), dada) if r.situacao == Situacao::Autorizada => {
            dada.map_or_else(|| notas.proxima_sequencia(&chave, CARTA_CORRECAO), Ok)?
        }
        (Some(r), _, _) => {
            return Err(Erro::recusa(
                "chNFe",
                format!(
                    "so' se corrige nota autorizada, e esta esta {}",
                    r.situacao.texto()
                ),
            ))
        }
        (None, _, Some(s)) => s,
        (None, _, None) => return Err(Erro::Uso(
            "a nota nao esta na pasta de notas: informe a sequencia da carta (1 para a primeira)"
                .into(),
        )),
    };
    if seq > MAX_SEQ_CARTA {
        return Err(Erro::recusa(
            "nSeqEvento",
            format!("a nota ja tem as {MAX_SEQ_CARTA} cartas de correcao que o MOC admite"),
        ));
    }
    let ultima = if sequencia.is_none() {
        MAX_SEQ_CARTA.min(seq.saturating_add(SEQUENCIAS_TENTADAS - 1))
    } else {
        seq
    };
    let mut anterior = None;
    let mut r = loop {
        let r = ctx
            .cliente
            .corrigir(ctx.certificado, &chave, correcao, seq)
            .await?;
        if seq >= ultima || !escondido(&r) {
            break r;
        }
        anterior = Some(Anterior::Escondido { sequencia: seq });
        seq += 1;
    };
    let anterior = if sequencia.is_none() && escondido(&r) {
        Some(no_limite(&mut r))
    } else {
        // o aviso da escondida so' vale para a carta que saiu; a que a consulta mostra tem a frase propria
        resolver(ctx, &mut r, seq).or(anterior.filter(|_| r.registrado()))
    };
    let (guardado, situacao, aviso) = guardar(ctx, &chave, &r);
    Ok(Registrado {
        chave,
        resultado: r,
        guardado,
        situacao,
        avisos: Vec::new(),
        aviso,
        duas_notas: None,
        anterior,
    })
}

/// Emite em contingencia EPEC: monta e assina a NF-e com `tpEmis` 4 (o motivo vem de `x_just` do pedido ou de
/// `[nfe].motivo_contingencia`), grava como pendente e registra o EPEC no Ambiente Nacional. Registrado, a nota fica
/// em EPEC na pasta; a MESMA NF-e tem de ser transmitida a SEFAZ da UF quando ela voltar (a retomada faz isso).
///
/// # Errors
///
/// Os de [`super::emitir`] antes da rede.
pub async fn epec<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
) -> Result<Registrado, Erro> {
    Ok(epec_substituindo(ctx, pedido, estrito, None)
        .await?
        .registrado)
}

/// Como [`epec`], para a venda de uma NF-e que ficou SEM RESPOSTA: com `substitui` (a chave dessa NF-e pendente), o EPEC
/// sai com numero NOVO, o proximo livre, como manda o Manual de Contingencia da NF-e (MOC 7.00, Anexo III, item 2.3.3: a
/// pendente de retorno recebe nova numeracao para a contingencia nao ser rejeitada se a original saiu autorizada), e a
/// pendente fica ligada a ele. Dai em diante a retomada so' CONSULTA a pendente, nunca a reenvia, e diz o que a norma manda
/// fazer com ela: cancelar, se saiu autorizada, ou inutilizar o numero, se a SEFAZ nao a tem.
///
/// `substitui` e' conferido antes de qualquer rede: a chave tem de ser de uma NF-e (55) da pasta, ainda pendente e nao
/// substituida, do mesmo emitente e do mesmo ambiente da configuracao. O vinculo e' gravado junto com o EPEC, ANTES da rede
/// ([`NotasNfe::guardar_pendente`]); EPEC recusado sai da pasta e o leva com ele ([`NotasNfe::descartar_pendente`]).
///
/// # Errors
///
/// Os de [`epec`] e [`Erro::Recusa`] para a `substitui` que nao serve.
pub async fn epec_substituindo<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    substitui: Option<&str>,
) -> Result<EpecRegistrado, Erro> {
    let notas = ctx.pasta()?;
    // a retomada que ja leu a lista reenviaria a pendente enquanto o EPEC vai a rede
    let _vez = substitui.map(|_| notas.vez_de_enviar()).transpose()?;
    let substituida = substitui
        .map(|c| conferir_a_substituida(ctx, &chave_limpa(c)))
        .transpose()?
        .map(|r| r.chave)
        // CALADO-OK: sem `substitui`, o EPEC nao toma o lugar de nenhuma nota
        .unwrap_or_default();
    let (p, assinada, registro) =
        preparar_e_gravar(ctx, pedido, estrito, Some(&substituida), None)?;
    if let Err(e) = ctx.cliente.conferir_epec(&assinada, VER_APLIC) {
        // nada foi a rede: o EPEC sai da pasta e solta a que ele substituia
        notas.descartar_pendente(&registro.chave)?;
        return Err(e.into());
    }
    let r = registrar_o_epec(ctx, &assinada).await?;
    // EPEC recusado: nada foi gasto e a NF-e nao saiu; sem resposta, ela pode ter sido registrada e fica pendente
    if let Some((cstat, _)) = epec_recusado(&r.desfecho) {
        // a SEFAZ ja respondeu: a pasta que nao grava a recusa vira frase, e a nota segue nela
        let tirou = if numero_ja_usado(cstat) {
            gastar_o_numero(notas, &registro)
        } else {
            Ok(())
        }
        .and_then(|()| notas.descartar_se_ninguem_retomou(&registro.chave));
        let saiu = matches!(tirou, Ok(true));
        // a que ficou, e a pasta que nao se le: a nota segue como foi gravada
        let atual = if saiu {
            None
        } else {
            match notas.registro(&registro.chave) {
                Ok(n) => Some(n),
                Err(ErroNotas::NaoEncontrada) => None,
                Err(_) => Some(registro.clone()),
            }
        };
        let situacao = atual.as_ref().map(|n| n.situacao);
        let mut r = r;
        if tirou.is_err() {
            r.frase = format!(
                "{} A pasta de notas nao gravou a recusa, e a nota segue nela: retome os pendentes antes de emitir de novo.",
                r.frase
            );
        } else if !saiu {
            // a recusa e' so' deste pedido: o que a outra janela mandou ainda decide, e a nota nao se emite de novo
            r.desfecho = DesfechoEvento::SemResposta;
            r.frase = em_outra_janela(
                &r.frase,
                situacao,
                atual.as_ref().map_or("", |n| n.substituida_por.as_str()),
            );
        }
        return Ok(EpecRegistrado {
            registrado: Registrado {
                situacao,
                chave: registro.chave,
                resultado: r,
                guardado: false,
                avisos: montagem::avisos(&p.nota),
                aviso: None,
                duas_notas: None,
                anterior: None,
            },
            substitui: if saiu { String::new() } else { substituida },
        });
    }
    let (guardado, situacao, aviso) = guardar(ctx, &registro.chave, &r);
    let sumiu = r.registrado() && !guardado && situacao.is_none();
    let aviso = aviso.or_else(|| sumiu.then(AvisoDaPasta::epec_sem_nota));
    Ok(EpecRegistrado {
        registrado: Registrado {
            duas_notas: guardado
                .then(|| DuasNotas::depois_do_evento(notas, &registro, Situacao::Epec))
                .flatten(),
            chave: registro.chave,
            resultado: r,
            guardado,
            situacao,
            avisos: montagem::avisos(&p.nota),
            aviso,
            anterior: None,
        },
        substitui: substituida,
    })
}

/// Registra no Ambiente Nacional o EPEC da NF-e assinada (`tpEmis` 4).
pub(super) async fn registrar_o_epec<T: Transporte>(
    ctx: &Contexto<'_, T>,
    assinada: &str,
) -> Result<ResultadoEvento, Erro> {
    Ok(ctx
        .cliente
        .registrar_epec(ctx.certificado, assinada, VER_APLIC)
        .await?)
}

/// O `cStat` e o motivo de quem recusou o EPEC; `None` = registrado, ou ainda nao se sabe.
pub(super) fn epec_recusado(d: &DesfechoEvento) -> Option<(&str, &str)> {
    match d {
        DesfechoEvento::Rejeitado { cstat, motivo }
        | DesfechoEvento::PrazoVencido { cstat, motivo } => Some((cstat, motivo)),
        DesfechoEvento::EpecBloqueado { motivo, .. } => Some(("142", motivo)),
        DesfechoEvento::Registrado { .. }
        | DesfechoEvento::SemVinculo { .. }
        | DesfechoEvento::Indisponivel { .. }
        | DesfechoEvento::NaoRegistrado
        | DesfechoEvento::SemResposta
        | _ => None,
    }
}

/// A recusa do EPEC diz que o numero ja esta usado (outro EPEC, outra NF-e ou uma inutilizacao)?
#[must_use]
pub fn numero_ja_usado(cstat: &str) -> bool {
    matches!(cstat, "485" | "661" | "662")
}

/// O numero da nota que vai sair da pasta nao volta a ser o proximo livre. Chamado ANTES de ela sair: no meio, outra emissao o
/// acharia livre.
pub(super) fn gastar_o_numero(notas: &NotasNfe, nota: &Registro) -> Result<(), ErroNotas> {
    notas.consumir_numero(
        ambiente_de(&nota.ambiente),
        &nota.serie,
        nota.numero_inteiro(),
    )
}

/// Tira do pedido o campo `substitui` (a chave da NF-e pendente que o EPEC substitui) e o devolve: ele nao e' campo do
/// leiaute, entao o pedido que o leva nao passaria na conferencia estrita. E' o que o HTTP e o MCP usam para receber a
/// substituicao dentro do corpo do pedido do EPEC.
///
/// # Errors
///
/// [`Erro::Entrada`] se `substitui` nao e' um texto com a chave.
pub fn separar_substitui(pedido: &mut Value) -> Result<Option<String>, Erro> {
    let Some(raiz) = pedido.as_object_mut() else {
        return Ok(None);
    };
    match raiz.remove("substitui") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(c)) if !chave_limpa(&c).is_empty() => Ok(Some(c)),
        Some(_) => Err(Erro::Entrada(
            "substitui: informe a chave de acesso (44 digitos) da NF-e pendente que o EPEC substitui".into(),
        )),
    }
}

/// A NF-e que o EPEC substitui, conferida contra a pasta e a configuracao: recusa em palavras, sem rede.
fn conferir_a_substituida<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
) -> Result<Registro, Erro> {
    let recusa = |m: String| Erro::recusa("substitui", m);
    let notas = ctx.pasta()?;
    let nota = match notas.registro(chave) {
        Ok(r) => r,
        // o indice que nao se le nao diz que a nota nao esta nele
        Err(e) if !matches!(e, ErroNotas::NaoEncontrada | ErroNotas::ChaveInvalida) => {
            return Err(e.into())
        }
        Err(_) => {
            return Err(recusa(format!(
                "a chave {chave} nao e' de uma NF-e (55) desta pasta de notas: so' se substitui nota pendente que esta nela"
            )))
        }
    };
    if nota.situacao != Situacao::Pendente {
        return Err(recusa(format!(
            "so' se substitui NF-e pendente (sem resposta da SEFAZ), e esta esta {}",
            nota.situacao.texto()
        )));
    }
    if chave_dfe::decompor(chave, true).is_ok_and(|c| c.tp_emis == 4) {
        return Err(recusa(
            "esta NF-e ja e' de um EPEC sem resposta, que pode ter sido registrado: retome os pendentes para saber antes de \
             registrar outro para a mesma venda"
                .into(),
        ));
    }
    if !nota.substituida_por.is_empty() {
        return Err(recusa(format!(
            "esta NF-e ja foi substituida pelo EPEC {}: retome os pendentes para saber o que fazer com ela",
            nota.substituida_por
        )));
    }
    let e = &ctx.config.emitente;
    let documento = if e.cnpj.is_empty() { &e.cpf } else { &e.cnpj };
    let esperado = format!("{documento:0>14}");
    if !chave_dfe::decompor(chave, true).is_ok_and(|c| c.emitente == esperado) {
        return Err(recusa(
            "esta NF-e e' de outro emitente que o da configuracao".into(),
        ));
    }
    if nota.ambiente != ctx.config.nfe.ambiente {
        return Err(recusa(format!(
            "esta NF-e e' de {} e a configuracao esta em {}",
            nota.ambiente, ctx.config.nfe.ambiente
        )));
    }
    Ok(nota)
}

/// Inutiliza uma faixa de numeracao da serie (`serie` vazia = a de `[nfe].serie`) do emitente da configuracao. A faixa
/// que tem nota da pasta e' recusada antes da rede (a SEFAZ a recusaria com 241). A unica excecao e' a NF-e pendente
/// substituida por um EPEC que a SEFAZ confirmou nao ter (a retomada anotou o `cStat` 217): a norma manda inutilizar o
/// numero dela (MOC 7.00, Anexo III, item 2.3.3), e ela sai da pasta junto com a faixa, com a NF-e assinada guardada.
///
/// # Errors
///
/// [`Erro::Uso`] sem CNPJ (o `inutNFe` nao tem CPF); [`Erro::Recusa`] para faixa com nota da pasta ou pedido que nao
/// monta (justificativa de 15 a 255 caracteres, faixa de ate 10.000 numeros, UF que perdeu o servico).
pub async fn inutilizar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    serie: Option<&str>,
    inicio: u64,
    fim: u64,
    justificativa: &str,
) -> Result<Inutilizada, Erro> {
    // o `inutNFe` da biblioteca e' do modelo 55: com a pasta da NFC-e ele queimaria o numero de uma NF-e
    if ctx.notas.is_some_and(|n| n.modelo() != "55") {
        return Err(Erro::Uso(
            "a inutilizacao deste programa e' so' da NF-e (modelo 55), e a pasta aberta e' a da NFC-e".into(),
        ));
    }
    let cnpj = ctx.config.emitente.cnpj.as_str();
    if cnpj.is_empty() {
        return Err(Erro::Uso(
            "a inutilizacao e' do CNPJ do emitente: informe [emitente].cnpj no arquivo de configuracao".into(),
        ));
    }
    let serie_txt = serie
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| ctx.config.nfe.serie.clone(), |s| s.trim().to_string());
    let serie_n: u32 = serie_txt
        .parse()
        .map_err(|_| Erro::Uso("a serie vai de 0 a 999".into()))?;
    let ambiente = ctx.cliente.ambiente();
    let ocupados = match ctx.notas {
        Some(n) => n.ocupados_na_faixa(ambiente, &serie_txt, inicio, fim)?,
        None => Vec::new(),
    };
    if let Some((numero, ocupante)) = ocupados.first() {
        let quem = match ocupante {
            Ocupante::Nota(chave, s) => format!("a nota {chave} ({})", s.texto()),
            Ocupante::Inutilizada => "uma faixa ja inutilizada".to_string(),
        };
        return Err(Erro::recusa(
            "nNFIni",
            format!("o numero {numero} da serie {serie_n} ja esta com {quem}: nao se inutiliza numero usado"),
        ));
    }
    // MOC 7.00, I02b (453): o ano nao pode passar do ano atual. O da UF do emitente nunca passa do de Brasilia nem do
    // da UF (em UTC, 31/12 a partir das 21h ja' seria o ano seguinte; em Brasilia, a partir das 22h de Rio Branco)
    let ano = ctx
        .agora
        .with_timezone(&rustnf::nfse::base::fuso_da_sigla(ctx.cliente.uf()))
        .year();
    let faixa = PedidoInutilizar {
        cnpj,
        serie: serie_n,
        inicio,
        fim,
        justificativa,
        ano: Some(ano),
    };
    let r = ctx.cliente.inutilizar(ctx.certificado, &faixa).await?;
    let mut substituidas = Vec::new();
    let guardada = match (ctx.notas, &r.desfecho, r.proc_inut.as_deref()) {
        (
            Some(notas),
            DesfechoInutilizacao::Inutilizada { protocolo, .. }
            | DesfechoInutilizacao::JaInutilizada { protocolo, .. },
            Some(proc),
        ) => {
            let f = Inutilizacao {
                id: r.id.clone(),
                serie: serie_n.to_string(),
                inicio,
                fim,
                ano: ano.to_string(),
                ambiente: match ambiente {
                    Ambiente::Producao => "producao".into(),
                    Ambiente::Homologacao => "homologacao".into(),
                },
                protocolo: protocolo.clone(),
                situacao: Situacao::Inutilizada,
            };
            // a SEFAZ ja inutilizou: a pasta que nao grava vira aviso, e nao erro
            match notas.guardar_inutilizacao(&f, proc) {
                Ok(l) => {
                    substituidas = l;
                    true
                }
                Err(_) => false,
            }
        }
        _ => false,
    };
    Ok(Inutilizada {
        resultado: r,
        guardada,
        substituidas,
    })
}
