// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de CLIENTE: quem recebe a nota (o tomador da NFS-e, o destinatario da NF-e, o consumidor da NFC-e).

use rustnf::chave_dfe::{cnpj_valido, cpf_valido};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::item::Item;
use super::texto::{alfanumerico, apelido, chave_normal, digitos, livre, mascarar, u8_flexivel};
use crate::notas::sem_acento;

/// Endereco do cliente: o mesmo formato do endereco do tomador no pedido da DPS (`cmun`, `cep`, ...) e, para a NF-e,
/// o nome do municipio e a UF. Sem `uf`, a NF-e usa a do codigo do municipio.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Endereco {
    /// Logradouro.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub logradouro: String,
    /// Numero.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub numero: String,
    /// Bairro.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bairro: String,
    /// Codigo IBGE do municipio, 7 digitos.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cmun: String,
    /// CEP, 8 digitos.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cep: String,
    /// Complemento.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub complemento: String,
    /// Nome do municipio (a NF-e leva o nome junto do codigo).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub municipio: String,
    /// UF, duas letras (a NF-e leva a UF junto do codigo do municipio).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uf: String,
    /// Pais, codigo ISO (cliente do exterior, so' na NFS-e).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pais: String,
    /// Codigo postal (cliente do exterior).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cod_postal: String,
    /// Cidade (cliente do exterior).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cidade: String,
    /// Estado ou provincia (cliente do exterior).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub estado: String,
}

impl Endereco {
    fn vazio(&self) -> bool {
        *self == Self::default()
    }

    fn normalizar(&mut self) -> Result<(), String> {
        for (campo, o_que, maximo) in [
            (&mut self.logradouro, "endereco.logradouro", 125),
            (&mut self.numero, "endereco.numero", 60),
            (&mut self.bairro, "endereco.bairro", 60),
            (&mut self.complemento, "endereco.complemento", 156),
            (&mut self.municipio, "endereco.municipio", 60),
            (&mut self.pais, "endereco.pais", 2),
            (&mut self.cod_postal, "endereco.cod_postal", 20),
            (&mut self.cidade, "endereco.cidade", 60),
            (&mut self.estado, "endereco.estado", 60),
        ] {
            *campo = livre(campo, o_que, maximo)?;
        }
        self.cep = numerico(&self.cep, "endereco.cep", 8)?;
        self.cmun = numerico(&self.cmun, "endereco.cmun", 7)?;
        self.uf = self.uf.trim().to_ascii_uppercase();
        if !self.uf.is_empty()
            && !(self.uf.len() == 2 && self.uf.bytes().all(|b| b.is_ascii_uppercase()))
        {
            return Err("endereco.uf: informe a sigla de duas letras".into());
        }
        self.pais = self.pais.to_ascii_uppercase();
        Ok(())
    }

    /// A UF do endereco: a informada ou a do codigo do municipio.
    fn uf_efetiva(&self) -> Option<String> {
        if !self.uf.is_empty() {
            return Some(self.uf.clone());
        }
        let codigo = self.cmun.get(..2)?;
        UFS.iter()
            .find(|(c, _)| *c == codigo)
            .map(|(_, sigla)| (*sigla).to_string())
    }
}

/// Codigo IBGE da UF (os dois primeiros digitos do codigo do municipio) e a sigla.
const UFS: [(&str, &str); 27] = [
    ("11", "RO"),
    ("12", "AC"),
    ("13", "AM"),
    ("14", "RR"),
    ("15", "PA"),
    ("16", "AP"),
    ("17", "TO"),
    ("21", "MA"),
    ("22", "PI"),
    ("23", "CE"),
    ("24", "RN"),
    ("25", "PB"),
    ("26", "PE"),
    ("27", "AL"),
    ("28", "SE"),
    ("29", "BA"),
    ("31", "MG"),
    ("32", "ES"),
    ("33", "RJ"),
    ("35", "SP"),
    ("41", "PR"),
    ("42", "SC"),
    ("43", "RS"),
    ("50", "MS"),
    ("51", "MT"),
    ("52", "GO"),
    ("53", "DF"),
];

/// So' digitos, com um tamanho certo (ou vazio).
fn numerico(texto: &str, o_que: &str, tamanho: usize) -> Result<String, String> {
    let d = digitos(texto);
    if d.is_empty() && texto.trim().is_empty() {
        return Ok(d);
    }
    if d.len() != tamanho {
        return Err(format!("{o_que}: informe {tamanho} digitos"));
    }
    Ok(d)
}

