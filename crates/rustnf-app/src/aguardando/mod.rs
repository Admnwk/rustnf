// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pedidos que esperam a confirmacao de uma pessoa.
//!
//! O agente de IA (ou qualquer chamador com o token de preparar) PEDE; o programa confere, guarda o pedido aqui e
//! devolve a previa; so' uma pessoa, por um canal que o token de preparar nao alcanca, confirma ou recusa.
//!
//! ```text
//! <pasta>/aguardando/<id>.json   um pedido: a acao, os argumentos JA RESOLVIDOS, a previa, quem pediu, os prazos e o estado
//! ```
//!
//! Estados: `aguardando` -> `executando` -> `confirmado` ou `falhou`; `aguardando` -> `recusado`; `aguardando`
//! vencido -> `expirado`. O estado muda sempre com a trava da pasta de notas na mao, e a passagem de `aguardando`
//! para `executando` e' gravada ANTES de qualquer chamada de rede: confirmar duas vezes, ou em paralelo, so' deixa
//! passar uma. Quem chega com o pedido ja em `executando` e' recusado, a menos que ele esteja parado ha mais de
//! [`ABANDONADO_MINUTOS`] (o processo caiu no meio): ai o chamador decide se pode repetir ([`Reserva`]).
//!
//! Os argumentos guardam o pedido ja com o cadastro aplicado: mudar o cadastro depois nao muda o pedido. O que so'
//! existe na hora (numero da DPS ou da NF-e, data de emissao) nao fica aqui: sai na confirmacao, como na emissao
//! direta. O `id` tem 16 caracteres hexadecimais sorteados do sistema e nao leva dado de pessoa.
//!
//! Nome: `pendentes_nfce` e `retomar_pendentes_*` sao outra coisa (contingencia); aqui e' sempre "aguardando".

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::atomico;
use crate::erro::Erro;
use crate::notas::trava::Trava;

/// Executando ha mais que isto = o processo caiu no meio.
pub const ABANDONADO_MINUTOS: i64 = 10;

/// Estado de um pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Estado {
    /// Esperando a pessoa.
    Aguardando,
    /// Confirmado, a chamada a Sefin/SEFAZ em andamento.
    Executando,
    /// Executado; o resultado esta no pedido.
    Confirmado,
    /// A pessoa recusou.
    Recusado,
    /// Passou da validade sem decisao.
    Expirado,
    /// A execucao deu erro (ou foi interrompida): o pedido nao vale mais.
    Falhou,
}

impl Estado {
    /// O texto do estado.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Aguardando => "aguardando",
            Self::Executando => "executando",
            Self::Confirmado => "confirmado",
            Self::Recusado => "recusado",
            Self::Expirado => "expirado",
            Self::Falhou => "falhou",
        }
    }

    /// O pedido acabou (nada mais muda nele)?
    #[must_use]
    pub fn encerrado(self) -> bool {
        !matches!(self, Self::Aguardando | Self::Executando)
    }
}

/// Quem pediu, como foi declarado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origem {
    /// `cli`, `http` ou `mcp`.
    pub face: String,
    /// `leitura`, `preparar` ou `emitir`; nunca o token.
    pub perfil: String,
    /// O nome DECLARADO pelo chamador (vazio = nao declarou).
    pub solicitante: String,
}

