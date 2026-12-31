// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a conferencia e a emissao da NF-e dizem, como tipo da tela e em portugues comum: os erros e avisos da montagem
//! (`rustnf_app::nfe::montar_pedido`) viram pendencias com o que fazer e o passo onde se corrige, e o desfecho do envio
//! (autorizada, rejeitada, sem resposta, SEFAZ fora do ar, recusada antes de enviar, EPEC) vira texto com o que fazer.
//! Nenhuma frase leva caminho de arquivo, senha, XML assinado nem detalhe de rede. Sem janela.

use rustnf::nfe::montagem::{Aviso, Mudanca, TipoAviso};
use rustnf::nfe::sefaz::{Desfecho, DesfechoEvento};
use rustnf::nfe::Decimal;
use rustnf_app::erro::Erro;
use rustnf_app::nfe::{
    numero_inutilizado, numero_ja_usado, AvisoDaPasta, Emitida, Montado, Registrado,
};
use rustnf_app::notas::nfe::Situacao;

use super::mascara::{decimal_para_dinheiro, frase};
use super::nfe_eventos::{motivo_da_pasta, texto_das_duas_notas};
use super::nfe_guia::{avisos_da_previsao, GuiaSefaz};
use super::nfe_nova::{PassoNfe, PendenciaNfe};
use super::nfe_resultados::{TEXTO_EPEC_SEM_NOTA, TEXTO_SEGUE_INUTILIZADA};

/// Quanto tempo a NF-e em EPEC tem para ser transmitida a SEFAZ da UF depois do EPEC: 168 horas (MOC 7.00, Visao Geral,
/// 3.3.6, como a retomada da aplicacao anota).
pub const HORAS_PARA_TRANSMITIR_O_EPEC: u32 = 168;

/// Um aviso da montagem: nao impede a nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoNfe {
    /// O produto (posicao na lista, a partir de 0), se o aviso e' de um deles.
    pub item: Option<usize>,
    /// O passo onde se ajusta.
    pub passo: PassoNfe,
    /// O que e'.
    pub texto: String,
}

/// O que a conferencia achou.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConferenciaNfe {
    /// O que impede o envio.
    pub erros: Vec<PendenciaNfe>,
    /// O que merece atencao.
    pub avisos: Vec<AvisoNfe>,
    /// O total da nota, em dinheiro brasileiro (vazio se nao montou).
    pub total: String,
    /// Os impostos que a montagem calculou: nome e valor, so' os que tem valor.
    pub impostos: Vec<(String, String)>,
    /// O numero da nota (o da pasta de notas, ainda nao gasto).
    pub numero: u64,
    /// A serie.
    pub serie: String,
    /// As datas dos proximos dias em que esta nota passa a ser recusada, em frases (`nfe_guia::avisos_da_previsao`).
    pub previsao: Vec<String>,
}

impl ConferenciaNfe {
    /// Pode enviar: montou e nao ha erro.
    #[must_use]
    pub fn limpa(&self) -> bool {
        self.erros.is_empty() && !self.total.is_empty()
    }

    /// A conferencia com a previsao das proximas datas, so' na nota que passa hoje: na recusada, a recusa de hoje
    /// esconde as das proximas datas, e `previsao` nem e' chamada. A previsao e' aviso: se ela falhar, a conferencia
    /// continua valendo sem ela.
    #[must_use]
    pub fn com_previsao(mut self, previsao: impl FnOnce() -> Result<Vec<Mudanca>, Erro>) -> Self {
        if self.limpa() {
            if let Ok(m) = previsao() {
                self.previsao = avisos_da_previsao(&m);
            }
        }
        self
    }
}

/// Os impostos do `ICMSTot` e o do `ISTot` que a tela mostra, com o nome de quem vende.
const IMPOSTOS: [(&str, &str); 9] = [
    ("vICMS", "ICMS"),
    ("vICMSUFDest", "ICMS para o estado do cliente (DIFAL)"),
    (
        "vFCPUFDest",
        "Fundo de combate à pobreza do estado do cliente",
    ),
    ("vST", "ICMS cobrado por substituição"),
    ("vIPI", "IPI"),
    ("vIS", "Imposto Seletivo"),
    ("vPIS", "PIS"),
    ("vCOFINS", "COFINS"),
    ("vTotTrib", "Tributos aproximados"),
];

