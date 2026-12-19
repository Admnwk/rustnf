// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos que o assistente (um agente de IA) preparou e esperam a confirmacao de uma pessoa: a linha da lista, a
//! situacao em palavras, a busca e os grupos (o que espera primeiro, depois o que ja foi decidido). Sem janela: a tela so'
//! desenha o que sai daqui.

use chrono::{DateTime, FixedOffset};
use rustnf_app::aguardando::{Aguardando, Estado};
use serde_json::Value;

use super::certificado::Gravidade;
use super::mascara::decimal_para_dinheiro;
use super::nfe_resultados::contagem;

/// A situacao de um pedido, nas palavras de quem usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SituacaoDoPedido {
    /// Espera a pessoa decidir.
    Aguardando,
    /// A pessoa confirmou e o envio esta em andamento.
    EmAndamento,
    /// Confirmado e executado.
    Confirmado,
    /// A pessoa recusou.
    Recusado,
    /// Passou da validade sem decisao.
    Expirado,
    /// Confirmado, mas o envio deu errado.
    Falhou,
}

impl SituacaoDoPedido {
    /// A situacao do estado guardado no pedido.
    #[must_use]
    pub fn de(estado: Estado) -> Self {
        match estado {
            Estado::Aguardando => Self::Aguardando,
            Estado::Executando => Self::EmAndamento,
            Estado::Confirmado => Self::Confirmado,
            Estado::Recusado => Self::Recusado,
            Estado::Expirado => Self::Expirado,
            Estado::Falhou => Self::Falhou,
        }
    }

    /// O selo da lista.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Aguardando => "Aguardando",
            Self::EmAndamento => "Em andamento",
            Self::Confirmado => "Confirmado",
            Self::Recusado => "Recusado",
            Self::Expirado => "Expirado",
            Self::Falhou => "Falhou",
        }
    }

    /// A cor do selo.
    #[must_use]
    pub fn gravidade(self) -> Gravidade {
        match self {
            Self::Aguardando | Self::EmAndamento => Gravidade::Aviso,
            Self::Confirmado => Gravidade::Ok,
            Self::Falhou => Gravidade::Erro,
            Self::Recusado | Self::Expirado => Gravidade::Neutro,
        }
    }

    /// Ainda depende de uma decisao ou de um envio que nao terminou.
    #[must_use]
    pub fn em_aberto(self) -> bool {
        matches!(self, Self::Aguardando | Self::EmAndamento)
    }
}

/// O que o pedido faz, em palavras.
#[must_use]
pub fn o_que_faz(acao: &str) -> &'static str {
    match acao {
        "emitir_nfse" => "Emitir NFS-e",
        "cancelar_nfse" => "Cancelar NFS-e",
        "registrar_evento" => "Registrar evento da NFS-e",
        "emitir_nfe" => "Emitir NF-e",
        "registrar_epec" => "Emitir NF-e em contingência (EPEC)",
        "cancelar_nfe" => "Cancelar NF-e",
        "corrigir_nfe" => "Carta de correção da NF-e",
        "inutilizar_nfe" => "Inutilizar numeração da NF-e",
        "retomar_pendentes_nfe" => "Retomar NF-e pendentes",
        "manifestar_recebida" => "Responder NF-e recebida",
        "emitir_nfce" => "Emitir NFC-e",
        "cancelar_nfce" => "Cancelar NFC-e",
        "retomar_pendentes_nfce" => "Retomar NFC-e pendentes",
        "baixar_recebida_com_ciencia" => "Dar ciência e baixar NF-e recebida",
        "comprovar_entrega_nfe" => "Comprovante de entrega da NF-e",
        "registrar_insucesso_nfe" => "Insucesso na entrega da NF-e",
        "cancelar_entrega_nfe" => "Cancelar evento de entrega da NF-e",
        _ => "Pedido do assistente",
    }
}

/// O pedido emite um documento novo (e nao cancela, corrige ou retoma)?
#[must_use]
pub fn emite_documento(acao: &str) -> bool {
    matches!(
        acao,
        "emitir_nfse" | "emitir_nfe" | "registrar_epec" | "emitir_nfce"
    )
}

/// O documento da acao, para as frases: `NFS-e`, `NF-e` ou `NFC-e`.
#[must_use]
pub fn documento_da_acao(acao: &str) -> &'static str {
    if acao.ends_with("nfse") || acao == "registrar_evento" {
        "NFS-e"
    } else if acao.ends_with("nfce") {
        "NFC-e"
    } else {
        "NF-e"
    }
}

/// O pedido e' em producao (vale de verdade)? O texto do ambiente e' o que a aplicacao guardou ao preparar.
#[must_use]
pub fn em_producao(a: &Aguardando) -> bool {
    a.ambiente.starts_with("producao:")
}

/// De onde veio o pedido, em palavras.
#[must_use]
pub fn por_onde(face: &str) -> &'static str {
    match face {
        "mcp" => "assistente de IA (MCP)",
        "http" => "API",
        "cli" => "linha de comando",
        "janela" => "janela",
        _ => "outro canal",
    }
}

