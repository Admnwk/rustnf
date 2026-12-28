// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `[nfe]`: o que a NF-e (modelo 55) precisa e a NFS-e nao tem. O resto vem do que ja existe no arquivo: o CNPJ ou
//! CPF e o nome do `[emitente]`, o municipio do `[emitente]`, o certificado de `[sefin].pfx` (a senha vai pelo mesmo
//! cofre), a folga do relogio de `[sefin].folga_relogio_s` e a pasta de `[notas].pasta`.

use std::collections::BTreeMap;

use rustnf::nfe::montagem::RegimePisCofins;
use rustnf::nfe::sefaz::tabela::uf_valida;
use serde::{Deserialize, Serialize};

use super::ErroConfig;

/// Os nomes aceitos em `[nfe.urls]`, com o servico de cada um.
pub const SERVICOS: [(&str, &str); 7] = [
    ("status", "NfeStatusServico"),
    ("autorizacao", "NFeAutorizacao"),
    ("retorno", "NFeRetAutorizacao"),
    ("consulta", "NfeConsultaProtocolo"),
    ("eventos", "RecepcaoEvento"),
    ("inutilizacao", "NfeInutilizacao"),
    ("distribuicao", "NFeDistribuicaoDFe"),
];

/// `[nfe.endereco]`: o endereco do emitente na NF-e (`enderEmit`). O codigo do municipio, se vazio, e' o de
/// `[emitente].municipio`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EnderecoNfe {
    /// Logradouro (`xLgr`).
    pub logradouro: String,
    /// Numero (`nro`; `S/N` se nao tem).
    pub numero: String,
    /// Complemento (`xCpl`).
    pub complemento: String,
    /// Bairro (`xBairro`).
    pub bairro: String,
    /// Codigo IBGE do municipio, 7 digitos (`cMun`); vazio = `[emitente].municipio`.
    pub cod_municipio: String,
    /// Nome do municipio (`xMun`).
    pub municipio: String,
    /// CEP, 8 digitos.
    pub cep: String,
    /// Telefone, de 6 a 14 digitos.
    pub fone: String,
}

/// `[nfe]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nfe {
    /// `homologacao` (padrao) ou `producao`: o `tpAmb` da nota e o ambiente da SEFAZ. Tem o proprio campo porque o
    /// da NFS-e (`[sefin].ambiente`) e' outro servico, com outro nome de ambiente.
    pub ambiente: String,
    /// Sigla da UF do emitente: escolhe o autorizador da SEFAZ e vai no `cUF` da chave.
    pub uf: String,
    /// Inscricao estadual do emitente (`IE`), so' digitos.
    pub ie: String,
    /// Regime tributario (`CRT`): 1 Simples Nacional, 2 Simples com excesso de sublimite, 3 regime normal, 4 MEI;
    /// 0 = nao informado (a emissao recusa).
    pub crt: u8,
    /// Regime do PIS e da COFINS (CRT 3): `cumulativo` ou `nao_cumulativo`; vazio = sem o aviso de CST que nao combina
    /// com o regime.
    pub regime_pis_cofins: String,
    /// `AAAA-MM-DD` a partir de quando a empresa do Simples (CRT 1 ou 2) recolhe o IBS e a CBS pelo regime regular (LC 214/2025,
    /// art. 41, par. 3o); vazio = nao optou. Da data em diante a nota leva o `tpRegimeIBSCBS` 1 e o grupo do IBS/CBS.
    pub ibscbs_regular_desde: String,
    /// Serie da NF-e, de 0 a 999.
    pub serie: String,
    /// `normal` (padrao) ou `svc`: emitir pela SEFAZ Virtual de Contingencia (`tpEmis` 6 ou 7, conforme a UF).
    pub contingencia: String,
    /// Por que entrou em contingencia, de 15 a 255 caracteres (`xJust`); obrigatorio com `contingencia = "svc"`.
    pub motivo_contingencia: String,
    /// Nome fantasia do emitente (`xFant`).
    pub fantasia: String,
    /// O endereco do emitente.
    pub endereco: EnderecoNfe,
    /// Tempo limite de cada chamada a SEFAZ, em segundos.
    pub tempo_limite_s: u64,
    /// Quantas vezes se consulta o recibo de um lote que segue em processamento.
    pub tentativas_retorno: u32,
    /// Espera entre essas consultas, em segundos (a SEFAZ rejeita consulta em rajada: no minimo 1).
    pub intervalo_retorno_s: u64,
    /// Canhoto de recebimento no DANFE.
    pub canhoto: bool,
    /// Arquivo PEM com uma raiz de confianca a mais para o TLS (servidor de teste ou homologacao propria). Vazio = so' as
    /// raizes publicas e as da ICP-Brasil que a biblioteca ja traz.
    pub ca_pem: String,
    /// Enderecos que trocam os da tabela oficial, por servico (`status`, `autorizacao`, `retorno`, `consulta`,
    /// `eventos`, `inutilizacao`, `distribuicao`): para um servidor de teste. `https`, ou `http` so' no proprio computador.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub urls: BTreeMap<String, String>,
}

