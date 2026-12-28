// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A execucao de `rustnf recebidas ...`: ler a entrada, chamar `rustnf_app::recebidas`, escrever a saida e devolver o codigo
//! de saida. Nenhuma regra fiscal mora aqui.

use std::path::Path;

use rustnf_app::cofre::Cofre;
use rustnf_app::config::Emitente;
use rustnf_app::notas::recebidas::{csv, Papel, Recebida, SituacaoRecebida};
use rustnf_app::notas::Notas;
use rustnf_app::recebidas::{self, Detalhe, FiltroRecebidas, Sincronizada};
use serde_json::Value;

use super::comandos::{escrever_json, escrever_stdout, gravar_pdf};
use super::{
    configuracao, resolver, AcaoNfseRecebidas, ArgDanfseNfse, ArgListarNfse, ArgMostrarNfse,
    ArgSincronizarNfse, PapelArg, SituacaoNfseArg,
};
use crate::emissao::Emissor;
use crate::erro::Erro;

impl From<PapelArg> for Papel {
    fn from(p: PapelArg) -> Self {
        match p {
            PapelArg::Emitente => Self::Emitente,
            PapelArg::Tomador => Self::Tomador,
            PapelArg::Intermediario => Self::Intermediario,
        }
    }
}

impl From<SituacaoNfseArg> for SituacaoRecebida {
    fn from(s: SituacaoNfseArg) -> Self {
        match s {
            SituacaoNfseArg::Autorizada => Self::Autorizada,
            SituacaoNfseArg::Cancelada => Self::Cancelada,
            SituacaoNfseArg::Substituida => Self::Substituida,
        }
    }
}

/// Executa `rustnf recebidas <acao>`. So' o `sincronizar` abre o certificado e fala com o ADN; o resto le a pasta.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) async fn executar(
    acao: AcaoNfseRecebidas,
    config: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let notas = configuracao::notas_exigida(&efetiva)?;
    match acao {
        AcaoNfseRecebidas::Sincronizar(a) => {
            let emissor = resolver::emissor(&efetiva, cofre, &a.sefin, false)?;
            sincronizar_com(emissor.as_ref(), &a, &notas, &efetiva.config.emitente).await
        }
        AcaoNfseRecebidas::Listar(a) => listar(&a, &notas),
        AcaoNfseRecebidas::Mostrar(a) => mostrar(&a, &notas),
        AcaoNfseRecebidas::Cursor { json } => cursor(json, &notas),
        AcaoNfseRecebidas::Danfse(a) => danfse(&a, &notas, efetiva.config.danfse.canhoto),
    }
}

/// `rustnf recebidas sincronizar` com o emissor, a pasta de notas e o `[emitente]` ja prontos (os testes passam um cliente de
/// transporte de teste). Imprime o resultado e devolve o erro dele, se houver: o resultado completo sai no stdout mesmo
/// quando a saida e' 3 ou 4.
///
/// # Errors
///
/// Os de [`recebidas::sincronizar`]; o desfecho que nao e' sucesso vira o erro com o codigo de saida certo, depois de
/// impresso.
pub async fn sincronizar_com(
    emissor: &dyn Emissor,
    a: &ArgSincronizarNfse,
    notas: &Notas,
    emitente: &Emitente,
) -> Result<(), Erro> {
    let s =
        recebidas::sincronizar_desde(emissor, notas, emitente, a.lotes, a.desde.as_deref()).await?;
    for aviso in &s.avisos {
        eprintln!("aviso: {aviso}");
    }
    if a.json {
        escrever_json(&s.para_json())?;
    } else {
        escrever_stdout(texto_da_sincronizacao(&s).as_bytes())?;
    }
    s.erro().map_or(Ok(()), Err)
}

fn texto_da_sincronizacao(s: &Sincronizada) -> String {
    let mut t = s
        .comeco
        .as_ref()
        .map_or_else(String::new, |c| format!("{c}\n"));
    t.push_str(&format!("{}\n", s.frase));
    if s.tipos.total() > 0 {
        t.push_str(&format!(
            "documentos novos: {} (notas: {}, eventos: {}, de outro tipo: {}, que nao abriram: {})\n",
            s.tipos.total(),
            s.tipos.notas,
            s.tipos.eventos,
            s.tipos.outros,
            s.tipos.crus
        ));
    }
    if s.tipos.notas > 0 {
        t.push_str(&format!(
            "nas notas novas voce aparece como: emitente {}, tomador {}, intermediario {}, outro {}\n",
            s.papeis.emitente, s.papeis.tomador, s.papeis.intermediario, s.papeis.outro
        ));
    }
    if !s.crus.is_empty() {
        t.push_str("os documentos que nao abriram ficaram guardados em recebidas/outros\n");
    }
    t
}

