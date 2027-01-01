// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cursor da distribuicao: o que a aplicacao guarda entre uma chamada e outra.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::super::base::ErroNfse;

/// Quanto se espera depois do "nenhum documento": uma hora (Manual dos Municipios, secao 1.4.2, alinea b; FAQ NFS-e v1.3).
pub const ESPERA: Duration = Duration::hours(1);

/// Uma faixa de NSU, com as duas pontas dentro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaixaNsuAdn {
    /// O primeiro NSU da faixa.
    pub inicio: u64,
    /// O ultimo NSU da faixa.
    pub fim: u64,
}

impl FaixaNsuAdn {
    /// Quantos NSU a faixa tem.
    #[must_use]
    pub fn tamanho(&self) -> u64 {
        self.fim.saturating_sub(self.inicio).saturating_add(1)
    }
}

/// O estado da distribuicao do titular de UM certificado em UM ambiente. A aplicacao o PERSISTE (`para_json`) na mesma
/// gravacao dos documentos do lote.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CursorAdn {
    /// O maior NSU recebido. So' anda para a frente, e so' para um NSU que a API entregou (zero: nada recebido ainda).
    #[serde(default)]
    pub ult_nsu: u64,
    /// So' depois deste instante se pede a distribuicao de novo (uma hora depois do "nenhum documento").
    #[serde(default)]
    pub espera_ate: Option<DateTime<Utc>>,
    /// NSU que faltaram no meio dos lotes: a biblioteca os busca um a um (`lote=false`) e os tira daqui.
    #[serde(default)]
    pub lacunas: Vec<FaixaNsuAdn>,
}

impl CursorAdn {
    /// O cursor de quem nunca consultou.
    #[must_use]
    pub fn novo() -> CursorAdn {
        CursorAdn::default()
    }

    /// A espera que ainda vale em `agora`, se houver.
    #[must_use]
    pub fn aguardar_ate(&self, agora: DateTime<Utc>) -> Option<DateTime<Utc>> {
        // a espera e' de uma hora: a que passa de duas foi gravada com o relogio adiantado, e prenderia a busca por dias
        self.espera_ate
            .filter(|ate| *ate > agora && *ate <= agora + chrono::Duration::hours(2))
    }

    /// A espera gravada, para mostrar: a que passou continua dita, e a que a busca nao respeita (mais de duas horas adiante,
    /// gravada com o relogio adiantado) nao se mostra.
    #[must_use]
    pub fn espera_a_mostrar(&self, agora: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.espera_ate
            .filter(|ate| *ate <= agora || self.aguardar_ate(agora).is_some())
    }

    /// O primeiro NSU que falta, se algum.
    #[must_use]
    pub fn proxima_lacuna(&self) -> Option<u64> {
        self.lacunas.first().map(|f| f.inicio)
    }

    /// Tira o NSU das lacunas (achado, ou a API disse que ele nao existe). NSU que nao era lacuna nao muda nada.
    pub fn resolver(&mut self, nsu: u64) {
        let mut novas = Vec::with_capacity(self.lacunas.len() + 1);
        for f in self.lacunas.drain(..) {
            if nsu < f.inicio || nsu > f.fim {
                novas.push(f);
                continue;
            }
            if nsu > f.inicio {
                novas.push(FaixaNsuAdn {
                    inicio: f.inicio,
                    fim: nsu - 1,
                });
            }
            if nsu < f.fim {
                novas.push(FaixaNsuAdn {
                    inicio: nsu + 1,
                    fim: f.fim,
                });
            }
        }
        self.lacunas = novas;
    }

    /// Junta as faixas novas as do cursor, em ordem e sem sobrepor.
    pub(super) fn somar_lacunas(&mut self, novas: Vec<FaixaNsuAdn>) {
        self.lacunas.extend(novas);
        self.lacunas.sort_by_key(|f| f.inicio);
        let mut juntas: Vec<FaixaNsuAdn> = Vec::with_capacity(self.lacunas.len());
        for f in self.lacunas.drain(..) {
            match juntas.last_mut() {
                Some(u) if f.inicio <= u.fim.saturating_add(1) => u.fim = u.fim.max(f.fim),
                _ => juntas.push(f),
            }
        }
        self.lacunas = juntas;
    }

