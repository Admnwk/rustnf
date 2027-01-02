// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Como terminou a venda do caixa: autorizada (o cupom sai), rejeitada (o motivo em palavras; o numero volta livre), sem
//! resposta (fica pendente e se retoma, nunca "emitir de novo"), SEFAZ parada, recusada antes de enviar e emitida em
//! contingencia off-line (o cupom vale e a nota tem prazo para ser transmitida). Sem janela.
//!
//! Prazo da off-line: o fim do primeiro dia util depois da emissao (MOC 7.00, Anexo IV, itens 2 e 3); a aplicacao o calcula
//! (`rustnf_app::nfce::Gravada::prazo`) e esta tela so' o repete. Depois do prazo a SEFAZ ainda autoriza (cStat 150), mas o
//! emitente fica em falta (`rustnf_app::nfce::pendentes`).

use rustnf::nfe::sefaz::Desfecho;
use rustnf_app::erro::Erro;
use rustnf_app::nfce::{Emissao, Gravada, Pendente, Prazo};
use rustnf_app::nfe::{numero_inutilizado, Emitida};
use rustnf_app::notas::nfe::{Registro, Situacao};

use super::mascara::frase;
use super::nfce_caixa::PendenciaCaixa;
use super::nfe_emissao::{erros_da_recusa, JA_TEM_NOTA};
use super::nfe_guia::GuiaSefaz;
use super::nfe_resultados::{contagem, TEXTO_SEGUE_INUTILIZADA};

/// Como terminou a venda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoCaixa {
    /// A SEFAZ autorizou: o cupom ja pode sair.
    Autorizada {
        /// A chave de acesso.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O protocolo.
        protocolo: String,
        /// A resposta se perdeu e a consulta achou a nota (sem nota nova).
        recuperada: bool,
        /// Era a correcao de uma nota recusada: o cliente tem o cupom antigo na mao.
        corrigida: bool,
        /// A pasta de notas nao gravou o resultado: a nota segue pendente nela.
        sem_gravar: bool,
        /// A SEFAZ tem a chave com outro conteudo: o cupom daqui nao e' o que vale.
        outro_conteudo: bool,
    },
    /// A SEFAZ recusou, e a pasta nao gravou: a nota segue pendente nela, e outro cupom seria outra nota da mesma venda.
    RecusaSemGravar {
        /// A chave da nota pendente.
        chave: String,
        /// O numero.
        numero: String,
        /// O que a SEFAZ disse.
        motivo: String,
    },
    /// A SEFAZ recusou: o numero voltou a ficar livre.
    Rejeitada {
        /// O codigo da SEFAZ.
        cstat: String,
        /// O motivo, em palavras.
        motivo: String,
        /// O numero que continua livre.
        numero: String,
        /// A orientacao da biblioteca para o codigo, quando ha.
        guia: Option<GuiaSefaz>,
        /// Era a correcao de uma nota recusada: o numero NAO fica livre, a nota segue esperando a correcao.
        corrigida: bool,
    },
    /// A SEFAZ negou o uso: o numero foi gasto e a nota nao vale.
    Denegada {
        /// O motivo.
        motivo: String,
        /// A orientacao da biblioteca para o codigo, quando ha.
        guia: Option<GuiaSefaz>,
    },
    /// O numero ja estava autorizado com outra chave.
    NumeroJaUsado {
        /// A frase.
        texto: String,
    },
    /// Enviada e sem resposta: a nota PODE ter sido autorizada. Fica pendente; o caminho e' o Retomar.
    SemResposta {
        /// A chave da nota pendente.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
    },
    /// A SEFAZ respondeu que o servico esta parado depois do envio: nada foi processado e a nota fica pendente.
    SefazFora {
        /// A chave da nota pendente.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O que a SEFAZ disse.
        motivo: String,
    },
    /// Emitida em contingencia off-line: o cupom vale e a nota tem de ser transmitida ate o prazo.
    Offline {
        /// A chave.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O fim do prazo, `dd/mm/aaaa hh:mm`.
        prazo: String,
    },
    /// Recusada antes de enviar (regra da biblioteca, pasta, certificado, CSC): nada saiu e nenhum numero foi gasto.
    Recusada {
        /// As pendencias.
        pendencias: Vec<PendenciaCaixa>,
    },
    /// A nota que esperava a SEFAZ acabou por outro caminho (cancelada, recusada na retomada, fora da lista): o aviso de aguardar
    /// ou transmitir ja' nao vale.
    Encerrada {
        /// O titulo curto.
        titulo: String,
        /// O que houve e o que fazer.
        texto: String,
    },
}

