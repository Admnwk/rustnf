// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A emissao: pedido -> completa com a configuracao -> confere -> monta e assina -> GRAVA como pendente -> envia -> grava o
//! resultado.
//!
//! A gravacao antes do envio e' o que impede a nota gemea: a chave e o XML assinado ja estao na pasta quando a rede cai, e
//! o que se faz depois (retomada) e' consultar a MESMA chave ou reenviar o MESMO XML.

use rustnf::nfe::montagem::{self, Aviso};
use rustnf::nfe::sefaz::{Desfecho, Resultado, Transporte};
use rustnf::nfe::vigencias::Ambiente;
use serde_json::{json, Value};

use super::correcao::{self, Corrigida};
use super::duas_notas::DuasNotas;
use super::pedido::{ausente_no, avisos_json, preparar, Preparada};
use super::resposta::{erro_do_resultado, json_do_resultado};
use super::retomada::{e_do_certificado, sem_a_recusa_do_momento, EPEC_A_CAMINHO};
use super::Contexto;
use crate::erro::Erro;
use crate::idempotencia;
use crate::limites;
use crate::notas::nfe::{ambiente_de, NotasNfe, Ocupante, Registro, Situacao};
use crate::notas::ErroNotas;

/// O que a emissao fez: o resultado da biblioteca e o que ficou na pasta.
#[derive(Debug, Clone)]
pub struct Emitida {
    /// Chave de acesso (44 posicoes).
    pub chave: String,
    /// Serie.
    pub serie: String,
    /// Numero da nota.
    pub numero: u64,
    /// O resultado da biblioteca (com o `nfeProc`, se autorizada).
    pub resultado: Resultado,
    /// Os avisos da montagem: nunca impedem a nota.
    pub avisos: Vec<Aviso>,
    /// Campos do pedido que o leiaute nao conhece e foram ignorados.
    pub desconhecidos: Vec<String>,
    /// A situacao da nota na pasta depois do resultado; `None` = a SEFAZ rejeitou e a nota saiu da pasta (o numero esta
    /// livre).
    pub situacao: Option<Situacao>,
    /// A nota e' a de um EPEC, corrigida, e a que ela substituiu pede uma providencia.
    pub duas_notas: Option<DuasNotas>,
    /// A SEFAZ recusou, e a pasta de notas nao gravou a recusa: a nota se retoma antes de se corrigir.
    pub recusa_nao_gravada: bool,
}

impl Emitida {
    /// A frase para a pessoa: o resultado da SEFAZ e o que aconteceu com a nota na pasta.
    #[must_use]
    pub fn frase(&self) -> String {
        let frase = self.frase_da_nota();
        match self.duas_notas {
            Some(d) => format!("{} Atencao: {}.", frase.trim_end(), d.texto()),
            None => frase,
        }
    }

    /// A off-line que se corrigia recebeu o 539: o cupom ja entregue saiu da lista, e o XML dele ficou em `recusadas/`.
    #[must_use]
    pub fn cupom_fora_da_lista(&self) -> bool {
        // o `tpEmis` esta na chave
        matches!(self.resultado.desfecho, Desfecho::NumeroJaUsado { .. })
            && self.situacao.is_none()
            && self.chave.as_bytes().get(34) == Some(&b'9')
    }

    /// A SEFAZ resolveu a nota (autorizou, denegou ou ja a tem cancelada), e a pasta de notas nao gravou o resultado: a nota
    /// segue pendente nela.
    #[must_use]
    pub fn sem_gravar(&self) -> bool {
        resolveu(&self.resultado.desfecho)
            && matches!(self.situacao, Some(Situacao::Pendente | Situacao::Epec))
    }

    /// A SEFAZ recusou, e a pasta nao gravou a recusa ou outra janela ja tinha retomado a nota (daqui nao se distingue, e o
    /// caminho e' o mesmo: Retomar). A nota comum sairia da pasta; a off-line e a do EPEC ficam, e so' se corrigem com a recusa
    /// anotada.
    #[must_use]
    pub fn recusa_sem_gravar(&self) -> bool {
        // com o numero de outra nota (539), a off-line tambem sairia
        let off_line = self.chave.as_bytes().get(34) == Some(&b'9');
        let sairia = matches!(self.resultado.desfecho, Desfecho::NumeroJaUsado { .. })
            || (matches!(self.resultado.desfecho, Desfecho::Rejeitada { .. }) && !off_line);
        self.recusa_nao_gravada || (sairia && self.situacao == Some(Situacao::Pendente))
    }

