// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O registro de quem pediu o que: `<pasta>/trilha/AAAA-MM.jsonl`, uma linha JSON por fato, so' acrescenta.
//!
//! Cada acao que muda algo (emitir, cancelar, registrar evento, gravar cadastro...) deixa duas linhas: a `pedido`,
//! gravada ANTES de executar (se ela nao puder ser gravada, a acao nao acontece), e a `resultado`, com o desfecho.
//! A criacao, a confirmacao, a recusa e a expiracao de um pedido aguardando, e a recusa por perfil ou por limite,
//! tambem entram.
//!
//! O que NUNCA entra: o token (nem parte dele), CPF ou CNPJ completo, XML, senha, endereco. O `alvo` e' o id do
//! pedido aguardando, a chave de acesso, o apelido ou o codigo do cadastro. O `solicitante` e' o que o chamador
//! DECLAROU (cabecalho, nome do cliente MCP, usuario do sistema): serve para saber quem foi, nao prova quem e'.
//!
//! A gravacao usa a trava da pasta de notas e uma unica escrita por linha.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::erro::Erro;
use crate::notas::trava::Trava;

/// Por onde o pedido chegou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    /// Linha de comando, na maquina.
    Cli,
    /// API HTTP.
    Http,
    /// MCP.
    Mcp,
    /// A janela do programa (interface de desktop), com a pessoa diante dela.
    Janela,
}

impl Face {
    /// O texto da face.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Http => "http",
            Self::Mcp => "mcp",
            Self::Janela => "janela",
        }
    }
}

/// Em que ponto da acao a linha foi gravada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fase {
    /// Antes de executar: a intencao.
    Pedido,
    /// Depois: o desfecho.
    Resultado,
}

/// Desfecho de uma acao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Desfecho {
    /// Feita.
    Ok,
    /// Recusada por regra, perfil ou limite.
    Recusado,
    /// Falhou.
    Erro,
}

/// Uma linha do registro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linha {
    /// Instante, UTC, RFC 3339.
    pub quando: String,
    /// Intencao ou desfecho.
    pub fase: Fase,
    /// Por onde chegou.
    pub face: Face,
    /// O perfil do token (`leitura`, `preparar`, `emitir`) ou `local` na linha de comando. Nunca o token.
    pub perfil: String,
    /// Quem pediu, como DECLARADO pelo chamador.
    pub solicitante: Solicitante,
    /// O que se pediu (`emitir_nfse`, `confirmar_aguardando`, `gravar_cliente`...).
    pub acao: String,
    /// Sobre o que: id aguardando, chave de acesso, apelido ou codigo. Nunca documento de pessoa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alvo: Option<String>,
    /// Valor em reais, quando a acao tem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valor: Option<String>,
    /// So' na fase `resultado`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resultado: Option<Desfecho>,
    /// Codigo curto do desfecho (`recusa`, `limite`, `perfil`, `sefin`...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codigo: Option<String>,
    /// So' na face `mcp`: por qual transporte o pedido chegou (`http` ou `stdio`). As linhas gravadas antes de o
    /// campo existir nao o tem e continuam validas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transporte: Option<String>,
}

/// O que o chamador disse ser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solicitante {
    /// O nome declarado (sem controle, ate 80 caracteres); vazio = nao declarou.
    pub nome: String,
    /// Sempre `true`: ninguem confere.
    pub declarado: bool,
}

impl Solicitante {
    /// Limpa o texto declarado: sem caractere de controle e com no maximo 80 caracteres.
    #[must_use]
    pub fn declarado(texto: &str) -> Self {
        let nome: String = texto
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>()
            .trim()
            .to_string();
        Self {
            nome,
            declarado: true,
        }
    }
}

impl Linha {
    /// Uma linha da fase `pedido`, no instante `agora`.
    #[must_use]
    pub fn pedido(
        agora: DateTime<Utc>,
        face: Face,
        perfil: &str,
        solicitante: &Solicitante,
        acao: &str,
    ) -> Self {
        Self {
            quando: agora.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            fase: Fase::Pedido,
            face,
            perfil: perfil.to_string(),
            solicitante: solicitante.clone(),
            acao: acao.to_string(),
            alvo: None,
            valor: None,
            resultado: None,
            codigo: None,
            transporte: None,
        }
    }