/// Um cliente. Os campos vazios ficam fora do JSON.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cliente {
    /// Nome curto escolhido por quem cadastra: e' com ele que se pede a nota. Unico, sem diferenca de maiusculas
    /// e de acentos.
    pub apelido: String,
    /// CPF ou CNPJ (so' digitos e, no CNPJ alfanumerico, letras), conferido pelo digito verificador.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub documento: String,
    /// Nome ou razao social.
    pub nome: String,
    /// Inscricao municipal.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub inscricao_municipal: String,
    /// Inscricao estadual (de 2 a 14 digitos) ou `ISENTO`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub inscricao_estadual: String,
    /// Indicador da IE do destinatario na NF-e (`indIEDest`): 1 contribuinte, 2 isento, 9 nao contribuinte. Sem ele,
    /// a NF-e deduz da inscricao estadual.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "u8_flexivel"
    )]
    pub indicador_ie: Option<u8>,
    /// NIF, para o cliente do exterior que nao tem CPF nem CNPJ (so' na NFS-e).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub nif: String,
    /// Motivo de nao ter NIF: 0 nao informado, 1 dispensado, 2 nao exigencia (so' na NFS-e).
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "u8_flexivel"
    )]
    pub sem_nif: Option<u8>,
    /// Endereco.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endereco: Option<Endereco>,
    /// E-mail.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub email: String,
    /// Telefone, so' digitos (de 6 a 14).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub telefone: String,
}

impl Cliente {
    /// Cliente do exterior: sem CPF nem CNPJ.
    #[must_use]
    pub fn e_do_exterior(&self) -> bool {
        self.documento.is_empty()
    }

    /// O cliente como `tomador` do pedido da DPS: so' os campos que a DPS le, sem os vazios.
    #[must_use]
    pub fn para_tomador(&self) -> Value {
        let mut t = Map::new();
        let mut poe = |chave: &str, valor: &str| {
            if !valor.is_empty() {
                t.insert(chave.into(), json!(valor));
            }
        };
        poe("nome", &self.nome);
        poe("documento", &self.documento);
        poe("nif", &self.nif);
        poe("im", &self.inscricao_municipal);
        poe("fone", &self.telefone);
        poe("email", &self.email);
        if let Some(n) = self.sem_nif {
            t.insert("sem_nif".into(), json!(n));
        }
        if let Some(e) = &self.endereco {
            let mut ender = Map::new();
            for (chave, valor) in [
                ("logradouro", &e.logradouro),
                ("numero", &e.numero),
                ("bairro", &e.bairro),
                ("cmun", &e.cmun),
                ("cep", &e.cep),
                ("complemento", &e.complemento),
                ("pais", &e.pais),
                ("cod_postal", &e.cod_postal),
                ("cidade", &e.cidade),
                ("estado", &e.estado),
            ] {
                if !valor.is_empty() {
                    ender.insert(chave.into(), json!(valor));
                }
            }
            if !ender.is_empty() {
                t.insert("endereco".into(), Value::Object(ender));
            }
        }
        Value::Object(t)
    }

