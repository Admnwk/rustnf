// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Quem pode o que no servidor: a CLASSE de cada ferramenta MCP e de cada rota HTTP e o PERFIL de cada token.
//!
//! * [`Classe::Livre`]: nao toca a pasta nem a rede fiscal com dado de pessoa (calcular, conferir, montar, gerar o
//!   DANFE). Sem token. Se o pedido usa o cadastro por referencia, o corpo exige um token de qualquer perfil.
//! * [`Classe::Leitura`]: consulta, confere na Sefin/SEFAZ, lista, mostra, sincroniza as recebidas, status.
//! * [`Classe::Cadastro`]: grava, apaga e importa clientes e servicos.
//! * [`Classe::Efeito`]: o que emite, cancela ou registra documento fiscal.
//! * [`Classe::Decisao`]: confirmar e recusar um pedido aguardando e ler a trilha: so' o perfil `emitir`, por HTTP.
//!   Nenhuma ferramenta MCP tem esta classe.
//!
//! Tres perfis, um token cada, todos em variavel de ambiente (nada de segredo no arquivo): `emitir` (o de sempre:
//! tudo, direto), `preparar` (leitura, cadastro, e o `Efeito` vira um pedido AGUARDANDO a confirmacao de uma pessoa)
//! e `leitura`.

use axum::http::HeaderMap;
use rustnf_app::agente::Quem;
use rustnf_app::trilha::{Face, Linha, Solicitante};

use crate::erro::Erro;
use crate::http::auth::bearer;
use crate::http::Token;

/// O que uma ferramenta ou rota faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classe {
    /// Sem dado de pessoa e sem rede fiscal.
    Livre,
    /// So' le.
    Leitura,
    /// Grava cadastro.
    Cadastro,
    /// Efeito fiscal.
    Efeito,
    /// Decide sobre um pedido aguardando (so' perfil `emitir`, so' por HTTP e CLI).
    Decisao,
}

/// O que um token pode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perfil {
    /// `Livre` e `Leitura`.
    Leitura,
    /// Mais `Cadastro`, e o `Efeito` vira pedido aguardando.
    Preparar,
    /// Tudo, direto.
    Emitir,
}

impl Perfil {
    /// O nome do perfil.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Leitura => "leitura",
            Self::Preparar => "preparar",
            Self::Emitir => "emitir",
        }
    }

    /// O perfil alcanca a classe? No `preparar`, `Efeito` alcanca no sentido de PEDIR (vira aguardando).
    #[must_use]
    pub fn alcanca(self, classe: Classe) -> bool {
        match (self, classe) {
            (_, Classe::Livre | Classe::Leitura)
            | (Self::Preparar | Self::Emitir, Classe::Cadastro | Classe::Efeito)
            | (Self::Emitir, Classe::Decisao) => true,
            (Self::Leitura, Classe::Cadastro | Classe::Efeito | Classe::Decisao)
            | (Self::Preparar, Classe::Decisao) => false,
        }
    }

    /// O `Efeito` deste perfil executa na hora (e nao vira aguardando)?
    #[must_use]
    pub fn executa_direto(self) -> bool {
        self == Self::Emitir
    }

    /// A recusa em palavras de quem pediu o que o perfil nao alcanca.
    #[must_use]
    pub fn recusa(self, classe: Classe) -> Erro {
        let texto = match (self, classe) {
            (Self::Leitura, Classe::Cadastro) => {
                "este token so' le; para gravar cadastro peca a quem administra o token de preparar"
            }
            (Self::Leitura, Classe::Efeito) => {
                "este token so' le; para emitir ou cancelar peca a quem administra o token de preparar (o pedido espera a confirmacao de uma pessoa)"
            }
            (_, Classe::Decisao) => {
                "confirmar, recusar e ler a trilha sao so' do token de emitir; o pedido espera a confirmacao de uma pessoa no programa"
            }
            _ => "este token nao alcanca o que foi pedido",
        };
        Erro::SemPermissao(texto.to_string())
    }
}

/// Os tokens do servidor: o de `emitir` (o de sempre, obrigatorio) e, opcionais, o de `preparar` e o de `leitura`.
#[derive(Debug)]
pub struct Tokens {
    emitir: Token,
    preparar: Option<Token>,
    leitura: Option<Token>,
}

