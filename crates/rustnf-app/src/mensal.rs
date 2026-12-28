// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A nota mensal no calendario: o dia do lembrete em cada mes e se a nota do mes ja foi feita.
//!
//! O dia do lembrete e' o dia cadastrado (no mes mais curto, o ultimo dia do mes) levado ao proximo dia util. Se o
//! proximo dia util cair no mes seguinte, o lembrete volta ao ultimo dia util do mes: a nota do mes sai com a
//! competencia do mes. Dia util = segunda a sexta fora dos feriados nacionais (Lei 662/1949, com a Lei 6.802/1980 e a
//! Lei 14.759/2023, e a Sexta-feira da Paixao). Feriado estadual e municipal nao entram: o programa nao sabe o
//! municipio de quem recebe o lembrete.
//!
//! A nota do mes conta como feita quando foi marcada (`feita` = o mes) ou quando a pasta de notas tem uma nota que vale
//! (autorizada ou em analise fiscal), com a competencia do mes, para o mesmo CPF ou CNPJ, e esse documento esta em uma
//! nota mensal so' (com duas para o mesmo cliente, a nota da pasta nao diz qual delas foi feita: so' a marca vale).
//! O programa nunca emite sozinho: o lembrete leva a pessoa a nota preenchida, que ela revisa e confirma.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::cadastros::Mensal;
use crate::notas::{ErroNotas, Notas, Por, Situacao};