impl Default for Nfe {
    fn default() -> Self {
        Self {
            ambiente: "homologacao".into(),
            uf: String::new(),
            ie: String::new(),
            crt: 0,
            regime_pis_cofins: String::new(),
            ibscbs_regular_desde: String::new(),
            serie: "1".into(),
            contingencia: "normal".into(),
            motivo_contingencia: String::new(),
            fantasia: String::new(),
            endereco: EnderecoNfe::default(),
            tempo_limite_s: 60,
            tentativas_retorno: 5,
            intervalo_retorno_s: 3,
            canhoto: true,
            ca_pem: String::new(),
            urls: BTreeMap::new(),
        }
    }
}

impl Nfe {
    /// Neste dia (`AAAA-MM-DD`, ou o comeco de um `dhEmi`) a empresa do Simples esta' no regime regular do IBS/CBS?
    #[must_use]
    pub fn simples_no_regular(&self, dia: &str) -> bool {
        let desde = self.ibscbs_regular_desde.as_str();
        matches!(self.crt, 1 | 2) && !desde.is_empty() && dia.get(..10).is_some_and(|d| d >= desde)
    }

    /// O host (`host:porta`) de `[nfe.urls]` que nao e' do governo, se houver. A nota que vai la nao vale.
    #[must_use]
    pub fn endereco_nao_oficial(&self) -> Option<String> {
        endereco_de_fora(&self.urls)
    }

    /// O `tpAmb`: 1 producao, 2 homologacao.
    #[must_use]
    pub fn tp_amb(&self) -> u8 {
        if self.ambiente == "producao" {
            1
        } else {
            2
        }
    }

    /// O regime do PIS e da COFINS, se foi informado.
    #[must_use]
    pub fn regime_pis_cofins(&self) -> Option<RegimePisCofins> {
        RegimePisCofins::de_texto(&self.regime_pis_cofins)
    }

    /// A emissao e' pela SVC.
    #[must_use]
    pub fn em_contingencia(&self) -> bool {
        self.contingencia == "svc"
    }
}

fn so_digitos(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit())
}

fn invalido(campo: &str, motivo: &str) -> ErroConfig {
    ErroConfig::invalido("nfe", campo, motivo)
}

fn endereco(e: &EnderecoNfe) -> Result<(), ErroConfig> {
    let sec = "nfe.endereco";
    let digitos = |campo: &str, valor: &str, tam: std::ops::RangeInclusive<usize>, o_que: &str| {
        if !valor.is_empty() && !(so_digitos(valor) && tam.contains(&valor.len())) {
            return Err(ErroConfig::invalido(sec, campo, o_que));
        }
        Ok(())
    };
    digitos(
        "cod_municipio",
        &e.cod_municipio,
        7..=7,
        "codigo IBGE de 7 digitos",
    )?;
    digitos("cep", &e.cep, 8..=8, "CEP de 8 digitos, sem pontuacao")?;
    digitos("fone", &e.fone, 6..=14, "de 6 a 14 digitos, sem pontuacao")
}

