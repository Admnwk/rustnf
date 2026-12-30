// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos da NF-e que mudam o que a SEFAZ sabe: cancelar, corrigir (carta de correcao) e inutilizar numeros.
//! O formulario de cada um (com os limites da biblioteca), o desfecho como tipo da tela e o texto de cada desfecho em
//! portugues, com o que fazer. Nenhuma frase aqui leva caminho, senha, XML nem detalhe de rede.

use rustnf::nfe::sefaz::evento::{COND_USO, MAX_SEQ_CARTA};
use rustnf::nfe::sefaz::{Desfecho, DesfechoEvento, DesfechoInutilizacao};
use rustnf_app::erro::Erro;
use rustnf_app::nfe::{Anterior, AvisoDaPasta, Consultada, DuasNotas, Inutilizada, Registrado};
use rustnf_app::notas::nfe::Situacao;

use super::cancelamento::justificativa_normal;
use super::mascara::{frase, tentativa_que_nao_saiu, PEDIDO_EM_ABERTO};
use super::nfe_resultados::ConsultaNfe;

/// A justificativa (cancelamento e inutilizacao) tem de 15 a 255 caracteres (MOC 7.00; `texto_livre(.., 15, 255)` da
/// biblioteca, em `crates/rustnf/src/nfe/sefaz/evento/cancelamento.rs`).
pub const JUSTIFICATIVA_MIN: usize = 15;
/// Maior justificativa.
pub const JUSTIFICATIVA_MAX: usize = 255;
/// A carta de correcao tem de 15 a 1000 caracteres.
pub const CORRECAO_MIN: usize = 15;
/// Maior carta de correcao.
pub const CORRECAO_MAX: usize = 1000;
/// Quantos numeros cabem numa faixa de inutilizacao.
pub const FAIXA_MAXIMA: u64 = 10_000;
/// Quantas cartas a nota admite.
pub const CARTAS_MAXIMAS: u32 = MAX_SEQ_CARTA;

/// O texto legal que a biblioteca envia com a carta, para o "ver o texto oficial".
pub const TEXTO_OFICIAL_DA_CARTA: &str = COND_USO;

/// O que a carta de correcao NAO pode corrigir, em palavras simples (resume `COND_USO`, itens I, II e III).
pub const O_QUE_A_CARTA_NAO_CORRIGE: [&str; 3] = [
    "valores e impostos: base de cálculo, alíquota, diferença de preço, quantidade ou valor da operação;",
    "dados que mudem quem vende ou quem compra (troca do emitente ou do destinatário);",
    "a data de emissão ou de saída.",
];

/// Qual pedido o dialogo faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PedidoNfe {
    /// Cancelar a nota.
    Cancelar,
    /// Carta de correcao.
    Corrigir,
    /// Inutilizar uma faixa de numeros.
    Inutilizar,
    /// Comprovante de Entrega (110130).
    ComprovarEntrega,
    /// Insucesso na Entrega (110192).
    InsucessoEntrega,
    /// Cancelar o comprovante de entrega (110131).
    CancelarComprovante,
    /// Cancelar o insucesso na entrega (110193).
    CancelarInsucesso,
}

impl PedidoNfe {
    /// O titulo do dialogo.
    #[must_use]
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Cancelar => "Cancelar a NF-e",
            Self::Corrigir => "Carta de correção",
            Self::Inutilizar => "Inutilizar números",
            Self::ComprovarEntrega => "Comprovante de entrega",
            Self::InsucessoEntrega => "Entrega não realizada",
            Self::CancelarComprovante => "Cancelar o comprovante de entrega",
            Self::CancelarInsucesso => "Cancelar o registro de entrega não realizada",
        }
    }

    /// O texto do botao de enviar.
    #[must_use]
    pub fn enviar(self, producao: bool) -> &'static str {
        match (self, producao) {
            (Self::Cancelar, true) => "Cancelar a nota em produção",
            (Self::Cancelar, false) => "Cancelar a nota",
            (Self::Corrigir, true) => "Enviar a correção em produção",
            (Self::Corrigir, false) => "Enviar a correção",
            (Self::Inutilizar, true) => "Inutilizar em produção",
            (Self::Inutilizar, false) => "Inutilizar os números",
            (Self::ComprovarEntrega, true) => "Registrar a entrega em produção",
            (Self::ComprovarEntrega, false) => "Registrar a entrega",
            (Self::InsucessoEntrega, true) => "Registrar em produção",
            (Self::InsucessoEntrega, false) => "Registrar a entrega não realizada",
            (Self::CancelarComprovante | Self::CancelarInsucesso, true) => {
                "Cancelar o registro em produção"
            }
            (Self::CancelarComprovante | Self::CancelarInsucesso, false) => "Cancelar o registro",
        }
    }

    /// O texto do que esta acontecendo.
    #[must_use]
    pub fn enviando(self) -> &'static str {
        match self {
            Self::Cancelar => "Enviando o cancelamento à SEFAZ...",
            Self::Corrigir => "Enviando a carta de correção à SEFAZ...",
            Self::Inutilizar => "Enviando a inutilização à SEFAZ...",
            Self::ComprovarEntrega => "Enviando o comprovante de entrega à SEFAZ...",
            Self::InsucessoEntrega => "Enviando o registro de entrega não realizada à SEFAZ...",
            Self::CancelarComprovante | Self::CancelarInsucesso => {
                "Enviando o cancelamento do registro à SEFAZ..."
            }
        }
    }

    /// A frase de efeito, para quem nao e' contador.
    #[must_use]
    pub fn efeito(self) -> &'static str {
        match self {
            Self::Cancelar => "O cancelamento faz a nota deixar de valer perante a SEFAZ. Não tem volta.",
            Self::Corrigir => "A carta de correção fica registrada junto da nota. Ela corrige só o que a lei permite.",
            Self::Inutilizar => "Inutilizar é avisar a SEFAZ de que estes números foram pulados e não viraram nota. Use quando a numeração pulou (uma nota que deu erro antes de sair, por exemplo). Número já usado por uma nota não se inutiliza.",
            Self::ComprovarEntrega => "Registra na SEFAZ que a mercadoria foi entregue, para quem e quando. É facultativo.",
            Self::InsucessoEntrega => "Registra na SEFAZ que a entrega não aconteceu e por quê. É facultativo.",
            Self::CancelarComprovante => "Cancela o comprovante de entrega registrado. Depois dá para registrar outro. Enquanto ele valer, a nota não pode ser cancelada.",
            Self::CancelarInsucesso => "Cancela o registro de entrega não realizada. Depois dá para registrar outro. Enquanto ele valer, a nota não pode ser cancelada.",
        }
    }

    /// A marcacao que a producao exige antes de habilitar o botao.
    #[must_use]
    pub fn marcacao_de_producao(self) -> &'static str {
        match self {
            Self::Cancelar => "Entendo que o cancelamento tem efeito fiscal e não tem volta",
            Self::Corrigir => "Entendo que a carta fica registrada na nota, com efeito fiscal",
            Self::Inutilizar => "Entendo que a inutilização tem efeito fiscal e não tem volta",
            Self::ComprovarEntrega | Self::InsucessoEntrega => {
                "Entendo que o registro fica na SEFAZ junto da nota, com efeito fiscal"
            }
            Self::CancelarComprovante | Self::CancelarInsucesso => {
                "Entendo que o cancelamento do registro tem efeito fiscal"
            }
        }
    }

    /// O que falta marcar, para o botao desligado explicar.
    #[must_use]
    pub fn falta_marcar(self) -> &'static str {
        match self {
            Self::Cancelar => {
                "Em produção, marque que você entende o efeito fiscal do cancelamento."
            }
            Self::Corrigir => {
                "Em produção, marque que você entende que a carta fica registrada na nota."
            }
            Self::Inutilizar => {
                "Em produção, marque que você entende o efeito fiscal da inutilização."
            }
            Self::ComprovarEntrega | Self::InsucessoEntrega => {
                "Em produção, marque que você entende que o registro fica na SEFAZ."
            }
            Self::CancelarComprovante | Self::CancelarInsucesso => {
                "Em produção, marque que você entende o efeito fiscal do cancelamento do registro."
            }
        }
    }

    /// E' um evento de entrega (os quatro usam o [`FormularioDeEntrega`](super::nfe_entrega::FormularioDeEntrega)).
    #[must_use]
    pub fn de_entrega(self) -> bool {
        matches!(
            self,
            Self::ComprovarEntrega
                | Self::InsucessoEntrega
                | Self::CancelarComprovante
                | Self::CancelarInsucesso
        )
    }

    /// A mensagem de sucesso.
    #[must_use]
    pub fn registrado(self) -> &'static str {
        match self {
            Self::Cancelar => "A SEFAZ registrou o cancelamento: a nota deixou de valer.",
            Self::Corrigir => "A SEFAZ registrou a carta de correção.",
            Self::Inutilizar => "A SEFAZ inutilizou os números.",
            Self::ComprovarEntrega => {
                "A SEFAZ registrou o comprovante de entrega. Guarde a imagem."
            }
            Self::InsucessoEntrega => "A SEFAZ registrou a entrega não realizada. Guarde a imagem.",
            Self::CancelarComprovante => "A SEFAZ cancelou o comprovante de entrega.",
            Self::CancelarInsucesso => "A SEFAZ cancelou o registro de entrega não realizada.",
        }
    }

    /// O que a tela diz quando nem a consulta confirmou.
    #[must_use]
    pub fn sem_resposta(self) -> &'static str {
        match self {
            Self::Cancelar => "A SEFAZ não confirmou o cancelamento e a consulta da nota também não o achou. Ele pode ter sido registrado.",
            Self::Corrigir => "A SEFAZ não confirmou a carta e a consulta da nota também não a achou. Ela pode ter sido registrada.",
            Self::Inutilizar => "A SEFAZ não confirmou a inutilização. Ela pode ter sido registrada.",
            Self::ComprovarEntrega | Self::InsucessoEntrega => "A SEFAZ não confirmou o registro e a consulta também não o achou. Ele pode ter sido registrado.",
            Self::CancelarComprovante | Self::CancelarInsucesso => "A SEFAZ não confirmou o cancelamento do registro. Ele pode ter sido registrado.",
        }
    }
}

