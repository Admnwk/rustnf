// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de SERVICO: o que se presta (a NFS-e). A mercadoria da NF-e e da NFC-e nao entra aqui.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::item::Item;
use super::texto::{apelido, chave_normal, decimal, digitos, livre};

/// O grupo IBS/CBS do pedido, com os mesmos nomes de campo do pedido (`ibscbs.cind_op`, `ibscbs.cst`,
/// `ibscbs.cclass_trib`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IbsCbsDoServico {
    /// Indicador da operacao (`cIndOp`, 6 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cind_op: String,
    /// CST do IBS/CBS (3 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cst: String,
    /// Classificacao tributaria (`cClassTrib`, 6 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cclass_trib: String,
}

impl IbsCbsDoServico {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self) -> Result<(), String> {
        for (campo, o_que, tamanho) in [
            (&mut self.cind_op, "ibscbs.cind_op", 6),
            (&mut self.cst, "ibscbs.cst", 3),
            (&mut self.cclass_trib, "ibscbs.cclass_trib", 6),
        ] {
            if campo.trim().is_empty() {
                campo.clear();
                continue;
            }
            let d = digitos(campo);
            if d.len() != tamanho || d.len() != campo.trim().len() {
                return Err(format!("{o_que}: informe {tamanho} digitos"));
            }
            *campo = d;
        }
        Ok(())
    }
}

/// Um servico. Os campos vazios ficam fora do JSON.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Servico {
    /// Identificador curto escolhido por quem cadastra: e' com ele que se pede a nota. Unico, sem diferenca de
    /// maiusculas e de acentos.
    pub codigo: String,
    /// Descricao do servico: vai para a descricao do servico da DPS.
    pub descricao: String,
    /// Codigo de tributacao nacional (`cTribNac`, 6 digitos da Lista Nacional).
    pub ctribnac: String,
    /// Codigo NBS (9 digitos).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cnbs: String,
    /// Codigo de tributacao municipal, quando o municipio tem.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ctribmun: String,
    /// Aliquota do ISSQN em percentual (`valores.municipal.aliquota`), quando o seu regime a leva na nota.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub aliquota: String,
    /// O grupo IBS/CBS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ibscbs: Option<IbsCbsDoServico>,
    /// Valor padrao do servico (`valores.servico`), quando o pedido nao traz o valor.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub valor: String,
}

impl Servico {
    /// Completa o pedido da DPS (so' o que falta, o que o pedido traz vale): a descricao e os codigos do servico, o
    /// valor, a aliquota do ISSQN e o grupo IBS/CBS.
    pub fn completar(&self, pedido: &mut Map<String, Value>) {
        use crate::config::completar;
        let campos_do_servico = [
            ("descricao", &self.descricao),
            ("ctribnac", &self.ctribnac),
            ("cnbs", &self.cnbs),
            ("ctribmun", &self.ctribmun),
        ];
        if let Some(servico) = objeto(pedido, "servico") {
            for (chave, valor) in campos_do_servico {
                if !valor.is_empty() {
                    completar(servico, chave, json!(valor));
                }
            }
        }
        if !self.valor.is_empty() {
            if let Some(valores) = objeto(pedido, "valores") {
                completar(valores, "servico", json!(self.valor));
            }
        }
        if !self.aliquota.is_empty() {
            let municipal = objeto(pedido, "valores").and_then(|v| objeto(v, "municipal"));
            if let Some(m) = municipal {
                completar(m, "aliquota", json!(self.aliquota));
            }
        }
        if let Some(g) = self.ibscbs.as_ref().filter(|g| !g.vazio()) {
            if let Some(destino) = objeto(pedido, "ibscbs") {
                for (chave, valor) in [
                    ("cind_op", &g.cind_op),
                    ("cst", &g.cst),
                    ("cclass_trib", &g.cclass_trib),
                ] {
                    if !valor.is_empty() {
                        completar(destino, chave, json!(valor));
                    }
                }
            }
        }
    }
}

