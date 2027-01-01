// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A execucao de `rustnf nfe ...`: ler a entrada, chamar `rustnf_app::nfe`, escrever a saida e devolver o codigo de saida.
//! Nenhuma regra fiscal mora aqui.

use std::path::Path;
use std::time::Duration;

use rustnf::nfe::sefaz::{inutilizacao, Transporte};
use rustnf::nfe::vigencias::Ambiente;
use rustnf_app::agente::Acao;
use rustnf_app::cadastros::referencias;
use rustnf_app::cofre::Cofre;
use rustnf_app::config::Efetiva;
use rustnf_app::idempotencia;
use rustnf_app::nfe::{self, Contexto};
use rustnf_app::notas::nfe::{
    ambiente_de, csv, faixas, Filtro, NotasNfe, Registro, Situacao, INDICE_ANTERIOR,
    INDICE_ILEGIVEL, LISTA_CSV,
};
use rustnf_app::notas::{plural, quantas, Totais};
use serde_json::{json, Value};

use super::comandos::{escrever_json, escrever_stdout};
use super::{
    configuracao, resolver, AcaoNfe, AcaoNotasNfe, ArgConferirNfe, ArgDanfeNfe, ArgExplicarNfe,
    ArgNcmNfe, ArgPedidoNfe, SituacaoNfe,
};
use crate::entrada;
use crate::erro::Erro;

impl From<SituacaoNfe> for Situacao {
    fn from(s: SituacaoNfe) -> Self {
        match s {
            SituacaoNfe::Autorizada => Self::Autorizada,
            SituacaoNfe::Denegada => Self::Denegada,
            SituacaoNfe::Cancelada => Self::Cancelada,
            SituacaoNfe::Pendente => Self::Pendente,
            SituacaoNfe::Inutilizada => Self::Inutilizada,
            SituacaoNfe::Epec => Self::Epec,
        }
    }
}

/// A pasta de notas da NF-e, se a configuracao tiver `[notas].pasta`.
pub(super) fn notas_da(e: &Efetiva) -> Result<Option<NotasNfe>, Erro> {
    if e.config.notas.pasta.is_empty() {
        return Ok(None);
    }
    Ok(Some(NotasNfe::abrir(&e.config.notas.pasta)?))
}

pub(super) fn notas_exigida(e: &Efetiva) -> Result<NotasNfe, Erro> {
    notas_da(e)?.ok_or_else(|| {
        Erro::Uso(
            "sem pasta de notas: configure [notas].pasta no arquivo ou RUSTNF_NOTAS_PASTA".into(),
        )
    })
}