    /// O cliente como `dest` do pedido da NF-e (`modelo` 55) ou da NFC-e (65). Na NFC-e o indicador da IE e' sempre 9
    /// e a inscricao nao vai.
    ///
    /// # Errors
    ///
    /// Texto da recusa quando o cliente e' do exterior (so' a NFS-e o aceita por referencia).
    pub fn para_dest(&self, modelo: u8) -> Result<Value, String> {
        if self.e_do_exterior() {
            return Err(format!(
                "o cliente '{}' e' do exterior: so' a NFS-e aceita cliente do exterior por referencia; informe o dest no pedido",
                self.apelido
            ));
        }
        let mut d = Map::new();
        d.insert("documento".into(), json!(self.documento));
        d.insert("nome".into(), json!(self.nome));
        if !self.email.is_empty() {
            d.insert("email".into(), json!(self.email));
        }
        if modelo == 65 {
            d.insert("ind_ie_dest".into(), json!(9));
        } else {
            let (indicador, ie) = self.ie_da_nfe();
            d.insert("ind_ie_dest".into(), json!(indicador));
            if let Some(ie) = ie {
                d.insert("ie".into(), json!(ie));
            }
            if !self.inscricao_municipal.is_empty() {
                d.insert("im".into(), json!(self.inscricao_municipal));
            }
        }
        if let Some(e) = self.endereco.as_ref().filter(|e| !e.vazio()) {
            let mut ender = Map::new();
            let uf = e.uf_efetiva().unwrap_or_default();
            for (chave, valor) in [
                ("logradouro", e.logradouro.as_str()),
                ("numero", e.numero.as_str()),
                ("bairro", e.bairro.as_str()),
                ("cod_municipio", e.cmun.as_str()),
                ("municipio", e.municipio.as_str()),
                ("uf", uf.as_str()),
                ("cep", e.cep.as_str()),
                ("complemento", e.complemento.as_str()),
                ("fone", self.telefone.as_str()),
            ] {
                if !valor.is_empty() {
                    ender.insert(chave.into(), json!(valor));
                }
            }
            d.insert("endereco".into(), Value::Object(ender));
        }
        Ok(Value::Object(d))
    }

    /// O indicador da IE e a inscricao que a NF-e leva: `ISENTO` e' indicador 2 e nao vai como `IE`; inscricao em
    /// digitos e' indicador 1; sem inscricao, 9. O `indicador_ie` do cadastro vale sobre a deducao.
    fn ie_da_nfe(&self) -> (u8, Option<String>) {
        let ie = (!self.inscricao_estadual.is_empty() && self.inscricao_estadual != "ISENTO")
            .then(|| self.inscricao_estadual.clone());
        let deduzido = match (&ie, self.inscricao_estadual.as_str()) {
            (Some(_), _) => 1,
            (None, "ISENTO") => 2,
            _ => 9,
        };
        let indicador = self.indicador_ie.unwrap_or(deduzido);
        // o indicador 9 (nao contribuinte) nao leva inscricao
        (indicador, ie.filter(|_| indicador != 9))
    }
}

