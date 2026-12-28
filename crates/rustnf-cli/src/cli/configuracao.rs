// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os comandos `config`, `senha` e `notas`, e o carregamento da configuracao que os outros comandos usam.

use std::path::Path;

use rustnf_app::cofre::{chave_do_certificado, Cofre};
use rustnf_app::config::{caminho_do_arquivo, Efetiva};
use rustnf_app::notas::{
    frase_sem_ambiente, frase_sem_resposta, plural, quantas, selecionar_mes_em, EmTeste, Filtro,
    Notas, Por, Situacao, Totais, INDICE_ANTERIOR, INDICE_ILEGIVEL, LISTA_CSV,
};
use serde_json::json;

use super::comandos::{escrever_json, escrever_stdout};
use super::{certificado, resolver, AcaoConfig, AcaoNotas, AcaoSenha, ArgCofre, ArgGuardar};
use crate::erro::Erro;

/// Acha o arquivo, aplica o ambiente, confere os valores, troca o inicio da cobranca do IBS/CBS pelo configurado e poe
/// em uso a tabela da NCM baixada na pasta de notas, se for mais nova que a embutida (vale para o processo inteiro:
/// todo comando que monta ou calcula nota carrega a configuracao por aqui).
pub(super) fn carregar(explicito: Option<&Path>) -> Result<Efetiva, Erro> {
    let e = Efetiva::carregar(explicito)?;
    e.config.aplicar_calendario()?;
    usar_a_ncm_da_pasta(&e);
    Ok(e)
}

/// Poe em uso a tabela da NCM da pasta de notas, se for mais nova que a do programa; a que nao se le vira aviso.
pub(super) fn usar_a_ncm_da_pasta(e: &Efetiva) {
    if let Err(erro) = rustnf_app::ncm::carregar_da_pasta(&e.config.notas.pasta) {
        // a tabela de agora segue: a busca e o aviso da montagem dizem a data da tabela em uso
        eprintln!(
            "aviso: a tabela da NCM da pasta de notas ({}) nao foi lida ({}); segue a embutida no programa",
            rustnf_app::ncm::ARQUIVO,
            erro.codigo()
        );
    }
}

/// A pasta de notas, se a configuracao tiver uma.
pub(super) fn notas_da(e: &Efetiva) -> Result<Option<Notas>, Erro> {
    if e.config.notas.pasta.is_empty() {
        return Ok(None);
    }
    Ok(Some(Notas::abrir(&e.config.notas.pasta)?))
}

pub(super) fn config(acao: AcaoConfig, explicito: Option<&Path>) -> Result<(), Erro> {
    match acao {
        AcaoConfig::Mostrar { json } => mostrar(&carregar(explicito)?, json),
        AcaoConfig::Caminho => caminho(explicito),
    }
}

fn mostrar(e: &Efetiva, json: bool) -> Result<(), Erro> {
    if json {
        return escrever_json(&json!({
            "arquivo": e.arquivo.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "variaveis": e.variaveis,
            "config": serde_json::to_value(&e.config)?,
        }));
    }
    let mut texto = match &e.arquivo {
        Some(p) => format!("# arquivo: {}\n", p.to_string_lossy()),
        None => "# arquivo: nenhum (valores padrao)\n".to_string(),
    };
    if !e.variaveis.is_empty() {
        texto.push_str(&format!(
            "# variaveis de ambiente aplicadas: {}\n",
            e.variaveis.join(", ")
        ));
    }
    texto.push('\n');
    texto.push_str(&e.config.para_toml()?);
    escrever_stdout(texto.as_bytes())
}

fn caminho(explicito: Option<&Path>) -> Result<(), Erro> {
    let Some(p) = caminho_do_arquivo(explicito, &|n| std::env::var_os(n)) else {
        return Err(Erro::Uso(
            "nao foi possivel achar a pasta de configuracao do usuario (APPDATA, XDG_CONFIG_HOME ou HOME)"
                .into(),
        ));
    };
    if !p.is_file() {
        eprintln!("o arquivo ainda nao existe");
    }
    escrever_stdout(format!("{}\n", p.to_string_lossy()).as_bytes())
}