/// A justificativa como a biblioteca a conta: espacos repetidos e das pontas nao valem.
fn contar(texto: &str) -> usize {
    justificativa_normal(texto).chars().count()
}

fn erro_de_tamanho(
    texto: &str,
    min: usize,
    max: usize,
    o_que: &str,
    tocada: bool,
) -> Option<String> {
    let n = contar(texto);
    if n == 0 {
        return tocada
            .then(|| format!("Escreva {o_que}: ela fica registrada no documento fiscal."));
    }
    if n < min {
        return Some(format!(
            "Precisa de pelo menos {min} caracteres (faltam {}).",
            min - n
        ));
    }
    (n > max).then(|| format!("Passa de {max} caracteres (sobram {}).", n - max))
}

/// O cancelamento: a justificativa e, em producao, a marcacao do efeito fiscal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormularioDeCancelamentoNfe {
    /// A justificativa, como digitada.
    pub justificativa: String,
    /// Em producao: "Entendo que...".
    pub efeito_fiscal_entendido: bool,
}

impl FormularioDeCancelamentoNfe {
    /// `12 caracteres (de 15 a 255)`.
    #[must_use]
    pub fn contador(&self) -> String {
        format!(
            "{} caracteres (de {JUSTIFICATIVA_MIN} a {JUSTIFICATIVA_MAX})",
            contar(&self.justificativa)
        )
    }

    /// O erro da justificativa, embaixo do campo.
    #[must_use]
    pub fn erro(&self, tocada: bool) -> Option<String> {
        erro_de_tamanho(
            &self.justificativa,
            JUSTIFICATIVA_MIN,
            JUSTIFICATIVA_MAX,
            "a justificativa",
            tocada,
        )
    }

    /// A justificativa que vai no pedido.
    #[must_use]
    pub fn para_enviar(&self) -> String {
        justificativa_normal(&self.justificativa)
    }

    /// Por que o botao esta desligado, ou `None`.
    #[must_use]
    pub fn motivo_de_nao_enviar(&self, producao: bool) -> Option<String> {
        if let Some(e) = self.erro(true) {
            return Some(e);
        }
        (producao && !self.efeito_fiscal_entendido)
            .then(|| PedidoNfe::Cancelar.falta_marcar().to_string())
    }
}

/// A carta de correcao: o texto (15 a 1000), quantas cartas a nota ja tem e a marcacao de producao.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormularioDeCorrecao {
    /// O texto, como digitado.
    pub texto: String,
    /// Quantas cartas a nota ja tem.
    pub ja_feitas: u32,
    /// Em producao: "Entendo que...".
    pub efeito_fiscal_entendido: bool,
}

impl FormularioDeCorrecao {
    /// O formulario de uma nota que ja tem `ja_feitas` cartas.
    #[must_use]
    pub fn da_nota(ja_feitas: u32) -> Self {
        Self {
            ja_feitas,
            ..Self::default()
        }
    }

    /// Soube-se, com o formulario aberto, que a nota ja tem `cartas`. A conta so' sobe: a pasta que nao guardou a carta que a
    /// SEFAZ mostrou nao a apaga daqui.
    pub fn soube_de(&mut self, cartas: u32) {
        self.ja_feitas = self.ja_feitas.max(cartas);
    }

    /// `12 caracteres (de 15 a 1000)`.
    #[must_use]
    pub fn contador(&self) -> String {
        format!(
            "{} caracteres (de {CORRECAO_MIN} a {CORRECAO_MAX})",
            contar(&self.texto)
        )
    }

    /// A nota ja usou todas as cartas.
    #[must_use]
    pub fn esgotada(&self) -> bool {
        self.ja_feitas >= CARTAS_MAXIMAS
    }

    /// O que a tela diz de quantas cartas ha, e que a nova substitui as anteriores (`cancelamento.rs:16`).
    #[must_use]
    pub fn aviso_das_cartas(&self) -> String {
        if self.ja_feitas == 0 {
            format!("Esta será a 1ª carta (a nota admite até {CARTAS_MAXIMAS}).")
        } else {
            format!(
                "Esta nota já tem {} (admite até {CARTAS_MAXIMAS}). A nova SUBSTITUI as anteriores: o texto tem de trazer TODAS as correções que ainda valem, as antigas e a nova.",
                super::nfe_resultados::contagem(
                    self.ja_feitas as usize,
                    "carta de correção",
                    "cartas de correção"
                )
            )
        }
    }

    /// O erro do texto, embaixo do campo.
    #[must_use]
    pub fn erro(&self, tocada: bool) -> Option<String> {
        erro_de_tamanho(
            &self.texto,
            CORRECAO_MIN,
            CORRECAO_MAX,
            "a correção",
            tocada,
        )
    }

    /// O texto que vai no pedido.
    #[must_use]
    pub fn para_enviar(&self) -> String {
        justificativa_normal(&self.texto)
    }

    /// Por que o botao esta desligado, ou `None`.
    #[must_use]
    pub fn motivo_de_nao_enviar(&self, producao: bool) -> Option<String> {
        if self.esgotada() {
            return Some(format!(
                "A nota já tem as {CARTAS_MAXIMAS} cartas de correção que a SEFAZ admite."
            ));
        }
        if let Some(e) = self.erro(true) {
            return Some(e);
        }
        (producao && !self.efeito_fiscal_entendido)
            .then(|| PedidoNfe::Corrigir.falta_marcar().to_string())
    }
}

/// Por que nao se pede a inutilizacao na UF da configuracao (AC, BA e SP); `None` = a SEFAZ dela ainda a recebe.
#[must_use]
pub fn uf_sem_inutilizacao(
    uf: &str,
    ambiente: rustnf::nfe::vigencias::Ambiente,
    hoje: chrono::NaiveDate,
) -> Option<String> {
    use rustnf::nfe::sefaz::inutilizacao::{disponivel, eliminada_em};
    // CALADO-OK: sem UF valida, quem recusa e explica e' o envio
    if disponivel(uf, ambiente, hoje).unwrap_or(true) {
        return None;
    }
    let desde = eliminada_em(uf, ambiente)?.format("%d/%m/%Y");
    Some(format!(
        "A SEFAZ de {uf} não recebe mais o pedido de inutilização desde {desde} (Ajuste SINIEF 40/2026). Não há nada a enviar: o número pulado fica como está, e a numeração segue do seguinte. Dúvida na escrituração? Fale com o contador."
    ))
}

/// A faixa que se pede para inutilizar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormularioDeInutilizacao {
    /// A serie (vazio = a da configuracao).
    pub serie: String,
    /// O primeiro numero.
    pub inicio: String,
    /// O ultimo numero (vazio = so' o primeiro).
    pub fim: String,
    /// A justificativa.
    pub justificativa: String,
    /// Em producao: "Entendo que...".
    pub efeito_fiscal_entendido: bool,
}

/// A faixa pedida, ja conferida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faixa {
    /// A serie digitada, ou `None` para a da configuracao.
    pub serie: Option<String>,
    /// O primeiro numero.
    pub inicio: u64,
    /// O ultimo numero.
    pub fim: u64,
}