/// Domingo de Pascoa (calendario gregoriano, algoritmo anonimo de Meeus/Jones/Butcher).
#[must_use]
pub fn pascoa(ano: i32) -> NaiveDate {
    let (a, b, c) = (ano % 19, ano / 100, ano % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let mes = (h + l - 7 * m + 114) / 31;
    let dia = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(ano, mes.unsigned_abs(), dia.unsigned_abs()).unwrap_or_default()
}

/// Feriado nacional? Lei 662/1949 (1/1, 21/4, 1/5, 7/9, 2/11, 15/11, 25/12), Lei 6.802/1980 (12/10), Lei 14.759/2023
/// (20/11, desde 2024) e a Sexta-feira da Paixao (dois dias antes da Pascoa).
#[must_use]
pub fn feriado_nacional(d: NaiveDate) -> bool {
    let fixo = matches!(
        (d.month(), d.day()),
        (1, 1) | (4, 21) | (5, 1) | (9, 7) | (10, 12) | (11, 2) | (11, 15) | (12, 25)
    ) || (d.year() >= 2024 && (d.month(), d.day()) == (11, 20));
    fixo || d == pascoa(d.year()) - Duration::days(2)
}

/// Segunda a sexta, fora dos feriados nacionais.
#[must_use]
pub fn dia_util(d: NaiveDate) -> bool {
    !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !feriado_nacional(d)
}

fn ultimo_dia(ano: i32, mes: u32) -> u32 {
    let (a, m) = if mes == 12 {
        (ano + 1, 1)
    } else {
        (ano, mes + 1)
    };
    NaiveDate::from_ymd_opt(a, m, 1)
        .and_then(|d| d.pred_opt())
        .map_or(28, |d| d.day())
}

/// O dia do lembrete da nota de `dia` no mes `mes` (1 a 12) de `ano`.
#[must_use]
pub fn dia_do_lembrete(ano: i32, mes: u32, dia: u8) -> NaiveDate {
    let alvo_dia = u32::from(dia.max(1)).min(ultimo_dia(ano, mes));
    let alvo = NaiveDate::from_ymd_opt(ano, mes, alvo_dia).unwrap_or_default();
    let mut d = alvo;
    while !dia_util(d) {
        d += Duration::days(1);
    }
    if d.month() == mes {
        return d;
    }
    let mut d = alvo;
    while !dia_util(d) && d.day() > 1 {
        d -= Duration::days(1);
    }
    d
}

/// O mes de uma data, `AAAA-MM`.
#[must_use]
pub fn mes_de(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// Uma nota mensal no mes de hoje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoMes {
    /// O cadastro.
    pub mensal: Mensal,
    /// O mes, `AAAA-MM`.
    pub mes: String,
    /// O dia do lembrete neste mes.
    pub lembrete: NaiveDate,
    /// A nota do mes ja foi feita (marcada ou achada na pasta).
    pub feita: bool,
    /// A chave da nota da pasta que a fez, quando foi achada por ela.
    pub pela_nota: Option<String>,
}

impl DoMes {
    /// Ja passou do dia do lembrete e a nota nao foi feita.
    #[must_use]
    pub fn devida(&self, hoje: NaiveDate) -> bool {
        !self.feita && hoje >= self.lembrete
    }
}

/// As notas mensais no mes de `hoje`, na ordem do dia do lembrete (e do apelido). `notas` = a pasta onde procurar a
/// nota do mes; `None` = so' a marca vale. `em_teste` = o ambiente configurado: a nota de teste nao faz o mes na producao.
///
/// # Errors
///
/// Os de [`Notas::do_mes`].
pub fn do_mes(
    mensais: Vec<Mensal>,
    notas: Option<&Notas>,
    em_teste: bool,
    hoje: NaiveDate,
) -> Result<Vec<DoMes>, ErroNotas> {
    let mes = mes_de(hoje);
    let doc_unico = |doc: &str| {
        !doc.is_empty()
            && mensais
                .iter()
                .filter(|m| m.tomador_documento == doc)
                .count()
                == 1
    };
    let mut achadas: Vec<(String, String)> = Vec::new();
    let mut canceladas = std::collections::BTreeSet::new();
    if let Some(n) = notas {
        canceladas.extend(
            n.listar()?
                .into_iter()
                .filter(|r| r.situacao == Situacao::Cancelada)
                .map(|r| r.chave),
        );
        for r in n.do_mes(&mes, Por::Competencia)?.registros {
            if matches!(r.situacao, Situacao::Autorizada | Situacao::AnaliseFiscal) {
                let doc: String = r
                    .tomador_documento
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect();
                if !doc.is_empty() {
                    achadas.push((doc, r.chave));
                }
            }
        }
    }
    let mut lista: Vec<DoMes> = mensais
        .iter()
        .map(|m| {
            let pela_nota = doc_unico(&m.tomador_documento)
                .then(|| {
                    achadas
                        .iter()
                        .find(|(doc, _)| *doc == m.tomador_documento)
                        .map(|(_, chave)| chave.clone())
                })
                .flatten();
            DoMes {
                mensal: m.clone(),
                mes: mes.clone(),
                lembrete: dia_do_lembrete(hoje.year(), hoje.month(), m.dia),
                feita: pela_nota.is_some() || marca_vale(m, &mes, em_teste, &canceladas),
                pela_nota,
            }
        })
        .collect();
    lista.sort_by(|a, b| {
        (a.lembrete, a.mensal.apelido.to_lowercase())
            .cmp(&(b.lembrete, b.mensal.apelido.to_lowercase()))
    });
    Ok(lista)
}

/// A marca do mes vale? A que a pessoa pos vale sempre; a que veio de uma nota, so' no ambiente da nota e enquanto ela nao
/// for cancelada (a substituida segue feita: a substituta tomou o lugar dela).
fn marca_vale(
    m: &Mensal,
    mes: &str,
    em_teste: bool,
    canceladas: &std::collections::BTreeSet<String>,
) -> bool {
    m.feita == mes
        && (m.feita_chave.is_empty()
            || (m.feita_em_teste == em_teste && !canceladas.contains(&m.feita_chave)))
}

/// Marca o mes `mes` como feito em `m`, pela nota `chave` (vazia = a pessoa diz que ja fez). A nota de teste nao apaga a
/// marca que ja' vale na producao: o lembrete voltaria, e a pessoa emitiria a mesma nota de novo.
pub fn marcar(m: &mut Mensal, mes: &str, chave: &str, em_teste: bool) {
    let de_teste = em_teste && !chave.is_empty();
    if de_teste && m.feita == mes && !m.feita_em_teste {
        return;
    }
    m.feita = mes.to_owned();
    m.feita_chave = chave.to_owned();
    m.feita_em_teste = de_teste;
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(a: i32, m: u32, dia: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, dia).unwrap()
    }

    #[test]
    fn pascoa_de_anos_conhecidos() {
        assert_eq!(pascoa(2026), d(2026, 4, 5));
        assert_eq!(pascoa(2027), d(2027, 3, 28));
        assert_eq!(pascoa(2024), d(2024, 3, 31));
        assert_eq!(pascoa(2038), d(2038, 4, 25));
    }

    #[test]
    fn feriados_nacionais_e_a_paixao() {
        for f in [
            d(2026, 1, 1),
            d(2026, 4, 3),
            d(2026, 4, 21),
            d(2026, 10, 12),
            d(2026, 11, 20),
            d(2027, 3, 26),
        ] {
            assert!(feriado_nacional(f), "{f}");
        }
        // Consciencia Negra so' desde 2024; Carnaval e Corpus Christi sao ponto facultativo, nao feriado
        assert!(!feriado_nacional(d(2023, 11, 20)));
        assert!(!feriado_nacional(d(2026, 2, 17)));
        assert!(!feriado_nacional(d(2026, 6, 4)));
    }

    #[test]
    fn dia_util_vai_para_frente() {
        // 10/01/2027 e' domingo -> segunda 11
        assert_eq!(dia_do_lembrete(2027, 1, 10), d(2027, 1, 11));
        // 01/01/2027 e' sexta e feriado -> segunda 04
        assert_eq!(dia_do_lembrete(2027, 1, 1), d(2027, 1, 4));
        // 20/11/2026 (sexta, Consciencia Negra) -> segunda 23
        assert_eq!(dia_do_lembrete(2026, 11, 20), d(2026, 11, 23));
        // dia util fica como esta
        assert_eq!(dia_do_lembrete(2026, 12, 15), d(2026, 12, 15));
    }

    #[test]
    fn nao_passa_para_o_mes_seguinte() {
        // 31/10/2026 e' sabado; a frente seria 02/11 (Finados) -> 03/11: volta para sexta 30/10
        assert_eq!(dia_do_lembrete(2026, 10, 31), d(2026, 10, 30));
        // 31 em fevereiro de 2027: 28/02 e' domingo -> volta para sexta 26/02
        assert_eq!(dia_do_lembrete(2027, 2, 31), d(2027, 2, 26));
        // 30 em fevereiro de 2028 (bissexto): 29/02 e' terca
        assert_eq!(dia_do_lembrete(2028, 2, 30), d(2028, 2, 29));
    }

    fn mensal(apelido: &str, doc: &str, dia: u8) -> Mensal {
        Mensal {
            apelido: apelido.into(),
            tomador_documento: doc.into(),
            ctribnac: "060101".into(),
            descricao: "Corte".into(),
            dia,
            ..Mensal::default()
        }
    }

    #[test]
    fn marca_do_mes_faz_e_a_do_mes_passado_nao() {
        let mut a = mensal("Ana", "", 5);
        a.feita = "2026-12".into();
        let mut b = mensal("Bia", "", 5);
        b.feita = "2026-11".into();
        let hoje = d(2026, 12, 13);
        let l = do_mes(vec![b, a], None, false, hoje).unwrap();
        assert_eq!(l[0].mensal.apelido, "Ana");
        assert!(l[0].feita && !l[0].devida(hoje));
        assert!(!l[1].feita && l[1].devida(hoje));
    }

    #[test]
    fn antes_do_dia_nao_e_devida() {
        let hoje = d(2026, 12, 13);
        let l = do_mes(vec![mensal("Ana", "", 20)], None, false, hoje).unwrap();
        assert_eq!(l[0].lembrete, d(2026, 12, 21));
        assert!(!l[0].devida(hoje));
        assert!(l[0].devida(d(2026, 12, 21)));
    }

    fn xml(n: u64, processada: &str, competencia: &str, doc: &str) -> (String, String) {
        let chave =
            rustnf::chave_dfe::montar_nfse(3550308, "11222333000181", n, "2612", Some(1), 2)
                .unwrap();
        let toma = if doc.len() == 11 {
            format!("<CPF>{doc}</CPF>")
        } else {
            format!("<CNPJ>{doc}</CNPJ>")
        };
        let x = format!(
            "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.01\"><infNFSe Id=\"NFS{chave}\">\
             <nNFSe>{n}</nNFSe><dhProc>{processada}</dhProc><cStat>100</cStat><ambGer>2</ambGer>\
             <valores><vLiq>50.00</vLiq></valores><DPS versao=\"1.01\"><infDPS Id=\"DPS1\"><tpAmb>2</tpAmb>\
             <serie>1</serie><nDPS>{n}</nDPS><dCompet>{competencia}</dCompet>\
             <toma>{toma}<xNome>Cliente</xNome></toma>\
             <valores><vServPrest><vServ>50.00</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>"
        );
        (chave, x)
    }

    fn guardar(notas: &Notas, n: u64, processada: &str, competencia: &str, doc: &str) -> String {
        let (chave, x) = xml(n, processada, competencia, doc);
        let r = crate::notas::Registro::da_nfse(&rustnf::nfse::leitura::ler_nfse(&x).unwrap());
        notas.guardar(&r, &x).unwrap();
        chave
    }

    #[test]
    fn nota_da_pasta_pela_competencia_faz_a_do_mes() {
        let p = crate::testes_comuns::PastaTemporaria::nova("mensal-pasta");
        let notas = Notas::abrir(p.caminho()).unwrap();
        let ana = "52998224725";
        // servico de novembro emitido em dezembro: nao faz a de dezembro
        guardar(&notas, 1, "2026-12-02T09:00:00-03:00", "2026-11-30", ana);
        let hoje = d(2026, 12, 13);
        let l = do_mes(vec![mensal("Ana", ana, 5)], Some(&notas), false, hoje).unwrap();
        assert!(!l[0].feita && l[0].devida(hoje));
        let chave = guardar(&notas, 2, "2026-12-05T09:00:00-03:00", "2026-12-05", ana);
        let l = do_mes(vec![mensal("Ana", ana, 5)], Some(&notas), false, hoje).unwrap();
        assert!(l[0].feita);
        assert_eq!(l[0].pela_nota.as_deref(), Some(chave.as_str()));
        // cancelada nao conta
        notas.definir_situacao(&chave, Situacao::Cancelada).unwrap();
        let l = do_mes(vec![mensal("Ana", ana, 5)], Some(&notas), false, hoje).unwrap();
        assert!(!l[0].feita);
    }

    #[test]
    fn a_nota_de_teste_e_a_cancelada_nao_fazem_o_mes() {
        let p = crate::testes_comuns::PastaTemporaria::nova("mensal-marca");
        let notas = Notas::abrir(p.caminho()).unwrap();
        let ana = "52998224725";
        let hoje = d(2026, 12, 13);
        // duas mensais do mesmo cliente: so' a marca diz qual foi feita
        let feita = |m: &Mensal, em_teste| {
            let outra = mensal("Escova", ana, 5);
            do_mes(vec![m.clone(), outra], Some(&notas), em_teste, hoje).unwrap()[0].feita
        };
        let mut corte = mensal("Corte", ana, 5);
        marcar(&mut corte, "2026-12", &"3".repeat(50), true);
        assert!(feita(&corte, true));
        assert!(!feita(&corte, false), "a nota de teste nao vale");

        let chave = guardar(&notas, 1, "2026-12-05T09:00:00-03:00", "2026-12-05", ana);
        marcar(&mut corte, "2026-12", &chave, false);
        assert!(feita(&corte, false));
        // um teste depois da nota de verdade nao faz a de verdade voltar a dever
        marcar(&mut corte, "2026-12", &"4".repeat(50), true);
        assert!(feita(&corte, false));

        notas
            .definir_situacao(&chave, Situacao::Substituida)
            .unwrap();
        assert!(feita(&corte, false), "a substituta tomou o lugar dela");
        notas.definir_situacao(&chave, Situacao::Cancelada).unwrap();
        assert!(!feita(&corte, false), "a cancelada pede outra nota");

        // o que a pessoa disse que fez vale nos dois
        marcar(&mut corte, "2026-12", "", true);
        assert!(feita(&corte, true) && feita(&corte, false));
    }

    #[test]
    fn dois_mensais_do_mesmo_cliente_so_pela_marca() {
        let p = crate::testes_comuns::PastaTemporaria::nova("mensal-dois");
        let notas = Notas::abrir(p.caminho()).unwrap();
        let ana = "52998224725";
        guardar(&notas, 1, "2026-12-05T09:00:00-03:00", "2026-12-05", ana);
        let hoje = d(2026, 12, 13);
        let mut corte = mensal("Corte", ana, 5);
        let escova = mensal("Escova", ana, 5);
        let l = do_mes(
            vec![corte.clone(), escova.clone()],
            Some(&notas),
            false,
            hoje,
        )
        .unwrap();
        assert!(l.iter().all(|x| !x.feita), "{l:?}");
        corte.feita = "2026-12".into();
        let l = do_mes(vec![corte, escova], Some(&notas), false, hoje).unwrap();
        assert_eq!(
            l.iter()
                .map(|x| (x.mensal.apelido.as_str(), x.feita))
                .collect::<Vec<_>>(),
            [("Corte", true), ("Escova", false)]
        );
    }
}