    fn frase_da_nota(&self) -> String {
        let r = &self.resultado;
        match (&r.desfecho, self.situacao) {
            // a off-line que se corrigia: o numero e' de outra nota, e ela saiu da lista
            (Desfecho::NumeroJaUsado { .. }, None) if self.cupom_fora_da_lista() => {
                format!("{} {}.", r.frase, o_cupom_saiu_da_lista(&self.chave, true))
            }
            // a resolvida que segue pendente na pasta: o resultado nao foi gravado
            _ if self.sem_gravar() => format!(
                "{} MAS a pasta de notas nao gravou o resultado, e a nota (chave {}) segue pendente nela: retome os pendentes \
                 para guarda-la, e NAO emita outra no lugar.",
                r.frase, self.chave
            ),
            (Desfecho::Autorizada { .. }, _) if r.outro_conteudo => format!(
                "{} A nota esta na lista, sem o XML: baixe o autorizado no portal da SEFAZ com o certificado, e NAO emita outra no \
                 lugar.",
                r.frase
            ),
            (Desfecho::Autorizada { .. }, _) => {
                format!("{} A nota esta guardada na pasta de notas.", r.frase)
            }
            (Desfecho::Rejeitada { cstat, .. }, None) if numero_inutilizado(cstat) => format!(
                "{} O numero {} da serie {} esta inutilizado: emita de novo sem dizer o numero, e a nota sai com o seguinte.",
                r.frase, self.numero, self.serie
            ),
            (Desfecho::Rejeitada { .. }, None) => format!(
                "{} O numero {} da serie {} continua livre: corrija o pedido e emita de novo.",
                r.frase, self.numero, self.serie
            ),
            // recusada, e a pasta nao gravou a recusa
            _ if self.recusa_sem_gravar() => {
                format!(
                    "{} A nota (chave {}) segue pendente na pasta de notas (ela nao gravou a recusa, ou outra janela ja tinha \
                     retomado a nota): retome os pendentes antes de emitir de novo.",
                    r.frase, self.chave
                )
            }
            // a off-line e a do EPEC nao trocam de numero: com ele inutilizado, corrigir nao adianta
            (
                Desfecho::Rejeitada { cstat, .. },
                Some(Situacao::Pendente | Situacao::Epec),
            ) if numero_inutilizado(cstat) => format!(
                "{} {}.",
                r.frase,
                correcao::segue_inutilizada(&self.numero.to_string(), &self.serie, &self.chave)
            ),
            // a off-line recusada: o cupom ja foi entregue, o numero nao se solta
            (Desfecho::Rejeitada { .. }, Some(Situacao::Pendente)) => format!(
                "{} O consumidor ja tem o cupom, entao a nota segue pendente com a MESMA chave ({}): corrija o pedido e \
                 emita de novo com o numero {} e a serie {}.",
                r.frase, self.chave, self.numero, self.serie
            ),
            (Desfecho::Rejeitada { .. }, Some(Situacao::Epec)) => format!(
                "{} {}.",
                r.frase,
                correcao::como_corrigir(&self.numero.to_string(), &self.serie, &self.chave)
            ),
            (Desfecho::SemResposta | Desfecho::Indisponivel { .. }, Some(Situacao::Epec)) => format!(
                "{} A nota corrigida ficou em EPEC na pasta de notas (chave {}): retome os pendentes para transmitir a MESMA \
                 nota.",
                r.frase, self.chave
            ),
            (_, Some(Situacao::Pendente)) => format!(
                "{} A {} ficou PENDENTE na pasta de notas (chave {}): retome os pendentes para consultar a MESMA \
                 chave e nao emita outra nota no lugar.",
                r.frase,
                // modelo nas posicoes 20 e 21 da chave
                if self.chave.get(20..22) == Some("65") {
                    "NFC-e"
                } else {
                    "NF-e"
                },
                self.chave
            ),
            _ => r.frase.clone(),
        }
    }