impl Faixa {
    /// A faixa escrita de um jeito so', para saber se dois pedidos sao o mesmo. `serie_padrao`: a da configuracao.
    #[must_use]
    pub fn identidade(&self, serie_padrao: &str) -> String {
        let serie = self.serie.as_deref().unwrap_or(serie_padrao).trim();
        format!(
            "{}/{}-{}",
            serie.trim_start_matches('0'),
            self.inicio,
            self.fim
        )
    }
}

impl FormularioDeInutilizacao {
    /// A faixa digitada, ou o motivo de nao servir.
    ///
    /// # Errors
    ///
    /// A frase que diz o que corrigir.
    pub fn faixa(&self) -> Result<Faixa, String> {
        let numero = |t: &str, o_que: &str| {
            t.trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n >= 1 && t.trim().chars().all(|c| c.is_ascii_digit()))
                .ok_or_else(|| format!("Digite {o_que} (só números, a partir de 1)."))
        };
        let inicio = numero(&self.inicio, "o primeiro número a inutilizar")?;
        let fim = if self.fim.trim().is_empty() {
            inicio
        } else {
            numero(&self.fim, "o último número a inutilizar")?
        };
        if fim < inicio {
            return Err("O último número não pode ser menor que o primeiro.".into());
        }
        if fim - inicio + 1 > FAIXA_MAXIMA {
            return Err(format!(
                "Uma inutilização cobre no máximo {FAIXA_MAXIMA} números de uma vez."
            ));
        }
        let serie = self.serie.trim();
        if !serie.is_empty() && !(serie.len() <= 3 && serie.chars().all(|c| c.is_ascii_digit())) {
            return Err("A série vai de 0 a 999.".into());
        }
        Ok(Faixa {
            serie: (!serie.is_empty()).then(|| serie.to_string()),
            inicio,
            fim,
        })
    }

    /// `12 caracteres (de 15 a 255)`.
    #[must_use]
    pub fn contador(&self) -> String {
        format!(
            "{} caracteres (de {JUSTIFICATIVA_MIN} a {JUSTIFICATIVA_MAX})",
            contar(&self.justificativa)
        )
    }

    /// O erro da justificativa.
    #[must_use]
    pub fn erro_da_justificativa(&self, tocada: bool) -> Option<String> {
        erro_de_tamanho(
            &self.justificativa,
            JUSTIFICATIVA_MIN,
            JUSTIFICATIVA_MAX,
            "a justificativa",
            tocada,
        )
    }

    /// A justificativa que vai no pedido.
    #[must_use]
    pub fn para_enviar(&self) -> String {
        justificativa_normal(&self.justificativa)
    }

    /// O erro da faixa so' depois de digitar algo.
    #[must_use]
    pub fn erro_da_faixa(&self) -> Option<String> {
        if self.inicio.trim().is_empty() && self.fim.trim().is_empty() {
            return None;
        }
        self.faixa().err()
    }

    /// Por que o botao esta desligado, ou `None`.
    #[must_use]
    pub fn motivo_de_nao_enviar(&self, producao: bool) -> Option<String> {
        if let Err(e) = self.faixa() {
            return Some(e);
        }
        if let Some(e) = self.erro_da_justificativa(true) {
            return Some(e);
        }
        (producao && !self.efeito_fiscal_entendido)
            .then(|| PedidoNfe::Inutilizar.falta_marcar().to_string())
    }
}

/// A consulta mostrou um evento que a pasta nao gravou.
pub(super) const EVENTO_SEM_PASTA: &str = "A SEFAZ tem um registro desta nota que a pasta de notas não guardou, porque ele não se leu ou porque ela não aceita gravação: verifique a pasta e confira de novo.";

/// O fim da frase do servico parado: a SEFAZ respondeu, e o pedido nao foi registrado.
pub(crate) const SERVICO_PARADO: &str = "o serviço da SEFAZ está parado. Tente de novo mais tarde.";

/// Por que a pasta nao gravou o que a SEFAZ registrou.
pub(super) fn motivo_da_pasta(a: &AvisoDaPasta) -> String {
    format!("Motivo: {}.", a.motivo.trim_end_matches('.'))
}

/// A SEFAZ respondeu que o cancelamento nao existe: o pedido que ficou sem resposta esta decidido.
const NAO_ESTA_REGISTRADO: &str = "O cancelamento não está registrado.";

/// O que se diz do pedido diferente deste, enviado antes, que segue sem resposta.
pub(super) const OUTRO_EM_ABERTO: &str =
    "Outro pedido, enviado antes deste, continua sem resposta e pode ter sido registrado: confira na SEFAZ.";

/// A recusa por duplicidade (573) que mostra o registro de antes: ele nao esta mais sem resposta. A que so' diz o limite das
/// cartas nao o mostra.
fn ja_estava(codigo: &str, descricao: &str, orientacao: &str) -> bool {
    codigo == "573" && (descricao.contains("já estava") || orientacao.contains("já estava"))
}

/// Os pedidos que sairam e ficaram sem resposta, por nota. Moram fora da fase do dialogo: voltar ao formulario, ou fechar e
/// abrir a mesma nota, nao os apaga, e a resposta de um nao decide o outro (outra faixa de inutilizacao, outra resposta a'
/// nota recebida).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PedidosEmAberto {
    /// A nota (e a operacao) do dialogo aberto.
    nota: String,
    /// A nota e o pedido.
    abertos: Vec<(String, String)>,
}

impl PedidosEmAberto {
    /// O dialogo abriu para `nota`: as perguntas abaixo passam a ser sobre ela.
    pub fn abrir(&mut self, nota: String) {
        self.nota = nota;
    }

    /// Ha algum pedido desta nota sem resposta.
    #[must_use]
    pub fn algum(&self) -> bool {
        self.abertos.iter().any(|(n, _)| *n == self.nota)
    }

    /// `pedido`, desta nota, esta sem resposta.
    #[must_use]
    pub fn tem(&self, pedido: &str) -> bool {
        self.abertos
            .iter()
            .any(|(n, p)| *n == self.nota && p == pedido)
    }

    /// `pedido` ficou sem resposta.
    pub fn anotar(&mut self, pedido: &str) {
        if !self.tem(pedido) {
            self.abertos.push((self.nota.clone(), pedido.into()));
        }
    }

    /// `pedido` teve resposta.
    pub fn resolver(&mut self, pedido: &str) {
        let nota = &self.nota;
        self.abertos.retain(|(n, p)| n != nota || p != pedido);
    }

    /// Nada mais desta nota esta em aberto.
    pub fn limpar(&mut self) {
        let nota = &self.nota;
        self.abertos.retain(|(n, _)| n != nota);
    }

    /// O desfecho de `pedido`, ja com o que se sabe dos de antes. `enviado`: foi um envio; senao, a conferencia dele.
    pub fn depois_de(&mut self, pedido: &str, enviado: bool, d: DesfechoNfe) -> DesfechoNfe {
        let aberto = self.algum();
        let (decide, talvez) = (d.decide(), d.talvez_registrado());
        let d = if enviado || matches!(d, DesfechoNfe::Recusado { .. }) {
            d.com_o_de_antes(aberto)
        } else if aberto {
            d
        } else {
            d.conferido_sem_pedido_em_aberto()
        };
        if decide {
            self.resolver(pedido);
            if self.algum() {
                return d.com_outro_em_aberto();
            }
        } else if enviado && talvez {
            self.anotar(pedido);
        }
        d
    }
}

/// Como o pedido terminou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoNfe {
    /// A SEFAZ registrou.
    Registrado {
        /// O protocolo do evento.
        protocolo: String,
        /// A SEFAZ achou o evento ja registrado (resposta que se perdeu).
        recuperado: bool,
        /// Aviso a mais (fora do prazo, nota fora da pasta...).
        aviso: Option<String>,
    },
    /// A SEFAZ recusou.
    Rejeitado {
        /// O codigo da rejeicao.
        codigo: String,
        /// A descricao da SEFAZ, em destaque.
        descricao: String,
        /// O que fazer.
        orientacao: String,
    },
    /// A SEFAZ confirmou que o pedido NAO foi registrado: nada mudou e e' seguro pedir de novo.
    NaoRegistrado,
    /// Sem resposta: o pedido PODE ter sido registrado.
    SemResposta {
        /// A frase.
        texto: String,
    },
    /// Nada saiu: regra da biblioteca, certificado, senha ou configuracao.
    Recusado {
        /// A frase.
        texto: String,
    },
}