/// Executa `rustnf nfe <acao>`. As que usam a SEFAZ abrem o certificado (mesmo `[sefin].pfx` e mesma senha da NFS-e) e
/// montam o cliente real; as outras so' leem a configuracao e a pasta de notas.
///
/// # Errors
///
/// Qualquer [`Erro`]; o codigo de saida sai de [`Erro::codigo_saida`].
pub(super) async fn executar(
    acao: AcaoNfe,
    config: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<(), Erro> {
    if let AcaoNfe::Ncm(a) = &acao {
        if a.atualizar {
            return atualizar_ncm(a.json, config).await;
        }
    }
    if acao.cert().is_none() {
        return localmente(acao, config);
    }
    let efetiva = configuracao::carregar(config)?;
    let (efetiva, certificado) = {
        let cert = acao.cert().ok_or(Erro::Interno)?;
        let mut efetiva = efetiva;
        if let Some(a) = cert.ambiente {
            efetiva.config.nfe.ambiente = a.texto().into();
        }
        // a UF e o resto da configuracao se conferem antes de abrir o certificado
        nfe::config_sefaz(&efetiva.config)?;
        let pfx = resolver::pfx(&efetiva, cert.pfx.as_deref())?;
        let senha = resolver::senha(&efetiva, cofre, &cert.senha, &pfx, acao.pedido_do_stdin())?;
        let certificado = super::certificado::abrir(&pfx, &senha)?;
        (efetiva, certificado)
    };
    let cliente = nfe::cliente_real(&certificado, &efetiva.config)?;
    let notas = notas_da(&efetiva)?;
    let ctx = Contexto::novo(&cliente, &certificado, &efetiva.config, notas.as_ref());
    nfe_com(&ctx, acao).await
}

fn localmente(acao: AcaoNfe, config: Option<&Path>) -> Result<(), Erro> {
    match acao {
        AcaoNfe::Montar(a) => montar(&a, config),
        AcaoNfe::Conferir(a) => conferir(&a, config),
        AcaoNfe::Explicar(a) => explicar(&a),
        AcaoNfe::Ncm(a) => ncm(&a, config),
        AcaoNfe::Danfe(a) => danfe(&a, config),
        AcaoNfe::Notas { acao } => notas(acao, config),
        AcaoNfe::Pendentes(a) => listar_pendentes(a.json, config),
        AcaoNfe::Recebidas { acao } => super::nfe_recebidas::localmente(acao, config),
        _ => Err(Erro::Interno),
    }
}

/// As acoes que usam a SEFAZ, com o contexto ja montado (os testes passam um cliente de transporte de teste).
///
/// # Errors
///
/// Os de `rustnf_app::nfe`; o resultado da SEFAZ que nao e' sucesso vira o erro com o codigo de saida certo, depois de
/// impresso.
pub async fn nfe_com<T: Transporte>(ctx: &Contexto<'_, T>, acao: AcaoNfe) -> Result<(), Erro> {
    match acao {
        AcaoNfe::Emitir(a) => {
            let mut pedido = ler_pedido(&a.pedido)?;
            let usados =
                referencias::resolver_nfe(&mut pedido, referencias::pasta_de(ctx.config), 55)?;
            let corpo = pedido.clone();
            let e = idempotencia::com_chave(
                referencias::pasta_de(ctx.config),
                a.chave_idempotencia.as_deref(),
                Acao::EmitirNfe.nome(),
                &corpo,
                nfe::emitir(ctx, pedido, !a.ignorar_desconhecidos),
            )
            .await?;
            let mut v = e.para_json();
            usados.acrescentar_a(&mut v);
            concluir(&v, a.json, e.erro())
        }
        AcaoNfe::Epec(a) => {
            let mut pedido = ler_pedido(&a.emitir.pedido)?;
            let usados =
                referencias::resolver_nfe(&mut pedido, referencias::pasta_de(ctx.config), 55)?;
            let do_pedido = nfe::separar_substitui(&mut pedido)?;
            let substitui = a.substitui.or(do_pedido);
            let corpo = pedido.clone();
            let r = idempotencia::com_chave(
                referencias::pasta_de(ctx.config),
                a.emitir.chave_idempotencia.as_deref(),
                Acao::EpecNfe.nome(),
                &corpo,
                nfe::epec_substituindo(
                    ctx,
                    pedido,
                    !a.emitir.ignorar_desconhecidos,
                    substitui.as_deref(),
                ),
            )
            .await?;
            let mut v = r.para_json();
            usados.acrescentar_a(&mut v);
            concluir(&v, a.emitir.json, r.erro())
        }
        AcaoNfe::Consultar(a) => {
            let c = nfe::consultar(ctx, &a.chave).await?;
            concluir(&c.para_json(), a.json, c.erro())
        }
        AcaoNfe::Cancelar(a) => {
            let r = nfe::cancelar(ctx, &a.chave, &a.justificativa, a.protocolo.as_deref()).await?;
            concluir(&r.para_json(), a.json, r.erro())
        }
        AcaoNfe::Corrigir(a) => {
            let r = nfe::corrigir(ctx, &a.chave, &a.texto, a.sequencia).await?;
            concluir(&r.para_json(), a.json, r.erro())
        }
        AcaoNfe::Inutilizar(a) => {
            let r =
                nfe::inutilizar(ctx, a.serie.as_deref(), a.inicio, a.fim, &a.justificativa).await?;
            concluir(&r.para_json(), a.json, r.erro())
        }
        AcaoNfe::Status(a) => {
            let s = nfe::status(ctx.cliente, a.svc).await?;
            let mut v = nfe::estado_do_servico(ctx.cliente, &s);
            v["svc"] = json!(a.svc);
            concluir(
                &v,
                a.json,
                (!s.pode_enviar()).then(|| Erro::Rede(s.frase.clone())),
            )
        }
        AcaoNfe::Pendentes(a) => retomar(ctx, a.json).await,
        AcaoNfe::Recebidas { acao } => super::nfe_recebidas::com(ctx, acao).await,
        AcaoNfe::Entrega { acao } => super::nfe_entrega::com(ctx, acao).await,
        _ => Err(Erro::Interno),
    }
}

fn ler_pedido(arquivo: &str) -> Result<Value, Erro> {
    Ok(serde_json::from_str(&entrada::ler_texto(
        arquivo, "o pedido",
    )?)?)
}

/// Avisa no stderr o que a montagem achou de estranho e os campos que o leiaute nao conhece.
fn avisar(v: &Value) {
    if let Some(a) = v["aviso"].as_str() {
        eprintln!("aviso: {a}");
    }
    for a in v["avisos"].as_array().into_iter().flatten() {
        let item = a["item"]
            .as_u64()
            .map_or(String::new(), |i| format!(" (item {i})"));
        eprintln!(
            "aviso [{}]{item}: {}",
            a["codigo"].as_str().unwrap_or(""),
            a["mensagem"].as_str().unwrap_or("")
        );
    }
    for c in v["campos_desconhecidos"].as_array().into_iter().flatten() {
        eprintln!(
            "aviso: campo desconhecido no pedido, ignorado: {} (confira o nome)",
            c.as_str().unwrap_or("")
        );
    }
}

/// Imprime o resultado (texto ou JSON) e devolve o erro do resultado, se houver: o resultado completo sai no stdout mesmo
/// quando a saida e' 3 ou 4.
pub(super) fn concluir(v: &Value, json: bool, erro: Option<Erro>) -> Result<(), Erro> {
    avisar(v);
    if json {
        escrever_json(v)?;
    } else {
        escrever_stdout(texto_do(v).as_bytes())?;
    }
    erro.map_or(Ok(()), Err)
}

/// O resumo em texto: a frase e os dados que a pessoa confere.
fn texto_do(v: &Value) -> String {
    let mut t = format!("{}\n", v["frase"].as_str().unwrap_or(""));
    for (rotulo, campo) in [
        ("chave", "chave"),
        ("serie", "serie"),
        ("numero", "numero"),
        ("tipo do evento", "tipo"),
        ("sequencia", "sequencia"),
        ("protocolo", "protocolo"),
        ("na pasta", "situacao"),
        ("uf", "uf"),
        ("ambiente", "ambiente"),
    ] {
        let valor = match &v[campo] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        if !valor.is_empty() {
            t.push_str(&format!("{rotulo}: {valor}\n"));
        }
    }
    t
}

/// Avisa no stderr o cliente do cadastro que o pedido usou como destinatario.
pub(super) fn avisar_cliente(usados: &referencias::Usados) {
    if let Some(c) = &usados.cliente {
        let texto = |campo: &str| c.get(campo).and_then(Value::as_str).unwrap_or_default();
        eprintln!("cliente: {} ({})", texto("apelido"), texto("nome"));
    }
}

fn montar(a: &ArgPedidoNfe, config: Option<&Path>) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let notas = notas_da(&efetiva)?;
    let mut pedido = ler_pedido(&a.pedido)?;
    let usados =
        referencias::resolver_nfe(&mut pedido, referencias::pasta_de(&efetiva.config), 55)?;
    let m = nfe::montar_pedido(
        &efetiva.config,
        notas.as_ref(),
        pedido,
        !a.ignorar_desconhecidos,
    )?;
    avisar(&json!({
        "avisos": nfe::avisos_json(&m.avisos),
        "campos_desconhecidos": m.desconhecidos,
    }));
    avisar_cliente(&usados);
    escrever_stdout(format!("{}\n", m.xml).as_bytes())
}

