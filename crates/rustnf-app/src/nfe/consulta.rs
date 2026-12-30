// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Status do servico, consulta pela chave e DANFE.

use rustnf::danfe::{self, Opcoes};
use rustnf::nfe::sefaz::{ClienteSefaz, Resultado, SituacaoServico, StatusServico, Transporte};
use serde_json::{json, Value};

use super::duas_notas::DuasNotas;
use super::emissao::aplicar_e_ler;
use super::perdidos::{guardar_os_da_consulta, Trazidos};
use super::resposta::{erro_do_resultado, json_do_resultado};
use super::{chave_limpa, Contexto};
use crate::config::Config;
use crate::erro::Erro;
use crate::impresso::{Impresso, DANFE_SEM_TRIBUTOS};
use crate::notas::nfe::{EventoGuardado, NotasNfe, Registro, Situacao};
use crate::notas::ErroNotas;

/// O estado do servico da SEFAZ (ou da SVC, com `svc`), com `ambiente` e `uf` do cliente.
///
/// # Errors
///
/// [`Erro::Recusa`] se o pedido nao monta (UF desconhecida).
pub async fn status<T: Transporte>(
    cliente: &ClienteSefaz<T>,
    svc: bool,
) -> Result<StatusServico, Erro> {
    Ok(if svc {
        cliente.status_svc().await?
    } else {
        cliente.status().await?
    })
}

/// O JSON do status: `status` (`em_operacao`, `paralisado`, `sem_resposta`, `nao_informado`, `outra`), `frase`, `cstat`, `motivo`,
/// `tempo_medio`, `uf` e `ambiente`.
#[must_use]
pub fn estado_do_servico<T: Transporte>(cliente: &ClienteSefaz<T>, s: &StatusServico) -> Value {
    let nome = match s.situacao {
        SituacaoServico::EmOperacao => "em_operacao",
        SituacaoServico::Paralisado => "paralisado",
        SituacaoServico::SemResposta => "sem_resposta",
        SituacaoServico::NaoInformado => "nao_informado",
        SituacaoServico::Outra | _ => "outra",
    };
    json!({
        "status": nome,
        "frase": s.frase,
        "cstat": s.cstat,
        "motivo": s.motivo,
        "tempo_medio": s.tempo_medio,
        "retorno_previsto": s.retorno_previsto,
        "uf": cliente.uf(),
        "ambiente": match cliente.ambiente() {
            rustnf::nfe::vigencias::Ambiente::Producao => "producao",
            _ => "homologacao",
        },
    })
}

/// O que a consulta achou e o que se fez com a nota da pasta.
#[derive(Debug, Clone)]
pub struct Consultada {
    /// O resultado da biblioteca.
    pub resultado: Resultado,
    /// A situacao da nota na pasta depois da consulta; `None` = a nota nao esta na pasta.
    pub situacao: Option<Situacao>,
    /// A venda desta nota tem outra, por EPEC: o que fazer com as duas.
    pub aviso: Option<DuasNotas>,
    /// Outra janela esta mandando a nota, ou a trocou, enquanto a resposta vinha: a pasta ficou como ela a deixou.
    pub em_outra_janela: bool,
    /// Os eventos registrados que a pasta nao tinha e a consulta trouxe (a resposta do envio tinha se perdido, ou eles sairam de
    /// outro programa).
    pub eventos_guardados: Vec<EventoGuardado>,
    /// A consulta mostrou um evento que a pasta nao guardou: ele nao se leu, nao diz que evento cancela, ou ela nao gravou.
    pub evento_sem_pasta: bool,
    /// Ate' que carta de correcao a consulta mostrou, guardada ou nao; zero se nenhuma.
    pub ultima_carta: u32,
}

impl Consultada {
    /// O que dizer quando a resposta nao foi para a pasta.
    pub const EM_OUTRA_JANELA: &'static str =
        "a nota esta sendo enviada ou corrigida em outra janela, e esta resposta nao foi para a pasta de notas: consulte de novo \
         em instantes";