/// Ate' que carta de correcao a SEFAZ ja tem, pelo resultado de um pedido de carta sem sequencia escolhida: a que saiu agora, ou
/// a que ela ja tinha. Vale tambem quando a pasta nao a guardou. Zero se nao ha nenhuma.
#[must_use]
pub fn ate_que_carta(r: &Registrado) -> u32 {
    // a sequencia do pedido esta usada: por ele, ou por outra carta (a SEFAZ disse 573, mesmo que a consulta nao tenha respondido)
    let usada = matches!(r.resultado.desfecho, DesfechoEvento::Registrado { .. })
        || r.resultado.ja_registrado
        || r.anterior.is_some();
    if usada {
        r.resultado.seq
    } else {
        // o pedido so' vai com esta sequencia porque a pasta, ou a recusa da SEFAZ, disse que as anteriores estao usadas
        r.resultado.seq.saturating_sub(1)
    }
}

/// O que fazer com a venda que tem duas notas, com as palavras da janela.
#[must_use]
pub fn texto_das_duas_notas(d: DuasNotas) -> &'static str {
    match d {
        DuasNotas::OriginalPodeValer => "A outra NF-e desta venda, que esta substituía, pode valer na SEFAZ: se a venda foi desfeita, confira-a na lista e cancele-a também.",
        DuasNotas::CanceleAOriginal => "A outra NF-e desta venda, que esta substituiu, também saiu autorizada: cancele-a na lista.",
        DuasNotas::ConfiraAOriginal => "A outra NF-e desta venda, que esta substituiu, pode valer também, e a pasta de notas não a leu agora: confira-a na lista e, se ela estiver autorizada, cancele-a.",
        DuasNotas::CanceleEsta => "A mesma venda também saiu em outra NF-e, por EPEC. Cancele esta.",
        DuasNotas::EspereOEpec => "A mesma venda também está num EPEC ainda sem resposta, ou cuja nota a SEFAZ recusou. Use Retomar (ou corrija a recusada), e só cancele esta depois que a outra estiver resolvida. Se o número da outra estiver inutilizado, não cancele esta e fale com o contador.",
        DuasNotas::RetomeEstaAntes => "A NF-e que esta substituiu também está autorizada, e esta, que a SEFAZ já recusou uma vez, ainda não. Use Retomar, e só cancele a outra depois que esta for autorizada.",
        DuasNotas::SoAOriginalVale => "A NF-e que esta substituiu está autorizada, e esta não será, com o número inutilizado. Não cancele a outra e fale com o seu contador.",
        DuasNotas::CorrijaEstaAntes => "A NF-e que esta substituiu também está autorizada, e a SEFAZ recusou esta. Corrija esta, com a mesma chave, e só cancele a outra depois que esta for autorizada.",
    }
}

impl DesfechoNfe {
    /// A conferencia achou a nota autorizada, sem o cancelamento. Com o EPEC da venda ainda sem resposta, esta pode ser a unica
    /// nota dela: nao se manda pedir de novo.
    #[must_use]
    pub fn cancelamento_nao_registrado(aviso: Option<DuasNotas>) -> Self {
        match aviso {
            Some(d @ DuasNotas::EspereOEpec) => Self::Recusado {
                texto: format!("{NAO_ESTA_REGISTRADO} {}", texto_das_duas_notas(d)),
            },
            _ => Self::NaoRegistrado,
        }
    }

    /// O desfecho da conferencia do cancelamento.
    #[must_use]
    pub fn da_conferencia(r: Result<Consultada, Erro>) -> Self {
        match r {
            // sem situacao = a nota nao esta na pasta: vale o que a SEFAZ respondeu
            Ok(c)
                if c.situacao == Some(Situacao::Cancelada)
                    || c.situacao.is_none()
                        && matches!(c.resultado.desfecho, Desfecho::Cancelada { .. }) =>
            {
                Self::Registrado {
                protocolo: String::new(),
                recuperado: true,
                aviso: match (c.evento_sem_pasta, c.aviso.map(texto_das_duas_notas)) {
                    (false, duas) => duas.map(str::to_string),
                    (true, None) => Some(EVENTO_SEM_PASTA.into()),
                    (true, Some(d)) => Some(format!("{EVENTO_SEM_PASTA} {d}")),
                },
            }
            }
            // a resposta nao foi para a pasta: a situacao de la' nao diz se o cancelamento esta registrado
            Ok(c) if c.em_outra_janela => Self::SemResposta {
                texto: "Esta nota está sendo enviada ou corrigida em outra janela. Confira de novo em instantes.".into(),
            },
            // so' a SEFAZ diz que o cancelamento nao existe: a pasta segue autorizada tambem quando ela nao responde
            Ok(c)
                if matches!(c.situacao, Some(Situacao::Autorizada) | None)
                    && matches!(c.resultado.desfecho, Desfecho::Autorizada { .. }) =>
            {
                match Self::cancelamento_nao_registrado(c.aviso) {
                    // pedir de novo sem a pasta saber do que a SEFAZ tem (uma entrega valendo) so' traria outra recusa
                    Self::NaoRegistrado if c.evento_sem_pasta => Self::Recusado {
                        texto: format!("{NAO_ESTA_REGISTRADO} {EVENTO_SEM_PASTA}"),
                    },
                    Self::Recusado { texto } if c.evento_sem_pasta => Self::Recusado {
                        texto: format!("{texto} {EVENTO_SEM_PASTA}"),
                    },
                    d => d,
                }
            }
            // ela respondeu, e recusou a consulta (656, por exemplo): repetir logo piora
            Ok(Consultada {
                resultado:
                    rustnf::nfe::sefaz::Resultado {
                        desfecho: Desfecho::ConsultaRecusada { cstat, motivo },
                        ..
                    },
                ..
            }) => Self::SemResposta {
                texto: format!(
                    "{} (código {cstat}) A SEFAZ não aceitou a consulta, então não se sabe se o cancelamento está registrado. Espere uma hora antes de conferir de novo.",
                    frase(&motivo)
                ),
            },
            // respondeu outra coisa (servico parado, em processamento): nada disso fala do cancelamento
            Ok(c) if c.resultado.desfecho != Desfecho::SemResposta => Self::SemResposta {
                texto: format!(
                    "{}. Por essa resposta não se sabe se o cancelamento está registrado. Confira de novo daqui a pouco.",
                    ConsultaNfe::do_resultado(Ok(c)).titulo
                ),
            },
            Ok(_) | Err(Erro::Rede(_)) => Self::SemResposta {
                texto: "A SEFAZ não respondeu à conferência. Tente de novo daqui a pouco.".into(),
            },
            Err(e) => Self::conferencia_nao_feita(&e.mensagem()),
        }
    }

    /// A conferencia que nao chegou a ser feita (o certificado que nao abre, a nota do outro ambiente) nao diz se o pedido de
    /// antes foi registrado: ele segue em aberto.
    #[must_use]
    pub fn conferencia_nao_feita(motivo: &str) -> Self {
        Self::SemResposta {
            texto: tentativa_que_nao_saiu(motivo),
        }
    }

    /// O pedido ficou registrado.
    #[must_use]
    pub fn registrado(&self) -> bool {
        matches!(self, Self::Registrado { .. })
    }

    /// O pedido saiu e pode estar registrado: ficou sem resposta, e nao foi a SEFAZ parada que o disse.
    #[must_use]
    pub fn talvez_registrado(&self) -> bool {
        match self {
            Self::SemResposta { texto } => {
                texto.contains(PEDIDO_EM_ABERTO) || !texto.ends_with(SERVICO_PARADO)
            }
            Self::Rejeitado { orientacao, .. } => orientacao.contains(PEDIDO_EM_ABERTO),
            _ => false,
        }
    }

    /// O desfecho de um pedido que nao chegou a sair, quando outro ficou sem resposta antes (`em_aberto`): a recusa e' do
    /// pedido de agora, e o de antes pode estar registrado.
    #[must_use]
    pub fn com_o_de_antes(self, em_aberto: bool) -> Self {
        match self {
            Self::Recusado { texto } if em_aberto && !texto.starts_with(NAO_ESTA_REGISTRADO) => {
                Self::conferencia_nao_feita(&texto)
            }
            // a recusa pode ser do lote inteiro (o 656, por exemplo) ou vir porque o de antes ja vale: ela nao diz que ele nao entrou
            Self::Rejeitado {
                codigo,
                descricao,
                orientacao,
            } if em_aberto
                && !orientacao.contains(PEDIDO_EM_ABERTO)
                && !ja_estava(&codigo, &descricao, &orientacao) =>
            {
                // a orientacao de sempre ("nada foi registrado, peca de novo") nao vale com o de antes sem resposta; a do limite
                // de cartas (573) vale
                let antes = if codigo == "573" {
                    orientacao.as_str()
                } else {
                    "Esta recusa é só do envio de agora."
                };
                Self::Rejeitado {
                    orientacao: format!(
                        "{antes} {PEDIDO_EM_ABERTO} Confira se ele valeu antes de pedir de novo."
                    ),
                    codigo,
                    descricao,
                }
            }
            // "o servico esta parado, nada foi registrado" vale para a tentativa de agora
            Self::SemResposta { texto } if em_aberto && !texto.contains(PEDIDO_EM_ABERTO) => {
                Self::SemResposta {
                    texto: format!("{texto} {PEDIDO_EM_ABERTO}"),
                }
            }
            d => d,
        }
    }

