// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista das NFS-e RECEBIDAS (as notas de servico que o Ambiente Nacional entrega ao titular do certificado: as que a
//! empresa contratou, as emitidas em nome dela por outro sistema e as de que ela e' intermediaria): uma linha por nota com
//! o texto da tela, a busca, o filtro por papel, a ultima busca e o aviso da numeracao. Sem janela.
//!
//! O que a nota e' para a empresa (o PAPEL) e o que aconteceu com ela (a SITUACAO) sao duas coisas que a pessoa enxerga
//! separadas. A tela so' le: nenhuma resposta, ciencia ou evento e' enviado a partir daqui.

use chrono::{DateTime, Utc};
use rustnf::nfse::adn::ESPERA;
use rustnf_app::notas::recebidas::{Papel, Recebida, SituacaoRecebida};
use rustnf_app::notas::{chave_da_busca, codigo_da_busca, sem_acento, Situacao};
use rustnf_app::recebidas::NumeracaoFora;
use serde_json::Value;

use super::certificado::Gravidade;
use super::mascara::{
    decimal_para_dinheiro, documento_para_resumo, iso_para_data_br, limpar_documento,
};
use super::nfe_recebidas::{data_e_hora_de_brasilia, hora_de_brasilia};
use super::nfe_resultados::contagem;

/// O que a nota e' para a empresa, em palavras de quem usa.
#[must_use]
pub fn papel_em_palavras(p: Papel) -> &'static str {
    match p {
        Papel::Tomador => "Você contratou",
        Papel::Emitente => "Emitida em seu nome",
        Papel::Intermediario => "Você intermediou",
        Papel::Outro => "Outro papel",
    }
}

/// O papel como cabe na coluna do selo da lista (ate [`LETRAS_DO_PAPEL`] letras).
#[must_use]
pub fn papel_na_lista(p: Papel) -> &'static str {
    match p {
        Papel::Tomador => "Contratado",
        Papel::Emitente => "Em seu nome",
        Papel::Intermediario => "Intermediário",
        Papel::Outro => "Outro papel",
    }
}

/// A largura do selo do papel na lista, em letras.
pub const LETRAS_DO_PAPEL: usize = 13;

/// O que dizer da nota inteira, para o detalhe (uma frase).
#[must_use]
pub fn papel_por_extenso(p: Papel) -> &'static str {
    match p {
        Papel::Tomador => "Você é o tomador: contratou este serviço.",
        Papel::Emitente => "Esta nota foi emitida em nome da sua empresa, por outro meio que não este programa.",
        Papel::Intermediario => "Você é o intermediário deste serviço.",
        Papel::Outro => "O Ambiente Nacional entregou esta nota, mas ela não traz o seu documento em nenhum dos papéis. Confira antes de usar.",
    }
}

/// A cor do selo do papel: so' a nota emitida fora do programa pede atencao (a numeracao pode ter sido alcancada).
#[must_use]
pub fn papel_gravidade(p: Papel) -> Gravidade {
    match p {
        Papel::Emitente => Gravidade::Aviso,
        Papel::Outro => Gravidade::Erro,
        Papel::Tomador | Papel::Intermediario => Gravidade::Neutro,
    }
}

/// A situacao da nota, em palavras (o rotulo longo, do detalhe).
#[must_use]
pub fn situacao_em_palavras(s: SituacaoRecebida) -> &'static str {
    match s {
        SituacaoRecebida::Autorizada => "Autorizada",
        SituacaoRecebida::Cancelada => "Cancelada",
        SituacaoRecebida::Substituida => "Substituída por outra nota",
    }
}

/// O rotulo curto do selo da lista: a coluna do selo e' medida para ate [`LETRAS_DO_SELO`] letras.
#[must_use]
pub fn situacao_na_lista(s: SituacaoRecebida) -> &'static str {
    match s {
        SituacaoRecebida::Autorizada => "Autorizada",
        SituacaoRecebida::Cancelada => "Cancelada",
        SituacaoRecebida::Substituida => "Substituída",
    }
}

/// A largura do selo da situacao na lista, em letras.
pub const LETRAS_DO_SELO: usize = 11;