/// Os totais do `IBSCBSTot` que a tela mostra, com o nome de quem vende: (caminho no grupo, nome).
const IBS_E_CBS: [(&str, &str); 2] = [("gCBS/vCBS", "CBS"), ("gIBS/vIBS", "IBS")];

/// Os impostos do `ICMSTot` mais a CBS e o IBS do `IBSCBSTot` lido do XML montado (o mapa de totais da montagem so' traz
/// o `ICMSTot`), antes dos tributos aproximados. XML que nao se le ou sem o grupo: a lista fica como veio.
pub(crate) fn com_ibs_e_cbs(
    mut impostos: Vec<(String, String)>,
    xml: &str,
) -> Vec<(String, String)> {
    let Ok(n) = rustnf::nfe::ler(xml.as_bytes()) else {
        return impostos;
    };
    let Some(g) = n.total.ibscbs_tot else {
        return impostos;
    };
    let mut pos = impostos
        .iter()
        .position(|(nome, _)| nome == "Tributos aproximados")
        .unwrap_or(impostos.len());
    for (tag, nome) in IBS_E_CBS {
        // o XML montado ja' leva 2 casas (`TDec_1302`)
        let v = g.valor(tag);
        if v == Decimal::ZERO {
            continue;
        }
        impostos.insert(
            pos,
            ((*nome).to_string(), decimal_para_dinheiro(&v.to_string())),
        );
        pos += 1;
    }
    impostos
}

/// A conferencia de uma montagem.
#[must_use]
pub fn conferencia(r: Result<Montado, Erro>) -> ConferenciaNfe {
    match r {
        Ok(m) => {
            let impostos = IMPOSTOS
                .iter()
                .filter_map(|(tag, nome)| {
                    let v = m.totais.get(*tag)?;
                    if v.trim_matches(['0', '.']).is_empty() {
                        None
                    } else {
                        Some(((*nome).to_string(), decimal_para_dinheiro(v)))
                    }
                })
                .collect();
            let impostos = com_ibs_e_cbs(impostos, &m.xml);
            ConferenciaNfe {
                erros: Vec::new(),
                avisos: m.avisos.iter().map(aviso).collect(),
                total: m
                    .totais
                    // o que o cliente paga: com o Imposto Seletivo, a CBS e o IBS cobrados por fora, e' o vNFTot
                    .get("vNFTot")
                    .or_else(|| m.totais.get("vNF"))
                    .map(|v| decimal_para_dinheiro(v))
                    .unwrap_or_default(),
                impostos,
                numero: m.numero,
                serie: m.serie,
                previsao: Vec::new(),
            }
        }
        Err(e) => ConferenciaNfe {
            erros: erros_da_recusa(&e),
            ..ConferenciaNfe::default()
        },
    }
}

fn aviso(a: &Aviso) -> AvisoNfe {
    let item = a.item.map(|i| i.saturating_sub(1));
    let (passo, texto) = match a.tipo {
        TipoAviso::PisCofinsRegime => (
            PassoNfe::OQueVendeu,
            format!(
                "O PIS ou a COFINS não combina com o regime da empresa: {} Confira nos detalhes fiscais do produto.",
                frase(&a.mensagem)
            ),
        ),
        TipoAviso::CfopForaDaTabela => (
            PassoNfe::OQueVendeu,
            format!(
                "O CFOP não está na tabela do Portal da NF-e ou está fora de vigência: {} A SEFAZ da sua UF decide se aceita.",
                frase(&a.mensagem)
            ),
        ),
        TipoAviso::NcmForaDaTabela => (
            PassoNfe::OQueVendeu,
            format!(
                "O NCM não está na tabela do programa: {} Use \"Buscar NCM\" no produto para conferir o código.",
                frase(&a.mensagem)
            ),
        ),
        TipoAviso::SemImpostoSeletivo => (
            PassoNfe::OQueVendeu,
            format!(
                "O produto está na lista do Imposto Seletivo e a nota vai sem essa informação: {} Responda no cartão do produto.",
                frase(&a.mensagem)
            ),
        ),
        _ => (PassoNfe::OQueVendeu, frase(&a.mensagem)),
    };
    AvisoNfe { item, passo, texto }
}

