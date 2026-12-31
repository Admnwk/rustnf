// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a SEFAZ respondeu a "Conferir na SEFAZ" (consulta pela chave) e a "Retomar" (a nota enviada sem resposta),
//! como tipo da tela, com o texto em portugues e o que fazer. Sem janela.

use rustnf::nfe::sefaz::Desfecho;
use rustnf_app::erro::Erro;
use rustnf_app::nfe::{Consultada, Retomada};
use rustnf_app::notas::nfe::{EventoGuardado, Situacao};

use super::certificado::Gravidade;
use super::mascara::{frase, PEDIDO_EM_ABERTO};
use super::nfe_eventos::{texto_das_duas_notas, DesfechoNfe, EVENTO_SEM_PASTA};

/// "1 nota segue" / "3 notas seguem": o numero e a forma certa, sem o "(s)".
#[must_use]
pub fn contagem(n: usize, um: &str, varios: &str) -> String {
    rustnf::texto::quantas(n, um, varios)
}

/// O evento que a consulta trouxe para a pasta, pelo nome.
fn nome_do_guardado(e: &EventoGuardado) -> String {
    match e.tipo.as_str() {
        "110110" => format!("{}ª carta de correção", e.sequencia),
        "110111" => "cancelamento da nota".into(),
        "110130" => "comprovante de entrega".into(),
        "110131" => "cancelamento do comprovante de entrega".into(),
        "110192" => "insucesso na entrega".into(),
        "110193" => "cancelamento do insucesso na entrega".into(),
        outro => format!("evento {outro}"),
    }
}

/// O que a consulta achou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsultaNfe {
    /// A cor do aviso.
    pub gravidade: Gravidade,
    /// Uma linha.
    pub titulo: String,
    /// O que aconteceu e o que fazer.
    pub texto: String,
    /// O codigo da SEFAZ, em segundo plano (vazio se nao ha).
    pub codigo: String,
    /// O protocolo, quando a nota esta autorizada.
    pub protocolo: String,
    /// A situacao da nota na pasta depois da consulta; `None` = a nota nao esta na pasta ou saiu dela.
    pub situacao: Option<Situacao>,
    /// A consulta mudou ou pode ter mudado a situacao da nota na pasta (a tela le a pasta de novo).
    pub mexeu_na_pasta: bool,
    /// Ate' que carta de correcao a consulta mostrou, guardada na pasta ou nao; zero se nenhuma.
    pub ultima_carta: u32,
    /// Por que a consulta nao foi feita ou nao teve resposta; `None` = a SEFAZ respondeu.
    sem_resposta: Option<String>,
}

impl ConsultaNfe {
    /// A conferencia que nao teve resposta nao toma o lugar do pedido que ficou sem resposta (a carta, a inutilizacao, a
    /// entrega): ele segue em aberto, com o motivo.
    #[must_use]
    pub fn pedido_em_aberto(&self) -> Option<DesfechoNfe> {
        let motivo = self.sem_resposta.as_ref()?;
        Some(DesfechoNfe::SemResposta {
            texto: format!(
                "{}. {}. {PEDIDO_EM_ABERTO}",
                self.titulo,
                motivo.trim_end_matches('.')
            ),
        })
    }

    fn nova(g: Gravidade, titulo: &str, texto: impl Into<String>) -> Self {
        Self {
            gravidade: g,
            titulo: titulo.into(),
            texto: texto.into(),
            codigo: String::new(),
            protocolo: String::new(),
            situacao: None,
            mexeu_na_pasta: false,
            ultima_carta: 0,
            sem_resposta: None,
        }
    }

    /// O resultado de `consultar`.
    #[must_use]
    pub fn do_resultado(r: Result<Consultada, Erro>) -> Self {
        let c = match r {
            Ok(c) => c,
            Err(Erro::Rede(t)) => {
                let mut s = Self::nova(
                    Gravidade::Aviso,
                    "Sem resposta da SEFAZ",
                    format!(
                        "{} Não emita outra nota no lugar: consulte de novo daqui a pouco.",
                        frase(&t)
                    ),
                );
                s.sem_resposta = Some(frase(&t));
                return s;
            }
            Err(e) => {
                let motivo = frase(&e.mensagem());
                let mut s = Self::nova(
                    Gravidade::Erro,
                    "Nada foi consultado",
                    format!("Nada foi enviado. {motivo}"),
                );
                s.sem_resposta = Some(motivo);
                return s;
            }
        };
        let mut s = match &c.resultado.desfecho {
            Desfecho::Autorizada {
                cstat, protocolo, ..
            } => {
                let mut s = Self::nova(
                    Gravidade::Ok,
                    "A nota está autorizada",
                    if c.resultado.recuperada {
                        "A SEFAZ confirma que a nota vale. A resposta do envio tinha se perdido e a consulta a achou: nenhuma nota nova foi criada."
                    } else {
                        "A SEFAZ confirma que a nota vale."
                    },
                );
                s.codigo.clone_from(cstat);
                s.protocolo.clone_from(protocolo);
                s
            }
            Desfecho::Cancelada { cstat, .. } => {
                let mut s = Self::nova(
                    Gravidade::Aviso,
                    "A nota está cancelada",
                    "A SEFAZ informa que esta nota foi cancelada: ela não vale mais.",
                );
                s.codigo.clone_from(cstat);
                s
            }
            Desfecho::Denegada { cstat, motivo, .. } => {
                let mut s = Self::nova(
                    Gravidade::Erro,
                    "Uso denegado",
                    format!("{} A nota não vale e o número foi gasto.", frase(motivo)),
                );
                s.codigo.clone_from(cstat);
                s
            }
            Desfecho::Rejeitada { cstat, motivo } => {
                let mut s = Self::nova(
                    Gravidade::Erro,
                    "A SEFAZ recusou a nota",
                    format!("{} A nota não existe fiscalmente. Se ela estava como sem resposta, saiu da lista e o número volta a ficar livre.", frase(motivo)),
                );
                s.codigo.clone_from(cstat);
                s
            }
            Desfecho::NumeroJaUsado { motivo, .. } => Self::nova(
                Gravidade::Erro,
                "Número já usado",
                frase(motivo),
            ),
            Desfecho::EmProcessamento { .. } => Self::nova(
                Gravidade::Aviso,
                "A SEFAZ ainda está processando",
                "Consulte de novo em instantes.",
            ),
            Desfecho::NaoRecebida => Self::nova(
                Gravidade::Aviso,
                "A SEFAZ não recebeu esta nota",
                "A SEFAZ não tem esta chave. Se a nota está como sem resposta na lista, use Retomar: o programa reenvia a mesma nota, nunca uma nova.",
            ),
            Desfecho::SoEpec { motivo } => Self::nova(
                Gravidade::Aviso,
                "Só o EPEC está registrado",
                frase(motivo),
            ),
            Desfecho::Indisponivel { motivo, .. } => Self::nova(
                Gravidade::Aviso,
                "Serviço da SEFAZ parado",
                format!("{} Tente de novo mais tarde.", frase(motivo)),
            ),
            Desfecho::ConsultaRecusada { cstat, motivo } => {
                let mut s = Self::nova(
                    Gravidade::Aviso,
                    "A SEFAZ não aceitou a consulta",
                    format!(
                        "{} Isso não diz nada da nota: ela continua como estava na lista. Consulte de novo mais tarde e não emita outra no lugar.",
                        frase(motivo)
                    ),
                );
                s.codigo.clone_from(cstat);
                s
            }
            _ => Self::nova(
                Gravidade::Aviso,
                "Sem resposta da SEFAZ",
                "A SEFAZ não respondeu. Não emita outra nota no lugar: consulte de novo daqui a pouco.",
            ),
        };
        if c.resultado.outro_conteudo {
            s.texto = format!("{} {}", s.texto, super::nfe_emissao::XML_DE_OUTRO);
            if s.gravidade == Gravidade::Ok {
                s.gravidade = Gravidade::Aviso;
            }
        }
        if c.em_outra_janela {
            // o que a SEFAZ disse e' da versao de antes, e a pasta nao mudou: nada do texto acima vale
            s = Self::nova(
                Gravidade::Aviso,
                "Nota em outra janela",
                "Esta nota está sendo enviada ou corrigida em outra janela, e a lista ficou como ela a deixou. Consulte de novo em instantes, e não emita outra nota no lugar.",
            );
        }
        // nenhuma destas diz se o pedido de antes foi registrado
        s.sem_resposta = (c.em_outra_janela
            || matches!(
                c.resultado.desfecho,
                Desfecho::SemResposta
                    | Desfecho::Indisponivel { .. }
                    | Desfecho::ConsultaRecusada { .. }
            ))
        .then(|| s.texto.clone());
        if !c.eventos_guardados.is_empty() {
            let nomes: Vec<String> = c.eventos_guardados.iter().map(nome_do_guardado).collect();
            s.texto = format!(
                "{} A SEFAZ tem um registro que faltava na pasta de notas, e ele foi guardado: {}.",
                s.texto,
                nomes.join(", ")
            );
        }
        if c.evento_sem_pasta {
            s.texto = format!("{} {EVENTO_SEM_PASTA}", s.texto);
            s.gravidade = Gravidade::Aviso;
        }
        if let Some(d) = c.aviso {
            s.texto = format!("{} {}", s.texto, texto_das_duas_notas(d));
            if s.gravidade == Gravidade::Ok {
                s.gravidade = Gravidade::Aviso;
            }
        }
        s.situacao = c.situacao;
        s.ultima_carta = c.ultima_carta;
        s.mexeu_na_pasta = true;
        s
    }
}