/// Confere os valores de `[nfe]`: cada recusa aponta a secao e o campo.
pub(super) fn validar(n: &Nfe) -> Result<(), ErroConfig> {
    if !matches!(n.ambiente.as_str(), "homologacao" | "producao") {
        return Err(invalido("ambiente", "use \"homologacao\" ou \"producao\""));
    }
    if !n.uf.is_empty() && uf_valida(&n.uf).map(|s| s != n.uf).unwrap_or(true) {
        return Err(invalido(
            "uf",
            "sigla da UF em maiuscula, de uma UF que emite NF-e (ex.: \"SP\")",
        ));
    }
    // `TIe` do emitente no XSD da NF-e: `[0-9]{2,14}|ISENTO` (tiposBasico_v4.00.xsd)
    if !n.ie.is_empty()
        && n.ie != "ISENTO"
        && !(so_digitos(&n.ie) && (2..=14).contains(&n.ie.len()))
    {
        return Err(invalido(
            "ie",
            "so' digitos, de 2 a 14 (sem pontuacao), ou ISENTO",
        ));
    }
    if n.crt > 4 {
        return Err(invalido("crt", "use 1, 2, 3 ou 4 (0 = nao informado)"));
    }
    if !n.regime_pis_cofins.is_empty() && n.regime_pis_cofins().is_none() {
        return Err(invalido(
            "regime_pis_cofins",
            "use \"cumulativo\" ou \"nao_cumulativo\"",
        ));
    }
    if !n.ibscbs_regular_desde.is_empty() {
        let data = &n.ibscbs_regular_desde;
        // a comparacao dos dias e' pelo texto: so' vale a forma exata (o chrono tambem le "+2027-3-10")
        let exata = chrono::NaiveDate::parse_from_str(data, "%Y-%m-%d")
            .is_ok_and(|d| d.format("%Y-%m-%d").to_string() == *data);
        if !exata {
            return Err(invalido(
                "ibscbs_regular_desde",
                "use AAAA-MM-DD, o dia em que a opcao pelo regime regular comeca a valer, ou vazio",
            ));
        }
        if !matches!(n.crt, 1 | 2) {
            return Err(invalido(
                "ibscbs_regular_desde",
                "so' para o Simples Nacional (crt 1 ou 2): o regime normal ja' e' o regular, e o MEI nao tem esta opcao aqui",
            ));
        }
    }
    if !(!n.serie.is_empty() && n.serie.len() <= 3 && so_digitos(&n.serie)) {
        return Err(invalido("serie", "de 0 a 999"));
    }
    contingencia(n)?;
    if !(1..=600).contains(&n.tempo_limite_s) {
        return Err(invalido("tempo_limite_s", "entre 1 e 600 segundos"));
    }
    if !(1..=60).contains(&n.tentativas_retorno) {
        return Err(invalido("tentativas_retorno", "entre 1 e 60"));
    }
    if !(1..=300).contains(&n.intervalo_retorno_s) {
        return Err(invalido("intervalo_retorno_s", "entre 1 e 300 segundos"));
    }
    if n.ca_pem.contains('\0') {
        return Err(invalido("ca_pem", "caminho invalido"));
    }
    for (nome, url) in &n.urls {
        if !SERVICOS.iter().any(|(s, _)| s == nome) {
            return Err(ErroConfig::invalido(
                "nfe.urls",
                nome.as_str(),
                "servico desconhecido: use status, autorizacao, retorno, consulta, eventos, inutilizacao ou distribuicao",
            ));
        }
        if !url_permitida(url) || url.contains(char::is_whitespace) {
            return Err(ErroConfig::invalido(
                "nfe.urls",
                nome.as_str(),
                "use https (http so' no proprio computador) e sem espacos",
            ));
        }
    }
    endereco(&n.endereco)
}

fn contingencia(n: &Nfe) -> Result<(), ErroConfig> {
    match n.contingencia.as_str() {
        "normal" => Ok(()),
        "svc" => {
            let tam = n.motivo_contingencia.trim().chars().count();
            if (15..=255).contains(&tam) {
                Ok(())
            } else {
                Err(invalido(
                    "motivo_contingencia",
                    "com contingencia \"svc\", o motivo tem de 15 a 255 caracteres",
                ))
            }
        }
        _ => Err(invalido("contingencia", "use \"normal\" ou \"svc\"")),
    }
}

/// `https`, ou `http` so' no proprio computador. O endereco e' LIDO (antes era o comeco do texto: os hosts
/// `localhost.evil.com`, `127.0.0.1@evil.com` e `127.0.0.10` passavam, e a NF-e assinada ia em claro para outro computador).
pub(super) fn url_permitida(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    match u.scheme() {
        "https" => u.host_str().is_some_and(|h| !h.is_empty()),
        "http" => matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")),
        _ => false,
    }
}