    /// A SEFAZ disse o que houve com ESTE pedido: registrou, nao registrou, ou ja o tinha (573).
    #[must_use]
    pub fn decide(&self) -> bool {
        match self {
            Self::Registrado { .. } | Self::NaoRegistrado => true,
            Self::Rejeitado {
                codigo,
                descricao,
                orientacao,
            } => ja_estava(codigo, descricao, orientacao),
            // a SEFAZ respondeu, e a tela recusa pedir de novo por outro motivo (o EPEC da venda, o evento fora da pasta)
            Self::Recusado { texto } => texto.starts_with(NAO_ESTA_REGISTRADO),
            _ => false,
        }
    }

    /// Este pedido se decidiu, e outro, diferente e enviado antes, segue sem resposta.
    #[must_use]
    pub(super) fn com_outro_em_aberto(self) -> Self {
        let junto = |t: String| format!("{t} {OUTRO_EM_ABERTO}").trim_start().to_string();
        match self {
            Self::Registrado {
                protocolo,
                recuperado,
                aviso,
            } => Self::Registrado {
                protocolo,
                recuperado,
                aviso: Some(aviso.map_or_else(|| OUTRO_EM_ABERTO.to_string(), junto)),
            },
            Self::Rejeitado {
                codigo,
                descricao,
                orientacao,
            } => Self::Rejeitado {
                // "nada foi registrado, a nota continua como estava" nao vale com outro sem resposta
                orientacao: junto(if codigo == "573" {
                    orientacao
                } else {
                    "Esta recusa é só do envio de agora.".into()
                }),
                codigo,
                descricao,
            },
            Self::NaoRegistrado => Self::SemResposta {
                texto: junto("A SEFAZ confirma que este pedido não foi registrado.".into()),
            },
            d => d,
        }
    }

    /// O desfecho da conferencia feita quando a SEFAZ parada ja tinha dito que nada foi registrado: a que nao saiu ou nao
    /// decidiu nao inventa um pedido em aberto, nem para a tentativa seguinte.
    #[must_use]
    pub fn conferido_sem_pedido_em_aberto(self) -> Self {
        match self {
            Self::SemResposta { texto } if texto.ends_with(PEDIDO_EM_ABERTO) => Self::Recusado {
                texto: texto.replace(PEDIDO_EM_ABERTO, "").trim_end().into(),
            },
            Self::SemResposta { texto } => Self::SemResposta {
                texto: format!(
                    "{texto} Antes, a própria SEFAZ disse que nada foi registrado: {SERVICO_PARADO}"
                ),
            },
            d => d,
        }
    }

    /// So' se sai deste desfecho conferindo, tentando de novo ou fechando.
    #[must_use]
    pub fn deixa_em_aberto(&self) -> bool {
        matches!(self, Self::SemResposta { .. } | Self::NaoRegistrado)
    }

    /// A SEFAZ recusou o cancelamento por prazo (501).
    #[must_use]
    pub fn recusado_por_prazo(&self) -> bool {
        matches!(self, Self::Rejeitado { codigo, .. } if codigo == "501")
    }

    /// O desfecho do que `cancelar` ou `corrigir` devolveu.
    #[must_use]
    pub fn do_evento(r: Result<Registrado, Erro>, pedido: PedidoNfe) -> Self {
        let r = match r {
            Ok(r) => r,
            Err(e) => return Self::do_erro(&e),
        };
        if let Some(d) = r
            .anterior
            .as_ref()
            .and_then(|a| Self::do_anterior(pedido, a))
        {
            return d;
        }
        let sem_pasta = (!r.guardado && r.situacao.is_none())
            .then(|| "A nota não está na pasta de notas: o evento ficou só na SEFAZ.".to_string());
        match &r.resultado.desfecho {
            DesfechoEvento::Registrado {
                protocolo,
                fora_do_prazo,
                ..
            } => Self::Registrado {
                protocolo: protocolo.clone(),
                recuperado: r.resultado.recuperado,
                // os dois avisos podem valer juntos: o fora do prazo nao esconde a pasta que nao foi atualizada (antes
                // escondia, e quem via so' o 155 pedia de novo)
                aviso: {
                    let prazo = fora_do_prazo
                        .then_some("A SEFAZ aceitou o cancelamento fora do prazo normal (código 155).");
                    let pasta = if let Some(d) = r.duas_notas {
                        Some(texto_das_duas_notas(d).to_string())
                    } else if let Some(a) = &r.aviso {
                        Some(format!(
                            "A SEFAZ registrou o evento, mas a pasta de notas não pôde ser atualizada: não peça de novo. A nota na lista ainda mostra a situação de antes; consulte-a na SEFAZ para a lista acertar. {}",
                            motivo_da_pasta(a)
                        ))
                    } else {
                        sem_pasta
                    };
                    let escondida = match &r.anterior {
                        Some(Anterior::Escondido { sequencia }) => Some(format!(
                            "A SEFAZ já tinha a {sequencia}ª carta desta nota, que a consulta não mostra. Vale esta, que a substitui: confira se o texto leva todas as correções.",
                        )),
                        _ => None,
                    };
                    let avisos: Vec<String> = [prazo.map(str::to_string), pasta, escondida]
                        .into_iter()
                        .flatten()
                        .collect();
                    (!avisos.is_empty()).then(|| avisos.join(" "))
                },
            },
            DesfechoEvento::SemVinculo { motivo, .. } => Self::Rejeitado {
                codigo: "136".into(),
                descricao: frase(motivo),
                orientacao: "A SEFAZ guardou o pedido, mas a nota não existia lá no momento: a nota não foi alterada. Confira a nota na SEFAZ e peça de novo.".into(),
            },
            DesfechoEvento::PrazoVencido { cstat, motivo } => Self::Rejeitado {
                codigo: cstat.clone(),
                descricao: frase(motivo),
                orientacao: TEXTO_DO_PRAZO.into(),
            },
            DesfechoEvento::Rejeitado { cstat, motivo } => Self::Rejeitado {
                codigo: cstat.clone(),
                descricao: frase(motivo),
                orientacao: "Nada foi registrado e a nota continua como estava. Corrija o que a SEFAZ aponta e peça de novo.".into(),
            },
            DesfechoEvento::EpecBloqueado { motivo, .. } => Self::Rejeitado {
                codigo: "142".into(),
                descricao: frase(motivo),
                orientacao: "Nada foi registrado.".into(),
            },
            DesfechoEvento::NaoRegistrado => Self::NaoRegistrado,
            DesfechoEvento::Indisponivel { motivo, .. } => Self::SemResposta {
                texto: format!(
                    "{} Nada foi registrado: {SERVICO_PARADO}",
                    frase(motivo)
                ),
            },
            _ => Self::SemResposta {
                texto: pedido.sem_resposta().into(),
            },
        }
    }

