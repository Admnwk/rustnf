// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os limites de `[limites]`: valor por nota, valor no dia e quantidade de notas no dia.
//!
//! Valem para o que chega por HTTP e MCP (ao preparar e de novo ao confirmar, porque outras notas podem ter saido
//! no meio) e para a confirmacao pela linha de comando (que a pessoa pode passar por cima). A emissao direta pela
//! linha de comando NAO e' limitada: e' a pessoa no terminal.
//!
//! O consumo do dia vem dos indices da pasta de notas (NFS-e, NF-e e NFC-e). "Dia" e' a data de Brasilia, comparada
//! com a data com que o indice guarda cada nota (os 10 primeiros caracteres do instante da Sefin/SEFAZ, que ja vem no
//! horario de Brasilia). Contam as notas autorizadas e as canceladas (emitir e cancelar nao contorna o limite), a
//! pendente e a em EPEC (podem estar autorizadas); nao contam a NF-e denegada e a faixa inutilizada. A data de emissao da NF-e
//! vem do pedido: a nota enviada hoje com a data de ontem conta hoje tambem. A NFS-e enviada sem resposta conta como a pendente.
//!
//! Quem emite confere e reserva no mesmo passo ([`reservar`]): sob a trava da pasta, que vale entre processos (linha de
//! comando, servidor, janela), o consumo do dia soma as reservas das emissoes ainda em andamento. Duas emissoes ao mesmo
//! tempo nao passam as duas pelo mesmo resto do limite.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::config;
use crate::erro::Erro;
use crate::notas::nfe::{NotasNfe, Situacao as SituacaoNfe};
use crate::notas::trava::Trava;
use crate::notas::Notas;
use crate::pedido::centavos;

/// Reserva mais velha que isto e' de um processo que morreu no meio (a nota, se saiu, ja esta no indice).
const RESERVA_ABANDONADA_MIN: i64 = 60;

/// Os tres limites, ja lidos. Ausente = sem limite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Limites {
    valor_nota: Option<i128>,
    valor_dia: Option<i128>,
    notas_dia: Option<u32>,
}

/// O que ja saiu no dia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Consumo {
    /// Soma dos valores, em centavos.
    pub centavos: i128,
    /// Quantidade de notas.
    pub notas: u32,
}

tokio::task_local! {
    /// A reserva da emissao em curso, enquanto o futuro de [`Reserva::valer_durante`] roda.
    static EM_CURSO: PathBuf;
}

/// O valor em reais escrito de varios jeitos (`150`, `150.5`, `150,50`) em centavos; `None` se nao for dinheiro com ate
/// 2 casas.
#[must_use]
pub fn centavos_do_texto(texto: &str) -> Option<i128> {
    centavos(texto)
}

/// Centavos como `1234,50`.
#[must_use]
pub fn reais(centavos: i128) -> String {
    format!("{},{:02}", centavos / 100, centavos % 100)
}

/// Centavos como `1.234,50`, para o texto que a pessoa le.
#[must_use]
pub fn reais_com_milhar(centavos: i128) -> String {
    let inteira = (centavos / 100).to_string();
    let mut agrupada = String::new();
    for (i, c) in inteira.chars().enumerate() {
        if i > 0 && (inteira.len() - i).is_multiple_of(3) {
            agrupada.push('.');
        }
        agrupada.push(c);
    }
    format!("{agrupada},{:02}", centavos % 100)
}

/// A data de hoje em Brasilia, `AAAA-MM-DD`: o dia que a SEFAZ e a Sefin contam, qualquer que seja o fuso da maquina
/// (servidor em UTC viraria o dia tres horas antes e zeraria o limite do dia cedo).
#[must_use]
pub fn hoje() -> String {
    dia_em_brasilia(Utc::now())
}

/// A nota de `emissao` (data e hora com fuso) saiu no dia `dia` de Brasilia? O dia e' o de Brasilia, como o de
/// [`hoje`]: a nota das 23h30 de Manaus (-04:00) e' do dia seguinte em Brasilia (antes contava pelo texto, no dia do
/// fuso dela). Emissao sem hora legivel conta pelo prefixo `AAAA-MM-DD`.
fn no_dia(emissao: &str, dia: &str) -> bool {
    DateTime::parse_from_rfc3339(emissao.trim()).map_or_else(
        |_| emissao.starts_with(dia),
        |d| dia_em_brasilia(d.with_timezone(&Utc)) == dia,
    )
}