    /// Com o transporte do MCP (`http` ou `stdio`); `None` nao muda nada.
    #[must_use]
    pub fn com_transporte(mut self, transporte: Option<&str>) -> Self {
        self.transporte = transporte.map(str::to_string);
        self
    }

    /// Com o alvo.
    #[must_use]
    pub fn com_alvo(mut self, alvo: impl Into<String>) -> Self {
        let alvo: String = alvo.into();
        self.alvo = Some(alvo.chars().filter(|c| !c.is_control()).take(120).collect());
        self
    }

    /// Com o valor, em reais.
    #[must_use]
    pub fn com_valor(mut self, valor: impl Into<String>) -> Self {
        self.valor = Some(valor.into());
        self
    }

    /// A mesma linha como desfecho.
    #[must_use]
    pub fn desfecho(
        &self,
        agora: DateTime<Utc>,
        resultado: Desfecho,
        codigo: Option<&str>,
    ) -> Self {
        Self {
            quando: agora.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            fase: Fase::Resultado,
            resultado: Some(resultado),
            codigo: codigo.map(str::to_string),
            ..self.clone()
        }
    }
}

/// O registro de uma pasta de notas.
#[derive(Debug, Clone)]
pub struct Trilha {
    raiz: PathBuf,
}

impl Trilha {
    /// O registro da pasta de notas `raiz` (nada e' criado antes da primeira linha).
    #[must_use]
    pub fn abrir(raiz: impl AsRef<Path>) -> Self {
        Self {
            raiz: raiz.as_ref().to_path_buf(),
        }
    }

    fn pasta(&self) -> PathBuf {
        self.raiz.join("trilha")
    }

    /// Acrescenta a linha ao arquivo do mes dela, com a trava da pasta.
    ///
    /// # Errors
    ///
    /// [`Erro::Interno`] se a linha nao puder ser gravada, ou o da pasta ocupada por outro programa: quem chama NAO pode executar a
    /// acao.
    pub fn registrar(&self, linha: &Linha) -> Result<(), Erro> {
        let mes = linha.quando.get(..7).ok_or(Erro::Interno)?;
        let mut texto = serde_json::to_string(linha).map_err(|_| Erro::Interno)?;
        texto.push('\n');
        let nao_grava = |e: std::io::Error| {
            // a causa vai para o log de quem opera; a resposta nao leva caminho nem texto do sistema
            eprintln!(
                "aviso: a trilha nao gravou em {}: {e}",
                self.pasta().display()
            );
            Erro::Interno
        };
        crate::disco::create_dir_all(self.pasta()).map_err(nao_grava)?;
        let _trava = Trava::obter(&self.raiz).map_err(Erro::from)?;
        let mut arquivo = crate::atomico::reservado()
            .create(true)
            .append(true)
            .open(self.pasta().join(format!("{mes}.jsonl")))
            .map_err(nao_grava)?;
        arquivo
            .write_all(texto.as_bytes())
            .and_then(|()| arquivo.sync_all())
            .map_err(nao_grava)
    }

    /// As linhas de um mes (`AAAA-MM`; sem ele, o mes de `agora`), da mais antiga para a mais nova. O mes e' o do
    /// `quando` das linhas, em UTC (o arquivo onde [`Trilha::registrar`] as pos). Linha que nao abre (arquivo mexido ou
    /// cortado) nao some: vem como `{"ilegivel": true, "linha": N}`.
    ///
    /// # Errors
    ///
    /// [`Erro::Entrada`] se o mes nao tem a forma `AAAA-MM`; [`Erro::Interno`] se o arquivo nao puder ser lido.
    pub fn ler(&self, mes: Option<&str>, agora: DateTime<Utc>) -> Result<Vec<Value>, Erro> {
        let mes = match mes {
            Some(m) => m.to_string(),
            None => agora.format("%Y-%m").to_string(),
        };
        let b = mes.as_bytes();
        let forma = b.len() == 7
            && b[4] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || c.is_ascii_digit());
        if !forma {
            return Err(Erro::Entrada("mes: use AAAA-MM".into()));
        }
        let caminho = self.pasta().join(format!("{mes}.jsonl"));
        let lido = crate::disco::texto_se_ha(&caminho).map_err(|_| Erro::Interno)?;
        let Some(texto) = lido else {
            return Ok(Vec::new());
        };
        Ok(texto
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| {
                serde_json::from_str::<Value>(l)
                    .unwrap_or_else(|_| serde_json::json!({"ilegivel": true, "linha": i + 1}))
            })
            .collect())
    }
}