    /// A SEFAZ ja tinha um registro na sequencia deste pedido, e o de agora nao foi registrado (ou nao se sabe). `None` para a
    /// carta que saiu assim mesmo.
    fn do_anterior(pedido: PedidoNfe, a: &Anterior) -> Option<Self> {
        let carta = pedido == PedidoNfe::Corrigir;
        let pasta = |guardado: bool| {
            if guardado {
                "O que a SEFAZ tem agora está na pasta de notas."
            } else {
                "A pasta de notas não guardou tudo o que a SEFAZ tem, porque algum registro não se leu ou porque ela não aceita gravação: consulte a nota antes de pedir de novo."
            }
        };
        match a {
            Anterior::Mostrado {
                sequencia,
                texto,
                guardado,
                cancelado,
            } => {
                let descricao = match (carta, texto) {
                    (true, Some(t)) => format!(
                        "A {sequencia}ª carta desta nota já estava registrada, de um envio anterior: \"{t}\""
                    ),
                    (true, None) => format!(
                        "A {sequencia}ª carta desta nota já estava registrada, de um envio anterior."
                    ),
                    _ => "Este registro já estava na SEFAZ, de um envio anterior.".into(),
                };
                let fazer = match pedido {
                    PedidoNfe::Corrigir => "A carta nova substitui a anterior: volte ao formulário, junte no texto todas as correções que ainda valem e envie de novo.",
                    PedidoNfe::CancelarComprovante | PedidoNfe::CancelarInsucesso => "O cancelamento anterior vale: não há o que pedir de novo.",
                    _ if *cancelado => "O anterior já foi cancelado: volte ao formulário e envie de novo.",
                    _ => "O anterior vale. Para registrar outro, cancele-o antes.",
                };
                Some(Self::Rejeitado {
                    codigo: "573".into(),
                    descricao,
                    orientacao: format!(
                        "O pedido de agora não foi registrado. {} {fazer}",
                        pasta(*guardado)
                    ),
                })
            }
            Anterior::SemConteudo { guardado, .. } => Some(Self::SemResposta {
                texto: format!(
                    "A SEFAZ tem um registro igual a este, e a consulta não mostra o conteúdo: ele pode ser o pedido de agora. {}",
                    pasta(*guardado)
                ),
            }),
            Anterior::Limite { sequencia } => Some(Self::Rejeitado {
                codigo: "573".into(),
                descricao: format!(
                    "A SEFAZ diz que esta nota já tem cartas até a {sequencia}ª, e a consulta não as mostra."
                ),
                orientacao: if *sequencia >= CARTAS_MAXIMAS {
                    format!("A carta de agora não foi registrada: a nota admite até {CARTAS_MAXIMAS}. Fale com o seu contador sobre como corrigir a operação.")
                } else {
                    format!(
                        "A carta de agora não foi registrada. Não envie de novo em seguida: muitas tentativas bloqueiam o serviço para a empresa. Use \"Conferir na SEFAZ\" mais tarde, ou envie pela linha de comando com a sequência {}.",
                        sequencia + 1
                    )
                },
            }),
            _ => None,
        }
    }

    /// O desfecho do que `inutilizar` devolveu.
    #[must_use]
    pub fn da_inutilizacao(r: Result<Inutilizada, Erro>) -> Self {
        let r = match r {
            Ok(r) => r,
            Err(e) => return Self::do_erro(&e),
        };
        let rejeitada = |codigo: &str, motivo: &str, o_que_fazer: &str| Self::Rejeitado {
            codigo: codigo.into(),
            descricao: frase(motivo),
            orientacao: o_que_fazer.into(),
        };
        match &r.resultado.desfecho {
            DesfechoInutilizacao::Inutilizada { protocolo, .. } => Self::Registrado {
                protocolo: protocolo.clone(),
                recuperado: false,
                aviso: (!r.guardada)
                    .then(|| "A faixa ficou só na SEFAZ: a pasta de notas não a guardou.".into()),
            },
            DesfechoInutilizacao::JaInutilizada { protocolo, .. } => Self::Registrado {
                protocolo: protocolo.clone(),
                recuperado: true,
                aviso: Some("Estes números já estavam inutilizados na SEFAZ.".into()),
            },
            DesfechoInutilizacao::ServicoDesativado { motivo } => rejeitada(
                "",
                motivo,
                "Neste estado a SEFAZ não recebe mais o pedido de inutilização. O número pulado fica como está, e a numeração segue do seguinte.",
            ),
            DesfechoInutilizacao::Rejeitada { cstat, motivo } => rejeitada(
                cstat,
                motivo,
                "Nada foi inutilizado. Corrija o que a SEFAZ aponta e peça de novo.",
            ),
            DesfechoInutilizacao::Indisponivel { motivo, .. } => Self::SemResposta {
                texto: format!(
                    "{} Nada foi inutilizado: {SERVICO_PARADO}",
                    frase(motivo)
                ),
            },
            _ => Self::SemResposta {
                texto: PedidoNfe::Inutilizar.sem_resposta().into(),
            },
        }
    }

    /// Recusa antes da rede.
    #[must_use]
    pub fn do_erro(e: &Erro) -> Self {
        match e {
            Erro::Rede(t) => Self::SemResposta { texto: frase(t) },
            outro => Self::Recusado {
                texto: frase(&outro.mensagem()),
            },
        }
    }
}

/// O que dizer quando o cancelamento volta com 501 (`crates/rustnf-app/src/nfe/eventos.rs:118-124`: a aplicacao nao
/// conta prazo; a SEFAZ da UF decide e responde 501). Nao ha prazo escrito aqui de proposito.
pub const TEXTO_DO_PRAZO: &str = "A SEFAZ recusou porque o prazo para cancelar esta nota já passou. O prazo vem da legislação de cada estado, e só a SEFAZ sabe se ainda aceita. Por aqui a nota não pode mais ser cancelada: fale com o seu contador sobre como regularizar a operação (por exemplo, com uma nota de devolução ou de ajuste).";

#[cfg(test)]
mod testes {
    use super::*;
    use rustnf::nfe::sefaz::ResultadoEvento;

    fn evento(d: DesfechoEvento) -> Result<Registrado, Erro> {
        Ok(Registrado {
            chave: "x".into(),
            resultado: ResultadoEvento {
                desfecho: d,
                chave: "x".into(),
                tp_evento: "110111".into(),
                seq: 1,
                autorizador: String::new(),
                xml_enviado: String::new(),
                xml_retorno: String::new(),
                proc_evento: None,
                recuperado: false,
                ja_registrado: false,
                frase: "frase".into(),
                detalhe: String::new(),
            },
            guardado: true,
            situacao: None,
            avisos: Vec::new(),
            aviso: None,
            duas_notas: None,
            anterior: None,
        })
    }

    /// O servico parado disse que nada foi registrado: a conferencia que nem sai depois dele nao inventa um pedido em aberto.
    #[test]
    fn a_conferencia_que_nao_sai_so_deixa_em_aberto_o_que_pode_ter_sido_registrado() {
        let parado = DesfechoNfe::SemResposta {
            texto: format!("Nada foi registrado: {SERVICO_PARADO}"),
        };
        assert!(!parado.talvez_registrado());
        let nao_saiu = || DesfechoNfe::conferencia_nao_feita("o certificado nao abre");
        assert!(nao_saiu().talvez_registrado());
        let d = nao_saiu().conferido_sem_pedido_em_aberto();
        assert!(
            matches!(&d, DesfechoNfe::Recusado { texto }
                if texto.contains("o certificado nao abre") && !texto.contains(PEDIDO_EM_ABERTO)),
            "{d:?}"
        );
        // a recusa do novo envio (o lote com 656) nao decide o de antes; sem nada em aberto, ela fica como veio
        let recusa = DesfechoNfe::Rejeitado {
            codigo: "656".into(),
            descricao: "Consumo indevido".into(),
            orientacao: "Espere uma hora.".into(),
        };
        assert_eq!(recusa.clone().com_o_de_antes(false), recusa);
        assert!(!recusa.talvez_registrado());
        let d = recusa.com_o_de_antes(true);
        assert!(d.talvez_registrado(), "{d:?}");
        assert_eq!(d.clone().com_o_de_antes(true), d);
        // a conferencia que saiu e nao decidiu: a tentativa seguinte, recusada antes da rede, tambem nao inventa
        let d = DesfechoNfe::da_conferencia(Err(Erro::Rede("x".into())))
            .conferido_sem_pedido_em_aberto();
        assert!(d.deixa_em_aberto() && !d.talvez_registrado(), "{d:?}");
        let depois = DesfechoNfe::Recusado { texto: "y".into() };
        assert_eq!(depois.clone().com_o_de_antes(d.talvez_registrado()), depois);
    }