impl DesfechoCaixa {
    /// O desfecho do que `rustnf_app::nfce::emitir` devolveu.
    #[must_use]
    pub fn de(r: Result<Emissao, Erro>) -> Self {
        match r {
            Ok(Emissao::Enviada(e)) => Self::da_enviada(&e),
            Ok(Emissao::Offline(g)) => Self::da_offline(&g),
            Err(e) => Self::do_erro(&e),
        }
    }

    /// O desfecho da nota que esperava a SEFAZ, pelo `registro` dela na pasta. `None` = segue esperando.
    #[must_use]
    pub fn do_registro(r: &Registro) -> Option<Self> {
        match r.situacao {
            Situacao::Autorizada => Some(Self::Autorizada {
                chave: r.chave.clone(),
                numero: r.numero.clone(),
                serie: r.serie.clone(),
                protocolo: r.protocolo.clone(),
                recuperada: false,
                corrigida: false,
                sem_gravar: false,
                outro_conteudo: r.outro_conteudo,
            }),
            Situacao::Denegada => Some(Self::Denegada {
                motivo: format!("código {} da SEFAZ", r.cstat),
                guia: None,
            }),
            Situacao::Cancelada => Some(Self::Encerrada {
                titulo: format!("NFC-e nº {} cancelada", r.numero),
                texto: "A nota desta venda foi cancelada na SEFAZ: não há mais nada a transmitir.".into(),
            }),
            Situacao::Pendente | Situacao::Epec if r.recusa_de_inutilizado() => {
                Some(Self::Encerrada {
                    titulo: format!("NFC-e nº {} recusada", r.numero),
                    texto: frase(TEXTO_SEGUE_INUTILIZADA),
                })
            }
            Situacao::Pendente | Situacao::Epec if !r.recusa.is_empty() => Some(Self::Encerrada {
                titulo: format!("NFC-e nº {} recusada", r.numero),
                texto: format!(
                    "A SEFAZ recusou a transmissão ({}). O cliente já levou o cupom, então a nota se corrige com a mesma chave: em \"Fechar o caixa\", use \"Corrigir esta venda\".",
                    r.recusa
                ),
            }),
            Situacao::Pendente | Situacao::Epec | Situacao::Inutilizada => None,
        }
    }

    /// O desfecho da nota que esperava a SEFAZ e ja' nao esta' na lista. Quase sempre a retomada terminou sem autoriza-la, mas a pasta
    /// pode ter sido trocada por outra: por isso nao se diz que ela nao foi autorizada, e a chave fica a' mao para conferir.
    #[must_use]
    pub fn fora_da_lista(chave: &str) -> Self {
        // na chave, o numero sao 9 algarismos depois da serie, e o tipo de emissao vem logo a seguir (9 = sem internet)
        let numero = chave
            .get(25..34)
            .map_or("", |n| n.trim_start_matches('0'))
            .to_string();
        let texto = if chave.get(34..35) == Some("9") {
            "Sem a autorização da SEFAZ, o cupom que o cliente levou não vale como nota. Fale com o seu contador antes de emitir outra"
        } else {
            "Emita de novo só se, ao retomar, a tela disse que a SEFAZ não a autorizou"
        };
        Self::Encerrada {
            titulo: format!("NFC-e nº {numero} fora da lista"),
            texto: format!(
                "A nota da última venda não está mais na lista da pasta de notas. {texto}. Na dúvida, consulte a chave no portal da SEFAZ: {}",
                super::chave::em_grupos(chave)
            ),
        }
    }

    fn da_offline(g: &Gravada) -> Self {
        Self::Offline {
            chave: g.chave.clone(),
            numero: g.numero.to_string(),
            serie: g.serie.clone(),
            prazo: g.prazo.clone(),
        }
    }