    /// O JSON da emissao: o do resultado mais `serie`, `numero`, `situacao`, `guardada`, `avisos` e
    /// `campos_desconhecidos`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json_do_resultado(&self.resultado);
        v["frase"] = json!(self.frase());
        v["serie"] = json!(self.serie);
        v["numero"] = json!(self.numero);
        v["situacao"] = json!(self.situacao.map(Situacao::texto));
        v["guardada"] = json!(self.situacao.is_some() && !self.sem_gravar());
        v["avisos"] = avisos_json(&self.avisos);
        if !self.desconhecidos.is_empty() {
            v["campos_desconhecidos"] = json!(self.desconhecidos);
        }
        v
    }

    /// O erro do resultado (`None` = autorizada): recusa de regra (saida 3) ou falha de rede (saida 4), com a frase
    /// completa.
    #[must_use]
    #[allow(clippy::wildcard_enum_match_arm)] // o `Erro` da aplicacao, nao uma resposta da SEFAZ
    pub fn erro(&self) -> Option<Erro> {
        erro_do_resultado(&self.resultado).map(|e| match e {
            Erro::Recusa { campo, .. } => Erro::recusa(campo, self.frase()),
            Erro::Rede(_) => Erro::Rede(self.frase()),
            outro => outro,
        })
    }
}

/// A resposta final da SEFAZ sobre a nota: nada mais a transmitir com esta chave.
fn resolveu(d: &Desfecho) -> bool {
    matches!(
        d,
        Desfecho::Autorizada { .. } | Desfecho::Denegada { .. } | Desfecho::Cancelada { .. }
    )
}

/// O que dizer do cupom que saiu da lista com o 539; `guardado` = o XML dele esta em `recusadas/`.
pub(super) fn o_cupom_saiu_da_lista(chave: &str, guardado: bool) -> String {
    let xml = if guardado {
        format!("O XML dele ficou em recusadas/{chave}-NFe.xml, na pasta da NFC-e")
    } else {
        "O XML dele nao estava na pasta da NFC-e".to_string()
    };
    format!(
        "O cupom ja entregue saiu da lista, porque o numero dele e' de outra nota na SEFAZ. {xml}: fale com o contador"
    )
}

/// O ambiente em que a nota preparada numera.
fn ambiente_da(p: &Preparada) -> Ambiente {
    if p.nota.tp_amb == 1 {
        Ambiente::Producao
    } else {
        Ambiente::Homologacao
    }
}

/// O numero da nota preparada ja e' de outra nota ou de uma faixa inutilizada?
fn ocupado(notas: &NotasNfe, p: &Preparada) -> Result<bool, Erro> {
    Ok(notas
        .ocupante(ambiente_da(p), &p.serie, p.numero)?
        .is_some())
}

/// O numero esta com alguem? A resposta e' uma recusa em palavras, antes de assinar e de gastar qualquer coisa.
fn conferir_o_numero(notas: &NotasNfe, p: &Preparada) -> Result<(), Erro> {
    let ambiente = ambiente_da(p);
    let proximo = notas.proximo_numero(ambiente, &p.serie)?;
    let msg = match notas.ocupante(ambiente, &p.serie, p.numero)? {
        None => return Ok(()),
        Some(Ocupante::Nota(chave, Situacao::Pendente)) => format!(
            "o numero {} da serie {} esta com uma NF-e pendente (chave {chave}): retome os pendentes para saber o que a \
             SEFAZ fez antes de emitir",
            p.numero, p.serie
        ),
        Some(Ocupante::Nota(chave, situacao)) => format!(
            "o numero {} da serie {} ja foi gasto pela nota de chave {chave} ({}): o proximo livre e' {proximo}",
            p.numero,
            p.serie,
            situacao.texto()
        ),
        Some(Ocupante::Inutilizada) => format!(
            "o numero {} da serie {} foi inutilizado: o proximo livre e' {proximo}",
            p.numero, p.serie
        ),
    };
    Err(Erro::recusa("nNF", msg))
}

/// O A1 vale agora? Vencido (ou antes do inicio) ele nao assina: a SEFAZ recusaria a nota, e a pendente ficaria gravada
/// com o numero gasto. Recusa antes de montar, pelo relogio do contexto.
fn conferir_o_certificado<T: Transporte>(ctx: &Contexto<'_, T>) -> Result<(), Erro> {
    use rustnf::assinatura::cert_a1::Situacao;
    match ctx.certificado.situacao(ctx.agora, 0) {
        Situacao::Vencido => Err(Erro::recusa(
            "certificado",
            "o certificado A1 esta vencido: renove-o com a certificadora antes de emitir",
        )),
        Situacao::AindaNaoValido => Err(Erro::recusa(
            "certificado",
            "o certificado A1 ainda nao comecou a valer: confira a data e a hora do computador",
        )),
        Situacao::Valido | Situacao::VenceEmBreve => Ok(()),
    }
}

/// Quantas vezes a emissao sem `numero` no pedido tenta o numero seguinte: cada volta e' outra emissao que gravou a dela
/// antes. Teto de seguranca, muito acima das janelas e processos que uma empresa abre.
const VEZES_DO_NUMERO: usize = 100;

