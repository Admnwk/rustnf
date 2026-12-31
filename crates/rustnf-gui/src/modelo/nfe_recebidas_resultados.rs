// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que cada pedido das NF-e recebidas respondeu, ja em palavras para a tela: a busca de notas novas, a baixa da nota
//! completa e a resposta (manifestacao) do destinatario. Nenhuma frase aqui leva caminho, senha, XML nem detalhe de
//! rede. Sem janela.
//!
//! De onde vem cada regra (a tela so' conta o que a camada de aplicacao e a biblioteca ja decidem):
//! * a ESPERA entre buscas e o bloqueio por consultar demais (656) sao da biblioteca
//!   (`crates/rustnf/src/nfe/sefaz/dfe/cursor.rs:97-103`, `resultado.rs:19-36`): a tela mostra o horario e nunca contorna;
//! * a NOTA COMPLETA so' vem a quem ja manifestou, e o desconhecimento nao a libera
//!   (`crates/rustnf-app/src/nfe/recebidas.rs:10-12`, NT 2014.002 v1.02d, item 3);
//! * o PRAZO da manifestacao NAO e' calculado por este programa: quem confere e' o Ambiente Nacional (rejeicao 596,
//!   `crates/rustnf/src/nfe/sefaz/evento/manifestacao.rs:20-22`), e a tela so' repete o que ele responde.

use chrono::{DateTime, Utc};
use rustnf::nfe::sefaz::dfe::{DesfechoDfe, MotivoEspera, ResultadoDfe};
use rustnf::nfe::sefaz::evento::TipoManifestacao;
use rustnf::nfe::sefaz::DesfechoEvento;
use rustnf_app::erro::Erro;
use rustnf_app::nfe::{Baixada, Contagem, Manifestada, Sincronizada};

use super::certificado::Gravidade;
use super::mascara::{frase, PEDIDO_EM_ABERTO};
use super::nfe_eventos::{motivo_da_pasta, DesfechoNfe, OUTRO_EM_ABERTO, SERVICO_PARADO};
use super::nfe_recebidas::{hora_de_brasilia, RespostaDada};
use super::nfe_resultados::contagem;

/// A espera que o resultado deixou no cursor, se houver.
fn espera_do(r: &ResultadoDfe) -> Option<DateTime<Utc>> {
    r.cursor.espera.map(|e| e.ate)
}

/// A frase de "tente depois das HH:MM", ou a de "tente de novo daqui a pouco" se a hora nao veio.
fn depois_das(ate: Option<DateTime<Utc>>) -> String {
    ate.map_or_else(
        || "Tente de novo mais tarde.".to_string(),
        |t| {
            format!(
                "Tente de novo depois das {} (horário de Brasília).",
                hora_de_brasilia(t)
            )
        },
    )
}

/// Como a busca de notas novas terminou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoBusca {
    /// Chegaram notas novas.
    Novas {
        /// Quantas notas que a pasta ainda nao tinha.
        novas: usize,
        /// Ainda ha mais na fila: buscar de novo continua de onde parou.
        mais_na_fila: bool,
        /// A espera ate a proxima busca (so' quando a fila esta em dia).
        proxima: Option<DateTime<Utc>>,
        /// O que mais veio (cancelamentos e eventos de notas que a pasta ja tinha, notas que nao abriram...).
        extra: String,
    },
    /// A fila esta em dia: nada de novo.
    NadaNovo {
        /// A espera ate a proxima busca.
        proxima: Option<DateTime<Utc>>,
        /// O que mais veio.
        extra: String,
    },
    /// Nenhuma chamada saiu: ainda e' cedo (o Ambiente Nacional pediu para esperar).
    Espera {
        /// Ate quando.
        ate: DateTime<Utc>,
    },
    /// O Ambiente Nacional bloqueou o CNPJ por consultar demais (656).
    Bloqueada {
        /// Ate quando.
        ate: Option<DateTime<Utc>>,
        /// O que veio antes de parar (vazio = nada).
        antes: String,
    },
    /// O Ambiente Nacional recusou a busca.
    Recusada {
        /// O codigo.
        codigo: String,
        /// O motivo, como ele escreveu.
        descricao: String,
        /// O que veio antes de parar (vazio = nada).
        antes: String,
    },
    /// Sem resposta que sirva (rede, servico parado): nada foi perdido, o cursor nao andou.
    SemResposta {
        /// A frase.
        texto: String,
    },
    /// A pasta de notas falhou no meio: a busca pode ter saido, e o que ela gravou antes fica.
    Interrompida {
        /// A frase, com o que veio antes.
        texto: String,
    },
    /// Nada saiu: configuracao, certificado ou senha.
    Recusado {
        /// A frase.
        texto: String,
    },
}

impl DesfechoBusca {
    /// O desfecho do que `sincronizar` devolveu. `novas`: quantas notas a pasta ganhou (a conta e' de quem chama: compara
    /// a pasta antes e depois, porque o documento que chega pode ser de uma nota que a pasta ja tinha).
    #[must_use]
    pub fn da_busca(r: Result<Sincronizada, Erro>, novas: usize) -> Self {
        match r {
            Ok(s) => Self::de_partes(
                &s.resultado.desfecho,
                espera_do(&s.resultado),
                s.contagem,
                !s.resultado.irrecuperaveis.is_empty(),
                (s.resultado.cursor.tem_lacunas())
                    .then_some(s.resultado.parou_no_que_falta.as_str()),
                &s.resultado.frase,
                novas,
            ),
            Err(e) => {
                let texto = format!("{} {}", frase(&e.mensagem()), Self::antes("", novas));
                let texto = texto.trim_end().to_string();
                match e {
                    Erro::Rede(_) => Self::SemResposta { texto },
                    Erro::Entrada(_) | Erro::Interno => Self::Interrompida { texto },
                    _ if novas > 0 => Self::Interrompida { texto },
                    _ => Self::Recusado { texto },
                }
            }
        }
    }