fn conferir(a: &ArgConferirNfe, config: Option<&Path>) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let notas = notas_da(&efetiva)?;
    let mut pedido = ler_pedido(&a.pedido)?;
    let usados =
        referencias::resolver_nfe(&mut pedido, referencias::pasta_de(&efetiva.config), 55)?;
    let previsao = match a.previsao {
        Some(dias) => Some((
            dias,
            nfe::previsao_do_pedido(
                &efetiva.config,
                notas.as_ref(),
                pedido.clone(),
                !a.ignorar_desconhecidos,
                dias,
            )?,
        )),
        None => None,
    };
    let r = nfe::montar_pedido(
        &efetiva.config,
        notas.as_ref(),
        pedido,
        !a.ignorar_desconhecidos,
    );
    let mut v = nfe::conferencia_json(&r);
    if r.is_ok() {
        usados.acrescentar_a(&mut v);
        avisar_cliente(&usados);
    }
    if r.is_ok() {
        avisar(&v);
    }
    if let Some((_, m)) = &previsao {
        v["previsao"] = nfe::previsao_json(m);
    }
    if a.json {
        escrever_json(&v)?;
    } else {
        if r.is_ok() {
            escrever_stdout(b"ok\n")?;
        }
        if let Some((dias, m)) = &previsao {
            escrever_stdout(texto_da_previsao(*dias, m).as_bytes())?;
        }
    }
    r.map(|_| ())
}

