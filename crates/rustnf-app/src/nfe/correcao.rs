// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A correcao da nota que a SEFAZ recusou e que ja nao pode dar lugar a outra: ela sai de novo com a MESMA chave.
//!
//! * a NFC-e off-line: o consumidor ja levou o cupom (o que nela nao muda esta em `nfce::correcao`);
//! * a NF-e em EPEC: o Ambiente Nacional ja tem a chave, e so' ela concilia o EPEC (MOC 7.00, Visao Geral, 3.3.6). Passadas 168
//!   horas sem isso, o emitente fica sem EPEC (3.3.7). A SEFAZ da UF confere a NF-e com o que o EPEC registrou (rejeicao 467,
//!   MOC 7.00, Anexo I, 2AB08-30): o resto se corrige.
//!
//! Quem pede a correcao e' o pedido que traz o `numero` (e a `serie`) da nota recusada. A chave, a data e a entrada em
//! contingencia saem da nota guardada, nunca do pedido.

use rustnf::nfe::sefaz::evento::campos_epec;
use rustnf::nfe::sefaz::Transporte;
use rustnf::nfe::Nfe;
use serde_json::{json, Map, Value};

use super::pedido::{ambiente_do_pedido, numero_do_pedido, serie_do_pedido};
use super::{nome_do_ambiente, Contexto};
use crate::config::{ausente, Config};
use crate::erro::Erro;
use crate::notas::nfe::{ambiente_de, NotasNfe, Ocupante, Registro, Situacao, VezDeEnviar};

/// A nota recusada que esta sendo corrigida: a linha e o XML de antes (voltam para a pasta se a correcao nao se completa).
#[derive(Debug)]
pub(crate) struct Corrigida {
    /// A linha do indice, com a recusa.
    pub(crate) registro: Registro,
    /// A nota assinada de antes.
    pub(crate) assinada: String,
    /// O que ela diz, lido.
    pub(crate) lida: Box<Nfe>,
    /// Segura ate' o fim do envio: outra correcao, ou a retomada, mandaria a SEFAZ outro XML com a mesma chave.
    _vez: VezDeEnviar,
}

impl Corrigida {
    /// A nota nova e' a mesma venda, com a mesma chave: na off-line, o que o consumidor levou; em EPEC, o que ele registrou.
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] com o que mudou.
    pub(crate) fn conferir(&self, nova: &Registro, assinada: &str, lida: &Nfe) -> Result<(), Erro> {
        if self.registro.offline {
            crate::nfce::conferir_a_correcao(self, nova, lida)
        } else {
            como_o_epec_registrou(&self.registro, &self.assinada, assinada)
        }
    }

    /// Poe a nota na pasta, no lugar da recusada.
    pub(crate) fn gravar(
        &self,
        notas: &NotasNfe,
        nova: &Registro,
        assinada: &str,
    ) -> Result<(), Erro> {
        if self.registro.offline {
            notas.guardar_pendente(nova, assinada)?;
        } else {
            notas.trocar_a_do_epec(nova, assinada)?;
        }
        Ok(())
    }
}

/// O que fazer com a nota em EPEC que a SEFAZ da UF recusou.
pub(super) fn como_corrigir(numero: &str, serie: &str, chave: &str) -> String {
    format!(
        "O EPEC desta nota ja esta registrado, entao ela segue em EPEC com a MESMA chave ({chave}): corrija o que a SEFAZ \
         apontou e emita o pedido de novo com o numero {numero} e a serie {serie}. O prazo e' de 7 dias da emissao; depois \
         dele, a SEFAZ bloqueia o EPEC do emitente"
    )
}

/// A nota que nao troca de numero (a off-line e a do EPEC), com ele inutilizado: corrigir nao adianta.
pub(super) fn segue_inutilizada(numero: &str, serie: &str, chave: &str) -> String {
    format!(
        "O numero {numero} da serie {serie} esta inutilizado, e esta nota (chave {chave}) nao sera autorizada com ele: fale com o \
         contador antes de emitir outra"
    )
}