/// Para a linha que nao barra nada (o desfecho de algo que ja' aconteceu, a recusa por perfil): se nao gravou, avisa no
/// stderr em vez de seguir calado, para quem cuida do servidor saber que o registro ficou incompleto.
pub fn avisar_se_nao_gravou<E>(gravou: Result<(), E>) {
    if gravou.is_err() {
        eprintln!("rustnf: nao foi possivel gravar no registro (trilha); confira a pasta de notas");
    }
}

/// O texto de uma linha para a tela: `quando perfil/face solicitante acao alvo resultado`.
#[must_use]
pub fn resumo(linha: &Value) -> String {
    if linha.get("ilegivel").and_then(Value::as_bool) == Some(true) {
        let n = linha.get("linha").and_then(Value::as_u64).unwrap_or(0);
        return format!(
            "linha {n} do arquivo ilegivel (corrompida ou cortada): confira o arquivo da trilha"
        );
    }
    let g = |k: &str| linha.get(k).and_then(Value::as_str).unwrap_or("");
    let quem = linha
        .get("solicitante")
        .and_then(|s| s.get("nome"))
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .map_or_else(String::new, |n| format!(" ({n}, declarado)"));
    format!(
        "{} {:<8} {}/{}{} {} {} {} {}",
        g("quando"),
        g("fase"),
        g("perfil"),
        g("face"),
        quem,
        g("acao"),
        g("alvo"),
        g("resultado"),
        g("codigo"),
    )
    .trim_end()
    .to_string()
}