/// O que a retomada fez com uma nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDaRetomada {
    /// A chave da nota.
    pub chave: String,
    /// O numero da nota.
    pub numero: String,
    /// O que aconteceu.
    pub texto: String,
    /// A cor.
    pub gravidade: Gravidade,
    /// A situacao depois; `None` = saiu da pasta (recusada).
    pub situacao: Option<Situacao>,
    /// A SEFAZ nao a tinha: a retomada a enviou (e nao so' achou a que ja estava la').
    pub enviada: bool,
    /// Que fim ela levou; `None` = segue como estava, ou nao se sabe por aqui.
    pub destino: Option<Destino>,
}

/// O fim da nota pelo que a SEFAZ respondeu. So' os dois primeiros deixam enviar a venda de novo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destino {
    /// A SEFAZ recusou a nota, e o numero volta a ser o proximo livre.
    NumeroLivre,
    /// O EPEC venceu sem se registrar, ou o numero esta inutilizado: a venda nao saiu, e o numero fica pulado.
    NumeroGasto,
    /// O numero e' de outra nota, que pode ser a desta venda.
    NumeroDeOutra,
    /// Trocada por um EPEC: a venda e' a da outra nota.
    Trocada,
    /// Trocada por um EPEC que tambem nao vale, ou que nao se leu: a venda pode ter ficado sem nota.
    SemNota,
    /// O EPEC esta registrado, e a pasta nao gravou isso.
    ComEpec {
        /// O protocolo; vazio = a SEFAZ nao o disse.
        protocolo: String,
        /// A nota segue na pasta: e' por Retomar que se transmite.
        na_pasta: bool,
    },
}

/// O que a retomada fez com o lote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumoDaRetomada {
    /// A cor do resumo.
    pub gravidade: Gravidade,
    /// A frase do resumo.
    pub texto: String,
    /// Uma linha por nota.
    pub linhas: Vec<LinhaDaRetomada>,
}

impl ResumoDaRetomada {
    /// O resultado de `retomar`.
    #[must_use]
    pub fn do_resultado(r: Result<Vec<Retomada>, Erro>) -> Self {
        let feitos = match r {
            Ok(f) => f,
            Err(e) => {
                return Self {
                    gravidade: Gravidade::Erro,
                    texto: format!("Nada foi enviado. {}", frase(&e.mensagem())),
                    linhas: Vec::new(),
                }
            }
        };
        if feitos.is_empty() {
            return Self {
                gravidade: Gravidade::Neutro,
                texto: "Não há nota sem resposta para retomar.".into(),
                linhas: Vec::new(),
            };
        }
        let linhas: Vec<LinhaDaRetomada> = feitos.iter().map(linha).collect();
        // a trocada por um EPEC pede uma providencia (o aviso diz qual), nao outra tentativa
        let pedem = feitos
            .iter()
            .filter(|f| {
                let outra_janela = matches!(f.status, "" | "epec_sem_nota") && f.situacao.is_none();
                providencia(f).is_some()
                    || f.duas_notas.is_some()
                    || outra_janela
                    || f.status == "epec_sem_marca"
            })
            .count();
        let sem = feitos
            .iter()
            .filter(|f| matches!(f.situacao, Some(Situacao::Pendente | Situacao::Epec)))
            .filter(|f| providencia(f).is_none())
            .filter(|f| !matches!(f.status, "outro_ambiente" | "rejeitada" | "epec_sem_marca"))
            .filter(|f| !f.recusa_sem_gravar())
            .count();
        let de_outro = feitos
            .iter()
            .filter(|f| f.status == "outro_ambiente")
            .count();
        let vencidas = feitos.iter().filter(|f| f.status == "epec_vencido").count();
        let recusadas = linhas
            .iter()
            .filter(|l| l.gravidade == Gravidade::Erro)
            .count()
            .saturating_sub(vencidas);
        // a UF e' a mesma no lote todo
        let inutiliza = feitos
            .iter()
            .any(|f| f.status == "epec_vencido" && f.a_fazer() == "inutilizar");
        let venceu = if vencidas > 0 {
            format!(
                "{} da lista: o prazo do EPEC passou sem ele chegar à SEFAZ.{}",
                contagem(vencidas, "nota saiu", "notas saíram"),
                if inutiliza {
                    " Inutilize o número."
                } else {
                    ""
                }
            )
        } else {
            String::new()
        };
        let ficou = feitos.iter().any(|f| {
            f.recusa_sem_gravar()
                || (f.status == "rejeitada"
                    && matches!(f.situacao, Some(Situacao::Pendente | Situacao::Epec))
                    && !f.segue_inutilizada())
        });
        let inutilizada = feitos.iter().any(Retomada::segue_inutilizada);
        let (gravidade, texto) = if sem > 0 {
            (
                Gravidade::Aviso,
                format!(
                    "{} sem resposta da SEFAZ: tente de novo mais tarde e não emita outra nota no lugar.",
                    contagem(sem, "nota segue", "notas seguem")
                ),
            )
        } else if recusadas > 0 {
            (
                Gravidade::Erro,
                format!(
                    "{} pela SEFAZ.{}{} {venceu}",
                    contagem(
                        recusadas,
                        "nota foi recusada ou denegada",
                        "notas foram recusadas ou denegadas"
                    ),
                    if ficou {
                        " A que segue na lista ainda pode valer: não emita outra no lugar."
                    } else {
                        ""
                    },
                    if inutilizada {
                        " A que tem o número inutilizado não será autorizada: fale com o contador."
                    } else {
                        ""
                    }
                ),
            )
        } else if vencidas > 0 {
            (Gravidade::Erro, venceu)
        } else if pedem > 0 {
            (
                Gravidade::Aviso,
                format!(
                    "{} uma providência sua: veja abaixo.",
                    contagem(pedem, "nota pede", "notas pedem")
                ),
            )
        } else if de_outro > 0 {
            (
                Gravidade::Aviso,
                format!(
                    "{} do outro ambiente (teste ou produção): volte a ele nas Configurações para retomar.",
                    contagem(de_outro, "nota é", "notas são")
                ),
            )
        } else if linhas.iter().any(|l| l.gravidade == Gravidade::Aviso) {
            (
                Gravidade::Aviso,
                "A SEFAZ respondeu sobre todas as notas, com ressalva: veja abaixo.".to_string(),
            )
        } else {
            (
                Gravidade::Ok,
                "Todas as notas foram resolvidas pela SEFAZ.".to_string(),
            )
        };
        Self {
            gravidade,
            texto,
            linhas,
        }
    }
}