    /// O cursor em texto JSON, para a aplicacao guardar.
    #[must_use]
    pub fn para_json(&self) -> String {
        // nao falha: o serde_json so' recusa mapa com chave que nao e' texto ou um Serialize que decide falhar, e o
        // cursor e' feito de inteiros, uma data e uma lista de faixas de inteiros
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Le o cursor que [`CursorAdn::para_json`] escreveu. Texto vazio e' o cursor de quem nunca consultou.
    ///
    /// # Errors
    ///
    /// [`ErroNfse`] (campo `cursor`) se o texto nao e' o cursor, ou se uma lacuna vem com o inicio depois do fim. Cursor
    /// torto NAO vira "recomece do zero": recomecar rele tudo o que ja foi gravado.
    pub fn de_json(texto: &str) -> Result<CursorAdn, ErroNfse> {
        if texto.trim().is_empty() {
            return Ok(CursorAdn::novo());
        }
        let c: CursorAdn = serde_json::from_str(texto)
            .map_err(|_| ErroNfse::novo("cursor", "cursor da distribuicao ilegivel"))?;
        if c.lacunas.iter().any(|f| f.inicio > f.fim || f.inicio == 0) {
            return Err(ErroNfse::novo(
                "cursor",
                "cursor da distribuicao: lacuna invertida ou comecando em zero",
            ));
        }
        Ok(c)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod testes {
    use super::*;

    fn faixa(a: u64, b: u64) -> FaixaNsuAdn {
        FaixaNsuAdn { inicio: a, fim: b }
    }

    #[test]
    fn resolver_parte_a_faixa_sem_perder_nsu() {
        let mut c = CursorAdn::novo();
        c.lacunas = vec![faixa(5, 9)];
        c.resolver(7);
        assert_eq!(c.lacunas, vec![faixa(5, 6), faixa(8, 9)]);
        c.resolver(5);
        c.resolver(9);
        assert_eq!(c.lacunas, vec![faixa(6, 6), faixa(8, 8)]);
        c.resolver(6);
        c.resolver(8);
        c.resolver(8);
        assert!(c.lacunas.is_empty());
    }

    #[test]
    fn somar_junta_faixas_coladas() {
        let mut c = CursorAdn::novo();
        c.lacunas = vec![faixa(5, 6)];
        c.somar_lacunas(vec![faixa(7, 9), faixa(20, 20)]);
        assert_eq!(c.lacunas, vec![faixa(5, 9), faixa(20, 20)]);
    }

    #[test]
    fn json_vai_e_volta_e_recusa_torto() {
        let c = CursorAdn {
            ult_nsu: 77,
            espera_ate: Some(Utc::now()),
            lacunas: vec![faixa(3, 4)],
        };
        assert_eq!(CursorAdn::de_json(&c.para_json()).unwrap(), c);
        assert_eq!(CursorAdn::de_json("").unwrap(), CursorAdn::novo());
        assert_eq!(CursorAdn::de_json("{}").unwrap(), CursorAdn::novo());
        for torto in [
            "{\"ult_nsu\":\"abc\"}",
            "{\"lacunas\":[{\"inicio\":9,\"fim\":3}]}",
            "{\"espera_ate\":\"ontem\"}",
            "nao e json",
        ] {
            assert!(CursorAdn::de_json(torto).is_err(), "{torto}");
        }
    }

    #[test]
    fn a_espera_vencida_nao_conta() {
        let agora = Utc::now();
        let mut c = CursorAdn {
            espera_ate: Some(agora + ESPERA),
            ..CursorAdn::novo()
        };
        assert_eq!(c.aguardar_ate(agora), Some(agora + ESPERA));
        assert_eq!(c.aguardar_ate(agora + ESPERA), None);
        // gravada com o relogio adiantado em um mes: acertado o relogio, ela nao prende a busca
        c.espera_ate = Some(agora + chrono::Duration::days(31));
        assert_eq!(c.aguardar_ate(agora), None);
    }
}