/// O pedido guardado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aguardando {
    /// O identificador.
    pub id: String,
    /// A acao (`emitir_nfse`, `cancelar_nfe`...).
    pub acao: String,
    /// Os argumentos da acao, ja resolvidos.
    pub argumentos: Value,
    /// `producao` ou `homologacao`/`restrita`, como o emissor informa; vazio se nao se sabe.
    pub ambiente: String,
    /// Os dados de quem emite, como iam na nota (o `documento` inteiro, o regime, a inscricao, o endereco): a confirmacao os
    /// compara com os de agora. A previa so' mostra o nome e o documento mascarado. Nulo nos pedidos de antes deste campo.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub emissor: Value,
    /// A previa que a pessoa ve antes de confirmar.
    pub previa: Value,
    /// Quem pediu.
    pub pediu: Origem,
    /// Quando foi criado (UTC, RFC 3339).
    pub criado_em: String,
    /// Ate quando vale (UTC, RFC 3339).
    pub valido_ate: String,
    /// Estado.
    pub estado: Estado,
    /// Quando a execucao comecou (so' em `executando`, `confirmado` e `falhou`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executando_desde: Option<String>,
    /// O resultado da execucao (em `confirmado`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resultado: Option<Value>,
    /// A chave ou o numero da nota, quando a execucao devolveu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento: Option<String>,
    /// O motivo da recusa (em `recusado`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo: Option<String>,
    /// Quem decidiu (confirmou ou recusou), como declarado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decidido_por: Option<String>,
    /// Quando decidiu (UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decidido_em: Option<String>,
    /// O erro da execucao (em `falhou`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erro: Option<String>,
    /// O resumo da chave de idempotencia que criou o pedido (vazio = sem chave).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chave_do_pedido: String,
}

impl Aguardando {
    /// `executando` ha' mais de [`ABANDONADO_MINUTOS`]: quem confirmava caiu no meio, e ninguem vai trazer o resultado.
    #[must_use]
    pub fn abandonado(&self, agora: DateTime<Utc>) -> bool {
        self.estado == Estado::Executando
            && self
                .executando_desde
                .as_deref()
                .and_then(instante)
                .is_none_or(|desde| agora - desde >= Duration::minutes(ABANDONADO_MINUTOS))
    }
}

/// Dados de um pedido novo.
#[derive(Debug, Clone)]
pub struct Novo {
    /// A acao.
    pub acao: String,
    /// Os argumentos ja resolvidos.
    pub argumentos: Value,
    /// O ambiente.
    pub ambiente: String,
    /// Os dados de quem emite (o `documento` e o que mais for na nota).
    pub emissor: Value,
    /// A previa.
    pub previa: Value,
    /// Quem pediu.
    pub pediu: Origem,
}

/// O que o pedido de execucao encontrou.
#[derive(Debug, Clone, PartialEq)]
pub enum Reserva {
    /// Era `aguardando` e vigente: agora e' `executando`.
    Nova(Aguardando),
    /// Estava `executando` ha tempo demais e `pode_repetir` foi pedido: o relogio foi renovado.
    Repetida(Aguardando),
}

/// A pasta dos pedidos aguardando.
#[derive(Debug, Clone)]
pub struct Armazem {
    raiz: PathBuf,
}