/// A cor do selo da situacao.
#[must_use]
pub fn situacao_gravidade(s: SituacaoRecebida) -> Gravidade {
    match s {
        SituacaoRecebida::Autorizada => Gravidade::Ok,
        SituacaoRecebida::Cancelada => Gravidade::Erro,
        SituacaoRecebida::Substituida => Gravidade::Aviso,
    }
}

/// A situacao como a da NFS-e emitida, para o detalhe e o DANFSe usarem o mesmo desenho.
#[must_use]
pub fn situacao_da_nota(s: SituacaoRecebida) -> Situacao {
    match s {
        SituacaoRecebida::Autorizada => Situacao::Autorizada,
        SituacaoRecebida::Cancelada => Situacao::Cancelada,
        SituacaoRecebida::Substituida => Situacao::Substituida,
    }
}

/// O filtro da lista: o papel da empresa na nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FiltroNfseRecebidas {
    /// Todas.
    #[default]
    Todas,
    /// Os servicos que a empresa contratou (ela e' a tomadora).
    Contratados,
    /// As notas emitidas em nome da empresa fora deste programa.
    EmitidasFora,
    /// As notas em que a empresa e' a intermediaria.
    Intermediario,
}

impl FiltroNfseRecebidas {
    /// Os filtros, na ordem da tela.
    pub const TODOS: [FiltroNfseRecebidas; 4] = [
        Self::Todas,
        Self::Contratados,
        Self::EmitidasFora,
        Self::Intermediario,
    ];

    /// O rotulo do filtro.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Todas => "Todas",
            Self::Contratados => "Serviços que você contratou",
            Self::EmitidasFora => "Emitidas fora deste programa",
            Self::Intermediario => "Como intermediário",
        }
    }

    fn deixa_passar(self, p: Papel) -> bool {
        match self {
            Self::Todas => true,
            Self::Contratados => p == Papel::Tomador,
            Self::EmitidasFora => p == Papel::Emitente,
            Self::Intermediario => p == Papel::Intermediario,
        }
    }
}

/// Uma NFS-e recebida da lista, com os textos prontos para a tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaNfseRecebida {
    /// A chave de acesso (50 posicoes).
    pub chave: String,
    /// O numero da NFS-e.
    pub numero: String,
    /// A data da nota, `DD/MM/AAAA`.
    pub data: String,
    /// A competencia, `MM/AAAA`.
    pub competencia: String,
    /// O nome da OUTRA parte: o prestador (quando a empresa contratou ou intermediou) ou o cliente (quando a nota foi emitida
    /// em nome da empresa). Vazio se a nota nao o traz.
    pub outra_parte: String,
    /// O que a outra parte e': `Prestador` ou `Cliente`.
    pub quem_e: &'static str,
    /// O documento da outra parte: CPF mascarado, CNPJ inteiro e formatado.
    pub documento: String,
    /// O valor do servico, em dinheiro brasileiro.
    pub valor: String,
    /// O papel da empresa.
    pub papel: Papel,
    /// A situacao.
    pub situacao: SituacaoRecebida,
    /// A nota e' de producao.
    pub producao: bool,
    nomes: String,
    docs: [String; 3],
    dia: String,
}

impl LinhaNfseRecebida {
    /// A linha de um registro do indice.
    #[must_use]
    pub fn do_registro(r: &Recebida) -> Self {
        let (outra, doc, quem_e) = if r.papel == Papel::Emitente {
            (&r.tomador_nome, &r.tomador, "Cliente")
        } else {
            (&r.emitente_nome, &r.emitente, "Prestador")
        };
        let competencia = r.mes();
        Self {
            chave: r.chave.clone(),
            numero: r.numero.trim().to_string(),
            data: r
                .emissao
                .get(..10)
                .map_or_else(|| r.emissao.clone(), iso_para_data_br),
            competencia: match (competencia.get(..4), competencia.get(5..7)) {
                (Some(a), Some(m)) => format!("{m}/{a}"),
                _ => String::new(),
            },
            outra_parte: outra.trim().to_string(),
            quem_e,
            documento: if limpar_documento(doc).is_empty() {
                String::new()
            } else {
                documento_para_resumo(doc)
            },
            valor: decimal_para_dinheiro(&r.valor),
            papel: r.papel,
            situacao: r.situacao,
            producao: r.ambiente == "producao",
            nomes: sem_acento(&format!("{} {}", r.emitente_nome, r.tomador_nome)),
            docs: [
                limpar_documento(&r.emitente),
                limpar_documento(&r.tomador),
                limpar_documento(&r.intermediario),
            ],
            dia: r.emissao.get(..10).unwrap_or(&r.emissao).to_string(),
        }
    }