/// A NF-e de antes e a corrigida dizem o mesmo no que o EPEC registrou? A data nao se confere aqui: ela ja vai fixada no pedido.
pub(super) fn como_o_epec_registrou(
    r: &Registro,
    antes: &str,
    corrigida: &str,
) -> Result<(), Erro> {
    let (a, n) = (campos_epec(antes)?, campos_epec(corrigida)?);
    let nota = format!("a NF-e {} (serie {})", r.numero, r.serie);
    if a.chave != n.chave {
        return Err(Erro::recusa(
            "chNFe",
            format!(
                "{nota} tem o EPEC da chave {}, e o emitente ou a UF de agora dariam outra: a correcao sai com a MESMA chave",
                a.chave
            ),
        ));
    }
    let destinatario = (&a.dest_tag, &a.dest_doc) == (&n.dest_tag, &n.dest_doc);
    let mudou = [
        ("ie", "a inscricao estadual do emitente", a.ie == n.ie),
        ("tp_nf", "o tipo (entrada ou saida)", a.tp_nf == n.tp_nf),
        (
            "dest.documento",
            "o documento do destinatario",
            destinatario,
        ),
        (
            "dest.ie",
            "a inscricao estadual do destinatario",
            a.dest_ie == n.dest_ie,
        ),
        ("dest.uf", "a UF do destinatario", a.dest_uf == n.dest_uf),
        ("itens", "o valor da nota", a.v_nf == n.v_nf),
        ("itens", "o valor do ICMS", a.v_icms == n.v_icms),
        ("itens", "o valor do ICMS-ST", a.v_st == n.v_st),
    ]
    .into_iter()
    .find(|(.., igual)| !igual);
    match mudou {
        None => Ok(()),
        Some((campo, o_que, _)) => Err(Erro::recusa(
            campo,
            format!(
                "{nota} esta em EPEC, e o pedido corrigido muda {o_que}, que o EPEC ja registrou: a SEFAZ a recusaria de novo \
                 (467, MOC 7.00, Anexo I, 2AB08-30). Se o erro esta nisso, fale com o contador"
            ),
        )),
    }
}

/// A nota recusada que o pedido corrige, pela numeracao dele. `None` = emissao comum: sem `numero`, ou com o numero que nao e'
/// de uma nota a corrigir.
fn a_corrigir(
    config: &Config,
    notas: &NotasNfe,
    pedido: &Map<String, Value>,
) -> Result<Option<Registro>, Erro> {
    let numero = numero_do_pedido(pedido);
    if numero == 0 {
        return Ok(None);
    }
    let serie = if ausente(pedido, "serie") {
        config.nfe.serie.clone()
    } else {
        serie_do_pedido(pedido.get("serie"))
    };
    let ambiente = ambiente_do_pedido(pedido.get("tp_amb"), config);
    let Some(Ocupante::Nota(chave, Situacao::Pendente | Situacao::Epec)) =
        notas.ocupante(ambiente, &serie, numero)?
    else {
        return Ok(None);
    };
    let r = notas.registro(&chave)?;
    Ok(r.corrigivel().then_some(r))
}

/// Poe no pedido o que a nota `r` ja fixou (codigo, data, contingencia) e devolve o XML dela, com o que ele diz.
fn fixar(
    notas: &NotasNfe,
    r: &Registro,
    pedido: &mut Map<String, Value>,
) -> Result<(String, Nfe), Erro> {
    let modelo = if r.offline { "NFC-e" } else { "NF-e" };
    let sem_xml = || {
        Erro::Conflito(format!(
            "a {modelo} {} da serie {} foi recusada, mas o XML dela nao esta na pasta de notas: sem ele nao ha como \
             corrigi-la com a mesma chave",
            r.numero, r.serie
        ))
    };
    let assinada = notas.ler_assinada(&r.chave)?.ok_or_else(sem_xml)?;
    let lida = rustnf::nfe::ler(assinada.as_bytes()).map_err(|_| sem_xml())?;
    let (Some(emissao), Some(entrada)) = (&lida.ide.emissao, &lida.ide.contingencia_em) else {
        return Err(sem_xml());
    };
    // CALADO-OK: o cNF que nao le vira a recusa que diz que o XML guardado nao serve
    let codigo: i64 = lida.ide.cnf.parse().map_err(|_| sem_xml())?;
    let emissao = json!(emissao.0.to_rfc3339());
    if !ausente(pedido, "emissao") && !mesma_data(pedido.get("emissao"), &emissao) {
        let norma = if r.offline {
            "Ajuste SINIEF 19/16, clausula 11, par. 1, III, a"
        } else {
            "o EPEC ja a registrou: rejeicao 467"
        };
        return Err(Erro::recusa(
            "dhEmi",
            format!(
                "a correcao da {modelo} recusada nao muda a data de emissao: tire o campo emissao do pedido ({norma})"
            ),
        ));
    }
    pedido.insert("serie".into(), json!(r.serie));
    pedido.insert("codigo".into(), json!(codigo));
    pedido.insert("emissao".into(), emissao);
    pedido.insert("tp_emis".into(), json!(if r.offline { 9 } else { 4 }));
    pedido.insert("dh_cont".into(), json!(entrada.0.to_rfc3339()));
    pedido.insert("x_just".into(), json!(lida.ide.contingencia_justificativa));
    Ok((assinada, lida))
}

