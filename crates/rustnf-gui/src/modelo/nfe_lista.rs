// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista das NF-e da pasta de notas: uma linha por nota com o texto da tela (data, numero e serie, destinatario com
//! o CPF mascarado, valor e situacao), a busca e o filtro por situacao, e a escolha "NFS-e | NF-e" que a tela Notas
//! lembra de uma vez para outra. Sem janela.

use rustnf_app::notas::nfe::{Registro, Situacao};
use rustnf_app::notas::{chave_dfe_da_busca, codigo_da_busca, sem_acento, Totais};
use serde::{Deserialize, Serialize};

use super::mascara::{
    decimal_para_dinheiro, documento_para_resumo, iso_para_data_br, limpar_documento, so_digitos,
};
use super::nfe_resultados::TEXTO_SEGUE_INUTILIZADA;

/// Qual documento a tela Notas mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EscolhaDeNotas {
    /// A NFS-e (nota de servico): o padrao de quem nunca escolheu.
    #[default]
    Nfse,
    /// A NF-e (venda de mercadoria).
    Nfe,
    /// A NFC-e (o cupom do caixa).
    Nfce,
    /// As NF-e recebidas (as compras: notas de fornecedor).
    Recebidas,
    /// As NFS-e recebidas (as notas de servico em que a empresa e' tomadora, intermediaria ou prestadora por outro sistema).
    NfseRecebidas,
}

impl EscolhaDeNotas {
    /// As escolhas, na ordem da tela.
    pub const TODAS: [EscolhaDeNotas; 5] = [
        Self::Nfse,
        Self::Nfe,
        Self::Nfce,
        Self::Recebidas,
        Self::NfseRecebidas,
    ];

    /// As escolhas que EMITEM nota (a Nova nota nao tem o que fazer com as recebidas).
    pub const DE_EMISSAO: [EscolhaDeNotas; 3] = [Self::Nfse, Self::Nfe, Self::Nfce];

    /// A escolha que a Nova nota mostra: as recebidas nao se emitem, entao a Nova nota cai na NFS-e (o padrao).
    #[must_use]
    pub fn da_emissao(self) -> Self {
        match self {
            Self::Recebidas | Self::NfseRecebidas => Self::Nfse,
            outra => outra,
        }
    }

    /// O rotulo do botao do seletor da tela Notas: o mesmo texto, mais curto, para as cinco opcoes caberem na linha.
    #[must_use]
    pub fn rotulo_do_seletor(self) -> &'static str {
        match self {
            Self::Nfe => "NF-e (mercadoria)",
            Self::Nfce => "NFC-e (cupom)",
            outra => outra.rotulo(),
        }
    }

    /// O rotulo do botao.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Nfse => "NFS-e (serviço)",
            Self::Nfe => "NF-e (venda de mercadoria)",
            Self::Nfce => "NFC-e (cupom do caixa)",
            Self::Recebidas => "Recebidas (compras)",
            Self::NfseRecebidas => "Serviços (recebidas)",
        }
    }
}

/// O nome do arquivo das preferencias, na pasta de notas.
pub const ARQUIVO_DE_PREFERENCIAS: &str = "preferencias.json";

/// Teto de leitura do arquivo: 64 KiB (ele tem uma linha).
pub const LIMITE_DAS_PREFERENCIAS: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct Preferencias {
    versao: u32,
    notas: EscolhaDeNotas,
}

/// Os bytes do arquivo das preferencias.
#[must_use]
pub fn codificar_escolha(escolha: EscolhaDeNotas) -> Vec<u8> {
    let mut texto = serde_json::to_string_pretty(&Preferencias {
        versao: 1,
        notas: escolha,
    })
    .unwrap_or_default();
    texto.push('\n');
    texto.into_bytes()
}

/// A escolha guardada; arquivo ilegivel ou de versao desconhecida e' ignorado (volta o padrao, sem erro na cara).
#[must_use]
pub fn decodificar_escolha(bytes: &[u8]) -> Option<EscolhaDeNotas> {
    let p: Preferencias = serde_json::from_slice(bytes).ok()?;
    (p.versao == 1).then_some(p.notas)
}