    /// Cada pedido sem resposta so' sai da conta com a resposta dele: a de outra faixa nao o decide, e o 573 que o mostra decide.
    #[test]
    fn a_resposta_de_um_pedido_nao_decide_o_outro() {
        let sem = || DesfechoNfe::SemResposta { texto: "x".into() };
        let feito = || DesfechoNfe::Registrado {
            protocolo: "1".into(),
            recuperado: false,
            aviso: None,
        };
        let recusa = |codigo: &str, orientacao: &str| DesfechoNfe::Rejeitado {
            codigo: codigo.into(),
            descricao: "Recusa".into(),
            orientacao: orientacao.into(),
        };
        let mut p = PedidosEmAberto::default();
        assert_eq!(p.depois_de("A", true, feito()), feito());
        p.depois_de("A", true, sem());
        assert!(p
            .depois_de("A", true, recusa("656", ""))
            .talvez_registrado());
        // B se registra: A segue em aberto, e a tela o diz
        let d = p.depois_de("B", true, feito());
        assert!(
            matches!(&d, DesfechoNfe::Registrado { aviso: Some(a), .. } if a == OUTRO_EM_ABERTO),
            "{d:?}"
        );
        let d = p.depois_de("B", true, DesfechoNfe::NaoRegistrado);
        assert!(
            matches!(&d, DesfechoNfe::SemResposta { texto } if texto.contains(OUTRO_EM_ABERTO))
        );
        assert!(p.algum());
        // a recusa com o de antes em aberto nao repete a orientacao de quando nada foi registrado
        let prazo = recusa("501", "Nada foi registrado. Emita a nota de devolução.");
        let DesfechoNfe::Rejeitado { orientacao, .. } = p.depois_de("A", true, prazo) else {
            panic!("era a recusa");
        };
        assert!(orientacao.contains(PEDIDO_EM_ABERTO), "{orientacao}");
        for contradiz in ["Nada foi registrado", "devolução"] {
            assert!(!orientacao.contains(contradiz), "{orientacao}");
        }
        // outra nota nao herda nada; de volta a' primeira, o pedido segue em aberto
        p.abrir("outra".into());
        assert!(!p.algum());
        p.anotar("A");
        p.limpar();
        p.abrir(String::new());
        assert!(p.algum() && p.tem("A") && !p.tem("B"));
        // o 573 que so' diz o limite nao decide; o que mostra o registro de antes decide
        assert!(p
            .depois_de("A", true, recusa("573", "limite"))
            .talvez_registrado());
        let mostrado = recusa("573", "Esta resposta já estava registrada.");
        assert_eq!(p.depois_de("A", true, mostrado.clone()), mostrado);
        assert!(!p.algum());
        // a conferencia respondeu que o cancelamento nao existe, e a tela manda esperar o EPEC: decidido, sem "tente de novo"
        for enviado in [false, true] {
            p.anotar("");
            let d = DesfechoNfe::cancelamento_nao_registrado(Some(DuasNotas::EspereOEpec));
            assert_eq!(p.depois_de("", enviado, d.clone()), d);
            assert!(!p.algum());
        }
        // a mesma faixa escrita de outro jeito e' o mesmo pedido
        let faixa = |serie: &str, inicio: &str, fim: &str| {
            let f = FormularioDeInutilizacao {
                serie: serie.into(),
                inicio: inicio.into(),
                fim: fim.into(),
                ..FormularioDeInutilizacao::default()
            };
            f.faixa().unwrap().identidade("1")
        };
        assert_eq!(faixa("", "12", ""), faixa("001", "012", "12"));
        assert_ne!(faixa("", "12", ""), faixa("2", "12", ""));
        assert_ne!(faixa("", "12", ""), faixa("", "12", "13"));
        // a conferencia que nao decide nao poe na conta o que a SEFAZ parada ja tinha negado
        p.depois_de("A", false, sem());
        assert!(!p.algum());
    }

    /// Com o EPEC da venda sem resposta, a conferencia que nao acha o cancelamento nao manda pedi-lo de novo.
    #[test]
    fn com_o_epec_sem_resposta_nao_se_manda_cancelar_de_novo() {
        let com = DesfechoNfe::cancelamento_nao_registrado;
        assert_eq!(com(None), DesfechoNfe::NaoRegistrado);
        assert_eq!(
            com(Some(DuasNotas::CanceleEsta)),
            DesfechoNfe::NaoRegistrado
        );
        let DesfechoNfe::Recusado { texto } = com(Some(DuasNotas::EspereOEpec)) else {
            panic!("mandou pedir de novo");
        };
        assert!(texto.contains("só cancele esta depois"), "{texto}");
    }

    /// B1 (erros-basicos 15/12): o evento registrado que a pasta nao gravou vira aviso na tela, nao erro.
    #[test]
    fn evento_registrado_que_a_pasta_nao_gravou_avisa_para_nao_pedir_de_novo() {
        let mut r = evento(DesfechoEvento::Registrado {
            cstat: "135".into(),
            motivo: "ok".into(),
            protocolo: "1351".into(),
            fora_do_prazo: false,
        })
        .unwrap();
        r.guardado = false;
        r.aviso = Some(AvisoDaPasta::from(rustnf_app::notas::ErroNotas::Gravacao));
        let d = DesfechoNfe::do_evento(Ok(r), PedidoNfe::Cancelar);
        assert!(d.registrado());
        assert!(
            matches!(&d, DesfechoNfe::Registrado { aviso: Some(a), .. } if a.contains("não peça de novo")),
            "{d:?}"
        );
        // a pasta gravou, e o aviso e' o da nota que a cancelada substituia
        let mut r = evento(DesfechoEvento::Registrado {
            cstat: "135".into(),
            motivo: "ok".into(),
            protocolo: "1351".into(),
            fora_do_prazo: false,
        })
        .unwrap();
        r.guardado = true;
        r.duas_notas = Some(DuasNotas::OriginalPodeValer);
        let d = DesfechoNfe::do_evento(Ok(r), PedidoNfe::Cancelar);
        assert!(
            matches!(&d, DesfechoNfe::Registrado { aviso: Some(a), .. } if a.contains("cancele-a também")),
            "{d:?}"
        );
    }

    #[test]
    fn os_limites_da_justificativa_contam_como_a_biblioteca() {
        let mut f = FormularioDeCancelamentoNfe::default();
        assert_eq!(f.erro(false), None, "vazia so' acusa depois de tocada");
        assert!(f.erro(true).unwrap().contains("Escreva a justificativa"));
        f.justificativa = "  curta   demais ".into();
        assert!(f.erro(false).unwrap().contains("faltam"));
        f.justificativa = "a".repeat(15);
        assert_eq!(f.erro(true), None);
        f.justificativa = "a".repeat(256);
        assert!(f.erro(true).unwrap().contains("sobram 1"));
        assert_eq!(f.contador(), "256 caracteres (de 15 a 255)");
    }

    #[test]
    fn os_limites_batem_com_o_que_a_biblioteca_aceita() {
        use rustnf::chave_dfe::{montar, Montar};
        use rustnf::nfe::sefaz::evento::{
            cancelamento, carta_correcao, Cancelamento, CartaCorrecao,
        };
        use rustnf::nfe::vigencias::Ambiente;
        let quando = chrono::DateTime::parse_from_rfc3339("2026-10-03T12:00:00-03:00").unwrap();
        let chave = montar(&Montar {
            cuf: 35,
            aamm: "2610",
            emitente: "11222333000181",
            numero: 1,
            ..Montar::default()
        })
        .unwrap();
        let cancelar = |j: &str| {
            cancelamento(&Cancelamento {
                chave: &chave,
                protocolo: "135260000000001",
                justificativa: j,
                ambiente: Ambiente::Homologacao,
                quando,
            })
            .is_ok()
        };
        assert!(!cancelar(&"a".repeat(JUSTIFICATIVA_MIN - 1)));
        assert!(cancelar(&"a".repeat(JUSTIFICATIVA_MIN)));
        assert!(cancelar(&"a".repeat(JUSTIFICATIVA_MAX)));
        assert!(!cancelar(&"a".repeat(JUSTIFICATIVA_MAX + 1)));
        let corrigir = |t: &str, seq: u32| {
            carta_correcao(&CartaCorrecao {
                chave: &chave,
                correcao: t,
                seq,
                ambiente: Ambiente::Homologacao,
                quando,
            })
            .is_ok()
        };
        assert!(!corrigir(&"a".repeat(CORRECAO_MIN - 1), 1));
        assert!(corrigir(&"a".repeat(CORRECAO_MIN), 1));
        assert!(corrigir(&"a".repeat(CORRECAO_MAX), CARTAS_MAXIMAS));
        assert!(!corrigir(&"a".repeat(CORRECAO_MAX + 1), 1));
        assert!(!corrigir(&"a".repeat(CORRECAO_MIN), CARTAS_MAXIMAS + 1));
    }

    #[test]
    fn a_carta_conta_as_anteriores_e_avisa_que_substitui() {
        let mut f = FormularioDeCorrecao::da_nota(0);
        assert!(f.aviso_das_cartas().contains("1ª carta"));
        f.ja_feitas = 2;
        let a = f.aviso_das_cartas();
        assert!(
            a.contains("já tem 2 cartas de correção") && a.contains("SUBSTITUI"),
            "{a}"
        );
        f.ja_feitas = CARTAS_MAXIMAS;
        assert!(f.esgotada());
        assert!(f.motivo_de_nao_enviar(false).unwrap().contains("20 cartas"));
        f.ja_feitas = 0;
        f.texto = "b".repeat(1001);
        assert!(f.erro(true).unwrap().contains("sobram 1"));
        f.texto = "Corrigir o endereço de entrega no campo de informações adicionais".into();
        assert_eq!(f.motivo_de_nao_enviar(false), None);
        assert!(f
            .motivo_de_nao_enviar(true)
            .unwrap()
            .contains("Em produção"));
    }