/// O instante RFC 3339 como `dd/mm/aaaa hh:mm` no fuso dado; o que nao le, devolve como veio.
#[must_use]
pub fn horario(texto: &str, fuso: FixedOffset) -> String {
    formatar(texto, fuso, "%d/%m/%Y %H:%M")
}

/// O instante RFC 3339 como `dd/mm hh:mm` no fuso dado.
#[must_use]
pub fn horario_curto(texto: &str, fuso: FixedOffset) -> String {
    formatar(texto, fuso, "%d/%m %H:%M")
}

/// O instante RFC 3339 como `dd/mm hh:mm:ss` no fuso dado.
#[must_use]
pub fn horario_com_segundos(texto: &str, fuso: FixedOffset) -> String {
    formatar(texto, fuso, "%d/%m %H:%M:%S")
}

fn formatar(texto: &str, fuso: FixedOffset, forma: &str) -> String {
    DateTime::parse_from_rfc3339(texto).map_or_else(
        |_| texto.to_string(),
        |t| t.with_timezone(&fuso).format(forma).to_string(),
    )
}

/// O fuso da maquina agora (a hora local que a pessoa ve no relogio).
#[must_use]
pub fn fuso_local() -> FixedOffset {
    *chrono::Local::now().offset()
}

/// Texto de um campo do JSON, vazio se nao ha.
pub(super) fn texto<'a>(v: &'a Value, caminho: &[&str]) -> &'a str {
    caminho
        .iter()
        .try_fold(v, |acc, k| acc.get(k))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// O valor do pedido como a tela mostra (`R$ 1.234,56`); `None` quando o pedido nao tem valor (cancelamento...).
#[must_use]
pub fn valor_do_pedido(a: &Aguardando) -> Option<String> {
    let v = texto(&a.previa, &["valor_total"]);
    (!v.is_empty()).then(|| format!("R$ {}", decimal_para_dinheiro(v)))
}

/// Uma linha da lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDoPedido {
    /// O id do pedido.
    pub id: String,
    /// Quando foi pedido.
    pub pedido_em: String,
    /// O que ele faz.
    pub o_que: &'static str,
    /// O cliente (nome); nos pedidos sem cliente (cancelamento, retomada), o alvo em palavras.
    pub cliente: String,
    /// O documento do cliente, JA MASCARADO pela aplicacao; vazio se nao ha.
    pub documento: String,
    /// O valor, `R$ 1.234,56`; vazio se nao ha.
    pub valor: String,
    /// Quem pediu, como DECLARADO, e por onde: tudo numa frase (a busca le esta).
    pub quem: String,
    /// Por onde o pedido chegou.
    pub via: &'static str,
    /// O nome que o chamador DECLAROU (ninguem confere); `sem nome informado` se nao declarou.
    pub nome: String,
    /// Ate quando vale.
    pub vence: String,
    /// A situacao.
    pub situacao: SituacaoDoPedido,
    /// Vale de verdade (producao)?
    pub producao: bool,
    /// Quando decidiu, se decidiu (ordena os decididos).
    criado_em: String,
}

impl LinhaDoPedido {
    /// A linha do pedido guardado.
    #[must_use]
    pub fn de(a: &Aguardando, fuso: FixedOffset) -> Self {
        let cliente = &a.previa["cliente"];
        let nome = texto(cliente, &["nome"]);
        let alvo = if nome.is_empty() {
            alvo_em_palavras(a)
        } else {
            nome.to_string()
        };
        Self {
            id: a.id.clone(),
            pedido_em: horario_curto(&a.criado_em, fuso),
            o_que: o_que_faz(&a.acao),
            cliente: alvo,
            documento: texto(cliente, &["documento"]).to_string(),
            valor: valor_do_pedido(a).unwrap_or_default(),
            quem: quem_pediu(a),
            via: por_onde(&a.pediu.face),
            nome: if a.pediu.solicitante.is_empty() {
                "sem nome informado".into()
            } else {
                format!("{} (declarado)", a.pediu.solicitante)
            },
            vence: horario_curto(&a.valido_ate, fuso),
            situacao: SituacaoDoPedido::de(a.estado),
            producao: em_producao(a),
            criado_em: a.criado_em.clone(),
        }
    }

    /// O texto da busca: tudo o que a linha mostra, em minusculas.
    fn palheiro(&self) -> String {
        format!(
            "{} {} {} {} {} {} {}",
            self.o_que,
            self.cliente,
            self.documento,
            self.valor,
            self.quem,
            self.id,
            self.situacao.rotulo()
        )
        .to_lowercase()
    }
}

/// Em palavras, sobre o que e' um pedido sem cliente: a nota do cancelamento, a faixa da inutilizacao, a retomada.
fn alvo_em_palavras(a: &Aguardando) -> String {
    let p = &a.previa;
    let chave = texto(p, &["chave"]);
    if !chave.is_empty() {
        return format!("Nota {}", encurtar_chave(chave));
    }
    if a.acao == "inutilizar_nfe" {
        let n = |k: &str| match &p[k] {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => String::new(),
        };
        return format!("Números {} a {}", n("inicio"), n("fim"));
    }
    "Todas as pendentes".into()
}