/// O filtro por situacao da NF-e.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FiltroNfe {
    /// Todas.
    #[default]
    Todas,
    /// So' as autorizadas.
    Autorizadas,
    /// So' as canceladas.
    Canceladas,
    /// As que ficaram sem resposta (pendentes e em contingencia EPEC).
    Pendentes,
    /// As denegadas.
    Denegadas,
}

impl FiltroNfe {
    /// Os filtros, na ordem da tela.
    pub const TODOS: [FiltroNfe; 5] = [
        Self::Todas,
        Self::Autorizadas,
        Self::Canceladas,
        Self::Pendentes,
        Self::Denegadas,
    ];

    /// O rotulo do filtro.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Todas => "Todas",
            Self::Autorizadas => "Autorizadas",
            Self::Canceladas => "Canceladas",
            Self::Pendentes => "Sem resposta",
            Self::Denegadas => "Denegadas",
        }
    }

    fn deixa_passar(self, s: Situacao) -> bool {
        match self {
            Self::Todas => true,
            Self::Autorizadas => s == Situacao::Autorizada,
            Self::Canceladas => s == Situacao::Cancelada,
            Self::Pendentes => matches!(s, Situacao::Pendente | Situacao::Epec),
            Self::Denegadas => s == Situacao::Denegada,
        }
    }
}

/// O rotulo da situacao de uma NF-e, em palavras de quem nao e' contador.
#[must_use]
pub fn rotulo_da_situacao(s: Situacao) -> &'static str {
    match s {
        Situacao::Autorizada => "Autorizada",
        Situacao::Cancelada => "Cancelada",
        Situacao::Denegada => "Uso denegado",
        Situacao::Pendente => "Sem resposta",
        Situacao::Epec => "Contingência EPEC",
        Situacao::Inutilizada => "Inutilizada",
    }
}

/// O rotulo da nota da pasta: o da situacao, menos a NFC-e emitida off-line e ainda por transmitir, que nao e' "sem
/// resposta" (nunca foi enviada). O mesmo na lista e no detalhe.
#[must_use]
pub fn rotulo_do_registro(r: &Registro) -> &'static str {
    if r.offline && r.situacao == Situacao::Pendente {
        "Sem internet (off-line)"
    } else {
        rotulo_da_situacao(r.situacao)
    }
}

/// A frase que explica o que aconteceu com a nota quando ela exige uma acao (a pendente, em EPEC, com
/// recusa na transmissao ou autorizada com a venda em outra NF-e); `None` nas demais.
#[must_use]
pub fn aviso_da_situacao(r: &Registro) -> Option<String> {
    match r.situacao {
        // a venda ja saiu em outra nota (EPEC): esta nunca se envia de novo
        Situacao::Epec if !r.substituida_por.is_empty() => Some(
            "A SEFAZ tem o EPEC desta nota, e a venda também saiu em outra NF-e. Só uma das duas pode ser transmitida: fale com o contador."
                .into(),
        ),
        Situacao::Pendente if !r.substituida_por.is_empty() => Some(
            "A venda saiu em outra NF-e, por EPEC, no lugar desta. Use Retomar: o programa só consulta esta nota e diz se é preciso cancelá-la e o que fazer com o número dela."
                .into(),
        ),
        Situacao::Autorizada if !r.substituida_por.is_empty() && r.epec_sem_resposta => Some(
            "A SEFAZ autorizou esta nota, e a mesma venda também está num EPEC ainda sem resposta, ou cuja nota a SEFAZ recusou. Use Retomar (ou corrija a recusada), e só cancele esta depois que a outra estiver resolvida. Se o número da outra estiver inutilizado, não cancele esta e fale com o contador."
                .into(),
        ),
        Situacao::Autorizada if !r.substituida_por.is_empty() => Some(
            "A SEFAZ autorizou esta nota, e a mesma venda também saiu em outra NF-e, por EPEC. Cancele esta."
                .into(),
        ),
        Situacao::Pendente if r.offline && r.recusa.is_empty() => Some(
            "A NFC-e foi emitida sem internet (contingência off-line) e ainda não foi transmitida à SEFAZ. O cupom entregue ao cliente vale, mas a nota tem prazo para ser transmitida: use Retomar (ou Fechar o caixa, no Caixa)."
                .into(),
        ),
        Situacao::Pendente | Situacao::Epec if r.recusa_de_inutilizado() => {
            Some(super::mascara::frase(TEXTO_SEGUE_INUTILIZADA))
        }
        Situacao::Pendente if !r.recusa.is_empty() => Some(format!(
            "A SEFAZ recusou esta nota na última transmissão ({}). Ela segue pendente até ser corrigida.",
            r.recusa
        )),
        Situacao::Pendente => Some(
            "A nota foi enviada, mas a resposta da SEFAZ não chegou: ela pode ou não ter sido autorizada. Use Retomar: o programa consulta esta mesma nota e, se a SEFAZ não a recebeu, reenvia a mesma, nunca uma nota nova."
                .into(),
        ),
        Situacao::Epec if !r.recusa.is_empty() => Some(format!(
            "A nota foi emitida em contingência (EPEC), e a SEFAZ do estado a recusou na transmissão ({}). O EPEC já está registrado, então ela se corrige com a mesma chave: use Corrigir e transmitir. O prazo é de 7 dias da emissão; depois dele, a SEFAZ bloqueia a contingência da empresa.",
            r.recusa.trim_end_matches('.')
        )),
        Situacao::Epec => Some(
            "A nota foi emitida em contingência (EPEC) e ainda não foi transmitida à SEFAZ do estado. Use Retomar para transmiti-la."
                .into(),
        ),
        Situacao::Denegada => Some(
            "A SEFAZ negou o uso desta nota: o número foi gasto e a nota não vale."
                .into(),
        ),
        _ => None,
    }
}