/// A previsao em linhas: so' os dias que mudam algo para a nota.
fn texto_da_previsao(dias: u32, mudancas: &[rustnf::nfe::montagem::Mudanca]) -> String {
    let afetam: Vec<_> = mudancas.iter().filter(|m| m.afeta()).collect();
    if afetam.is_empty() {
        let mut s = format!(
            "previsao: nada muda para esta nota nos proximos {dias} dias ({} conferida{})\n",
            quantas(mudancas.len(), "data de mudanca", "datas de mudanca"),
            if mudancas.len() == 1 { "" } else { "s" }
        );
        s.push_str(&parciais_sem_mudanca(mudancas));
        return s;
    }
    let mut s = format!("previsao para os proximos {dias} dias:\n");
    for m in afetam {
        // so' o nome das NT: o que cada uma muda esta no JSON (`--json`)
        let mut origem: Vec<String> = Vec::new();
        for v in &m.regras {
            if !origem.iter().any(|o| o == v.nt) {
                origem.push(v.nt.to_string());
            }
        }
        if m.virada_do_ano {
            origem.push("virada do ano".into());
        }
        if m.inicio_da_cobranca {
            origem.push("inicio da cobranca do IBS/CBS".into());
        }
        s.push_str(&format!(
            "{} em {}: {}\n",
            m.dia,
            nfe::nome_do_ambiente(m.ambiente),
            origem.join("; ")
        ));
        for r in &m.novas {
            s.push_str(&format!("  passa a ser recusada: {}\n", recusa_em_texto(r)));
        }
        for r in &m.resolvidas {
            s.push_str(&format!(
                "  deixa de ser recusada: {}\n",
                recusa_em_texto(r)
            ));
        }
        if m.parcial {
            s.push_str("  conferencia parcial: uma recusa parou a conferencia antes do fim; as regras seguintes nao foram vistas\n");
        }
    }
    s.push_str(&parciais_sem_mudanca(mudancas));
    s
}

/// Os ambientes em que uma recusa que ja' vinha da vespera (a de hoje ou a de uma data anterior da janela) parou a
/// conferencia: ela nao e' mudanca, mas esconde o que viria depois dela.
fn parciais_sem_mudanca(mudancas: &[rustnf::nfe::montagem::Mudanca]) -> String {
    [Ambiente::Producao, Ambiente::Homologacao]
        .into_iter()
        .filter(|a| {
            mudancas
                .iter()
                .any(|m| m.parcial && !m.afeta() && m.ambiente == *a)
        })
        .map(|a| {
            format!(
                "conferencia parcial em {}: numa das datas, uma recusa que ja' vinha da vespera parou a conferencia antes \
                 do fim; as regras seguintes nao foram vistas\n",
                nfe::nome_do_ambiente(a)
            )
        })
        .collect()
}

fn recusa_em_texto(r: &rustnf::nfe::montagem::Recusa) -> String {
    if r.cstat.is_empty() {
        r.texto.clone()
    } else {
        format!("{} {} (rustnf nfe explicar {})", r.cstat, r.texto, r.cstat)
    }
}

fn explicar(a: &ArgExplicarNfe) -> Result<(), Erro> {
    let Some(o) = nfe::orientar_cstat(&a.cstat, &a.motivo) else {
        return Err(Erro::Uso(format!("cStat sem algarismos: {:?}", a.cstat)));
    };
    if a.json {
        return escrever_json(&nfe::orientacao_json(&o));
    }
    let mut s = String::new();
    if o.mensagem.is_empty() {
        s.push_str(&format!(
            "{}: codigo fora da tabela do MOC e das Notas Tecnicas\n",
            o.cstat
        ));
    } else {
        s.push_str(&format!("{}: {}\n", o.cstat, o.mensagem));
    }
    if let Some(i) = o.item {
        s.push_str(&format!("item: {i}\n"));
    }
    if let Some(c) = &o.campo {
        s.push_str(&format!("campo: {c}\n"));
    }
    s.push_str(&format!("o que houve: {}\n", o.o_que_houve));
    s.push_str(&format!("o que fazer: {}\n", o.o_que_fazer));
    s.push_str(&format!("passo: {}\n", o.passo.nome()));
    if !o.regra.is_empty() {
        s.push_str(&format!("fonte: {}\n", o.regra));
    }
    escrever_stdout(s.as_bytes())
}