    fn da_enviada(e: &Emitida) -> Self {
        let (numero, serie, chave) = (e.numero.to_string(), e.serie.clone(), e.chave.clone());
        match &e.resultado.desfecho {
            Desfecho::Autorizada { protocolo, .. } => Self::Autorizada {
                chave,
                numero,
                serie,
                protocolo: protocolo.clone(),
                recuperada: e.resultado.recuperada,
                corrigida: false,
                sem_gravar: e.sem_gravar(),
                outro_conteudo: e.resultado.outro_conteudo,
            },
            Desfecho::Rejeitada { motivo, .. } | Desfecho::NumeroJaUsado { motivo, .. }
                if e.recusa_sem_gravar() =>
            {
                Self::RecusaSemGravar {
                    chave,
                    numero,
                    motivo: frase(motivo),
                }
            }
            Desfecho::Rejeitada { cstat, motivo } => Self::Rejeitada {
                cstat: cstat.clone(),
                motivo: sem_codigo(motivo),
                numero,
                guia: GuiaSefaz::de(cstat, motivo),
                corrigida: false,
            },
            Desfecho::Denegada { cstat, motivo, .. } => Self::Denegada {
                motivo: super::nfe_emissao::denegada(motivo, e.sem_gravar()),
                guia: GuiaSefaz::de(cstat, motivo),
            },
            Desfecho::NumeroJaUsado { motivo, .. } if e.cupom_fora_da_lista() => {
                Self::NumeroJaUsado {
                    texto: format!(
                        "{} O cupom já entregue saiu da lista, porque o número dele é de outra nota na SEFAZ. O XML dele ficou em recusadas/{chave}-NFe.xml, na pasta da NFC-e: fale com o contador.",
                        frase(motivo)
                    ),
                }
            }
            Desfecho::NumeroJaUsado { motivo, .. } => Self::NumeroJaUsado {
                texto: format!(
                    "{} Esta venda não saiu com este número: olhe a lista de notas antes de tentar de novo.",
                    frase(motivo)
                ),
            },
            Desfecho::Indisponivel { motivo, .. } => Self::SefazFora {
                chave,
                numero,
                serie,
                motivo: frase(motivo),
            },
            _ => Self::SemResposta {
                chave,
                numero,
                serie,
            },
        }
    }

    /// Recusa antes de enviar: o texto da aplicacao em pendencias, com o que fazer no caixa (nada de passo de assistente).
    #[must_use]
    pub fn do_erro(e: &Erro) -> Self {
        let pendencias = erros_da_recusa(e)
            .into_iter()
            .map(|p| {
                let m = p.mensagem.to_lowercase();
                // antes de "pendente": a mensagem tambem diz a situacao da nota que a venda ja tem
                let como = if m.contains(JA_TEM_NOTA) {
                    "Outro cupom seria uma segunda nota da mesma venda. Veja a situação dela em Notas: se espera a SEFAZ, use Retomar; se não vale (denegada, cancelada ou recusada), fale com o contador. Outra venda se faz com o cupom vazio."
                } else if m.contains("nao espera mais correcao") {
                    "Alguém já a corrigiu ou transmitiu: veja a nota em Notas. O cupom da correção foi fechado."
                } else if m.contains("volte ao ambiente dela") {
                    "Escolha o ambiente da nota em Configurações e emita a correção de novo."
                } else if m.contains("sendo enviadas ou corrigidas") {
                    "Aguarde alguns segundos e emita de novo."
                } else if m.contains("pendente") {
                    "Abra \"Fechar o caixa\" e transmita as notas por transmitir antes de vender de novo."
                } else if m.contains("csc") || m.contains("qr code") {
                    "Guarde o CSC em Configurações, NFC-e (ou use o QR Code versão 3, que não usa CSC)."
                } else if m.contains("ncm") {
                    "Corrija o NCM do produto em Produtos e coloque-o de novo no cupom."
                } else if m.contains("ja foi gasto") || m.contains("foi inutilizado") {
                    "O número será o próximo livre: tente de novo."
                } else {
                    "Corrija o ponto indicado e emita de novo: nada saiu da sua máquina e nenhum número foi gasto."
                };
                PendenciaCaixa {
                    mensagem: p.mensagem,
                    como_resolver: como.into(),
                }
            })
            .collect();
        Self::Recusada { pendencias }
    }