/// O que fazer com a nota, na linha da lista (o aviso inteiro fica no detalhe); `None` se nada se pede dela.
fn chamada_do_registro(r: &Registro) -> Option<&'static str> {
    aviso_da_situacao(r)?;
    match r.situacao {
        Situacao::Denegada => None,
        Situacao::Autorizada if r.epec_sem_resposta => {
            Some("O EPEC desta venda ainda não se resolveu: não cancele esta")
        }
        Situacao::Autorizada => Some("A venda saiu em outra NF-e: cancele esta"),
        Situacao::Epec if !r.substituida_por.is_empty() => {
            Some("A venda saiu em outra NF-e: fale com o contador")
        }
        _ if r.recusa_de_inutilizado() => {
            Some("A SEFAZ recusou, o número está inutilizado: fale com o contador")
        }
        Situacao::Epec if !r.recusa.is_empty() => {
            Some("A SEFAZ recusou: abra e use Corrigir e transmitir")
        }
        _ if r.offline => Some("Emitida sem internet: use Retomar"),
        _ => Some("Sem resposta: use Retomar"),
    }
}

/// Uma NF-e da lista, com os textos prontos para a tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaNfe {
    /// A chave de acesso (44 posicoes).
    pub chave: String,
    /// A data de emissao, `DD/MM/AAAA`.
    pub data: String,
    /// O numero da nota.
    pub numero: String,
    /// A serie.
    pub serie: String,
    /// O nome do destinatario (vazio se a nota nao o identifica).
    pub destinatario: String,
    /// O documento do destinatario: CPF mascarado, CNPJ inteiro e formatado.
    pub documento: String,
    /// O valor da nota, em dinheiro brasileiro.
    pub valor: String,
    /// A situacao.
    pub situacao: Situacao,
    /// O ambiente em que a nota foi emitida: `producao` ou `homologacao`.
    pub producao: bool,
    /// O que aconteceu com a nota e o que fazer, quando exige acao.
    pub aviso: Option<String>,
    /// O `aviso` em poucas palavras, para a linha da lista.
    pub chamada: Option<&'static str>,
    /// A NFC-e emitida em contingencia off-line, ainda por transmitir.
    pub offline: bool,
    /// O rotulo da situacao: o da tabela, ou "Sem internet" para a off-line pendente.
    pub rotulo: &'static str,
    /// A venda saiu em outra NF-e, por EPEC: a retomada so' consulta esta, nunca a envia.
    pub trocada: bool,
    nome: String,
    numeros: String,
    doc: String,
    dia: String,
}

