// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a busca das NFS-e recebidas respondeu, ja em palavras para a tela. Nenhuma frase aqui leva caminho, senha, XML nem
//! detalhe de rede. Sem janela.
//!
//! De onde vem cada regra (a tela so' conta o que a camada de aplicacao e a biblioteca ja decidem):
//! * a ESPERA de uma hora depois de uma busca em dia e' da biblioteca (`rustnf::nfse::adn`, regra do cursor): a tela mostra
//!   o horario e nunca contorna;
//! * o que o Ambiente Nacional recusa (consulta, certificado) volta com o codigo e o motivo dele;
//! * documento que nao abriu fica guardado em `recebidas/outros` e e' lido de novo na proxima busca: nada se perde.

use chrono::{DateTime, Utc};
use rustnf::nfse::adn::DesfechoAdn;
use rustnf_app::erro::Erro;
use rustnf_app::recebidas::{Contagem, Papeis, Sincronizada};

use super::certificado::Gravidade;
use super::mascara::frase;
use super::nfe_recebidas::hora_de_brasilia;
use super::nfe_resultados::contagem;

/// Como a busca de notas novas terminou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoBuscaNfse {
    /// Chegaram notas novas.
    Novas {
        /// Quantas notas que a pasta ainda nao tinha.
        novas: usize,
        /// Como se divide o lote: contratadas, emitidas em nome da empresa e como intermediaria (so' quando a conta fecha).
        divisao: String,
        /// Ainda ha mais na fila: buscar de novo continua de onde parou.
        mais_na_fila: bool,
        /// A espera ate a proxima busca (so' quando a fila esta em dia).
        proxima: Option<DateTime<Utc>>,
        /// O que mais veio (cancelamentos de notas que a pasta ja tinha, documentos que nao abriram...).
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
    /// O Ambiente Nacional recusou o certificado (invalido, revogado, vencido...).
    CertificadoRecusado {
        /// O motivo, como ele escreveu.
        motivo: String,
    },
    /// O Ambiente Nacional recusou a busca.
    Recusada {
        /// O codigo (vazio se ele nao deu).
        codigo: String,
        /// O motivo, como ele escreveu.
        descricao: String,
    },
    /// Sem resposta que sirva (rede, servico parado): nada foi perdido, o cursor nao andou.
    SemResposta {
        /// A frase.
        texto: String,
    },
    /// Nada saiu: configuracao, certificado ou senha.
    Recusado {
        /// A frase.
        texto: String,
    },
}

impl DesfechoBuscaNfse {
    /// O desfecho do que `sincronizar` devolveu. `novas`: quantas notas a pasta ganhou (a conta e' de quem chama: compara a
    /// pasta antes e depois, porque o documento que chega pode ser de uma nota que a pasta ja tinha).
    #[must_use]
    pub fn da_busca(r: Result<Sincronizada, Erro>, novas: usize) -> Self {
        match r {
            Ok(s) => Self::de_partes(
                &s.desfecho,
                s.espera_ate.map(|t| t.with_timezone(&Utc)),
                &Partes {
                    tipos: s.tipos,
                    papeis: s.papeis,
                    ha_mais: s.ha_mais,
                    fora_do_alcance: !s.fora_do_alcance.is_empty(),
                    frase: &s.frase,
                },
                novas,
            ),
            Err(Erro::Rede(t)) => Self::SemResposta { texto: frase(&t) },
            Err(e) => Self::Recusado {
                texto: frase(&e.mensagem()),
            },
        }
    }