    /// O desfecho a partir das partes do resultado: o que a biblioteca disse, a espera que ficou no cursor, quantos
    /// documentos de cada tipo vieram, se ha NSU que ja nao se recupera, se ainda falta algum no meio da fila (com
    /// a frase de por que a busca dele parou, ou vazia) e a frase dela.
    #[must_use]
    pub fn de_partes(
        desfecho: &DesfechoDfe,
        espera: Option<DateTime<Utc>>,
        contagem: Contagem,
        irrecuperaveis: bool,
        falta: Option<&str>,
        frase_da_biblioteca: &str,
        novas: usize,
    ) -> Self {
        let mut extra = Self::extra(contagem, irrecuperaveis, novas);
        if let Some(parou) = falta {
            extra.push_str(" Ainda falta documento no meio da fila, que esta busca não trouxe: a próxima o pede de novo.");
            if !parou.is_empty() {
                extra.push_str(" O motivo: ");
                extra.push_str(&frase(parou));
            }
            extra = extra.trim_start().into();
        }
        let antes = Self::antes(&extra, novas);
        match desfecho {
            // a espera e' da fila: o que faltava no meio ainda se busca, e pode ter chegado
            DesfechoDfe::Aguarde { ate, .. } if novas > 0 => Self::Novas {
                novas,
                mais_na_fila: false,
                proxima: Some(*ate),
                extra,
            },
            // no bloqueio do CNPJ nem o que falta se busca: nada saiu
            DesfechoDfe::Aguarde {
                ate,
                motivo: MotivoEspera::ConsumoIndevido,
            } => Self::Espera { ate: *ate },
            DesfechoDfe::Aguarde { ate, .. } if !extra.is_empty() => Self::NadaNovo {
                proxima: Some(*ate),
                extra,
            },
            DesfechoDfe::Aguarde { ate, .. } => Self::Espera { ate: *ate },
            DesfechoDfe::ConsumoIndevido { ate } => Self::Bloqueada {
                ate: Some(*ate),
                antes,
            },
            DesfechoDfe::Rejeitada { cstat, motivo } => Self::Recusada {
                codigo: cstat.clone(),
                descricao: frase(motivo),
                antes,
            },
            DesfechoDfe::Parcial if novas > 0 => Self::Novas {
                novas,
                mais_na_fila: true,
                proxima: None,
                extra,
            },
            DesfechoDfe::Parcial
            | DesfechoDfe::EmDia
            | DesfechoDfe::Localizado
            | DesfechoDfe::NaoLocalizado => {
                if novas > 0 {
                    Self::Novas {
                        novas,
                        mais_na_fila: false,
                        proxima: espera,
                        extra,
                    }
                } else {
                    Self::NadaNovo {
                        proxima: espera,
                        extra,
                    }
                }
            }
            DesfechoDfe::Indisponivel if antes.is_empty() => Self::SemResposta {
                texto: "O Ambiente Nacional não respondeu. Nada foi perdido: a próxima busca continua de onde parou.".into(),
            },
            DesfechoDfe::Indisponivel => Self::SemResposta {
                texto: format!(
                    "O Ambiente Nacional não respondeu. {antes} A próxima busca continua de onde parou."
                ),
            },
            _ => Self::SemResposta {
                texto: format!("{} {antes}", frase(frase_da_biblioteca)).trim_end().into(),
            },
        }
    }

    /// O que chegou antes de a busca parar: as notas novas e o `extra`; vazio = nada.
    fn antes(extra: &str, novas: usize) -> String {
        let chegaram = match novas {
            0 => String::new(),
            _ => format!(
                "Antes disso, {}.",
                contagem(novas, "nota nova chegou", "notas novas chegaram")
            ),
        };
        format!("{chegaram} {extra}").trim().into()
    }

    fn extra(c: Contagem, irrecuperaveis: bool, novas: usize) -> String {
        let mut partes = Vec::new();
        let abertos = c.total().saturating_sub(c.ilegiveis);
        if abertos > novas {
            partes.push(format!(
                "{} de notas que você já tinha (cancelamentos, cartas de correção ou a nota completa).",
                contagem(abertos - novas, "aviso", "avisos")
            ));
        }
        if c.ilegiveis > 0 {
            partes.push(format!(
                "{} não abriu e será lido de novo na próxima busca.",
                contagem(c.ilegiveis, "documento", "documentos")
            ));
        }
        if irrecuperaveis {
            partes.push(
                "Houve notas que o Ambiente Nacional já não guarda (ele só guarda 90 dias): elas não podem mais ser baixadas por aqui."
                    .into(),
            );
        }
        partes.join(" ")
    }

    /// A cor do aviso.
    #[must_use]
    pub fn gravidade(&self) -> Gravidade {
        match self {
            Self::Novas { .. } => Gravidade::Ok,
            Self::NadaNovo { .. } => Gravidade::Neutro,
            Self::Espera { .. }
            | Self::Bloqueada { .. }
            | Self::SemResposta { .. }
            | Self::Interrompida { .. } => Gravidade::Aviso,
            Self::Recusada { .. } | Self::Recusado { .. } => Gravidade::Erro,
        }
    }

