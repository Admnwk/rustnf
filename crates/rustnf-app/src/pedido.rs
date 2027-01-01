// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fluxo de emissao e de cancelamento com a configuracao: completa o pedido com o `[emitente]`, numera a DPS pela
//! pasta de notas, emite e guarda a nota autorizada.

use rustnf::nfse::base::so_alnum;
use rustnf::nfse::eventos::SUBSTITUICAO;
use rustnf::nfse::leitura::{diferencas_da_dps, ler_evento, Nfse};
use rustnf::nfse::sefin::{Resultado, Status};
use rustnf::nfse::{id_da_dps, Dps};
use serde_json::{json, Value};

use crate::config::{aplicar_emitente, Emitente};
use crate::emissao::{self, Emissor};
use crate::erro::Erro;
use crate::idempotencia;
use crate::notas::{Notas, Registro, SemResposta, Situacao};
use crate::nucleo;

/// Campo ausente do pedido: nao existe, e' `null` ou e' texto vazio.
pub(crate) fn ausente(pedido: &Value, chave: &str) -> bool {
    match pedido.get(chave) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(_) => false,
    }
}

/// A serie do pedido como texto; sem ela, 1 (o padrao da DPS).
pub(crate) fn serie_do_pedido(pedido: &Value) -> String {
    match pedido.get("serie") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => "1".to_string(),
    }
}