    /// O dia da emissao, `AAAA-MM-DD`.
    #[must_use]
    pub fn dia(&self) -> &str {
        &self.dia
    }

    fn casa(&self, palavras: &[String], chave: Option<&str>) -> bool {
        if chave.is_some_and(|c| self.chave.contains(c)) {
            return true;
        }
        palavras.iter().all(|p| {
            let codigo = codigo_da_busca(p);
            self.nomes.contains(p.as_str())
                || (!codigo.is_empty()
                    && (self.numero == codigo || self.docs.iter().any(|d| d.contains(&codigo))))
        })
    }
}

/// A lista das NFS-e recebidas da pasta, com a busca e o filtro.
#[derive(Debug, Clone, Default)]
pub struct ListaNfseRecebidas {
    linhas: Vec<LinhaNfseRecebida>,
    busca: String,
    filtro: FiltroNfseRecebidas,
    visiveis: Vec<usize>,
}

impl ListaNfseRecebidas {
    /// A lista dos registros do indice, da nota mais recente para a mais antiga (data, depois chave).
    #[must_use]
    pub fn nova(registros: &[Recebida]) -> Self {
        let mut ordem: Vec<&Recebida> = registros.iter().collect();
        ordem.sort_by(|a, b| (&b.emissao, &b.chave).cmp(&(&a.emissao, &a.chave)));
        let mut l = Self {
            linhas: ordem
                .into_iter()
                .map(LinhaNfseRecebida::do_registro)
                .collect(),
            ..Self::default()
        };
        l.refazer();
        l
    }

    /// A lista nova com a busca e o filtro que a antiga tinha.
    #[must_use]
    pub fn recarregada(&self, registros: &[Recebida]) -> Self {
        let mut nova = Self::nova(registros);
        nova.busca.clone_from(&self.busca);
        nova.filtro = self.filtro;
        nova.refazer();
        nova
    }

    fn refazer(&mut self) {
        let palavras: Vec<String> = sem_acento(&self.busca)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        // uma chave colada (ou o comeco dela, 20 posicoes ou mais) acha a nota pela chave, com o `NFS` da frente ou sem ele
        let chave = chave_da_busca(&self.busca);
        self.visiveis = self
            .linhas
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                self.filtro.deixa_passar(l.papel) && l.casa(&palavras, chave.as_deref())
            })
            .map(|(i, _)| i)
            .collect();
    }

    /// Muda o texto da busca.
    pub fn definir_busca(&mut self, busca: &str) {
        if self.busca != busca {
            self.busca = busca.to_string();
            self.refazer();
        }
    }

    /// Muda o filtro.
    pub fn definir_filtro(&mut self, filtro: FiltroNfseRecebidas) {
        if self.filtro != filtro {
            self.filtro = filtro;
            self.refazer();
        }
    }

    /// O filtro.
    #[must_use]
    pub fn filtro(&self) -> FiltroNfseRecebidas {
        self.filtro
    }

    /// Quantas notas ha na pasta.
    #[must_use]
    pub fn total(&self) -> usize {
        self.linhas.len()
    }

    /// Quantas passam pela busca e pelo filtro.
    #[must_use]
    pub fn quantas(&self) -> usize {
        self.visiveis.len()
    }

    /// A pasta nao tem NFS-e recebida.
    #[must_use]
    pub fn vazia(&self) -> bool {
        self.linhas.is_empty()
    }

    /// Ha notas, mas nenhuma passa pela busca e pelo filtro.
    #[must_use]
    pub fn sem_resultado(&self) -> bool {
        !self.linhas.is_empty() && self.visiveis.is_empty()
    }

    /// A linha `i` entre as que passam.
    #[must_use]
    pub fn linha(&self, i: usize) -> Option<&LinhaNfseRecebida> {
        self.visiveis.get(i).and_then(|k| self.linhas.get(*k))
    }

    /// A linha da chave, entre todas (passe ou nao pela busca).
    #[must_use]
    pub fn da_chave(&self, chave: &str) -> Option<&LinhaNfseRecebida> {
        self.linhas.iter().find(|l| l.chave == chave)
    }

    /// "12 de 30 notas" ou "30 notas".
    #[must_use]
    pub fn contagem(&self) -> String {
        let (q, t) = (self.quantas(), self.total());
        if q == t {
            contagem(t, "nota", "notas")
        } else {
            format!("{q} de {}", contagem(t, "nota", "notas"))
        }
    }
}