/// `rustnf nfe ncm --atualizar`: baixa do portal e grava na pasta de notas, so' a tabela mais nova.
async fn atualizar_ncm(json: bool, config: Option<&Path>) -> Result<(), Erro> {
    use rustnf_app::ncm::{atualizar, Atualizacao, ErroAtualizacao, URL_NCM};
    let efetiva = configuracao::carregar(config)?;
    let r = atualizar(
        &efetiva.config.notas.pasta,
        URL_NCM,
        Duration::from_secs(120),
    )
    .await
    .map_err(|e| match e {
        ErroAtualizacao::SemPasta => Erro::Uso(e.frase()),
        ErroAtualizacao::Interno => Erro::Interno,
        ErroAtualizacao::Gravar(_) | ErroAtualizacao::Ler(_) => Erro::Entrada(e.frase()),
        _ => Erro::Rede(e.frase()),
    })?;
    if !json {
        return escrever_stdout(format!("{}\n", r.frase()).as_bytes());
    }
    let dia = |d: Option<chrono::NaiveDate>| d.map(|d| d.to_string());
    escrever_json(&match &r {
        Atualizacao::Atualizada {
            de,
            para,
            ato,
            folhas,
        } => serde_json::json!({
            "situacao": "atualizada", "de": dia(*de), "vigente_em": para.to_string(), "ato": ato,
            "folhas": folhas, "mensagem": r.frase(),
        }),
        Atualizacao::JaEmDia { vigente } => serde_json::json!({
            "situacao": "em_dia", "vigente_em": dia(*vigente), "mensagem": r.frase(),
        }),
    })
}

fn ncm(a: &ArgNcmNfe, config: Option<&Path>) -> Result<(), Erro> {
    use rustnf::ncm;
    // sem configuracao (ou com uma que nao serve) a busca segue com a tabela embutida; os comandos que precisam da
    // configuracao mostram o erro dela
    // CALADO-OK: a saida diz a data da tabela em uso
    let _ = configuracao::carregar(config);
    let texto = a.texto.join(" ");
    let data = a.data.unwrap_or_else(nfe::hoje_em_brasilia);
    if a.json {
        return escrever_json(&nfe::ncm_json(&texto, data, a.limite));
    }
    let t = ncm::tabela();
    if nfe::ncm_e_codigo(&texto) {
        let r = t.validar(&texto, data);
        let mut s = format!("{}: {}\n", ncm::formatar(&r.ncm), r.situacao.frase());
        for n in t.arvore(&r.ncm) {
            s.push_str(&format!("  {} {}\n", n.formatado(), n.descricao));
        }
        let dia = data.to_string();
        let sugestoes = rustnf::reforma::anexos::sugestoes(&r.ncm, "nfe", Some(&dia));
        if !sugestoes.is_empty() {
            s.push_str("LC 214 (sugestao: leia a condicao do item e escolha):\n");
        }
        for g in sugestoes {
            s.push_str(&format!(
                "  Anexo {}, item {}: {}\n",
                g.anexo.romano, g.item.item, g.item.texto
            ));
            for c in &g.classificacoes {
                s.push_str(&format!("    cClassTrib {} {}\n", c.codigo, c.nome));
            }
        }
        return escrever_stdout(s.as_bytes());
    }
    let busca = t.buscar(&texto, a.limite, data);
    let achados = &busca.ncm;
    let quando = t.vigente_em().map_or_else(String::new, |d| {
        format!(" (tabela de {})", d.format("%d/%m/%Y"))
    });
    let mut s = if achados.is_empty() {
        format!("nenhum NCM com {texto:?}{quando}: tente menos palavras ou outra palavra da descricao\n")
    } else if busca.cortada() {
        format!(
            "mostrando {} de {} NCM{quando}; para ver menos, use mais palavras (ou --limite {}):\n",
            achados.len(),
            busca.total,
            busca.total
        )
    } else {
        format!("{}{quando}:\n", quantas(achados.len(), "NCM", "NCM"))
    };
    for n in achados {
        s.push_str(&format!(
            "{}  {}\n",
            n.formatado(),
            t.descricao_completa(&n.codigo, ncm::SEPARADOR)
        ));
    }
    escrever_stdout(s.as_bytes())
}

async fn retomar<T: Transporte>(ctx: &Contexto<'_, T>, json: bool) -> Result<(), Erro> {
    let feitos = nfe::retomar(ctx).await?;
    if json {
        escrever_json(&Value::Array(
            feitos.iter().map(nfe::Retomada::para_json).collect(),
        ))?;
    } else if feitos.is_empty() {
        eprintln!("nenhuma nota pendente");
    }
    for f in &feitos {
        if let Some(aviso) = f.aviso_inteiro() {
            eprintln!("aviso: {aviso}");
        }
        if !json {
            let situacao = f.situacao.map_or("saiu da pasta", Situacao::texto);
            let linha = format!(
                "nfe {}\tserie {}\t{}\t{}\t{}\t{}\n",
                f.numero, f.serie, f.acao, f.status, situacao, f.chave
            );
            escrever_stdout(linha.as_bytes())?;
        }
    }
    nfe::erro_da_retomada(&feitos).map_or(Ok(()), Err)
}