impl Tokens {
    /// So' o token de emitir (o servidor de sempre).
    #[must_use]
    pub fn so_emitir(emitir: Token) -> Self {
        Self {
            emitir,
            preparar: None,
            leitura: None,
        }
    }

    /// Com os tokens de preparar e de leitura.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] se dois perfis tem o MESMO valor: nao haveria como saber qual vale.
    pub fn com(
        emitir: Token,
        preparar: Option<Token>,
        leitura: Option<Token>,
    ) -> Result<Self, Erro> {
        let t = Self {
            emitir,
            preparar,
            leitura,
        };
        let iguais = t.preparar.as_ref().is_some_and(|p| p.igual_a(&t.emitir))
            || t.leitura.as_ref().is_some_and(|l| l.igual_a(&t.emitir))
            || matches!((&t.preparar, &t.leitura), (Some(p), Some(l)) if p.igual_a(l));
        if iguais {
            return Err(Erro::Uso(
                "dois perfis de token com o mesmo valor: cada perfil (emitir, preparar, leitura) precisa de um token diferente"
                    .into(),
            ));
        }
        Ok(t)
    }

    /// Algum token daqui tem o mesmo valor de algum de `outros`? Dois emissores com o mesmo token: o de um abriria o outro.
    #[must_use]
    pub fn repete(&self, outros: &Tokens) -> bool {
        self.todos()
            .any(|t| outros.todos().any(|outro| t.igual_a(outro)))
    }

    /// Algum token daqui tem o valor de `token`?
    #[must_use]
    pub fn tem(&self, token: &Token) -> bool {
        self.todos().any(|t| t.igual_a(token))
    }

    fn todos(&self) -> impl Iterator<Item = &Token> {
        std::iter::once(&self.emitir)
            .chain(&self.preparar)
            .chain(&self.leitura)
    }

    /// Ha token de preparar?
    #[must_use]
    pub fn tem_preparar(&self) -> bool {
        self.preparar.is_some()
    }

    /// O perfil do token apresentado, ou `None` se nao confere com nenhum. Os tres sao comparados SEMPRE, em tempo
    /// constante cada um, antes de decidir: o tempo nao diz qual perfil casou.
    #[must_use]
    pub fn perfil(&self, apresentado: &str) -> Option<Perfil> {
        let e = self.emitir.confere(apresentado);
        let p = self
            .preparar
            .as_ref()
            .map(|t| t.confere(apresentado))
            .unwrap_or(false);
        let l = self
            .leitura
            .as_ref()
            .map(|t| t.confere(apresentado))
            .unwrap_or(false);
        if e {
            Some(Perfil::Emitir)
        } else if p {
            Some(Perfil::Preparar)
        } else if l {
            Some(Perfil::Leitura)
        } else {
            None
        }
    }

    /// O perfil do `Authorization: Bearer` dos cabecalhos.
    #[must_use]
    pub fn perfil_dos(&self, cabecalhos: &HeaderMap) -> Option<Perfil> {
        bearer(cabecalhos).and_then(|t| self.perfil(t))
    }
}

/// O cabecalho com o nome que o chamador diz ter.
pub const CABECALHO_SOLICITANTE: &str = "x-rustnf-solicitante";

