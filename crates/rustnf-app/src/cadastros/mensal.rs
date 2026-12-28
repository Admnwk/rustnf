// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro da NOTA MENSAL: o servico que se presta todo mes ao mesmo cliente. O programa lembra no dia; quem emite
//! continua sendo a pessoa, que revisa e confirma (o dia e a regra do mes estao em [`crate::mensal`]).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::cliente::conferir_documento;
use super::item::Item;
use super::texto::{alfanumerico, apelido, chave_normal, decimal, digitos, livre, mascarar};

/// Uma nota mensal. Os campos vazios ficam fora do JSON.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mensal {
    /// Identificador curto escolhido por quem cadastra. Unico, sem diferenca de maiusculas e de acentos.
    pub apelido: String,
    /// CPF ou CNPJ do tomador, so' digitos; vazio = tomador nao identificado.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tomador_documento: String,
    /// Nome do tomador.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tomador_nome: String,
    /// Codigo de tributacao nacional (`cTribNac`, 6 digitos).
    pub ctribnac: String,
    /// Descricao do servico.
    pub descricao: String,
    /// Valor do servico com ponto (`150.00`); vazio = valor a confirmar a cada mes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub valor: String,
    /// Dia do mes, de 1 a 31 (no mes mais curto vale o ultimo dia).
    pub dia: u8,
    /// O ultimo mes (`AAAA-MM`) dado como feito; vazio = nenhum.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub feita: String,
    /// A nota que fez o mes `feita`; vazia = a pessoa disse que ja fez (ou a marca e' de antes deste campo).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub feita_chave: String,
    /// A nota `feita_chave` saiu no ambiente de testes: nao faz o mes na producao.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub feita_em_teste: bool,
    /// O tomador retem o ISS; `None` = a nota mensal gravada antes de o campo existir, que nao diz. Fora do CSV: so' o celular
    /// tem nota mensal, e la' nao ha importacao.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iss_retido: Option<bool>,
}

/// `AAAA-MM` com mes de 01 a 12?
#[must_use]
pub fn mes_valido(texto: &str) -> bool {
    let b = texto.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().chain(&b[5..]).all(u8::is_ascii_digit)
        && matches!(texto[5..].parse::<u8>(), Ok(1..=12))
}