/// O numero da DPS que o pedido traz, se e' um numero (texto ou inteiro JSON). O que nao e' fica para a montagem
/// recusar.
pub fn numero_do_pedido(pedido: &Value) -> Option<u64> {
    match pedido.get("numero")? {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

/// O que `emitir_pedido_completo` devolve: o resultado inteiro do cliente e o que se fez com a pasta de notas.
#[derive(Debug, Clone)]
pub struct Emitida {
    /// O resultado do cliente da Sefin (com o XML da nota, se autorizada, e as mensagens de rejeicao).
    pub resultado: Resultado,
    /// O numero da DPS, quando veio da pasta de notas (o pedido nao trazia).
    pub numero_dps: Option<u64>,
    /// Nota autorizada ou recuperada e pasta de notas em uso: o XML foi guardado? `None` nos outros casos.
    pub guardada: Option<bool>,
    /// Aviso quando a nota foi autorizada mas a pasta nao pode ser atualizada por completo.
    pub aviso: Option<&'static str>,
    /// Sem resposta da Sefin e pasta de notas em uso: qual DPS ficou anotada ([`Notas::sem_resposta`]) e o que fazer.
    pub sem_resposta: Option<String>,
    /// Nota RECUPERADA (ja existia na Sefin com esta serie e este numero de DPS): em que ela difere do pedido
    /// enviado agora. Vazio quando a nota e' a do pedido. Com diferenca, a nota que existe NAO e' a que se quis
    /// emitir: sobrou de uma tentativa anterior com outros dados. A que esta cancelada ou substituida tambem difere:
    /// o pedido queria uma nota que vale.
    pub diferencas: Vec<&'static str>,
    /// Nota RECUPERADA: a situacao dela na Sefin agora (autorizada, cancelada ou substituida). `None` = a nota e' a deste
    /// envio, ou a Sefin nao respondeu (o `aviso` conta).
    pub situacao: Option<Situacao>,
}

/// O [`Emitida::aviso`] da nota recuperada cujo cancelamento nao se pode conferir agora.
pub const AVISO_SEM_CONFERIR: &str =
    "a nota ja existia na Sefin com este numero de DPS, e nao deu para conferir agora se ela foi \
     cancelada: consulte-a pela chave antes de entrega-la";
/// O [`AVISO_SEM_CONFERIR`] quando a pasta de notas tambem nao pode ser atualizada.
pub const AVISO_SEM_CONFERIR_NEM_GUARDAR: &str =
    "a nota ja existia na Sefin com este numero de DPS, nao deu para conferir agora se ela foi \
     cancelada, e a pasta de notas nao pode ser atualizada por completo: consulte a nota pela chave antes de entrega-la e \
     confira a numeracao";
const AVISO_CHAVE_REJEITADA: &str = "a nota foi rejeitada, mas a chave de idempotencia nao pode ser atualizada: para \
     emitir de novo use OUTRA chave (a mesma mandaria o numero antigo, que outra emissao pode tomar)";
/// A nota antiga, que nao vale mais, nao entrou por completo na pasta de notas.
pub const AVISO_PASTA_SEM_VALOR: &str =
    "a pasta de notas nao pode ser atualizada por completo: confira a numeracao antes de emitir de novo";
const AVISO_CHAVE_SEM_VALOR: &str = "a chave de idempotencia nao pode ser atualizada: para emitir de novo use OUTRA chave (a mesma \
     mandaria o numero antigo, de uma nota que nao e' a deste pedido ou nao vale mais)";
const AVISO_PASTA: &str = "a nota foi autorizada, mas a pasta de notas nao pode ser atualizada por completo; consulte a nota pela chave e confira a numeracao";

/// O que do pedido se compara com a nota recuperada.
struct Enviado {
    nome: String,
    tomador: String,
    valor: String,
    servico: String,
    competencia: Option<String>,
}

impl Enviado {
    fn da_dps(dps: &Dps) -> Self {
        Self {
            nome: dps
                .tomador
                .as_ref()
                .map_or_else(String::new, |t| t.nome.clone()),
            tomador: documento(dps.tomador.as_ref().map_or("", |t| t.documento.as_str())),
            valor: dps.valores.servico.as_str().to_string(),
            servico: so_digitos(dps.servico.ctribnac.as_str()),
            competencia: dps.competencia.clone(),
        }
    }

    /// O pedido nao diz a competencia: vale o dia da emissao.
    fn sem_competencia(&self) -> bool {
        self.competencia
            .as_deref()
            .is_none_or(|c| c.trim().is_empty())
    }

    /// Em que a `nfse` recuperada difere do que foi enviado.
    fn diferencas(&self, nfse: &Nfse) -> Vec<&'static str> {
        let mut saida = Vec::new();
        // sem documento dos dois lados (o estrangeiro sem NIF), so' o nome diz quem e'
        let nome = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let da_nota = documento(&nfse.tomador_documento);
        if self.tomador != da_nota
            || (da_nota.is_empty() && nome(&self.nome) != nome(&nfse.tomador_nome))
        {
            saida.push("tomador");
        }
        // valor ilegivel de qualquer lado e' diferenca (antes dois ilegiveis davam `None == None`, "iguais")
        match (centavos(&self.valor), centavos(&nfse.valor_servico)) {
            (Some(a), Some(b)) if a == b => {}
            _ => saida.push("valor do servico"),
        }
        if self.servico != so_digitos(&nfse.ctribnac) {
            saida.push("codigo do servico");
        }
        let dia = |texto: &str| texto.trim().chars().take(10).collect::<String>();
        if let Some(c) = &self.competencia {
            if !c.trim().is_empty() && dia(c) != dia(&nfse.competencia) {
                saida.push("competencia");
            }
        }
        saida
    }
}

/// A `competencia` (`AAAA-MM-DD`) e' de antes da primeira tentativa (segundos Unix)? Entao a nota nao nasceu dela: a pasta voltou
/// de uma copia antiga e o numero ja' era o de outra nota. Um dia de folga para o fuso e o relogio.
fn anterior_a(competencia: &str, primeira_em: i64) -> bool {
    let nota = chrono::NaiveDate::parse_from_str(
        &competencia.trim().chars().take(10).collect::<String>(),
        "%Y-%m-%d",
    );
    let primeira = chrono::DateTime::from_timestamp(primeira_em, 0).map(|d| {
        d.with_timezone(&rustnf::nfse::base::brasilia())
            .date_naive()
    });
    match (nota, primeira) {
        (Ok(n), Some(p)) => n + chrono::Duration::days(1) < p,
        _ => false,
    }
}

fn so_digitos(texto: &str) -> String {
    texto.chars().filter(char::is_ascii_digit).collect()
}

/// CPF ou CNPJ sem a mascara. As letras ficam (em maiuscula): o CNPJ pode ser alfanumerico.
fn documento(texto: &str) -> String {
    texto
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Texto decimal (`150`, `150.5`, `150,50`) em centavos; `None` se nao for um valor com ate 2 casas.
///
/// Ponto seguido de exatamente 3 digitos (`10.000`, `12.450`) e' recusado: no costume brasileiro e' separador de
/// milhar, e ler como decimal faria `10.000` valer R$ 10,00. Quem quer dez mil escreve `10000` ou `10000,00`.
pub(crate) fn centavos(texto: &str) -> Option<i128> {
    let bruto = texto.trim();
    if !bruto.contains(',') && bruto.split_once('.').is_some_and(|(_, f)| f.len() == 3) {
        return None;
    }
    let t = bruto.replace(',', ".");
    let (inteiro, fracao) = t.split_once('.').unwrap_or((&t, ""));
    let fracao = fracao.trim_end_matches('0');
    let so_numeros = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if inteiro.is_empty() || fracao.len() > 2 || !so_numeros(inteiro) || !so_numeros(fracao) {
        return None;
    }
    format!("{inteiro}{fracao:0<2}").parse().ok()
}

/// Emite a DPS do `pedido` (JSON).
///
/// 1. completa so' os campos ausentes com o `[emitente]`;
/// 2. sem `numero` no pedido e com `notas`, usa o proximo numero da serie;
/// 3. emite (veja [`emissao::emitir`]);
/// 4. nota autorizada ou recuperada: guarda o XML na pasta de notas e confirma o numero da DPS. Se a guarda falhar,
///    a emissao vale (a nota existe na Sefin): a resposta traz `guardada: false` e o `aviso`.
///
/// A resposta e' a de [`emissao::emitir`]; com `notas`, ganha `guardada` (e `numero_dps`, quando o numero veio da
/// pasta). Pedido com campo que a DPS nao le ([`nucleo::campos_desconhecidos`]): `campos_desconhecidos` os lista. Nota recuperada com dados diferentes dos do pedido (sobra de uma tentativa anterior com a mesma serie e o
/// mesmo numero): `recuperada_difere` lista o que difere, e a nota que existe NAO e' a do pedido.
///
/// # Errors
///
/// Como [`emissao::emitir`], mais o erro de ler o numero da pasta de notas ou da leitura do pedido.
pub async fn emitir_pedido(
    emissor: &dyn Emissor,
    pedido: Value,
    emitente: &Emitente,
    folga_segundos: u32,
    notas: Option<&Notas>,
) -> Result<Value, Erro> {
    let desconhecidos = nucleo::campos_desconhecidos(&pedido);
    let emitida = emitir_pedido_completo(emissor, pedido, emitente, folga_segundos, notas).await?;
    let mut saida = match emissao::resultado_json(&emitida.resultado) {
        Err(Erro::Rede(texto)) => {
            return Err(Erro::Rede(match emitida.sem_resposta {
                Some(s) => format!("{texto} {s}"),
                None => texto,
            }))
        }
        r => r?,
    };
    if !desconhecidos.is_empty() {
        saida["campos_desconhecidos"] = json!(desconhecidos);
    }
    if let Some(guardada) = emitida.guardada {
        saida["guardada"] = json!(guardada);
    }
    if let Some(aviso) = emitida.aviso {
        saida["aviso"] = json!(aviso);
    }
    if !emitida.diferencas.is_empty() {
        saida["recuperada_difere"] = json!(emitida.diferencas);
    }
    if emitida.resultado.recuperada {
        // como na consulta pela chave: `null` = nao deu para saber
        saida["cancelada"] = json!(emitida.situacao.map(|s| s != Situacao::Autorizada));
    }
    if let Some(n) = emitida.numero_dps {
        saida["numero_dps"] = json!(n);
    }
    Ok(saida)
}

/// A resposta de [`emitir_pedido`] e' a de outra nota (`recuperada_difere`)? Entao a do pedido nao saiu, e quem pediu precisa
/// saber disso pelo resultado, e nao so' por um campo no meio da resposta.
#[must_use]
pub fn nao_e_a_do_pedido(resposta: &Value) -> Option<Erro> {
    resposta.get("recuperada_difere")?;
    Some(Erro::Conflito(
        resposta["frase"]
            .as_str()
            .unwrap_or("a DPS ja tinha gerado outra NFS-e: a nota deste pedido NAO foi emitida")
            .to_string(),
    ))
}

/// Como [`emitir_pedido`], devolvendo o resultado do cliente como dado tipado (a rejeicao da Sefin chega com os
/// codigos e as descricoes, sem virar texto) em vez de JSON. E' o que uma interface usa para mostrar cada desfecho.
///
/// # Errors
///
/// So' a recusa da propria montagem, o erro de ler o numero da pasta de notas e o da leitura do pedido; o que a
/// Sefin responde vem em `Emitida::resultado`.
pub async fn emitir_pedido_completo(
    emissor: &dyn Emissor,
    mut pedido: Value,
    emitente: &Emitente,
    folga_segundos: u32,
    notas: Option<&Notas>,
) -> Result<Emitida, Erro> {
    aplicar_emitente(&mut pedido, emitente);
    let mut numero_da_pasta = None;
    // o numero veio da chamada anterior com a mesma chave de idempotencia
    let mut numero_da_chave = false;
    // a reserva do numero vale ate' o fim desta emissao (depois do `confirmar` da autorizada)
    let mut _reserva = None;
    if let (Some(notas), true) = (notas, pedido.is_object()) {
        let serie = serie_do_pedido(&pedido);
        // a repeticao com a mesma chave de idempotencia sai com o numero de DPS que a primeira chamada tomou: a Sefin
        // devolve a nota que ja existe em vez de autorizar outra com o numero seguinte
        if ausente(&pedido, "numero") {
            if let Some(n) = idempotencia::anterior()
                .filter(|a| a.serie.as_deref() == Some(serie.as_str()))
                .and_then(|a| a.numero)
            {
                pedido["numero"] = json!(n);
                numero_da_pasta = Some(n);
                numero_da_chave = true;
            }
        }
        if ausente(&pedido, "numero") {
            let da_chave = idempotencia::em_curso();
            // so' outra chave pula o numero sem resposta; sem chave, vale o proximo da serie, como sempre
            // CALADO-OK: sem chave de idempotencia vale o proximo numero da serie
            let do_pedido = (emissor.ambiente(), da_chave.as_deref().unwrap_or_default());
            let r = notas.reservar_numero_do_pedido(&serie, Some(do_pedido))?;
            pedido["numero"] = json!(r.numero);
            numero_da_pasta = Some(r.numero);
            idempotencia::anotar(&serie, r.numero, None)?;
            _reserva = Some(r);
        } else if let Some(n) =
            numero_do_pedido(&pedido).filter(|n| (1..=crate::notas::NUMERO_MAXIMO).contains(n))
        {
            // fora de 1..15 digitos nao ha o que reservar: a montagem recusa o campo `nDPS` com a mensagem dele.
            // O pedido ja' traz o numero (a janela que congelou a DPS, uma nova tentativa): outra emissao com o mesmo
            // numero ao mesmo tempo, aqui ou em outro processo, e' recusada antes de sair
            _reserva = Some(notas.reservar_este(&serie, n)?);
            idempotencia::anotar(&serie, n, None)?;
        }
    }
    let dps: Dps = serde_json::from_value(pedido)?;
    let serie = dps.serie.as_str().to_string();
    let numero = dps.numero.as_str().to_string();
    let enviado = Enviado::da_dps(&dps);
    // anotada antes do envio: se o programa morrer esperando a resposta, a pasta diz que a nota pode existir
    let anotada = match notas {
        Some(notas) => anotar_antes(notas, &dps, &enviado, emissor.ambiente())?,
        None => None,
    };
    let resultado = emissao::enviar(emissor, dps, folga_segundos).await;
    let sem_resposta = match (notas, &anotada) {
        (Some(notas), Some(a)) => acertar_sem_resposta(notas, resultado.as_ref().ok(), a),
        _ => None,
    };
    let mut resultado = resultado?;
    let mut diferencas = match (&resultado.nfse, resultado.recuperada) {
        (Some(nfse), true) => enviado.diferencas(nfse),
        _ => Vec::new(),
    };
    // sem a chave de idempotencia (que ja' garante o mesmo pedido), a nota que voltou pode ser a de antes de uma correcao ou a
    // de outra venda igual: compara-se tudo o que a pessoa preenche, e nao so' tomador, valor, codigo e competencia
    if let (Some(nfse), true, false) = (&resultado.nfse, resultado.recuperada, numero_da_chave) {
        diferencas.extend(diferencas_da_dps(&resultado.xml_assinado, &nfse.xml));
        if enviado.sem_competencia() && !diferencas.contains(&"competencia") {
            if let Some(a) = &anotada {
                // a que ja' estava na pasta com este numero nao e' a copia antiga: e' o mesmo pedido, repetido dias depois
                let ja_na_pasta = notas.is_some_and(|n| {
                    // CALADO-OK: a lista que nao se le agora deixa a duvida dita, e a nota segue apontada
                    n.listar()
                        .is_ok_and(|l| l.iter().any(|r| r.chave == nfse.chave))
                });
                if !ja_na_pasta && anterior_a(&nfse.competencia, a.agora.primeira_em) {
                    diferencas.push("competencia");
                }
            }
        }
    }
    let achada = situacao_da_recuperada(emissor, &resultado).await;
    let sem_valor = achada
        .as_ref()
        .filter(|a| !matches!(a.situacao, None | Some(Situacao::Autorizada)));
    if let Some(s) = sem_valor {
        let (como, difere) = if s.situacao == Some(Situacao::Substituida) {
            ("substituida", "situacao (substituida)")
        } else {
            ("cancelada", "situacao (cancelada)")
        };
        diferencas.push(difere);
        // com o numero da chamada anterior, a nota pode ser a DESTE pedido, autorizada sem resposta e cancelada depois: a
        // repeticao automatica nao a refaz sozinha
        let refazer = if numero_da_chave {
            "Para emitir de novo, use OUTRA chave de idempotencia."
        } else {
            "Emita de novo com outro numero."
        };
        resultado.frase = format!(
            "A DPS {serie}/{numero} ja tinha gerado uma NFS-e, que esta {como}: a nota deste pedido NAO foi emitida. {refazer}"
        );
    }
    if sem_valor.is_none() && !diferencas.is_empty() {
        let refazer = if numero_da_chave {
            "Confira-a e, para emitir a deste pedido, use OUTRA chave de idempotencia."
        } else if numero_da_pasta.is_some() {
            "Confira-a e emita de novo: o numero da DPS ja avancou."
        } else {
            "Confira-a e emita de novo com outro numero."
        };
        resultado.frase = format!(
            "A DPS {serie}/{numero} ja tinha gerado outra NFS-e, de uma tentativa anterior (difere em {}): a nota deste pedido NAO \
             foi emitida. {refazer}",
            diferencas.join(", ")
        );
    }
    let difere = !diferencas.is_empty();
    let mut emitida = Emitida {
        resultado,
        numero_dps: numero_da_pasta,
        guardada: None,
        aviso: achada
            .as_ref()
            .filter(|a| a.situacao.is_none())
            .map(|_| AVISO_SEM_CONFERIR),
        sem_resposta,
        diferencas,
        situacao: achada.as_ref().and_then(|a| a.situacao),
    };
    // rejeitada: o numero da pasta voltou a ficar livre e a chave de idempotencia nao o segura mais (a repeticao reserva
    // de novo; se outra emissao o tomou no meio, ela nao recebe a nota da outra)
    if numero_da_pasta.is_some()
        && emitida.resultado.status == Status::Rejeitada
        && idempotencia::esquecer_numero().is_err()
    {
        emitida.aviso = Some(AVISO_CHAVE_REJEITADA);
    }
    // o numero que a pasta acabou de dar era o de uma nota antiga, que nao vale ou nao e' a deste pedido: a repeticao com a
    // mesma chave sai com o seguinte, em vez de achar sempre a mesma nota
    if difere
        && numero_da_pasta.is_some()
        && !numero_da_chave
        && idempotencia::esquecer_numero().is_err()
    {
        emitida.aviso = Some(AVISO_CHAVE_SEM_VALOR);
    }
    if let (Some(notas), Status::Autorizada) = (notas, emitida.resultado.status) {
        // o numero foi gasto na Sefin mesmo que a guarda do XML falhe
        let confirmado = confirmar(notas, &serie, &numero);
        let guardada = guardar(notas, &emitida.resultado, &serie, &numero);
        emitida.guardada = Some(guardada);
        if let (true, Some(s)) = (guardada, sem_valor) {
            // CALADO-OK: sem a marca, a frase ja' diz que a nota nao vale, e a conferencia da pasta com a Sefin a acerta
            let _ = if s.situacao == Some(Situacao::Substituida) {
                notas.definir_situacao(&s.chave, Situacao::Substituida)
            } else {
                notas
                    .marcar_cancelada_com_evento(&s.chave, &s.evento)
                    .map(|_| ())
            };
        }
        if !(guardada && confirmado) {
            // a anotacao fica: a conferencia busca a nota na Sefin e a guarda
            emitida.aviso = Some(match emitida.aviso {
                // sem outra chave, a repeticao nao emite: e' o aviso que importa
                Some(AVISO_CHAVE_SEM_VALOR) => AVISO_CHAVE_SEM_VALOR,
                Some(AVISO_SEM_CONFERIR) => AVISO_SEM_CONFERIR_NEM_GUARDAR,
                _ if sem_valor.is_some() => AVISO_PASTA_SEM_VALOR,
                _ => AVISO_PASTA,
            });
        } else if let Some(a) = &anotada {
            // CALADO-OK: a anotacao que sobra so' pede uma conferencia a mais, e a conferencia a apaga
            let _ = notas.esquecer_sem_resposta(&a.agora, None);
        }
    }
    Ok(emitida)
}

/// O que a Sefin diz agora da nota recuperada.
struct Achada {
    chave: String,
    /// `None` = nao respondeu.
    situacao: Option<Situacao>,
    /// O evento que a tirou de valor (vazio = nenhum).
    evento: String,
}

/// A nota recuperada esta cancelada ou substituida? O XML dela nao diz: so' os eventos. `None` = a nota e' a deste envio, ou
/// nao ha nota.
async fn situacao_da_recuperada(emissor: &dyn Emissor, r: &Resultado) -> Option<Achada> {
    let nfse = r.nfse.as_ref()?;
    if !r.recuperada || r.status != Status::Autorizada {
        return None;
    }
    let chave = if r.chave.is_empty() {
        nfse.chave.clone()
    } else {
        r.chave.clone()
    };
    let e = emissor.cancelada(&chave).await;
    let situacao = match e.status {
        Status::Ok if ler_evento(&e.xml_retorno).is_ok_and(|e| e.tipo == SUBSTITUICAO) => {
            Some(Situacao::Substituida)
        }
        Status::Ok => Some(Situacao::Cancelada),
        Status::NaoEncontrada => Some(Situacao::Autorizada),
        _ => None,
    };
    Some(Achada {
        chave,
        situacao,
        evento: e.xml_retorno,
    })
}

/// A anotacao deste envio e a que ja estava na pasta com o mesmo numero.
struct Anotada {
    agora: SemResposta,
    antes: Option<SemResposta>,
}

/// Anota a DPS que vai sair. `None` = a montagem recusa esta DPS (sem Id, ou o numero fora da faixa), e nada vai a' rede.
fn anotar_antes(
    notas: &Notas,
    dps: &Dps,
    enviado: &Enviado,
    ambiente: u8,
) -> Result<Option<Anotada>, Erro> {
    let (Ok(id_dps), Ok(numero)) = (id_da_dps(dps), dps.numero.as_str().parse()) else {
        return Ok(None);
    };
    let agora_s = chrono::Utc::now().timestamp();
    let mut agora = SemResposta {
        serie: dps.serie.as_str().to_string(),
        numero,
        id_dps,
        ambiente,
        enviada_em: agora_s,
        tomador_nome: enviado.nome.clone(),
        valor_servico: enviado.valor.clone(),
        primeira_em: agora_s,
        // CALADO-OK: pedido sem chave de idempotencia grava vazio
        pedido: idempotencia::em_curso().unwrap_or_default(),
    };
    if let Some(a) = notas.a_mesma_sem_resposta(&agora)? {
        agora.primeira_em = if a.primeira_em > 0 {
            a.primeira_em
        } else {
            a.enviada_em
        };
        // reenviada sem chave, a DPS continua a ser do pedido que a tomou: sem dizer de quem e', a proxima chave ficaria com o numero, e
        // com a nota dele
        if agora.pedido.is_empty() {
            agora.pedido = a.pedido;
        }
    }
    crate::limites::anotar(&crate::limites::nome_da_dps(&agora.serie, agora.numero));
    let antes = notas.anotar_sem_resposta(&agora)?;
    Ok(Some(Anotada { agora, antes }))
}

/// Recusada (`None` = pela montagem, sem ir a' rede), a anotacao volta a ser a da tentativa anterior com o mesmo numero, que
/// ainda pode ter virado nota. Autorizada, so' sai com a nota na pasta. Sem resposta, fica, e a frase diz qual e'.
fn acertar_sem_resposta(notas: &Notas, r: Option<&Resultado>, a: &Anotada) -> Option<String> {
    let antes = match r.map(|r| (r.status, r)) {
        Some((Status::Autorizada, _)) => return None,
        // recusa local da biblioteca: nada saiu para a rede
        None | Some((Status::Rejeitada, _)) => a.antes.as_ref(),
        Some((Status::Erro, r)) if r.http == 0 && r.detalhe.is_empty() => a.antes.as_ref(),
        Some(_) => {
            return Some(format!(
                "A DPS {}/{} ficou anotada na pasta de notas: confira-a antes de emitir de novo, ou repita o pedido com este \
                 mesmo numero",
                a.agora.serie, a.agora.numero
            ))
        }
    };
    // CALADO-OK: a anotacao que sobra so' pede uma conferencia a mais, e a conferencia a apaga
    let _ = notas.esquecer_sem_resposta(&a.agora, antes);
    None
}

/// O que a Sefin disse de uma DPS que tinha ficado sem resposta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinoDaDps {
    /// A nota existe e esta na pasta.
    Emitida,
    /// A nota existe, mas nao pode ser guardada agora: a anotacao fica.
    EmitidaSemGuardar,
    /// A Sefin nao tem a DPS: nada foi emitido e a anotacao saiu.
    NaoEmitida,
    /// Enviada ha pouco e a Sefin ainda nao a tem: confira de novo daqui a alguns minutos.
    AindaNao,
    /// A Sefin nao respondeu agora.
    SemResposta,
    /// Enviada no outro ambiente: so' se confere com a configuracao nele.
    OutroAmbiente,
}

impl DestinoDaDps {
    /// Ainda nao se sabe se a nota existe, ou ela existe e nao esta na pasta: a conferencia tem de ser refeita.
    #[must_use]
    pub fn falta_conferir(self) -> bool {
        matches!(
            self,
            Self::EmitidaSemGuardar | Self::AindaNao | Self::SemResposta
        )
    }

    /// O que aconteceu e o que fazer.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::Emitida => "a nota foi emitida e esta na pasta: nao emita outra",
            Self::EmitidaSemGuardar => {
                "a nota foi emitida, mas ainda nao esta na pasta (o XML nao veio ou a pasta nao gravou): nao emita outra; a \
                 proxima conferencia tenta de novo"
            }
            Self::NaoEmitida => "a Sefin nao tem esta DPS: a nota nao foi emitida; emita de novo",
            Self::AindaNao => {
                "a Sefin ainda nao tem esta DPS: confira de novo daqui a alguns minutos, antes de emitir outra vez"
            }
            Self::SemResposta => "a Sefin nao respondeu; confira de novo mais tarde",
            Self::OutroAmbiente => {
                "enviada no outro ambiente (producao ou testes): confira com a configuracao nele"
            }
        }
    }
}