/// O solicitante DECLARADO nos cabecalhos (vazio se nao declarou).
#[must_use]
pub fn solicitante_dos(cabecalhos: &HeaderMap) -> Solicitante {
    Solicitante::declarado(
        cabecalhos
            .get(CABECALHO_SOLICITANTE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    )
}

/// O usuario do sistema, para a linha de comando.
#[must_use]
pub fn usuario_do_sistema() -> Solicitante {
    let nome = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    Solicitante::declarado(&nome)
}

/// Quem esta pedindo, e por onde.
#[derive(Debug, Clone)]
pub struct Contexto {
    /// Por onde chegou.
    pub face: Face,
    /// O perfil do token; `None` so' na linha de comando (a pessoa na maquina).
    pub perfil: Option<Perfil>,
    /// Quem pediu, como declarado.
    pub solicitante: Solicitante,
    /// So' na confirmacao pela linha de comando: a pessoa passa por cima dos limites.
    pub acima_do_limite: bool,
    /// So' na face `mcp`: `http` ou `stdio`.
    pub transporte: Option<&'static str>,
    /// A chave de idempotencia do pedido (HTTP `Idempotency-Key`, MCP `chave_idempotencia`): o mesmo pedido repetido com
    /// ela nunca vira segunda nota (`rustnf_app::idempotencia`).
    pub idempotencia: Option<String>,
}

impl Contexto {
    /// Quem pede por HTTP com este token.
    #[must_use]
    pub fn http(perfil: Option<Perfil>, solicitante: Solicitante) -> Self {
        Self {
            face: Face::Http,
            perfil,
            solicitante,
            acima_do_limite: false,
            transporte: None,
            idempotencia: None,
        }
    }

    /// A pessoa na linha de comando.
    #[must_use]
    pub fn local() -> Self {
        Self {
            face: Face::Cli,
            perfil: None,
            solicitante: usuario_do_sistema(),
            acima_do_limite: false,
            transporte: None,
            idempotencia: None,
        }
    }

    /// A linha de intencao (fase `pedido`) de `acao` neste contexto, agora.
    #[must_use]
    pub fn linha(&self, acao: &str) -> Linha {
        Linha::pedido(
            chrono::Utc::now(),
            self.face,
            self.perfil_texto(),
            &self.solicitante,
            acao,
        )
        .com_transporte(self.transporte)
    }

    /// O mesmo contexto como o `Quem` da camada de aplicacao, que confirma, recusa e registra.
    #[must_use]
    pub fn quem(&self) -> Quem {
        Quem {
            face: self.face,
            perfil: self.perfil_texto(),
            solicitante: self.solicitante.clone(),
            acima_do_limite: self.acima_do_limite,
            transporte: self.transporte,
        }
    }

    /// O nome do perfil para o registro: `local` na linha de comando; nunca o token.
    #[must_use]
    pub fn perfil_texto(&self) -> &'static str {
        self.perfil.map_or("local", Perfil::texto)
    }

    /// O `Efeito` deste contexto vira pedido aguardando?
    #[must_use]
    pub fn prepara(&self) -> bool {
        self.perfil == Some(Perfil::Preparar)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn token(c: char) -> Token {
        Token::novo(c.to_string().repeat(40)).unwrap()
    }

    #[test]
    fn matriz_de_permissoes() {
        use Classe::{Cadastro, Decisao, Efeito, Leitura as L, Livre};
        for c in [Livre, L] {
            for p in [Perfil::Leitura, Perfil::Preparar, Perfil::Emitir] {
                assert!(p.alcanca(c));
            }
        }
        assert!(!Perfil::Leitura.alcanca(Cadastro));
        assert!(!Perfil::Leitura.alcanca(Efeito));
        assert!(Perfil::Preparar.alcanca(Cadastro) && Perfil::Preparar.alcanca(Efeito));
        assert!(!Perfil::Preparar.alcanca(Decisao));
        assert!(Perfil::Emitir.alcanca(Decisao));
        assert!(!Perfil::Preparar.executa_direto() && Perfil::Emitir.executa_direto());
    }

    #[test]
    fn cada_token_acha_seu_perfil() {
        let t = Tokens::com(token('a'), Some(token('b')), Some(token('c'))).unwrap();
        assert_eq!(t.perfil(&"a".repeat(40)), Some(Perfil::Emitir));
        assert_eq!(t.perfil(&"b".repeat(40)), Some(Perfil::Preparar));
        assert_eq!(t.perfil(&"c".repeat(40)), Some(Perfil::Leitura));
        assert_eq!(t.perfil(&"d".repeat(40)), None);
        assert_eq!(t.perfil(""), None);
    }

    #[test]
    fn perfis_com_o_mesmo_valor_nao_sobem() {
        assert!(Tokens::com(token('a'), Some(token('a')), None).is_err());
        assert!(Tokens::com(token('a'), None, Some(token('a'))).is_err());
        assert!(Tokens::com(token('a'), Some(token('b')), Some(token('b'))).is_err());
        assert!(Tokens::com(token('a'), Some(token('b')), None).is_ok());
    }

    #[test]
    fn recusa_fala_em_palavras() {
        let e = Perfil::Leitura.recusa(Classe::Efeito).to_string();
        assert!(e.contains("so' le"), "{e}");
    }
}