/// O que a tela diz da fila de busca: a ultima busca e, se o Ambiente Nacional mandou esperar, ate quando.
///
/// O cursor da pasta guarda o ultimo NSU e a espera de uma hora que o Ambiente Nacional impoe depois de uma busca em dia;
/// ele nao guarda a hora da busca. A "ultima busca" da tela e' a conta de tras para frente: a espera acaba UMA HORA depois
/// da busca que deixou a fila em dia.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilaNfse {
    /// O ultimo NSU que o cursor cobre (0: nunca buscou).
    pub ult_nsu: u64,
    /// Ate quando esperar; `None` se pode buscar.
    pub espera_ate: Option<DateTime<Utc>>,
    /// O arquivo do cursor nao se le' agora: a tela nao pode dizer que nunca buscou.
    pub nao_lida: bool,
}

impl FilaNfse {
    /// A fila do cursor de `ambiente` (`producao` ou `restrita`) e `documento` no JSON de `recebidas::cursor`. Sem cursor
    /// desse titular, a fila de quem nunca buscou.
    #[must_use]
    pub fn do_json(v: &Value, ambiente: &str, documento: &str) -> Self {
        let doc = limpar_documento(documento);
        let Some(c) = v["cursores"].as_array().and_then(|cs| {
            cs.iter().find(|c| {
                c["ambiente"].as_str() == Some(ambiente)
                    && c["documento"]
                        .as_str()
                        .is_some_and(|d| limpar_documento(d) == doc)
            })
        }) else {
            return Self::default();
        };
        Self {
            ult_nsu: c["ult_nsu"]
                .as_str()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
            espera_ate: c["espera_ate"]
                .as_str()
                .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.with_timezone(&Utc)),
            nao_lida: false,
        }
    }

    /// "Última busca: ..." ou a frase de quem nunca buscou.
    #[must_use]
    pub fn texto_da_ultima_busca(&self) -> String {
        if self.nao_lida {
            return "Não foi possível ler agora quando foi a última busca: o arquivo dela, na pasta de notas, está preso ou danificado.".into();
        }
        match (self.espera_ate, self.ult_nsu) {
            (Some(ate), _) => format!(
                "Última busca com a fila em dia: {} (horário de Brasília).",
                data_e_hora_de_brasilia(ate - ESPERA)
            ),
            (None, 0) => "Ainda não buscou notas de serviço neste computador.".into(),
            (None, n) => format!(
                "Última busca: ainda havia mais notas na fila do Ambiente Nacional (lidos {n} documentos). Busque de novo para continuar."
            ),
        }
    }

    /// O botao fica desligado enquanto a espera vale; `agora` e' o relogio da janela.
    #[must_use]
    pub fn esperando(&self, agora: DateTime<Utc>) -> Option<DateTime<Utc>> {
        // a espera e' de uma hora: a que passa de duas foi gravada com o relogio adiantado, e prenderia o botao por dias
        self.espera_ate
            .filter(|ate| *ate > agora && *ate <= agora + chrono::Duration::hours(2))
    }

    /// A frase da espera, para ficar ao lado do botao desligado.
    #[must_use]
    pub fn texto_da_espera(&self, agora: DateTime<Utc>) -> Option<String> {
        self.esperando(agora).map(|ate| {
            format!(
                "O Ambiente Nacional pediu para esperar até {} (horário de Brasília) antes de buscar de novo.",
                hora_de_brasilia(ate)
            )
        })
    }
}