impl LinhaNfe {
    /// A linha de um registro do indice.
    #[must_use]
    pub fn do_registro(r: &Registro) -> Self {
        let documento = if limpar_documento(&r.destinatario_documento).is_empty() {
            String::new()
        } else {
            documento_para_resumo(&r.destinatario_documento)
        };
        Self {
            chave: r.chave.clone(),
            data: r
                .emissao
                .get(..10)
                .map_or_else(|| r.emissao.clone(), iso_para_data_br),
            numero: r.numero.clone(),
            serie: r.serie.clone(),
            destinatario: r.destinatario_nome.trim().to_string(),
            documento,
            valor: decimal_para_dinheiro(&r.valor),
            situacao: r.situacao,
            producao: r.ambiente == "producao",
            aviso: aviso_da_situacao(r),
            chamada: chamada_do_registro(r),
            offline: r.offline && r.situacao == Situacao::Pendente,
            rotulo: rotulo_do_registro(r),
            trocada: !r.substituida_por.is_empty(),
            nome: sem_acento(&r.destinatario_nome),
            numeros: so_digitos(&r.numero, 9),
            doc: limpar_documento(&r.destinatario_documento),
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
            self.nome.contains(p.as_str())
                || (!codigo.is_empty() && (self.doc.contains(&codigo) || self.numeros == codigo))
        })
    }
}

/// As notas que o botao Retomar vai tratar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ARetomar {
    /// Todas as que estao sem resposta ou em contingencia.
    pub total: usize,
    /// Destas, as que a venda ja saiu em outra NF-e: so' se consultam.
    pub trocadas: usize,
}

impl ARetomar {
    /// O que o Retomar faz com elas, para a pessoa ler antes de tocar no botao.
    #[must_use]
    pub fn o_que_faz(self) -> &'static str {
        const REENVIA: &str = "Retomar consulta cada uma pela mesma chave e, só se a SEFAZ não a recebeu, reenvia a mesma nota: nunca cria uma nota nova no lugar.";
        match self.trocadas {
            0 => REENVIA,
            t if t == self.total => "A venda já saiu em outra NF-e: Retomar só consulta pela mesma chave, nunca reenvia, e diz o que falta fazer.",
            _ => "Retomar consulta cada uma pela mesma chave e, só se a SEFAZ não a recebeu, reenvia a mesma nota: nunca cria uma nota nova no lugar. A que teve a venda emitida em outra NF-e ele só consulta, e diz o que falta fazer.",
        }
    }
}

/// A lista das NF-e da pasta, com a busca e o filtro.
#[derive(Debug, Clone, Default)]
pub struct ListaNfe {
    linhas: Vec<LinhaNfe>,
    /// Os registros do indice, na mesma ordem das linhas (para os totais).
    registros: Vec<Registro>,
    /// Os totais das que valem; as de teste ficam a parte.
    totais: Totais,
    totais_de_teste: Totais,
    busca: String,
    filtro: FiltroNfe,
    visiveis: Vec<usize>,
}

impl ListaNfe {
    /// A lista dos registros do indice, da nota mais recente para a mais antiga (data, depois chave).
    #[must_use]
    pub fn nova(registros: &[Registro]) -> Self {
        let mut ordem: Vec<&Registro> = registros.iter().collect();
        ordem.sort_by(|a, b| (&b.emissao, &b.chave).cmp(&(&a.emissao, &a.chave)));
        let mut l = Self {
            linhas: ordem.iter().map(|r| LinhaNfe::do_registro(r)).collect(),
            registros: ordem.into_iter().cloned().collect(),
            ..Self::default()
        };
        l.refazer();
        l
    }