    /// O desfecho a partir das partes do resultado.
    #[must_use]
    pub fn de_partes(
        desfecho: &DesfechoAdn,
        espera: Option<DateTime<Utc>>,
        partes: &Partes<'_>,
        novas: usize,
    ) -> Self {
        let extra = partes.extra(novas);
        match desfecho {
            DesfechoAdn::Aguarde { ate } => Self::Espera { ate: *ate },
            DesfechoAdn::Certificado { motivo, .. } => Self::CertificadoRecusado {
                motivo: frase(motivo),
            },
            DesfechoAdn::Rejeitada { codigo, motivo } => Self::Recusada {
                codigo: codigo.clone(),
                descricao: frase(motivo),
            },
            DesfechoAdn::Localizados | DesfechoAdn::NenhumDocumento { .. } if novas > 0 => {
                Self::Novas {
                    novas,
                    divisao: partes.divisao(novas),
                    mais_na_fila: partes.ha_mais,
                    proxima: if partes.ha_mais { None } else { espera },
                    extra,
                }
            }
            DesfechoAdn::Localizados | DesfechoAdn::NenhumDocumento { .. } => Self::NadaNovo {
                proxima: espera,
                extra,
            },
            DesfechoAdn::Indisponivel => Self::SemResposta {
                texto: "O Ambiente Nacional não respondeu. Nada foi perdido: a próxima busca continua de onde parou.".into(),
            },
            _ => Self::SemResposta {
                texto: frase(partes.frase),
            },
        }
    }

    /// A cor do aviso.
    #[must_use]
    pub fn gravidade(&self) -> Gravidade {
        match self {
            Self::Novas { .. } => Gravidade::Ok,
            Self::NadaNovo { .. } => Gravidade::Neutro,
            Self::Espera { .. } | Self::SemResposta { .. } => Gravidade::Aviso,
            Self::CertificadoRecusado { .. } | Self::Recusada { .. } | Self::Recusado { .. } => {
                Gravidade::Erro
            }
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
            Self::CertificadoRecusado { .. } => "O Ambiente Nacional recusou o certificado".into(),
            Self::Recusada { .. } => "O Ambiente Nacional recusou a busca".into(),
            Self::SemResposta { .. } => "Sem resposta do Ambiente Nacional".into(),
            Self::Recusado { .. } => "Nada foi enviado".into(),
        }
    }

    /// O que aconteceu e o que fazer.
    #[must_use]
    pub fn texto(&self) -> String {
        match self {
            Self::Novas {
                divisao,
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
                [divisao.as_str(), extra.as_str(), resto.as_str()]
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
            Self::CertificadoRecusado { motivo } => format!(
                "{motivo}. Confira se o certificado é o da empresa e se está dentro da validade (Configurações, certificado). Nada foi baixado e nada mudou na pasta."
            ),
            Self::Recusada { codigo, descricao } => {
                let cod = if codigo.is_empty() {
                    String::new()
                } else {
                    format!(" (código {codigo})")
                };
                format!("{descricao}{cod}. Nada foi baixado e nada mudou na pasta.")
            }
            Self::SemResposta { texto } | Self::Recusado { texto } => texto.clone(),
        }
    }

    /// A pasta pode ter mudado (a lista le de novo): toda busca que chegou ao Ambiente Nacional mexe no cursor.
    #[must_use]
    pub fn mexeu_na_pasta(&self) -> bool {
        matches!(self, Self::Novas { .. } | Self::NadaNovo { .. })
    }

    /// O desfecho deixa a pessoa tentar de novo no mesmo instante (sem resposta).
    #[must_use]
    pub fn deixa_tentar_de_novo(&self) -> bool {
        matches!(self, Self::SemResposta { .. })
    }
}

/// As partes do que a aplicacao devolveu, em tipos simples (para o desfecho sair de dados e ser testado sem a rede).
#[derive(Debug, Clone, Copy)]
pub struct Partes<'a> {
    /// Quantos documentos de cada tipo vieram.
    pub tipos: Contagem,
    /// Em quantas das notas novas a empresa figura como cada papel.
    pub papeis: Papeis,
    /// A leitura parou com a fila ainda andando.
    pub ha_mais: bool,
    /// Houve faixa de NSU que o cursor nao cobre.
    pub fora_do_alcance: bool,
    /// A frase da biblioteca.
    pub frase: &'a str,
}