fn dia_em_brasilia(agora: DateTime<Utc>) -> String {
    agora
        .with_timezone(&rustnf::nfse::base::brasilia())
        .format("%Y-%m-%d")
        .to_string()
}

impl Limites {
    /// Le a secao `[limites]`.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] se um valor nao for dinheiro (a validacao da configuracao ja recusa antes).
    pub fn da_config(c: &config::Limites) -> Result<Self, Erro> {
        let valor = |texto: &str, campo: &str| -> Result<Option<i128>, Erro> {
            if texto.trim().is_empty() {
                return Ok(None);
            }
            centavos(texto)
                .filter(|c| *c > 0)
                .map(Some)
                .ok_or_else(|| Erro::Uso(format!("[limites].{campo}: valor em reais invalido")))
        };
        Ok(Self {
            valor_nota: valor(&c.valor_maximo_nota, "valor_maximo_nota")?,
            valor_dia: valor(&c.valor_maximo_dia, "valor_maximo_dia")?,
            notas_dia: c.notas_maximo_dia,
        })
    }

    /// Algum limite esta ligado?
    #[must_use]
    pub fn ativo(&self) -> bool {
        self.valor_nota.is_some() || self.valor_dia.is_some() || self.notas_dia.is_some()
    }

    /// Cabe mais uma nota de `valor` (centavos) com o consumo `ja`?
    ///
    /// # Errors
    ///
    /// [`Erro::Recusa`] (campo `limites`) dizendo qual limite estoura e com que numero.
    pub fn conferir(&self, valor: i128, ja: Consumo) -> Result<(), Erro> {
        if let Some(max) = self.valor_nota.filter(|m| valor > *m) {
            return Err(recusa(format!(
                "limite de valor por nota: esta nota é de R$ {} e o limite é R$ {}",
                reais_com_milhar(valor),
                reais_com_milhar(max)
            )));
        }
        if let Some(max) = self.valor_dia.filter(|m| ja.centavos + valor > *m) {
            return Err(recusa(format!(
                "limite de valor do dia: hoje já saiu R$ {}, esta nota é de R$ {} e o limite do dia é R$ {}",
                reais_com_milhar(ja.centavos),
                reais_com_milhar(valor),
                reais_com_milhar(max)
            )));
        }
        if let Some(max) = self.notas_dia.filter(|m| ja.notas >= *m) {
            return Err(recusa(format!(
                "limite de notas do dia: hoje já saíram {} e o limite é {max}",
                ja.notas
            )));
        }
        Ok(())
    }
}

fn recusa(mensagem: String) -> Erro {
    Erro::recusa("limites", mensagem)
}

/// Quanto ja saiu no dia `dia` (`AAAA-MM-DD`) na pasta de notas `raiz`.
///
/// # Errors
///
/// Os erros de ler os indices da pasta.
pub fn consumo_do_dia(raiz: &Path, dia: &str) -> Result<Consumo, Erro> {
    consumo_e_documentos(raiz, dia).map(|(c, _)| c)
}

/// O nome da DPS na conta do dia (o da NF-e e da NFC-e e' a chave de acesso).
pub(crate) fn nome_da_dps(serie: &str, numero: u64) -> String {
    format!("dps:{}-{numero}", serie.trim().trim_start_matches('0'))
}

/// O instante Unix `segundos` cai no dia `dia` de Brasilia? Zero = nao se sabe.
fn segundos_no_dia(segundos: i64, dia: &str) -> bool {
    segundos > 0
        && DateTime::<Utc>::from_timestamp(segundos, 0).is_some_and(|t| dia_em_brasilia(t) == dia)
}