/// O que [`preparar_e_gravar`] devolve: o pedido preparado, a NF-e assinada e a linha da pasta.
type Pronta = (Preparada, String, Registro);

/// Monta, assina e GRAVA como pendente a nota do pedido. Com `corrige`, a nota toma o lugar da recusada, com a mesma
/// situacao e a mesma chave ([`Corrigida::conferir`]); com `epec`, sai em contingencia EPEC no lugar da pendente desta chave (vazia =
/// de nenhuma). Devolve o pedido preparado, a NF-e assinada e a linha.
///
/// Sem `numero` no pedido, a nota leva o proximo livre: se outra janela ou processo o gravou entre a leitura e a gravacao, ela
/// e' montada e assinada de novo com o seguinte. O numero dito no pedido nunca muda.
pub(crate) fn preparar_e_gravar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    epec: Option<&str>,
    corrige: Option<&Corrigida>,
) -> Result<Pronta, Erro> {
    let ambiente = super::ambiente_do_pedido(pedido.get("tp_amb"), ctx.config);
    conferir_a_chave_anterior(ctx.pasta()?, corrige, ambiente)?;
    let numero_da_pasta = corrige.is_none() && ausente_no(&pedido, "numero");
    if !numero_da_pasta {
        return gravar_uma_vez(ctx, pedido, estrito, epec, corrige, false)?.ok_or(Erro::Interno);
    }
    for _ in 0..VEZES_DO_NUMERO {
        if let Some(pronta) = gravar_uma_vez(ctx, pedido.clone(), estrito, epec, None, true)? {
            return Ok(pronta);
        }
    }
    Err(ErroNotas::NumeroNfeOcupado.into())
}