fn listar(a: &ArgListarNfse, notas: &Notas) -> Result<(), Erro> {
    let lista = recebidas::listar(
        notas,
        &FiltroRecebidas {
            papel: a.papel.map(Papel::from),
            situacao: a.situacao.map(SituacaoRecebida::from),
            de: a.de.clone(),
            ate: a.ate.clone(),
            busca: a.busca.clone().unwrap_or_default(),
        },
    )?;
    if a.json {
        return escrever_json(&serde_json::to_value(&lista)?);
    }
    if a.csv {
        return escrever_stdout(csv(&lista).as_bytes());
    }
    if lista.is_empty() {
        eprintln!("nenhuma NFS-e recebida na pasta");
    }
    for r in &lista {
        escrever_stdout(linha_da_recebida(r).as_bytes())?;
    }
    Ok(())
}

fn linha_da_recebida(r: &Recebida) -> String {
    let data = r.emissao.get(..10).unwrap_or(&r.emissao);
    format!(
        "{data}\t{}\t{}\t{}\t{} ({})\t{}\n",
        r.papel.texto(),
        r.situacao.texto(),
        r.valor,
        r.emitente_nome,
        r.emitente,
        r.chave
    )
}

fn mostrar(a: &ArgMostrarNfse, notas: &Notas) -> Result<(), Erro> {
    let d = recebidas::mostrar(notas, &a.chave)?;
    if a.json {
        return escrever_json(&d.para_json());
    }
    escrever_stdout(texto_do_detalhe(&d).as_bytes())
}

fn texto_do_detalhe(d: &Detalhe) -> String {
    let r = &d.recebida;
    let mut t = format!(
        "NFS-e {} de {} ({})\nchave: {}\nsituacao: {}\npapel: {}\nvalor do servico: {}\ncompetencia: {}\nprocessada em: {}\nmunicipio: {}\ntomador: {} ({})\n",
        r.numero,
        r.emitente_nome,
        r.emitente,
        r.chave,
        r.situacao.em_palavras(),
        r.papel.em_palavras(),
        r.valor,
        r.competencia,
        r.emissao,
        r.municipio,
        r.tomador_nome,
        r.tomador
    );
    for e in &r.eventos {
        t.push_str(&format!(
            "evento: {} {} (sequencia {}, NSU {})\n",
            e.codigo,
            e.descricao(),
            e.sequencia,
            e.nsu
        ));
    }
    if d.emitida_pelo_programa {
        t.push_str("esta nota consta tambem da pasta de notas emitidas\n");
    }
    t.push_str(&format!("arquivo: {}\n", d.arquivo.to_string_lossy()));
    t
}

fn cursor(json: bool, notas: &Notas) -> Result<(), Erro> {
    let v = recebidas::cursor(notas)?;
    if json {
        return escrever_json(&v);
    }
    escrever_stdout(texto_do_cursor(&v).as_bytes())
}

fn texto_do_cursor(v: &Value) -> String {
    let lista = v["cursores"].as_array().map_or(&[][..], Vec::as_slice);
    if lista.is_empty() {
        return "nenhuma consulta feita ainda: use `rustnf recebidas sincronizar`\n".into();
    }
    let mut t = String::new();
    for c in lista {
        let texto = |campo: &str| c[campo].as_str().unwrap_or("-").to_string();
        t.push_str(&format!(
            "titular: {} ({})\nultimo NSU baixado: {}\npode consultar de novo depois de: {}\nfaixas de NSU a buscar: {}\n",
            texto("documento"),
            texto("ambiente"),
            texto("ult_nsu"),
            texto("espera_ate"),
            c["lacunas"].as_array().map_or(0, Vec::len),
        ));
    }
    t.push_str(&format!(
        "eventos que esperam a nota deles: {}\n",
        v["eventos_sem_nota"]
    ));
    t
}

fn danfse(a: &ArgDanfseNfse, notas: &Notas, canhoto: bool) -> Result<(), Erro> {
    let pdf = recebidas::danfse(notas, &a.chave, canhoto && !a.sem_canhoto)?;
    match &a.saida {
        Some(saida) => gravar_pdf(saida, &pdf),
        None => {
            let caminho = recebidas::guardar_danfse(notas, &a.chave, &pdf)?;
            eprintln!("DANFSe gravado: {} bytes", pdf.len());
            escrever_stdout(format!("{}\n", caminho.to_string_lossy()).as_bytes())
        }
    }
}