/// O erro de uma recusa (antes de enviar) em pendencias: cada rejeicao que a biblioteca lista vira uma.
#[must_use]
pub fn erros_da_recusa(e: &Erro) -> Vec<PendenciaNfe> {
    if let Erro::Conflito(m) = e {
        let chave = "esta chave de idempotencia ja emitiu a nota";
        if m.contains(chave) {
            return vec![PendenciaNfe {
                passo: PassoNfe::Conferir,
                item: None,
                mensagem: frase(&m.replace(chave, &format!("esta venda {JA_TEM_NOTA}: a"))),
                como_resolver:
                    "Veja a situação dela em Notas: se ela vale ou espera a SEFAZ (Retomar), outro envio seria uma segunda nota; se não vale (denegada, cancelada ou recusada), fale com o contador. Outra venda se faz numa nota nova, em branco."
                        .into(),
            }];
        }
    }
    let texto = match e {
        Erro::Recusa { mensagem, .. } => mensagem.clone(),
        outro => outro.mensagem(),
    };
    let mut lista: Vec<PendenciaNfe> = texto
        .split("; ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(traduzir)
        .collect();
    lista.dedup();
    if lista.is_empty() {
        lista.push(PendenciaNfe {
            passo: PassoNfe::Conferir,
            item: None,
            mensagem: "A conferência não aceitou o pedido.".into(),
            como_resolver: "Volte e confira cada passo.".into(),
        });
    }
    lista
}

/// O codigo da rejeicao no comeco do texto (`741-Rejeicao: ...`).
fn codigo_do(texto: &str) -> Option<&str> {
    let (cod, resto) = texto.split_once('-')?;
    (cod.len() >= 3
        && cod.len() <= 4
        && cod.bytes().all(|b| b.is_ascii_digit())
        && resto.starts_with("Rejei"))
    .then_some(cod)
}

/// O texto sem o codigo e sem o "Rejeicao:".
fn sem_codigo(texto: &str) -> String {
    let t = match codigo_do(texto) {
        Some(c) => &texto[c.len() + 1..],
        None => texto,
    };
    let t = t
        .strip_prefix("Rejeicao:")
        .or_else(|| t.strip_prefix("Rejeição:"))
        .unwrap_or(t);
    frase(t)
}

/// O que fazer depois da recusa: sem orientacao propria, corrigir no passo do motivo; com ela, quando o caminho e'
/// corrigir, so' o passo e o numero (o que corrigir a orientacao ja' diz); quando nao e', nada (a orientacao diz o
/// caminho, e o numero pode nao estar livre: duplicidade, consumo indevido).
fn o_que_fazer_na_rejeicao(guia: Option<&GuiaSefaz>, passo: PassoNfe, numero: &str) -> String {
    match guia {
        None => format!(
            "A SEFAZ não aceitou a nota. Corrija o que ela apontou (passo \"{}\") e envie de novo: o número {numero} continua livre.",
            passo.titulo()
        ),
        Some(g) if g.corrige() => format!(
            "Corrija no passo \"{}\" e envie de novo: o número {numero} continua livre.",
            passo.titulo()
        ),
        Some(_) => String::new(),
    }
}

/// O passo onde o assunto se resolve, pelas palavras do texto.
fn passo_do(texto: &str) -> PassoNfe {
    let t = texto.to_lowercase();
    let tem = |ps: &[&str]| ps.iter().any(|p| t.contains(p));
    if tem(&["emit", "[nfe]", "configura"]) {
        PassoNfe::Conferir
    } else if tem(&[
        "dest",
        "indiedest",
        "indfinal",
        "inscricao estadual",
        "cpf",
        "cnpj do dest",
    ]) {
        PassoNfe::ParaQuem
    } else if tem(&["pag", "dup", "cobr", "fatura", "troco"]) {
        PassoNfe::ComoRecebeu
    } else if tem(&["transp", "frete", "veic", "vol"]) {
        PassoNfe::ComoEntrega
    } else {
        PassoNfe::OQueVendeu
    }
}

fn traduzir(texto: &str) -> PendenciaNfe {
    let t = texto.to_lowercase();
    let passo = passo_do(texto);
    let mensagem = sem_codigo(texto);
    let como: String = if t.contains("pendente") {
        "Retome as notas pendentes (Notas, aba NF-e, Retomar) para saber o que a SEFAZ fez antes de emitir outra.".into()
    } else if t.contains("ja foi gasto") || t.contains("foi inutilizado") {
        "O número será o próximo livre: tente de novo.".into()
    } else if codigo_do(texto) == Some("1013") {
        "O produto está na lista do Imposto Seletivo: diga no cartão dele se você revende ou se fabrica. O produtor rural com CNPJ, que é dispensado, emite pelo pedido em JSON com \"produtor_rural\" no emitente.".into()
    } else if t.contains("ncm") {
        "Confira o NCM do produto (8 dígitos) na tabela da Receita.".into()
    } else if t.contains("cfop") {
        "Abra os detalhes fiscais do produto e confira o CFOP e o ICMS.".into()
    } else if t.contains("ie") && t.contains("dest") {
        "Confira a inscrição estadual do cliente e se ele é contribuinte.".into()
    } else if let Some(c) = codigo_do(texto) {
        format!(
            "Corrija o ponto indicado no passo \"{}\" e confira de novo (regra {c} da SEFAZ).",
            passo.titulo()
        )
    } else {
        format!(
            "Corrija o ponto indicado no passo \"{}\" e confira de novo.",
            passo.titulo()
        )
    };
    PendenciaNfe {
        passo,
        item: None,
        mensagem,
        como_resolver: como,
    }
}

/// Como terminou o envio (ou o EPEC) de uma NF-e.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesfechoNfeEmissao {
    /// A SEFAZ autorizou.
    Autorizada {
        /// A chave de acesso.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O protocolo de autorizacao.
        protocolo: String,
        /// A nota ficou guardada na pasta como autorizada.
        guardada: bool,
        /// A resposta se perdeu e a consulta achou a nota (sem nota nova).
        recuperada: bool,
        /// Os avisos da montagem.
        avisos: Vec<String>,
    },
    /// A SEFAZ recusou. O numero voltou a ficar livre.
    Rejeitada {
        /// O codigo da SEFAZ.
        cstat: String,
        /// O motivo, como a SEFAZ escreveu.
        motivo: String,
        /// O que fazer.
        o_que_fazer: String,
        /// O passo onde se corrige, pelo motivo.
        passo: PassoNfe,
        /// O numero que continua livre.
        numero: String,
        /// A orientacao da biblioteca para o codigo, quando ha.
        guia: Option<GuiaSefaz>,
    },
    /// A SEFAZ negou o uso da nota (denegada): o numero esta gasto e a nota nao vale.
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
    /// A venda pode ter saido em outra nota, ou esta nao sai mais por aqui: nada a retomar nem a reenviar, e a lista diz.
    ConfiraNaLista {
        /// A frase.
        texto: String,
        /// A venda e' a de outra nota: o formulario dela nao volta. `false` = ninguem sabe, e o que foi digitado fica.
        em_outra: bool,
    },
    /// Sem resposta: a nota PODE ter sido autorizada. Fica pendente na pasta e o caminho e' o Retomar.
    SemResposta {
        /// A chave da nota pendente.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O que dizer da outra nota da mesma venda (a que o EPEC substituiu).
        outra_nota: Option<&'static str>,
    },
    /// A SEFAZ disse que o servico esta parado (108 ou 109): nada foi processado. A nota fica pendente na pasta.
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
    /// A SEFAZ recusou, e a pasta nao gravou: a nota segue pendente nela, e outro envio seria outra nota da mesma venda.
    RecusaSemGravar {
        /// A chave da nota pendente.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O motivo da SEFAZ e o que fazer.
        texto: String,
    },
    /// Recusada antes de enviar (regra da biblioteca, pasta, certificado): nada saiu.
    Recusada {
        /// As pendencias.
        pendencias: Vec<PendenciaNfe>,
    },
    /// O EPEC foi registrado no Ambiente Nacional: a nota fica em contingencia e tem de ser transmitida depois.
    EpecRegistrado {
        /// A chave.
        chave: String,
        /// O numero.
        numero: String,
        /// A serie.
        serie: String,
        /// O protocolo do EPEC.
        protocolo: String,
        /// A pasta nao gravou o registro: o que fazer, e o motivo.
        aviso: Option<String>,
        /// A nota esta na pasta: e' por Retomar que se transmite.
        na_pasta: bool,
    },
    /// O EPEC foi recusado: a nota nao saiu e o numero ficou livre.
    EpecRecusado {
        /// O que aconteceu e o que fazer.
        texto: String,
    },
}