    /// O titulo, em uma linha.
    #[must_use]
    pub fn titulo(&self) -> String {
        match self {
            Self::Novas { novas, .. } => contagem(*novas, "nota nova", "notas novas"),
            Self::NadaNovo { .. } => "Nada novo".into(),
            Self::Espera { ate } => format!(
                "O Ambiente Nacional pediu para esperar até {}",
                hora_de_brasilia(*ate)
            ),
            Self::Bloqueada { .. } => "Busca bloqueada por uma hora".into(),
            Self::Recusada { .. } => "O Ambiente Nacional recusou a busca".into(),
            Self::Interrompida { .. } => "A busca não terminou".into(),
            Self::SemResposta { .. } => "Sem resposta do Ambiente Nacional".into(),
            Self::Recusado { .. } => "Nada foi enviado".into(),
        }
    }

    /// O que aconteceu e o que fazer.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::Novas {
                mais_na_fila,
                proxima,
                extra,
                ..
            } => {
                let resto = if *mais_na_fila {
                    "Ainda há mais na fila: busque de novo para continuar.".to_string()
                } else {
                    proxima.map_or_else(String::new, |t| {
                        format!(
                            "A fila está em dia. A próxima busca pode ser feita a partir das {} (horário de Brasília).",
                            hora_de_brasilia(t)
                        )
                    })
                };
                [extra.as_str(), resto.as_str()]
                    .iter()
                    .filter(|t| !t.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            Self::NadaNovo { proxima, extra } => {
                // o titulo ja diz "Nada novo": o texto so' acrescenta o que a pessoa faz agora
                let em_dia = proxima.map_or_else(
                    || "Sua fila no Ambiente Nacional está em dia.".to_string(),
                    |t| {
                        format!(
                            "A próxima busca pode ser feita a partir das {} (horário de Brasília): o Ambiente Nacional pede uma hora entre as buscas.",
                            hora_de_brasilia(t)
                        )
                    },
                );
                if extra.is_empty() {
                    em_dia
                } else {
                    format!("{extra} {em_dia}")
                }
            }
            Self::Espera { ate } => format!(
                "Para não consultar demais, o programa não busca antes disso. O botão volta a funcionar às {} (horário de Brasília).",
                hora_de_brasilia(*ate)
            ),
            Self::Bloqueada { ate, antes } => format!(
                "O Ambiente Nacional bloqueou novas buscas deste CNPJ por consultar demais. {} {}",
                if antes.is_empty() {
                    "Nada foi perdido."
                } else {
                    antes
                },
                depois_das(*ate)
            ),
            Self::Recusada {
                codigo,
                descricao,
                antes,
            } => format!(
                "{descricao} (código {codigo}). {}",
                if antes.is_empty() {
                    "Nada foi baixado e nada mudou na pasta."
                } else {
                    antes
                }
            ),
            Self::SemResposta { texto }
            | Self::Interrompida { texto }
            | Self::Recusado { texto } => texto.clone(),
        }
    }

    /// A pasta pode ter mudado (a lista le de novo).
    #[must_use]
    pub fn mexeu_na_pasta(&self) -> bool {
        !matches!(self, Self::Espera { .. } | Self::Recusado { .. })
    }
}

/// Como a baixa da nota completa terminou.
#[derive(Debug, Clone, PartialEq)]
pub enum DesfechoBaixa {
    /// A nota completa esta na pasta.
    Completa {
        /// A ciencia foi registrada por este pedido.
        ciencia_registrada: bool,
        /// O que falhou depois da ciencia (a pasta que nao a gravou).
        aviso: Option<String>,
    },
    /// Veio so' o resumo (a SEFAZ ainda nao liberou a nota).
    SoResumo {
        /// O que aconteceu e o que fazer.
        texto: String,
    },
    /// A ciencia foi registrada e a pasta nao se leu depois: nao se sabe se veio o resumo ou a nota completa.
    PastaNaoLida {
        /// O que falhou e o que fazer.
        texto: String,
    },
    /// A ciencia que liberaria a nota nao foi registrada: o desfecho dela diz por que.
    CienciaNaoRegistrada(Box<DesfechoNfe>),
    /// Ainda e' cedo (ou o CNPJ esta bloqueado): ate quando.
    Espera {
        /// Ate quando; `None` se a hora nao veio.
        ate: Option<DateTime<Utc>>,
    },
    /// O Ambiente Nacional nao tem a nota para este CNPJ.
    NaoLocalizada,
    /// O Ambiente Nacional recusou.
    Recusada {
        /// A frase.
        texto: String,
    },
    /// Sem resposta que sirva.
    SemResposta {
        /// A frase.
        texto: String,
    },
    /// Nada saiu.
    Recusado {
        /// A frase.
        texto: String,
    },
}

/// A resposta registrada que a pasta nao gravou.
const RESPOSTA_FORA_DA_PASTA: &str = "A SEFAZ registrou a resposta, e ela vale, mas a pasta de notas não pôde ser atualizada, e a lista ainda mostra a situação de antes. Quando a pasta voltar, dê a MESMA resposta de novo: a SEFAZ não registra outra, e a lista se acerta se ela devolver a registrada.";

/// O que falhou depois da ciencia registrada: a pasta que nao a gravou e a busca da nota completa.
fn aviso_da_baixa(b: &Baixada) -> Option<String> {
    let pasta = b.ciencia.as_ref().and_then(|c| c.aviso.as_ref());
    let partes: Vec<String> = pasta
        .map(|a| format!("{RESPOSTA_FORA_DA_PASTA} {}", motivo_da_pasta(a)))
        .into_iter()
        .chain(b.falha.as_ref().map(|e| {
            format!(
                "A busca da nota completa falhou: {}.",
                frase(&e.mensagem()).trim_end_matches('.')
            )
        }))
        .chain(b.nao_leu.as_ref().map(|_| {
            // com a ciencia fora da pasta, a ordem de cima ja e' dar a mesma resposta de novo
            match pasta {
                Some(_) => "Também não deu para ver na pasta se a nota completa chegou.".into(),
                None => PASTA_NAO_LIDA.to_string(),
            }
        }))
        .collect();
    (!partes.is_empty()).then(|| partes.join(" "))
}