/// O JSON de `rustnf trilha --json` e de `GET /trilha`.
#[must_use]
pub fn como_json(mes: &str, linhas: Vec<Value>) -> Value {
    json!({"mes": mes, "linhas": linhas})
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comuns::PastaTemporaria;

    fn agora() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-30T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn linha() -> Linha {
        Linha::pedido(
            agora(),
            Face::Mcp,
            "preparar",
            &Solicitante::declarado("agente de teste"),
            "emitir_nfse",
        )
    }

    #[test]
    fn cada_registro_e_uma_linha_so_acrescentada() {
        let p = PastaTemporaria::nova("trilha");
        let t = Trilha::abrir(p.caminho());
        let l = linha().com_alvo("a1b2").com_valor("150.00");
        t.registrar(&l).unwrap();
        t.registrar(&l.desfecho(agora(), Desfecho::Ok, None))
            .unwrap();
        let texto = std::fs::read_to_string(p.caminho().join("trilha/2026-11.jsonl")).unwrap();
        assert_eq!(texto.lines().count(), 2);
        let v = t.ler(None, agora()).unwrap();
        assert_eq!(v[0]["fase"], "pedido");
        assert_eq!(v[1]["fase"], "resultado");
        assert_eq!(v[1]["resultado"], "ok");
        assert_eq!(v[0]["solicitante"]["declarado"], true);
        assert_eq!(v[0]["perfil"], "preparar");
    }

    /// Linha cortada no meio (queda durante a gravacao, arquivo mexido) nao some calada da leitura: vem marcada.
    #[test]
    fn linha_corrompida_aparece_marcada() {
        let p = PastaTemporaria::nova("trilha-corrompida");
        let t = Trilha::abrir(p.caminho());
        t.registrar(&linha()).unwrap();
        let arquivo = p.caminho().join("trilha/2026-11.jsonl");
        let mut texto = std::fs::read_to_string(&arquivo).unwrap();
        texto.push_str("{\"quando\": \"2026-11\n");
        std::fs::write(&arquivo, texto).unwrap();
        let v = t.ler(None, agora()).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["ilegivel"], true);
        assert_eq!(v[1]["linha"], 2);
        assert!(resumo(&v[1]).contains("linha 2"), "{}", resumo(&v[1]));
    }

    #[test]
    fn solicitante_perde_controle_e_passa_de_80() {
        let s = Solicitante::declarado(&format!("a\nb{}", "x".repeat(200)));
        assert!(!s.nome.contains('\n'));
        assert_eq!(s.nome.chars().count(), 80);
    }

    #[test]
    fn mes_ruim_e_recusado_e_mes_sem_arquivo_e_vazio() {
        let p = PastaTemporaria::nova("trilha-mes");
        let t = Trilha::abrir(p.caminho());
        assert!(t.ler(Some("../x"), agora()).is_err());
        assert!(t.ler(Some("2026-1"), agora()).is_err());
        assert!(t.ler(Some("2026-10"), agora()).unwrap().is_empty());
    }

    #[test]
    fn pasta_que_nao_grava_recusa() {
        let p = PastaTemporaria::nova("trilha-falha");
        // um arquivo no lugar da pasta `trilha`: nao ha como gravar
        std::fs::write(p.caminho().join("trilha"), b"x").unwrap();
        assert!(Trilha::abrir(p.caminho()).registrar(&linha()).is_err());
    }

    #[test]
    fn resumo_mostra_o_declarado() {
        let v = serde_json::to_value(linha()).unwrap();
        assert!(resumo(&v).contains("agente de teste, declarado"));
    }

    #[test]
    fn linha_antiga_sem_transporte_ainda_le_e_a_nova_convive_no_mesmo_arquivo() {
        let antiga = r#"{"quando":"2026-11-30T12:00:00Z","fase":"pedido","face":"mcp","perfil":"preparar","solicitante":{"nome":"agente de teste","declarado":true},"acao":"emitir_nfse","alvo":"a1b2","valor":"150.00"}"#;
        let l: Linha = serde_json::from_str(antiga).unwrap();
        assert_eq!(l.transporte, None);
        assert_eq!(l.face, Face::Mcp);
        let p = PastaTemporaria::nova("trilha-antiga");
        std::fs::create_dir_all(p.caminho().join("trilha")).unwrap();
        std::fs::write(
            p.caminho().join("trilha/2026-11.jsonl"),
            format!(
                "{antiga}
"
            ),
        )
        .unwrap();
        let t = Trilha::abrir(p.caminho());
        t.registrar(&linha().com_transporte(Some("stdio"))).unwrap();
        let v = t.ler(None, agora()).unwrap();
        assert_eq!(v.len(), 2);
        assert!(v[0].get("transporte").is_none(), "{}", v[0]);
        assert_eq!(v[1]["transporte"], "stdio");
        // e a linha nova volta a ser uma `Linha`
        let nova: Linha = serde_json::from_value(v[1].clone()).unwrap();
        assert_eq!(nova.transporte.as_deref(), Some("stdio"));
    }

    #[test]
    fn sem_transporte_o_campo_nem_aparece_no_arquivo() {
        let texto = serde_json::to_string(&linha()).unwrap();
        assert!(!texto.contains("transporte"), "{texto}");
        let com = serde_json::to_string(&linha().com_transporte(Some("http"))).unwrap();
        assert!(com.contains(r#""transporte":"http""#), "{com}");
    }

    #[test]
    fn a_face_janela_convive_com_as_linhas_antigas_e_cada_uma_le_como_antes() {
        let p = PastaTemporaria::nova("trilha-janela");
        let t = Trilha::abrir(p.caminho());
        // uma linha da linha de comando, gravada antes de a janela existir
        t.registrar(&Linha::pedido(
            agora(),
            Face::Cli,
            "local",
            &Solicitante::declarado("maria"),
            "confirmar_aguardando",
        ))
        .unwrap();
        t.registrar(&Linha::pedido(
            agora(),
            Face::Janela,
            "local",
            &Solicitante::declarado("maria"),
            "confirmar_aguardando",
        ))
        .unwrap();
        let v = t.ler(None, agora()).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["face"], "cli");
        assert_eq!(v[1]["face"], "janela");
        let antiga: Linha = serde_json::from_value(v[0].clone()).unwrap();
        let da_janela: Linha = serde_json::from_value(v[1].clone()).unwrap();
        assert_eq!((antiga.face, da_janela.face), (Face::Cli, Face::Janela));
        assert_eq!(Face::Janela.texto(), "janela");
    }
}