/// O que marca a recusa da venda que ja tem nota na pasta.
pub const JA_TEM_NOTA: &str = "já tem nota na pasta";

/// A SEFAZ tem a chave com outro conteudo: o que dizer.
pub const OUTRO_CONTEUDO: &str = "A SEFAZ já tinha esta chave autorizada com OUTRO conteúdo: o XML que está na pasta não é o que vale. Baixe o autorizado no portal da SEFAZ com o certificado e não emita outra nota no lugar.";

/// O mesmo, para a nota em qualquer situacao.
pub const XML_DE_OUTRO: &str = "O XML que está na pasta não é o que a SEFAZ registrou com esta chave: baixe o que vale no portal da SEFAZ com o certificado.";

pub(super) const SEM_GRAVAR: &str = "O programa não conseguiu gravar o resultado na pasta das notas, e a nota segue nela como pendente: use Retomar.";
/// O mesmo na recusa, em que a nota tambem fica quando outra janela ja a tinha retomado.
const RECUSA_SEM_GRAVAR: &str = "A nota segue pendente na pasta das notas (o programa não conseguiu gravar a recusa, ou outra janela já tinha retomado a nota): use Retomar antes de enviar de novo.";

/// O motivo da denegada e, se a pasta nao gravou a resposta, o que fazer.
pub(super) fn denegada(motivo: &str, sem_gravar: bool) -> String {
    let motivo = frase(motivo);
    if sem_gravar {
        format!("{motivo} {SEM_GRAVAR}")
    } else {
        motivo
    }
}