pub(super) fn senha(
    acao: AcaoSenha,
    explicito: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<(), Erro> {
    let e = carregar(explicito)?;
    match acao {
        AcaoSenha::Guardar(a) => guardar_senha(&a, &e, cofre),
        AcaoSenha::Apagar(a) => {
            cofre.apagar(&chave_do_item(&a, &e)?.0)?;
            eprintln!("senha apagada do cofre do sistema");
            Ok(())
        }
    }
}

/// A chave do item no cofre e o caminho do certificado, se houver.
fn chave_do_item(a: &ArgCofre, e: &Efetiva) -> Result<(String, Option<String>), Erro> {
    let pfx = resolver::pfx(e, a.pfx.as_deref()).ok();
    let chave = chave_do_certificado(&e.config.emitente, pfx.as_deref().unwrap_or(""))
        .ok_or_else(|| {
            Erro::Uso(
                "informe --pfx (ou [sefin].pfx) ou preencha [emitente].cnpj para identificar o certificado"
                    .into(),
            )
        })?;
    Ok((chave, pfx))
}

fn guardar_senha(a: &ArgGuardar, e: &Efetiva, cofre: &dyn Cofre) -> Result<(), Erro> {
    let (chave, pfx) = chave_do_item(&a.cofre, e)?;
    let senha = certificado::senha_explicita(&a.senha, false)?.ok_or_else(|| {
        Erro::Uso("informe a senha por --senha-env <VARIAVEL> ou --senha-stdin".into())
    })?;
    // so' guarda a senha que de fato abre o certificado
    if let Some(pfx) = pfx {
        certificado::conferir(&pfx, &senha)?;
    }
    cofre.guardar(&chave, &senha)?;
    eprintln!("senha guardada no cofre do sistema");
    Ok(())
}

/// A pasta de notas da configuracao; sem ela, erro de uso.
pub(super) fn notas_exigida(e: &Efetiva) -> Result<Notas, Erro> {
    notas_da(e)?.ok_or_else(|| {
        Erro::Uso(
            "sem pasta de notas: configure [notas].pasta no arquivo ou RUSTNF_NOTAS_PASTA".into(),
        )
    })
}

pub(super) fn notas(acao: AcaoNotas, explicito: Option<&Path>) -> Result<(), Erro> {
    let e = carregar(explicito)?;
    let notas = notas_exigida(&e)?;
    match acao {
        AcaoNotas::Numero { serie, proximo } => {
            let serie = serie
                .or_else(|| Some(e.config.emitente.serie.trim().to_string()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "1".into());
            if let Some(n) = proximo {
                notas.definir_proximo(&serie, n)?;
            }
            let n = notas.proximo_numero(&serie)?;
            escrever_stdout(format!("serie {serie}: proxima DPS {n}\n").as_bytes())
        }
        AcaoNotas::Exportar {
            mes,
            para,
            zip,
            por,
        } => match (para, zip) {
            (Some(pasta), None) => exportar_para_pasta(
                &notas,
                &mes,
                &pasta,
                por.map(Por::from),
                EmTeste::da_config(&e.config),
            ),
            (None, Some(arquivo)) => {
                let em_teste = EmTeste::da_config(&e.config);
                exportar_zip(
                    &notas,
                    &mes,
                    Path::new(&arquivo),
                    por.map(Por::from),
                    em_teste,
                )
            }
            // o clap exige exatamente uma das duas
            _ => Err(Erro::Interno),
        },
        AcaoNotas::Totais { mes, por, json } => {
            let por = por.map_or(Por::Competencia, Por::from);
            let selecao =
                selecionar_mes_em(notas.pasta(), &mes, por, EmTeste::da_config(&e.config))?;
            let v = selecao.totais_para_json();
            if json {
                return escrever_json(&v);
            }
            for aviso in selecao.avisos_dos_totais() {
                eprintln!("aviso: {aviso}");
            }
            escrever_stdout(texto_dos_totais(&v).as_bytes())
        }
        AcaoNotas::Reindexar => {
            let feito = notas.reindexar()?;
            if feito.indice_ilegivel {
                eprintln!(
                    "aviso: o indice que havia estava ilegivel (ficou guardado como {INDICE_ILEGIVEL}; a copia boa de antes, se havia, segue em {INDICE_ANTERIOR}). O XML nao diz se a nota foi cancelada: todas voltaram como autorizadas; confira a situacao na Sefin com `rustnf notas atualizar`"
                );
            }
            if feito.ignorados > 0 {
                eprintln!(
                    "aviso: {} de fora ({} uma NFS-e legivel, ou {} fora da pasta do mes)",
                    quantas(
                        feito.ignorados,
                        "arquivo .xml ficou",
                        "arquivos .xml ficaram"
                    ),
                    plural(feito.ignorados, "nao e'", "nao sao"),
                    plural(feito.ignorados, "esta", "estao")
                );
            }
            escrever_stdout(
                format!(
                    "indice refeito: {}, {}\n",
                    quantas(feito.notas, "nota", "notas"),
                    quantas(feito.canceladas, "cancelada", "canceladas")
                )
                .as_bytes(),
            )
        }
        // `atualizar` fala com a Sefin: `executar_com` o desvia antes de chegar aqui
        AcaoNotas::Atualizar(_) => Err(Erro::Interno),
        AcaoNotas::Listar {
            json,
            csv,
            de,
            ate,
            situacao,
            busca,
        } => {
            let filtro = Filtro::novo(
                de.as_deref(),
                ate.as_deref(),
                situacao.map(Situacao::from),
                busca.as_deref().unwrap_or(""),
            )?;
            let lista = filtro.aplicar(notas.listar()?);
            for s in notas.sem_resposta()? {
                eprintln!(
                    "aviso: a {} ficou sem resposta da Sefin e pode ter sido emitida: confira com `rustnf notas atualizar`",
                    s.frase()
                );
            }
            if json {
                return escrever_json(&serde_json::to_value(&lista)?);
            }
            if csv {
                return escrever_stdout(rustnf_app::notas::csv(&lista).as_bytes());
            }
            if lista.is_empty() {
                eprintln!("nenhuma nota na pasta");
            }
            for r in &lista {
                let data = r.emissao.get(..10).unwrap_or(&r.emissao);
                let linha = format!(
                    "{data}\tnfse {}\tserie {}\t{}\t{}\t{}\t{}\n",
                    r.numero,
                    r.serie,
                    r.valor_servico,
                    r.situacao.texto(),
                    r.tomador_nome,
                    r.chave
                );
                escrever_stdout(linha.as_bytes())?;
            }
            Ok(())
        }
    }
}

/// `notas exportar --para`: copia os XML das NFS-e do mes e a lista para uma pasta.
fn exportar_para_pasta(
    notas: &Notas,
    mes: &str,
    pasta: &str,
    por: Option<Por>,
    em_teste: EmTeste,
) -> Result<(), Erro> {
    let por = por.unwrap_or(Por::Emissao);
    let mut do_mes = notas.do_mes(mes, por)?;
    // o ambiente se le uma vez por nota: a conta e o aviso saem da mesma leitura
    let (mut sem_ambiente, mut de_teste) = (0, 0);
    do_mes.registros.retain(|r| {
        let ambiente = notas.ambiente_de_teste(r);
        sem_ambiente += usize::from(ambiente.is_none());
        // como no pacote do mes: a nota de teste nao vai para o contador
        let fora = ambiente == Some(true) && !em_teste.nfse;
        de_teste += usize::from(fora);
        !fora
    });
    avisar_as_de_teste(de_teste);
    if let Some(aviso) = frase_sem_resposta(notas.sem_resposta_do_mes(mes, por, em_teste.nfse)) {
        eprintln!("aviso: {aviso}");
    }
    if let Some(aviso) = frase_sem_ambiente(sem_ambiente) {
        eprintln!("aviso: {aviso}");
    }
    if do_mes.registros.is_empty() {
        eprintln!("nenhuma nota nesse mes: nada foi copiado");
        return Ok(());
    }
    let feito = notas.exportar(&do_mes.registros, Path::new(pasta))?;
    for chave in &feito.sem_xml {
        eprintln!("aviso: a nota {chave} esta na lista, mas o XML dela nao esta na pasta de notas");
    }
    avisar_emissao(do_mes.por_emissao);
    escrever_stdout(
        format!(
            "{} na lista ({LISTA_CSV}), {}
Data do mês: {}
{}
",
            quantas(do_mes.registros.len(), "nota", "notas"),
            quantas(feito.copiadas, "XML copiado", "XML copiados"),
            por.frase(),
            Totais::da_nfse(&do_mes.registros).frase()
        )
        .as_bytes(),
    )
}

/// Quantas notas de teste do mes ficaram fora da exportacao.
pub(super) fn avisar_as_de_teste(quantas_de_teste: usize) {
    if quantas_de_teste > 0 {
        eprintln!(
            "aviso: {} de homologacao (sem valor fiscal) fora da exportacao",
            quantas(quantas_de_teste, "nota", "notas")
        );
    }
}

/// `notas exportar --zip`: grava o pacote do mes (NFS-e, NF-e e NFC-e) num arquivo `.zip`.
fn exportar_zip(
    notas: &Notas,
    mes: &str,
    arquivo: &Path,
    por: Option<Por>,
    em_teste: EmTeste,
) -> Result<(), Erro> {
    let por = por.unwrap_or(Por::Competencia);
    let selecao = selecionar_mes_em(notas.pasta(), mes, por, em_teste)?;
    let Some(resumo) = selecao.gravar_zip(notas.pasta(), arquivo)? else {
        if selecao.homologacao > 0 {
            eprintln!(
                "nenhuma nota de produção nesse mês ({} de homologação ficaram fora): nenhum arquivo foi criado",
                quantas(selecao.homologacao, "nota", "notas")
            );
        } else {
            eprintln!("nenhuma nota nesse mês: nenhum arquivo foi criado");
        }
        for aviso in selecao.avisos_da_conta() {
            eprintln!("aviso: {aviso}");
        }
        return Ok(());
    };
    for chave in &resumo.sem_xml {
        eprintln!("aviso: a nota {chave} está na lista, mas o XML dela não está na pasta de notas");
    }
    avisar_emissao(resumo.por_emissao);
    // homologacao fora e NFS-e cancelada sem o evento: os mesmos avisos do LEIA-ME.txt
    for aviso in selecao.avisos_da_selecao() {
        eprintln!("aviso: {}", aviso.replace("\r\n", "\n"));
    }
    escrever_stdout(
        format!(
            "pacote gravado em {}: {} ({})
Data do mês: {}
{}
",
            arquivo.to_string_lossy(),
            resumo.frase_dos_modelos(),
            quantas(resumo.arquivos, "arquivo", "arquivos"),
            por.frase(),
            resumo.totais.frase()
        )
        .as_bytes(),
    )
}

/// O texto de `notas totais`: o mes, a data que valeu, uma linha por modelo que tem nota e o total.
fn texto_dos_totais(v: &serde_json::Value) -> String {
    let frase = |chave: &str| v[chave]["frase"].as_str().unwrap_or("").to_string();
    let mut t = format!(
        "mês {}\nData do mês: {}\n",
        v["mes"].as_str().unwrap_or(""),
        v["data_do_mes"].as_str().unwrap_or("")
    );
    let mut modelos = 0;
    for (chave, rotulo) in [
        ("nfse", "notas de serviço"),
        ("nfe", "NF-e"),
        ("nfce", "NFC-e"),
    ] {
        if v[chave]["notas"].as_u64().unwrap_or(0) > 0 {
            modelos += 1;
            t.push_str(&format!("{rotulo}: {}\n", frase(chave)));
        }
    }
    if modelos == 0 {
        t.push_str("nenhuma nota nesse mês\n");
    } else if modelos > 1 {
        t.push_str(&format!("total: {}\n", frase("total")));
    }
    t
}

fn avisar_emissao(n: usize) {
    if n > 0 {
        eprintln!(
            "aviso: {} sem o XML na pasta entraram pela data de emissão, porque a competência não pôde ser lida",
            quantas(n, "nota de serviço", "notas de serviço")
        );
    }
}