/// A chave de acesso reduzida para a lista: os 6 primeiros e os 6 ultimos algarismos.
#[must_use]
pub fn encurtar_chave(chave: &str) -> String {
    let c: Vec<char> = chave.chars().collect();
    if c.len() <= 16 {
        return chave.to_string();
    }
    format!(
        "{}...{}",
        c[..6].iter().collect::<String>(),
        c[c.len() - 6..].iter().collect::<String>()
    )
}

/// Quem pediu: o nome DECLARADO pelo chamador (ninguem confere) e por onde veio.
#[must_use]
pub fn quem_pediu(a: &Aguardando) -> String {
    let via = por_onde(&a.pediu.face);
    if a.pediu.solicitante.is_empty() {
        format!("{via}, sem nome informado")
    } else {
        format!("{via}: {} (declarado)", a.pediu.solicitante)
    }
}

/// A lista de pedidos: os que esperam primeiro, depois os decididos, cada grupo do mais novo para o mais antigo.
#[derive(Debug, Clone, Default)]
pub struct ListaDePedidos {
    todos: Vec<LinhaDoPedido>,
    busca: String,
    visiveis: Vec<usize>,
}

impl ListaDePedidos {
    /// A lista com os pedidos lidos da pasta; a busca continua como estava.
    #[must_use]
    pub fn recarregada(&self, pedidos: &[Aguardando], fuso: FixedOffset) -> Self {
        let mut todos: Vec<LinhaDoPedido> =
            pedidos.iter().map(|a| LinhaDoPedido::de(a, fuso)).collect();
        // `sort_by` e' estavel: dentro de cada grupo vale a ordem do mais novo
        todos.sort_by(|a, b| {
            b.situacao
                .em_aberto()
                .cmp(&a.situacao.em_aberto())
                .then_with(|| b.criado_em.cmp(&a.criado_em))
        });
        let mut nova = Self {
            todos,
            busca: self.busca.clone(),
            visiveis: Vec::new(),
        };
        nova.refazer();
        nova
    }

    /// O texto da busca.
    pub fn definir_busca(&mut self, texto: &str) {
        self.busca = texto.trim().to_lowercase();
        self.refazer();
    }

    fn refazer(&mut self) {
        self.visiveis = self
            .todos
            .iter()
            .enumerate()
            .filter(|(_, l)| self.busca.is_empty() || l.palheiro().contains(&self.busca))
            .map(|(i, _)| i)
            .collect();
    }

    /// Quantas linhas aparecem.
    #[must_use]
    pub fn quantas(&self) -> usize {
        self.visiveis.len()
    }

    /// Quantos pedidos a pasta tem (com ou sem busca).
    #[must_use]
    pub fn total(&self) -> usize {
        self.todos.len()
    }

    /// A pasta nao tem pedido nenhum.
    #[must_use]
    pub fn vazia(&self) -> bool {
        self.todos.is_empty()
    }

    /// Ha pedidos, mas a busca nao acha nenhum.
    #[must_use]
    pub fn sem_resultado(&self) -> bool {
        !self.todos.is_empty() && self.visiveis.is_empty()
    }

    /// A linha `i` entre as que aparecem.
    #[must_use]
    pub fn linha(&self, i: usize) -> Option<&LinhaDoPedido> {
        self.visiveis.get(i).and_then(|k| self.todos.get(*k))
    }

    /// Quantos esperam a decisao da pessoa (o numero do selo do menu).
    #[must_use]
    pub fn aguardando(&self) -> usize {
        self.todos
            .iter()
            .filter(|l| l.situacao == SituacaoDoPedido::Aguardando)
            .count()
    }

    /// A linha do pedido `id`, se ele esta na lista.
    #[must_use]
    pub fn do_id(&self, id: &str) -> Option<&LinhaDoPedido> {
        self.todos.iter().find(|l| l.id == id)
    }

    /// "2 pedidos esperando a sua confirmacao" / "Nenhum pedido esperando"; o plural certo.
    #[must_use]
    pub fn resumo(&self) -> String {
        resumo_da_espera(self.aguardando())
    }

    /// "3 pedidos" / "1 pedido", o que a lista mostra ao lado da busca.
    #[must_use]
    pub fn contagem(&self) -> String {
        let n = self.quantas();
        if self.busca.is_empty() {
            contagem(n, "pedido", "pedidos")
        } else {
            format!("{} de {}", contagem(n, "pedido", "pedidos"), self.total())
        }
    }
}

/// A frase da espera: `2 pedidos do assistente esperando a sua confirmação`.
#[must_use]
pub fn resumo_da_espera(n: usize) -> String {
    match n {
        0 => "Nenhum pedido do assistente esperando a sua confirmação".into(),
        1 => "1 pedido do assistente esperando a sua confirmação".into(),
        n => format!("{n} pedidos do assistente esperando a sua confirmação"),
    }
}

#[cfg(test)]
pub(crate) mod testes;
