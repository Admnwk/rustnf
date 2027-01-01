// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Chave de idempotencia da emissao: o mesmo pedido repetido com a mesma chave nunca vira uma segunda nota.
//!
//! O caso que motiva: o servidor responde 504 (ou a conexao cai) e a emissao continua no ar; quem pediu repete e, sem a
//! chave, a repeticao reservava OUTRO numero e saia uma segunda nota. Com a chave (HTTP `Idempotency-Key`, o campo
//! `chave_idempotencia` do MCP, a opcao `--chave-idempotencia` da linha de comando):
//!
//! * a primeira chamada segura `<pasta de notas>/idempotencia/<sha256 da chave>.trava` durante toda a emissao; uma
//!   segunda com a mesma chave ao mesmo tempo, deste ou de outro processo, e' recusada na hora ("em andamento");
//! * logo que o numero e' da emissao (reservado, na NFS-e; gravado como pendente, na NF-e e na NFC-e) ele vai para
//!   `<sha256>.json`, antes de qualquer envio;
//! * a repeticao depois disso usa o que ficou gravado: a NFS-e sai com o MESMO numero de DPS (e a Sefin devolve a nota
//!   que ja existe); a NF-e e a NFC-e que ja estao na pasta sao recusadas nomeando a chave de acesso. A nota rejeitada
//!   sai da pasta e libera o numero: ai a repeticao emite de novo, como a primeira;
//! * quem prepara e quem emite com a mesma chave falam do mesmo pedido: a chave que ja enviou nota nao deixa outro a' espera, e
//!   a do pedido a' espera (ou confirmado) nao emite por fora dele;
//! * a mesma chave com outro tipo de documento ou outro corpo e' recusada: a chave e' de UM pedido.
//!
//! Sem chave, tudo como antes. O nome do arquivo e' o sha256 da chave: o texto da chave nunca vira caminho.

use std::fs::{File, TryLockError};
use std::future::Future;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::aguardando::Armazem;
use crate::atomico;
use crate::erro::Erro;
use crate::limites;
use crate::notas::trava::{self, Trava};
use crate::notas::Notas;

/// A pasta das chaves, dentro da pasta de notas.
const PASTA: &str = "idempotencia";
/// Maior chave aceita, em bytes (o mesmo teto usual do `Idempotency-Key`).
pub const TAMANHO_MAXIMO: usize = 255;
/// Teto de leitura do registro de uma chave.
const LIMITE_LEITURA: u64 = 64 * 1024;

/// O que fica gravado de uma chave.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    /// Versao do formato.
    pub versao: u32,
    /// O tipo do documento (o nome da acao: `emitir_nfse`, `emitir_nfe`...).
    pub tipo: String,
    /// sha256 (hex) do corpo do pedido.
    pub corpo: String,
    /// Serie do documento, quando o numero ja foi decidido.
    pub serie: Option<String>,
    /// Numero (DPS da NFS-e; nNF da NF-e e da NFC-e), quando ja decidido.
    pub numero: Option<u64>,
    /// Chave de acesso da NF-e / NFC-e gravada como pendente.
    pub chave: Option<String>,
    /// O pedido aguardando que esta chave criou (perfil `preparar`): a repeticao devolve o mesmo, nao cria outro.
    pub aguardando: Option<String>,
}

/// A chave de idempotencia tomada por uma emissao: segura a trava da chave ate' sair do escopo.
#[derive(Debug)]
pub struct Idempotencia {
    trava: Option<(PathBuf, File)>,
    raiz: PathBuf,
    caminho: PathBuf,
    registro: Registro,
    anterior: Option<Registro>,
}

tokio::task_local! {
    /// A chave que quem chamou segura enquanto o futuro de [`Idempotencia::valer_durante`] roda.
    static EM_CURSO: Anotador;
    /// O resumo da chave que criou o pedido a' espera que uma pessoa confirmou agora ([`com_a_chave_do_pedido`]).
    static DO_PEDIDO: String;
}