/// A pasta que nao se leu depois da ciencia registrada: nao se sabe se veio o resumo ou a nota completa.
const PASTA_NAO_LIDA: &str = "A pasta de notas não pôde ser lida agora. Abra a lista de novo para ver se a nota completa chegou, sem repetir a ciência.";

/// A ciencia entrou e a nota completa ainda nao veio: por que, e quando tentar.
fn depois_da_ciencia(d: &DesfechoDfe, aviso: Option<&str>, falhou: bool) -> String {
    let motivo = motivo_depois_da_ciencia(d);
    match (aviso, d) {
        (None, _) => format!("A ciência foi registrada, mas {motivo}"),
        // a consulta de depois nao foi feita ou nao se gravou: so' o aviso a explica
        (Some(a), DesfechoDfe::Localizado) if falhou => format!(
            "A ciência foi registrada na SEFAZ, e a nota completa ainda não está na pasta. Atenção: {a}"
        ),
        // sem repetir a ciencia: a nota completa chega pela busca
        (Some(a), DesfechoDfe::Localizado) => format!(
            "A ciência foi registrada, mas a SEFAZ ainda não liberou a nota completa: busque notas novas daqui a pouco. Atenção: {a}"
        ),
        (Some(a), _) => format!("A ciência foi registrada, mas {motivo} Atenção: {a}"),
    }
}

fn motivo_depois_da_ciencia(d: &DesfechoDfe) -> String {
    match d {
        DesfechoDfe::Localizado => "a SEFAZ ainda não liberou a nota completa. Isso pode levar alguns minutos: tente baixar de novo daqui a pouco, ou busque notas novas.".into(),
        DesfechoDfe::Aguarde { ate, .. } | DesfechoDfe::ConsumoIndevido { ate } => format!(
            "o Ambiente Nacional pediu para esperar antes de buscar a nota completa. {}",
            depois_das(Some(*ate))
        ),
        DesfechoDfe::Rejeitada { cstat, motivo } => format!(
            "o Ambiente Nacional recusou a busca da nota completa: {} (código {cstat}).",
            frase(motivo)
        ),
        DesfechoDfe::NaoLocalizado => {
            "o Ambiente Nacional não achou a nota completa agora. Busque notas novas mais tarde.".into()
        }
        _ => "o Ambiente Nacional não respondeu à busca da nota completa. Tente baixar de novo daqui a pouco.".into(),
    }
}

impl DesfechoBaixa {
    /// A ciencia saiu e ficou sem resposta: pode estar registrada. A falha da consulta, antes dela, nao deixa nada em aberto.
    #[must_use]
    pub fn ciencia_em_aberto(&self) -> bool {
        matches!(self, Self::CienciaNaoRegistrada(d) if d.talvez_registrado())
    }

    /// A tela oferece baixar de novo agora: a consulta que falhou, ou a ciencia sem confirmacao ou nao registrada. A recusa e a
    /// ordem de esperar nao: repetir ja' so' estende o bloqueio.
    #[must_use]
    pub fn pode_tentar(&self) -> bool {
        match self {
            Self::SemResposta { .. } => true,
            Self::CienciaNaoRegistrada(d) => d.deixa_em_aberto(),
            _ => false,
        }
    }

    /// O desfecho de uma nova tentativa quando a ciencia de antes ficou sem resposta (`em_aberto`): so' a nota baixada, o resumo
    /// e o que a SEFAZ disse da ciencia decidem.
    #[must_use]
    pub fn com_o_de_antes(self, em_aberto: bool) -> Self {
        let d = match self {
            Self::Completa { .. } | Self::SoResumo { .. } | Self::PastaNaoLida { .. } => {
                return self
            }
            _ if !em_aberto => return self,
            Self::CienciaNaoRegistrada(d) => d.com_o_de_antes(true),
            // o Ambiente Nacional respondeu a' consulta: a ciencia segue em aberto, e repetir na hora nao se oferece
            outro @ (Self::Espera { .. } | Self::Recusada { .. } | Self::NaoLocalizada) => {
                DesfechoNfe::Rejeitado {
                    codigo: String::new(),
                    descricao: format!("{}. {}", outro.titulo(), outro.texto()),
                    orientacao: PEDIDO_EM_ABERTO.into(),
                }
            }
            outro => DesfechoNfe::SemResposta {
                texto: format!("{}. {} {PEDIDO_EM_ABERTO}", outro.titulo(), outro.texto()),
            },
        };
        Self::CienciaNaoRegistrada(Box::new(d))
    }

    /// O desfecho do que `baixar` devolveu.
    #[must_use]
    pub fn da_baixa(r: Result<Baixada, Erro>) -> Self {
        let b = match r {
            Ok(b) => b,
            Err(Erro::Rede(t)) => return Self::SemResposta { texto: frase(&t) },
            Err(e) => {
                return Self::Recusado {
                    texto: frase(&e.mensagem()),
                }
            }
        };
        if let Some(c) = b.ciencia.as_ref().filter(|c| !c.resultado.registrado()) {
            return Self::CienciaNaoRegistrada(Box::new(DesfechoNfe::da_manifestacao(
                Ok(c.clone()),
                TipoManifestacao::Ciencia,
            )));
        }
        let ciencia_registrada = b.ciencia.is_some();
        match &b.resultado.desfecho {
            DesfechoDfe::Localizado if b.completa => Self::Completa {
                ciencia_registrada,
                aviso: aviso_da_baixa(&b),
            },
            DesfechoDfe::Localizado if ciencia_registrada && b.nao_leu.is_some() => {
                Self::PastaNaoLida {
                    texto: aviso_da_baixa(&b).unwrap_or_else(|| PASTA_NAO_LIDA.into()),
                }
            }
            d if ciencia_registrada => Self::SoResumo {
                texto: depois_da_ciencia(d, aviso_da_baixa(&b).as_deref(), b.falha.is_some()),
            },
            DesfechoDfe::Localizado => Self::SoResumo {
                texto: "A SEFAZ só entrega a nota completa a quem já respondeu sobre ela. Dê a ciência (ou outra resposta) para liberar a nota.".into(),
            },
            DesfechoDfe::NaoLocalizado => Self::NaoLocalizada,
            DesfechoDfe::Aguarde { ate, .. } | DesfechoDfe::ConsumoIndevido { ate } => {
                Self::Espera { ate: Some(*ate) }
            }
            DesfechoDfe::Rejeitada { cstat, motivo } => Self::Recusada {
                texto: format!("{} (código {cstat}).", frase(motivo)),
            },
            _ => Self::SemResposta {
                texto: "O Ambiente Nacional não respondeu. Nada foi perdido: tente de novo daqui a pouco.".into(),
            },
        }
    }