/// O motivo da denegada que a retomada achou, com o aviso do XML que nao e' o dela.
#[must_use]
pub fn motivo_da_denegada(outro_conteudo: bool) -> String {
    com_o_xml_de_outro("A SEFAZ negou o uso desta nota.".into(), outro_conteudo)
}

fn com_o_xml_de_outro(texto: String, outro_conteudo: bool) -> String {
    if outro_conteudo {
        format!("{texto} {XML_DE_OUTRO}")
    } else {
        texto
    }
}

impl DesfechoNfeEmissao {
    /// O desfecho do que `emitir` devolveu.
    #[must_use]
    pub fn de(r: Result<Emitida, Erro>) -> Self {
        let e = match r {
            Ok(e) => e,
            Err(erro) => return Self::do_erro(&erro),
        };
        let (numero, serie) = (e.numero.to_string(), e.serie.clone());
        // a venda que tem outra nota: o que fazer com ela, em qualquer desfecho
        let outra_nota = e.duas_notas.map(texto_das_duas_notas);
        let com_a_outra = |t: String| match outra_nota {
            Some(o) => format!("{t} {o}"),
            None => t,
        };
        match &e.resultado.desfecho {
            Desfecho::Autorizada { protocolo, .. } => Self::Autorizada {
                chave: e.chave.clone(),
                numero,
                serie,
                protocolo: protocolo.clone(),
                guardada: e.situacao == Some(Situacao::Autorizada) && !e.resultado.outro_conteudo,
                recuperada: e.resultado.recuperada,
                avisos: (e.resultado.outro_conteudo.then(|| OUTRO_CONTEUDO.into()))
                    .into_iter()
                    .chain(
                        (e.resultado.outro_conteudo && e.sem_gravar()).then(|| SEM_GRAVAR.into()),
                    )
                    .chain(e.avisos.iter().map(|a| aviso(a).texto))
                    .chain(outra_nota.map(Into::into))
                    .collect(),
            },
            Desfecho::Rejeitada { motivo, .. } | Desfecho::NumeroJaUsado { motivo, .. }
                if e.recusa_sem_gravar() =>
            {
                Self::RecusaSemGravar {
                    chave: e.chave.clone(),
                    numero,
                    serie,
                    texto: com_a_outra(format!("{} {RECUSA_SEM_GRAVAR}", frase(motivo))),
                }
            }
            // o EPEC existe, e a nota dele nunca sera autorizada: nada a corrigir no formulario
            Desfecho::Rejeitada { cstat, motivo }
                if e.situacao == Some(Situacao::Epec) && numero_inutilizado(cstat) =>
            {
                Self::ConfiraNaLista {
                    texto: com_a_outra(format!(
                        "{} {}.",
                        frase(motivo),
                        frase(TEXTO_SEGUE_INUTILIZADA).trim_end_matches('.')
                    )),
                    em_outra: true,
                }
            }
            Desfecho::Rejeitada { cstat, motivo } => {
                let passo = passo_do(motivo);
                let guia = GuiaSefaz::de(cstat, motivo);
                Self::Rejeitada {
                    cstat: cstat.clone(),
                    motivo: sem_codigo(motivo),
                    o_que_fazer: if e.situacao == Some(Situacao::Epec) {
                        com_a_outra(format!(
                            "O EPEC desta nota já está registrado, então ela segue em contingência com a mesma chave. Corrija no passo \"{}\" e envie de novo, em até 7 dias da emissão.",
                            passo.titulo()
                        ))
                    } else if numero_inutilizado(cstat) {
                        format!("O número {numero} está inutilizado: envie de novo, e a nota sai com o número seguinte.")
                    } else {
                        o_que_fazer_na_rejeicao(guia.as_ref(), passo, &numero)
                    },
                    passo,
                    numero,
                    guia,
                }
            }
            Desfecho::Denegada { cstat, motivo, .. } => Self::Denegada {
                motivo: com_a_outra(com_o_xml_de_outro(
                    denegada(motivo, e.sem_gravar()),
                    e.resultado.outro_conteudo,
                )),
                guia: GuiaSefaz::de(cstat, motivo),
            },
            Desfecho::NumeroJaUsado { motivo, .. } => Self::NumeroJaUsado {
                texto: com_a_outra(format!(
                    "{} Esta nota não vale; a que vale é a outra. Confira na lista de notas.",
                    frase(motivo)
                )),
            },
            Desfecho::Indisponivel { motivo, .. } => Self::SefazFora {
                chave: e.chave.clone(),
                numero,
                serie,
                motivo: com_a_outra(frase(motivo)),
            },
            _ => Self::SemResposta {
                chave: e.chave.clone(),
                numero,
                serie,
                outra_nota,
            },
        }
    }