impl Item for Cliente {
    const ARQUIVO: &'static str = "clientes.json";
    const LISTA: &'static str = "clientes";
    const ROTULO: &'static str = "cliente";
    const ROTULO_DA_CHAVE: &'static str = "apelido";
    const COLUNAS: &'static [&'static str] = &[
        "apelido",
        "documento",
        "nome",
        "inscricao_municipal",
        "inscricao_estadual",
        "indicador_ie",
        "nif",
        "sem_nif",
        "email",
        "telefone",
        "endereco.logradouro",
        "endereco.numero",
        "endereco.bairro",
        "endereco.cmun",
        "endereco.cep",
        "endereco.complemento",
        "endereco.municipio",
        "endereco.uf",
        "endereco.pais",
        "endereco.cod_postal",
        "endereco.cidade",
        "endereco.estado",
    ];

    const NUMERICAS: &'static [&'static str] = &["indicador_ie", "sem_nif"];

    fn chave(&self) -> &str {
        &self.apelido
    }

    fn normalizar(&mut self) -> Result<(), String> {
        self.apelido = apelido(&self.apelido, "apelido")?;
        self.nome = livre(&self.nome, "nome", 150)?;
        if self.nome.is_empty() {
            return Err("nome: obrigatorio".into());
        }
        self.documento = alfanumerico(&self.documento.replace(['.', '-', '/', ' '], ""));
        let (tem_doc, tem_nif, tem_sem_nif) = (
            !self.documento.is_empty(),
            !self.nif.trim().is_empty(),
            self.sem_nif.is_some(),
        );
        if usize::from(tem_doc) + usize::from(tem_nif) + usize::from(tem_sem_nif) != 1 {
            return Err(
                "documento: informe o CPF ou o CNPJ; so' o cliente do exterior leva, no lugar, o nif ou o sem_nif (um deles)"
                    .into(),
            );
        }
        if tem_doc {
            conferir_documento(&self.documento)?;
        }
        self.nif = livre(&self.nif, "nif", 40)?;
        if self.sem_nif.is_some_and(|n| n > 2) {
            return Err("sem_nif: use 0, 1 ou 2".into());
        }
        self.inscricao_municipal = livre(&self.inscricao_municipal, "inscricao_municipal", 15)?;
        self.inscricao_estadual = inscricao_estadual(&self.inscricao_estadual)?;
        match self.indicador_ie {
            None | Some(2 | 9) => {}
            Some(1) if digitos(&self.inscricao_estadual).len() >= 2 => {}
            Some(1) => {
                return Err(
                    "indicador_ie: o indicador 1 (contribuinte) exige a inscricao_estadual".into(),
                )
            }
            Some(_) => return Err("indicador_ie: use 1, 2 ou 9".into()),
        }
        self.email = self.email.trim().to_string();
        if !self.email.is_empty()
            && (!self.email.contains('@')
                || self.email.contains(char::is_whitespace)
                || self.email.chars().count() > 80)
        {
            return Err("email: informe um e-mail valido, com ate 80 caracteres".into());
        }
        self.telefone = digitos(&self.telefone);
        if !self.telefone.is_empty() && !(6..=14).contains(&self.telefone.len()) {
            return Err("telefone: informe de 6 a 14 digitos".into());
        }
        if let Some(e) = &mut self.endereco {
            e.normalizar()?;
        }
        if self.endereco.as_ref().is_some_and(Endereco::vazio) {
            self.endereco = None;
        }
        Ok(())
    }

    /// O codigo, o nome e a UF do municipio andam juntos: a planilha que muda um sem ter a coluna do outro deixaria o cliente
    /// com o codigo de uma cidade e o nome de outra. O que ficou da cidade antiga sai (a nota pede o que faltar).
    fn depois_da_planilha(&mut self, antes: &Self, colunas: &[&str]) {
        let (Some(e), Some(a)) = (&mut self.endereco, &antes.endereco) else {
            return;
        };
        let tem = |c: &str| colunas.contains(&c);
        let mudou = |de: &str, para: &str| {
            !de.is_empty() && !para.is_empty() && chave_normal(de) != chave_normal(para)
        };
        // o cadastro pode ter so' o codigo: o nome da cidade de antes e' o da tabela
        let nome_antes = if a.municipio.is_empty() {
            rustnf::danfse::municipio::buscar(&a.cmun).map_or_else(String::new, |(nome, _)| nome)
        } else {
            a.municipio.clone()
        };
        // o antigo que nao tinha o codigo: a cidade do codigo novo se compara com o nome e a UF dele
        let do_codigo = (a.cmun.is_empty())
            .then(|| rustnf::danfse::municipio::buscar(&e.cmun))
            .flatten();
        let uf_antes = a.uf_efetiva();
        let codigo = mudou(&a.cmun, &e.cmun)
            || do_codigo.is_some_and(|(n, u)| {
                mudou(&nome_antes, &n) || uf_antes.as_deref().is_some_and(|de| mudou(de, &u))
            });
        let nome = mudou(&nome_antes, &e.municipio);
        // CALADO-OK: sem UF conhecida, a digitada conta como mudanca
        let uf = mudou(&a.uf_efetiva().unwrap_or_default(), &e.uf);
        if (nome || uf) && !tem("endereco.cmun") {
            e.cmun.clear();
        }
        if (codigo || uf) && !tem("endereco.municipio") {
            e.municipio.clear();
        }
        if (codigo || nome) && !tem("endereco.uf") {
            e.uf.clear();
        }
        // a rua e o CEP da cidade antiga tambem nao servem na nova
        if codigo || nome || uf {
            for (coluna, campo) in [
                ("endereco.logradouro", &mut e.logradouro),
                ("endereco.numero", &mut e.numero),
                ("endereco.complemento", &mut e.complemento),
                ("endereco.bairro", &mut e.bairro),
                ("endereco.cep", &mut e.cep),
            ] {
                if !tem(coluna) {
                    campo.clear();
                }
            }
        }
    }

    fn documento(&self) -> Option<&str> {
        (!self.documento.is_empty()).then_some(self.documento.as_str())
    }

    fn nome(&self) -> &str {
        &self.nome
    }

    fn texto_de_busca(&self) -> String {
        chave_normal(&format!(
            "{} {} {} {}",
            self.apelido, self.nome, self.documento, self.email
        ))
    }

    fn resumo(&self) -> Value {
        json!({
            "apelido": self.apelido,
            "nome": self.nome,
            "documento": self.documento().map(mascarar),
        })
    }

    fn linha(&self) -> Vec<String> {
        vec![
            self.apelido.clone(),
            self.nome.clone(),
            self.documento().map(mascarar).unwrap_or_default(),
        ]
    }

    fn descricao_curta(&self) -> String {
        let doc = self
            .documento()
            .map_or_else(|| "sem documento".to_string(), mascarar);
        format!("{} ({}, {doc})", self.apelido, self.nome)
    }

    fn mostrar_usado(&self) -> Value {
        self.resumo()
    }
}