impl Item for Mensal {
    const ARQUIVO: &'static str = "mensais.json";
    const LISTA: &'static str = "mensais";
    const ROTULO: &'static str = "nota mensal";
    const ROTULO_DA_CHAVE: &'static str = "apelido";
    const COLUNAS: &'static [&'static str] = &[
        "apelido",
        "tomador_documento",
        "tomador_nome",
        "ctribnac",
        "descricao",
        "valor",
        "dia",
        "feita",
    ];
    const NUMERICAS: &'static [&'static str] = &["dia"];

    fn chave(&self) -> &str {
        &self.apelido
    }

    fn normalizar(&mut self) -> Result<(), String> {
        self.apelido = apelido(&self.apelido, "apelido")?;
        self.tomador_documento =
            alfanumerico(&self.tomador_documento.replace(['.', '-', '/', ' '], ""));
        if !self.tomador_documento.is_empty() {
            conferir_documento(&self.tomador_documento)
                .map_err(|m| m.replacen("documento", "tomador_documento", 1))?;
        }
        self.tomador_nome = livre(&self.tomador_nome, "tomador_nome", 300)?;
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
        self.descricao = livre(&self.descricao, "descricao", 2000)?;
        if self.descricao.is_empty() {
            return Err("descricao: obrigatoria".into());
        }
        if self.valor.trim().is_empty() {
            self.valor.clear();
        } else {
            self.valor = decimal(&self.valor.replace(',', "."), "valor", 2)?;
        }
        if !(1..=31).contains(&self.dia) {
            return Err("dia: informe o dia do mes, de 1 a 31".into());
        }
        if self.iss_retido == Some(true) && self.tomador_documento.is_empty() {
            return Err(
                "iss_retido: quem retem o ISS e' o cliente; informe o CPF ou CNPJ dele".into(),
            );
        }
        self.feita = self.feita.trim().to_owned();
        if !self.feita.is_empty() && !mes_valido(&self.feita) {
            return Err("feita: informe o mes como AAAA-MM".into());
        }
        self.feita_chave = self.feita_chave.trim().to_owned();
        Ok(())
    }

    fn documento(&self) -> Option<&str> {
        (!self.tomador_documento.is_empty()).then_some(self.tomador_documento.as_str())
    }

    fn nome(&self) -> &str {
        &self.apelido
    }

    fn texto_de_busca(&self) -> String {
        chave_normal(&format!(
            "{} {} {} {}",
            self.apelido, self.tomador_nome, self.descricao, self.ctribnac
        ))
    }

    fn resumo(&self) -> Value {
        json!({
            "apelido": self.apelido,
            "tomador": self.documento().map(mascarar),
            "descricao": self.descricao,
            "valor": (!self.valor.is_empty()).then_some(&self.valor),
            "dia": self.dia,
        })
    }

    fn linha(&self) -> Vec<String> {
        vec![
            self.apelido.clone(),
            self.documento().map(mascarar).unwrap_or_default(),
            self.descricao.clone(),
            if self.valor.is_empty() {
                "a confirmar".into()
            } else {
                self.valor.clone()
            },
            self.dia.to_string(),
        ]
    }

    fn descricao_curta(&self) -> String {
        format!("{} (dia {}, {})", self.apelido, self.dia, self.descricao)
    }

    fn mostrar_usado(&self) -> Value {
        json!({"apelido": self.apelido})
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mensal() -> Mensal {
        Mensal {
            apelido: "Ana".into(),
            tomador_documento: "529.982.247-25".into(),
            tomador_nome: "Ana Souza".into(),
            ctribnac: "06.01.01".into(),
            descricao: "Corte de cabelo".into(),
            valor: "50,5".into(),
            dia: 10,
            ..Mensal::default()
        }
    }

    #[test]
    fn a_retencao_do_iss_exige_o_tomador_e_a_mensal_antiga_nao_a_diz() {
        let mut m = mensal();
        m.normalizar().unwrap();
        assert!(serde_json::to_value(&m)
            .unwrap()
            .get("iss_retido")
            .is_none());
        m.iss_retido = Some(true);
        m.normalizar().unwrap();
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(serde_json::from_value::<Mensal>(v).unwrap(), m);
        m.tomador_documento.clear();
        assert!(m.normalizar().unwrap_err().starts_with("iss_retido"));
    }

    #[test]
    fn normaliza_documento_codigo_e_valor() {
        let mut m = mensal();
        m.normalizar().unwrap();
        assert_eq!(
            (
                m.tomador_documento.as_str(),
                m.ctribnac.as_str(),
                m.valor.as_str()
            ),
            ("52998224725", "060101", "50.5")
        );
    }

    #[test]
    fn sem_valor_e_a_confirmar_e_fica_fora_do_json() {
        let mut m = mensal();
        m.valor = " ".into();
        m.tomador_documento.clear();
        m.tomador_nome.clear();
        m.normalizar().unwrap();
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            json!({"apelido": "Ana", "ctribnac": "060101", "descricao": "Corte de cabelo", "dia": 10})
        );
        assert_eq!(m.linha()[3], "a confirmar");
    }

    #[test]
    fn recusa_o_que_nao_confere() {
        let mudancas: [fn(&mut Mensal); 9] = [
            |x| x.dia = 0,
            |x| x.dia = 32,
            |x| x.descricao = " ".into(),
            |x| x.ctribnac = "0601".into(),
            |x| x.tomador_documento = "52998224724".into(),
            |x| x.valor = "1,234".into(),
            |x| x.feita = "2026-13".into(),
            |x| x.feita = "12/2026".into(),
            |x| x.apelido = "a/b".into(),
        ];
        for mudar in mudancas {
            let mut m = mensal();
            mudar(&mut m);
            assert!(m.normalizar().is_err(), "{m:?}");
        }
        let mut m = mensal();
        m.dia = 31;
        m.feita = "2026-12".into();
        assert!(m.normalizar().is_ok());
    }

    #[test]
    fn mes_valido_so_aaaa_mm() {
        assert!(mes_valido("2026-01") && mes_valido("2026-12"));
        assert!(!mes_valido("2026-00") && !mes_valido("2026-1") && !mes_valido("2026/01"));
    }
}