    /// O desfecho do que `epec` devolveu.
    #[must_use]
    pub fn do_epec(r: Result<Registrado, Erro>) -> Self {
        let reg = match r {
            Ok(r) => r,
            Err(erro) => return Self::do_erro(&erro),
        };
        let chave = reg.chave.clone();
        let (numero, serie) = numero_e_serie(&chave);
        match &reg.resultado.desfecho {
            DesfechoEvento::Registrado { protocolo, .. } => Self::EpecRegistrado {
                chave,
                numero,
                serie,
                protocolo: protocolo.clone(),
                na_pasta: !reg.aviso.as_ref().is_some_and(AvisoDaPasta::sem_a_nota),
                aviso: reg.aviso.as_ref().map(|a| {
                    if a.sem_a_nota() {
                        return frase(TEXTO_EPEC_SEM_NOTA);
                    }
                    format!(
                        "O EPEC foi registrado, mas a pasta de notas não o gravou: não peça de novo. Anote a chave e o protocolo, e transmita a nota por Retomar. {}",
                        motivo_da_pasta(a)
                    )
                }),
            },
            // a pasta nao gravou a recusa: a nota segue nela, e o formulario nao pode mandar enviar de novo
            DesfechoEvento::Rejeitado { motivo, .. }
            | DesfechoEvento::PrazoVencido { motivo, .. }
            | DesfechoEvento::EpecBloqueado { motivo, .. }
                if reg.situacao == Some(Situacao::Pendente) =>
            {
                Self::RecusaSemGravar {
                    chave,
                    numero,
                    serie,
                    texto: format!("{} {RECUSA_SEM_GRAVAR}", frase(motivo)),
                }
            }
            DesfechoEvento::EpecBloqueado { motivo, pendentes } => Self::EpecRecusado {
                texto: format!(
                    "{} Há {} em contingência ainda não {}: {} (Notas, aba NF-e, Retomar) antes de emitir outra em contingência.",
                    frase(motivo),
                    rustnf::texto::quantas(pendentes.len(), "nota", "notas"),
                    rustnf::texto::plural(pendentes.len(), "transmitida", "transmitidas"),
                    rustnf::texto::plural(pendentes.len(), "transmita-a", "transmita-as")
                ),
            },
            DesfechoEvento::Rejeitado { cstat, motivo } if numero_ja_usado(cstat) => {
                Self::EpecRecusado {
                    texto: format!(
                        "{} A nota não saiu, e o número {numero} não serve mais: ele já é de outra nota ou está inutilizado. Confira na lista se a venda já saiu; se não, envie de novo, com o número seguinte.",
                        frase(motivo)
                    ),
                }
            }
            DesfechoEvento::Rejeitado { motivo, .. } | DesfechoEvento::PrazoVencido { motivo, .. } => {
                Self::EpecRecusado {
                    texto: format!(
                        "{} A nota não saiu e o número {numero} continua livre.",
                        frase(motivo)
                    ),
                }
            }
            // o servico parado nao recusou nada: a nota do EPEC segue pendente na pasta, e quem a resolve e' o Retomar
            DesfechoEvento::Indisponivel { motivo, .. }
                if reg.situacao == Some(Situacao::Pendente) =>
            {
                Self::SefazFora {
                    chave,
                    numero,
                    serie,
                    motivo: frase(motivo),
                }
            }
            DesfechoEvento::Indisponivel { motivo, .. } => Self::EpecRecusado {
                texto: format!(
                    "{} A nota em contingência não foi registrada: tente de novo daqui a pouco.",
                    frase(motivo)
                ),
            },
            _ => Self::SemResposta {
                chave,
                numero,
                serie,
                outra_nota: None,
            },
        }
    }

