// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A secao "Stripe" das Configuracoes: o que se edita de `[stripe]` (o modo da ponte, o servico padrao e o campo do
//! CPF/CNPJ no Checkout) e o estado dos dois segredos no cofre (guardado ou nao, nunca o valor). A versao da API e o
//! `[stripe.base]` ficam como estao no arquivo. Sem janela.
//!
//! O VALOR dos segredos nunca entra aqui: [`EstadoSegredo`] so' diz se ele esta guardado, e nenhum `Debug` deste modulo
//! o carrega.

use std::collections::BTreeMap;

use rustnf_app::config::{Config, ModoStripe, Stripe};
use rustnf_app::stripe::cofre::{ModoDaChave, Qual};
use rustnf_app::stripe::nfse::CAMPO_DOCUMENTO;

use super::certificado::Gravidade;
use super::mascara::frase;

/// O modo da ponte, como a tela mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoPonte {
    /// Sem `modo`: o `rustnf serve` nao liga o webhook.
    Desligada,
    /// A venda paga vira pedido aguardando a confirmacao de uma pessoa (o padrao recomendado).
    Aguardar,
    /// A nota sai na hora, dentro dos limites do dia.
    Emitir,
}

impl ModoPonte {
    fn de(s: &Stripe) -> Self {
        match s.modo() {
            None => Self::Desligada,
            Some(ModoStripe::Aguardar) => Self::Aguardar,
            Some(ModoStripe::Emitir) => Self::Emitir,
        }
    }

    fn texto(self) -> &'static str {
        match self {
            Self::Desligada => "",
            Self::Aguardar => "aguardar",
            Self::Emitir => "emitir",
        }
    }
}

/// Os modos, na ordem da tela.
pub const MODOS: [(ModoPonte, &str); 3] = [
    (ModoPonte::Desligada, "Desligada"),
    (ModoPonte::Aguardar, "Aguardar a confirmação"),
    (ModoPonte::Emitir, "Emitir na hora"),
];

/// Os campos de texto da secao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CampoStripe {
    /// O codigo do cadastro de servicos quando o preco no Stripe nao diz (`rustnf_servico`).
    ServicoPadrao,
    /// A `key` do campo do Checkout com o CPF/CNPJ.
    CampoDocumento,
}

impl CampoStripe {
    /// Os campos, na ordem da tela.
    pub const TODOS: [CampoStripe; 2] = [Self::ServicoPadrao, Self::CampoDocumento];
}

/// O que a tela edita de `[stripe]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DadosStripe {
    /// O modo.
    pub modo: ModoPonte,
    /// O servico padrao.
    pub servico_padrao: String,
    /// O campo do documento no Checkout (vazio = `cpfcnpj`).
    pub campo_documento: String,
}

impl DadosStripe {
    /// Os valores de `[stripe]`.
    #[must_use]
    pub fn de_config(s: &Stripe) -> Self {
        Self {
            modo: ModoPonte::de(s),
            servico_padrao: s.servico_padrao.trim().to_string(),
            campo_documento: s.campo_documento.trim().to_string(),
        }
    }

    fn campo(&mut self, c: CampoStripe) -> &mut String {
        match c {
            CampoStripe::ServicoPadrao => &mut self.servico_padrao,
            CampoStripe::CampoDocumento => &mut self.campo_documento,
        }
    }

    /// O texto de um campo.
    #[must_use]
    pub fn texto(&self, c: CampoStripe) -> &str {
        match c {
            CampoStripe::ServicoPadrao => &self.servico_padrao,
            CampoStripe::CampoDocumento => &self.campo_documento,
        }
    }
}

/// O maior codigo de servico (o mesmo teto do cadastro de servicos).
pub const MAXIMO_DO_SERVICO: usize = 60;
/// A maior `key` de campo do Checkout aceita em `[stripe].campo_documento`.
pub const MAXIMO_DO_CAMPO: usize = 200;