/// Quanto se espera antes de tomar o "nao encontrada" por definitivo.
const ESPERA_DA_DPS_S: i64 = 600;

/// Pergunta a Sefin pelas DPS que ficaram sem resposta. A nota que existe entra na pasta; nenhuma e' emitida aqui.
///
/// # Errors
///
/// Erro de leitura da pasta de notas.
pub async fn conferir_sem_resposta(
    emissor: &dyn Emissor,
    notas: &Notas,
    agora: i64,
) -> Result<Vec<(SemResposta, DestinoDaDps)>, Erro> {
    let mut saida = Vec::new();
    for s in notas.sem_resposta()? {
        let destino = conferir_uma(emissor, notas, &s, agora).await;
        saida.push((s, destino));
    }
    Ok(saida)
}

async fn conferir_uma(
    emissor: &dyn Emissor,
    notas: &Notas,
    s: &SemResposta,
    agora: i64,
) -> DestinoDaDps {
    if s.ambiente != emissor.ambiente() {
        return DestinoDaDps::OutroAmbiente;
    }
    let r = emissor.consultar_dps(&s.id_dps, true).await;
    let sair = |ok: DestinoDaDps, se_nao: DestinoDaDps| {
        if notas.esquecer_sem_resposta(s, None).is_ok() {
            ok
        } else {
            se_nao
        }
    };
    match r.status {
        Status::Autorizada => {
            let numero = s.numero.to_string();
            let confirmado = confirmar(notas, &s.serie, &numero);
            if guardar(notas, &r, &s.serie, &numero) && confirmado {
                sair(DestinoDaDps::Emitida, DestinoDaDps::Emitida)
            } else {
                DestinoDaDps::EmitidaSemGuardar
            }
        }
        Status::NaoEncontrada if agora - s.enviada_em < ESPERA_DA_DPS_S => DestinoDaDps::AindaNao,
        Status::NaoEncontrada => sair(DestinoDaDps::NaoEmitida, DestinoDaDps::NaoEmitida),
        _ => DestinoDaDps::SemResposta,
    }
}