    /// O que dizer quando a pasta nao gravou um evento que a consulta mostrou.
    pub const EVENTO_SEM_PASTA: &'static str =
        "a SEFAZ tem um evento desta nota que a pasta de notas nao guardou, porque ele nao se leu ou porque ela nao aceita \
         gravacao: confira a pasta e consulte de novo";

    /// O JSON: o do resultado mais `situacao` e, se houver, `aviso`.
    #[must_use]
    pub fn para_json(&self) -> Value {
        let mut v = json_do_resultado(&self.resultado);
        v["situacao"] = json!(self.situacao.map(Situacao::texto));
        let duas = self.aviso.map(DuasNotas::texto);
        let outra = self.em_outra_janela.then_some(Self::EM_OUTRA_JANELA);
        let evento = self.evento_sem_pasta.then_some(Self::EVENTO_SEM_PASTA);
        let avisos: Vec<&str> = duas.into_iter().chain(outra).chain(evento).collect();
        if !avisos.is_empty() {
            v["aviso"] = json!(avisos.join(". "));
        }
        if !self.eventos_guardados.is_empty() {
            v["eventos_guardados"] = self
                .eventos_guardados
                .iter()
                .map(
                    |e| json!({"tipo": e.tipo, "sequencia": e.sequencia, "protocolo": e.protocolo}),
                )
                .collect();
        }
        v
    }

    /// O erro da consulta: `None` = autorizada; denegada e cancelada sao recusa (saida 3); a sem resposta e a consulta
    /// recusada pela SEFAZ, falha de rede (saida 4).
    #[must_use]
    pub fn erro(&self) -> Option<Erro> {
        erro_do_resultado(&self.resultado)
    }
}

/// Consulta a NF-e pela chave. Se a nota esta na pasta, a situacao dela e' posta em dia com o que a SEFAZ diz (a pendente
/// vira autorizada ou denegada; a autorizada vira cancelada). A consulta que a SEFAZ recusa (o consumo indevido 656, por
/// exemplo) e' recusa do pedido, nao da nota: a pasta fica como estava. O evento registrado que a pasta nao tem (a carta de
/// correcao cuja resposta se perdeu, por exemplo) e' guardado ao lado da nota.
///
/// # Errors
///
/// [`Erro::Recusa`] se a chave nao e' de uma NF-e valida ou se a nota da pasta e' do outro ambiente; erro de gravacao na
/// pasta.
pub async fn consultar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    chave: &str,
) -> Result<Consultada, Erro> {
    let chave = chave_limpa(chave);
    let guardada = ctx.notas.and_then(|n| n.registro(&chave).ok());
    if let Some(r) = &guardada {
        ctx.no_ambiente_da_nota(r, "consulta-la")?;
    } else {
        ctx.rota_de_terceiro(&chave);
    }
    let assinada = match (ctx.notas, &guardada) {
        (Some(n), Some(_)) => n.ler_assinada(&chave)?,
        _ => None,
    };
    let mut resultado = ctx.cliente.consultar(&chave, assinada.as_deref()).await?;
    let (mut ficou, em_outra_janela) = match (ctx.notas, &guardada) {
        (Some(n), Some(r)) => aplicar_a_consulta(n, r, assinada.as_deref(), &resultado)
            .map_err(|e| sem_gravar(&resultado, &e))?,
        _ => (None, false),
    };
    let mut trazidos = Trazidos::default();
    if let (Some(n), true, false) = (ctx.notas, ficou.is_some(), em_outra_janela) {
        trazidos = guardar_os_da_consulta(n, &chave, &resultado.xml_retorno);
        if !trazidos.guardados.is_empty() {
            let lida = n.registro(&chave);
            ficou = Some(lida.map_err(|e| sem_gravar(&resultado, &e.into()))?);
        }
    }
    // a consulta que nao teve o XML para comparar nao desdiz o que a pasta ja sabe
    if !resultado.outro_conteudo && ficou.as_ref().is_some_and(|r| r.outro_conteudo) {
        resultado.outro_conteudo = true;
        resultado.frase.push_str(
            " ATENCAO: o XML da pasta nao e' o que a SEFAZ registrou com esta chave: e' de OUTRO conteudo.",
        );
    }
    let situacao = ficou.as_ref().map(|r| r.situacao);
    let aviso = ctx
        .notas
        .zip(ficou.as_ref())
        .and_then(|(n, r)| DuasNotas::da_nota(n, r));
    Ok(Consultada {
        resultado,
        situacao,
        aviso,
        em_outra_janela,
        ultima_carta: trazidos.ultima_carta(),
        eventos_guardados: trazidos.guardados,
        evento_sem_pasta: trazidos.faltou,
    })
}