/// O texto que fica no campo depois de digitar: o campo do Checkout so' aceita letras e digitos (o Stripe recusa outra
/// `key`), e o que sai aparece na hora no campo. Nada e' cortado: o que passa do tamanho vira erro do campo.
#[must_use]
pub fn normalizar(c: CampoStripe, texto: &str) -> String {
    match c {
        CampoStripe::ServicoPadrao => texto.to_string(),
        CampoStripe::CampoDocumento => texto.chars().filter(char::is_ascii_alphanumeric).collect(),
    }
}

/// O formulario da secao: o que se edita e o ultimo estado gravado.
#[derive(Debug, Clone)]
pub struct FormularioStripe {
    /// O que esta sendo editado.
    pub dados: DadosStripe,
    inicial: DadosStripe,
}

impl FormularioStripe {
    /// O formulario com os valores da configuracao.
    #[must_use]
    pub fn de_config(config: &Config) -> Self {
        let dados = DadosStripe::de_config(&config.stripe);
        Self {
            inicial: dados.clone(),
            dados,
        }
    }

    /// Muda um campo e devolve o texto normalizado (para a tela repor no campo).
    pub fn definir(&mut self, c: CampoStripe, texto: &str) -> String {
        let normal = normalizar(c, texto);
        self.dados.campo(c).clone_from(&normal);
        normal
    }

    /// Poe a secao na configuracao; a versao da API e o `[stripe.base]` ficam como estavam.
    pub fn aplicar(&self, config: &mut Config) {
        let d = &self.dados;
        let s = &mut config.stripe;
        s.modo = d.modo.texto().into();
        s.servico_padrao = d.servico_padrao.trim().to_string();
        let campo = d.campo_documento.trim();
        // o padrao nao vai ao arquivo: quem nunca mexeu continua no padrao se ele mudar
        s.campo_documento = if campo == CAMPO_DOCUMENTO {
            String::new()
        } else {
            campo.to_string()
        };
    }

    /// Mudou alguma coisa desde que foi carregado ou gravado.
    #[must_use]
    pub fn alterado(&self) -> bool {
        self.dados != self.inicial
    }

    /// Marca o estado atual como o gravado.
    pub fn marcar_salvo(&mut self) {
        self.inicial = self.dados.clone();
    }

    /// Marca como gravado o que FOI ao arquivo: o que se mudou durante a gravacao continua por salvar.
    pub fn gravou(&mut self, dados: DadosStripe) {
        self.inicial = dados;
    }

    /// Joga fora as mudancas.
    pub fn descartar(&mut self) {
        self.dados = self.inicial.clone();
    }

    /// O erro de cada campo que nao serve, em frase para quem nao e' contador.
    #[must_use]
    pub fn erros(&self) -> BTreeMap<CampoStripe, String> {
        let d = &self.dados;
        let mut e = BTreeMap::new();
        let servico = d.servico_padrao.trim();
        if servico.chars().count() > MAXIMO_DO_SERVICO {
            e.insert(
                CampoStripe::ServicoPadrao,
                format!("No máximo {MAXIMO_DO_SERVICO} letras: é o código do serviço no cadastro de serviços."),
            );
        } else if servico
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            e.insert(
                CampoStripe::ServicoPadrao,
                "O código do serviço não tem barra nem caractere de controle.".to_string(),
            );
        }
        if d.campo_documento.chars().count() > MAXIMO_DO_CAMPO {
            e.insert(
                CampoStripe::CampoDocumento,
                format!("No máximo {MAXIMO_DO_CAMPO} letras e números, como a chave do campo no Checkout."),
            );
        }
        e
    }

    /// Por que a secao nao pode ser gravada agora, ou `None`.
    #[must_use]
    pub fn motivo_sem_salvar(&self, config: &Config) -> Option<String> {
        if let Some((_, t)) = self.erros().into_iter().next() {
            return Some(format!("Stripe: {t}"));
        }
        let mut c = config.clone();
        self.aplicar(&mut c);
        c.validar().err().map(|e| frase(&e.to_string()))
    }
}

