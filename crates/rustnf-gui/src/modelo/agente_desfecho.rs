// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a pessoa le depois de confirmar um pedido: autorizada (com numero e chave), recusada pela Sefin ou pela SEFAZ
//! (com o motivo), sem resposta (com o que fazer), recusada antes de enviar (expirou, ja decidido...), acima do limite
//! (com a segunda confirmacao) ou falha. Sem janela.

use rustnf_app::agente::{aviso_do_pedido_preso, Saida};
use rustnf_app::aguardando::Aguardando;
use rustnf_app::erro::Erro;
use serde_json::Value;

use super::agente_pedidos::{documento_da_acao, emite_documento};
use super::certificado::Gravidade;
use super::mascara::frase;

/// Como terminou a confirmacao de um pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoDoPedido {
    /// Feito: a nota foi autorizada ou o evento foi registrado.
    Feito {
        /// A frase curta.
        titulo: String,
        /// O que aconteceu.
        texto: String,
        /// O numero da nota, se o resultado traz.
        numero: Option<String>,
        /// A chave de acesso, se o resultado traz.
        chave: Option<String>,
        /// A nota nova pode ser aberta em Notas.
        abre_a_nota: bool,
    },
    /// A Sefin ou a SEFAZ recusou, com o motivo.
    Rejeitado {
        /// A frase curta.
        titulo: String,
        /// O motivo da recusa, nas palavras do orgao.
        texto: String,
    },
    /// Sem resposta: a nota pode ou nao ter saido.
    SemResposta {
        /// O que fazer agora.
        texto: String,
    },
    /// O pedido passa do limite configurado: pede a segunda confirmacao.
    AcimaDoLimite {
        /// Qual limite estourou e com que numero.
        texto: String,
    },
    /// Recusado antes de enviar (expirou, ja decidido, em andamento...).
    NaoEnviado {
        /// O motivo.
        texto: String,
    },
    /// Falha do proprio programa.
    Falhou {
        /// O que se sabe.
        texto: String,
    },
}

/// O texto com o aviso do pedido que nao fechou na pasta.
fn com_o_preso(texto: String, preso: Option<&str>) -> String {
    match preso {
        Some(p) => format!("{texto} Atenção: {}.", frase(p).trim_end_matches('.')),
        None => texto,
    }
}

impl DesfechoDoPedido {
    /// A cor do aviso.
    #[must_use]
    pub fn gravidade(&self) -> Gravidade {
        match self {
            Self::Feito { .. } => Gravidade::Ok,
            Self::SemResposta { .. } | Self::AcimaDoLimite { .. } | Self::NaoEnviado { .. } => {
                Gravidade::Aviso
            }
            Self::Rejeitado { .. } | Self::Falhou { .. } => Gravidade::Erro,
        }
    }

    /// A frase curta do aviso.
    #[must_use]
    pub fn titulo(&self) -> &str {
        match self {
            Self::Feito { titulo, .. } | Self::Rejeitado { titulo, .. } => titulo,
            Self::SemResposta { .. } => "Sem resposta",
            Self::AcimaDoLimite { .. } => "Passa do limite que você configurou",
            Self::NaoEnviado { .. } => "Nada foi enviado",
            Self::Falhou { .. } => "Não deu certo",
        }
    }

    /// O texto do aviso.
    #[must_use]
    pub fn texto(&self) -> &str {
        match self {
            Self::Feito { texto, .. }
            | Self::Rejeitado { texto, .. }
            | Self::SemResposta { texto }
            | Self::AcimaDoLimite { texto }
            | Self::NaoEnviado { texto }
            | Self::Falhou { texto } => texto,
        }
    }

    /// O desfecho de uma confirmacao. `acao` e' o nome da acao do pedido.
    #[must_use]
    pub fn de(acao: &str, r: &Result<(Aguardando, Saida), Erro>) -> Self {
        let preso = aviso_do_pedido_preso(r);
        match r {
            Ok((_, s)) => match &s.erro {
                None => Self::feito(acao, &s.corpo),
                // a ciencia entrou e a nota completa nao veio: nem "nada foi enviado", nem "sem resposta"
                Some(e) if s.corpo["ciencia"]["status"] == "registrado" => Self::Rejeitado {
                    // sem ler a pasta nao se sabe se ela veio
                    titulo: if s.corpo["pasta_nao_lida"] == true {
                        "A ciência foi registrada, mas a pasta de notas não pôde ser lida"
                    } else {
                        "A ciência foi registrada, mas a nota completa não veio"
                    }
                    .into(),
                    texto: com_o_preso(frase(&e.mensagem()), preso.as_deref()),
                },
                Some(e @ Erro::Rede(_)) => Self::do_erro(acao, e, preso.as_deref()),
                Some(e) => match Self::do_erro(acao, e, None) {
                    Self::Rejeitado { titulo, texto } => Self::Rejeitado {
                        titulo,
                        texto: com_o_preso(texto, preso.as_deref()),
                    },
                    Self::NaoEnviado { texto } => Self::NaoEnviado {
                        texto: com_o_preso(texto, preso.as_deref()),
                    },
                    Self::Falhou { texto } => Self::Falhou {
                        texto: com_o_preso(texto, preso.as_deref()),
                    },
                    outro => outro,
                },
            },
            // a mensagem do erro ja' diz do pedido; a falta de resposta tem texto proprio
            Err(e) => Self::do_erro(acao, e, preso.as_deref()),
        }
    }