fn guardar(notas: &Notas, r: &Resultado, serie: &str, numero: &str) -> bool {
    let Some(nfse) = &r.nfse else {
        return false;
    };
    if r.xml_retorno.is_empty() {
        return false;
    }
    let mut registro = Registro::da_nfse(nfse);
    if registro.chave.is_empty() {
        registro.chave.clone_from(&r.chave);
    }
    if registro.serie.is_empty() {
        registro.serie = serie.to_string();
    }
    if registro.numero_dps.is_empty() {
        registro.numero_dps = numero.to_string();
    }
    notas.guardar(&registro, &r.xml_retorno).is_ok()
}

fn confirmar(notas: &Notas, serie: &str, numero: &str) -> bool {
    numero
        .parse::<u64>()
        .is_ok_and(|n| notas.confirmar_numero(serie, n).is_ok())
}

/// O que `cancelar_pedido_completo` devolve: o resultado do cliente e o que se fez com a pasta de notas.
#[derive(Debug, Clone)]
pub struct Cancelada {
    /// O resultado do cliente da Sefin (registrado, rejeitado com as mensagens, ou sem confirmacao).
    pub resultado: Resultado,
    /// Cancelamento registrado e pasta de notas em uso: a nota foi marcada como cancelada na pasta? `Some(false)`
    /// quando a nota nao esta na pasta ou a pasta nao pode ser atualizada; `None` nos outros casos.
    pub marcada: Option<bool>,
    /// A Sefin recusou o pedido e nao respondeu se a nota ja' estava cancelada: a recusa nao diz que a nota vale.
    pub sem_conferir: bool,
}

/// O que se diz em [`Cancelada::sem_conferir`].
const NAO_CONFERIU_O_CANCELAMENTO: &str =
    "A Sefin nao respondeu se esta nota ja estava cancelada: consulte a nota antes de pedir de novo";

/// Cancela a NFS-e (veja [`emissao::cancelar`]) e, com `notas`, marca a nota como cancelada na pasta. Nota que nao
/// esta na pasta nao e' erro.
///
/// # Errors
///
/// Como [`emissao::cancelar`].
pub async fn cancelar_pedido(
    emissor: &dyn Emissor,
    chave: &str,
    motivo: &str,
    justificativa: &str,
    notas: Option<&Notas>,
) -> Result<Value, Erro> {
    let cancelada = cancelar_pedido_completo(emissor, chave, motivo, justificativa, notas).await;
    emissao::resultado_json(&cancelada.resultado).map_err(|e| {
        if cancelada.sem_conferir {
            e.com_mais(NAO_CONFERIU_O_CANCELAMENTO)
        } else {
            e
        }
    })
}

/// Como [`cancelar_pedido`], devolvendo o resultado do cliente como dado tipado (a rejeicao chega com os codigos e
/// as descricoes, e a falta de resposta continua sendo "sem confirmacao") em vez de JSON ou erro. E' o que uma
/// interface usa para mostrar cada desfecho. So' o cancelamento registrado marca a nota na pasta.
///
/// A Sefin recusa o evento repetido. Por isso, diante de uma recusa, a funcao confere se a nota JA tem o
/// cancelamento (de um envio anterior cuja resposta se perdeu, ou feito em outro lugar): tendo, o desfecho e'
/// "registrado" (`recuperada`), a pasta e' marcada e as mensagens da recusa viram alertas.
pub async fn cancelar_pedido_completo(
    emissor: &dyn Emissor,
    chave: &str,
    motivo: &str,
    justificativa: &str,
    notas: Option<&Notas>,
) -> Cancelada {
    // a chave colada com espacos ou pontos vale na Sefin: a nota da pasta e' achada com ela limpa
    let chave = &so_alnum(chave);
    let mut resultado = emissor.cancelar(chave, motivo, justificativa).await;
    // o XML do evento registrado: a prova do cancelamento, guardada ao lado da nota
    let mut evento = resultado.xml_retorno.clone();
    let mut sem_conferir = false;
    if resultado.status == Status::Rejeitada {
        let ja = emissor.cancelada(chave).await;
        if ja.status == Status::Ok {
            resultado.status = Status::Registrado;
            resultado.recuperada = true;
            resultado.frase = "A nota ja estava cancelada na Sefin.".into();
            let recusa = std::mem::take(&mut resultado.erros);
            resultado.alertas.extend(recusa);
            evento = ja.xml_retorno;
        } else {
            // a Sefin recusa o repetido com um codigo que nao fala em repeticao (E0824, na nota sem tomador)
            sem_conferir = ja.status != Status::NaoEncontrada;
        }
    }
    let marcada = match notas {
        Some(notas) if resultado.ok() => {
            Some(notas.marcar_cancelada_com_evento(chave, &evento).is_ok())
        }
        _ => None,
    };
    Cancelada {
        resultado,
        marcada,
        sem_conferir,
    }
}

#[cfg(test)]
mod testes {
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    use async_trait::async_trait;
    use rustnf::nfse::leitura::{ler_nfse, Mensagem};

    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    const DPS: &str = include_str!("../../rustnf-cli/exemplos/dps.json");
    const NFSE_BASE: &str = include_str!("../../rustnf-cli/exemplos/nfse.xml");

    /// A NFS-e de exemplo com uma chave de acesso de digito verificador certo (a do exemplo nao tem).
    fn nfse_valida() -> String {
        let chave = rustnf::chave_dfe::montar_nfse(
            1_400_159,
            "11222333000181",
            22,
            "2609",
            Some(97_579_757),
            2,
        )
        .unwrap();
        NFSE_BASE.replace("14001591299999999999999000000000000022097579757684", &chave)
    }

    /// O emissor desses testes responde na hora, sem rede.
    struct Gravador {
        status: Status,
        recuperada: bool,
        chamadas: AtomicUsize,
        nunca_responde: bool,
        /// Arquivo que se estraga entre o envio e a resposta.
        estraga: Option<std::path::PathBuf>,
        /// O tipo do evento que tirou a nota recuperada de valor; vazio = nenhum, `?` = a Sefin nao responde a pergunta.
        evento: &'static str,
    }

    impl Gravador {
        fn novo(status: Status) -> Self {
            Self {
                status,
                recuperada: false,
                chamadas: AtomicUsize::new(0),
                nunca_responde: false,
                estraga: None,
                evento: "",
            }
        }

        fn responder(&self) -> Resultado {
            let xml = nfse_valida();
            let nfse = ler_nfse(&xml).unwrap();
            let autorizada = self.status == Status::Autorizada;
            Resultado {
                status: self.status,
                frase: "resposta de teste".into(),
                chave: if autorizada {
                    nfse.chave.clone()
                } else {
                    String::new()
                },
                id_dps: String::new(),
                nfse: autorizada.then_some(nfse),
                xml_assinado: String::new(),
                xml_retorno: if autorizada { xml } else { String::new() },
                erros: if autorizada {
                    vec![]
                } else {
                    vec![Mensagem {
                        codigo: "E0312".into(),
                        descricao: "codigo de tributacao".into(),
                        complemento: "serv".into(),
                    }]
                },
                alertas: vec![],
                http: 200,
                recuperada: self.recuperada,
                corpo: None,
                detalhe: String::new(),
            }
        }
    }

    #[async_trait]
    impl Emissor for Gravador {
        fn ambiente(&self) -> u8 {
            2
        }

        async fn emitir(&self, _dps: &Dps) -> Resultado {
            self.chamadas.fetch_add(1, Ordering::Relaxed);
            if self.nunca_responde {
                std::future::pending::<()>().await;
            }
            if let Some(arquivo) = &self.estraga {
                std::fs::write(arquivo, "{").unwrap();
            }
            self.responder()
        }

        async fn consultar(&self, _chave: &str) -> Resultado {
            unreachable!("os testes nao consultam")
        }

        async fn cancelar(&self, _chave: &str, _motivo: &str, _justificativa: &str) -> Resultado {
            unreachable!("os testes nao cancelam")
        }

        async fn cancelada(&self, chave: &str) -> Resultado {
            assert!(self.recuperada, "so' a recuperada se confere");
            if self.evento.is_empty() {
                return Resultado {
                    status: Status::NaoEncontrada,
                    ..self.responder()
                };
            }
            if self.evento == "?" {
                return Resultado {
                    status: Status::Erro,
                    ..self.responder()
                };
            }
            Resultado {
                status: Status::Ok,
                xml_retorno: crate::testes_sefin::evento_xml(chave, self.evento, 1),
                ..self.responder()
            }
        }

        async fn consultar_dps(&self, _id_dps: &str, _com_nota: bool) -> Resultado {
            self.responder()
        }

        async fn consultar_evento(&self, _chave: &str, _tipo: &str, _sequencia: u32) -> Resultado {
            unreachable!("os testes nao consultam evento")
        }

        async fn registrar_evento(
            &self,
            _tipo: &str,
            _chave: &str,
            _motivo: &str,
            _justificativa: &str,
        ) -> Resultado {
            unreachable!("os testes nao registram evento")
        }
    }

