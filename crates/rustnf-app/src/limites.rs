// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os limites de `[limites]`: valor por nota, valor no dia e quantidade de notas no dia.
//!
//! Valem para o que chega por HTTP e MCP (ao preparar e de novo ao confirmar, porque outras notas podem ter saido
//! no meio) e para a confirmacao pela linha de comando (que a pessoa pode passar por cima). A emissao direta pela
//! linha de comando NAO e' limitada: e' a pessoa no terminal.
//!
//! O consumo do dia vem dos indices da pasta de notas (NFS-e, NF-e e NFC-e). "Dia" e' a data local desta maquina,
//! comparada com a data com que o indice guarda cada nota (os 10 primeiros caracteres do instante da Sefin/SEFAZ,
//! que ja vem no horario de Brasilia). Contam as notas autorizadas e as canceladas (emitir e cancelar nao contorna o
//! limite); nao contam a NF-e denegada, a pendente, a em EPEC e a faixa inutilizada.

use std::path::Path;

use chrono::Local;

use crate::config;
use crate::erro::Erro;
use crate::notas::nfe::{NotasNfe, Situacao as SituacaoNfe};
use crate::notas::Notas;
use crate::pedido::centavos;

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

/// A data de hoje na maquina, `AAAA-MM-DD`.
#[must_use]
pub fn hoje() -> String {
    Local::now().format("%Y-%m-%d").to_string()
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
    let mut c = Consumo::default();
    for r in Notas::abrir(raiz)?.listar()? {
        if r.emissao.starts_with(dia) {
            c.notas += 1;
            c.centavos += centavos(&r.valor_servico).unwrap_or(0);
        }
    }
    for pasta in [NotasNfe::abrir(raiz)?, NotasNfe::abrir_nfce(raiz)?] {
        for r in pasta.listar()? {
            let conta = matches!(r.situacao, SituacaoNfe::Autorizada | SituacaoNfe::Cancelada);
            if conta && r.emissao.starts_with(dia) {
                c.notas += 1;
                c.centavos += centavos(&r.valor).unwrap_or(0);
            }
        }
    }
    Ok(c)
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
}