    /// O orgao que responde pela nota, na forma "da ..." e "pela ...".
    fn orgao(acao: &str) -> (&'static str, &'static str) {
        if documento_da_acao(acao) == "NFS-e" {
            ("da Sefin Nacional", "pela Sefin Nacional")
        } else {
            ("da SEFAZ", "pela SEFAZ")
        }
    }

    fn feito(acao: &str, corpo: &Value) -> Self {
        let doc = documento_da_acao(acao);
        let numero = ["numero_nfse", "numero"]
            .iter()
            .find_map(|k| corpo.get(k).and_then(Value::as_str))
            .or_else(|| corpo["nfse"]["numero"].as_str())
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        let chave = corpo["chave"]
            .as_str()
            .filter(|c| !c.is_empty())
            .map(str::to_string);
        let emite = emite_documento(acao);
        let titulo = if emite {
            format!("{doc} autorizada")
        } else if acao.starts_with("cancelar") {
            format!("Cancelamento da {doc} registrado")
        } else {
            "Feito".to_string()
        };
        let texto = match (&numero, emite) {
            (Some(n), true) => format!("A nota foi autorizada. Número {n}."),
            (None, true) => "A nota foi autorizada.".to_string(),
            (_, false) => "O pedido foi executado e ficou registrado.".to_string(),
        };
        // o que falhou depois do registro (a pasta que nao gravou): sem isto a pessoa pediria de novo
        let texto = match corpo["aviso"].as_str().filter(|a| !a.is_empty()) {
            Some(a) => format!("{texto} Atenção: {}.", frase(a).trim_end_matches('.')),
            None => texto,
        };
        let texto = com_o_preso(texto, corpo["pedido_nao_fechado"].as_str());
        Self::Feito {
            titulo,
            texto,
            numero,
            chave,
            abre_a_nota: emite,
        }
    }