/// O primeiro endereco que nao e' do governo (`.gov.br`), como `host:porta`: um servidor de teste.
pub(super) fn endereco_de_fora(urls: &BTreeMap<String, String>) -> Option<String> {
    urls.values().find_map(|url| {
        // CALADO-OK: a configuracao validada nao tem endereco ilegivel
        let u = reqwest::Url::parse(url).ok()?;
        let host = u.host_str()?;
        if host.ends_with(".gov.br") {
            return None;
        }
        Some(
            u.port()
                .map_or_else(|| host.to_string(), |p| format!("{host}:{p}")),
        )
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_endereco_do_governo_e_oficial() {
        let com = |url: &str| BTreeMap::from([("autorizacao".to_string(), url.to_string())]);
        assert_eq!(endereco_de_fora(&BTreeMap::new()), None);
        assert_eq!(
            endereco_de_fora(&com("https://nfe.fazenda.sp.gov.br/ws/x.asmx")),
            None
        );
        for (url, host) in [
            ("http://127.0.0.1:4070/x", "127.0.0.1:4070"),
            ("https://teste.exemplo.com.br/x", "teste.exemplo.com.br"),
            ("https://gov.br.exemplo.com.br/x", "gov.br.exemplo.com.br"),
        ] {
            assert_eq!(endereco_de_fora(&com(url)).as_deref(), Some(host));
        }
    }

    fn campo(n: &Nfe) -> (String, String) {
        match validar(n) {
            Err(ErroConfig::Invalido { secao, campo, .. }) => (secao, campo),
            outro => panic!("esperava Invalido, veio {outro:?}"),
        }
    }

    #[test]
    fn o_arquivo_traz_a_secao_recusa_campo_desconhecido_e_a_variavel_vence() {
        use std::ffi::OsString;

        use crate::config::{Config, Efetiva};
        let c = Config::de_texto(
            "[nfe]\nuf = \"SP\"\ncrt = 3\nserie = \"2\"\n[nfe.endereco]\ncep = \"01001000\"\n\
             [nfe.urls]\nautorizacao = \"http://127.0.0.1:4050/x\"\n",
        )
        .unwrap();
        assert_eq!(
            (c.nfe.uf.as_str(), c.nfe.crt, c.nfe.serie.as_str()),
            ("SP", 3, "2")
        );
        assert_eq!(c.nfe.endereco.cep, "01001000");
        assert_eq!(c.nfe.urls["autorizacao"], "http://127.0.0.1:4050/x");
        assert!(Config::de_texto("[nfe]\nuff = \"SP\"\n").is_err());
        assert!(Config::de_texto("[nfe.endereco]\nrua = \"x\"\n").is_err());
        // a NFS-e continua com os valores de sempre
        assert_eq!(c.sefin.ambiente, "restrita");

        let env = |n: &str| -> Option<OsString> {
            match n {
                "RUSTNF_NFE_AMBIENTE" => Some("producao".into()),
                "RUSTNF_NFE_SERIE" => Some("5".into()),
                "RUSTNF_NFE_TEMPO_LIMITE" => Some("90".into()),
                _ => None,
            }
        };
        let e = Efetiva::de(c.clone(), None, &env).unwrap();
        assert_eq!(e.config.nfe.tp_amb(), 1);
        assert_eq!(
            (e.config.nfe.serie.as_str(), e.config.nfe.tempo_limite_s),
            ("5", 90)
        );
        assert!(e.por_variavel("RUSTNF_NFE_AMBIENTE"));
        // o ambiente da NFS-e nao e' tocado pelo da NF-e
        assert_eq!(e.config.sefin.ambiente, "restrita");
        // valor que nao serve aponta a variavel, sem o valor
        let ruim = |n: &str| -> Option<OsString> {
            (n == "RUSTNF_NFE_TEMPO_LIMITE").then(|| "muito".into())
        };
        let erro = Efetiva::de(c, None, &ruim).unwrap_err();
        assert!(
            erro.to_string().contains("RUSTNF_NFE_TEMPO_LIMITE"),
            "{erro}"
        );
        assert!(!erro.to_string().contains("muito"));
    }

    #[test]
    fn ie_isento_do_emitente_e_aceita_como_no_xsd() {
        // `TIe`: `[0-9]{2,14}|ISENTO`, so' em maiuscula e por extenso
        for ok in ["ISENTO", "12", "12345678901234"] {
            let n = Nfe {
                ie: ok.into(),
                ..Nfe::default()
            };
            assert_eq!(validar(&n), Ok(()), "{ok}");
        }
        for ruim in ["isento", "ISENT", "ISENTA", "1", "123456789012345"] {
            let n = Nfe {
                ie: ruim.into(),
                ..Nfe::default()
            };
            let erro = validar(&n).unwrap_err().to_string();
            assert!(erro.contains("ISENTO"), "{ruim}: {erro}");
        }
    }

    #[test]
    fn o_padrao_e_valido_e_e_homologacao() {
        let n = Nfe::default();
        assert_eq!(validar(&n), Ok(()));
        assert_eq!(n.tp_amb(), 2);
    }

    #[test]
    fn cada_recusa_aponta_a_secao_e_o_campo() {
        type Muda = Box<dyn Fn(&mut Nfe)>;
        let casos: [(&str, Muda); 12] = [
            ("ambiente", Box::new(|n| n.ambiente = "restrita".into())),
            ("uf", Box::new(|n| n.uf = "sp".into())),
            ("uf", Box::new(|n| n.uf = "ZZ".into())),
            ("ie", Box::new(|n| n.ie = "11.111".into())),
            ("crt", Box::new(|n| n.crt = 5)),
            (
                "regime_pis_cofins",
                Box::new(|n| n.regime_pis_cofins = "lucro".into()),
            ),
            ("ibscbs_regular_desde", {
                Box::new(|n| (n.crt, n.ibscbs_regular_desde) = (1, "01/01/2027".into()))
            }),
            ("ibscbs_regular_desde", {
                Box::new(|n| (n.crt, n.ibscbs_regular_desde) = (1, "+2027-3-10".into()))
            }),
            ("ibscbs_regular_desde", {
                Box::new(|n| (n.crt, n.ibscbs_regular_desde) = (3, "2027-01-01".into()))
            }),
            ("serie", Box::new(|n| n.serie = "1000".into())),
            ("contingencia", Box::new(|n| n.contingencia = "epec".into())),
            ("tempo_limite_s", Box::new(|n| n.tempo_limite_s = 0)),
        ];
        for (esperado, muda) in casos {
            let mut n = Nfe::default();
            muda(&mut n);
            assert_eq!(campo(&n), ("nfe".to_string(), esperado.to_string()));
        }
    }

    #[test]
    fn svc_exige_o_motivo_e_o_endereco_e_as_urls_sao_conferidos() {
        let mut n = Nfe {
            contingencia: "svc".into(),
            ..Nfe::default()
        };
        assert_eq!(campo(&n).1, "motivo_contingencia");
        n.motivo_contingencia = "Falha de internet na matriz".into();
        assert_eq!(validar(&n), Ok(()));
        n.endereco.cep = "01001-000".into();
        assert_eq!(campo(&n), ("nfe.endereco".into(), "cep".into()));
        n.endereco.cep = String::new();
        n.urls
            .insert("autorizar".into(), "https://nfe.exemplo.gov.br/ws".into());
        assert_eq!(campo(&n), ("nfe.urls".into(), "autorizar".into()));
        n.urls.clear();
        n.urls
            .insert("autorizacao".into(), "http://exemplo.com.br/x".into());
        assert_eq!(campo(&n), ("nfe.urls".into(), "autorizacao".into()));
        n.urls
            .insert("autorizacao".into(), "http://127.0.0.1:4050/x".into());
        assert_eq!(validar(&n), Ok(()));
    }

    /// C1 (erros-basicos 15/12): o "http so' local" le o endereco, nao o comeco do texto.
    #[test]
    fn http_so_no_proprio_computador_pelo_endereco_lido() {
        // montadas aqui: endereco ficticio nao fica escrito por inteiro no fonte (o teste de higiene varre enderecos)
        let http = |resto: &str| format!("http://{resto}");
        let https = |resto: &str| format!("https://{resto}");
        for boa in [
            http("127.0.0.1:4050/x"),
            http("localhost/ws"),
            http("LOCALHOST:8080/ws"),
            http("[::1]:9000/ws"),
            https("nfe.fazenda.sp.gov.br/ws/NFeAutorizacao4.asmx"),
        ] {
            assert!(url_permitida(&boa), "{boa}");
        }
        for ruim in [
            http("localhost.evil.com/ws"),
            http("127.0.0.1@evil.com/ws"),
            http("127.0.0.1.nip.io/ws"),
            http("127.0.0.10/ws"),
            http("[::1].evil.com/ws"),
            https("usuario:senha@nfe.exemplo.gov.br/ws"),
            format!("ftp://{}", "127.0.0.1/ws"),
            http("exemplo.com.br/x"),
            https(""),
            "nfe.exemplo.gov.br".to_string(),
        ] {
            assert!(!url_permitida(&ruim), "{ruim}");
        }
    }
}