    /// O desfecho de um cupom que corrigia uma nota recusada.
    #[must_use]
    pub fn da_correcao(mut self) -> Self {
        if let Self::Autorizada { corrigida, .. } | Self::Rejeitada { corrigida, .. } = &mut self {
            *corrigida = true;
        }
        self
    }

    /// Fica uma nota na pasta que ainda depende da SEFAZ (pendente ou off-line): a tela nao deixa o cupom ser "emitido de novo".
    #[must_use]
    pub fn deixa_pendente(&self) -> bool {
        matches!(
            self,
            Self::SemResposta { .. }
                | Self::SefazFora { .. }
                | Self::RecusaSemGravar { .. }
                | Self::Offline { .. }
        )
    }

    /// A venda esta feita e o cupom existe (autorizada ou off-line).
    #[must_use]
    pub fn tem_cupom(&self) -> bool {
        matches!(
            self,
            Self::Autorizada {
                outro_conteudo: false,
                ..
            } | Self::Offline { .. }
        )
    }

    /// A venda acabou para o caixa (ha nota na SEFAZ ou na pasta, ou o numero foi gasto): o cupom sai da tela, senao ele viraria uma
    /// segunda nota.
    #[must_use]
    pub fn encerra_a_venda(&self) -> bool {
        self.deixa_pendente() || matches!(self, Self::Autorizada { .. } | Self::Denegada { .. })
    }

    /// A chave da nota, se ha nota na pasta.
    #[must_use]
    pub fn chave(&self) -> Option<&str> {
        match self {
            Self::Autorizada { chave, .. }
            | Self::SemResposta { chave, .. }
            | Self::SefazFora { chave, .. }
            | Self::RecusaSemGravar { chave, .. }
            | Self::Offline { chave, .. } => Some(chave),
            _ => None,
        }
    }

    /// A orientacao da biblioteca para o codigo da recusa ou da denegacao, quando ha.
    #[must_use]
    pub fn guia(&self) -> Option<&GuiaSefaz> {
        match self {
            Self::Rejeitada { guia, .. } | Self::Denegada { guia, .. } => guia.as_ref(),
            _ => None,
        }
    }

    /// O titulo curto.
    #[must_use]
    pub fn titulo(&self) -> String {
        match self {
            Self::Autorizada { numero, .. } => format!("NFC-e nº {numero} autorizada"),
            Self::RecusaSemGravar { numero, .. } => {
                format!("NFC-e nº {numero} recusada, e segue pendente")
            }
            Self::Rejeitada { .. } => "A SEFAZ não aceitou a venda".into(),
            Self::Denegada { .. } => "Uso denegado".into(),
            Self::NumeroJaUsado { .. } => "Número já usado".into(),
            Self::SemResposta { numero, .. } => format!("NFC-e nº {numero} sem resposta da SEFAZ"),
            Self::SefazFora { numero, .. } => format!("NFC-e nº {numero}: SEFAZ parada"),
            Self::Offline { numero, .. } => format!("NFC-e nº {numero} emitida sem internet"),
            Self::Recusada { .. } => "A venda ainda não pode ser emitida".into(),
            Self::Encerrada { titulo, .. } => titulo.clone(),
        }
    }