fn listar_pendentes(json: bool, config: Option<&Path>) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let lista = notas_exigida(&efetiva)?.a_resolver()?;
    if json {
        return escrever_json(&nfe::pendentes_json(&lista)?);
    }
    if lista.is_empty() {
        eprintln!("nenhuma nota pendente");
    }
    for r in &lista {
        escrever_stdout(linha_da_nota(r, true).as_bytes())?;
    }
    if !lista.is_empty() {
        eprintln!("para consultar a SEFAZ e fechar essas notas: rustnf nfe pendentes --retomar");
    }
    Ok(())
}

fn linha_da_nota(r: &Registro, com_consultas: bool) -> String {
    let data = r.emissao.get(..10).unwrap_or(&r.emissao);
    let mut extra = if com_consultas {
        format!("\tconsultas {}", r.tentativas)
    } else {
        String::new()
    };
    // na lista geral, so' a autorizada: as outras estao na dos pendentes
    if (com_consultas || r.situacao == Situacao::Autorizada) && !r.substituida_por.is_empty() {
        extra.push_str(&format!(
            "\tsubstituida pelo EPEC {}\ta fazer: {}",
            r.substituida_por,
            r.a_fazer()
        ));
    }
    if com_consultas && r.corrigivel() {
        extra.push_str(&format!(
            "\trecusada ({}): {}",
            r.recusa,
            if r.recusa_de_inutilizado() {
                "o numero esta inutilizado, fale com o contador antes de emitir outra"
            } else {
                "corrija e emita com o numero e a serie dela"
            }
        ));
    }
    format!(
        "{data}\tnfe {}\tserie {}\t{}\t{}\t{}{extra}\t{}\n",
        r.numero,
        r.serie,
        r.valor,
        r.situacao.texto(),
        r.destinatario_nome,
        r.chave
    )
}

fn gravar_pdf(saida: &str, pdf: &[u8]) -> Result<(), Erro> {
    if saida == "-" {
        return escrever_stdout(pdf);
    }
    rustnf_app::atomico::gravar(std::path::Path::new(saida), pdf)
        .map_err(|_| Erro::Entrada("nao foi possivel gravar o PDF no arquivo de saida".into()))?;
    eprintln!("DANFE gravado: {} bytes", pdf.len());
    Ok(())
}

/// O aviso do documento impresso, no stderr: o stdout pode estar levando o arquivo.
pub(super) fn aviso_do_impresso(aviso: Option<&str>) {
    if let Some(a) = aviso {
        eprintln!("aviso: {a}");
    }
}

fn danfe(a: &ArgDanfeNfe, config: Option<&Path>) -> Result<(), Erro> {
    let efetiva = configuracao::carregar(config)?;
    let canhoto = !a.sem_canhoto && efetiva.config.nfe.canhoto;
    if let Some(chave) = &a.chave {
        let notas = notas_exigida(&efetiva)?;
        let mut cfg = efetiva.config.clone();
        cfg.nfe.canhoto = canhoto;
        let impresso = nfe::danfe_da_pasta(&notas, &cfg, chave)?;
        let pdf = impresso.bytes;
        aviso_do_impresso(impresso.aviso);
        return match &a.saida {
            Some(saida) => gravar_pdf(saida, &pdf),
            None => {
                let limpa: String = chave.chars().filter(char::is_ascii_digit).collect();
                let caminho = notas.guardar_danfe(&limpa, &pdf)?;
                eprintln!("DANFE gravado: {} bytes", pdf.len());
                escrever_stdout(format!("{}\n", caminho.to_string_lossy()).as_bytes())
            }
        };
    }
    let (Some(arquivo), Some(saida)) = (&a.nfe, &a.saida) else {
        return Err(Erro::Uso(
            "informe o XML da NF-e e o PDF de saida (-o), ou a nota da pasta com --chave".into(),
        ));
    };
    let xml = entrada::ler_texto(arquivo, "o XML da NF-e")?;
    let impresso = nfe::danfe_do_xml(&xml, canhoto, a.cancelada, None)?;
    aviso_do_impresso(impresso.aviso);
    gravar_pdf(saida, &impresso.bytes)
}