/// O [`consumo_do_dia`] e os documentos que entraram nele, com o valor: a emissao em andamento que ja conta por la nao conta de
/// novo pela reserva. O documento de outro dia, ou com outro valor, e' outra nota com o mesmo numero (a de teste, por exemplo).
fn consumo_e_documentos(
    raiz: &Path,
    dia: &str,
) -> Result<(Consumo, BTreeMap<String, Option<i128>>), Erro> {
    let mut c = Consumo::default();
    let mut vistos = BTreeMap::new();
    let notas = Notas::abrir(raiz)?;
    // lidas antes do indice: a nota que sai daqui no meio ja entrou nele
    let sem_resposta = notas.sem_resposta()?;
    for r in notas.listar()? {
        let mut contou = None;
        if no_dia(&r.emissao, dia) {
            let valor = centavos(&r.valor_servico).ok_or_else(|| ilegivel(&r.chave))?;
            c.notas += 1;
            c.centavos += valor;
            contou = Some(valor);
        }
        if let Ok(n) = r.numero_dps.trim().parse() {
            let ja = vistos.entry(nome_da_dps(&r.serie, n)).or_insert(None);
            *ja = contou.or(*ja);
        }
    }
    for s in sem_resposta {
        // a que ja contou como nota da lista nao conta de novo (a de outro dia com o mesmo numero e' outra nota)
        let nome = nome_da_dps(&s.serie, s.numero);
        if vistos.get(&nome).copied().flatten().is_some() {
            continue;
        }
        let mut contou = None;
        if segundos_no_dia(s.enviada_em, dia) {
            let valor = centavos(&s.valor_servico).ok_or_else(|| ilegivel(&s.id_dps))?;
            c.notas += 1;
            c.centavos += valor;
            contou = Some(valor);
        }
        vistos.insert(nome, contou);
    }
    for pasta in [NotasNfe::abrir(raiz)?, NotasNfe::abrir_nfce(raiz)?] {
        for r in pasta.listar()? {
            let conta = matches!(
                r.situacao,
                SituacaoNfe::Autorizada
                    | SituacaoNfe::Cancelada
                    | SituacaoNfe::Pendente
                    | SituacaoNfe::Epec
            );
            // a data de emissao e' a do pedido; a do envio e' a daqui
            let mut contou = None;
            if conta && (no_dia(&r.emissao, dia) || segundos_no_dia(r.desde, dia)) {
                let valor = centavos(&r.valor).ok_or_else(|| ilegivel(&r.chave))?;
                c.notas += 1;
                c.centavos += valor;
                contou = Some(valor);
            }
            vistos.insert(r.chave, contou);
        }
    }
    Ok((c, vistos))
}

/// Diz na reserva em curso qual documento ela virou ([`nome_da_dps`] ou a chave de acesso), antes de ele entrar na pasta: dali
/// em diante ele conta uma vez so'. Sem reserva em curso, nada. O que nao grava so' recusa a mais, e por isso nao e' erro.
pub(crate) fn anotar(documento: &str) {
    let Ok(arquivo) = EM_CURSO.try_with(Clone::clone) else {
        return;
    };
    let Ok(texto) = crate::disco::read_to_string(&arquivo) else {
        return;
    };
    let inicio: Vec<&str> = texto.split(' ').take(2).collect();
    // CALADO-OK: sem o nome, a emissao em andamento conta duas vezes ate' terminar, como antes
    let _ = crate::atomico::gravar(
        &arquivo,
        format!("{} {documento}", inicio.join(" ")).as_bytes(),
    );
}

/// Valor de nota ilegivel no indice: o limite do dia nao pode ser conferido, e a emissao e' recusada (antes a nota
/// contava zero e o limite cedia).
fn ilegivel(chave: &str) -> Erro {
    Erro::Entrada(format!(
        "a nota {chave} tem o valor ilegivel na pasta de notas; o limite do dia nao pode ser conferido: refaca o indice da pasta"
    ))
}

/// A reserva de uma emissao no limite do dia: vale enquanto existir e some ao sair do escopo (a nota, se saiu, ja
/// esta no indice e passa a contar por la).
#[derive(Debug)]
pub struct Reserva(Option<PathBuf>);

impl Reserva {
    /// Roda a emissao com esta reserva em curso, para ela dizer qual documento virou.
    pub async fn valer_durante<F: Future>(&self, trabalho: F) -> F::Output {
        match &self.0 {
            Some(p) => EM_CURSO.scope(p.clone(), trabalho).await,
            None => trabalho.await,
        }
    }
}

impl Drop for Reserva {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = crate::disco::remove_file(p);
        }
    }
}