/// O aviso da numeracao: a DPS de numero igual ou maior que o proximo foi usada em outro sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoDeNumeracao {
    /// A serie da DPS.
    pub serie: u32,
    /// O maior numero usado fora do programa.
    pub maior: u64,
    /// O numero que a proxima DPS deve ter.
    pub proximo: u64,
    quantas: usize,
}

impl AvisoDeNumeracao {
    /// O aviso do que a aplicacao mediu na pasta.
    #[must_use]
    pub fn de(n: &NumeracaoFora) -> Self {
        Self {
            serie: n.serie,
            maior: n.maior,
            proximo: n.proximo(),
            quantas: n.quantas,
        }
    }

    /// O titulo, em uma linha.
    #[must_use]
    pub fn titulo(&self) -> String {
        "Atenção: a numeração das suas notas foi usada em outro sistema".into()
    }

    /// O que aconteceu e o que fazer, em palavras.
    #[must_use]
    pub fn texto(&self) -> String {
        let quantas = if self.quantas > 1 {
            format!(" Há {} notas assim; este é o maior número.", self.quantas)
        } else {
            String::new()
        };
        format!(
            "A DPS série {}, número {}, foi emitida em nome da sua empresa por outro sistema.{quantas} Se você emitir uma nota por aqui agora, o Ambiente Nacional pode recusá-la por número já usado (código E0014). A próxima DPS precisa ser a número {} ou maior.",
            self.serie, self.maior, self.proximo
        )
    }

    /// O texto do botao que ajusta a numeracao.
    #[must_use]
    pub fn botao(&self) -> String {
        format!("Continuar do número {}", self.proximo)
    }

    /// O titulo da pergunta antes de ajustar.
    #[must_use]
    pub fn pergunta(&self) -> String {
        format!(
            "A próxima DPS da série {} será a nº {}?",
            self.serie, self.proximo
        )
    }

    /// O que a pergunta explica: a numeracao nao volta atras.
    #[must_use]
    pub fn explicacao(&self) -> &'static str {
        "Use esta opção se as notas emitidas pelo outro sistema valem. Um número já usado faz o Ambiente Nacional recusar a nota nova. A numeração não volta atrás depois."
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn rec(
        chave: &str,
        papel: Papel,
        emit: (&str, &str),
        toma: (&str, &str),
        dia: &str,
    ) -> Recebida {
        Recebida {
            chave: chave.into(),
            papel,
            emitente: emit.1.into(),
            emitente_nome: emit.0.into(),
            tomador: toma.1.into(),
            tomador_nome: toma.0.into(),
            emissao: format!("{dia}T09:00:00-03:00"),
            competencia: format!("{}-01", &dia[..7]),
            valor: "1234.50".into(),
            numero: "77".into(),
            ambiente: "restrita".into(),
            ..Recebida::default()
        }
    }

    fn lista() -> ListaNfseRecebidas {
        let mut cancelada = rec(
            &"3".repeat(50),
            Papel::Tomador,
            ("PADARIA SÃO JOÃO LTDA", "11222333000181"),
            ("MINHA EMPRESA", "52998224725"),
            "2026-10-02",
        );
        cancelada.situacao = SituacaoRecebida::Cancelada;
        ListaNfseRecebidas::nova(&[
            rec(
                &"1".repeat(50),
                Papel::Tomador,
                ("Prestador Alfa Ltda", "11222333000181"),
                ("MINHA EMPRESA", "12345678909"),
                "2026-10-03",
            ),
            rec(
                &"2".repeat(50),
                Papel::Emitente,
                ("MINHA EMPRESA", "11222333000181"),
                ("Cliente Beta", "52998224725"),
                "2026-10-01",
            ),
            cancelada,
            rec(
                &"4".repeat(50),
                Papel::Intermediario,
                ("Gama Servicos", "12345678909"),
                ("Delta", "52998224725"),
                "2026-09-30",
            ),
        ])
    }