    /// Outra resposta a' mesma nota (a confirmacao, por exemplo) ficou sem retorno: a baixa nao a decide.
    #[must_use]
    pub fn com_outra_em_aberto(self) -> Self {
        let junto = |t: String| format!("{t} {OUTRO_EM_ABERTO}");
        match self {
            Self::Completa {
                ciencia_registrada,
                aviso,
            } => Self::Completa {
                ciencia_registrada,
                aviso: Some(aviso.map_or_else(|| OUTRO_EM_ABERTO.to_string(), junto)),
            },
            Self::SoResumo { texto } => Self::SoResumo {
                texto: junto(texto),
            },
            Self::PastaNaoLida { texto } => Self::PastaNaoLida {
                texto: junto(texto),
            },
            Self::CienciaNaoRegistrada(d) if !d.deixa_em_aberto() => {
                Self::CienciaNaoRegistrada(Box::new(d.com_outro_em_aberto()))
            }
            // a espera, a consulta que falhou e a ciencia nao registrada nada dizem da outra resposta
            d => d,
        }
    }

    /// A cor do aviso.
    #[must_use]
    pub fn gravidade(&self) -> Gravidade {
        match self {
            Self::Completa { .. } => Gravidade::Ok,
            Self::SoResumo { .. }
            | Self::PastaNaoLida { .. }
            | Self::Espera { .. }
            | Self::SemResposta { .. } => Gravidade::Aviso,
            Self::NaoLocalizada | Self::Recusada { .. } | Self::Recusado { .. } => Gravidade::Erro,
            Self::CienciaNaoRegistrada(_) if self.ciencia_em_aberto() => Gravidade::Aviso,
            Self::CienciaNaoRegistrada(d) => match **d {
                DesfechoNfe::SemResposta { .. } | DesfechoNfe::NaoRegistrado => Gravidade::Aviso,
                _ => Gravidade::Erro,
            },
        }
    }

    /// O titulo.
    #[must_use]
    pub fn titulo(&self) -> &'static str {
        match self {
            Self::Completa { .. } => "Nota completa baixada",
            Self::SoResumo { .. } => "Ainda só o resumo",
            Self::PastaNaoLida { .. } => "A ciência foi registrada",
            Self::CienciaNaoRegistrada(_) if self.ciencia_em_aberto() => {
                "A ciência ficou sem confirmação"
            }
            Self::CienciaNaoRegistrada(_) => "A ciência não foi registrada",
            Self::Espera { .. } => "É cedo para buscar",
            Self::NaoLocalizada => "Nota não encontrada",
            Self::Recusada { .. } => "O Ambiente Nacional recusou",
            Self::SemResposta { .. } => "Sem resposta do Ambiente Nacional",
            Self::Recusado { .. } => "Nada foi enviado",
        }
    }

    /// O que aconteceu e o que fazer.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::Completa {
                ciencia_registrada,
                aviso,
            } => {
                let texto = if *ciencia_registrada {
                    "A ciência da operação foi registrada na SEFAZ e a nota completa está na pasta: já dá para ver o detalhe e abrir o DANFE."
                } else {
                    "A nota completa está na pasta: já dá para ver o detalhe e abrir o DANFE."
                };
                match aviso {
                    Some(a) => format!("{texto} Atenção: {a}"),
                    None => texto.into(),
                }
            }
            Self::SoResumo { texto }
            | Self::PastaNaoLida { texto }
            | Self::Recusada { texto }
            | Self::SemResposta { texto }
            | Self::Recusado { texto } => texto.clone(),
            Self::CienciaNaoRegistrada(d) => match &**d {
                DesfechoNfe::Rejeitado {
                    descricao,
                    orientacao,
                    ..
                } => format!("{descricao} {orientacao}"),
                DesfechoNfe::SemResposta { texto } | DesfechoNfe::Recusado { texto } => {
                    texto.clone()
                }
                _ => "A SEFAZ não registrou a ciência. Nada mudou: tente de novo.".into(),
            },
            Self::Espera { ate } => format!(
                "O Ambiente Nacional pediu para esperar. {}",
                depois_das(*ate)
            ),
            Self::NaoLocalizada => {
                "O Ambiente Nacional não achou esta nota para o CNPJ da empresa. Confira a chave e o ambiente (testes ou produção).".into()
            }
        }
    }

    /// A pasta pode ter mudado.
    #[must_use]
    pub fn mexeu_na_pasta(&self) -> bool {
        matches!(
            self,
            Self::Completa { .. }
                | Self::SoResumo { .. }
                | Self::PastaNaoLida { .. }
                | Self::CienciaNaoRegistrada(_)
        )
    }
}