fn texto_do_instante(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn instante(texto: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(texto)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn recusa(texto: &str) -> Erro {
    Erro::Entrada(texto.to_string())
}

/// O `id` tem a forma que o programa gera (16 hexadecimais minusculos)? Nada de fora vira pedaco de caminho.
fn id_valido(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn novo_id() -> String {
    rustnf::aleatorio::bytes::<8>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Armazem {
    /// Os pedidos da pasta de notas `raiz`.
    #[must_use]
    pub fn abrir(raiz: impl AsRef<Path>) -> Self {
        Self {
            raiz: raiz.as_ref().to_path_buf(),
        }
    }

    fn pasta(&self) -> PathBuf {
        self.raiz.join("aguardando")
    }

    fn arquivo(&self, id: &str) -> Result<PathBuf, Erro> {
        if !id_valido(id) {
            return Err(recusa("id do pedido inválido"));
        }
        Ok(self.pasta().join(format!("{id}.json")))
    }

    fn ler_arquivo(&self, id: &str) -> Result<Aguardando, Erro> {
        let c = self.arquivo(id)?;
        let texto = crate::disco::read_to_string(&c).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Erro::NaoEncontrada("não há pedido aguardando com esse id".into())
            } else {
                Erro::Interno
            }
        })?;
        serde_json::from_str(&texto)
            .map_err(|_| Erro::Entrada(format!("o pedido aguardando {id} está ilegível")))
    }

    fn gravar(&self, a: &Aguardando) -> Result<(), Erro> {
        let bytes = serde_json::to_vec_pretty(a).map_err(|_| Erro::Interno)?;
        atomico::gravar(&self.arquivo(&a.id)?, &bytes).map_err(|_| Erro::Interno)
    }

    /// Vencido e ainda `aguardando`: passa a `expirado` (grava).
    fn vencer(&self, a: &mut Aguardando, agora: DateTime<Utc>) -> Result<bool, Erro> {
        let vencido = a.estado == Estado::Aguardando
            && instante(&a.valido_ate).is_none_or(|limite| agora >= limite);
        if vencido {
            a.estado = Estado::Expirado;
            a.decidido_em = Some(texto_do_instante(agora));
            self.gravar(a)?;
        }
        Ok(vencido)
    }

    /// Guarda um pedido novo, valido por `validade_horas`, com o resumo da chave de idempotencia em curso
    /// ([`crate::idempotencia::Idempotencia::valer_durante`]): confirmado, a DPS dele nao toma o numero sem resposta de outra.
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se nao der para gravar.
    pub fn criar(
        &self,
        novo: Novo,
        validade_horas: u32,
        agora: DateTime<Utc>,
    ) -> Result<Aguardando, Erro> {
        let a = Aguardando {
            id: novo_id(),
            acao: novo.acao,
            argumentos: novo.argumentos,
            ambiente: novo.ambiente,
            emissor: novo.emissor,
            previa: novo.previa,
            pediu: novo.pediu,
            criado_em: texto_do_instante(agora),
            valido_ate: texto_do_instante(agora + Duration::hours(i64::from(validade_horas))),
            estado: Estado::Aguardando,
            executando_desde: None,
            resultado: None,
            documento: None,
            motivo: None,
            decidido_por: None,
            decidido_em: None,
            erro: None,
            // CALADO-OK: sem chave em curso o pedido nasce sem ela, e a DPS dele segue a regra de quem emite sem chave
            chave_do_pedido: crate::idempotencia::em_curso().unwrap_or_default(),
        };
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        self.gravar(&a)?;
        Ok(a)
    }

    /// O pedido ainda pode virar nota, ou ja virou? So' o recusado e o vencido nao podem. So' le: quem marca o vencido, e o
    /// registra, e' [`Armazem::ler`].
    ///
    /// # Errors
    ///
    /// Como [`Armazem::ler`].
    pub(crate) fn ainda_vale(&self, id: &str, agora: DateTime<Utc>) -> Result<bool, Erro> {
        let a = self.ler_arquivo(id)?;
        Ok(match a.estado {
            Estado::Recusado | Estado::Expirado => false,
            Estado::Aguardando => instante(&a.valido_ate).is_some_and(|limite| agora < limite),
            _ => true,
        })
    }

    /// O estado do pedido agora, sem gravar o vencimento: quem o grava tem de levar a linha dele ao registro.
    ///
    /// # Errors
    ///
    /// Como [`Armazem::ler`].
    pub(crate) fn estado_agora(&self, id: &str, agora: DateTime<Utc>) -> Result<Estado, Erro> {
        let a = self.ler_arquivo(id)?;
        let vencido = a.estado == Estado::Aguardando
            && instante(&a.valido_ate).is_none_or(|limite| agora >= limite);
        Ok(if vencido { Estado::Expirado } else { a.estado })
    }

    /// Le um pedido; o vencido vira `expirado` (e a segunda saida diz se acabou de expirar agora).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] com id invalido; [`Erro::NaoEncontrada`] sem o pedido.
    pub fn ler(&self, id: &str, agora: DateTime<Utc>) -> Result<(Aguardando, bool), Erro> {
        let mut a = self.ler_arquivo(id)?;
        if a.estado != Estado::Aguardando {
            return Ok((a, false));
        }
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a2 = self.ler_arquivo(id)?;
        let acabou = self.vencer(&mut a2, agora)?;
        a = a2;
        Ok((a, acabou))
    }

    /// Todos os pedidos, do mais novo para o mais antigo; os vencidos viram `expirado`. A segunda saida lista os
    /// que expiraram agora (para o registro).
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se a pasta nao puder ser lida.
    pub fn listar(&self, agora: DateTime<Utc>) -> Result<(Vec<Aguardando>, Vec<Aguardando>), Erro> {
        let (todos, expirados, ilegiveis) = self.varrer(agora)?;
        if !ilegiveis.is_empty() {
            // nunca some calado: a lista recusa dizendo quais e como tira-los (`limpar` os poe de lado)
            return Err(Erro::Entrada(format!(
                "pedido(s) aguardando ilegivel(is): {}; a limpeza dos pedidos (aguardando limpar) os tira da lista e os guarda em aguardando/ilegiveis",
                ilegiveis.join(", ")
            )));
        }
        Ok((todos, expirados))
    }

    /// Le todos os pedidos: os legiveis, os que expiraram agora e os ids dos ilegiveis. Falha de leitura que nao e' do
    /// arquivo (pasta, trava em uso) e' erro.
    #[allow(clippy::type_complexity)]
    fn varrer(
        &self,
        agora: DateTime<Utc>,
    ) -> Result<(Vec<Aguardando>, Vec<Aguardando>, Vec<String>), Erro> {
        let lida = crate::disco::se_ha(&self.pasta(), |p| crate::disco::read_dir(p))
            .map_err(|_| Erro::Interno)?;
        let Some(entradas) = lida else {
            return Ok((Vec::new(), Vec::new(), Vec::new()));
        };
        let mut todos = Vec::new();
        let mut expirados = Vec::new();
        let mut ilegiveis = Vec::new();
        for e in entradas {
            let e = e.map_err(|_| Erro::Interno)?;
            let nome = e.file_name().to_string_lossy().into_owned();
            let Some(id) = nome.strip_suffix(".json").filter(|i| id_valido(i)) else {
                continue;
            };
            let (a, acabou) = match self.ler(id, agora) {
                Ok(x) => x,
                // sumiu entre a listagem e a leitura (limpeza)
                Err(Erro::NaoEncontrada(_)) => continue,
                // o id ja' foi conferido: Entrada aqui e' o JSON ilegivel
                Err(Erro::Entrada(_)) => {
                    ilegiveis.push(id.to_string());
                    continue;
                }
                Err(e) => return Err(e),
            };
            if acabou {
                expirados.push(a.clone());
            }
            todos.push(a);
        }
        todos.sort_by(|a, b| b.criado_em.cmp(&a.criado_em).then(a.id.cmp(&b.id)));
        ilegiveis.sort();
        Ok((todos, expirados, ilegiveis))
    }

    /// Passa o pedido de `aguardando` para `executando`, gravando ANTES de qualquer chamada de rede. So' uma
    /// chamada consegue: as outras, ao mesmo tempo ou depois, recebem a recusa.
    ///
    /// Pedido `executando` parado ha mais de [`ABANDONADO_MINUTOS`]: com `pode_repetir`, volta como
    /// [`Reserva::Repetida`]; sem ele, passa a `falhou` (interrompido) e recusa.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] em palavras: expirado, recusado, ja confirmado, em andamento, falhou, interrompido.
    pub fn reservar(
        &self,
        id: &str,
        quem: &str,
        pode_repetir: bool,
        agora: DateTime<Utc>,
    ) -> Result<Reserva, Erro> {
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a = self.ler_arquivo(id)?;
        if self.vencer(&mut a, agora)? {
            return Err(recusa(
                "este pedido passou da validade e expirou; peça de novo",
            ));
        }
        match a.estado {
            Estado::Aguardando => {
                a.estado = Estado::Executando;
                a.executando_desde = Some(texto_do_instante(agora));
                a.decidido_por = Some(quem.to_string());
                a.decidido_em = Some(texto_do_instante(agora));
                self.gravar(&a)?;
                Ok(Reserva::Nova(a))
            }
            Estado::Executando => {
                if !a.abandonado(agora) {
                    return Err(recusa(
                        "este pedido já está sendo confirmado agora; espere o resultado",
                    ));
                }
                if pode_repetir {
                    a.executando_desde = Some(texto_do_instante(agora));
                    self.gravar(&a)?;
                    return Ok(Reserva::Repetida(a));
                }
                a.estado = Estado::Falhou;
                a.erro = Some(
                    "a confirmação foi interrompida no meio: confira a situação do documento (consulta ou retomada das pendentes) antes de pedir outro"
                        .into(),
                );
                self.gravar(&a)?;
                Err(recusa(
                    "a confirmação anterior foi interrompida no meio; confira a situação do documento (consulta ou retomada das pendentes) antes de pedir outro",
                ))
            }
            Estado::Confirmado => Err(recusa("este pedido já foi confirmado")),
            Estado::Recusado => Err(recusa("este pedido foi recusado")),
            Estado::Expirado => Err(recusa(
                "este pedido passou da validade e expirou; peça de novo",
            )),
            Estado::Falhou => Err(recusa(
                "a execução deste pedido falhou; peça de novo depois de conferir o motivo",
            )),
        }
    }

    /// Fecha o pedido `executando` como `confirmado`, com o resultado. Tambem fecha o que a repeticao deu como
    /// `falhou` por interrupcao: o documento saiu, e isso vale mais que a suposicao de queda. O ja' `confirmado` fica
    /// como esta (uma execucao repetida que termina depois nao troca o resultado gravado).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o pedido nunca foi executado (aguardando, recusado, expirado); [`Erro::Interno`] se nao
    /// der para gravar.
    pub fn concluir(
        &self,
        id: &str,
        resultado: Value,
        documento: Option<String>,
    ) -> Result<Aguardando, Erro> {
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a = self.ler_arquivo(id)?;
        match a.estado {
            Estado::Executando | Estado::Falhou => {}
            Estado::Confirmado => return Ok(a),
            Estado::Aguardando | Estado::Recusado | Estado::Expirado => {
                return Err(recusa("este pedido não está sendo confirmado"));
            }
        }
        a.estado = Estado::Confirmado;
        a.erro = None;
        a.resultado = Some(resultado);
        a.documento = documento;
        self.gravar(&a)?;
        Ok(a)
    }

    /// Troca os argumentos do pedido `executando` (o numero de DPS fixado antes de ir a Sefin).
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o pedido nao esta `executando`; [`Erro::Interno`] se nao der para gravar.
    pub fn fixar_argumentos(&self, id: &str, argumentos: &Value) -> Result<Aguardando, Erro> {
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a = self.ler_arquivo(id)?;
        if a.estado != Estado::Executando {
            return Err(recusa("este pedido não está sendo confirmado"));
        }
        a.argumentos = argumentos.clone();
        self.gravar(&a)?;
        Ok(a)
    }

    /// Fecha o pedido `executando` como `falhou`, com o erro. Pedido em outro estado fica como esta: a falha de uma
    /// execucao antiga nunca desfaz o `confirmado` que outra (a repeticao) ja' gravou, o que liberaria pedir de novo
    /// um documento ja' emitido.
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se nao der para gravar.
    pub fn falhar(&self, id: &str, erro: &str) -> Result<Aguardando, Erro> {
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a = self.ler_arquivo(id)?;
        if a.estado != Estado::Executando {
            return Ok(a);
        }
        a.estado = Estado::Falhou;
        a.erro = Some(erro.to_string());
        self.gravar(&a)?;
        Ok(a)
    }

    /// Recusa um pedido `aguardando`.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se ele nao esta mais aguardando.
    pub fn recusar(
        &self,
        id: &str,
        motivo: &str,
        quem: &str,
        agora: DateTime<Utc>,
    ) -> Result<Aguardando, Erro> {
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut a = self.ler_arquivo(id)?;
        if self.vencer(&mut a, agora)? {
            return Err(recusa("este pedido já expirou"));
        }
        if a.estado != Estado::Aguardando {
            return Err(recusa(&format!(
                "este pedido não está mais aguardando (está {})",
                a.estado.texto()
            )));
        }
        a.estado = Estado::Recusado;
        a.motivo = Some(
            motivo
                .chars()
                .filter(|c| !c.is_control())
                .take(300)
                .collect(),
        );
        a.decidido_por = Some(quem.to_string());
        a.decidido_em = Some(texto_do_instante(agora));
        self.gravar(&a)?;
        Ok(a)
    }

    /// O pedido que acabou de nascer e cuja chave de idempotencia nao gravou (`e`) sai da fila: a repeticao criaria outro igual.
    /// Se nem a recusa grava, o erro diz qual ficou, para a pessoa nao confirmar os dois.
    #[must_use]
    pub fn desfazer_sem_a_chave(&self, id: &str, e: Erro, agora: DateTime<Utc>) -> Erro {
        let motivo = "a chave de idempotência não gravou; quem pediu repete";
        match self.recusar(id, motivo, "rustnf", agora) {
            Ok(_) => e,
            Err(f) => {
                let mais = format!(
                    "e o pedido {id} ficou na lista dos que esperam confirmacao ({}): recuse-o antes de pedir de novo, ou sairiam dois",
                    f.mensagem()
                );
                match e {
                    Erro::Interno => Erro::Conflito(format!("{}; {mais}", e.mensagem())),
                    outro => outro.com_mais(&mais),
                }
            }
        }
    }

    /// Apaga os pedidos `expirado`, `recusado`, `confirmado` e `falhou` criados ha mais de `dias`. Nunca apaga
    /// `aguardando` nem `executando`. O pedido ilegivel sai para `aguardando/ilegiveis/` (e conta como tirado).
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se a pasta nao puder ser lida.
    pub fn limpar(&self, dias: u32, agora: DateTime<Utc>) -> Result<usize, Erro> {
        // a venda do Stripe que esperava um destes pedidos se resolve antes: apagado o confirmado, ela pareceria sem nota
        crate::stripe::pendencias::listar(&self.raiz).map_err(|_| Erro::Interno)?;
        let (todos, _, ilegiveis) = self.varrer(agora)?;
        let corte = agora - Duration::days(i64::from(dias));
        let mut apagados = 0;
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        // a venda cujo pedido acabou depois daquela leitura: o pedido fica ate' a proxima limpeza
        let esperados =
            crate::stripe::pendencias::pedidos_esperados(&self.raiz).map_err(|_| Erro::Interno)?;
        // o ilegivel sai da lista para `aguardando/ilegiveis/` (guardado, nao apagado): a lista volta a funcionar
        if !ilegiveis.is_empty() {
            let lado = self.pasta().join("ilegiveis");
            crate::disco::create_dir_all(&lado).map_err(|_| Erro::Interno)?;
            for id in &ilegiveis {
                let nome = format!("{id}.json");
                if crate::disco::rename(self.pasta().join(&nome), lado.join(&nome)).is_ok() {
                    apagados += 1;
                }
            }
        }
        for a in todos {
            let velho = instante(&a.criado_em).is_some_and(|c| c < corte);
            if a.estado.encerrado()
                && velho
                && !esperados.contains(&a.id)
                && crate::disco::remove_file(self.arquivo(&a.id)?).is_ok()
            {
                apagados += 1;
            }
        }
        Ok(apagados)
    }
}

#[cfg(test)]
mod testes;