/// O objeto `chave` do pedido, criado se faltar ou se for `null`. Valor que nao e' objeto fica como esta (a leitura
/// da DPS recusa depois, com a mensagem de sempre) e devolve `None`.
fn objeto<'a>(pai: &'a mut Map<String, Value>, chave: &str) -> Option<&'a mut Map<String, Value>> {
    let v = pai
        .entry(chave.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if v.is_null() {
        *v = Value::Object(Map::new());
    }
    v.as_object_mut()
}

/// A aliquota (ja normalizada, com ponto) passa de 5%?
fn passa_de_cinco(aliquota: &str) -> bool {
    let (inteiro, fracao) = aliquota.split_once('.').unwrap_or((aliquota, ""));
    let inteiro: u64 = inteiro.parse().unwrap_or(u64::MAX);
    inteiro > 5 || (inteiro == 5 && fracao.bytes().any(|b| b != b'0'))
}

impl Item for Servico {
    const ARQUIVO: &'static str = "servicos.json";
    const LISTA: &'static str = "servicos";
    const ROTULO: &'static str = "servico";
    const ROTULO_DA_CHAVE: &'static str = "codigo";
    const COLUNAS: &'static [&'static str] = &[
        "codigo",
        "descricao",
        "ctribnac",
        "cnbs",
        "ctribmun",
        "aliquota",
        "valor",
        "ibscbs.cind_op",
        "ibscbs.cst",
        "ibscbs.cclass_trib",
    ];

    fn chave(&self) -> &str {
        &self.codigo
    }

    fn normalizar(&mut self) -> Result<(), String> {
        self.codigo = apelido(&self.codigo, "codigo")?;
        self.descricao = livre(&self.descricao, "descricao", 2000)?;
        if self.descricao.is_empty() {
            return Err("descricao: obrigatoria".into());
        }
        let nac = digitos(&self.ctribnac);
        if nac.len() != 6
            || self
                .ctribnac
                .chars()
                .any(|c| !(c.is_ascii_digit() || c == '.'))
        {
            return Err("ctribnac: informe o codigo de tributacao nacional, 6 digitos".into());
        }
        self.ctribnac = nac;
        if !self.cnbs.trim().is_empty() {
            let nbs = digitos(&self.cnbs);
            if nbs.len() != 9 || self.cnbs.chars().any(|c| !(c.is_ascii_digit() || c == '.')) {
                return Err("cnbs: informe o codigo NBS, 9 digitos".into());
            }
            self.cnbs = nbs;
        } else {
            self.cnbs.clear();
        }
        self.ctribmun = livre(&self.ctribmun, "ctribmun", 20)?;
        if !self.aliquota.trim().is_empty() {
            self.aliquota = decimal(&self.aliquota, "aliquota", 4)?;
            if passa_de_cinco(&self.aliquota) {
                return Err("aliquota: o ISSQN vai ate 5%".into());
            }
        } else {
            self.aliquota.clear();
        }
        if !self.valor.trim().is_empty() {
            self.valor = decimal(&self.valor, "valor", 2)?;
        } else {
            self.valor.clear();
        }
        if let Some(g) = &mut self.ibscbs {
            g.normalizar()?;
        }
        if self.ibscbs.as_ref().is_some_and(IbsCbsDoServico::vazio) {
            self.ibscbs = None;
        }
        Ok(())
    }

    fn nome(&self) -> &str {
        &self.descricao
    }

    fn texto_de_busca(&self) -> String {
        chave_normal(&format!(
            "{} {} {}",
            self.codigo, self.descricao, self.ctribnac
        ))
    }

    fn resumo(&self) -> Value {
        let mut r = json!({
            "codigo": self.codigo,
            "descricao": self.descricao,
            "ctribnac": self.ctribnac,
        });
        if !self.valor.is_empty() {
            r["valor"] = json!(self.valor);
        }
        r
    }

    fn linha(&self) -> Vec<String> {
        vec![
            self.codigo.clone(),
            self.descricao.clone(),
            self.ctribnac.clone(),
            self.valor.clone(),
        ]
    }

    fn descricao_curta(&self) -> String {
        format!("{} ({})", self.codigo, self.descricao)
    }

    fn mostrar_usado(&self) -> Value {
        json!({"codigo": self.codigo, "descricao": self.descricao})
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn servico() -> Servico {
        Servico {
            codigo: "Consulta".into(),
            descricao: "Consulta de rotina".into(),
            ctribnac: "04.01.01".into(),
            ..Servico::default()
        }
    }

    #[test]
    fn normaliza_os_codigos() {
        let mut s = servico();
        s.cnbs = "1.2345.6789".into();
        s.aliquota = "2,5".into();
        s.valor = "150,00".into();
        s.normalizar().unwrap();
        assert_eq!(
            (
                s.ctribnac.as_str(),
                s.cnbs.as_str(),
                s.aliquota.as_str(),
                s.valor.as_str()
            ),
            ("040101", "123456789", "2.5", "150.00")
        );
    }

    #[test]
    fn campo_vazio_fica_fora_do_json() {
        let mut s = servico();
        s.ibscbs = Some(IbsCbsDoServico::default());
        s.normalizar().unwrap();
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({"codigo": "Consulta", "descricao": "Consulta de rotina", "ctribnac": "040101"})
        );
    }

    #[test]
    fn recusa_o_que_nao_confere() {
        for mudar in [
            |s: &mut Servico| s.descricao = " ".into(),
            |s: &mut Servico| s.ctribnac = "4101".into(),
            |s: &mut Servico| s.cnbs = "123".into(),
            |s: &mut Servico| s.aliquota = "7".into(),
            |s: &mut Servico| s.aliquota = "abc".into(),
            |s: &mut Servico| s.valor = "1,234".into(),
            |s: &mut Servico| s.codigo = "a/b".into(),
            |s: &mut Servico| {
                s.ibscbs = Some(IbsCbsDoServico {
                    cst: "12".into(),
                    ..IbsCbsDoServico::default()
                });
            },
        ] {
            let mut s = servico();
            mudar(&mut s);
            assert!(s.normalizar().is_err(), "{s:?}");
        }
    }

    #[test]
    fn completa_so_o_que_o_pedido_nao_traz() {
        let mut s = servico();
        s.valor = "150".into();
        s.aliquota = "2.5".into();
        s.ibscbs = Some(IbsCbsDoServico {
            cind_op: "100301".into(),
            cst: "000".into(),
            cclass_trib: "000001".into(),
        });
        s.cnbs = "123456789".into();
        s.normalizar().unwrap();
        let mut pedido = json!({
            "servico": {"descricao": "texto do pedido"},
            "valores": {"servico": "99", "municipal": {"retencao": 2}},
            "ibscbs": {"cst": "200"}
        });
        s.completar(pedido.as_object_mut().unwrap());
        assert_eq!(pedido["servico"]["descricao"], "texto do pedido");
        assert_eq!(pedido["servico"]["ctribnac"], "040101");
        assert_eq!(pedido["servico"]["cnbs"], "123456789");
        assert_eq!(pedido["valores"]["servico"], "99");
        assert_eq!(pedido["valores"]["municipal"]["aliquota"], "2.5");
        assert_eq!(pedido["valores"]["municipal"]["retencao"], 2);
        assert_eq!(pedido["ibscbs"]["cst"], "200");
        assert_eq!(pedido["ibscbs"]["cind_op"], "100301");
        assert_eq!(pedido["ibscbs"]["cclass_trib"], "000001");
    }

    #[test]
    fn pedido_vazio_ganha_os_grupos() {
        let mut s = servico();
        s.valor = "10".into();
        s.normalizar().unwrap();
        let mut pedido = json!({});
        s.completar(pedido.as_object_mut().unwrap());
        assert_eq!(
            pedido,
            json!({
                "servico": {"descricao": "Consulta de rotina", "ctribnac": "040101"},
                "valores": {"servico": "10"}
            })
        );
    }
}