    /// A lista nova com a busca e o filtro que a antiga tinha.
    #[must_use]
    pub fn recarregada(&self, registros: &[Registro]) -> Self {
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
        // uma chave colada (ou o comeco dela, 20 posicoes ou mais) acha a nota pela chave
        let chave = chave_dfe_da_busca(&self.busca);
        self.visiveis = self
            .linhas
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                self.filtro.deixa_passar(l.situacao) && l.casa(&palavras, chave.as_deref())
            })
            .map(|(i, _)| i)
            .collect();
        let (teste, valem): (Vec<&Registro>, Vec<&Registro>) = self
            .visiveis
            .iter()
            .filter_map(|i| self.registros.get(*i))
            .partition(|r| r.ambiente == "homologacao");
        self.totais = Totais::da_nfe(valem);
        self.totais_de_teste = Totais::da_nfe(teste);
    }

    /// Os totais das notas que a lista mostra (busca e filtro ja aplicados).
    #[must_use]
    pub fn totais(&self) -> Totais {
        self.totais
    }

    /// A frase dos totais, com as notas de teste a parte.
    #[must_use]
    pub fn frase_dos_totais(&self) -> String {
        self.totais.frase_com_teste(&self.totais_de_teste)
    }

    /// Muda o texto da busca.
    pub fn definir_busca(&mut self, busca: &str) {
        if self.busca != busca {
            self.busca = busca.to_string();
            self.refazer();
        }
    }

    /// Muda o filtro.
    pub fn definir_filtro(&mut self, filtro: FiltroNfe) {
        if self.filtro != filtro {
            self.filtro = filtro;
            self.refazer();
        }
    }

    /// O filtro.
    #[must_use]
    pub fn filtro(&self) -> FiltroNfe {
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

    /// A pasta nao tem NF-e.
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
    pub fn linha(&self, i: usize) -> Option<&LinhaNfe> {
        self.visiveis.get(i).and_then(|k| self.linhas.get(*k))
    }

    /// Quantas notas estao sem resposta (pendentes ou em EPEC): o que o botao Retomar vai tratar.
    #[must_use]
    pub fn a_resolver(&self) -> ARetomar {
        let mut a = ARetomar::default();
        for l in &self.linhas {
            if matches!(l.situacao, Situacao::Pendente | Situacao::Epec) {
                a.total += 1;
                a.trocadas += usize::from(l.trocada);
            }
        }
        a
    }

    /// "12 de 30 notas" ou "30 notas".
    #[must_use]
    pub fn contagem(&self) -> String {
        let (q, t) = (self.quantas(), self.total());
        let notas = |n: usize| if n == 1 { "nota" } else { "notas" };
        if q == t {
            format!("{t} {}", notas(t))
        } else {
            format!("{q} de {t} {}", notas(t))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_nota_trocada_por_um_epec_nao_manda_transmitir() {
        for situacao in [Situacao::Epec, Situacao::Pendente] {
            let mut r = Registro {
                situacao,
                ..Registro::default()
            };
            let comum = aviso_da_situacao(&r).unwrap();
            r.substituida_por = "k2".into();
            let trocada = aviso_da_situacao(&r).unwrap();
            assert!(trocada.contains("outra NF-e"), "{trocada}");
            assert!(!trocada.contains("reenvia") && !trocada.contains("para transmiti-la"));
            assert_ne!(comum, trocada);
        }
        let mut r = Registro {
            situacao: Situacao::Autorizada,
            ..Registro::default()
        };
        assert_eq!(aviso_da_situacao(&r), None);
        r.substituida_por = "k2".into();
        assert!(aviso_da_situacao(&r).unwrap().contains("Cancele esta"));
        // na linha da lista tambem: retomar nao resolve a autorizada
        let chamada = LinhaNfe::do_registro(&r).chamada.unwrap();
        assert!(chamada.contains("cancele esta"), "{chamada}");
        r.situacao = Situacao::Pendente;
        let chamada = LinhaNfe::do_registro(&r).chamada.unwrap();
        assert!(chamada.contains("use Retomar"), "{chamada}");
        r.situacao = Situacao::Autorizada;
        r.epec_sem_resposta = true;
        assert!(!aviso_da_situacao(&r).unwrap().contains("Cancele esta"));
        let chamada = LinhaNfe::do_registro(&r).chamada.unwrap();
        assert!(chamada.contains("não cancele esta"), "{chamada}");
        r.epec_sem_resposta = false;
        r.situacao = Situacao::Epec;
        let chamada = LinhaNfe::do_registro(&r).chamada.unwrap();
        assert!(!chamada.contains("Retomar"), "{chamada}");
        r.situacao = Situacao::Denegada;
        assert_eq!(LinhaNfe::do_registro(&r).chamada, None);
    }

    #[test]
    fn a_nota_em_epec_recusada_manda_corrigir() {
        let mut r = reg("k", "3", "2026-11-27", "A", "", Situacao::Epec);
        assert!(aviso_da_situacao(&r).unwrap().contains("Use Retomar"));
        r.recusa = "cStat 611: GTIN invalido".into();
        let aviso = aviso_da_situacao(&r).unwrap();
        assert!(
            aviso.contains("(cStat 611: GTIN invalido)") && aviso.contains("Corrigir e transmitir"),
            "{aviso}"
        );
        let chamada = LinhaNfe::do_registro(&r).chamada.unwrap();
        assert!(chamada.contains("Corrigir e transmitir"), "{chamada}");
        // com o numero inutilizado, corrigir nao adianta, nem na off-line
        let mut inutilizada = r.clone();
        inutilizada.recusa = "cStat 206: NF-e inutilizada".into();
        for s in [Situacao::Epec, Situacao::Pendente] {
            inutilizada.situacao = s;
            inutilizada.offline = s == Situacao::Pendente;
            let aviso = aviso_da_situacao(&inutilizada).unwrap();
            let chamada = LinhaNfe::do_registro(&inutilizada).chamada.unwrap();
            for t in [aviso.as_str(), chamada] {
                assert!(
                    t.contains("contador") && !t.to_lowercase().contains("corrigi"),
                    "{t}"
                );
            }
        }
        // a que tem outro EPEC no lugar dela nao se transmite
        r.substituida_por = "k2".into();
        assert!(!aviso_da_situacao(&r).unwrap().contains("Corrigir"));
    }

    #[test]
    fn a_nfce_off_line_por_transmitir_nao_e_sem_resposta() {
        let mut r = reg("k", "3", "2026-11-27", "A", "", Situacao::Pendente);
        assert_eq!(rotulo_do_registro(&r), "Sem resposta");
        r.offline = true;
        assert_eq!(rotulo_do_registro(&r), "Sem internet (off-line)");
        r.situacao = Situacao::Autorizada;
        assert_eq!(rotulo_do_registro(&r), "Autorizada");
    }

    fn reg(chave: &str, numero: &str, dia: &str, nome: &str, doc: &str, s: Situacao) -> Registro {
        Registro {
            chave: chave.into(),
            serie: "1".into(),
            numero: numero.into(),
            emissao: format!("{dia}T09:00:00-03:00"),
            valor: "1234.50".into(),
            ambiente: "homologacao".into(),
            situacao: s,
            destinatario_documento: doc.into(),
            destinatario_nome: nome.into(),
            ..Registro::default()
        }
    }

    fn tres() -> Vec<Registro> {
        vec![
            reg(
                "35261011222333000181550010000000011000000011",
                "1",
                "2026-10-01",
                "Maria da Conceição",
                "52998224725",
                Situacao::Autorizada,
            ),
            reg(
                "35261011222333000181550010000000021000000022",
                "2",
                "2026-10-03",
                "Padaria Estrela",
                "11222333000181",
                Situacao::Cancelada,
            ),
            reg(
                "35261011222333000181550010000000031000000033",
                "3",
                "2026-10-02",
                "",
                "",
                Situacao::Pendente,
            ),
        ]
    }

    #[test]
    fn a_trocada_por_um_epec_nao_se_anuncia_como_reenvio() {
        let mut notas = tres();
        let comum = ListaNfe::nova(&notas).a_resolver();
        assert_eq!((comum.total, comum.trocadas), (1, 0));
        assert!(comum.o_que_faz().contains("reenvia a mesma nota"));
        let i = notas
            .iter()
            .position(|r| r.situacao == Situacao::Pendente)
            .unwrap();
        notas[i].substituida_por = "k2".into();
        let so_trocada = ListaNfe::nova(&notas).a_resolver();
        assert_eq!((so_trocada.total, so_trocada.trocadas), (1, 1));
        assert!(so_trocada.o_que_faz().contains("nunca reenvia"));
        let mut outra = notas[i].clone();
        outra.substituida_por.clear();
        outra.chave.push('9');
        notas.push(outra);
        let as_duas = ListaNfe::nova(&notas).a_resolver();
        assert_eq!((as_duas.total, as_duas.trocadas), (2, 1));
        assert!(as_duas.o_que_faz().contains("ele só consulta"));
    }

    #[test]
    fn a_lista_vem_da_mais_recente_e_mascara_o_cpf() {
        let l = ListaNfe::nova(&tres());
        assert_eq!(l.total(), 3);
        let n: Vec<_> = (0..3).map(|i| l.linha(i).unwrap().numero.clone()).collect();
        assert_eq!(n, ["2", "3", "1"]);
        let maria = l.linha(2).unwrap();
        assert_eq!(maria.data, "01/10/2026");
        assert_eq!(maria.valor, "1.234,50");
        assert!(maria.documento.starts_with("***."), "{}", maria.documento);
        assert!(!maria.documento.contains("52998"), "{}", maria.documento);
        assert_eq!(l.linha(0).unwrap().documento, "11.222.333/0001-81");
    }

    #[test]
    fn a_busca_acha_por_nome_sem_acento_documento_numero_e_chave() {
        let mut l = ListaNfe::nova(&tres());
        l.definir_busca("conceicao");
        assert_eq!(l.quantas(), 1);
        l.definir_busca("52998224725");
        assert_eq!(l.quantas(), 1);
        l.definir_busca("35261011222333000181550010000000021");
        assert_eq!(l.quantas(), 1);
        // o numero com o documento passa de 20 algarismos, mas sao palavras
        let (numero, doc) = ("000000123", "11222333000181");
        let (dia, s) = ("2026-10-04", Situacao::Autorizada);
        let outra = reg(&"9".repeat(44), numero, dia, "Loja Nova", doc, s);
        let mut l = ListaNfe::nova(&[outra]);
        for busca in [format!("{numero} {doc}"), format!("{doc} {numero}")] {
            l.definir_busca(&busca);
            assert_eq!(l.quantas(), 1, "{busca}");
        }
        l.definir_busca("nada disso");
        assert!(l.sem_resultado());
    }

    #[test]
    fn a_busca_acha_o_cnpj_e_a_chave_com_letras() {
        let chave = "35261012ABC34501DE35550010000000041000000044";
        let mut notas = tres();
        let (dia, s) = ("2026-10-04", Situacao::Autorizada);
        notas.push(reg(chave, "4", dia, "Loja Nova", "12ABC34501DE35", s));
        let mut l = ListaNfe::nova(&notas);
        let em_grupos = rustnf::chave_dfe::formatar(chave).to_lowercase();
        for busca in [
            "12.ABC.345/01DE-35",
            "12abc345",
            chave,
            &em_grupos,
            &chave[..24],
        ] {
            l.definir_busca(busca);
            assert_eq!(l.quantas(), 1, "{busca}");
            assert_eq!(l.linha(0).unwrap().numero, "4", "{busca}");
        }
        // os mesmos algarismos com outras letras sao outra empresa
        l.definir_busca("12XYZ34501WK35");
        assert!(l.sem_resultado());
    }

    #[test]
    fn o_filtro_separa_as_situacoes_e_a_pendente_tem_o_que_fazer() {
        let mut l = ListaNfe::nova(&tres());
        l.definir_filtro(FiltroNfe::Pendentes);
        assert_eq!(l.quantas(), 1);
        let p = l.linha(0).unwrap();
        assert_eq!(p.situacao, Situacao::Pendente);
        assert!(p.aviso.as_deref().unwrap().contains("Retomar"));
        assert_eq!(l.a_resolver().total, 1);
        l.definir_filtro(FiltroNfe::Canceladas);
        assert_eq!(l.linha(0).unwrap().numero, "2");
        assert_eq!(l.contagem(), "1 de 3 notas");
    }

    #[test]
    fn recarregar_mantem_a_busca_e_o_filtro() {
        let mut l = ListaNfe::nova(&tres());
        l.definir_busca("padaria");
        l.definir_filtro(FiltroNfe::Canceladas);
        let nova = l.recarregada(&tres());
        assert_eq!(nova.quantas(), 1);
        assert_eq!(nova.filtro(), FiltroNfe::Canceladas);
    }

    #[test]
    fn a_escolha_de_notas_e_lembrada_e_arquivo_ruim_e_ignorado() {
        assert_eq!(EscolhaDeNotas::default(), EscolhaDeNotas::Nfse);
        let b = codificar_escolha(EscolhaDeNotas::Nfe);
        assert_eq!(decodificar_escolha(&b), Some(EscolhaDeNotas::Nfe));
        assert_eq!(decodificar_escolha(b"nao e json"), None);
        assert_eq!(
            decodificar_escolha(br#"{"versao":9,"notas":"nfe"}"#),
            None,
            "versao desconhecida"
        );
    }

    #[test]
    fn as_nfse_recebidas_sao_lembradas_e_a_nova_nota_cai_na_nfse() {
        let b = codificar_escolha(EscolhaDeNotas::NfseRecebidas);
        assert_eq!(decodificar_escolha(&b), Some(EscolhaDeNotas::NfseRecebidas));
        assert!(String::from_utf8(b).unwrap().contains("\"nfserecebidas\""));
        assert_eq!(
            EscolhaDeNotas::NfseRecebidas.rotulo(),
            "Serviços (recebidas)"
        );
        assert_eq!(
            EscolhaDeNotas::NfseRecebidas.da_emissao(),
            EscolhaDeNotas::Nfse
        );
        assert!(!EscolhaDeNotas::DE_EMISSAO.contains(&EscolhaDeNotas::NfseRecebidas));
        // as NF-e recebidas seguem como eram: o rotulo e a ordem do seletor
        assert_eq!(
            EscolhaDeNotas::TODAS,
            [
                EscolhaDeNotas::Nfse,
                EscolhaDeNotas::Nfe,
                EscolhaDeNotas::Nfce,
                EscolhaDeNotas::Recebidas,
                EscolhaDeNotas::NfseRecebidas
            ]
        );
    }

    #[test]
    fn o_seletor_usa_o_texto_curto_para_as_cinco_opcoes_caberem_na_linha() {
        let letras: usize = EscolhaDeNotas::TODAS
            .iter()
            .map(|e| e.rotulo_do_seletor().chars().count())
            .sum();
        // as quatro opcoes de antes somavam 82 letras e cabiam numa janela de 1500 px; as cinco ficam em 84
        assert!(letras <= 84, "{letras}");
        assert_eq!(EscolhaDeNotas::Nfe.rotulo_do_seletor(), "NF-e (mercadoria)");
        assert_eq!(EscolhaDeNotas::Nfce.rotulo_do_seletor(), "NFC-e (cupom)");
        assert_eq!(
            EscolhaDeNotas::Nfse.rotulo_do_seletor(),
            EscolhaDeNotas::Nfse.rotulo()
        );
        // o rotulo longo segue para o resto da interface
        assert_eq!(EscolhaDeNotas::Nfe.rotulo(), "NF-e (venda de mercadoria)");
    }

    #[test]
    fn as_recebidas_sao_lembradas_e_a_nova_nota_cai_na_nfse() {
        let b = codificar_escolha(EscolhaDeNotas::Recebidas);
        assert_eq!(decodificar_escolha(&b), Some(EscolhaDeNotas::Recebidas));
        assert!(String::from_utf8(b).unwrap().contains("\"recebidas\""));
        assert_eq!(EscolhaDeNotas::Recebidas.rotulo(), "Recebidas (compras)");
        assert_eq!(EscolhaDeNotas::Recebidas.da_emissao(), EscolhaDeNotas::Nfse);
        assert_eq!(EscolhaDeNotas::Nfce.da_emissao(), EscolhaDeNotas::Nfce);
        assert!(!EscolhaDeNotas::DE_EMISSAO.contains(&EscolhaDeNotas::Recebidas));
        // o arquivo das tres escolhas antigas continua valendo
        for antiga in ["nfse", "nfe", "nfce"] {
            let texto = format!(r#"{{"versao":1,"notas":"{antiga}"}}"#);
            assert!(decodificar_escolha(texto.as_bytes()).is_some(), "{antiga}");
        }
    }
}