/// O que a pessoa tem de fazer com a nota que um EPEC substituiu: cancelar, inutilizar, retomar de novo ou falar com o contador.
fn providencia(f: &Retomada) -> Option<String> {
    let aviso = f
        .aviso
        .as_ref()
        .filter(|_| !f.a_fazer().is_empty() && f.status != "epec_vencido")?;
    Some(match (f.a_fazer(), f.status) {
        ("inutilizar", _) => format!(
            "a SEFAZ não tem esta nota: use Inutilizar números com o {}{}",
            f.numero,
            if f.venda_sem_nota() {
                ". A do EPEC no lugar dela também não será autorizada: a venda ficou sem nota, fale com o seu contador"
            } else {
                ""
            }
        ),
        ("consultar", "nao_recebida") if f.espera_a_confirmacao() => {
            "a SEFAZ não tem esta nota, trocada por outra em EPEC. Use Retomar de novo daqui a 1 hora, para confirmar: aí ela sai da lista"
                .to_string()
        }
        ("consultar", "nao_recebida") => {
            "a SEFAZ não tem esta nota, e o EPEC no lugar dela ainda está sem resposta: use Retomar de novo"
                .to_string()
        }
        _ => aviso.clone(),
    })
}

/// A retomada mandou a nota (ou o EPEC dela), em vez de so' achar na consulta o que ja estava la'.
fn enviou(f: &Retomada) -> bool {
    matches!(f.acao, "reenviou" | "transmitiu" | "registrou")
}

/// A nota que nao troca de numero (off-line ou do EPEC), com ele inutilizado: corrigir nao adianta.
pub const TEXTO_SEGUE_INUTILIZADA: &str = "a SEFAZ recusou porque o número está inutilizado, e esta nota não será autorizada com ele: fale com o seu contador antes de emitir outra";

/// O EPEC existe e a nota dele saiu da pasta: o numero nao esta livre.
pub const TEXTO_EPEC_SEM_NOTA: &str = "o EPEC está registrado, mas a nota saiu da pasta de notas durante o envio e não foi transmitida: anote a chave e o protocolo do EPEC e fale com o seu contador antes de emitir outra";

/// Que fim a nota levou; `None` = segue como estava, ou ninguem sabe por aqui (outra janela a tirou).
fn destino(f: &Retomada) -> Option<Destino> {
    match (f.status, f.situacao) {
        ("epec_sem_nota" | "epec_sem_marca", s) => {
            // CALADO-OK: sem o protocolo, a tela diz que ele nao esta na pasta de notas
            let protocolo = f.resultado["protocolo"].as_str().unwrap_or_default();
            Some(Destino::ComEpec {
                protocolo: protocolo.to_string(),
                na_pasta: s.is_some(),
            })
        }
        (_, Some(_)) => None,
        _ if f.numero_de_outra() => Some(Destino::NumeroDeOutra),
        _ if f.numero_inutilizado() => Some(Destino::NumeroGasto),
        ("rejeitada", None) => Some(Destino::NumeroLivre),
        ("epec_vencido", None) => Some(Destino::NumeroGasto),
        ("numero_pulado", None) if f.venda_sem_nota() => Some(Destino::SemNota),
        ("numero_pulado", None) => Some(Destino::Trocada),
        _ => None,
    }
}