/// `[2, 3, 4, 7]` -> `2 a 4, 7`.
fn faixas_de(numeros: &[u64]) -> String {
    faixas(numeros)
        .into_iter()
        .map(|(de, ate)| {
            if ate > de {
                format!("{de} a {ate}")
            } else {
                de.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn notas(acao: AcaoNotasNfe, config: Option<&Path>) -> Result<(), Erro> {
    let e = configuracao::carregar(config)?;
    let notas = notas_exigida(&e)?;
    match acao {
        AcaoNotasNfe::Numero { serie, proximo } => {
            let serie = serie
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| e.config.nfe.serie.clone());
            // cada ambiente tem a sua sequencia: a da configuracao, e a resposta diz qual
            let ambiente = ambiente_de(&e.config.nfe.ambiente);
            if let Some(n) = proximo {
                notas.definir_proximo(ambiente, &serie, n)?;
            }
            let n = notas.proximo_numero(ambiente, &serie)?;
            escrever_stdout(
                format!(
                    "serie {serie}: proxima NF-e {n} ({})\n",
                    e.config.nfe.ambiente
                )
                .as_bytes(),
            )?;
            let pulados = notas.pulados(ambiente, &serie)?;
            if !pulados.is_empty() {
                let uf = &e.config.nfe.uf;
                let hoje = chrono::Utc::now()
                    .with_timezone(&rustnf::nfse::base::fuso_da_sigla(uf))
                    .date_naive();
                // CALADO-OK: sem UF valida na configuracao, vale a regra geral
                let o_que_fazer = if inutilizacao::disponivel(uf, ambiente, hoje).unwrap_or(true) {
                    "se nao vao mais ser usados, inutilize com `rustnf nfe inutilizar`".to_string()
                } else {
                    format!("em {uf} o pedido de inutilizacao nao se aplica mais: ficam como estao")
                };
                escrever_stdout(
                    format!("numeros pulados ({o_que_fazer}): {}\n", faixas_de(&pulados))
                        .as_bytes(),
                )?;
            }
            Ok(())
        }
        AcaoNotasNfe::Exportar { mes, para } => {
            let mut lista = Filtro::do_mes(&mes)?.aplicar(notas.listar()?);
            if ambiente_de(&e.config.nfe.ambiente) == Ambiente::Producao {
                // como no pacote do mes: a nota de teste nao vai para o contador
                let todas = lista.len();
                lista.retain(|r| ambiente_de(&r.ambiente) == Ambiente::Producao);
                super::configuracao::avisar_as_de_teste(todas - lista.len());
            }
            if lista.is_empty() {
                eprintln!("nenhuma nota nesse mes: nada foi copiado");
                return Ok(());
            }
            let feito = notas.exportar(&lista, Path::new(&para))?;
            for chave in &feito.sem_xml {
                eprintln!("aviso: a nota {chave} esta na lista, mas nenhum XML dela esta na pasta de notas");
            }
            escrever_stdout(
                format!(
                    "{} na lista ({LISTA_CSV}), {}\nData do mês: pela data de emissão\n{}\n",
                    quantas(lista.len(), "nota", "notas"),
                    quantas(feito.copiadas, "XML copiado", "XML copiados"),
                    Totais::da_nfe(&lista).frase()
                )
                .as_bytes(),
            )
        }
        AcaoNotasNfe::Reindexar => {
            let feito = notas.reindexar()?;
            if feito.indice_ilegivel {
                eprintln!(
                    "aviso: o indice que havia estava ilegivel (ficou guardado como {INDICE_ILEGIVEL}); o que so' ele sabia (a substituicao por EPEC, quantas consultas a retomada fez) veio da copia {INDICE_ANTERIOR}, se ela havia, e senao se perdeu"
                );
            }
            if feito.substituicoes_perdidas {
                eprintln!(
                    "aviso: substituicoes.json esta ilegivel, e a lista refeita nao sabe quais notas um EPEC substituiu. Antes de retomar uma pendente, confira se a venda dela ja' nao saiu em outra nota (em EPEC ou autorizada)"
                );
            }
            if feito.canceladas_perdidas {
                eprintln!(
                    "aviso: canceladas.json esta ilegivel, e a lista refeita nao sabe quais notas foram canceladas sem o evento guardado na pasta. Confira na SEFAZ (consulta pela chave) a autorizada que voce lembra de ter cancelado"
                );
            }
            if feito.ignorados > 0 {
                eprintln!(
                    "aviso: {} de fora ({} uma NF-e nem um evento legivel, ou {} fora do lugar)",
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
        AcaoNotasNfe::Listar {
            json,
            csv: em_csv,
            de,
            ate,
            situacao,
            busca,
        } => {
            if situacao == Some(SituacaoNfe::Inutilizada) {
                return listar_faixas(&notas, json, em_csv);
            }
            let filtro = Filtro::novo(
                de.as_deref(),
                ate.as_deref(),
                situacao.map(Situacao::from),
                busca.as_deref().unwrap_or(""),
            )?;
            let lista = filtro.aplicar(notas.listar()?);
            if json {
                return escrever_json(&nfe::pendentes_json(&lista)?);
            }
            if em_csv {
                return escrever_stdout(csv(&lista).as_bytes());
            }
            if lista.is_empty() {
                eprintln!("nenhuma nota na pasta");
            }
            for r in &lista {
                escrever_stdout(linha_da_nota(r, false).as_bytes())?;
            }
            Ok(())
        }
    }
}

/// `notas listar --situacao inutilizada`: as faixas, que nao sao notas.
fn listar_faixas(notas: &NotasNfe, json: bool, em_csv: bool) -> Result<(), Erro> {
    if em_csv {
        return Err(Erro::Uso(
            "a lista das faixas inutilizadas sai em texto ou em --json, nao em --csv".into(),
        ));
    }
    let faixas = notas.inutilizacoes()?;
    if json {
        return escrever_json(&serde_json::to_value(&faixas)?);
    }
    if faixas.is_empty() {
        eprintln!("nenhuma faixa inutilizada");
    }
    for f in &faixas {
        let linha = format!(
            "{}\tserie {}\tnumeros {} a {}\t{}\tprotocolo {}\t{}\n",
            f.ano,
            f.serie,
            f.inicio,
            f.fim,
            f.situacao.texto(),
            f.protocolo,
            if f.ambiente.is_empty() {
                "ambiente nao lido (falta o XML da faixa): conta como producao"
            } else {
                &f.ambiente
            }
        );
        escrever_stdout(linha.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::{linha_da_nota, Registro, Situacao};
    use rustnf::nfe::montagem::{Mudanca, Recusa};
    use rustnf::nfe::vigencias::Ambiente;

    #[test]
    fn a_previsao_em_texto_avisa_o_dia_que_a_conferencia_parou() {
        let m = |parcial| Mudanca {
            dia: chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
            ambiente: Ambiente::Producao,
            regras: Vec::new(),
            virada_do_ano: false,
            inicio_da_cobranca: false,
            novas: vec![Recusa {
                cstat: "1289".into(),
                texto: "x".into(),
            }],
            resolvidas: Vec::new(),
            parcial,
        };
        assert!(super::texto_da_previsao(30, &[m(true)]).contains("conferencia parcial"));
        assert!(!super::texto_da_previsao(30, &[m(false)]).contains("conferencia parcial"));
        // a recusa que ja' existia na vespera: nada muda, mas o texto diz que a conferencia parou, e em que ambiente
        let igual = |parcial| Mudanca {
            novas: Vec::new(),
            ..m(parcial)
        };
        let t = super::texto_da_previsao(30, &[igual(true)]);
        assert!(
            t.contains("nada muda") && t.contains("conferencia parcial em producao"),
            "{t}"
        );
        assert!(!t.contains("em homologacao"), "{t}");
        assert!(!super::texto_da_previsao(30, &[igual(false)]).contains("conferencia parcial"));
        // com mudanca em homologacao, a producao que parou tambem e' dita
        let homologacao = Mudanca {
            ambiente: Ambiente::Homologacao,
            ..m(false)
        };
        let t = super::texto_da_previsao(30, &[homologacao, igual(true)]);
        assert!(
            t.contains("passa a ser recusada") && t.contains("conferencia parcial em producao"),
            "{t}"
        );
    }

    #[test]
    fn a_lista_geral_manda_cancelar_a_autorizada_que_um_epec_trocou() {
        let mut r = Registro {
            situacao: Situacao::Autorizada,
            ..Registro::default()
        };
        assert!(!linha_da_nota(&r, false).contains("a fazer"));
        r.substituida_por = "k2".into();
        assert!(linha_da_nota(&r, false).contains("EPEC k2\ta fazer: cancelar"));
        // a pendente trocada aparece na lista dos pendentes
        r.situacao = Situacao::Pendente;
        assert!(!linha_da_nota(&r, false).contains("a fazer"));
        assert!(linha_da_nota(&r, true).contains("a fazer"));
    }
}