    fn do_erro(e: &Erro) -> Self {
        Self::Recusada {
            pendencias: erros_da_recusa(e),
        }
    }

    /// O desfecho deixa uma nota PENDENTE na pasta: o formulario nao volta a editar e o caminho e' o Retomar.
    #[must_use]
    pub fn deixa_pendente(&self) -> bool {
        matches!(
            self,
            Self::SemResposta { .. } | Self::SefazFora { .. } | Self::RecusaSemGravar { .. }
        )
    }

    /// A nota pendente deste desfecho cuja venda pode sair em contingencia: a chave e o numero. A que ja' e' de um EPEC
    /// (`tpEmis` 4, a posicao 35 da chave) nao: ele pode ter sido registrado, e so' a retomada diz.
    #[must_use]
    pub fn substituivel(&self) -> Option<(&str, &str)> {
        match self {
            Self::SemResposta { chave, numero, .. } | Self::SefazFora { chave, numero, .. } => {
                let legivel = chave.len() == 44 && chave.bytes().all(|b| b.is_ascii_alphanumeric());
                (legivel && matches!(chave.get(34..35), Some("1" | "6" | "7")))
                    .then_some((chave.as_str(), numero.as_str()))
            }
            _ => None,
        }
    }

    /// Nada saiu: o que dizer a quem pediu da tela de uma nota pendente. `None` nos desfechos que tem nota.
    #[must_use]
    pub fn por_que_nao_saiu(&self) -> Option<String> {
        match self {
            Self::EpecRecusado { texto } => Some(texto.clone()),
            Self::Recusada { pendencias } => Some(
                (pendencias.iter())
                    .map(|p| format!("{} {}", p.mensagem, p.como_resolver))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        }
    }

    /// A venda tem nota (esta ou outra): o que foi digitado nao volta ao formulario, senao sairia uma segunda.
    #[must_use]
    pub fn a_venda_tem_nota(&self) -> bool {
        self.concluiu() || matches!(self, Self::ConfiraNaLista { em_outra: true, .. })
    }

    /// A nota esta feita (autorizada ou em EPEC): o assistente termina.
    #[must_use]
    pub fn concluiu(&self) -> bool {
        matches!(self, Self::Autorizada { .. } | Self::EpecRegistrado { .. })
    }
}

/// O numero e a serie que a chave de 44 posicoes traz (serie nas posicoes 22 a 24, numero de 25 a 33).
#[must_use]
pub fn numero_e_serie(chave: &str) -> (String, String) {
    let pega = |de: usize, ate: usize| -> String {
        chave
            .get(de..ate)
            .map(|s| s.trim_start_matches('0').to_string())
            .map(|s| if s.is_empty() { "0".into() } else { s })
            .unwrap_or_default()
    };
    (pega(25, 34), pega(22, 25))
}

/// O que a tela diz quando o envio ficou sem resposta (a nota esta pendente na pasta).
pub const TEXTO_SEM_RESPOSTA: &str = "A SEFAZ não respondeu, e não foi possível confirmar se a nota foi autorizada: ela PODE ter sido. A nota ficou guardada como pendente. Use Retomar: o programa consulta a SEFAZ pela MESMA chave e, só se ela não tiver recebido, reenvia a MESMA nota. Não emita outra nota normal no lugar.";

/// O que a tela diz quando a SEFAZ respondeu que o servico esta parado.
pub const TEXTO_SEFAZ_FORA: &str = "A SEFAZ informou que o serviço está parado e não processou nada. A nota ficou guardada como pendente: quando o serviço voltar, use Retomar para enviar a MESMA nota. Não emita outra nota normal no lugar.";

/// O que a contingencia EPEC e', em uma frase.
pub const O_QUE_E_EPEC: &str = "O EPEC (Evento Prévio de Emissão em Contingência) é o caminho para emitir quando a SEFAZ da sua UF está fora do ar: a nota é registrada no Ambiente Nacional e a venda segue; depois a mesma nota tem de ser transmitida a SEFAZ da sua UF.";

/// O que fazer depois do EPEC registrado. Sem o registro dele na pasta (`guardado` falso) o DANFE nao sai: ele leva o
/// protocolo do EPEC.
#[must_use]
pub fn depois_do_epec(guardado: bool) -> String {
    format!(
        "A nota está em contingência (EPEC). Quando a SEFAZ da sua UF voltar, transmita a MESMA nota em até {HORAS_PARA_TRANSMITIR_O_EPEC} horas (7 dias): abra Notas, aba NF-e, e use Retomar. {}",
        if guardado {
            "O DANFE já pode acompanhar a mercadoria."
        } else {
            "O DANFE desta nota leva o protocolo do EPEC, que não está na pasta, e não sai sem ele."
        }
    )
}

/// O que muda para a nota sem resposta `numero` quando a venda dela sai em contingencia (MOC 7.00, Anexo III, 2.3.3).
#[must_use]
pub fn a_original_do_epec(numero: &str) -> String {
    format!(
        "A nota nº {numero} fica ligada à da contingência. O Retomar só a consulta, nunca a reenvia, e diz o que fazer: cancelar, se a SEFAZ a autorizou, ou o destino do número, se não a recebeu."
    )
}

/// Por que a contingencia nao e' oferecida enquanto ha nota pendente: seria outra nota para a mesma venda.
#[must_use]
pub fn por_que_nao_ha_epec(pendentes: usize) -> String {
    let notas =
        super::nfe_resultados::contagem(pendentes, "nota sem resposta", "notas sem resposta");
    format!(
        "Há {notas} na pasta. Emitir em contingência agora criaria OUTRA nota (outro número e outra chave) enquanto a SEFAZ pode já ter recebido a primeira. Use Retomar primeiro: quando as pendentes se resolverem, a contingência volta a ser oferecida."
    )
}

/// O aviso junto do Enviar quando ha nota sem resposta na pasta: enviar de novo a MESMA venda cria uma nota gemea (outro
/// numero, outra chave) enquanto a SEFAZ pode ja' ter autorizado a primeira. Nao bloqueia: outra venda pode ir.
#[must_use]
pub fn aviso_de_pendentes_ao_enviar(pendentes: usize) -> String {
    let notas =
        super::nfe_resultados::contagem(pendentes, "nota sem resposta", "notas sem resposta");
    format!(
        "Há {notas} na pasta. Se esta nota é da mesma venda, não envie: use Retomar na lista de notas (filtro Pendentes), porque a SEFAZ pode já ter autorizado a primeira. Para outra venda, pode enviar."
    )
}

#[cfg(test)]
pub(crate) mod testes;