/// Uma volta do [`preparar_e_gravar`]. `None` = `numero_da_pasta` e outra emissao ficou com o numero antes desta gravar: nada
/// foi gravado.
fn gravar_uma_vez<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    epec: Option<&str>,
    corrige: Option<&Corrigida>,
    numero_da_pasta: bool,
) -> Result<Option<Pronta>, Erro> {
    let notas = ctx.pasta()?;
    let p = preparar(
        ctx.config,
        Some(notas),
        pedido,
        ctx.agora,
        estrito,
        epec.is_some(),
    )?;
    // cada modelo tem a sua pasta, a sua numeracao e as suas regras: o 55 vai por `nfe`, o 65 por `nfce`
    if p.nota.modelo.to_string() != notas.modelo() {
        return Err(Erro::Entrada(format!(
            "o pedido e' do modelo {} e esta pasta e' do modelo {}: a NF-e (55) se emite por `rustnf nfe` e a NFC-e (65) por `rustnf nfce`",
            p.nota.modelo,
            notas.modelo()
        )));
    }
    if numero_da_pasta {
        if ocupado(notas, &p)? {
            return Ok(None);
        }
    } else if corrige.is_none() {
        conferir_o_numero(notas, &p)?;
    }
    conferir_o_certificado(ctx)?;
    let montada = montagem::montar(&p.nota)?;
    let assinada = montagem::assinar_com(&montada, ctx.certificado, &ctx.qr)?;
    let lida = rustnf::nfe::ler(assinada.as_bytes()).map_err(|_| Erro::Interno)?;
    let prazo = match (&lida.ide.emissao, lida.ide.tipo_emissao.as_str()) {
        (Some(e), "9") => {
            Some(montagem::prazo_de_transmissao(&e.0, &ctx.config.nfe.uf)?.timestamp())
        }
        _ => None,
    };
    let registro = Registro {
        desde: corrige.map_or_else(|| ctx.segundos(), |c| c.registro.desde),
        prazo,
        // CALADO-OK: sem EPEC, a nota nao toma o lugar de nenhuma
        substitui: epec.unwrap_or_default().to_string(),
        ..Registro::da_nfe(&lida, Situacao::Pendente)
    };
    if let Some(c) = corrige {
        c.conferir(&registro, &assinada, &lida)?;
    }
    // rejeicao 213. Na contingencia off-line o cupom ja estaria com o consumidor quando ela viesse
    if !e_do_certificado(ctx.certificado, &registro.chave) {
        return Err(Erro::recusa(
            "certificado",
            "o certificado A1 e' de outra empresa: o CNPJ dele nao e' o do emitente desta nota, e a SEFAZ a recusaria (213)",
        ));
    }
    // a chave de idempotencia sabe qual e' a nota ANTES de ela entrar na pasta: o programa que morre entre os dois deixa a chave
    // com uma nota que nao existe (a repeticao emite), e nunca uma nota pendente de que a chave nao sabe (a repeticao faria a
    // segunda)
    idempotencia::anotar(&p.serie, p.numero, Some(&registro.chave))?;
    limites::anotar(&registro.chave);
    if let Some(c) = corrige {
        if c.registro.offline {
            notas.guardar_cupom_entregue(&c.registro.chave, c.assinada.as_bytes())?;
        }
        c.gravar(notas, &registro, &assinada)?;
    } else {
        match notas.guardar_pendente(&registro, &assinada) {
            Ok(()) => {}
            Err(ErroNotas::NumeroNfeOcupado) => {
                // o mesmo erro diz que a nota trocada pelo EPEC nao e' mais pendente: so' o numero tomado pede outra volta
                if numero_da_pasta && ocupado(notas, &p)? {
                    return Ok(None);
                }
                // o numero do pedido, tomado depois da primeira conferencia: a mesma recusa, com a chave de quem o tem
                conferir_o_numero(notas, &p)?;
                return Err(ErroNotas::NumeroNfeOcupado.into());
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some((p, assinada, registro)))
}

/// A nota `chave`, que uma chave de idempotencia anotou, ainda esta na pasta e impede outra com a mesma chave? A rejeitada saiu
/// dela, e a de teste nao segura a producao.
///
/// # Errors
///
/// Os de ler a pasta, inclusive a chave que nao e' de NF-e (o registro estragado).
pub fn segura_a_chave(
    notas: &NotasNfe,
    chave: &str,
    tp_amb: Option<&Value>,
    config: &crate::config::Config,
) -> Result<bool, Erro> {
    Ok(nota_da_venda(notas, chave)?.is_some_and(|r| {
        super::ambiente_do_pedido(tp_amb, config) != Ambiente::Producao
            || r.ambiente != "homologacao"
    }))
}

/// A nota da pasta que tem a venda de `chave`: ela mesma ou, se ja saiu da pasta, a do EPEC posto no lugar dela.
fn nota_da_venda(notas: &NotasNfe, chave: &str) -> Result<Option<Registro>, ErroNotas> {
    match notas.registro(chave) {
        Ok(r) => Ok(Some(r)),
        Err(ErroNotas::NaoEncontrada) => {
            Ok((notas.listar()?.into_iter()).find(|r| r.substitui == chave))
        }
        Err(e) => Err(e),
    }
}

/// A repeticao com a mesma chave de idempotencia: a nota que a chamada anterior gravou ainda esta na pasta (pendente,
/// autorizada, denegada, cancelada, em EPEC)? Entao nao se emite outra; a recusa diz qual e' ela. A nota rejeitada saiu
/// da pasta (o numero voltou a ficar livre) e a repeticao emite de novo.
/// A nota recusada que se corrige agora e' a excecao: e' a mesma nota.
///
/// A nota de teste nao segura a chave na producao: a venda que se ensaiou ainda nao saiu.
fn conferir_a_chave_anterior(
    notas: &NotasNfe,
    corrige: Option<&Corrigida>,
    ambiente: Ambiente,
) -> Result<(), Erro> {
    let Some(chave) = idempotencia::anterior().and_then(|a| a.chave) else {
        return Ok(());
    };
    if corrige.is_some_and(|c| c.registro.chave == chave) {
        return Ok(());
    }
    let r = match nota_da_venda(notas, &chave) {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(()),
        // a chave anotada nao e' chave de NF-e (registro de idempotencia estragado): nao ha como saber se a chamada
        // anterior emitiu, e emitir de novo pode fazer a segunda nota
        Err(ErroNotas::ChaveInvalida) => {
            return Err(Erro::Conflito(
                "o registro desta chave de idempotencia esta danificado (a chave da nota anotada nao e' valida): \
                 confira na pasta de notas se a chamada anterior emitiu antes de pedir com outra chave"
                    .into(),
            ))
        }
        Err(e) => return Err(e.into()),
    };
    if ambiente == Ambiente::Producao && r.ambiente == "homologacao" {
        return Ok(());
    }
    let mais = if r.situacao == Situacao::Pendente {
        "; ela ainda espera a resposta da SEFAZ: retome os pendentes para saber o desfecho"
    } else {
        ""
    };
    Err(Erro::Conflito(format!(
        "esta chave de idempotencia ja emitiu a nota {} da serie {} (chave {}, {}){mais}: consulte-a em vez de emitir de novo",
        r.numero,
        r.serie,
        r.chave,
        r.situacao.texto()
    )))
}

/// Emite a NF-e do pedido. O pedido e' completado com `[emitente]` e `[nfe]` (o que ele traz vale) e numerado pela pasta
/// de notas; `estrito` recusa campo desconhecido. O pedido com o `numero` de uma nota em EPEC que a SEFAZ da UF recusou e' a
/// CORRECAO dela: sai com a mesma chave e a mesma data, em contingencia, e so' muda o que o EPEC nao registrou.
///
/// # Errors
///
/// [`Erro::Uso`] sem pasta de notas ou sem dado de configuracao; [`Erro::Entrada`] para pedido ilegivel; [`Erro::Recusa`]
/// para o que o leiaute ou as regras recusam (antes de gastar numero) ou numero ja gasto. O que a SEFAZ responde volta
/// em [`Emitida`], inclusive a rejeicao.
pub async fn emitir<T: Transporte>(
    ctx: &Contexto<'_, T>,
    mut pedido: Value,
    estrito: bool,
) -> Result<Emitida, Erro> {
    let corrige = match pedido.as_object_mut() {
        Some(raiz) => correcao::preparar(ctx, raiz)?,
        None => None,
    };
    emitir_corrigindo(ctx, pedido, estrito, corrige.as_ref()).await
}

/// [`emitir`] de quem ja sabe que e' a correcao da nota em EPEC `chave`: se ela nao se corrige mais (alguem a resolveu, ou ela
/// e' do outro ambiente), nada sai. Sem isto o pedido viraria uma venda nova.
///
/// # Errors
///
/// Os de [`emitir`]; [`Erro::Recusa`] dizendo por que a nota nao se corrige.
pub async fn corrigir_em_epec<T: Transporte>(
    ctx: &Contexto<'_, T>,
    mut pedido: Value,
    estrito: bool,
    chave: &str,
) -> Result<Emitida, Erro> {
    let raiz = pedido
        .as_object_mut()
        .ok_or_else(|| Erro::Entrada("o pedido nao e' um objeto JSON".into()))?;
    let corrige = correcao::preparar(ctx, raiz)?;
    if corrige.as_ref().is_none_or(|c| c.registro.chave != chave) {
        return Err(correcao::por_que_nao(ctx, raiz, chave)?);
    }
    emitir_corrigindo(ctx, pedido, estrito, corrige.as_ref()).await
}

/// [`emitir`], ou a transmissao da nota recusada (off-line ou em EPEC) que o pedido corrige.
pub(crate) async fn emitir_corrigindo<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: Value,
    estrito: bool,
    corrige: Option<&Corrigida>,
) -> Result<Emitida, Erro> {
    let (p, assinada, registro) = preparar_e_gravar(ctx, pedido, estrito, None, corrige)?;
    let notas = ctx.pasta()?;
    let mut montada_avisos = montagem::avisos(&p.nota);
    let mut resultado = ctx.cliente.autorizar(&assinada).await?;
    if corrige.is_some_and(|c| !c.registro.offline) {
        // como na retomada: a recusa so' daquela hora nao pede outra correcao
        resultado = sem_a_recusa_do_momento(resultado, EPEC_A_CAMINHO);
    }
    // a SEFAZ ja respondeu: a pasta que nao grava nao apaga o que ela disse. A nota segue pendente, e a retomada a acerta
    let (ficou, gravou) = match aplicar_e_ler(notas, &registro, &resultado, true) {
        Ok(ficou) => (ficou, true),
        // a corrigida segue na linha da recusada (a do EPEC em EPEC, com a nota que ela substituiu), sem a recusa de antes: o
        // envio a limpou
        Err(_) => {
            let segue = match corrige {
                Some(c) => Registro {
                    recusa: String::new(),
                    ja_recusada: true,
                    ..c.registro.clone()
                },
                None => registro.clone(),
            };
            (Some(segue), false)
        }
    };
    let situacao = ficou.as_ref().map(|n| n.situacao);
    let recusada = matches!(
        resultado.desfecho,
        Desfecho::Rejeitada { .. } | Desfecho::NumeroJaUsado { .. }
    );
    if let Some(ficou) = ficou
        .as_ref()
        .filter(|_| gravou && recusada && corrige.is_none() && !registro.offline)
    {
        // a recusa e' so' deste pedido: o que a outra janela mandou ainda decide, e a nota nao se emite de novo
        resultado.desfecho = Desfecho::SemResposta;
        resultado.frase = em_outra_janela(&resultado.frase, situacao, &ficou.substituida_por);
    }
    // a resposta final que a pasta nao gravou deixa a linha como era antes dela: o que fazer com a outra nota, a retomada diz
    let velha = !gravou && resolveu(&resultado.desfecho);
    let duas_notas = ficou
        .as_ref()
        .filter(|_| corrige.is_some() && !velha)
        .and_then(|atual| DuasNotas::da_nota(notas, atual));
    if let Some(atual) = ficou {
        // outra janela trocou esta nota por um EPEC enquanto a resposta nao vinha
        if atual.situacao == Situacao::Autorizada && !atual.a_fazer().is_empty() {
            let o_que = if atual.a_fazer() == "cancelar" {
                "cancele esta nota (MOC 7.00, Anexo III, item 2.3.3)"
            } else {
                "ele ainda nao se resolveu (sem resposta, ou recusado), entao retome os pendentes antes de cancelar esta nota"
            };
            montada_avisos.push(Aviso {
                tipo: montagem::TipoAviso::VendaJaEmEpec,
                item: None,
                mensagem: format!(
                    "a mesma venda ja esta no EPEC de chave {}: {o_que}",
                    atual.substituida_por
                ),
            });
        }
    }
    Ok(Emitida {
        chave: registro.chave,
        serie: p.serie,
        numero: p.numero,
        resultado,
        avisos: montada_avisos,
        desconhecidos: p.desconhecidos,
        situacao,
        duas_notas,
        recusa_nao_gravada: recusada && !gravou,
    })
}

/// A frase da nota cuja recusa so' vale para este envio, porque outra janela cuida dela: o que a SEFAZ disse aqui e o que a
/// outra janela fez.
pub(super) fn em_outra_janela(
    recusa: &str,
    situacao: Option<Situacao>,
    substituida_por: &str,
) -> String {
    let outra = match situacao {
        Some(s @ (Situacao::Autorizada | Situacao::Denegada | Situacao::Cancelada)) => format!(
            "Outra janela ja resolveu esta nota, e ela esta {}: veja-a na lista, e nao emita outra no lugar.",
            s.texto()
        ),
        _ if !substituida_por.is_empty() => format!(
            "Outra janela pos esta venda no EPEC de chave {substituida_por}: nao emita outra no lugar."
        ),
        _ => "Esta nota ja esta sendo retomada em outra janela: retome os pendentes para saber o resultado, e nao emita \
              outra no lugar."
            .into(),
    };
    format!("{}. {outra}", recusa.trim_end_matches('.'))
}

/// Grava na pasta o que o resultado da SEFAZ diz da nota e devolve a situacao dela depois: `None` quando a nota foi
/// rejeitada e saiu da pasta.
///
/// * autorizada, denegada, cancelada: guarda o `nfeProc` e gasta o numero;
/// * rejeitada: tira a pendente, o numero volta a ficar livre (a NFC-e off-line fica pendente, com a recusa anotada);
/// * numero ja autorizado com outra chave (539): tira a pendente e GASTA o numero (a SEFAZ o tem);
/// * com `em_voo` (a resposta do primeiro envio), a recusa nao tira a que outra janela ja retoma;
/// * so' EPEC (124): a pendente passa a EPEC, e a retomada a transmite;
/// * sem resposta, servico parado, lote em processamento: fica como esta.
pub(super) fn aplicar_resultado(
    notas: &NotasNfe,
    nota: &Registro,
    r: &Resultado,
    em_voo: bool,
) -> Result<Option<Situacao>, ErroNotas> {
    Ok(aplicar_e_ler(notas, nota, r, em_voo)?.map(|n| n.situacao))
}

/// A recusa diz que o numero esta inutilizado (206 na autorizacao, 662 no registro do EPEC): ele nunca mais serve.
#[must_use]
pub fn numero_inutilizado(cstat: &str) -> bool {
    matches!(cstat, "206" | "662")
}

/// O [`aplicar_resultado`] que devolve a linha da nota como ficou na pasta.
pub(super) fn aplicar_e_ler(
    notas: &NotasNfe,
    nota: &Registro,
    r: &Resultado,
    em_voo: bool,
) -> Result<Option<Registro>, ErroNotas> {
    // a cancelada fica de fora: o `nfeProc` dela diz "autorizada", e sem a lista ninguem saberia do cancelamento
    let concluida = matches!(
        r.desfecho,
        Desfecho::Autorizada { .. } | Desfecho::Denegada { .. }
    );
    let atual = match notas.registro(&nota.chave) {
        // a lista sumiu com a nota no ar: o que a SEFAZ concluiu ainda se guarda ao lado do XML, e a falha da lista volta dali
        Err(e) if e.a_lista_nao_abre() && concluida && nota.situacao != Situacao::Cancelada => {
            nota.clone()
        }
        lido => lido?,
    };
    // a consulta nunca desfaz um cancelamento
    if atual.situacao == Situacao::Cancelada && matches!(r.desfecho, Desfecho::Autorizada { .. }) {
        return Ok(Some(atual));
    }
    let (situacao, proc, protocolo, cstat) = match &r.desfecho {
        Desfecho::Autorizada {
            cstat,
            protocolo,
            nfe_proc,
            ..
        } => (Situacao::Autorizada, nfe_proc.as_deref(), protocolo, cstat),
        Desfecho::Denegada {
            cstat,
            protocolo,
            nfe_proc,
            ..
        } => (Situacao::Denegada, nfe_proc.as_deref(), protocolo, cstat),
        Desfecho::Cancelada {
            cstat,
            protocolo,
            nfe_proc,
            ..
        } => (Situacao::Cancelada, nfe_proc.as_deref(), protocolo, cstat),
        // a NFC-e off-line ja foi entregue ao consumidor com esta chave, e a do EPEC esta no Ambiente Nacional: a recusa nao
        // libera o numero, a nota segue como estava (corrigir e transmitir de novo com a MESMA chave) e a pasta guarda o que
        // a SEFAZ disse
        Desfecho::Rejeitada { cstat, motivo, .. }
            if atual.situacao == Situacao::Epec
                || (atual.offline && atual.situacao == Situacao::Pendente) =>
        {
            notas.anotar_recusa(&nota.chave, &format!("cStat {cstat}: {motivo}"))?;
            return notas.registro(&nota.chave).map(Some);
        }
        Desfecho::Rejeitada { .. } | Desfecho::NumeroJaUsado { .. } => {
            if atual.situacao != Situacao::Pendente {
                // a nota em EPEC segue la: o EPEC existe no Ambiente Nacional
                return Ok(Some(atual));
            }
            // o numero se gasta antes de a nota sair da pasta: no meio, outra emissao o acharia livre
            let de_outra = matches!(r.desfecho, Desfecho::NumeroJaUsado { .. });
            let inutilizado = matches!(&r.desfecho, Desfecho::Rejeitada { cstat, .. } if numero_inutilizado(cstat));
            if de_outra || inutilizado {
                notas.consumir_numero(
                    ambiente_de(&nota.ambiente),
                    &nota.serie,
                    nota.numero_inteiro(),
                )?;
            }
            // o consumidor ja levou este cupom: o que foi entregue a ele nao se perde
            if de_outra && atual.offline {
                notas.guardar_cupom_da_pasta(&atual)?;
            }
            if !em_voo {
                notas.descartar_pendente(&nota.chave)?;
            } else if !notas.descartar_se_ninguem_retomou(&nota.chave)? {
                return notas.registro(&nota.chave).map(Some);
            }
            return Ok(None);
        }
        // so' consta o EPEC (124): falta transmitir a NF-e, e ela nao se substitui por outro EPEC
        Desfecho::SoEpec { .. } if atual.situacao == Situacao::Pendente => {
            return notas.marcar_epec(&nota.chave).map(Some);
        }
        Desfecho::EmProcessamento { .. }
        | Desfecho::NaoRecebida
        | Desfecho::SoEpec { .. }
        | Desfecho::Indisponivel { .. }
        | Desfecho::ConsultaRecusada { .. }
        | Desfecho::SemResposta
        | _ => return Ok(Some(atual)),
    };
    notas
        .concluir_com(
            &nota.chave,
            situacao,
            proc,
            protocolo,
            cstat,
            r.outro_conteudo,
        )
        .map(Some)
}

#[cfg(test)]
mod testes_da_frase {
    use super::{em_outra_janela, Situacao};

    #[test]
    fn a_situacao_vale_ainda_que_o_registro_nao_se_leia() {
        let f = em_outra_janela("Rejeitada (656): x.", Some(Situacao::Autorizada), "");
        assert!(f.contains("(656)") && f.contains("autorizada"), "{f}");
        assert!(!f.contains("retome"), "{f}");
        let f = em_outra_janela("Rejeitada (656): x", Some(Situacao::Pendente), "123");
        assert!(f.contains("no EPEC de chave 123"), "{f}");
        let f = em_outra_janela("Rejeitada (656): x", Some(Situacao::Pendente), "");
        assert!(f.contains("retome os pendentes"), "{f}");
    }
}