    /// O que aconteceu e o que fazer, em uma ou duas frases.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::Autorizada {
                outro_conteudo: true,
                chave,
                ..
            } => format!(
                "A SEFAZ já tinha esta chave autorizada com OUTRO conteúdo (chave {chave}): o cupom daqui não é o que vale. Não o entregue e não emita outro para esta venda. Veja a nota no portal da SEFAZ e fale com o contador."
            ),
            Self::Autorizada {
                sem_gravar: true,
                chave,
                corrigida,
                ..
            } => format!(
                "A SEFAZ autorizou esta venda, mas o programa não conseguiu gravar o resultado na pasta das notas, e ela segue como pendente (chave {chave}). Feche o que estiver usando a pasta, veja se há espaço no disco e use Retomar. Não emita outro cupom para esta venda.{}",
                if *corrigida {
                    " Depois, abra o cupom novo e entregue-o ao cliente no lugar do antigo."
                } else {
                    ""
                }
            ),
            Self::Autorizada { corrigida: true, .. } => "A SEFAZ autorizou a nota corrigida, com a mesma chave. Abra o cupom novo e entregue-o ao cliente no lugar do antigo.".into(),
            Self::Autorizada { recuperada, .. } => if *recuperada {
                "A resposta do envio tinha se perdido e a consulta achou a nota autorizada: nenhuma nota nova foi criada. O cupom já pode sair."
            } else {
                "A SEFAZ autorizou. O cupom já pode sair: abra-o para imprimir ou salve-o."
            }
            .into(),
            Self::RecusaSemGravar { chave, motivo, .. } => format!(
                "{motivo} A SEFAZ recusou esta venda, mas ela segue como pendente na pasta das notas (chave {chave}): ou o programa não conseguiu gravar a recusa (veja se há espaço no disco), ou outra janela já tinha retomado a nota. Abra Notas e use Retomar. Não emita outro cupom para esta venda antes disso."
            ),
            // o cupom entregue nao troca de numero: com ele inutilizado, corrigir nao adianta
            Self::Rejeitada {
                cstat,
                motivo,
                numero,
                corrigida: true,
                ..
            } if numero_inutilizado(cstat) => format!(
                "{motivo} (código {cstat}). O número {numero} está inutilizado, e esta nota não será autorizada com ele: fale com o seu contador antes de emitir outra. A correção continua no cupom."
            ),
            // o caminho nao e' corrigir (consumo indevido, duplicidade): a orientacao, logo abaixo, diz qual e'
            Self::Rejeitada {
                cstat,
                motivo,
                corrigida: true,
                guia: Some(g),
                ..
            } if !g.corrige() => format!("{motivo} (código {cstat}). A correção continua no cupom."),
            Self::Rejeitada {
                cstat,
                motivo,
                numero,
                corrigida: true,
                ..
            } => format!(
                "{motivo} (código {cstat}). A NFC-e nº {numero} segue recusada, com a mesma chave: corrija o que a SEFAZ apontou e emita de novo. A correção continua no cupom."
            ),
            // caminho que nao e' corrigir (duplicidade, consumo indevido): o numero pode nao estar livre, a orientacao diz
            Self::Rejeitada {
                cstat,
                motivo,
                guia: Some(g),
                ..
            } if !g.corrige() => format!("{motivo} (código {cstat}). A venda continua no cupom."),
            Self::Rejeitada {
                cstat,
                motivo,
                numero,
                ..
            } if numero_inutilizado(cstat) => format!(
                "{motivo} (código {cstat}). Nada foi vendido fiscalmente. O número {numero} está inutilizado: emita de novo, e a nota sai com o número seguinte. A venda continua no cupom."
            ),
            // com orientacao propria, o que corrigir vem logo abaixo, na orientacao
            Self::Rejeitada {
                cstat,
                motivo,
                numero,
                guia: Some(_),
                ..
            } => format!(
                "{motivo} (código {cstat}). Nada foi vendido fiscalmente e o número {numero} continua livre; a venda continua no cupom."
            ),
            Self::Rejeitada {
                cstat,
                motivo,
                numero,
                ..
            } => format!(
                "{motivo} (código {cstat}). Nada foi vendido fiscalmente e o número {numero} continua livre. Corrija o que a SEFAZ apontou e emita de novo: a venda continua no cupom."
            ),
            Self::Denegada { motivo, .. } => format!("{motivo} A nota não vale e o número foi gasto."),
            Self::NumeroJaUsado { texto } => texto.clone(),
            Self::SemResposta { .. } => "A SEFAZ não respondeu e não foi possível confirmar se a nota foi autorizada: ela PODE ter sido. A nota ficou guardada como pendente. Use Retomar: o programa consulta a SEFAZ pela MESMA chave e, só se ela não tiver recebido, reenvia a MESMA nota. Não emita outro cupom para esta venda.".into(),
            Self::SefazFora { motivo, .. } => format!(
                "{motivo} A SEFAZ informou que o serviço está parado e não processou nada. A nota ficou guardada como pendente: use Retomar quando o serviço voltar. Não emita outro cupom para esta venda."
            ),
            Self::Offline { prazo, .. } => format!(
                "A SEFAZ não respondeu antes do envio, então a venda foi emitida em contingência (sem internet). O cupom vale: entregue-o ao cliente. A nota ainda não foi enviada à SEFAZ: transmita-a até {prazo} (use \"Fechar o caixa\")."
            ),
            Self::Recusada { pendencias } => pendencias
                .first()
                .map(|p| format!("{} {}", p.mensagem, p.como_resolver))
                .unwrap_or_default(),
            Self::Encerrada { texto, .. } => texto.clone(),
        }
    }
}