    #[test]
    fn a_linha_traz_os_textos_da_tela_e_a_outra_parte_certa() {
        let l = lista();
        let a = l.linha(0).unwrap();
        assert_eq!(a.data, "03/10/2026");
        assert_eq!(a.competencia, "10/2026");
        assert_eq!(
            (a.quem_e, a.outra_parte.as_str()),
            ("Prestador", "Prestador Alfa Ltda")
        );
        assert_eq!(a.documento, "11.222.333/0001-81");
        assert_eq!(a.valor, "1.234,50");
        assert_eq!(
            (a.papel, a.situacao),
            (Papel::Tomador, SituacaoRecebida::Autorizada)
        );
        // na nota emitida em nome da empresa, quem importa e' o cliente, e o CPF sai mascarado
        let e = l.linha(2).unwrap();
        assert_eq!(
            (e.quem_e, e.outra_parte.as_str()),
            ("Cliente", "Cliente Beta")
        );
        assert_eq!(e.documento, "***.***.***-25");
        assert_eq!(l.linha(1).unwrap().situacao, SituacaoRecebida::Cancelada);
    }

    #[test]
    fn os_rotulos_do_selo_cabem_na_coluna() {
        for s in [
            SituacaoRecebida::Autorizada,
            SituacaoRecebida::Cancelada,
            SituacaoRecebida::Substituida,
        ] {
            assert!(
                situacao_na_lista(s).chars().count() <= LETRAS_DO_SELO,
                "{s:?}"
            );
        }
        assert_eq!(
            situacao_em_palavras(SituacaoRecebida::Substituida),
            "Substituída por outra nota"
        );
        assert_eq!(
            situacao_da_nota(SituacaoRecebida::Substituida),
            Situacao::Substituida
        );
        assert_eq!(
            situacao_gravidade(SituacaoRecebida::Cancelada),
            Gravidade::Erro
        );
    }

    #[test]
    fn mais_recente_primeiro() {
        let l = lista();
        let dias: Vec<&str> = (0..l.quantas())
            .map(|i| l.linha(i).unwrap().dia())
            .collect();
        assert_eq!(
            dias,
            ["2026-10-03", "2026-10-02", "2026-10-01", "2026-09-30"]
        );
    }

    #[test]
    fn o_filtro_separa_por_papel() {
        let mut l = lista();
        l.definir_filtro(FiltroNfseRecebidas::Contratados);
        assert_eq!(l.quantas(), 2);
        l.definir_filtro(FiltroNfseRecebidas::EmitidasFora);
        assert_eq!(l.quantas(), 1);
        assert_eq!(l.linha(0).unwrap().papel, Papel::Emitente);
        l.definir_filtro(FiltroNfseRecebidas::Intermediario);
        assert_eq!(l.quantas(), 1);
        l.definir_filtro(FiltroNfseRecebidas::Todas);
        assert_eq!(l.quantas(), 4);
        assert_eq!(papel_em_palavras(Papel::Emitente), "Emitida em seu nome");
        for p in [
            Papel::Tomador,
            Papel::Emitente,
            Papel::Intermediario,
            Papel::Outro,
        ] {
            assert!(
                papel_na_lista(p).chars().count() <= LETRAS_DO_PAPEL,
                "{p:?}"
            );
        }
        assert_eq!(papel_gravidade(Papel::Emitente), Gravidade::Aviso);
    }

    #[test]
    fn a_busca_acha_por_nome_sem_acento_documento_numero_e_chave() {
        let mut l = lista();
        l.definir_busca("sao joao");
        assert_eq!(l.quantas(), 1);
        l.definir_busca("cliente beta");
        assert_eq!(l.quantas(), 1);
        // o documento acha a nota em qualquer papel (prestador, cliente ou intermediario)
        l.definir_busca("11.222.333");
        assert_eq!(l.quantas(), 3);
        l.definir_busca("52998224725");
        assert_eq!(l.quantas(), 3);
        l.definir_busca("77");
        assert_eq!(l.quantas(), 4, "o numero da nota");
        let chave = "4".repeat(50);
        for chave in [
            chave.clone(),
            format!("Id=\"NFS{chave}\";"),
            format!("{} {}", &chave[..7], &chave[7..30]),
        ] {
            l.definir_busca(&chave);
            assert_eq!(l.quantas(), 1, "{chave}");
        }
        // o documento com o nome ou com o numero da nota sao palavras, e nao uma chave
        for palavras in [
            "11.222.333/0001-81 sao joao",
            "529.982.247-25 11222333000181 77",
        ] {
            l.definir_busca(palavras);
            assert!(l.quantas() > 0, "{palavras}");
        }
        l.definir_busca("zzz");
        assert!(l.sem_resultado());
        assert!(!l.vazia());
        assert!(ListaNfseRecebidas::nova(&[]).vazia());
    }

