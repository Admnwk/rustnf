// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As vendas pagas no Stripe que nao viraram nota sozinhas: ficam para a pessoa emitir pela tela.
//!
//! Uma por sessao, em `<pasta de notas>/stripe/pendencias/<chave>.json`, gravada de forma atomica: o mesmo pagamento
//! avisado de novo troca a pendencia, nunca duplica. A pendencia leva a chave (`stripe-<id da sessao>`, para achar a
//! venda no painel do Stripe), o instante, o valor pago e os motivos, que nunca trazem o documento inteiro. Resolvida
//! (a nota saiu num aviso seguinte), sai da pasta; a pessoa que resolveu por fora (emitiu a nota pela tela, ou a venda
//! nao pede nota) a tira com [`resolver`], que deixa no registro quem foi.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use chrono::Utc;

use super::nfse::PREFIXO_CHAVE;
use crate::agente::Quem;
use crate::atomico;
use crate::erro::Erro;
use crate::trilha::{Desfecho, Trilha};

/// A pasta das pendencias dentro da pasta de notas.
pub const PASTA: [&str; 2] = ["stripe", "pendencias"];

/// Uma venda paga que ficou para a pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pendencia {
    /// `stripe-<id da sessao>`.
    pub chave: String,
    /// Quando o aviso chegou, UTC, RFC 3339.
    pub quando: String,
    /// O valor pago em reais (`"150.00"`), quando a sessao diz.
    pub valor: Option<String>,
    /// Por que a nota nao saiu sozinha.
    pub motivos: Vec<String>,
}

fn pasta_das(pasta: &Path) -> PathBuf {
    PASTA
        .iter()
        .fold(pasta.to_path_buf(), |p, parte| p.join(parte))
}

/// O arquivo da pendencia, so' para chave na forma `stripe-<id>` (letras, digitos e `_`): nunca vira outro caminho.
fn arquivo(pasta: &Path, chave: &str) -> io::Result<PathBuf> {
    let forma = chave.strip_prefix(PREFIXO_CHAVE).is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 200
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    if forma {
        Ok(pasta_das(pasta).join(format!("{chave}.json")))
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "chave de pendencia fora da forma stripe-<id>",
        ))
    }
}

/// Grava (ou troca) a pendencia da sessao.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de gravar.
pub fn gravar(pasta: &Path, p: &Pendencia) -> io::Result<()> {
    let destino = arquivo(pasta, &p.chave)?;
    let bytes = serde_json::to_vec_pretty(p).map_err(io::Error::other)?;
    atomico::gravar(&destino, &bytes)
}

/// Tira a pendencia da sessao (a nota saiu). Devolve se havia.
///
/// # Errors
///
/// A chave fora da forma `stripe-<id>`, ou o erro de apagar.
pub fn apagar(pasta: &Path, chave: &str) -> io::Result<bool> {
    let alvo = arquivo(pasta, chave)?;
    match crate::disco::remove_file(&alvo) {
        Ok(()) => Ok(true),
        // a pasta que sumiu tambem responde "nao existe", e a pendencia segue nela
        Err(e) if e.kind() == io::ErrorKind::NotFound && !crate::disco::ha(&alvo)? => Ok(false),
        Err(e) => Err(e),
    }
}

/// As pendencias, da mais antiga para a mais nova.
///
/// # Errors
///
/// O erro de ler a pasta ou um arquivo que nao e' uma pendencia (nunca e' pulado nem apagado).
pub fn listar(pasta: &Path) -> io::Result<Vec<Pendencia>> {
    let dir = pasta_das(pasta);
    let Some(entradas) = crate::disco::se_ha(&dir, |d| crate::disco::read_dir(d))? else {
        return Ok(Vec::new());
    };
    let mut lista = Vec::new();
    for entrada in entradas {
        let caminho = entrada?.path();
        if caminho.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&caminho)?;
        let p: Pendencia = serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        lista.push(p);
    }
    lista.sort_by(|a, b| a.quando.cmp(&b.quando).then_with(|| a.chave.cmp(&b.chave)));
    Ok(lista)
}

/// A pessoa resolveu a venda por fora: tira a pendencia da pasta, com a linha no registro (quem, qual venda) ANTES de
/// apagar, como toda decisao. Devolve se havia; a que nao existe nao muda nada nem vai ao registro.
///
/// # Errors
///
/// [`Erro::Entrada`] com a chave fora da forma `stripe-<id>`; [`Erro::Interno`] se o registro ou a pasta nao
/// responderem (sem a linha no registro, a pendencia fica).
pub fn resolver(pasta: &Path, chave: &str, quem: &Quem) -> Result<bool, Erro> {
    let destino = arquivo(pasta, chave).map_err(|_| {
        Erro::Entrada(
            "a pendencia se identifica pela chave stripe-<id da sessao do Checkout>, como a lista mostra".into(),
        )
    })?;
    if !crate::disco::ha(&destino).map_err(|_| Erro::Interno)? {
        return Ok(false);
    }
    let trilha = Trilha::abrir(pasta);
    let linha = quem.linha("resolver_pendencia_stripe").com_alvo(chave);
    trilha.registrar(&linha)?;
    // dois "Ja resolvi" ao mesmo tempo passam os dois pela conferencia acima e registram o pedido (os dois pediram);
    // so' quem apagou fica com o desfecho "ok", o outro com o de recusado: a venda resolvida uma vez so' no registro
    let apagou = apagar(pasta, chave).map_err(|_| Erro::Interno)?;
    let desfecho = if apagou {
        linha.desfecho(Utc::now(), Desfecho::Ok, None)
    } else {
        linha.desfecho(Utc::now(), Desfecho::Recusado, Some("ja_resolvida"))
    };
    // CALADO-OK: o desfecho que nao grava nao desfaz nada; a linha do pedido ja esta no registro
    let _ = trilha.registrar(&desfecho);
    Ok(apagou)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::disco::falha::{desligar, ligar, Defeito};
    use crate::testes_comuns::PastaTemporaria;

    #[test]
    fn a_pasta_que_some_nao_diz_que_a_venda_ja_foi_resolvida() {
        let p = PastaTemporaria::nova("stripe-sumiu");
        let venda = Pendencia {
            chave: "stripe-cs_test_1".into(),
            quando: "2026-10-03T12:00:00Z".into(),
            valor: None,
            motivos: vec!["ensaio".into()],
        };
        gravar(p.caminho(), &venda).unwrap();
        for defeito in [Defeito::Sumiu, Defeito::Piscou] {
            ligar(defeito, 1);
            let apagou = apagar(p.caminho(), &venda.chave);
            let lista = listar(p.caminho());
            assert!(desligar().is_some());
            assert!(apagou.is_err(), "{defeito:?}: {apagou:?}");
            assert!(lista.is_err() || lista.unwrap().len() == 1);
        }
        assert!(apagar(p.caminho(), &venda.chave).unwrap());
        assert!(!apagar(p.caminho(), &venda.chave).unwrap());
    }
}