/// O texto sem o codigo e sem o "Rejeicao:".
fn sem_codigo(texto: &str) -> String {
    let t = texto
        .split_once('-')
        .filter(|(c, r)| {
            c.len() <= 4 && c.bytes().all(|b| b.is_ascii_digit()) && r.starts_with("Rejei")
        })
        .map_or(texto, |(_, r)| r);
    let t = t
        .strip_prefix("Rejeicao:")
        .or_else(|| t.strip_prefix("Rejeição:"))
        .unwrap_or(t);
    frase(t)
}

/// A nota pendente do fechamento, em linha de tela: o que e' e o que fazer, com o prazo da off-line em palavras.
#[must_use]
pub fn frase_do_pendente(p: &Pendente) -> String {
    let r = &p.registro;
    let nota = format!("NFC-e nº {} (série {})", r.numero, r.serie);
    if r.recusa_de_inutilizado() {
        return format!("{nota}: {TEXTO_SEGUE_INUTILIZADA}.");
    }
    if !r.recusa.is_empty() {
        return format!(
            "{nota}: a SEFAZ recusou a transmissão ({}). O cliente já levou o cupom, então a nota se corrige com a mesma chave: use \"Corrigir esta venda\".",
            r.recusa
        );
    }
    match p.prazo {
        Prazo::Sem => format!(
            "{nota}: foi enviada e a SEFAZ não respondeu; ela PODE ter sido autorizada. Transmitir consulta a mesma chave: não emita outro cupom."
        ),
        Prazo::Folga(_) => format!(
            "{nota}: emitida sem internet; transmita até {}.",
            p.limite
        ),
        Prazo::AVencer(_) => format!(
            "{nota}: emitida sem internet e o prazo acaba em breve (até {}): transmita agora.",
            p.limite
        ),
        Prazo::Vencido(_) => format!(
            "{nota}: emitida sem internet e o prazo VENCEU em {}. Transmita assim mesmo: a SEFAZ costuma autorizar fora do prazo, mas a falta fica registrada.",
            p.limite
        ),
    }
}

/// O aviso de fechamento do caixa: o da aplicacao, trocado para a linguagem da janela. `None` sem nota por transmitir.
#[must_use]
pub fn aviso_do_fechamento(lista: &[Pendente]) -> Option<String> {
    let n = lista.len();
    if n == 0 {
        return None;
    }
    let mais_curto = lista
        .iter()
        .find(|p| p.registro.offline && !p.limite.is_empty());
    let quando = match mais_curto {
        Some(p) if matches!(p.prazo, Prazo::Vencido(_)) => {
            " O prazo da mais antiga JÁ VENCEU: faça isso agora.".to_string()
        }
        Some(p) => format!(" Transmita antes de {}.", p.limite),
        None => String::new(),
    };
    Some(format!(
        "{} para transmitir à SEFAZ.{quando} Você pode fechar o caixa assim, mas a nota só fica completa depois de transmitida.",
        contagem(n, "NFC-e", "NFC-e")
    ))
}

/// A situacao que o fechamento mostra para a nota.
#[must_use]
pub fn rotulo_do_pendente(p: &Pendente) -> &'static str {
    if p.registro.situacao != Situacao::Pendente {
        return "Aguardando";
    }
    if p.registro.offline {
        "Sem internet (off-line)"
    } else {
        "Sem resposta"
    }
}

#[cfg(test)]
mod testes;