/// O que se sabe de um segredo do Stripe no cofre. Nunca o valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoSegredo {
    /// Ainda lendo o cofre.
    Verificando,
    /// Esta guardado para este emitente.
    Guardado,
    /// Nao esta guardado.
    NaoGuardado,
    /// Falta o documento do emitente: sem ele nao ha onde guardar.
    SemDocumento,
    /// O cofre esta desligado (`RUSTNF_COFRE=desligado`).
    SemCofre,
    /// O cofre do sistema nao respondeu.
    CofreFora,
}

impl EstadoSegredo {
    /// A frase da tela para o segredo `q`.
    #[must_use]
    pub fn texto(self, q: Qual) -> &'static str {
        match (self, q) {
            (Self::Verificando, _) => "Conferindo o cofre...",
            (Self::Guardado, Qual::Webhook) => "Segredo do webhook guardado no cofre deste computador.",
            (Self::Guardado, Qual::Chave) => "Chave restrita guardada no cofre deste computador.",
            (Self::NaoGuardado, Qual::Webhook) => "Segredo do webhook não guardado.",
            (Self::NaoGuardado, Qual::Chave) => "Chave restrita não guardada.",
            (Self::SemDocumento, _) => {
                "Informe o CNPJ ou CPF do emitente (seção Emitente) para guardar os segredos do Stripe."
            }
            (Self::SemCofre, _) => {
                "O cofre de senhas está desligado (RUSTNF_COFRE=desligado): os segredos do Stripe não podem ser guardados aqui. No servidor, passe-os por variável de ambiente."
            }
            (Self::CofreFora, _) => "O cofre de senhas do Windows não respondeu.",
        }
    }
}

/// O que o "Testar" diz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoStripe {
    /// O Stripe aceitou a chave.
    Aceita {
        /// O modo da conta pela chave.
        modo: Option<ModoDaChave>,
        /// A conta e o ambiente da NFS-e que nao combinam (ja em frase).
        aviso: Option<String>,
    },
    /// O Stripe recusou (a frase diz por que).
    Recusada(String),
    /// O Stripe nao respondeu.
    SemResposta,
}