    #[test]
    fn a_contagem_usa_o_plural_certo_e_a_recarga_guarda_a_busca_e_o_filtro() {
        let mut l = lista();
        assert_eq!(l.contagem(), "4 notas");
        l.definir_filtro(FiltroNfseRecebidas::EmitidasFora);
        assert_eq!(l.contagem(), "1 de 4 notas");
        let um = ListaNfseRecebidas::nova(&[rec(
            &"1".repeat(50),
            Papel::Tomador,
            ("A", "11222333000181"),
            ("B", "52998224725"),
            "2026-10-03",
        )]);
        assert_eq!(um.contagem(), "1 nota");
        let nova = l.recarregada(&[]);
        assert_eq!(nova.filtro(), FiltroNfseRecebidas::EmitidasFora);
    }

    #[test]
    fn a_fila_le_o_cursor_do_titular_e_diz_a_ultima_busca() {
        let v = json!({"cursores": [
            {"ambiente": "producao", "documento": "11222333000181", "ult_nsu": "9", "espera_ate": null},
            {"ambiente": "restrita", "documento": "11222333000181", "ult_nsu": "4",
             "espera_ate": "2026-11-29T10:00:00-03:00"},
        ]});
        let f = FilaNfse::do_json(&v, "restrita", "11.222.333/0001-81");
        assert_eq!(f.ult_nsu, 4);
        let agora = DateTime::parse_from_rfc3339("2026-11-29T09:30:00-03:00")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(f.esperando(agora), f.espera_ate);
        // a espera acabou uma hora depois da busca: a busca foi as 09:00
        assert_eq!(
            f.texto_da_ultima_busca(),
            "Última busca com a fila em dia: 29/11/2026 09:00 (horário de Brasília)."
        );
        assert!(f.texto_da_espera(agora).unwrap().contains("até 10:00"));
        let depois = agora + chrono::Duration::hours(2);
        assert_eq!(f.esperando(depois), None);
        assert_eq!(f.texto_da_espera(depois), None);
        // sem cursor deste titular: nunca buscou
        let vazio = FilaNfse::do_json(&v, "restrita", "52998224725");
        assert_eq!(vazio, FilaNfse::default());
        assert_eq!(
            vazio.texto_da_ultima_busca(),
            "Ainda não buscou notas de serviço neste computador."
        );
        // fila andando (sem espera): diz que ha mais
        let andando = FilaNfse {
            ult_nsu: 50,
            espera_ate: None,
            nao_lida: false,
        };
        assert!(andando
            .texto_da_ultima_busca()
            .contains("havia mais notas na fila"));
    }

    #[test]
    fn o_aviso_da_numeracao_diz_o_que_fazer_em_palavras() {
        let a = AvisoDeNumeracao::de(&NumeracaoFora {
            serie: 1,
            maior: 1513,
            quantas: 2,
        });
        assert_eq!(a.proximo, 1514);
        let t = a.texto();
        assert!(t.contains("série 1, número 1513"), "{t}");
        assert!(
            t.contains("E0014") && t.contains("número 1514 ou maior"),
            "{t}"
        );
        assert!(t.contains("Há 2 notas assim"), "{t}");
        assert_eq!(a.botao(), "Continuar do número 1514");
        assert!(a.pergunta().contains("nº 1514"));
        let uma = AvisoDeNumeracao::de(&NumeracaoFora {
            serie: 1,
            maior: 7,
            quantas: 1,
        });
        assert!(!uma.texto().contains("Há "));
    }
}