    /// `preso`: o pedido nao fechou na pasta, e o texto da falta de resposta nao pode dizer que ele ficou como falhou.
    fn do_erro(acao: &str, e: &Erro, preso: Option<&str>) -> Self {
        let (do_orgao, pelo_orgao) = Self::orgao(acao);
        match e {
            Erro::Recusa { campo, mensagem } if campo == "limites" => Self::AcimaDoLimite {
                texto: frase(mensagem),
            },
            Erro::Recusa { mensagem, .. } => Self::Rejeitado {
                titulo: format!("Recusado {pelo_orgao}"),
                texto: frase(mensagem),
            },
            Erro::Rede(_) => {
                let pedido = preso.map_or_else(
                    || "O pedido ficou como falhou".to_string(),
                    |p| frase(p).trim_end_matches('.').to_string(),
                );
                Self::SemResposta {
                    texto: format!(
                        "Não houve resposta {do_orgao}, e a nota pode ou não ter sido registrada. {pedido}: antes de pedir de novo, confira em Notas e em Consultar se a nota saiu."
                    ),
                }
            }
            Erro::Entrada(m) | Erro::Uso(m) | Erro::NaoEncontrada(m) => {
                Self::NaoEnviado { texto: frase(m) }
            }
            _ => Self::Falhou {
                texto: frase(&e.mensagem()),
            },
        }
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    fn pedido() -> Aguardando {
        serde_json::from_value(json!({
            "id": "0123456789abcdef", "acao": "emitir_nfse", "argumentos": {}, "ambiente": "producao: vale de verdade",
            "previa": {}, "pediu": {"face": "mcp", "perfil": "preparar", "solicitante": ""},
            "criado_em": "2026-11-30T12:00:00Z", "valido_ate": "2026-12-01T12:00:00Z", "estado": "confirmado"
        }))
        .unwrap()
    }

    /// A pasta nao gravou nem a falha: a tela diz qual pedido ficou preso, e nao que ele "ficou como falhou".
    #[test]
    fn o_pedido_preso_aparece_em_cada_desfecho() {
        let preso = "o pedido p1 ficou em execucao sem registro da falha (disco cheio)";
        let corpo = json!({"pedido_nao_fechado": preso});
        for e in [
            Erro::Rede("a Sefin nao respondeu".into()),
            Erro::Recusa {
                campo: "sefin".into(),
                mensagem: "E0001 recusada".into(),
            },
            Erro::Conflito("ocupada".into()),
        ] {
            let s = Saida {
                corpo: corpo.clone(),
                erro: Some(e),
            };
            let d = DesfechoDoPedido::de("emitir_nfse", &Ok((pedido(), s)));
            assert!(d.texto().contains("edido p1 ficou"), "{d:?}");
            assert!(!d.texto().contains("como falhou"), "{d:?}");
        }
        let e = Erro::Rede(format!("a Sefin nao respondeu; e {preso}"));
        let d = DesfechoDoPedido::de("emitir_nfse", &Err(e));
        assert!(d.texto().contains("O pedido p1 ficou"), "{d:?}");
        assert!(!d.texto().contains("como falhou"), "{d:?}");
        // controle: a falha que se gravou
        let d = DesfechoDoPedido::de("emitir_nfse", &Err(Erro::Rede("caiu".into())));
        assert!(d.texto().contains("O pedido ficou como falhou"), "{d:?}");
    }

    #[test]
    fn autorizada_leva_numero_e_chave() {
        let s = Saida {
            corpo: json!({"chave": "C".repeat(50), "nfse": {"numero": "42"}}),
            erro: None,
        };
        let d = DesfechoDoPedido::de("emitir_nfse", &Ok((pedido(), s)));
        let DesfechoDoPedido::Feito {
            titulo,
            numero,
            chave,
            abre_a_nota,
            ..
        } = &d
        else {
            panic!("{d:?}");
        };
        assert_eq!(titulo, "NFS-e autorizada");
        assert_eq!(numero.as_deref(), Some("42"));
        assert_eq!(chave.as_deref().map(str::len), Some(50));
        assert!(abre_a_nota);
        assert_eq!(d.gravidade(), Gravidade::Ok);
    }

    #[test]
    fn cancelamento_registrado_nao_abre_nota_nova() {
        let s = Saida {
            corpo: json!({"chave": "X"}),
            erro: None,
        };
        let d = DesfechoDoPedido::de("cancelar_nfe", &Ok((pedido(), s)));
        let DesfechoDoPedido::Feito {
            titulo,
            abre_a_nota,
            ..
        } = &d
        else {
            panic!("{d:?}");
        };
        assert_eq!(titulo, "Cancelamento da NF-e registrado");
        assert!(!abre_a_nota);
    }

    /// O registro que a pasta nao gravou e a ciencia que entrou sem a nota: a tela diz as duas coisas.
    #[test]
    fn o_que_falhou_depois_do_registro_aparece() {
        let de = |acao: &str, corpo: Value, erro: Option<Erro>| {
            DesfechoDoPedido::de(acao, &Ok((pedido(), Saida { corpo, erro })))
        };
        for acao in ["manifestar_recebida", "baixar_recebida", "cancelar_nfe"] {
            let d = de(acao, json!({"aviso": "NAO repita o pedido"}), None);
            assert!(matches!(d, DesfechoDoPedido::Feito { .. }));
            assert!(d.texto().contains("NAO repita"), "{}", d.texto());
            let d = de(acao, json!({"aviso": null}), None);
            assert!(!d.texto().contains("Atenção"), "{}", d.texto());
        }
        for e in [Erro::Entrada("a pasta".into()), Erro::Rede("x".into())] {
            let d = de(
                "baixar_recebida",
                json!({"ciencia": {"status": "registrado"}}),
                Some(e),
            );
            assert!(d.titulo().contains("foi registrada"), "{d:?}");
        }
        let d = de(
            "baixar_recebida",
            json!({"ciencia": {"status": "registrado"}, "completa": false, "pasta_nao_lida": true}),
            Some(Erro::Entrada("a pasta".into())),
        );
        let t = d.titulo();
        assert!(
            t.contains("foi registrada") && !t.contains("não veio"),
            "{t}"
        );
    }

    #[test]
    fn cada_erro_vira_o_desfecho_certo() {
        let falha = |e: Erro| DesfechoDoPedido::de("emitir_nfe", &Err(e));
        assert!(matches!(
            falha(Erro::recusa("limites", "limite de valor por nota: x")),
            DesfechoDoPedido::AcimaDoLimite { .. }
        ));
        let d = falha(Erro::recusa("sefin", "rejeicao 225: falha no schema"));
        assert!(matches!(&d, DesfechoDoPedido::Rejeitado { titulo, texto }
            if titulo == "Recusado pela SEFAZ" && texto.starts_with("Rejeicao")));
        assert!(matches!(
            falha(Erro::Rede("x".into())),
            DesfechoDoPedido::SemResposta { .. }
        ));
        assert!(matches!(
            falha(Erro::Entrada("este pedido ja foi confirmado".into())),
            DesfechoDoPedido::NaoEnviado { .. }
        ));
        assert!(matches!(
            falha(Erro::Interno),
            DesfechoDoPedido::Falhou { .. }
        ));
    }
}