fn linha(f: &Retomada) -> LinhaDaRetomada {
    if let Some(aviso) = providencia(f) {
        return LinhaDaRetomada {
            chave: f.chave.clone(),
            numero: f.numero.clone(),
            texto: aviso,
            gravidade: Gravidade::Aviso,
            situacao: f.situacao,
            enviada: enviou(f),
            destino: destino(f),
        };
    }
    if (f.acao, f.status) == ("registrou", "rejeitada") {
        // o que corrigir esta no motivo da SEFAZ
        let fim = if f.situacao.is_some() {
            "a nota segue pendente"
        } else if f.numero_de_outra() {
            "a nota saiu da lista. O número dela já é de outra nota: confira se a venda já saiu antes de emitir de novo"
        } else {
            "a nota saiu da lista"
        };
        return LinhaDaRetomada {
            chave: f.chave.clone(),
            numero: f.numero.clone(),
            texto: format!(
                "a SEFAZ recusou o EPEC desta nota, e {fim}: {}",
                // CALADO-OK: sem a frase da SEFAZ, a linha ainda diz que ela recusou e o que houve com a nota
                f.resultado["frase"].as_str().unwrap_or_default()
            ),
            gravidade: Gravidade::Erro,
            situacao: f.situacao,
            enviada: enviou(f),
            destino: destino(f),
        };
    }
    let (gravidade, texto) = match (f.status, f.situacao) {
        ("autorizada", Some(Situacao::Pendente | Situacao::Epec)) => (
            Gravidade::Aviso,
            "a SEFAZ autorizou esta nota, mas a pasta ainda não guardou o resultado",
        ),
        ("autorizada", _) => (
            Gravidade::Ok,
            if f.acao == "reenviou" || f.acao == "transmitiu" {
                "a SEFAZ não a tinha recebido: a mesma nota foi reenviada e autorizada"
            } else {
                "a SEFAZ já a tinha autorizado: agora a pasta está em dia"
            },
        ),
        ("cancelada", _) => (Gravidade::Aviso, "a SEFAZ informa que foi cancelada"),
        ("consulta_recusada", _) => (
            Gravidade::Aviso,
            "a SEFAZ não aceitou a consulta agora: a nota segue como estava; tente de novo mais tarde, sem emitir outra",
        ),
        ("denegada", _) => (Gravidade::Erro, "a SEFAZ negou o uso desta nota"),
        ("epec_vencido", _) => (
            Gravidade::Erro,
            if f.a_fazer() == "inutilizar" {
                "o EPEC não chegou a ser registrado e o prazo de 1 dia passou: a nota saiu da lista; inutilize o número dela"
            } else {
                "o EPEC não chegou a ser registrado e o prazo de 1 dia passou: a nota saiu da lista, e o número dela fica pulado, sem nada a enviar"
            },
        ),
        ("numero_pulado", _) if f.venda_sem_nota() => (
            Gravidade::Aviso,
            "a SEFAZ confirmou que não tem esta nota, e ela saiu da lista. Confira a que estava no lugar dela, por EPEC: ela foi cancelada ou denegada, ou não se leu, e a venda pode ter ficado sem nota",
        ),
        ("numero_pulado", _) => (
            Gravidade::Ok,
            "a SEFAZ confirmou que não tem esta nota, trocada por outra em EPEC: ela saiu da lista, e o número dela fica pulado, sem nada a enviar",
        ),
        ("outro_ambiente", _) => (
            Gravidade::Aviso,
            "é do outro ambiente (teste ou produção): volte a ele nas Configurações para retomá-la",
        ),
        ("epec_sem_nota", _) => (Gravidade::Aviso, TEXTO_EPEC_SEM_NOTA),
        // `situacao` None = a recusa tirou a nota da pasta (`rustnf-app/src/nfe/retomada.rs:34`); a NFC-e off-line
        // recusada continua na pasta, pendente com a recusa anotada
        ("numero_ja_usado", None) => (
            Gravidade::Erro,
            "a SEFAZ recusou porque o número já é de outra nota: esta não vale e saiu da lista. Confira se a venda já saiu na outra antes de emitir de novo",
        ),
        ("rejeitada", None) if f.numero_inutilizado() => (
            Gravidade::Erro,
            "a SEFAZ recusou porque o número está inutilizado: a nota saiu da lista, e a venda sai com o número seguinte",
        ),
        ("rejeitada", None) => (
            Gravidade::Erro,
            "a SEFAZ recusou: a nota saiu da lista e o número voltou a ficar livre",
        ),
        _ if f.segue_inutilizada() => (Gravidade::Erro, TEXTO_SEGUE_INUTILIZADA),
        _ if f.recusa_sem_gravar() => (
            Gravidade::Erro,
            "a SEFAZ recusou, e a pasta de notas não gravou isso: a nota segue pendente; acerte a pasta e use Retomar antes de emitir outra",
        ),
        _ if f.corrige_em_epec() => (
            Gravidade::Erro,
            "a SEFAZ recusou a transmissão: a nota segue em contingência com a mesma chave; abra-a na lista e use Corrigir e transmitir",
        ),
        ("rejeitada" | "numero_ja_usado", Some(_)) => (
            Gravidade::Erro,
            "a SEFAZ recusou a transmissão: a nota segue pendente com a mesma chave; corrija o que ela apontou e transmita de novo",
        ),
        // a SEFAZ ja respondeu, ou nem foi consultada: o aviso diz o que falta
        ("" | "epec_sem_marca", _) if f.aviso.is_some() => {
            // CALADO-OK: o `if` do braco garante o aviso
            (Gravidade::Aviso, f.aviso.as_deref().unwrap_or_default())
        }
        ("indisponivel", Some(_)) => (
            Gravidade::Aviso,
            "a SEFAZ não atendeu o pedido agora: tente de novo mais tarde, sem emitir outra nota",
        ),
        (_, Some(Situacao::Pendente | Situacao::Epec)) => (
            Gravidade::Aviso,
            "segue sem resposta: tente de novo mais tarde, sem emitir outra nota",
        ),
        _ => (Gravidade::Neutro, "sem mudança"),
    };
    // o que a pasta nao guardou direito vai junto do que a SEFAZ disse; nos primeiros o texto ja' diz tudo
    let (gravidade, texto) = match (f.status, &f.aviso) {
        (
            "" | "outro_ambiente" | "epec_vencido" | "epec_sem_nota" | "epec_sem_marca"
            | "numero_pulado",
            _,
        )
        | (_, None) => (gravidade, texto.to_string()),
        (_, Some(aviso)) => (
            if gravidade == Gravidade::Ok {
                Gravidade::Aviso
            } else {
                gravidade
            },
            format!("{texto}. Atenção: {aviso}"),
        ),
    };
    let (gravidade, texto) = match f.duas_notas {
        Some(d) => (
            if gravidade == Gravidade::Ok {
                Gravidade::Aviso
            } else {
                gravidade
            },
            format!(
                "{}. {}",
                texto.trim_end_matches('.'),
                texto_das_duas_notas(d)
            ),
        ),
        None => (gravidade, texto),
    };
    LinhaDaRetomada {
        chave: f.chave.clone(),
        numero: f.numero.clone(),
        texto,
        gravidade,
        situacao: f.situacao,
        enviada: enviou(f),
        destino: destino(f),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use rustnf_app::nfe::DuasNotas;
    use serde_json::Value;

    #[test]
    fn contagem_usa_o_singular_so_para_um() {
        assert_eq!(contagem(1, "nota segue", "notas seguem"), "1 nota segue");
        assert_eq!(contagem(0, "nota segue", "notas seguem"), "0 notas seguem");
        assert_eq!(contagem(3, "nota segue", "notas seguem"), "3 notas seguem");
    }

    /// So' o EPEC registrado cuja nota saiu da pasta traz o protocolo; a nota que so' outra janela resolveu, nao.
    #[test]
    fn o_epec_da_nota_que_saiu_da_pasta_traz_o_protocolo() {
        let com_epec = |protocolo: &str, na_pasta| {
            Some(Destino::ComEpec {
                protocolo: protocolo.into(),
                na_pasta,
            })
        };
        assert_eq!(linha(&feita("", "registrou", None)).destino, None);
        // pelo 124 a SEFAZ da UF nao diz o protocolo
        let pelo_124 = linha(&feita("epec_sem_nota", "consultou", None));
        assert_eq!(pelo_124.destino, com_epec("", false));
        let sem_marca = feita("epec_sem_marca", "consultou", Some(Situacao::Pendente));
        assert_eq!(linha(&sem_marca).destino, com_epec("", true));
        assert!(!pelo_124.texto.contains("livre"), "{}", pelo_124.texto);
        let mut f = feita("epec_sem_nota", "registrou", None);
        f.resultado = serde_json::json!({"protocolo": "891"});
        assert_eq!(linha(&f).destino, com_epec("891", false));
        let resumo = ResumoDaRetomada::do_resultado(Ok(vec![f]));
        assert!(resumo.texto.contains("providência"), "{}", resumo.texto);
    }

    /// So' a recusa da SEFAZ solta o numero; sem prova, `None`.
    #[test]
    fn so_a_recusa_da_sefaz_diz_que_o_numero_esta_livre() {
        let de = |status, s| linha(&feita(status, "transmitiu", s)).destino;
        assert_eq!(de("rejeitada", None), Some(Destino::NumeroLivre));
        assert_eq!(de("epec_vencido", None), Some(Destino::NumeroGasto));
        assert_eq!(de("numero_pulado", None), Some(Destino::Trocada));
        let mut sem_nota = feita("numero_pulado", "consultou", None);
        sem_nota.resultado = serde_json::json!({"sem_nota": true});
        assert_eq!(linha(&sem_nota).destino, Some(Destino::SemNota));
        // o numero e' de outra nota: na autorizacao (539) e no registro do EPEC (485, 661 e 662)
        let usado = linha(&feita("numero_ja_usado", "reenviou", None));
        let mut do_epec = feita("rejeitada", "registrou", None);
        do_epec.resultado = serde_json::json!({"cstat": "661", "frase": "Rejeicao"});
        for l in [usado, linha(&do_epec)] {
            assert_eq!(l.destino, Some(Destino::NumeroDeOutra));
            assert!(!l.texto.contains("livre"), "{}", l.texto);
        }
        do_epec.resultado = serde_json::json!({"cstat": "302"});
        assert_eq!(linha(&do_epec).destino, Some(Destino::NumeroLivre));
        // inutilizado: a venda nao saiu, e o numero nao volta
        do_epec.resultado = serde_json::json!({"cstat": "662"});
        assert_eq!(linha(&do_epec).destino, Some(Destino::NumeroGasto));
        let mut inutilizado = feita("rejeitada", "reenviou", None);
        inutilizado.resultado = serde_json::json!({"cstat": "206"});
        let l = linha(&inutilizado);
        assert_eq!(l.destino, Some(Destino::NumeroGasto));
        assert!(!l.texto.contains("livre"), "{}", l.texto);
        for status in ["", "sem_resposta", "indisponivel"] {
            assert_eq!(de(status, None), None, "{status}");
        }
        assert_eq!(de("rejeitada", Some(Situacao::Pendente)), None);
        // a que segue na pasta (off-line ou em EPEC) nao troca de numero: corrigir nao adianta
        for s in [Situacao::Pendente, Situacao::Epec] {
            let mut segue = feita("rejeitada", "transmitiu", Some(s));
            segue.chave = format!("{}9{}", "3".repeat(34), "0".repeat(9));
            segue.resultado = serde_json::json!({"cstat": "206"});
            let l = linha(&segue);
            assert_eq!(l.destino, None);
            assert_eq!(l.texto, TEXTO_SEGUE_INUTILIZADA);
            let aviso = segue.aviso_inteiro().unwrap();
            assert!(
                aviso.contains("contador") && !aviso.contains("corrija"),
                "{aviso}"
            );
            let resumo = ResumoDaRetomada::do_resultado(Ok(vec![segue.clone()]));
            assert!(
                resumo.texto.contains("contador") && !resumo.texto.contains("ainda pode valer"),
                "{}",
                resumo.texto
            );
            let erro = rustnf_app::nfe::erro_da_retomada(&[segue]).unwrap();
            let erro = erro.to_string();
            assert!(
                erro.contains("contador") && !erro.contains("corrija"),
                "{erro}"
            );
        }
        let usado = feita("numero_ja_usado", "reenviou", Some(Situacao::Pendente));
        let resumo = ResumoDaRetomada::do_resultado(Ok(vec![usado.clone()]));
        assert!(!resumo.texto.contains("sem resposta"), "{}", resumo.texto);
        let erro = rustnf_app::nfe::erro_da_retomada(&[usado]).unwrap();
        assert!(!erro.to_string().contains("sem resultado"), "{erro}");
        // a comum so' ficou porque a pasta nao gravou a recusa: Retomar, e nao o contador
        let mut comum = feita("rejeitada", "reenviou", Some(Situacao::Pendente));
        comum.resultado = serde_json::json!({"cstat": "206"});
        let l = linha(&comum);
        assert!(
            l.texto.contains("use Retomar") && !l.texto.contains("contador"),
            "{}",
            l.texto
        );
    }

    /// A pasta que nao marcou o EPEC pede uma providencia: o Ambiente Nacional respondeu, e nao e' nota sem resposta.
    #[test]
    fn o_epec_que_a_pasta_nao_marcou_nao_e_nota_sem_resposta() {
        let mut f = feita("epec_sem_marca", "registrou", Some(Situacao::Pendente));
        f.aviso = Some("o EPEC esta registrado".into());
        assert_eq!(linha(&f).texto, "o EPEC esta registrado");
        let resumo = ResumoDaRetomada::do_resultado(Ok(vec![f]));
        assert!(
            resumo.texto.contains("providência") && !resumo.texto.contains("sem resposta"),
            "{}",
            resumo.texto
        );
    }

    fn feita(status: &'static str, acao: &'static str, s: Option<Situacao>) -> Retomada {
        Retomada {
            chave: "k".into(),
            serie: "1".into(),
            numero: "7".into(),
            acao,
            resultado: Value::Null,
            situacao: s,
            aviso: None,
            duas_notas: None,
            status,
        }
    }

    #[test]
    fn recusa_que_deixa_a_nota_na_pasta_nao_diz_que_o_numero_ficou_livre() {
        let outra = linha(&feita("outro_ambiente", "nada", Some(Situacao::Pendente)));
        assert!(outra.texto.contains("outro ambiente"), "{}", outra.texto);
        let mut epec = feita("rejeitada", "registrou", Some(Situacao::Pendente));
        epec.resultado =
            serde_json::json!({"frase": "EPEC rejeitado (230): IE do emitente nao cadastrada"});
        let texto = linha(&epec).texto;
        assert!(
            texto.contains("(230)") && texto.contains("segue pendente"),
            "{texto}"
        );
        let r = ResumoDaRetomada::do_resultado(Ok(vec![epec]));
        assert!(
            r.texto.contains("recusada")
                && r.texto.contains("não emita outra")
                && !r.texto.contains("sem resposta"),
            "{}",
            r.texto
        );
        let em_epec = linha(&feita("rejeitada", "transmitiu", Some(Situacao::Epec)));
        assert!(
            em_epec.texto.contains("Corrigir e transmitir") && em_epec.gravidade == Gravidade::Erro,
            "{}",
            em_epec.texto
        );
        let mut sem_evento = feita("autorizada", "transmitiu", Some(Situacao::Autorizada));
        sem_evento.aviso = Some("a pasta nao guardou o evento".into());
        let l = linha(&sem_evento);
        assert!(l.texto.contains("nao guardou o evento"));
        assert_eq!(l.gravidade, Gravidade::Aviso, "com ressalva nao e' verde");
        let r = ResumoDaRetomada::do_resultado(Ok(vec![sem_evento.clone()]));
        assert_eq!(r.gravidade, Gravidade::Aviso, "{}", r.texto);
        sem_evento.status = "sem_resposta";
        sem_evento.situacao = Some(Situacao::Epec);
        assert!(linha(&sem_evento).texto.contains("nao guardou o evento"));
        sem_evento.status = "numero_ja_usado";
        assert!(linha(&sem_evento).texto.contains("nao guardou o evento"));
        let vencido = feita("epec_vencido", "consultou", None);
        let r = ResumoDaRetomada::do_resultado(Ok(vec![vencido]));
        assert_eq!(r.gravidade, Gravidade::Erro);
        assert!(!r.texto.contains("recusada"), "{}", r.texto);
        let mut os_dois = vec![
            feita("epec_vencido", "consultou", None),
            feita("rejeitada", "reenviou", None),
        ];
        let l = linha(&os_dois[0]);
        assert!(
            l.texto.contains("fica pulado") && !l.texto.contains("inutilize"),
            "{l:?}"
        );
        let r = ResumoDaRetomada::do_resultado(Ok(os_dois.clone()));
        assert!(!r.texto.contains("Inutilize"), "{}", r.texto);
        // a UF que ainda inutiliza
        os_dois[0].resultado = serde_json::json!({"a_fazer": "inutilizar"});
        os_dois[0].aviso = Some("o prazo passou; inutilize o numero 7".into());
        let l = linha(&os_dois[0]);
        assert_eq!(l.gravidade, Gravidade::Erro);
        assert!(l.texto.ends_with("inutilize o número dela"), "{l:?}");
        os_dois[1].chave = "outra".into();
        let r = ResumoDaRetomada::do_resultado(Ok(os_dois));
        // cada linha leva a chave da sua nota: a tela mostra o motivo da nota certa
        let chaves: Vec<_> = r.linhas.iter().map(|l| l.chave.as_str()).collect();
        assert_eq!(chaves, ["k", "outra"]);
        assert!(
            r.texto.contains("1 nota foi recusada") && r.texto.contains("Inutilize"),
            "{}",
            r.texto
        );
        let mut espera = feita("indisponivel", "transmitiu", Some(Situacao::Epec));
        espera.aviso = Some("a SEFAZ nao aceitou o pedido agora (468)".into());
        let espera = linha(&espera).texto;
        assert!(
            espera.contains("(468)") && !espera.contains("sem resposta"),
            "{espera}"
        );
        let mut sem_pasta = feita("autorizada", "consultou", Some(Situacao::Pendente));
        sem_pasta.aviso = Some("a pasta nao gravou o resultado".into());
        let sem_pasta = linha(&sem_pasta);
        assert_eq!(sem_pasta.gravidade, Gravidade::Aviso);
        assert!(!sem_pasta.texto.contains("em dia"), "{}", sem_pasta.texto);
        let mut saiu = feita("", "nada", None);
        saiu.aviso = Some("outra janela a tirou da pasta".into());
        let r = ResumoDaRetomada::do_resultado(Ok(vec![saiu]));
        assert_eq!(r.gravidade, Gravidade::Aviso, "{}", r.texto);
        let mut sem_xml = feita("", "consultou", Some(Situacao::Pendente));
        sem_xml.aviso = Some("a NF-e assinada nao esta na pasta".into());
        assert!(linha(&sem_xml).texto.contains("assinada"));
        let r = ResumoDaRetomada::do_resultado(Ok(vec![feita(
            "outro_ambiente",
            "nada",
            Some(Situacao::Pendente),
        )]));
        assert!(
            r.texto.contains("outro ambiente") && !r.texto.contains("sem resposta"),
            "{}",
            r.texto
        );
        let vencido = linha(&feita("epec_vencido", "consultou", None));
        assert!(
            vencido.texto.contains("prazo de 1 dia"),
            "{}",
            vencido.texto
        );
        let saiu = linha(&feita("rejeitada", "consultou", None));
        assert!(
            saiu.texto.contains("número voltou a ficar livre"),
            "{saiu:?}"
        );
        // a off-line recusada fica na pasta (o `tpEmis` 9 esta na chave)
        let mut off_line = feita("rejeitada", "transmitiu", Some(Situacao::Pendente));
        off_line.chave = format!("{}9{}", "3".repeat(34), "0".repeat(9));
        let ficou = linha(&off_line);
        assert!(
            ficou.texto.contains("segue pendente com a mesma chave"),
            "{ficou:?}"
        );
        assert!(!ficou.texto.contains("livre"), "{ficou:?}");
        // com a recusa que a pasta nao gravou, ela e a do EPEC se retomam antes: sem a anotacao, a correcao e' recusada
        let mut epec = feita("rejeitada", "transmitiu", Some(Situacao::Epec));
        assert!(linha(&epec).texto.contains("Corrigir e transmitir"));
        for f in [&mut off_line, &mut epec] {
            f.resultado = serde_json::json!({"recusa_nao_gravada": true});
            let texto = linha(f).texto;
            assert!(texto.contains("use Retomar"), "{texto}");
            assert!(!texto.contains("orrij"), "{texto}");
        }
    }

    #[test]
    fn consulta_recusada_na_retomada_diz_que_a_nota_segue_e_nunca_que_o_numero_ficou_livre() {
        let l = linha(&feita(
            "consulta_recusada",
            "consultou",
            Some(Situacao::Pendente),
        ));
        assert_eq!(l.gravidade, Gravidade::Aviso);
        assert!(l.texto.contains("segue como estava"), "{l:?}");
        assert!(!l.texto.contains("livre"), "{l:?}");
        let mut sem_gravar = feita("consulta_recusada", "consultou", Some(Situacao::Pendente));
        sem_gravar.aviso = Some("a SEFAZ recusou (656). a pasta de notas nao gravou".into());
        let l = linha(&sem_gravar);
        assert!(l.texto.contains("nao gravou"), "{l:?}");
    }

    #[test]
    fn retomar_diz_o_que_aconteceu_com_cada_nota() {
        let r = ResumoDaRetomada::do_resultado(Ok(vec![feita(
            "autorizada",
            "consultou",
            Some(Situacao::Autorizada),
        )]));
        assert_eq!(r.gravidade, Gravidade::Ok);
        assert!(r.linhas[0].texto.contains("já a tinha autorizado"));
        assert!(!r.linhas[0].enviada, "so' consultou");
        let autorizada = Some(Situacao::Autorizada);
        for acao in ["reenviou", "transmitiu"] {
            let r = ResumoDaRetomada::do_resultado(Ok(vec![feita("autorizada", acao, autorizada)]));
            assert!(r.linhas[0].enviada, "{acao}");
        }
        let r = ResumoDaRetomada::do_resultado(Ok(vec![feita(
            "sem_resposta",
            "consultou",
            Some(Situacao::Pendente),
        )]));
        assert_eq!(r.gravidade, Gravidade::Aviso);
        assert!(r.texto.contains("não emita outra nota"), "{}", r.texto);
        let r = ResumoDaRetomada::do_resultado(Ok(Vec::new()));
        assert!(r.texto.contains("Não há nota"));
        let r = ResumoDaRetomada::do_resultado(Err(Erro::Uso("sem pasta".into())));
        assert_eq!(r.gravidade, Gravidade::Erro);
    }

    #[test]
    fn a_nota_trocada_por_um_epec_diz_a_providencia_e_nao_manda_tentar_de_novo() {
        for (status, a_fazer, situacao) in [
            ("so_epec", "falar_com_o_contador", Situacao::Epec),
            ("nao_recebida", "inutilizar", Situacao::Pendente),
            ("autorizada", "cancelar", Situacao::Autorizada),
        ] {
            let mut f = feita(status, "consultou", Some(situacao));
            f.resultado = serde_json::json!({"substituida_por": "k2", "a_fazer": a_fazer});
            f.aviso = Some("fale com o contador".into());
            let r = ResumoDaRetomada::do_resultado(Ok(vec![f]));
            assert_eq!(r.gravidade, Gravidade::Aviso);
            assert!(r.texto.contains("providência sua"), "{status}: {}", r.texto);
            let texto = &r.linhas[0].texto;
            if a_fazer == "inutilizar" {
                assert!(texto.ends_with("use Inutilizar números com o 7"), "{texto}");
            } else {
                assert_eq!(texto, "fale com o contador");
            }
        }
    }

    /// AC, BA e SP nao recebem mais o pedido de inutilizacao: nada na tela pode mandar inutilizar.
    #[test]
    fn a_trocada_que_a_sefaz_nao_tem_onde_nao_se_inutiliza_espera_1_hora_e_sai_da_lista() {
        let mut f = feita("nao_recebida", "consultou", Some(Situacao::Pendente));
        f.resultado =
            serde_json::json!({"substituida_por": "k2", "a_fazer": "consultar", "espera": "epec"});
        f.aviso = Some("a SEFAZ nao tem esta nota".into());
        let texto = linha(&f).texto;
        assert!(
            texto.contains("EPEC no lugar dela ainda está sem resposta")
                && !texto.contains("1 hora"),
            "{texto}"
        );
        f.resultado["espera"] = "confirmacao".into();
        let r = ResumoDaRetomada::do_resultado(Ok(vec![f]));
        assert_eq!(r.gravidade, Gravidade::Aviso);
        let texto = &r.linhas[0].texto;
        assert!(texto.contains("daqui a 1 hora"), "{texto}");
        assert!(!texto.to_lowercase().contains("inutiliz"), "{texto}");

        let mut f = feita("numero_pulado", "consultou", None);
        f.resultado = serde_json::json!({"substituida_por": "k2"});
        f.aviso = Some("a SEFAZ nao tem esta nota".into());
        let r = ResumoDaRetomada::do_resultado(Ok(vec![f]));
        assert_eq!(r.gravidade, Gravidade::Ok, "{}", r.texto);
        let texto = &r.linhas[0].texto;
        assert!(
            texto.contains("saiu da lista") && !texto.to_lowercase().contains("inutiliz"),
            "{texto}"
        );
        let mut f = feita("numero_pulado", "consultou", None);
        f.resultado = serde_json::json!({"substituida_por": "k2", "sem_nota": true});
        let l = linha(&f);
        assert_eq!(l.gravidade, Gravidade::Aviso);
        assert!(l.texto.contains("sem nota"), "{l:?}");
    }

    /// A NF-e do EPEC saiu, e a original ja estava autorizada: "tudo resolvido" esconderia a segunda nota da venda.
    #[test]
    fn o_epec_autorizado_com_a_original_valendo_pede_a_providencia() {
        let mut f = feita("autorizada", "transmitiu", Some(Situacao::Autorizada));
        f.duas_notas = Some(DuasNotas::CanceleAOriginal);
        let r = ResumoDaRetomada::do_resultado(Ok(vec![f]));
        assert_eq!(r.gravidade, Gravidade::Aviso);
        assert!(r.texto.contains("providência sua"), "{}", r.texto);
        assert_eq!(r.linhas[0].gravidade, Gravidade::Aviso);
        let texto = &r.linhas[0].texto;
        assert!(
            texto.contains("autorizada. A outra") && texto.contains("cancele-a na lista"),
            "{texto}"
        );
    }

    #[test]
    fn consulta_com_erro_de_uso_nao_diz_que_a_sefaz_respondeu() {
        let c = ConsultaNfe::do_resultado(Err(Erro::recusa("chNFe", "chave invalida")));
        assert_eq!(c.gravidade, Gravidade::Erro);
        assert!(c.texto.starts_with("Nada foi enviado"));
        // a carta que ficou sem resposta segue em aberto, e a frase nao diz que nada foi enviado
        assert!(matches!(
            c.pedido_em_aberto(),
            Some(DesfechoNfe::SemResposta { texto }) if texto.starts_with("Nada foi consultado. ") && !texto.contains("enviado")
        ));
        let c = ConsultaNfe::do_resultado(Err(Erro::Rede("tempo esgotado".into())));
        assert_eq!(c.gravidade, Gravidade::Aviso);
        assert!(c.texto.contains("Não emita outra nota"));
        assert!(c.pedido_em_aberto().is_some_and(|d| d.deixa_em_aberto()));
    }

    #[test]
    fn consulta_recusada_diz_que_a_nota_continua_como_estava() {
        let resultado = rustnf::nfe::sefaz::Resultado {
            desfecho: Desfecho::ConsultaRecusada {
                cstat: "656".into(),
                motivo: "Rejeicao: Consumo indevido".into(),
            },
            chave: "k".into(),
            recibo: None,
            xml_retorno: String::new(),
            xml_enviado: String::new(),
            recuperada: false,
            frase: String::new(),
            detalhe: String::new(),
            alertas: Vec::new(),
            outro_conteudo: false,
        };
        let c = ConsultaNfe::do_resultado(Ok(Consultada {
            resultado: resultado.clone(),
            situacao: Some(Situacao::Pendente),
            aviso: None,
            em_outra_janela: false,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: false,
            ultima_carta: 0,
        }));
        assert_eq!(c.gravidade, Gravidade::Aviso);
        assert_eq!(c.codigo, "656");
        assert!(c.titulo.contains("não aceitou a consulta"), "{c:?}");
        assert!(c.texto.contains("continua como estava"), "{c:?}");
        assert!(!c.texto.contains("livre"), "{c:?}");
        assert_eq!(c.situacao, Some(Situacao::Pendente));
        let mut vale = resultado.clone();
        vale.desfecho = Desfecho::Autorizada {
            cstat: "100".into(),
            motivo: "Autorizado".into(),
            protocolo: "1".into(),
            nfe_proc: None,
        };
        // so' a SEFAZ diz que o cancelamento nao existe
        let conferir = |resultado: &rustnf::nfe::sefaz::Resultado| {
            DesfechoNfe::da_conferencia(Ok(Consultada {
                resultado: resultado.clone(),
                situacao: Some(Situacao::Autorizada),
                aviso: None,
                em_outra_janela: false,
                eventos_guardados: Vec::new(),
                evento_sem_pasta: false,
                ultima_carta: 0,
            }))
        };
        assert_eq!(conferir(&vale), DesfechoNfe::NaoRegistrado);
        // a nota que saiu da pasta: a resposta da SEFAZ decide sozinha
        let mut cancelada = resultado.clone();
        cancelada.desfecho = Desfecho::Cancelada {
            cstat: "101".into(),
            motivo: "Cancelamento de NF-e homologado".into(),
            protocolo: String::new(),
            nfe_proc: None,
        };
        let fora_da_pasta = |r: &rustnf::nfe::sefaz::Resultado| {
            DesfechoNfe::da_conferencia(Ok(Consultada {
                resultado: r.clone(),
                situacao: None,
                aviso: None,
                em_outra_janela: false,
                eventos_guardados: Vec::new(),
                evento_sem_pasta: false,
                ultima_carta: 0,
            }))
        };
        assert!(fora_da_pasta(&cancelada).registrado());
        // o cancelamento nao existe, e a pasta ficou sem outro evento da nota: antes de pedir de novo, a pasta
        let d = DesfechoNfe::da_conferencia(Ok(Consultada {
            resultado: vale.clone(),
            situacao: Some(Situacao::Autorizada),
            aviso: None,
            em_outra_janela: false,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: true,
            ultima_carta: 0,
        }));
        assert!(
            matches!(&d, DesfechoNfe::Recusado { texto } if texto.contains("não guardou")),
            "{d:?}"
        );
        let d = DesfechoNfe::da_conferencia(Ok(Consultada {
            resultado: vale.clone(),
            situacao: Some(Situacao::Autorizada),
            aviso: Some(DuasNotas::EspereOEpec),
            em_outra_janela: false,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: true,
            ultima_carta: 0,
        }));
        assert!(
            matches!(&d, DesfechoNfe::Recusado { texto }
                if texto.contains("não guardou") && texto.contains("só cancele esta depois")),
            "{d:?}"
        );
        // o cancelamento achado que a pasta nao gravou: a tela avisa
        let d = DesfechoNfe::da_conferencia(Ok(Consultada {
            resultado: cancelada.clone(),
            situacao: Some(Situacao::Cancelada),
            aviso: None,
            em_outra_janela: false,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: true,
            ultima_carta: 0,
        }));
        assert!(
            matches!(&d, DesfechoNfe::Registrado { aviso: Some(a), .. } if a.contains("não aceita gravação")),
            "{d:?}"
        );
        assert_eq!(fora_da_pasta(&vale), DesfechoNfe::NaoRegistrado);
        let mut muda = resultado.clone();
        muda.desfecho = Desfecho::SemResposta;
        let mut parada = resultado.clone();
        parada.desfecho = Desfecho::Indisponivel {
            cstat: "108".into(),
            motivo: "Servico Paralisado Momentaneamente".into(),
        };
        for (sem, diz) in [
            (&resultado, "Espere uma hora"),
            (&muda, "não respondeu"),
            (&parada, "Serviço da SEFAZ parado"),
        ] {
            let d = conferir(sem);
            assert!(
                matches!(&d, DesfechoNfe::SemResposta { texto } if texto.contains(diz)),
                "{d:?}"
            );
        }
        let c = ConsultaNfe::do_resultado(Ok(Consultada {
            resultado: vale,
            situacao: Some(Situacao::Autorizada),
            aviso: Some(DuasNotas::CanceleEsta),
            em_outra_janela: false,
            // a carta cuja resposta se perdeu: a consulta a trouxe para a pasta, e a tela diz
            eventos_guardados: vec![EventoGuardado {
                tipo: "110110".into(),
                sequencia: 1,
                protocolo: "1".into(),
            }],
            evento_sem_pasta: true,
            ultima_carta: 0,
        }));
        assert_eq!(c.gravidade, Gravidade::Aviso);
        assert!(c.texto.contains("Cancele esta"), "{c:?}");
        assert!(c.texto.contains("1ª carta de correção"), "{c:?}");
        assert!(c.texto.contains("não aceita gravação"), "{c:?}");
        let mut recusada = resultado.clone();
        recusada.desfecho = Desfecho::Rejeitada {
            cstat: "611".into(),
            motivo: "GTIN".into(),
        };
        let c = ConsultaNfe::do_resultado(Ok(Consultada {
            resultado: recusada,
            situacao: Some(Situacao::Epec),
            aviso: Some(DuasNotas::RetomeEstaAntes),
            em_outra_janela: true,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: false,
            ultima_carta: 0,
        }));
        assert_eq!(c.gravidade, Gravidade::Aviso);
        assert!(c.texto.contains("outra janela") && !c.texto.contains("livre"));
        assert!(c
            .texto
            .ends_with(texto_das_duas_notas(DuasNotas::RetomeEstaAntes)));
        assert!(c.codigo.is_empty() && c.situacao == Some(Situacao::Epec));
        // a conferencia do cancelamento com a nota em outra janela: a pasta nao diz se ele esta registrado
        for em_outra_janela in [false, true] {
            let d = DesfechoNfe::da_conferencia(Ok(Consultada {
                resultado: resultado.clone(),
                situacao: Some(Situacao::Autorizada),
                aviso: None,
                em_outra_janela,
                eventos_guardados: Vec::new(),
                evento_sem_pasta: false,
                ultima_carta: 0,
            }));
            assert_eq!(
                matches!(&d, DesfechoNfe::SemResposta { texto } if texto.contains("outra janela")),
                em_outra_janela
            );
        }
        // a nota do outro ambiente nao se consulta: o cancelamento que ficou sem resposta segue em aberto, e a tela diz por que
        let d = DesfechoNfe::da_conferencia(Err(Erro::recusa(
            "chNFe",
            "a nota 1 e' de producao: volte ao ambiente dela",
        )));
        assert!(d.deixa_em_aberto());
        assert!(
            matches!(&d, DesfechoNfe::SemResposta { texto } if texto.contains("volte ao ambiente dela"))
        );
        // o novo pedido que nem saiu tambem nao fecha o que ficou sem resposta
        let nova = || DesfechoNfe::Recusado {
            texto: "Certificado".into(),
        };
        assert!(nova().com_o_de_antes(true).deixa_em_aberto());
        assert!(!nova().com_o_de_antes(false).deixa_em_aberto());
        let c = ConsultaNfe::do_resultado(Ok(Consultada {
            resultado,
            situacao: Some(Situacao::Cancelada),
            aviso: Some(DuasNotas::OriginalPodeValer),
            em_outra_janela: false,
            eventos_guardados: Vec::new(),
            evento_sem_pasta: false,
            ultima_carta: 0,
        }));
        assert!(c.texto.contains("cancele-a também"), "{c:?}");
    }
}