    #[test]
    fn a_faixa_de_inutilizacao_se_confere() {
        let mut f = FormularioDeInutilizacao::default();
        assert!(f.faixa().is_err());
        assert_eq!(f.erro_da_faixa(), None, "vazia nao acusa");
        f.inicio = "5".into();
        assert_eq!(
            f.faixa().unwrap(),
            Faixa {
                serie: None,
                inicio: 5,
                fim: 5
            }
        );
        f.fim = "3".into();
        assert!(f.faixa().unwrap_err().contains("menor"));
        f.fim = "10006".into();
        assert!(f.faixa().unwrap_err().contains("10000"));
        f.fim = "9".into();
        f.serie = "2".into();
        assert_eq!(f.faixa().unwrap().serie.as_deref(), Some("2"));
        f.serie = "1234".into();
        assert!(f.faixa().is_err());
        f.inicio = "5x".into();
        assert!(f.faixa().unwrap_err().contains("primeiro número"));
    }

    /// O registro anterior: a tela diz o que ele e' e o que fazer, em cada pedido.
    #[test]
    fn a_carta_que_a_sefaz_mostrou_conta_em_qualquer_desfecho() {
        let registrado = || DesfechoEvento::Registrado {
            cstat: "135".into(),
            motivo: "ok".into(),
            protocolo: "1351".into(),
            fora_do_prazo: false,
        };
        let sem = || DesfechoEvento::SemResposta;
        for (desfecho, seq, anterior, carta) in [
            (registrado(), 3, None, 3),
            (
                registrado(),
                2,
                Some(Anterior::Escondido { sequencia: 1 }),
                2,
            ),
            (sem(), 1, None, 0),
            // a 1 estava escondida, e a 2 ficou sem resposta
            (sem(), 2, None, 1),
            (
                sem(),
                4,
                Some(Anterior::SemConteudo {
                    sequencia: 4,
                    guardado: false,
                }),
                4,
            ),
            (sem(), 5, Some(Anterior::Limite { sequencia: 5 }), 5),
            (
                sem(),
                1,
                Some(Anterior::Mostrado {
                    sequencia: 1,
                    texto: None,
                    guardado: false,
                    cancelado: false,
                }),
                1,
            ),
        ] {
            let mut r = evento(desfecho).unwrap();
            r.guardado = false;
            r.resultado.seq = seq;
            r.anterior = anterior;
            assert_eq!(ate_que_carta(&r), carta, "{:?}", r.anterior);
        }
        // a SEFAZ disse 573 e a consulta nao respondeu: nao se sabe de quem e' a carta, mas ela existe
        let mut r = evento(sem()).unwrap();
        r.resultado.ja_registrado = true;
        assert_eq!(ate_que_carta(&r), 1);
    }

    #[test]
    fn o_registro_anterior_se_explica_em_cada_pedido() {
        let com = |pedido, anterior| {
            let mut r = evento(DesfechoEvento::SemResposta).unwrap();
            r.guardado = false;
            r.anterior = Some(anterior);
            DesfechoNfe::do_evento(Ok(r), pedido)
        };
        let mostrado = |texto: Option<&str>, guardado, cancelado| Anterior::Mostrado {
            sequencia: 1,
            texto: texto.map(str::to_string),
            guardado,
            cancelado,
        };
        let recusa = |pedido, anterior| match com(pedido, anterior) {
            DesfechoNfe::Rejeitado {
                descricao,
                orientacao,
                ..
            } => (descricao, orientacao),
            d => panic!("{d:?}"),
        };
        let (d, o) = recusa(
            PedidoNfe::Corrigir,
            mostrado(Some("Corrigir o frete"), true, false),
        );
        assert!(
            d.contains("1ª carta") && d.contains("\"Corrigir o frete\""),
            "{d}"
        );
        assert!(
            o.contains("agora está na pasta") && o.contains("junte no texto"),
            "{o}"
        );
        let (d, o) = recusa(PedidoNfe::Corrigir, mostrado(None, false, false));
        assert!(
            !d.contains('"') && o.contains("não guardou tudo"),
            "{d} {o}"
        );
        for (pedido, cancelado, diz) in [
            (PedidoNfe::ComprovarEntrega, false, "cancele-o antes"),
            (PedidoNfe::InsucessoEntrega, true, "já foi cancelado"),
            (PedidoNfe::CancelarComprovante, false, "não há o que pedir"),
        ] {
            let (_, o) = recusa(pedido, mostrado(None, true, cancelado));
            assert!(o.contains(diz), "{o}");
        }
        let (d, o) = recusa(PedidoNfe::Corrigir, Anterior::Limite { sequencia: 5 });
        assert!(d.contains("cartas até a 5ª"), "{d}");
        assert!(
            o.contains("Não envie de novo") && o.contains("sequência 6"),
            "{o}"
        );
        let (_, o) = recusa(PedidoNfe::Corrigir, Anterior::Limite { sequencia: 20 });
        assert!(o.contains("até 20") && !o.contains("21"), "{o}");
        let d = com(
            PedidoNfe::Corrigir,
            Anterior::SemConteudo {
                sequencia: 1,
                guardado: true,
            },
        );
        assert!(
            matches!(&d, DesfechoNfe::SemResposta { texto } if texto.contains("pode ser o pedido de agora")),
            "{d:?}"
        );

        // a que a consulta nao mostra: a carta de agora saiu, com o aviso
        let mut r = evento(DesfechoEvento::Registrado {
            cstat: "135".into(),
            motivo: "ok".into(),
            protocolo: "1351".into(),
            fora_do_prazo: false,
        })
        .unwrap();
        r.anterior = Some(Anterior::Escondido { sequencia: 1 });
        let d = DesfechoNfe::do_evento(Ok(r), PedidoNfe::Corrigir);
        assert!(
            matches!(&d, DesfechoNfe::Registrado { aviso: Some(a), .. } if a.contains("1ª carta")),
            "{d:?}"
        );
    }

    #[test]
    fn cada_desfecho_do_evento_tem_o_seu_texto() {
        let reg = DesfechoNfe::do_evento(
            evento(DesfechoEvento::Registrado {
                cstat: "135".into(),
                motivo: "ok".into(),
                protocolo: "1351".into(),
                fora_do_prazo: true,
            }),
            PedidoNfe::Cancelar,
        );
        assert!(reg.registrado());
        assert!(
            matches!(&reg, DesfechoNfe::Registrado { aviso: Some(a), .. } if a.contains("155"))
        );
        // revisao cega 16/12: fora do prazo E a pasta que nao gravou: os dois avisos (antes so' o 155)
        let mut r = evento(DesfechoEvento::Registrado {
            cstat: "155".into(),
            motivo: "ok".into(),
            protocolo: "1351".into(),
            fora_do_prazo: true,
        })
        .unwrap();
        r.guardado = false;
        r.aviso = Some(AvisoDaPasta::from(rustnf_app::notas::ErroNotas::Gravacao));
        let ambos = DesfechoNfe::do_evento(Ok(r), PedidoNfe::Cancelar);
        assert!(
            matches!(&ambos, DesfechoNfe::Registrado { aviso: Some(a), .. }
                if a.contains("155") && a.contains("não peça de novo")),
            "{ambos:?}"
        );
        let prazo = DesfechoNfe::do_evento(
            evento(DesfechoEvento::PrazoVencido {
                cstat: "501".into(),
                motivo: "rejeicao: prazo".into(),
            }),
            PedidoNfe::Cancelar,
        );
        assert!(prazo.recusado_por_prazo());
        assert!(matches!(&prazo, DesfechoNfe::Rejeitado { orientacao, .. }
            if orientacao.contains("legislação de cada estado") && !orientacao.contains("24 horas")));
        let nao =
            DesfechoNfe::do_evento(evento(DesfechoEvento::NaoRegistrado), PedidoNfe::Corrigir);
        assert!(nao.deixa_em_aberto());
        let sem = DesfechoNfe::do_evento(evento(DesfechoEvento::SemResposta), PedidoNfe::Corrigir);
        assert!(matches!(sem, DesfechoNfe::SemResposta { ref texto } if texto.contains("carta")));
        let recusa = DesfechoNfe::do_evento(
            Err(Erro::recusa("chNFe", "so' se cancela nota autorizada")),
            PedidoNfe::Cancelar,
        );
        assert!(
            matches!(recusa, DesfechoNfe::Recusado { ref texto } if texto.contains("So' se cancela"))
        );
    }
}