/// O pedido e' a correcao de uma nota recusada? Entao poe nele o que a nota de antes fixou e a devolve. `None` = emissao comum.
pub(crate) fn preparar<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &mut Map<String, Value>,
) -> Result<Option<Corrigida>, Erro> {
    let Some(notas) = ctx.notas else {
        return Ok(None);
    };
    if a_corrigir(ctx.config, notas, pedido)?.is_none() {
        return Ok(None);
    }
    let vez = notas.vez_de_enviar()?;
    // lida de novo com a vez na mao: quem a segurava antes pode ter corrigido ou transmitido a nota
    let Some(registro) = a_corrigir(ctx.config, notas, pedido)? else {
        return Ok(None);
    };
    let (assinada, lida) = fixar(notas, &registro, pedido)?;
    Ok(Some(Corrigida {
        registro,
        assinada,
        lida: Box::new(lida),
        _vez: vez,
    }))
}

/// O [`preparar`] da conferencia sem rede da NF-e: a linha e o XML da nota em EPEC que o pedido corrige.
pub(super) fn para_conferir(
    config: &Config,
    notas: &NotasNfe,
    pedido: &mut Map<String, Value>,
) -> Result<Option<(Registro, String)>, Erro> {
    let r = a_corrigir(config, notas, pedido)?.filter(|r| !r.offline);
    r.map(|r| fixar(notas, &r, pedido).map(|(assinada, _)| (r, assinada)))
        .transpose()
}

/// Por que a nota `chave`, que a tela quer corrigir, nao se corrige agora.
pub(crate) fn por_que_nao<T: Transporte>(
    ctx: &Contexto<'_, T>,
    pedido: &Map<String, Value>,
    chave: &str,
) -> Result<Erro, Erro> {
    let notas = ctx.pasta()?;
    let r = notas.registro(chave)?;
    let modelo = if notas.modelo() == "65" {
        "NFC-e"
    } else {
        "NF-e"
    };
    let nota = format!("a {modelo} {} (serie {})", r.numero, r.serie);
    let (dela, agora) = (
        ambiente_de(&r.ambiente),
        ambiente_do_pedido(pedido.get("tp_amb"), ctx.config),
    );
    Ok(Erro::recusa(
        "chNFe",
        if dela != agora {
            format!(
                "{nota} e' de {}, e a configuracao esta em {}: volte ao ambiente dela para corrigi-la",
                nome_do_ambiente(dela),
                nome_do_ambiente(agora)
            )
        } else if r.corrigivel() {
            format!("o pedido nao e' o da correcao: {nota} tem de ir com o numero e a serie dela")
        } else {
            format!(
                "{nota} nao espera mais correcao (situacao {}): nada foi enviado",
                r.situacao.texto()
            )
        },
    ))
}

fn mesma_data(a: Option<&Value>, b: &Value) -> bool {
    let instante = |v: &Value| {
        v.as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t.trim()).ok())
    };
    a.and_then(instante).is_some_and(|x| instante(b) == Some(x))
}