/// O texto do que a SEFAZ responde quando recusa uma manifestacao: o que fazer, por codigo.
fn orientacao_da_recusa(codigo: &str) -> &'static str {
    match codigo {
        // o prazo e' da legislacao; so' o Ambiente Nacional o confere (`manifestacao.rs:20-22`)
        "596" => "O prazo para responder a esta nota pode ter passado. O prazo vem da legislação e só o Ambiente Nacional o confere: este programa não o calcula. Fale com o seu contador.",
        "573" => "A SEFAZ diz que esta resposta já estava registrada para a nota. Nada mudou por causa deste envio.",
        _ => "Nada foi registrado e a nota continua como estava. Confira o que a SEFAZ aponta e responda de novo.",
    }
}

impl DesfechoNfe {
    /// O desfecho do que `manifestar` devolveu. Os mesmos cinco desfechos do cancelamento: registrada, recusada pela SEFAZ,
    /// confirmada como NAO registrada, sem resposta e recusada antes de enviar.
    #[must_use]
    pub fn da_manifestacao(r: Result<Manifestada, Erro>, tipo: TipoManifestacao) -> Self {
        let m = match r {
            Ok(m) => m,
            Err(e) => return Self::do_erro(&e),
        };
        let sem_pasta = if let Some(a) = &m.aviso {
            Some(format!("{RESPOSTA_FORA_DA_PASTA} {}", motivo_da_pasta(a)))
        } else {
            (!m.guardado && m.situacao.is_none()).then(|| {
                "A resposta ficou só na SEFAZ: a nota não está na pasta de notas recebidas."
                    .to_string()
            })
        };
        match &m.resultado.desfecho {
            DesfechoEvento::Registrado { protocolo, .. } => Self::Registrado {
                protocolo: protocolo.clone(),
                recuperado: m.resultado.recuperado,
                aviso: sem_pasta,
            },
            DesfechoEvento::Rejeitado { cstat, motivo }
            | DesfechoEvento::PrazoVencido { cstat, motivo } => Self::Rejeitado {
                codigo: cstat.clone(),
                descricao: frase(motivo),
                orientacao: orientacao_da_recusa(cstat).into(),
            },
            DesfechoEvento::SemVinculo { motivo, .. } => Self::Rejeitado {
                codigo: "136".into(),
                descricao: frase(motivo),
                orientacao: "A SEFAZ guardou a resposta, mas a nota não existia lá no momento. Confira a chave e tente de novo.".into(),
            },
            DesfechoEvento::NaoRegistrado => Self::NaoRegistrado,
            DesfechoEvento::Indisponivel { motivo, .. } => Self::SemResposta {
                texto: format!(
                    "{} Nada foi registrado: {SERVICO_PARADO}",
                    frase(motivo)
                ),
            },
            _ => Self::SemResposta {
                texto: format!(
                    "A SEFAZ não confirmou {}. Ela pode ter sido registrada: tente de novo (se já estiver registrada, a SEFAZ avisa que é repetida e nada muda).",
                    texto_da_resposta(tipo)
                ),
            },
        }
    }
}

/// "a ciência", "a confirmação"...: o que o texto de "sem resposta" diz que nao foi confirmado.
fn texto_da_resposta(tipo: TipoManifestacao) -> &'static str {
    match tipo {
        TipoManifestacao::Confirmacao => "a confirmação",
        TipoManifestacao::Ciencia => "a ciência",
        TipoManifestacao::Desconhecimento => "o desconhecimento",
        _ => "a resposta",
    }
}