    fn bloquear<T>(futuro: impl Future<Output = T>) -> T {
        let mut futuro = std::pin::pin!(futuro);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = futuro.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    fn pedido_sem_numero() -> Value {
        let mut p: Value = serde_json::from_str(DPS).unwrap();
        p.as_object_mut().unwrap().remove("numero");
        p
    }

    #[test]
    fn completo_devolve_a_rejeicao_com_codigo_e_a_forma_json_continua_recusa() {
        let emissor = Gravador {
            status: Status::Rejeitada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        };
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-rejeitada");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let e = bloquear(emitir_pedido_completo(
            &emissor,
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!(e.resultado.status, Status::Rejeitada);
        assert_eq!(e.resultado.erros[0].codigo, "E0312");
        assert_eq!(e.numero_dps, Some(1));
        assert_eq!(e.guardada, None);
        // rejeitada nao gasta numero
        assert_eq!(notas.proximo_numero("1").unwrap(), 1);
        // a funcao de sempre continua devolvendo a recusa em texto
        let erro = bloquear(emitir_pedido(
            &emissor,
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap_err();
        assert!(matches!(erro, Erro::Recusa { campo, .. } if campo == "sefin"));
        assert_eq!(emissor.chamadas.load(Ordering::Relaxed), 2);
    }

    /// A nota pode existir: a DPS sem resposta fica anotada ate' a Sefin responder por ela.
    #[test]
    fn a_dps_sem_resposta_fica_na_pasta_ate_a_sefin_responder() {
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-sem-resposta");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let emitir = |status| {
            bloquear(emitir_pedido_completo(
                &Gravador::novo(status),
                pedido_sem_numero(),
                &emitente,
                60,
                Some(&notas),
            ))
            .unwrap()
            .sem_resposta
        };
        let conferir = |status, depois: i64| {
            let agora = chrono::Utc::now().timestamp() + depois;
            let l = bloquear(conferir_sem_resposta(
                &Gravador::novo(status),
                &notas,
                agora,
            ))
            .unwrap();
            l.into_iter().map(|(_, d)| d).collect::<Vec<_>>()
        };
        for s in [Status::Pendente, Status::Indisponivel, Status::Erro] {
            assert!(
                emitir(s).unwrap().contains("DPS 1/1 ficou anotada"),
                "{s:?}"
            );
        }
        let anotadas = notas.sem_resposta().unwrap();
        assert_eq!(anotadas.len(), 1, "a mesma DPS, uma anotacao so'");
        assert_eq!((anotadas[0].numero, anotadas[0].ambiente), (1, 2));
        // enquanto a Sefin nao responde, ou logo depois do envio, ela continua anotada
        assert_eq!(
            conferir(Status::Indisponivel, 9_999),
            [DestinoDaDps::SemResposta]
        );
        assert_eq!(conferir(Status::NaoEncontrada, 5), [DestinoDaDps::AindaNao]);
        assert_eq!(notas.sem_resposta().unwrap().len(), 1);
        // passado o tempo, a Sefin que nao a tem encerra o assunto, sem gastar o numero
        assert_eq!(
            conferir(Status::NaoEncontrada, 601),
            [DestinoDaDps::NaoEmitida]
        );
        assert!(notas.sem_resposta().unwrap().is_empty());
        assert_eq!(notas.proximo_numero("1").unwrap(), 1);
        // a que existia entra na pasta e gasta o numero
        emitir(Status::Pendente);
        assert_eq!(conferir(Status::Autorizada, 5), [DestinoDaDps::Emitida]);
        assert_eq!(notas.listar().unwrap().len(), 1);
        assert!(notas.sem_resposta().unwrap().is_empty());
        assert_eq!(notas.proximo_numero("1").unwrap(), 2);
        // a recusa do reenvio nao diz que a primeira tentativa nao virou nota: a anotacao dela volta
        emitir(Status::Pendente);
        let primeira = notas.sem_resposta().unwrap();
        assert_eq!(primeira[0].numero, 2);
        assert!(primeira[0].id_dps.starts_with("DPS") && primeira[0].id_dps.len() == 45);
        assert_eq!(emitir(Status::Rejeitada), None);
        assert_eq!(notas.sem_resposta().unwrap(), primeira);
        // autorizada, ela sai; e a recusada na primeira vez nao deixa nada
        assert_eq!(emitir(Status::Autorizada), None);
        assert!(notas.sem_resposta().unwrap().is_empty());
        assert_eq!(emitir(Status::Rejeitada), None);
        assert!(notas.sem_resposta().unwrap().is_empty());
        // a forma JSON diz qual foi
        let e = bloquear(emitir_pedido(
            &Gravador::novo(Status::Pendente),
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap_err();
        assert!(e.to_string().contains("DPS 1/3 ficou anotada"), "{e}");
    }

    /// O programa que morre esperando a resposta deixa a DPS anotada: ela pode ter virado nota.
    #[test]
    fn a_dps_se_anota_antes_do_envio() {
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-morto-no-meio");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let gravador = Gravador {
            nunca_responde: true,
            ..Gravador::novo(Status::Autorizada)
        };
        {
            let mut f = std::pin::pin!(emitir_pedido_completo(
                &gravador,
                pedido_sem_numero(),
                &emitente,
                60,
                Some(&notas),
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(f.as_mut().poll(&mut cx).is_pending());
        }
        assert_eq!(gravador.chamadas.load(Ordering::Relaxed), 1);
        assert_eq!(notas.sem_resposta().unwrap().len(), 1);
        // a que a montagem recusa nao se anota
        let mut ruim = pedido_sem_numero();
        ruim["serie"] = json!("2");
        ruim["servico"]["ctribnac"] = json!("1");
        assert!(bloquear(emitir_pedido_completo(
            &Gravador::novo(Status::Autorizada),
            ruim,
            &emitente,
            60,
            Some(&notas),
        ))
        .is_err());
        assert_eq!(notas.sem_resposta().unwrap().len(), 1);
    }

    /// Autorizada e fora da pasta: a anotacao fica, e a conferencia traz a nota.
    #[test]
    fn a_autorizada_que_nao_se_guardou_segue_anotada() {
        let pasta = PastaTemporaria::nova("pedido-nao-guardado");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let indice = pasta.caminho().join("indice.json");
        let gravador = Gravador {
            estraga: Some(indice),
            ..Gravador::novo(Status::Autorizada)
        };
        let emitente = Emitente::default();
        let pedido = pedido_sem_numero();
        let e = bloquear(emitir_pedido_completo(
            &gravador,
            pedido,
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!((e.guardada, e.aviso), (Some(false), Some(AVISO_PASTA)));
        // o XML ficou ao lado da lista estragada, e refaze-la o traz
        assert_eq!(notas.reindexar().unwrap().notas, 1);
        assert_eq!(notas.sem_resposta().unwrap().len(), 1);
        let l = bloquear(conferir_sem_resposta(
            &Gravador::novo(Status::Autorizada),
            &notas,
            0,
        ))
        .unwrap();
        assert_eq!(l[0].1, DestinoDaDps::Emitida);
        assert_eq!(notas.listar().unwrap().len(), 1);
        assert!(notas.sem_resposta().unwrap().is_empty());
    }

    /// A lista se le enquanto outra emissao anota e apaga: nem erro, nem DPS que nao existe.
    #[test]
    fn ler_as_anotadas_no_meio_de_outra_emissao() {
        let pasta = PastaTemporaria::nova("anotada-no-meio");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let uma = SemResposta {
            serie: "1".into(),
            numero: 7,
            ambiente: 2,
            ..SemResposta::default()
        };
        std::thread::scope(|s| {
            let outra = s.spawn(|| {
                for _ in 0..200 {
                    notas.anotar_sem_resposta(&uma).unwrap();
                    notas.esquecer_sem_resposta(&uma, None).unwrap();
                }
            });
            while !outra.is_finished() {
                for lida in notas.sem_resposta().unwrap() {
                    assert_eq!(lida, uma);
                }
            }
        });
        // o arquivo que esta la' e nao diz a DPS e' erro, e nao lista vazia
        let ruim = pasta.caminho().join("sem_resposta").join("1-8-teste.json");
        std::fs::write(ruim, "{}").unwrap();
        assert!(notas.sem_resposta().is_err());
    }

    /// A anotacao so' sai pela DPS que ela diz: nem a do outro ambiente, nem a que se anotou de novo enquanto a Sefin respondia.
    #[test]
    fn a_anotacao_de_outra_tentativa_nao_sai() {
        let pasta = PastaTemporaria::nova("anotacao-de-outra");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let uma = |ambiente, enviada_em| SemResposta {
            serie: "1".into(),
            numero: 7,
            ambiente,
            enviada_em,
            ..SemResposta::default()
        };
        assert_eq!(notas.anotar_sem_resposta(&uma(1, 10)).unwrap(), None);
        assert_eq!(notas.anotar_sem_resposta(&uma(2, 11)).unwrap(), None);
        notas.esquecer_sem_resposta(&uma(2, 11), None).unwrap();
        assert_eq!(notas.sem_resposta().unwrap(), [uma(1, 10)]);
        // reanotada no meio da conferencia
        let antes = notas.anotar_sem_resposta(&uma(1, 20)).unwrap();
        assert_eq!(antes, Some(uma(1, 10)));
        notas.esquecer_sem_resposta(&uma(1, 10), None).unwrap();
        assert_eq!(notas.sem_resposta().unwrap(), [uma(1, 20)]);
    }

    /// A enviada em producao nao se confere com a configuracao em testes: "nao encontrada" la' nao diz nada.
    #[test]
    fn a_dps_do_outro_ambiente_nao_se_confere() {
        let pasta = PastaTemporaria::nova("pedido-outro-ambiente");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        notas
            .anotar_sem_resposta(&SemResposta {
                serie: "1".into(),
                numero: 7,
                ambiente: 1,
                ..SemResposta::default()
            })
            .unwrap();
        let l = bloquear(conferir_sem_resposta(
            &Gravador::novo(Status::NaoEncontrada),
            &notas,
            99_999,
        ))
        .unwrap();
        assert_eq!(l[0].1, DestinoDaDps::OutroAmbiente);
        assert_eq!(notas.sem_resposta().unwrap().len(), 1);
    }

    #[test]
    fn completo_guarda_a_nota_autorizada_e_a_forma_json_diz_o_mesmo() {
        let emissor = Gravador {
            status: Status::Autorizada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        };
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-autorizada");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let e = bloquear(emitir_pedido_completo(
            &emissor,
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!(e.resultado.status, Status::Autorizada);
        assert_eq!(e.numero_dps, Some(1));
        assert_eq!(e.guardada, Some(true));
        assert_eq!(e.aviso, None);
        assert!(e.diferencas.is_empty());
        assert_eq!(notas.listar().unwrap().len(), 1);
        assert_eq!(notas.proximo_numero("1").unwrap(), 2);
        // a mesma DPS, na forma de sempre: JSON com `guardada` e `numero_dps`
        let json = bloquear(emitir_pedido(
            &emissor,
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!(json["guardada"], true);
        assert_eq!(json["numero_dps"], 2);
        assert_eq!(json["status"], "autorizada");
        // sem pasta de notas nao ha o que guardar
        let sem = bloquear(emitir_pedido_completo(
            &emissor,
            serde_json::from_str(DPS).unwrap(),
            &emitente,
            60,
            None,
        ))
        .unwrap();
        assert_eq!(sem.guardada, None);
        assert_eq!(sem.numero_dps, None);
    }

    /// A repeticao com a mesma chave de idempotencia (o 504 e o pedido de novo) sai com o MESMO numero de DPS: a Sefin
    /// devolve a nota que ja existe e nenhum numero novo e' gasto. Sem a chave, a repeticao pegava o numero seguinte.
    #[test]
    fn nfse_repetida_com_a_mesma_chave_usa_o_mesmo_numero() {
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-idem");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let emitir_com_chave = |emissor: &Gravador| {
            let i = crate::idempotencia::Idempotencia::tomar(
                Some(pasta.caminho()),
                "pedido-77",
                "emitir_nfse",
                &pedido_sem_numero(),
            )
            .unwrap();
            bloquear(i.valer_durante(emitir_pedido_completo(
                emissor,
                pedido_sem_numero(),
                &emitente,
                60,
                Some(&notas),
            )))
            .unwrap()
        };
        let e = emitir_com_chave(&Gravador {
            status: Status::Autorizada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        });
        assert_eq!(e.numero_dps, Some(1));
        let de_novo = emitir_com_chave(&recuperador());
        assert_eq!(de_novo.numero_dps, Some(1), "o mesmo numero de DPS");
        assert!(de_novo.resultado.recuperada);
        assert_eq!(notas.proximo_numero("1").unwrap(), 2, "um numero so'");
        // a primeira rejeitada (numero nao gasto) e a repeticao: tambem o mesmo numero
        let rej = Gravador {
            status: Status::Rejeitada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        };
        let i = crate::idempotencia::Idempotencia::tomar(
            Some(pasta.caminho()),
            "pedido-78",
            "emitir_nfse",
            &pedido_sem_numero(),
        )
        .unwrap();
        let r = bloquear(i.valer_durante(emitir_pedido_completo(
            &rej,
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        )))
        .unwrap();
        assert_eq!(r.numero_dps, Some(2));
        assert_eq!(i.anterior(), None);
    }

    /// Revisao cega 16/12: A (chave kA) rejeitada deixa o numero livre; B o toma e sai autorizada; a repeticao de A com kA
    /// mandava o numero de B e recebia a nota DELA. Agora a rejeicao tira o numero da chave e a repeticao reserva outro.
    #[test]
    fn repeticao_depois_da_rejeitada_nao_toma_o_numero_que_outra_nota_usou() {
        let emitente = Emitente::default();
        let pasta = PastaTemporaria::nova("pedido-idem-rejeitada");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let com_chave = |emissor: &Gravador| {
            let i = crate::idempotencia::Idempotencia::tomar(
                Some(pasta.caminho()),
                "pedido-a",
                "emitir_nfse",
                &pedido_sem_numero(),
            )
            .unwrap();
            bloquear(i.valer_durante(emitir_pedido_completo(
                emissor,
                pedido_sem_numero(),
                &emitente,
                60,
                Some(&notas),
            )))
            .unwrap()
        };
        let autorizada = || Gravador {
            status: Status::Autorizada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        };
        let a = com_chave(&Gravador {
            status: Status::Rejeitada,
            recuperada: false,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        });
        assert_eq!(a.numero_dps, Some(1));
        // B, sem chave, toma o numero que a rejeitada deixou livre
        let b = bloquear(emitir_pedido_completo(
            &autorizada(),
            pedido_sem_numero(),
            &emitente,
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!(b.numero_dps, Some(1));
        let de_novo = com_chave(&autorizada());
        assert_eq!(de_novo.numero_dps, Some(2), "nao reusa o numero de B");
    }

    fn recuperador() -> Gravador {
        Gravador {
            status: Status::Autorizada,
            recuperada: true,
            chamadas: AtomicUsize::new(0),
            nunca_responde: false,
            estraga: None,
            evento: "",
        }
    }

    #[test]
    fn a_nota_recuperada_que_nao_vale_mais_nao_passa_por_emitida() {
        for (evento, situacao, como) in [
            ("101101", Situacao::Cancelada, "cancelada"),
            ("105102", Situacao::Substituida, "substituida"),
        ] {
            let pasta = PastaTemporaria::nova("recuperada-sem-valor");
            let notas = Notas::abrir(pasta.caminho()).unwrap();
            let emissor = Gravador {
                evento,
                ..recuperador()
            };
            let emitir = || {
                bloquear(emitir_pedido_completo(
                    &emissor,
                    pedido_sem_numero(),
                    &Emitente::default(),
                    60,
                    Some(&notas),
                ))
                .unwrap()
            };
            let e = emitir();
            let difere = format!("situacao ({como})");
            assert_eq!(e.diferencas.last().copied(), Some(difere.as_str()));
            assert_eq!(
                e.resultado.frase,
                format!(
                    "A DPS 1/1 ja tinha gerado uma NFS-e, que esta {como}: a nota deste pedido NAO foi emitida. Emita de \
                     novo com outro numero."
                )
            );
            let guardadas = notas.listar().unwrap();
            assert_eq!(guardadas.len(), 1);
            assert_eq!(guardadas[0].situacao, situacao);
            assert_eq!(e.situacao, Some(situacao));
            // o numero andou: a proxima emissao ja' sai com o seguinte
            assert_eq!(notas.proximo_numero("1").unwrap(), 2);
            // o JSON diz o mesmo que o da consulta pela chave
            let json = bloquear(emitir_pedido(
                &emissor,
                serde_json::from_str(DPS).unwrap(),
                &Emitente::default(),
                60,
                None,
            ))
            .unwrap();
            assert_eq!(json["cancelada"], true);
        }
    }

    #[test]
    fn a_mesma_chave_so_refaz_a_nota_sem_valor_que_nao_pode_ser_a_dela() {
        let emitir = |pasta: &PastaTemporaria, notas: &Notas, emissor: &Gravador| {
            let i = crate::idempotencia::Idempotencia::tomar(
                Some(pasta.caminho()),
                "pedido-c",
                "emitir_nfse",
                &pedido_sem_numero(),
            )
            .unwrap();
            bloquear(i.valer_durante(emitir_pedido_completo(
                emissor,
                pedido_sem_numero(),
                &Emitente::default(),
                60,
                Some(notas),
            )))
            .unwrap()
        };
        let cancelada = || Gravador {
            evento: "101101",
            ..recuperador()
        };
        let nova = || Gravador {
            recuperada: false,
            ..recuperador()
        };
        // pasta nova, numero de uma nota antiga ja' cancelada: a repeticao sai com o seguinte
        let pasta = PastaTemporaria::nova("idem-sem-valor");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let e = emitir(&pasta, &notas, &cancelada());
        assert_eq!((e.numero_dps, e.aviso), (Some(1), None));
        assert!(e.resultado.frase.ends_with("com outro numero."));
        assert_eq!(emitir(&pasta, &notas, &nova()).numero_dps, Some(2));

        // a 1a chamada ficou sem resposta e a nota dela foi cancelada: a repeticao nao emite outra sozinha
        let pasta = PastaTemporaria::nova("idem-cancelada-depois");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        emitir(
            &pasta,
            &notas,
            &Gravador {
                status: Status::Pendente,
                ..nova()
            },
        );
        for _ in 0..2 {
            let e = emitir(&pasta, &notas, &cancelada());
            assert_eq!(e.numero_dps, Some(1));
            assert!(e
                .resultado
                .frase
                .ends_with("use OUTRA chave de idempotencia."));
        }
    }

    #[test]
    fn sem_poder_conferir_o_cancelamento_a_nota_recuperada_sai_com_aviso() {
        let pasta = PastaTemporaria::nova("recuperada-sem-conferir");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let emissor = Gravador {
            evento: "?",
            ..recuperador()
        };
        let e = bloquear(emitir_pedido_completo(
            &emissor,
            pedido_sem_numero(),
            &Emitente::default(),
            60,
            Some(&notas),
        ))
        .unwrap();
        assert_eq!(e.situacao, None);
        assert_eq!(e.aviso, Some(AVISO_SEM_CONFERIR));
        assert_eq!(e.guardada, Some(true));
        // a pasta que nao grava nao esconde este aviso, nem chama de autorizada a que esta cancelada
        for (evento, aviso) in [
            ("?", AVISO_SEM_CONFERIR_NEM_GUARDAR),
            ("101101", AVISO_PASTA_SEM_VALOR),
        ] {
            let outra = PastaTemporaria::nova("recuperada-sem-guardar");
            let estragada = Gravador {
                evento,
                estraga: Some(outra.caminho().join("indice.json")),
                ..recuperador()
            };
            let e = bloquear(emitir_pedido_completo(
                &estragada,
                pedido_sem_numero(),
                &Emitente::default(),
                60,
                Some(&Notas::abrir(outra.caminho()).unwrap()),
            ))
            .unwrap();
            assert_eq!((e.guardada, e.aviso), (Some(false), Some(aviso)));
        }
        let json = bloquear(emitir_pedido(
            &emissor,
            serde_json::from_str(DPS).unwrap(),
            &Emitente::default(),
            60,
            None,
        ))
        .unwrap();
        assert!(json["cancelada"].is_null() && json.get("cancelada").is_some());
        assert_eq!(json["aviso"], AVISO_SEM_CONFERIR);
    }

    #[test]
    fn a_nota_recuperada_que_vale_segue_como_antes() {
        let pasta = PastaTemporaria::nova("recuperada-que-vale");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let e = bloquear(emitir_pedido_completo(
            &recuperador(),
            pedido_sem_numero(),
            &Emitente::default(),
            60,
            Some(&notas),
        ))
        .unwrap();
        assert!(!e.diferencas.iter().any(|d| d.contains("situacao")));
        assert_eq!((e.situacao, e.aviso), (Some(Situacao::Autorizada), None));
        // ela vale, mas nao e' a deste pedido (a nota de exemplo tem outro tomador), e o numero ja avancou
        assert!(
            e.resultado.frase.contains("NAO foi emitida")
                && e.resultado.frase.contains("ja avancou"),
            "{}",
            e.resultado.frase
        );
        assert_eq!(notas.listar().unwrap()[0].situacao, Situacao::Autorizada);
    }

    #[test]
    fn nota_recuperada_com_outros_dados_diz_em_que_difere() {
        let emissor = recuperador();
        let emitente = Emitente::default();
        // o pedido de exemplo nao e' a nota de exemplo: tomador, valor, servico e competencia sao outros
        let pedido: Value = serde_json::from_str(DPS).unwrap();
        let e = bloquear(emitir_pedido_completo(
            &emissor,
            pedido.clone(),
            &emitente,
            60,
            None,
        ))
        .unwrap();
        assert!(e.resultado.recuperada);
        assert_eq!(
            e.diferencas,
            [
                "tomador",
                "valor do servico",
                "codigo do servico",
                "competencia"
            ]
        );
        let json = bloquear(emitir_pedido(&emissor, pedido, &emitente, 60, None)).unwrap();
        assert_eq!(json["recuperada"], true);
        assert_eq!(json["recuperada_difere"][0], "tomador");
        assert_eq!(json["recuperada_difere"].as_array().unwrap().len(), 4);
        // a nota deste pedido nao saiu: a frase e o resultado dizem isso, e nao so' um campo no meio da resposta
        let frase = json["frase"].as_str().unwrap();
        assert!(frase.contains("NAO foi emitida"), "{frase}");
        assert!(matches!(nao_e_a_do_pedido(&json), Some(Erro::Conflito(_))));
        assert!(nao_e_a_do_pedido(&json!({"recuperada": true})).is_none());
    }

    /// Com a pasta voltada de uma copia antiga o numero se repete, e a mensalidade deste mes "saia" como
    /// a nota do mes passado. A segunda tentativa da mesma nota, dias depois, continua sendo a mesma.
    #[test]
    fn a_nota_de_antes_da_primeira_tentativa_nao_e_a_deste_pedido() {
        let dia = |t: &str| chrono::DateTime::parse_from_rfc3339(t).unwrap().timestamp();
        assert!(anterior_a("2026-11-30", dia("2026-12-31T10:00:00-03:00")));
        assert!(!anterior_a("2026-12-30", dia("2026-12-31T00:05:00-03:00")));
        assert!(!anterior_a("2026-12-31", dia("2026-12-31T10:00:00-03:00")));
        assert!(!anterior_a("", dia("2026-12-31T10:00:00-03:00")));

        let pasta = PastaTemporaria::nova("copia-antiga");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let mut pedido = pedido_sem_numero();
        pedido.as_object_mut().unwrap().remove("competencia");
        let e = bloquear(emitir_pedido_completo(
            &recuperador(),
            pedido,
            &Emitente::default(),
            60,
            Some(&notas),
        ))
        .unwrap();
        assert!(e.diferencas.contains(&"competencia"), "{:?}", e.diferencas);
        // o mesmo numero pedido de novo, com a nota ja' na pasta, e' o mesmo pedido: dizer que ela nao saiu faz emitir outra
        assert_eq!(e.guardada, Some(true));
        let mut pedido = pedido_sem_numero();
        pedido.as_object_mut().unwrap().remove("competencia");
        pedido["numero"] = json!(1);
        let e = bloquear(emitir_pedido_completo(
            &recuperador(),
            pedido,
            &Emitente::default(),
            60,
            Some(&notas),
        ))
        .unwrap();
        assert!(!e.diferencas.contains(&"competencia"), "{:?}", e.diferencas);
    }

    /// A venda A ficou sem resposta com a DPS 1; a venda B, com outra chave, nao pode tomar a DPS 1 (a
    /// Sefin devolveria uma nota so' para as duas). Quem emite sem chave repete o numero de proposito.
    #[test]
    fn o_numero_sem_resposta_de_um_pedido_com_chave_nao_vai_para_outro() {
        let pasta = PastaTemporaria::nova("gemeas");
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let serie = serie_do_pedido(&pedido_sem_numero());
        let com_chave = |chave: &str, status: Status| {
            let i = idempotencia::Idempotencia::tomar(
                Some(pasta.caminho()),
                chave,
                "emitir_nfse",
                &json!({"venda": 1}),
            )
            .unwrap();
            let emissor = Gravador::novo(status);
            bloquear(i.valer_durante(emitir_pedido_completo(
                &emissor,
                pedido_sem_numero(),
                &Emitente::default(),
                60,
                Some(&notas),
            )))
            .unwrap()
            .numero_dps
        };
        assert_eq!(com_chave("venda-a", Status::Pendente), Some(1));
        assert_eq!(com_chave("venda-b", Status::Autorizada), Some(2));
        assert_eq!(com_chave("venda-a", Status::Pendente), Some(1));
        assert_eq!(notas.sem_resposta().unwrap()[0].numero, 1);
        // quem emite sem chave repete a DPS 1, e ela continua a ser da venda A
        let sem_chave = bloquear(emitir_pedido_completo(
            &Gravador::novo(Status::Pendente),
            {
                let mut p = pedido_sem_numero();
                p["numero"] = json!(1);
                p
            },
            &Emitente::default(),
            60,
            Some(&notas),
        ))
        .unwrap();
        assert!(sem_chave.sem_resposta.is_some());
        let de_quem = notas.sem_resposta().unwrap()[0].pedido.clone();
        assert!(!de_quem.is_empty(), "a anotacao perdeu de quem e'");
        assert!(notas.e_de_outro_pedido(&serie, 1, 2, "venda-c").unwrap());
        let outra = PastaTemporaria::nova("gemeas-sem-chave");
        let notas = Notas::abrir(outra.caminho()).unwrap();
        notas
            .anotar_sem_resposta(&SemResposta {
                serie: serie.clone(),
                numero: 1,
                ambiente: 2,
                ..SemResposta::default()
            })
            .unwrap();
        assert_eq!(notas.reservar_numero(&serie).unwrap().numero, 1);
    }

    /// A venda que ficou sem resposta, refeita sem a chave (ou por quem nao a tem): sai com o MESMO numero, e a Sefin devolve a
    /// nota que ja' existe. Com o seguinte, saia a segunda nota.
    #[test]
    fn a_venda_sem_resposta_refeita_sem_a_chave_nao_sai_em_dobro() {
        for primeira_com_chave in [true, false] {
            let pasta = PastaTemporaria::nova("refeita-sem-chave");
            let caminho = pasta.caminho();
            let notas = Notas::abrir(caminho).unwrap();
            let emitir = |status: Status| {
                let emissor = Gravador::novo(status);
                async move {
                    emitir_pedido_completo(
                        &emissor,
                        pedido_sem_numero(),
                        &Emitente::default(),
                        60,
                        Some(&Notas::abrir(caminho).unwrap()),
                    )
                    .await
                    .unwrap()
                    .numero_dps
                }
            };
            let primeira = if primeira_com_chave {
                let i = idempotencia::Idempotencia::tomar(
                    Some(pasta.caminho()),
                    "venda-a",
                    "emitir_nfse",
                    &json!({"venda": 1}),
                )
                .unwrap();
                bloquear(i.valer_durante(emitir(Status::Pendente)))
            } else {
                bloquear(emitir(Status::Pendente))
            };
            assert_eq!(primeira, Some(1));
            assert_eq!(bloquear(emitir(Status::Pendente)), Some(1));
            // com outra nota ja' emitida depois, a proxima e' sempre um numero novo: a mensalidade de dezembro, igual a' de
            // novembro que ficou sem resposta, tem de sair
            let serie = serie_do_pedido(&pedido_sem_numero());
            notas.confirmar_numero(&serie, 2).unwrap();
            assert_eq!(bloquear(emitir(Status::Pendente)), Some(3));
        }
    }

    #[test]
    fn a_mesma_nota_escrita_de_outro_jeito_nao_acusa_diferenca() {
        let nfse = ler_nfse(&nfse_valida()).unwrap();
        // os dados da nota de exemplo com mascara, virgula e zero a direita
        let enviado = Enviado {
            nome: String::new(),
            tomador: documento("33.444.555/0001-72"),
            valor: "12,450".into(),
            servico: so_digitos("01.03.01"),
            competencia: Some("2026-09-23".into()),
        };
        assert!(enviado.diferencas(&nfse).is_empty());
        // sem competencia no pedido (vale a de hoje), ela nao entra na comparacao
        let sem = Enviado {
            competencia: None,
            ..enviado
        };
        assert!(sem.diferencas(&nfse).is_empty());
        // um centavo a mais ja e' outra nota
        let outro_valor = Enviado {
            valor: "12.46".into(),
            ..sem
        };
        assert_eq!(outro_valor.diferencas(&nfse), ["valor do servico"]);
        // o CNPJ alfanumerico nao perde as letras na comparacao
        assert_eq!(documento("12.abc.345/01de-35"), "12ABC34501DE35");
        let alfanumerico = Enviado {
            tomador: documento("12.ABC.345/01DE-35"),
            ..outro_valor
        };
        assert_eq!(
            alfanumerico.diferencas(&nfse),
            ["tomador", "valor do servico"]
        );
        // sem documento dos dois lados, o nome diz quem e'
        let de_fora = Nfse {
            tomador_documento: String::new(),
            tomador_nome: "John  Smith".into(),
            ..nfse
        };
        let para = |nome: &str| Enviado {
            nome: nome.into(),
            tomador: String::new(),
            valor: de_fora.valor_servico.clone(),
            servico: so_digitos(&de_fora.ctribnac),
            competencia: None,
        };
        assert!(para("John Smith").diferencas(&de_fora).is_empty());
        assert_eq!(para("Jane Doe").diferencas(&de_fora), ["tomador"]);
    }

    #[test]
    fn centavos_le_o_valor_escrito_de_varios_jeitos() {
        assert_eq!(centavos("150"), Some(15_000));
        assert_eq!(centavos("150.5"), Some(15_050));
        assert_eq!(centavos(" 150,50 "), Some(15_050));
        assert_eq!(centavos("12,450"), Some(1_245));
        assert_eq!(centavos("150.50"), Some(15_050));
        assert_eq!(centavos("0.07"), Some(7));
        // ponto com 3 casas e' milhar no costume brasileiro: ambiguo, recusado
        for ruim in ["", "abc", "1.234", "10.000", "12.450", ".5", "1.2.3", "-1"] {
            assert_eq!(centavos(ruim), None, "{ruim}");
        }
    }

    /// Um emissor que so' cancela e consulta: responde o `status` dado e conta as chamadas.
    struct DeCancelamento {
        status: Status,
        cancelamentos: AtomicUsize,
        cancelada: Status,
    }

    #[async_trait]
    impl Emissor for DeCancelamento {
        fn ambiente(&self) -> u8 {
            2
        }

        async fn emitir(&self, _dps: &Dps) -> Resultado {
            unreachable!("esses testes nao emitem")
        }

        async fn consultar(&self, _chave: &str) -> Resultado {
            let xml = nfse_valida();
            let nfse = ler_nfse(&xml).unwrap();
            let mut r = resposta(Status::Autorizada);
            r.chave = nfse.chave.clone();
            r.nfse = Some(nfse);
            r.xml_retorno = xml;
            r
        }

        async fn cancelar(&self, chave: &str, _motivo: &str, _justificativa: &str) -> Resultado {
            self.cancelamentos.fetch_add(1, Ordering::Relaxed);
            let mut r = resposta(self.status);
            if self.status == Status::Registrado {
                r.xml_retorno = crate::testes_sefin::evento_xml(chave, "101101", 1);
            }
            if self.status == Status::Rejeitada {
                r.erros = vec![Mensagem {
                    codigo: "E0001".into(),
                    descricao: "recusado".into(),
                    complemento: String::new(),
                }];
            }
            r
        }

        async fn cancelada(&self, chave: &str) -> Resultado {
            let mut r = resposta(self.cancelada);
            if self.cancelada == Status::Ok {
                r.xml_retorno = crate::testes_sefin::evento_xml(chave, "101101", 1);
            }
            r
        }

        async fn consultar_dps(&self, _id_dps: &str, _com_nota: bool) -> Resultado {
            unreachable!("os testes nao consultam a DPS")
        }

        async fn consultar_evento(&self, _chave: &str, _tipo: &str, _sequencia: u32) -> Resultado {
            unreachable!("os testes nao consultam evento")
        }

        async fn registrar_evento(
            &self,
            _tipo: &str,
            _chave: &str,
            _motivo: &str,
            _justificativa: &str,
        ) -> Resultado {
            unreachable!("os testes nao registram evento")
        }
    }

    fn resposta(status: Status) -> Resultado {
        Resultado {
            status,
            frase: "resposta de teste".into(),
            chave: String::new(),
            id_dps: String::new(),
            nfse: None,
            xml_assinado: String::new(),
            xml_retorno: String::new(),
            erros: vec![],
            alertas: vec![],
            http: 200,
            recuperada: false,
            corpo: None,
            detalhe: String::new(),
        }
    }

    fn pasta_com_a_nota(rotulo: &str) -> (PastaTemporaria, Notas, String) {
        let pasta = PastaTemporaria::nova(rotulo);
        let notas = Notas::abrir(pasta.caminho()).unwrap();
        let xml = nfse_valida();
        let nfse = ler_nfse(&xml).unwrap();
        notas.guardar(&Registro::da_nfse(&nfse), &xml).unwrap();
        (pasta, notas, nfse.chave)
    }

    #[test]
    fn cancelar_completo_so_marca_a_pasta_quando_o_cancelamento_foi_registrado() {
        for (status, marca) in [
            (Status::Registrado, Some(true)),
            (Status::Rejeitada, None),
            (Status::Pendente, None),
            (Status::Indisponivel, None),
        ] {
            let (_pasta, notas, chave) = pasta_com_a_nota("cancelar-completo");
            let emissor = DeCancelamento {
                status,
                cancelamentos: AtomicUsize::new(0),
                cancelada: Status::NaoEncontrada,
            };
            let c = bloquear(cancelar_pedido_completo(
                &emissor,
                &chave,
                "1",
                "justificativa de teste",
                Some(&notas),
            ));
            assert_eq!(c.resultado.status, status);
            assert_eq!(c.marcada, marca, "{status:?}");
            let situacao = notas.listar().unwrap()[0].situacao;
            assert_eq!(
                situacao == crate::notas::Situacao::Cancelada,
                marca == Some(true),
                "{status:?}"
            );
            // o evento registrado fica guardado ao lado da nota: e' a prova que vai no pacote do mes
            assert_eq!(
                notas
                    .tem_evento_de_cancelamento(&notas.listar().unwrap()[0])
                    .unwrap(),
                marca == Some(true),
                "{status:?}"
            );
            assert_eq!(emissor.cancelamentos.load(Ordering::Relaxed), 1);
            // a forma JSON de sempre: so' o registrado e' sucesso
            let json = bloquear(cancelar_pedido(
                &emissor,
                &chave,
                "1",
                "justificativa de teste",
                None,
            ));
            assert_eq!(json.is_ok(), status == Status::Registrado, "{status:?}");
        }
        // recusa de evento repetido com a nota JA cancelada: o desfecho e' "registrado", e a pasta e' marcada
        let (_pasta, notas, chave) = pasta_com_a_nota("cancelar-repetido");
        let repetido = DeCancelamento {
            status: Status::Rejeitada,
            cancelamentos: AtomicUsize::new(0),
            cancelada: Status::Ok,
        };
        let c = bloquear(cancelar_pedido_completo(
            &repetido,
            &chave,
            "1",
            "justificativa de teste",
            Some(&notas),
        ));
        assert_eq!(c.resultado.status, Status::Registrado);
        assert!(c.resultado.recuperada);
        assert!(c.resultado.erros.is_empty());
        assert_eq!(c.resultado.alertas[0].codigo, "E0001");
        assert_eq!((c.marcada, c.sem_conferir), (Some(true), false));
        assert_eq!(
            notas.listar().unwrap()[0].situacao,
            crate::notas::Situacao::Cancelada
        );
        assert!(notas
            .tem_evento_de_cancelamento(&notas.listar().unwrap()[0])
            .unwrap());
        let json = bloquear(cancelar_pedido(
            &repetido,
            &chave,
            "1",
            "justificativa de teste",
            None,
        ))
        .unwrap();
        assert_eq!(json["status"], "registrado");
        assert_eq!(json["recuperada"], true);
        // a Sefin recusou e nao respondeu se a nota ja' estava cancelada: a recusa sozinha diria que ela vale
        for cancelada in [Status::Pendente, Status::Indisponivel, Status::Erro] {
            let (_pasta, notas, chave) = pasta_com_a_nota("cancelar-sem-conferir");
            let emissor = DeCancelamento {
                status: Status::Rejeitada,
                cancelamentos: AtomicUsize::new(0),
                cancelada,
            };
            let c = bloquear(cancelar_pedido_completo(
                &emissor,
                &chave,
                "1",
                "justificativa de teste",
                Some(&notas),
            ));
            assert_eq!((c.resultado.status, c.marcada), (Status::Rejeitada, None));
            assert!(c.sem_conferir);
            assert_eq!(c.resultado.erros.len(), 1, "so' o que a Sefin disse");
            let e = bloquear(cancelar_pedido(
                &emissor,
                &chave,
                "1",
                "justificativa de teste",
                Some(&notas),
            ))
            .unwrap_err();
            assert!(e.mensagem().contains("consulte a nota"), "{e:?}");
            assert!(e.mensagem().contains("E0001"), "{e:?}");
        }
        // a chave colada com espacos e pontos marca a nota da pasta
        let (_pasta, notas, chave) = pasta_com_a_nota("cancelar-colada");
        let c = bloquear(cancelar_pedido_completo(
            &repetido,
            &format!("{} {}.", &chave[..7], &chave[7..]),
            "1",
            "justificativa de teste",
            Some(&notas),
        ));
        assert_eq!(c.marcada, Some(true));
        // nota fora da pasta: o cancelamento vale, a marca nao
        let (_pasta, notas, _) = pasta_com_a_nota("cancelar-fora");
        let emissor = DeCancelamento {
            status: Status::Registrado,
            cancelamentos: AtomicUsize::new(0),
            cancelada: Status::NaoEncontrada,
        };
        let outra =
            rustnf::chave_dfe::montar_nfse(1_400_159, "11222333000181", 77, "2609", Some(1), 2)
                .unwrap();
        let c = bloquear(cancelar_pedido_completo(
            &emissor,
            &outra,
            "1",
            "justificativa de teste",
            Some(&notas),
        ));
        assert_eq!(c.marcada, Some(false));
    }

    #[test]
    fn consultar_completa_diz_se_a_nota_achada_esta_cancelada() {
        for (cancelada, esperado) in [
            (Status::Ok, Some(true)),
            (Status::NaoEncontrada, Some(false)),
            (Status::Pendente, None),
            (Status::Erro, None),
        ] {
            let emissor = DeCancelamento {
                status: Status::Registrado,
                cancelamentos: AtomicUsize::new(0),
                cancelada,
            };
            let c = bloquear(crate::emissao::consultar_completa(&emissor, "x"));
            assert_eq!(c.resultado.status, Status::Autorizada);
            assert!(c.resultado.nfse.is_some());
            assert_eq!(c.cancelada, esperado, "{cancelada:?}");
        }
    }
}