/// CPF (11) ou CNPJ (14), com o digito verificador.
pub(super) fn conferir_documento(documento: &str) -> Result<(), String> {
    let ok = match documento.len() {
        11 => cpf_valido(documento),
        14 => cnpj_valido(documento),
        _ => return Err("documento: informe um CPF (11 digitos) ou um CNPJ (14)".into()),
    };
    if ok {
        Ok(())
    } else {
        Err("documento: o digito verificador nao confere".into())
    }
}

/// `ISENTO` ou de 2 a 14 digitos.
fn inscricao_estadual(texto: &str) -> Result<String, String> {
    let t = texto.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if sem_acento(t) == "isento" {
        return Ok("ISENTO".into());
    }
    let d = digitos(t);
    let so_pontuacao = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '/' | ' '));
    if !so_pontuacao || !(2..=14).contains(&d.len()) {
        return Err("inscricao_estadual: informe de 2 a 14 digitos ou ISENTO".into());
    }
    Ok(d)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cliente() -> Cliente {
        Cliente {
            apelido: "Padaria".into(),
            documento: "11.222.333/0001-81".into(),
            nome: "Padaria Exemplo LTDA".into(),
            ..Cliente::default()
        }
    }

    #[test]
    fn normaliza_documento_telefone_e_endereco() {
        let mut c = cliente();
        c.telefone = "(11) 98888-7777".into();
        c.endereco = Some(Endereco {
            cep: "01001-000".into(),
            cmun: "3550308".into(),
            uf: " sp ".into(),
            ..Endereco::default()
        });
        c.normalizar().unwrap();
        assert_eq!(c.documento, "11222333000181");
        assert_eq!(c.telefone, "11988887777");
        let e = c.endereco.unwrap();
        assert_eq!((e.cep.as_str(), e.uf.as_str()), ("01001000", "SP"));
    }

    #[test]
    fn campo_vazio_fica_fora_do_json() {
        let mut c = cliente();
        c.normalizar().unwrap();
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            json!({"apelido": "Padaria", "documento": "11222333000181", "nome": "Padaria Exemplo LTDA"})
        );
    }

    #[test]
    fn confere_o_digito_verificador() {
        let mut c = cliente();
        c.documento = "11222333000182".into();
        assert!(c.normalizar().unwrap_err().contains("digito verificador"));
        c.documento = "123".into();
        assert!(c.normalizar().unwrap_err().contains("CPF"));
        c.documento = "529.982.247-25".into();
        c.normalizar().unwrap();
        assert_eq!(c.documento, "52998224725");
    }

    #[test]
    fn uma_so_identificacao() {
        let mut c = cliente();
        c.nif = "X123".into();
        assert!(c.normalizar().is_err());
        let mut e = Cliente {
            apelido: "fora".into(),
            nome: "Foreign Ltd".into(),
            nif: "AB123456".into(),
            ..Cliente::default()
        };
        e.normalizar().unwrap();
        assert!(e.e_do_exterior());
        let mut sem = Cliente {
            apelido: "fora2".into(),
            nome: "Foreign Two".into(),
            sem_nif: Some(1),
            ..Cliente::default()
        };
        sem.normalizar().unwrap();
        sem.sem_nif = Some(3);
        assert!(sem.normalizar().is_err());
        let mut nada = Cliente {
            apelido: "x".into(),
            nome: "Sem nada".into(),
            ..Cliente::default()
        };
        assert!(nada.normalizar().is_err());
    }

    #[test]
    fn inscricao_estadual_e_indicador() {
        let mut c = cliente();
        c.inscricao_estadual = "isento".into();
        c.normalizar().unwrap();
        assert_eq!(c.inscricao_estadual, "ISENTO");
        c.inscricao_estadual = "123.456.789.110".into();
        c.normalizar().unwrap();
        assert_eq!(c.inscricao_estadual, "123456789110");
        c.inscricao_estadual = "abc".into();
        assert!(c.normalizar().is_err());
        c.inscricao_estadual = String::new();
        c.indicador_ie = Some(1);
        assert!(c.normalizar().unwrap_err().contains("exige"));
        c.indicador_ie = Some(5);
        assert!(c.normalizar().is_err());
    }

    #[test]
    fn email_e_nome_conferidos() {
        let mut c = cliente();
        c.email = "sem arroba".into();
        assert!(c.normalizar().is_err());
        c.email = " a@b.com.br ".into();
        c.normalizar().unwrap();
        assert_eq!(c.email, "a@b.com.br");
        c.nome = "  ".into();
        assert!(c.normalizar().unwrap_err().contains("nome"));
    }

    #[test]
    fn campo_desconhecido_no_json_e_recusado() {
        let r = serde_json::from_value::<Cliente>(json!({"apelido": "a", "nome": "b", "cpf": "1"}));
        assert!(r.is_err());
    }

    #[test]
    fn tomador_da_dps_so_com_o_que_a_dps_le() {
        let mut c = cliente();
        c.inscricao_municipal = "123".into();
        c.endereco = Some(Endereco {
            logradouro: "Rua A".into(),
            cmun: "3550308".into(),
            municipio: "Sao Paulo".into(),
            uf: "SP".into(),
            ..Endereco::default()
        });
        c.normalizar().unwrap();
        assert_eq!(
            c.para_tomador(),
            json!({
                "nome": "Padaria Exemplo LTDA",
                "documento": "11222333000181",
                "im": "123",
                "endereco": {"logradouro": "Rua A", "cmun": "3550308"}
            })
        );
    }

    #[test]
    fn destinatario_da_nfe_deduz_o_indicador_da_ie() {
        let mut c = cliente();
        c.inscricao_estadual = "ISENTO".into();
        c.endereco = Some(Endereco {
            logradouro: "Rua A".into(),
            numero: "10".into(),
            bairro: "Centro".into(),
            cmun: "3550308".into(),
            municipio: "Sao Paulo".into(),
            cep: "01001000".into(),
            ..Endereco::default()
        });
        c.telefone = "1133334444".into();
        c.normalizar().unwrap();
        let d = c.para_dest(55).unwrap();
        assert_eq!(d["ind_ie_dest"], 2);
        assert!(d.get("ie").is_none());
        // a UF vem do codigo do municipio
        assert_eq!(d["endereco"]["uf"], "SP");
        assert_eq!(d["endereco"]["cod_municipio"], "3550308");
        assert_eq!(d["endereco"]["fone"], "1133334444");
        c.inscricao_estadual = "123456789110".into();
        let d = c.para_dest(55).unwrap();
        assert_eq!(
            (d["ind_ie_dest"].as_u64(), d["ie"].as_str()),
            (Some(1), Some("123456789110"))
        );
        // o indicador do cadastro vale sobre a deducao
        c.indicador_ie = Some(9);
        let d = c.para_dest(55).unwrap();
        assert_eq!(d["ind_ie_dest"], 9);
        assert!(d.get("ie").is_none());
    }

    #[test]
    fn consumidor_da_nfce_e_sempre_nao_contribuinte() {
        let mut c = cliente();
        c.inscricao_estadual = "123456789110".into();
        c.inscricao_municipal = "55".into();
        c.normalizar().unwrap();
        let d = c.para_dest(65).unwrap();
        assert_eq!(d["ind_ie_dest"], 9);
        assert!(d.get("ie").is_none() && d.get("im").is_none());
        assert_eq!(d["documento"], "11222333000181");
    }

    #[test]
    fn cliente_do_exterior_nao_vira_destinatario() {
        let mut e = Cliente {
            apelido: "fora".into(),
            nome: "Foreign Ltd".into(),
            nif: "AB123456".into(),
            ..Cliente::default()
        };
        e.normalizar().unwrap();
        assert!(e.para_dest(55).unwrap_err().contains("exterior"));
        assert_eq!(e.para_tomador()["nif"], "AB123456");
    }

    #[test]
    fn resumo_mascara_o_documento() {
        let mut c = cliente();
        c.normalizar().unwrap();
        assert_eq!(c.resumo()["documento"], "11.***.***/****-81");
        assert!(c.descricao_curta().contains("11.***.***/****-81"));
    }
}