/// A pasta falhou depois da resposta: o erro leva o que a SEFAZ disse, com o protocolo. A falha pode ter sido so' ao reler o que ja
/// se gravou: nao se diz que nada mudou.
fn sem_gravar(resultado: &Resultado, e: &Erro) -> Erro {
    Erro::Entrada(format!(
        "{} MAS a pasta de notas falhou depois da resposta ({e}), e a nota pode estar nela como antes: consulte de novo",
        resultado.frase
    ))
}

/// Poe na pasta o que a consulta disse. A nota que se corrige com a MESMA chave (off-line ou em EPEC) pode ter trocado de XML
/// enquanto a resposta vinha: o protocolo da corrigida nao se guarda com o XML de antes. Se outra janela a esta mandando, ou ja a
/// trocou, vale o que ela gravou, e o segundo valor sai verdadeiro.
fn aplicar_a_consulta(
    notas: &NotasNfe,
    lida: &Registro,
    assinada: Option<&str>,
    resultado: &Resultado,
) -> Result<(Option<Registro>, bool), Erro> {
    let troca_de_xml =
        lida.situacao == Situacao::Epec || (lida.offline && lida.situacao == Situacao::Pendente);
    let _vez = if troca_de_xml {
        let vez = match notas.vez_de_enviar() {
            Ok(vez) => Some(vez),
            Err(Erro::Conflito(_)) => None,
            Err(e) => return Err(e),
        };
        // a outra janela tambem pode te-la tirado da pasta
        let agora = match notas.registro(&lida.chave) {
            Err(ErroNotas::NaoEncontrada) => return Ok((None, true)),
            outro => outro?,
        };
        if vez.is_none() || notas.ler_assinada(&lida.chave)?.as_deref() != assinada {
            return Ok((Some(agora), true));
        }
        vez
    } else {
        None
    };
    Ok((aplicar_e_ler(notas, lida, resultado, false)?, false))
}

/// O DANFE em PDF a partir do XML (`nfeProc`, ou `NFe` solta como previa). Sincrono e pesado: dentro de um servidor, em
/// tarefa propria.
///
/// # Errors
///
/// [`Erro::Entrada`] para XML que nao e' NF-e modelo 55 ou nota rejeitada; [`Erro::Interno`] se o PDF nao se escreve.
pub fn danfe_do_xml(
    xml: &str,
    canhoto: bool,
    cancelada: bool,
    protocolo_epec: Option<&str>,
) -> Result<Impresso, Erro> {
    let opcoes = Opcoes {
        canhoto,
        cancelada,
        protocolo_epec,
        ..Opcoes::default()
    };
    let d = danfe::dados(xml.as_bytes(), &opcoes)?;
    Ok(Impresso {
        bytes: danfe::pdf_de(&d, &opcoes)?,
        aviso: (d["rtc"]["precos_sem_tributos"] == true).then_some(DANFE_SEM_TRIBUTOS),
    })
}

/// O DANFE de uma nota da pasta, com a marca de cancelada e o protocolo do EPEC que a pasta guardou. A nota so' com a NF-e
/// assinada (pendente) sai como previa, sem protocolo.
///
/// # Errors
///
/// [`Erro::NaoEncontrada`] se a nota nao esta na pasta; os de [`danfe_do_xml`].
pub fn danfe_da_pasta(notas: &NotasNfe, config: &Config, chave: &str) -> Result<Impresso, Erro> {
    let chave = chave_limpa(chave);
    let registro = notas.registro(&chave)?;
    let xml = notas.ler_xml(&chave)?;
    let epec = Some(registro.protocolo_epec.as_str()).filter(|p| !p.is_empty());
    danfe_do_xml(
        &xml,
        config.nfe.canhoto,
        registro.situacao == Situacao::Cancelada,
        epec,
    )
}