impl ResultadoStripe {
    /// A gravidade e a frase da tela.
    #[must_use]
    pub fn para_tela(&self) -> (Gravidade, String) {
        match self {
            Self::Aceita { modo, aviso } => {
                let conta = match modo {
                    Some(ModoDaChave::Teste) => " (conta em modo de teste)",
                    Some(ModoDaChave::Producao) => " (conta em produção)",
                    None => "",
                };
                match aviso {
                    None => (Gravidade::Ok, format!("O Stripe aceitou a chave{conta}.")),
                    Some(a) => (
                        Gravidade::Aviso,
                        format!("O Stripe aceitou a chave{conta}. {a}"),
                    ),
                }
            }
            Self::Recusada(t) => (Gravidade::Erro, t.clone()),
            Self::SemResposta => (
                Gravidade::Erro,
                "O Stripe não respondeu. Confira a internet e tente de novo.".into(),
            ),
        }
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    #[test]
    fn o_padrao_e_a_ponte_desligada_e_aplicar_nao_muda_nada() {
        let c = Config::default();
        let f = FormularioStripe::de_config(&c);
        assert_eq!(f.dados.modo, ModoPonte::Desligada);
        assert!(f.erros().is_empty());
        let mut c2 = c.clone();
        f.aplicar(&mut c2);
        assert_eq!(c2.stripe, c.stripe);
        assert!(!f.alterado());
    }

    #[test]
    fn o_modo_e_os_campos_vao_e_voltam_e_o_resto_da_secao_fica() {
        let mut c = Config::default();
        c.stripe.versao_api = "2026-12-16.teste".into();
        c.stripe.base = json!({"valores": {"total": {"percentual_sn": "4.50"}}});
        let mut f = FormularioStripe::de_config(&c);
        f.dados.modo = ModoPonte::Emitir;
        assert_eq!(
            f.definir(CampoStripe::ServicoPadrao, "consultoria"),
            "consultoria"
        );
        assert_eq!(
            f.definir(CampoStripe::CampoDocumento, "cpf_cnpj-1 "),
            "cpfcnpj1"
        );
        assert!(f.erros().is_empty());
        assert!(f.alterado());
        f.aplicar(&mut c);
        assert_eq!(c.stripe.modo, "emitir");
        assert_eq!(c.stripe.servico_padrao, "consultoria");
        assert_eq!(c.stripe.campo_documento, "cpfcnpj1");
        assert_eq!(c.stripe.versao_api, "2026-12-16.teste");
        assert_eq!(c.stripe.base["valores"]["total"]["percentual_sn"], "4.50");
        let de_volta = FormularioStripe::de_config(&c);
        assert_eq!(de_volta.dados, f.dados);
        assert!(f.motivo_sem_salvar(&Config::default()).is_none());
        // desligar tira o modo do arquivo; o padrao do campo do documento nao vai ao arquivo
        f.dados.modo = ModoPonte::Desligada;
        f.definir(CampoStripe::CampoDocumento, CAMPO_DOCUMENTO);
        f.aplicar(&mut c);
        assert_eq!(c.stripe.modo, "");
        assert_eq!(c.stripe.campo_documento, "");
        // descartar volta ao carregado
        f.descartar();
        assert_eq!(f.dados.modo, ModoPonte::Desligada);
        f.dados.modo = ModoPonte::Aguardar;
        f.marcar_salvo();
        assert!(!f.alterado());
    }

    #[test]
    fn os_textos_do_estado_e_do_teste() {
        assert!(EstadoSegredo::Guardado
            .texto(Qual::Webhook)
            .contains("webhook"));
        assert!(EstadoSegredo::Guardado
            .texto(Qual::Chave)
            .contains("Chave restrita"));
        assert!(EstadoSegredo::SemCofre
            .texto(Qual::Chave)
            .contains("RUSTNF_COFRE"));
        let ok = ResultadoStripe::Aceita {
            modo: Some(ModoDaChave::Teste),
            aviso: None,
        };
        assert_eq!(ok.para_tela().0, Gravidade::Ok);
        assert!(ok.para_tela().1.contains("modo de teste"));
        let aviso = ResultadoStripe::Aceita {
            modo: Some(ModoDaChave::Producao),
            aviso: Some("Nenhuma venda vira nota.".into()),
        };
        let (g, t) = aviso.para_tela();
        assert_eq!(g, Gravidade::Aviso);
        assert!(t.contains("produção") && t.contains("Nenhuma venda"), "{t}");
        assert_eq!(ResultadoStripe::SemResposta.para_tela().0, Gravidade::Erro);
        let (g, t) = ResultadoStripe::Recusada("O Stripe recusou a chave.".into()).para_tela();
        assert_eq!(
            (g, t.as_str()),
            (Gravidade::Erro, "O Stripe recusou a chave.")
        );
    }

    #[test]
    fn o_que_passa_do_tamanho_vira_erro_e_nunca_e_cortado() {
        let mut f = FormularioStripe::de_config(&Config::default());
        let longo = "a".repeat(MAXIMO_DO_SERVICO + 1);
        assert_eq!(f.definir(CampoStripe::ServicoPadrao, &longo), longo);
        assert!(f.erros().contains_key(&CampoStripe::ServicoPadrao));
        let motivo = f.motivo_sem_salvar(&Config::default()).unwrap();
        assert!(motivo.starts_with("Stripe:"), "{motivo}");
        f.definir(CampoStripe::ServicoPadrao, &"a".repeat(MAXIMO_DO_SERVICO));
        assert!(f.erros().is_empty());
        f.definir(CampoStripe::ServicoPadrao, "consultoria/2026");
        assert!(f.erros().contains_key(&CampoStripe::ServicoPadrao));
        f.definir(CampoStripe::ServicoPadrao, "consultoria");
        let campo = "c".repeat(MAXIMO_DO_CAMPO + 1);
        assert_eq!(f.definir(CampoStripe::CampoDocumento, &campo), campo);
        assert!(f.erros().contains_key(&CampoStripe::CampoDocumento));
    }
}