/// A resposta que ficou na pasta depois de um pedido registrado.
#[must_use]
pub fn resposta_registrada(tipo: TipoManifestacao) -> RespostaDada {
    RespostaDada::do_codigo(tipo.codigo())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn depois_da_ciencia_a_tela_diz_o_motivo_e_nao_esconde_a_espera() {
        let ate = instante("2026-12-30T15:00:00Z");
        let t = depois_da_ciencia(&DesfechoDfe::ConsumoIndevido { ate }, None, false);
        assert!(t.contains("foi registrada") && t.contains("12:00"), "{t}");
        assert!(!t.contains("alguns minutos"), "{t}");
        let t = depois_da_ciencia(
            &DesfechoDfe::Rejeitada {
                cstat: "999".into(),
                motivo: "erro".into(),
            },
            None,
            false,
        );
        assert!(t.contains("código 999"), "{t}");
        // a pasta que nao gravou a ciencia nao esconde a espera, nem a espera a esconde
        for d in [
            DesfechoDfe::Localizado,
            DesfechoDfe::ConsumoIndevido { ate },
        ] {
            let t = depois_da_ciencia(&d, Some(RESPOSTA_FORA_DA_PASTA), false);
            assert!(
                t.contains("MESMA resposta") && t.contains("foi registrada"),
                "{t}"
            );
            let so_resumo = matches!(d, DesfechoDfe::Localizado);
            assert_eq!(t.contains("12:00"), !so_resumo, "{t}");
            assert_eq!(t.contains("busque notas novas"), so_resumo, "{t}");
        }
        let t = DesfechoBaixa::Completa {
            ciencia_registrada: true,
            aviso: Some(RESPOSTA_FORA_DA_PASTA.into()),
        }
        .texto();
        assert!(t.contains("MESMA resposta"), "{t}");
    }

    /// A ciencia que saiu e nao teve resposta segue em aberto ate' a SEFAZ dizer algo dela; a consulta que falhou antes, nao.
    #[test]
    fn a_ciencia_sem_resposta_so_se_fecha_com_a_resposta_dela() {
        let sem = |texto: &str| {
            DesfechoBaixa::CienciaNaoRegistrada(Box::new(DesfechoNfe::SemResposta {
                texto: texto.into(),
            }))
        };
        assert!(sem("x").ciencia_em_aberto());
        // a SEFAZ parada disse que nada foi registrado
        assert!(!sem(&format!("Nada foi registrado: {SERVICO_PARADO}")).ciencia_em_aberto());
        assert_eq!(sem("x").titulo(), "A ciência ficou sem confirmação");
        let consulta = || DesfechoBaixa::SemResposta { texto: "x".into() };
        assert!(!consulta().ciencia_em_aberto());
        for d in [
            consulta(),
            sem(SERVICO_PARADO),
            DesfechoBaixa::Espera { ate: None },
            DesfechoBaixa::NaoLocalizada,
            DesfechoBaixa::Recusada {
                texto: "656".into(),
            },
            DesfechoBaixa::Recusado {
                texto: "Certificado".into(),
            },
        ] {
            assert_eq!(d.clone().com_o_de_antes(false), d);
            let depois = d.com_o_de_antes(true);
            assert!(depois.ciencia_em_aberto(), "{depois:?}");
            assert_eq!(depois.texto().matches(PEDIDO_EM_ABERTO).count(), 1);
        }
        // a recusa do novo envio e a ordem de esperar deixam a ciencia em aberto, sem oferecer repetir na hora
        let recusa = DesfechoBaixa::CienciaNaoRegistrada(Box::new(DesfechoNfe::Rejeitado {
            codigo: "656".into(),
            descricao: "x".into(),
            orientacao: "y".into(),
        }));
        let ate = Some(instante("2026-12-30T15:00:00Z"));
        for d in [
            recusa,
            DesfechoBaixa::Espera { ate },
            DesfechoBaixa::Recusada {
                texto: "656".into(),
            },
            DesfechoBaixa::NaoLocalizada,
        ] {
            assert!(!d.pode_tentar() && !d.ciencia_em_aberto());
            let depois = d.com_o_de_antes(true);
            assert!(
                depois.ciencia_em_aberto() && !depois.pode_tentar(),
                "{depois:?}"
            );
        }
        // outra resposta (a confirmacao) sem retorno: a baixa que deu certo e a ciencia recusada avisam dela
        for d in [
            DesfechoBaixa::Completa {
                ciencia_registrada: true,
                aviso: None,
            },
            DesfechoBaixa::SoResumo { texto: "x".into() },
            DesfechoBaixa::PastaNaoLida { texto: "x".into() },
            DesfechoBaixa::CienciaNaoRegistrada(Box::new(DesfechoNfe::Rejeitado {
                codigo: "999".into(),
                descricao: "x".into(),
                orientacao: orientacao_da_recusa("999").into(),
            })),
        ] {
            let d = d.com_outra_em_aberto();
            let texto = d.texto();
            assert!(texto.contains(OUTRO_EM_ABERTO), "{texto}");
            assert!(!texto.contains("continua como estava"), "{texto}");
            assert!(!d.ciencia_em_aberto());
        }
        let espera = DesfechoBaixa::Espera { ate }.com_o_de_antes(true).texto();
        assert!(espera.contains("12:00"), "{espera}");
        let nao = DesfechoBaixa::CienciaNaoRegistrada(Box::new(DesfechoNfe::NaoRegistrado));
        assert!(sem("x").pode_tentar() && consulta().pode_tentar() && nao.pode_tentar());
        // a nota que veio e a recusa da propria ciencia respondem
        for d in [
            DesfechoBaixa::Completa {
                ciencia_registrada: true,
                aviso: None,
            },
            DesfechoBaixa::CienciaNaoRegistrada(Box::new(DesfechoNfe::NaoRegistrado)),
        ] {
            assert_eq!(d.clone().com_o_de_antes(true), d);
        }
    }

    fn instante(texto: &str) -> DateTime<Utc> {
        texto.parse().unwrap()
    }

    fn busca(desfecho: &DesfechoDfe, espera: Option<DateTime<Utc>>, novas: usize) -> DesfechoBusca {
        DesfechoBusca::de_partes(
            desfecho,
            espera,
            Contagem {
                resumos: novas,
                ..Contagem::default()
            },
            false,
            None,
            "frase da biblioteca",
            novas,
        )
    }

    #[test]
    fn notas_novas_com_a_fila_em_dia_dizem_a_hora_da_proxima_busca() {
        let d = busca(
            &DesfechoDfe::EmDia,
            Some(instante("2026-10-03T13:00:00Z")),
            3,
        );
        assert_eq!(d.titulo(), "3 notas novas");
        assert!(d.texto().contains("10:00"), "{}", d.texto());
        assert!(d.texto().contains("em dia"));
        assert_eq!(d.gravidade(), Gravidade::Ok);
    }

    #[test]
    fn uma_nota_nova_no_singular_e_fila_parcial_manda_buscar_de_novo() {
        let d = busca(&DesfechoDfe::Parcial, None, 1);
        assert_eq!(d.titulo(), "1 nota nova");
        assert!(d.texto().contains("busque de novo"), "{}", d.texto());
    }

    #[test]
    fn nada_novo_diz_que_a_fila_esta_em_dia() {
        let d = busca(
            &DesfechoDfe::EmDia,
            Some(instante("2026-10-03T13:00:00Z")),
            0,
        );
        assert_eq!(d.titulo(), "Nada novo");
        assert!(d.texto().contains("10:00"));
        assert!(
            !d.texto().contains("Não há notas novas"),
            "o texto nao repete o titulo: {}",
            d.texto()
        );
        let sem_espera = busca(&DesfechoDfe::EmDia, None, 0);
        assert_eq!(
            sem_espera.texto(),
            "Sua fila no Ambiente Nacional está em dia."
        );
        assert_eq!(d.gravidade(), Gravidade::Neutro);
    }

    #[test]
    fn a_espera_e_o_bloqueio_dizem_o_horario_e_nao_sao_falha() {
        let ate = instante("2026-10-03T13:00:00Z");
        let espera = busca(
            &DesfechoDfe::Aguarde {
                ate,
                motivo: MotivoEspera::FilaEmDia,
            },
            Some(ate),
            0,
        );
        assert!(espera.titulo().contains("10:00"), "{}", espera.titulo());
        assert_eq!(espera.gravidade(), Gravidade::Aviso);
        let bloqueio = busca(&DesfechoDfe::ConsumoIndevido { ate }, Some(ate), 0);
        assert!(bloqueio.texto().contains("10:00"), "{}", bloqueio.texto());
        assert!(bloqueio.texto().contains("Nada foi perdido"));
    }

    /// O que parou a busca nao esconde as notas que chegaram antes, nem as que ja nao se baixam.
    #[test]
    fn o_que_para_a_busca_ainda_diz_o_que_chegou_antes() {
        let ate = instante("2026-10-03T13:00:00Z");
        let parou = |d: &DesfechoDfe, novas, perdidas| {
            let c = Contagem {
                resumos: novas,
                ..Contagem::default()
            };
            let biblioteca = "frase da biblioteca.";
            DesfechoBusca::de_partes(d, Some(ate), c, perdidas, None, biblioteca, novas)
        };
        // no bloqueio do CNPJ nada saiu: e' espera, e nao "nada novo"
        let bloqueado = DesfechoDfe::Aguarde {
            ate,
            motivo: MotivoEspera::ConsumoIndevido,
        };
        let c = Contagem::default();
        let r = DesfechoBusca::de_partes(&bloqueado, Some(ate), c, false, Some(""), "x", 0);
        assert_eq!(r, DesfechoBusca::Espera { ate });
        // o que ainda falta tambem se diz, com a fila em dia ou na espera
        for d in [
            DesfechoDfe::EmDia,
            DesfechoDfe::Aguarde {
                ate,
                motivo: MotivoEspera::FilaEmDia,
            },
        ] {
            let c = Contagem::default();
            let parou = Some("rejeicao 999.");
            let r = DesfechoBusca::de_partes(&d, Some(ate), c, false, parou, "x", 0);
            assert!(r.texto().contains("999"), "{r:?}");
            assert!(r.texto().contains("Ainda falta documento"), "{r:?}");
            assert!(r.texto().contains("10:00"), "{r:?}");
        }
        for d in [
            DesfechoDfe::ConsumoIndevido { ate },
            DesfechoDfe::Rejeitada {
                cstat: "999".into(),
                motivo: "rejeicao de teste".into(),
            },
            DesfechoDfe::Indisponivel,
            DesfechoDfe::Aguarde {
                ate,
                motivo: MotivoEspera::FilaEmDia,
            },
        ] {
            let r = parou(&d, 2, true);
            let tudo = format!("{} {}", r.titulo(), r.texto());
            assert!(tudo.contains("2 notas novas"), "{tudo}");
            assert!(tudo.contains("já não guarda"), "{tudo}");
            assert!(!tudo.contains("Nada foi"), "{tudo}");
            assert!(r.mexeu_na_pasta());
            // sem nota nova, a faixa perdida ainda se diz
            let r = parou(&d, 0, true);
            assert!(r.texto().contains("já não guarda"), "{}", r.texto());
        }
        assert!(parou(&DesfechoDfe::ConsumoIndevido { ate }, 1, false)
            .texto()
            .contains("10:00"));
    }

    #[test]
    fn recusa_do_ambiente_nacional_sem_resposta_e_erro_antes_de_enviar() {
        let rec = busca(
            &DesfechoDfe::Rejeitada {
                cstat: "999".into(),
                motivo: "rejeicao de teste".into(),
            },
            None,
            0,
        );
        assert!(rec.texto().contains("código 999"), "{}", rec.texto());
        assert_eq!(rec.gravidade(), Gravidade::Erro);
        let sem = busca(&DesfechoDfe::Indisponivel, None, 0);
        assert!(sem.texto().contains("Nada foi perdido"));
        let rede = DesfechoBusca::da_busca(Err(Erro::Rede("tempo esgotado".into())), 0);
        assert!(matches!(rede, DesfechoBusca::SemResposta { .. }));
        // a falha de depois das primeiras notas nao as esconde
        for e in [
            Erro::Rede("tempo esgotado".into()),
            Erro::Entrada("notas: nao foi possivel gravar".into()),
        ] {
            let d = DesfechoBusca::da_busca(Err(e), 2);
            assert!(d.texto().contains("2 notas novas"), "{d:?}");
            assert_ne!(d.titulo(), "Nada foi enviado");
        }
        let pasta = DesfechoBusca::da_busca(Err(Erro::Entrada("notas: x".into())), 0);
        assert_eq!(pasta.titulo(), "A busca não terminou");
        let uso = DesfechoBusca::da_busca(Err(Erro::Uso("informe o CNPJ".into())), 0);
        assert!(matches!(uso, DesfechoBusca::Recusado { .. }));
        assert_eq!(uso.titulo(), "Nada foi enviado");
    }

    #[test]
    fn a_recusa_de_prazo_nao_inventa_prazo() {
        let t = orientacao_da_recusa("596");
        assert!(t.contains("não o calcula"));
        assert!(!t.chars().any(|c| c.is_ascii_digit()), "{t}");
    }

    #[test]
    fn a_resposta_registrada_vira_a_resposta_da_lista() {
        assert_eq!(
            resposta_registrada(TipoManifestacao::Confirmacao),
            RespostaDada::Confirmada
        );
        assert_eq!(
            resposta_registrada(TipoManifestacao::NaoRealizada),
            RespostaDada::NaoRealizada
        );
    }
}