/// Confere o limite e reserva `valor` (centavos) no MESMO passo, sob a trava da pasta `raiz` (que vale entre
/// processos): o consumo do dia de Brasilia mais as reservas em andamento. `por_cima` = a pessoa decidiu passar do
/// limite: nao confere, mas reserva (as outras emissoes contam com esta). Sem limite ligado, nao reserva nada.
///
/// `repete` = o documento que esta emissao manda DE NOVO (a chave de idempotencia repetida, o pedido interrompido): se ele ja
/// conta no dia, a repeticao nao gasta mais nada, e o limite nao a prende.
///
/// # Errors
///
/// [`Erro::Recusa`] (campo `limites`) se nao cabe; os de ler a pasta e de gravar a reserva.
pub fn reservar(
    raiz: &Path,
    l: &Limites,
    valor: i128,
    por_cima: bool,
    repete: Option<&str>,
    agora: DateTime<Utc>,
) -> Result<Reserva, Erro> {
    if !l.ativo() {
        return Ok(Reserva(None));
    }
    let pasta = raiz.join("limites");
    crate::disco::create_dir_all(&pasta).map_err(|_| Erro::Interno)?;
    let _trava = Trava::obter(&pasta)?;
    // as reservas antes da pasta: a emissao que termina no meio ainda se ve num dos dois lugares
    let mut em_andamento: Vec<(i128, String)> = Vec::new();
    for e in crate::disco::read_dir(&pasta).map_err(|_| Erro::Interno)? {
        // a entrada que nao se lista pode ser a reserva de outra emissao: sem ela, passaria do limite
        let p = e.map_err(|_| crate::notas::ErroNotas::Leitura)?.path();
        if p.extension().and_then(|x| x.to_str()) != Some("reserva") {
            continue;
        }
        // a que acabou de sair e' de quem terminou; a que nao se le' e' de alguem, e nao se apaga
        let lido = crate::disco::bytes_se_ha(&p).map_err(|_| crate::notas::ErroNotas::Leitura)?;
        let Some(bytes) = lido else {
            continue;
        };
        // a estragada fica sem data que se leia: conta como velha
        let texto = String::from_utf8_lossy(&bytes);
        let (quando, v) = texto.split_once(' ').unwrap_or_default();
        let velha = quando.parse::<DateTime<Utc>>().map_or(true, |t| {
            agora - t > chrono::Duration::minutes(RESERVA_ABANDONADA_MIN)
        });
        if velha {
            let _ = crate::disco::remove_file(&p);
            continue;
        }
        let (valor, documento) = v.split_once(' ').unwrap_or((v, ""));
        em_andamento.push((
            // CALADO-OK: ilegivel e' a reserva de quem morreu ao grava-la, antes de emitir: conta como nota, sem valor
            valor.trim().parse::<i128>().unwrap_or(0),
            documento.trim().to_string(),
        ));
    }
    let (mut ja, na_pasta) = consumo_e_documentos(raiz, &dia_em_brasilia(agora))?;
    if let Some(contado) = repete.and_then(|d| na_pasta.get(d).copied().flatten()) {
        ja.centavos = ja.centavos.saturating_sub(contado);
        ja.notas = ja.notas.saturating_sub(1);
    }
    for (valor, documento) in em_andamento {
        if na_pasta.get(&documento).copied().flatten() != Some(valor) {
            ja.centavos = ja.centavos.saturating_add(valor);
            ja.notas = ja.notas.saturating_add(1);
        }
    }
    if !por_cima {
        l.conferir(valor, ja)?;
    }
    let id: String = rustnf::aleatorio::bytes::<8>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let arquivo = pasta.join(format!("{id}.reserva"));
    // gravacao atomica: a queda no meio nunca deixa uma reserva truncada (o valor ilegivel contava zero)
    crate::atomico::gravar(
        &arquivo,
        format!("{} {valor}", agora.to_rfc3339()).as_bytes(),
    )
    .map_err(|_| Erro::Interno)?;
    Ok(Reserva(Some(arquivo)))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::notas::{Registro, Situacao};
    use crate::testes_comuns::PastaTemporaria;

    fn limites(nota: &str, dia: &str, notas: Option<u32>) -> Limites {
        Limites::da_config(&config::Limites {
            valor_maximo_nota: nota.into(),
            valor_maximo_dia: dia.into(),
            notas_maximo_dia: notas,
        })
        .unwrap()
    }

    #[test]
    fn sem_configuracao_nao_ha_limite() {
        let l = Limites::default();
        assert!(!l.ativo());
        l.conferir(i128::MAX / 4, Consumo::default()).unwrap();
    }

    #[test]
    fn a_mensagem_para_gente_tem_acento_e_milhar() {
        let l = limites("1000,00", "", Some(2));
        let e = l.conferir(150_000, Consumo::default()).unwrap_err();
        assert_eq!(
            e.mensagem(),
            "limite de valor por nota: esta nota é de R$ 1.500,00 e o limite é R$ 1.000,00"
        );
        let e = l
            .conferir(
                1,
                Consumo {
                    centavos: 0,
                    notas: 2,
                },
            )
            .unwrap_err();
        assert_eq!(
            e.mensagem(),
            "limite de notas do dia: hoje já saíram 2 e o limite é 2"
        );
        assert_eq!(reais_com_milhar(123_456_789), "1.234.567,89");
        assert_eq!(reais_com_milhar(5), "0,05");
    }

    #[test]
    fn valor_por_nota_diz_o_numero_que_estourou() {
        let l = limites("1000,00", "", None);
        l.conferir(100_000, Consumo::default()).unwrap();
        let e = l.conferir(100_001, Consumo::default()).unwrap_err();
        assert!(e.to_string().contains("R$ 1.000,01"), "{e}");
        assert!(e.to_string().contains("R$ 1.000,00"), "{e}");
    }

    #[test]
    fn valor_do_dia_soma_o_que_ja_saiu() {
        let l = limites("", "500", None);
        let ja = Consumo {
            centavos: 30_000,
            notas: 2,
        };
        l.conferir(20_000, ja).unwrap();
        let e = l.conferir(20_001, ja).unwrap_err();
        assert!(e.to_string().contains("já saiu R$ 300,00"), "{e}");
    }

    #[test]
    fn quantidade_do_dia() {
        let l = limites("", "", Some(2));
        l.conferir(
            1,
            Consumo {
                centavos: 0,
                notas: 1,
            },
        )
        .unwrap();
        assert!(l
            .conferir(
                1,
                Consumo {
                    centavos: 0,
                    notas: 2
                }
            )
            .is_err());
    }

    #[test]
    fn config_com_valor_ruim_nao_vira_limite() {
        let c = config::Limites {
            valor_maximo_dia: "muito".into(),
            ..config::Limites::default()
        };
        assert!(Limites::da_config(&c).is_err());
    }

    fn nota(chave: &str, dia: &str, valor: &str, situacao: Situacao) -> Registro {
        Registro {
            chave: chave.into(),
            numero: "1".into(),
            serie: "1".into(),
            numero_dps: "1".into(),
            emissao: format!("{dia}T10:00:00-03:00"),
            valor_servico: valor.into(),
            situacao,
            tomador_documento: String::new(),
            tomador_nome: String::new(),
        }
    }

    /// P3 (varredura de 15/12): o dia da nota e' o de Brasilia, como o de `hoje()`.
    #[test]
    fn o_dia_da_nota_e_o_de_brasilia() {
        assert!(no_dia("2026-12-15T23:30:00-04:00", "2026-12-16"));
        assert!(!no_dia("2026-12-15T23:30:00-04:00", "2026-12-15"));
        assert!(no_dia("2026-12-15T23:30:00-03:00", "2026-12-15"));
        assert!(no_dia("2026-12-15", "2026-12-15"));
    }

    #[test]
    fn consumo_do_dia_conta_a_cancelada_e_ignora_outro_dia() {
        let p = PastaTemporaria::nova("limites-consumo");
        let notas = Notas::abrir(p.caminho()).unwrap();
        let chave = |n: u64| {
            rustnf::chave_dfe::montar_nfse(3_550_308, "11222333000181", 70 + n, "2611", Some(1), 2)
                .unwrap()
        };
        notas
            .guardar(
                &nota(&chave(1), "2026-11-30", "100.00", Situacao::Autorizada),
                "<a/>",
            )
            .unwrap();
        notas
            .guardar(
                &nota(&chave(2), "2026-11-30", "50.50", Situacao::Cancelada),
                "<a/>",
            )
            .unwrap();
        notas
            .guardar(
                &nota(&chave(3), "2026-11-29", "999.00", Situacao::Autorizada),
                "<a/>",
            )
            .unwrap();
        let c = consumo_do_dia(p.caminho(), "2026-11-30").unwrap();
        assert_eq!(
            c,
            Consumo {
                centavos: 15_050,
                notas: 2
            }
        );
    }

    /// O dia do limite e' o de Brasilia: 02:30 UTC de 15/12 ainda e' 14/12 la'.
    #[test]
    fn o_dia_do_limite_e_o_de_brasilia() {
        let t = |s: &str| s.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
        assert_eq!(
            super::dia_em_brasilia(t("2026-12-15T02:30:00Z")),
            "2026-12-14"
        );
        assert_eq!(
            super::dia_em_brasilia(t("2026-12-15T03:00:00Z")),
            "2026-12-15"
        );
    }

    /// A reserva que nao se le' agora e' de outra emissao: nao se apaga, e o limite nao cede. A estragada nao prende ninguem.
    #[test]
    fn a_reserva_presa_segura_o_limite_e_a_estragada_nao() {
        use crate::disco::falha::{desligar, ligar, Defeito};
        let p = PastaTemporaria::nova("limite-presa");
        let l = limites("", "100", None);
        let agora = Utc::now();
        let outra = reservar(p.caminho(), &l, 6_000, false, None, agora).unwrap();
        for n in 1..60 {
            ligar(Defeito::Preso, n);
            let passou = reservar(p.caminho(), &l, 6_000, false, None, agora).is_ok();
            if desligar().is_none() {
                break;
            }
            assert!(!passou, "a chamada {n} deixou passar do limite");
        }
        drop(outra);
        std::fs::write(p.caminho().join("limites/x.reserva"), [0xFF, 0xFE]).unwrap();
        assert!(reservar(p.caminho(), &l, 6_000, false, None, agora).is_ok());
    }

    /// Corrida: 6 emissoes de R$ 60 ao mesmo tempo, limite do dia de R$ 100, cada uma segurando a reserva (a emissao
    /// ainda no ar). So' uma passa. A trava e' um arquivo na pasta: vale igual entre processos. Sem a reserva, as 6
    /// leriam o mesmo consumo (zero) e passariam todas.
    #[test]
    fn corrida_de_emissoes_so_uma_cabe_no_limite_do_dia() {
        let p = PastaTemporaria::nova("limite-corrida");
        let l = limites("", "100", None);
        let agora = Utc::now();
        assert_eq!(
            consumo_do_dia(p.caminho(), &dia_em_brasilia(agora)).unwrap(),
            Consumo::default()
        );
        let barreira = std::sync::Barrier::new(6);
        let passaram: Vec<Reserva> = std::thread::scope(|s| {
            let fios: Vec<_> = (0..6)
                .map(|_| {
                    s.spawn(|| {
                        barreira.wait();
                        reservar(p.caminho(), &l, 6_000, false, None, agora).ok()
                    })
                })
                .collect();
            fios.into_iter().filter_map(|f| f.join().unwrap()).collect()
        });
        assert_eq!(passaram.len(), 1);
        // terminou a emissao (sem nota guardada aqui): a reserva some e cabe outra
        drop(passaram);
        let r = reservar(p.caminho(), &l, 6_000, false, None, agora).unwrap();
        // passar por cima nao confere, mas reserva para as outras
        let _cima = reservar(p.caminho(), &l, 6_000, true, None, agora).unwrap();
        assert!(reservar(p.caminho(), &l, 1, false, None, agora).is_err());
        drop(r);
    }

    /// A mesma corrida com o limite de QUANTIDADE do dia (1 nota): so' uma reserva passa.
    #[test]
    fn corrida_no_limite_de_notas_do_dia() {
        let p = PastaTemporaria::nova("limite-corrida-notas");
        let l = limites("", "", Some(1));
        let agora = Utc::now();
        let barreira = std::sync::Barrier::new(4);
        let passaram: Vec<Reserva> = std::thread::scope(|s| {
            let fios: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        barreira.wait();
                        reservar(p.caminho(), &l, 100, false, None, agora).ok()
                    })
                })
                .collect();
            fios.into_iter().filter_map(|f| f.join().unwrap()).collect()
        });
        assert_eq!(passaram.len(), 1);
    }

    /// Reserva de um processo que morreu (mais velha que a validade) nao segura o limite para sempre.
    #[test]
    fn reserva_abandonada_sai() {
        let p = PastaTemporaria::nova("limite-abandonada");
        let l = limites("", "100", None);
        let antes = Utc::now() - chrono::Duration::minutes(RESERVA_ABANDONADA_MIN + 1);
        let velha = reservar(p.caminho(), &l, 9_000, false, None, antes).unwrap();
        std::mem::forget(velha);
        reservar(p.caminho(), &l, 9_000, false, None, Utc::now()).unwrap();
    }

    /// Sem limite ligado nada se grava.
    #[test]
    fn sem_limite_nao_reserva() {
        let p = PastaTemporaria::nova("limite-sem");
        let _r = reservar(p.caminho(), &Limites::default(), 1, false, None, Utc::now()).unwrap();
        assert!(!p.caminho().join("limites").exists());
    }

    /// A data de emissao vem no pedido: a de ontem, enviada hoje, conta hoje. Antes o limite do dia se passava so' com isso.
    #[test]
    fn a_nfe_com_a_data_de_ontem_enviada_hoje_conta_hoje() {
        let p = PastaTemporaria::nova("limite-ontem");
        let agora = Utc::now();
        let hoje = dia_em_brasilia(agora);
        let ontem = dia_em_brasilia(agora - chrono::Duration::days(1));
        let chave = rustnf::chave_dfe::montar(&rustnf::chave_dfe::Montar {
            cuf: 35,
            aamm: "2612",
            emitente: "11222333000181",
            modelo: 55,
            serie: 1,
            numero: 1,
            tp_emis: 1,
            codigo: Some(12_345_670),
        })
        .unwrap();
        NotasNfe::abrir(p.caminho())
            .unwrap()
            .guardar_pendente(
                &crate::notas::nfe::Registro {
                    chave,
                    numero: "1".into(),
                    serie: "1".into(),
                    emissao: format!("{ontem}T10:00:00-03:00"),
                    valor: "80.00".into(),
                    ambiente: "homologacao".into(),
                    situacao: SituacaoNfe::Pendente,
                    desde: agora.timestamp(),
                    ..Default::default()
                },
                "<NFe/>",
            )
            .unwrap();
        let c = consumo_do_dia(p.caminho(), &hoje).unwrap();
        assert_eq!((c.centavos, c.notas), (8_000, 1));
    }

    /// A NFS-e enviada sem resposta pode ter saido: conta, como a NF-e pendente. A que ja virou nota conta uma vez so'.
    #[test]
    fn a_nfse_sem_resposta_conta_no_dia() {
        let p = PastaTemporaria::nova("limite-sem-resposta");
        let agora = Utc::now();
        let hoje = dia_em_brasilia(agora);
        let notas = Notas::abrir(p.caminho()).unwrap();
        for (numero, quando) in [
            (1, agora),
            (2, agora),
            (3, agora - chrono::Duration::days(2)),
        ] {
            notas
                .anotar_sem_resposta(&crate::notas::SemResposta {
                    serie: "1".into(),
                    numero,
                    id_dps: format!("DPS355030821122233300018100001{numero:015}"),
                    ambiente: 2,
                    enviada_em: quando.timestamp(),
                    valor_servico: "30.00".into(),
                    ..Default::default()
                })
                .unwrap();
        }
        let c = consumo_do_dia(p.caminho(), &hoje).unwrap();
        assert_eq!((c.centavos, c.notas), (6_000, 2));
        let chave =
            rustnf::chave_dfe::montar_nfse(3_550_308, "11222333000181", 71, "2611", Some(1), 2)
                .unwrap();
        notas
            .guardar(&nota(&chave, &hoje, "30.00", Situacao::Autorizada), "<a/>")
            .unwrap();
        let c = consumo_do_dia(p.caminho(), &hoje).unwrap();
        assert_eq!((c.centavos, c.notas), (6_000, 2));
    }

    /// A emissao em andamento que ja esta na pasta conta uma vez so': a pendente OU a reserva dela.
    #[tokio::test]
    async fn a_emissao_em_andamento_nao_conta_duas_vezes() {
        let p = PastaTemporaria::nova("limite-uma-vez");
        let l = limites("", "100", None);
        let agora = Utc::now();
        let notas = Notas::abrir(p.caminho()).unwrap();
        let r = reservar(p.caminho(), &l, 6_000, false, None, agora).unwrap();
        r.valer_durante(async {
            anotar(&nome_da_dps("1", 1));
            // anotada e ainda fora da pasta, a reserva conta
            assert!(reservar(p.caminho(), &l, 5_000, false, None, agora).is_err());
            notas
                .anotar_sem_resposta(&crate::notas::SemResposta {
                    serie: "1".into(),
                    numero: 1,
                    id_dps: format!("DPS355030821122233300018100001{:015}", 1),
                    ambiente: 2,
                    enviada_em: agora.timestamp(),
                    valor_servico: "60.00".into(),
                    ..Default::default()
                })
                .unwrap();
            // 60 em andamento e na pasta, mais 40: cabe nos 100
            drop(reservar(p.caminho(), &l, 4_000, false, None, agora).unwrap());
            assert!(reservar(p.caminho(), &l, 4_001, false, None, agora).is_err());
        })
        .await;
    }

    /// Repetir a mesma nota (a resposta se perdeu) nao gasta o limite de novo; a nota de outro dia com o mesmo numero nao vale por
    /// ela.
    #[tokio::test]
    async fn a_repeticao_da_mesma_nota_cabe_no_limite_que_ela_ja_gastou() {
        let p = PastaTemporaria::nova("limite-repete");
        let l = limites("", "100", Some(1));
        let agora = Utc::now();
        let notas = Notas::abrir(p.caminho()).unwrap();
        let anotar_em = |numero, quando: DateTime<Utc>| {
            notas
                .anotar_sem_resposta(&crate::notas::SemResposta {
                    serie: "1".into(),
                    numero,
                    id_dps: format!("DPS355030821122233300018100001{numero:015}"),
                    ambiente: 2,
                    enviada_em: quando.timestamp(),
                    valor_servico: "60.00".into(),
                    ..Default::default()
                })
                .unwrap();
        };
        anotar_em(1, agora - chrono::Duration::days(2));
        // a DPS 1 e' de outro dia: a emissao nova com o mesmo numero, no ar, conta
        let r = reservar(p.caminho(), &l, 6_000, false, None, agora).unwrap();
        r.valer_durante(async { anotar(&nome_da_dps("1", 1)) })
            .await;
        assert!(reservar(p.caminho(), &l, 100, false, None, agora).is_err());
        drop(r);
        anotar_em(2, agora);
        assert!(reservar(p.caminho(), &l, 6_000, false, None, agora).is_err());
        let a_dois = nome_da_dps("1", 2);
        reservar(p.caminho(), &l, 6_000, false, Some(&a_dois), agora).unwrap();
        let outra = nome_da_dps("1", 3);
        assert!(reservar(p.caminho(), &l, 6_000, false, Some(&outra), agora).is_err());
    }

    /// A DPS sem resposta de hoje conta, mesmo com uma nota de outro dia com a mesma serie e o mesmo numero na lista.
    #[test]
    fn a_dps_de_hoje_conta_ao_lado_da_antiga_com_o_mesmo_numero() {
        let p = PastaTemporaria::nova("limite-mesmo-numero");
        let agora = Utc::now();
        let notas = Notas::abrir(p.caminho()).unwrap();
        let chave =
            rustnf::chave_dfe::montar_nfse(3_550_308, "11222333000181", 71, "2611", Some(1), 2)
                .unwrap();
        let mut antiga = nota(&chave, "2026-11-30", "10.00", Situacao::Autorizada);
        (antiga.serie, antiga.numero_dps) = ("1".into(), "1".into());
        notas.guardar(&antiga, "<a/>").unwrap();
        notas
            .anotar_sem_resposta(&crate::notas::SemResposta {
                serie: "1".into(),
                numero: 1,
                id_dps: format!("DPS355030821122233300018100001{:015}", 1),
                ambiente: 2,
                enviada_em: agora.timestamp(),
                valor_servico: "60.00".into(),
                ..Default::default()
            })
            .unwrap();
        let c = consumo_do_dia(p.caminho(), &dia_em_brasilia(agora)).unwrap();
        assert_eq!((c.notas, c.centavos), (1, 6_000));
    }

    /// Nota com o valor ilegivel na pasta: o limite do dia nao se confere e recusa (antes contava zero e cedia).
    #[test]
    fn valor_ilegivel_no_indice_nao_conta_zero() {
        let p = PastaTemporaria::nova("limite-ilegivel");
        let notas = Notas::abrir(p.caminho()).unwrap();
        let chave =
            rustnf::chave_dfe::montar_nfse(3_550_308, "11222333000181", 71, "2611", Some(1), 2)
                .unwrap();
        notas
            .guardar(
                &nota(&chave, "2026-11-30", "1.234,5x", Situacao::Autorizada),
                "<a/>",
            )
            .unwrap();
        let e = consumo_do_dia(p.caminho(), "2026-11-30").unwrap_err();
        assert!(e.to_string().contains("ilegivel"), "{e}");
    }
}