impl Partes<'_> {
    /// "2 você contratou, 1 emitida em seu nome": so' quando a conta bate com as notas novas da pasta.
    fn divisao(&self, novas: usize) -> String {
        let p = self.papeis;
        if p.tomador + p.emitente + p.intermediario + p.outro != novas {
            return String::new();
        }
        let mut v = Vec::new();
        if p.tomador > 0 {
            v.push(format!(
                "{} que você contratou",
                contagem(p.tomador, "serviço", "serviços")
            ));
        }
        if p.emitente > 0 {
            v.push(format!(
                "{} em seu nome, emitida{} fora deste programa",
                contagem(p.emitente, "nota", "notas"),
                if p.emitente == 1 { "" } else { "s" }
            ));
        }
        if p.intermediario > 0 {
            v.push(format!(
                "{} em que você é intermediário",
                contagem(p.intermediario, "nota", "notas")
            ));
        }
        if p.outro > 0 {
            v.push(format!(
                "{} em outro papel",
                contagem(p.outro, "nota", "notas")
            ));
        }
        format!("Entre elas: {}.", v.join("; "))
    }

    fn extra(&self, novas: usize) -> String {
        let c = self.tipos;
        let mut partes = Vec::new();
        if c.eventos > 0 {
            partes.push(format!(
                "{} de notas (cancelamentos ou substituições), já aplicados à lista.",
                contagem(c.eventos, "aviso", "avisos")
            ));
        }
        if self.papeis_das_notas() > novas {
            partes.push("Algumas notas já estavam na pasta e foram atualizadas.".into());
        }
        if c.crus > 0 {
            partes.push(format!(
                "{} não abriu e ficou guardado em \"outros\" na pasta de notas: nada se perdeu, e ele será lido de novo na próxima busca.",
                contagem(c.crus, "documento", "documentos")
            ));
        }
        if self.fora_do_alcance {
            partes.push(
                "O Ambiente Nacional pulou uma faixa grande de documentos que não dá para buscar um a um: confira com quem usa o mesmo certificado."
                    .into(),
            );
        }
        partes.join(" ")
    }

    fn papeis_das_notas(&self) -> usize {
        let p = self.papeis;
        p.tomador + p.emitente + p.intermediario + p.outro
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::TimeZone as _;

    fn as_10() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 29, 13, 0, 0).unwrap()
    }

    fn partes(papeis: Papeis, eventos: usize, crus: usize, ha_mais: bool) -> Partes<'static> {
        Partes {
            tipos: Contagem {
                notas: papeis.tomador + papeis.emitente + papeis.intermediario + papeis.outro,
                eventos,
                outros: 0,
                crus,
            },
            papeis,
            ha_mais,
            fora_do_alcance: false,
            frase: "frase da biblioteca",
        }
    }

    fn papeis(t: usize, e: usize, i: usize) -> Papeis {
        Papeis {
            emitente: e,
            tomador: t,
            intermediario: i,
            outro: 0,
        }
    }

    fn novas(n: usize, ha_mais: bool, eventos: usize, crus: usize) -> DesfechoBuscaNfse {
        DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::NenhumDocumento {
                codigo: "E2220".into(),
            },
            Some(as_10()),
            &partes(papeis(n, 0, 0), eventos, crus, ha_mais),
            n,
        )
    }

    #[test]
    fn notas_novas_com_a_fila_em_dia_dizem_quando_buscar_de_novo() {
        let d = novas(3, false, 0, 0);
        assert_eq!(d.titulo(), "3 notas novas");
        assert_eq!(d.gravidade(), Gravidade::Ok);
        let t = d.texto();
        assert!(t.contains("3 serviços que você contratou"), "{t}");
        assert!(
            t.contains("a partir das 10:00 (horário de Brasília)"),
            "{t}"
        );
        assert!(d.mexeu_na_pasta());
        assert_eq!(novas(1, false, 0, 0).titulo(), "1 nota nova");
    }

    #[test]
    fn a_divisao_por_papel_so_aparece_quando_a_conta_fecha() {
        let d = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::Localizados,
            None,
            &partes(papeis(1, 1, 1), 0, 0, true),
            3,
        );
        let t = d.texto();
        assert!(t.contains("1 serviço que você contratou"), "{t}");
        assert!(
            t.contains("1 nota em seu nome, emitida fora deste programa"),
            "{t}"
        );
        assert!(t.contains("1 nota em que você é intermediário"), "{t}");
        assert!(t.contains("Ainda há mais na fila"), "{t}");
        // 2 notas na pasta, 3 no lote (uma ja existia): nao se afirma a divisao
        let d = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::Localizados,
            None,
            &partes(papeis(3, 0, 0), 0, 0, false),
            2,
        );
        assert!(!d.texto().contains("Entre elas"), "{}", d.texto());
        assert!(d.texto().contains("já estavam na pasta"), "{}", d.texto());
    }

    #[test]
    fn cancelamentos_e_documentos_que_nao_abriram_ficam_em_palavras() {
        let t = novas(1, false, 2, 1).texto();
        assert!(t.contains("2 avisos de notas"), "{t}");
        assert!(t.contains("1 documento não abriu"), "{t}");
        assert!(t.contains("outros") && t.contains("nada se perdeu"), "{t}");
        let t = novas(1, false, 1, 0).texto();
        assert!(t.contains("1 aviso de notas"), "{t}");
    }

    #[test]
    fn nada_novo_nao_repete_o_titulo() {
        let d = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::NenhumDocumento {
                codigo: String::new(),
            },
            Some(as_10()),
            &partes(papeis(0, 0, 0), 0, 0, false),
            0,
        );
        assert_eq!(d.titulo(), "Nada novo");
        assert!(!d.texto().contains("Nada novo"));
        assert!(d.texto().contains("a partir das 10:00"), "{}", d.texto());
        assert_eq!(d.gravidade(), Gravidade::Neutro);
        let sem_hora = DesfechoBuscaNfse::NadaNovo {
            proxima: None,
            extra: String::new(),
        };
        assert_eq!(
            sem_hora.texto(),
            "Sua fila no Ambiente Nacional está em dia."
        );
    }

    #[test]
    fn a_espera_diz_o_horario_e_nada_saiu() {
        let d = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::Aguarde { ate: as_10() },
            Some(as_10()),
            &partes(papeis(0, 0, 0), 0, 0, false),
            0,
        );
        assert_eq!(
            d.titulo(),
            "O Ambiente Nacional pediu para esperar até 10:00"
        );
        assert!(
            d.texto().contains("O botão volta a funcionar às 10:00"),
            "{}",
            d.texto()
        );
        assert_eq!(d.gravidade(), Gravidade::Aviso);
        assert!(!d.mexeu_na_pasta());
    }

    #[test]
    fn certificado_recusado_rejeitada_e_sem_resposta() {
        let p = partes(papeis(0, 0, 0), 0, 0, false);
        let c = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::Certificado {
                codigo: "E2212".into(),
                motivo: "certificado expirado".into(),
            },
            None,
            &p,
            0,
        );
        assert_eq!(c.gravidade(), Gravidade::Erro);
        let t = c.texto();
        assert!(t.starts_with("Certificado expirado."), "{t}");
        assert!(
            t.contains("dentro da validade") && t.contains("Nada foi baixado"),
            "{t}"
        );
        let r = DesfechoBuscaNfse::de_partes(
            &DesfechoAdn::Rejeitada {
                codigo: "E999".into(),
                motivo: "consulta recusada".into(),
            },
            None,
            &p,
            0,
        );
        assert_eq!(r.titulo(), "O Ambiente Nacional recusou a busca");
        assert_eq!(
            r.texto(),
            "Consulta recusada (código E999). Nada foi baixado e nada mudou na pasta."
        );
        let sem_codigo = DesfechoBuscaNfse::Recusada {
            codigo: String::new(),
            descricao: "Recusada".into(),
        };
        assert!(!sem_codigo.texto().contains("código"));
        let s = DesfechoBuscaNfse::de_partes(&DesfechoAdn::Indisponivel, None, &p, 0);
        assert!(s.texto().contains("Nada foi perdido"), "{}", s.texto());
        assert!(s.deixa_tentar_de_novo());
        assert!(!s.mexeu_na_pasta());
    }

    #[test]
    fn erro_da_aplicacao_vira_frase_sem_detalhe() {
        let rede = DesfechoBuscaNfse::da_busca(Err(Erro::Rede("sem conexao".into())), 0);
        assert_eq!(
            rede,
            DesfechoBuscaNfse::SemResposta {
                texto: "Sem conexao".into()
            }
        );
        let uso =
            DesfechoBuscaNfse::da_busca(Err(Erro::Uso("o certificado nao traz CNPJ".into())), 0);
        assert_eq!(uso.titulo(), "Nada foi enviado");
        assert_eq!(uso.gravidade(), Gravidade::Erro);
    }
}