/// O que a emissao, de dentro do futuro, precisa para anotar o numero e saber o que a chamada anterior deixou.
#[derive(Debug, Clone)]
struct Anotador {
    caminho: PathBuf,
    registro: Registro,
    anterior: Option<Registro>,
}

/// A chave aceita: de 1 a 255 caracteres ASCII visiveis (sem espaco nem controle).
///
/// # Errors
///
/// [`Erro::Uso`] fora disso.
pub fn conferir_chave(chave: &str) -> Result<(), Erro> {
    if chave.is_empty()
        || chave.len() > TAMANHO_MAXIMO
        || !chave.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(Erro::Uso(format!(
            "a chave de idempotencia tem de ter de 1 a {TAMANHO_MAXIMO} caracteres ASCII visiveis (sem espaco)"
        )));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn resumo_do_corpo(corpo: &Value) -> Result<String, Erro> {
    let bytes = serde_json::to_vec(corpo).map_err(|_| Erro::Interno)?;
    Ok(hex(&Sha256::digest(&bytes)))
}

fn ler(caminho: &Path) -> Result<Option<Registro>, Erro> {
    use std::io::Read;
    let Some(f) = crate::disco::abrir_na_pasta(caminho).map_err(|_| ilegivel())? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    f.take(LIMITE_LEITURA + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ilegivel())?;
    if bytes.len() as u64 > LIMITE_LEITURA {
        return Err(ilegivel());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| ilegivel())
}

fn ilegivel() -> Erro {
    Erro::Entrada(
        "o registro desta chave de idempotencia esta ilegivel na pasta de notas (idempotencia/): confira as notas antes de emitir; \
         para emitir de novo use outra chave"
            .into(),
    )
}

fn gravar(caminho: &Path, r: &Registro) -> Result<(), Erro> {
    let texto = serde_json::to_string_pretty(r).map_err(|_| Erro::Interno)?;
    atomico::gravar(caminho, format!("{texto}\n").as_bytes()).map_err(|_| {
        Erro::Entrada(
            "nao foi possivel gravar a chave de idempotencia na pasta de notas: nada foi enviado"
                .into(),
        )
    })
}

impl Idempotencia {
    /// Toma a `chave` para o pedido `corpo` do documento `tipo`, na pasta de notas `raiz` (a mesma da trilha e dos pedidos
    /// aguardando). O `corpo` e' o pedido como chegou, antes de qualquer numero ser posto nele.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] para a chave fora do formato ou sem pasta de notas; [`Erro::Conflito`] quando outra chamada com a
    /// mesma chave esta no ar ou quando a chave ja foi usada com outro tipo ou outro corpo; [`Erro::Entrada`] para o
    /// registro ilegivel ou a pasta que nao grava.
    pub fn tomar(
        raiz: Option<&Path>,
        chave: &str,
        tipo: &str,
        corpo: &Value,
    ) -> Result<Self, Erro> {
        conferir_chave(chave)?;
        let Some(raiz) = raiz else {
            return Err(Erro::Uso(
                "a chave de idempotencia precisa da pasta de notas ([notas].pasta ou RUSTNF_NOTAS): sem ela nao ha onde guardar a chave"
                    .into(),
            ));
        };
        let nome = hex(&Sha256::digest(chave.as_bytes()));
        let pasta = raiz.join(PASTA);
        crate::disco::create_dir_all(&pasta).map_err(|_| {
            Erro::Entrada(
                "nao foi possivel criar a pasta das chaves de idempotencia na pasta de notas"
                    .into(),
            )
        })?;
        let caminho_trava = pasta.join(format!("{nome}.trava"));
        // aberta e travada sob a trava da pasta, onde o `Drop` a apaga: ninguem fica com o arquivo velho aberto enquanto
        // outro cria o novo no mesmo nome (o mesmo cuidado da reserva do numero de DPS)
        let arquivo = {
            let _pasta = Trava::obter(raiz)?;
            let arquivo = trava::abrir(&caminho_trava)?;
            match arquivo.try_lock() {
                Ok(()) => arquivo,
                Err(TryLockError::WouldBlock) => {
                    return Err(Erro::Conflito(
                        "outra emissao com esta chave de idempotencia esta em andamento: espere ela terminar e repita o pedido \
                         com a mesma chave para saber o resultado"
                            .into(),
                    ))
                }
                Err(TryLockError::Error(_)) => return Err(Erro::Interno),
            }
        };
        let mut i = Self {
            trava: Some((caminho_trava, arquivo)),
            raiz: raiz.to_path_buf(),
            caminho: pasta.join(format!("{nome}.json")),
            registro: Registro {
                versao: 1,
                tipo: tipo.to_string(),
                corpo: resumo_do_corpo(corpo)?,
                ..Registro::default()
            },
            anterior: None,
        };
        if let Some(antes) = ler(&i.caminho)? {
            if antes.tipo != i.registro.tipo || antes.corpo != i.registro.corpo {
                return Err(Erro::Conflito(
                    "esta chave de idempotencia ja foi usada com outro pedido: a chave e' de um pedido so'; para outro \
                     documento use outra chave"
                        .into(),
                ));
            }
            i.anterior = Some(antes);
        } else {
            gravar(&i.caminho, &i.registro)?;
        }
        Ok(i)
    }

    /// O que a chamada anterior com esta chave deixou gravado (`None` = primeira vez).
    #[must_use]
    pub fn anterior(&self) -> Option<&Registro> {
        self.anterior.as_ref()
    }

    /// Grava que esta chave criou o pedido aguardando `id` (perfil `preparar`): a repeticao devolve o mesmo pedido.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se nao gravar.
    pub fn anotar_aguardando(&self, id: &str) -> Result<(), Erro> {
        // o pedido tambem diz de que chave e': confirmado, a DPS dele nao toma o numero sem resposta de outra
        Armazem::abrir(&self.raiz).anotar_a_chave(id, &resumo_do_caminho(&self.caminho))?;
        let r = Registro {
            aguardando: Some(id.to_string()),
            ..self.registro.clone()
        };
        gravar(&self.caminho, &r)
    }

    /// Esta chave pode emitir agora? O pedido que ela deixou a' espera de uma pessoa (perfil `preparar`) ainda pode virar nota,
    /// ou ja virou: emitir daqui faria a segunda. So' o recusado e o vencido soltam a chave.
    ///
    /// # Errors
    ///
    /// [`Erro::Conflito`] dizendo qual e' o pedido; os de ler a pasta.
    pub fn conferir_para_emitir(&self) -> Result<(), Erro> {
        let Some(id) = self.anterior.as_ref().and_then(|a| a.aguardando.as_deref()) else {
            return Ok(());
        };
        if !Armazem::abrir(&self.raiz).ainda_vale(id, chrono::Utc::now())? {
            return Ok(());
        }
        Err(Erro::Conflito(format!(
            "esta chave de idempotencia e' do pedido {id}, que espera uma pessoa ou ja foi confirmado: veja-o na lista de pedidos em \
             vez de emitir de novo"
        )))
    }

    /// Esta chave pode deixar um pedido a' espera? A que ja enviou uma nota nao: confirmar o pedido faria a segunda. `na_pasta` =
    /// a NF-e ou a NFC-e desta chave de acesso ainda esta na pasta (a rejeitada sai dela, e solta a chave).
    ///
    /// # Errors
    ///
    /// [`Erro::Conflito`] dizendo qual documento saiu; os de `na_pasta`.
    pub fn conferir_para_preparar(
        &self,
        na_pasta: impl FnOnce(&str) -> Result<bool, Erro>,
    ) -> Result<(), Erro> {
        let Some(a) = &self.anterior else {
            return Ok(());
        };
        let qual = match (&a.chave, a.numero) {
            (Some(chave), _) if na_pasta(chave)? => format!("a nota de chave {chave}"),
            (None, Some(n)) if self.dps_na_pasta(a.serie.as_deref(), n)? => {
                format!("a DPS {}/{n}", a.serie.as_deref().unwrap_or("(sem serie)"))
            }
            _ => return Ok(()),
        };
        Err(Erro::Conflito(format!(
            "esta chave de idempotencia ja enviou {qual}: consulte-a em vez de pedir de novo"
        )))
    }

    /// A DPS que a chave anotou foi mesmo enviada? O numero se anota antes do envio, e fica na recusa da montagem: enviada e' a
    /// que esta na lista, ou anotada a' espera da resposta.
    fn dps_na_pasta(&self, serie: Option<&str>, numero: u64) -> Result<bool, Erro> {
        let Some(serie) = serie else { return Ok(false) };
        let nome = limites::nome_da_dps(serie, numero);
        let notas = Notas::abrir(&self.raiz)?;
        // antes da lista: a que sai daqui no meio ja entrou nela
        let sem_resposta = notas.sem_resposta()?;
        Ok(sem_resposta
            .iter()
            .any(|s| limites::nome_da_dps(&s.serie, s.numero) == nome)
            || notas.listar()?.iter().any(|r| {
                r.numero_dps
                    .trim()
                    .parse()
                    .is_ok_and(|n| limites::nome_da_dps(&r.serie, n) == nome)
            }))
    }

    /// A DPS que esta chamada manda DE NOVO, com o nome da conta do dia: a chave a anotou, ela foi enviada neste `ambiente` e o pedido
    /// sai na mesma `serie`, sem numero proprio ou com o mesmo. Repeti-la nao gasta o limite; outra DPS gasta.
    ///
    /// # Errors
    ///
    /// Os de ler a pasta.
    pub fn dps_que_se_repete(
        &self,
        serie: &str,
        numero: Option<u64>,
        ambiente: u8,
    ) -> Result<Option<String>, Erro> {
        let Some((s, n)) =
            (self.anterior.as_ref()).and_then(|a| Some((a.serie.as_deref()?, a.numero?)))
        else {
            return Ok(None);
        };
        let nome = limites::nome_da_dps(s, n);
        if nome != limites::nome_da_dps(serie, numero.unwrap_or(n)) {
            return Ok(None);
        }
        let notas = Notas::abrir(&self.raiz)?;
        if (notas.sem_resposta()?.iter())
            .any(|d| d.ambiente == ambiente && limites::nome_da_dps(&d.serie, d.numero) == nome)
        {
            return Ok(Some(nome));
        }
        for r in notas.listar()? {
            let e_ela = (r.numero_dps.trim().parse())
                .is_ok_and(|n| limites::nome_da_dps(&r.serie, n) == nome);
            if e_ela
                && notas
                    .ler_xml(&r.chave)?
                    .contains(&format!("<tpAmb>{ambiente}</tpAmb>"))
            {
                return Ok(Some(nome));
            }
        }
        Ok(None)
    }

    /// Roda a emissao com esta chave valendo para ela: o numero decidido la dentro e' gravado na chave antes do envio, e
    /// a repeticao reusa o que a chamada anterior gravou.
    pub async fn valer_durante<F: Future>(&self, trabalho: F) -> F::Output {
        let anotador = Anotador {
            caminho: self.caminho.clone(),
            registro: self.registro.clone(),
            anterior: self.anterior.clone(),
        };
        EM_CURSO.scope(anotador, trabalho).await
    }
}

impl Drop for Idempotencia {
    fn drop(&mut self) {
        let Some((caminho, arquivo)) = self.trava.take() else {
            return;
        };
        // como a reserva do numero: so' se apaga sob a trava da pasta, sem esperar por ela (ocupada, o arquivo vazio fica)
        let pasta = Trava::se_livre(&self.raiz);
        drop(arquivo);
        if pasta.is_some() {
            let _ = crate::disco::remove_file(caminho);
        }
    }
}

/// Roda `trabalho` com a `chave` de idempotencia (sem chave, roda como sempre): o atalho de quem emite uma vez so', como a
/// linha de comando.
///
/// # Errors
///
/// Os de [`Idempotencia::tomar`] e os do `trabalho`.
pub async fn com_chave<T, F: Future<Output = Result<T, Erro>>>(
    raiz: Option<&Path>,
    chave: Option<&str>,
    tipo: &str,
    corpo: &Value,
    trabalho: F,
) -> Result<T, Erro> {
    // na pilha, o futuro da emissao entrava duas vezes neste (com e sem chave) e estourava a pilha do `main` da linha de
    // comando no Windows (1 MiB): no heap ele entra uma vez so'
    let trabalho = Box::pin(trabalho);
    match chave {
        Some(k) => {
            let i = Idempotencia::tomar(raiz, k, tipo, corpo)?;
            i.conferir_para_emitir()?;
            i.valer_durante(trabalho).await
        }
        None => trabalho.await,
    }
}

/// O resumo (sha256) da chave em curso, como no nome do arquivo dela; `None` = emissao sem chave.
pub(crate) fn em_curso() -> Option<String> {
    EM_CURSO
        .try_with(|a| resumo_do_caminho(&a.caminho))
        .or_else(|_| DO_PEDIDO.try_with(Clone::clone))
        .ok()
        .filter(|r| !r.is_empty())
}

/// Roda `trabalho` (a confirmacao de um pedido a' espera) com a chave que criou o pedido: a DPS anotada sem resposta fica com o
/// dono dela. `resumo` vazio = o pedido nasceu sem chave.
pub(crate) async fn com_a_chave_do_pedido<F: Future>(resumo: String, trabalho: F) -> F::Output {
    DO_PEDIDO.scope(resumo, trabalho).await
}

/// O nome do arquivo da chave, sem a extensao: o sha256 dela.
fn resumo_do_caminho(caminho: &Path) -> String {
    // CALADO-OK: o arquivo da chave sempre tem nome (e' o resumo dela); vazio, valeria como emissao sem chave
    (caminho.file_stem()).map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// O que a chamada anterior com a chave em curso deixou (`None` sem chave ou na primeira vez).
pub(crate) fn anterior() -> Option<Registro> {
    EM_CURSO.try_with(|a| a.anterior.clone()).ok().flatten()
}

/// Grava na chave em curso o numero que a emissao acabou de tomar para si (e a chave de acesso, na NF-e e na NFC-e).
/// Sem chave em curso, nada a fazer.
///
/// # Errors
///
/// [`Erro::Entrada`] se nao gravar: quem chama NAO envia (a repeticao nao saberia qual numero saiu).
pub(crate) fn anotar(serie: &str, numero: u64, chave: Option<&str>) -> Result<(), Erro> {
    let Ok((caminho, mut r)) = EM_CURSO.try_with(|a| (a.caminho.clone(), a.registro.clone()))
    else {
        return Ok(());
    };
    r.serie = Some(serie.to_string());
    r.numero = Some(numero);
    r.chave = chave.map(str::to_string);
    gravar(&caminho, &r)
}

/// Tira da chave em curso o numero anotado: a nota foi REJEITADA e o numero voltou a ficar livre. Sem isso, a repeticao
/// com a mesma chave mandava o numero velho mesmo que outra emissao o tivesse tomado no meio, e a Sefin devolvia a nota
/// DELA. Sem o numero, a repeticao reserva o proximo livre (o mesmo, se ninguem o tomou). Sem chave em curso, nada.
///
/// # Errors
///
/// [`Erro::Entrada`] se nao gravar.
pub(crate) fn esquecer_numero() -> Result<(), Erro> {
    let Ok((caminho, mut r)) = EM_CURSO.try_with(|a| (a.caminho.clone(), a.registro.clone()))
    else {
        return Ok(());
    };
    r.serie = None;
    r.numero = None;
    r.chave = None;
    gravar(&caminho, &r)
}

#[cfg(test)]
#[path = "idempotencia_testes.rs"]
mod testes;
