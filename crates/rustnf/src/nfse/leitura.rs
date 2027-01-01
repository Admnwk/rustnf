// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Leitura do que o SEFIN/ADN devolvem: a NFS-e autorizada, o evento e as mensagens (erros e alertas).
//! O roxmltree recusa DTD por padrao (sem entidade externa).

use std::io::{Read, Write};

use base64::Engine;
use serde::{Deserialize, Serialize};

use super::base::NS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroLeitura(pub String);

impl std::fmt::Display for ErroLeitura {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ErroLeitura {}

/// XML -> gzip -> base64 (o formato dos campos `...XmlGZipB64`).
pub fn compactar(xml: &str) -> String {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(xml.as_bytes()).expect("escrita em memoria");
    base64::engine::general_purpose::STANDARD.encode(gz.finish().expect("gzip em memoria"))
}

/// Teto do XML descompactado: uma NFS-e tem dezenas de KB; o teto e' o mesmo da leitura da NF-e.
pub const LIMITE_DESCOMPACTADO: usize = 20 * 1024 * 1024;

/// base64 -> gunzip -> texto UTF-8, com teto na SAIDA ([`LIMITE_DESCOMPACTADO`]): o conteudo que vem da rede (Sefin,
/// ADN) nao enche a memoria com uma bomba de descompressao (antes a leitura ia ate' o fim, sem teto).
pub fn descompactar(b64: &str) -> Result<String, ErroLeitura> {
    let ilegivel = || ErroLeitura("conteudo compactado ilegivel".into());
    let bruto = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|_| ilegivel())?;
    let mut s = String::new();
    flate2::read::GzDecoder::new(bruto.as_slice())
        .take(LIMITE_DESCOMPACTADO as u64 + 1)
        .read_to_string(&mut s)
        .map_err(|_| ilegivel())?;
    if s.len() > LIMITE_DESCOMPACTADO {
        return Err(ErroLeitura(format!(
            "conteudo compactado passa de {LIMITE_DESCOMPACTADO} bytes descompactado"
        )));
    }
    Ok(s)
}

fn doc(xml: &str) -> Result<roxmltree::Document<'_>, ErroLeitura> {
    roxmltree::Document::parse(xml).map_err(|_| ErroLeitura("XML mal formado ou com DTD".into()))
}

fn filho<'a, 'i>(n: roxmltree::Node<'a, 'i>, nome: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| {
        c.is_element() && c.tag_name().name() == nome && c.tag_name().namespace() == Some(NS)
    })
}

fn caminho<'a, 'i>(n: Option<roxmltree::Node<'a, 'i>>, c: &str) -> Option<roxmltree::Node<'a, 'i>> {
    c.split('/').try_fold(n?, |n, p| filho(n, p))
}

fn t(n: Option<roxmltree::Node>, c: &str) -> String {
    caminho(n, c)
        .and_then(|x| x.text())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Nfse {
    pub chave: String,
    pub numero: String,
    /// cStat: 100 gerada, 102 decisao judicial, 103 avulsa, 107 MEI.
    pub situacao: String,
    pub processada_em: String,
    /// ambGer: 1 prefeitura, 2 SEFIN Nacional.
    pub ambiente_gerador: String,
    pub numero_dfe: String,
    /// verCalcIBSCBS: a versao da Calculadora de Tributos que gerou a NFS-e (Release 2 da NT 009, so' em nota gerada
    /// pela Sefin Nacional). Vazio na nota anterior a ele.
    #[serde(default)]
    pub versao_calculadora: String,
    pub emitente_documento: String,
    pub emitente_nome: String,
    /// `emitRepres/indRepresentacao` (leiaute 1.02, `tiposComplexos_v1.02.xsd:233-249`): 1 a 3 quando a NFS-e foi
    /// emitida por representante do emitente. Vazio sem representante.
    #[serde(default)]
    pub representante_indicador: String,
    /// CNPJ ou CPF do representante do emitente (`emitRepres`).
    #[serde(default)]
    pub representante_documento: String,
    pub id_dps: String,
    pub serie_dps: String,
    pub numero_dps: String,
    pub competencia: String,
    pub ambiente: String,
    pub local_emissao: String,
    pub local_incidencia: String,
    pub ctribnac: String,
    pub descricao_tributacao: String,
    pub descricao_servico: String,
    pub tomador_documento: String,
    pub tomador_nome: String,
    /// CPF ou CNPJ do intermediario da DPS (`interm`), se houver.
    #[serde(default)]
    pub intermediario_documento: String,
    /// Inscricao municipal do tomador (`toma/IM`).
    #[serde(default)]
    pub tomador_im: String,
    /// `toma/email`.
    #[serde(default)]
    pub tomador_email: String,
    /// `toma/fone`, so' digitos (como a DPS o escreve).
    #[serde(default)]
    pub tomador_fone: String,
    /// CEP do endereco nacional do tomador (`toma/end/endNac/CEP`).
    #[serde(default)]
    pub tomador_cep: String,
    /// Municipio (IBGE) do endereco nacional do tomador (`toma/end/endNac/cMun`).
    #[serde(default)]
    pub tomador_municipio: String,
    /// `toma/end/xLgr`.
    #[serde(default)]
    pub tomador_logradouro: String,
    /// `toma/end/nro`.
    #[serde(default)]
    pub tomador_numero: String,
    /// `toma/end/xCpl`.
    #[serde(default)]
    pub tomador_complemento: String,
    /// `toma/end/xBairro`.
    #[serde(default)]
    pub tomador_bairro: String,
    pub valor_servico: String,
    pub base_calculo: String,
    pub aliquota_aplicada: String,
    pub iss: String,
    pub total_retido: String,
    pub valor_liquido: String,
    /// Valores IBS/CBS calculados pelo SEFIN (folha -> valor), quando houver.
    pub ibscbs: Vec<(String, String)>,
    #[serde(skip)]
    pub xml: String,
}

impl Nfse {
    /// Consulta publica (o que o QR do DANFSe abre).
    pub fn link_consulta(&self) -> String {
        let base = if self.ambiente == "1" {
            "www.nfse.gov.br"
        } else {
            "www.producaorestrita.nfse.gov.br"
        };
        format!("https://{base}/ConsultaPublica/?tpc=1&chave={}", self.chave)
    }
}

/// O assunto de um campo da DPS (`caminho` = as tags a partir do `infDPS`), ou `None` no que nao diz se a nota e' a mesma: o que
/// muda sozinho a cada envio (`dhEmi`, `verAplic`, o tributo aproximado, que sai de tabela com data), o que identifica a DPS, o
/// contato de quem emite e do tomador, e o que quem chama ja' compara (tomador, valor, codigo e competencia).
fn assunto(caminho: &[&str]) -> Option<&'static str> {
    let ha = |tag: &str| caminho.contains(&tag);
    let (Some(&raiz), Some(&folha)) = (caminho.first(), caminho.last()) else {
        return None;
    };
    if ha("totTrib")
        || ["pTotTrib", "vTotTrib", "indTotTrib"]
            .iter()
            .any(|t| folha.starts_with(t))
    {
        return None;
    }
    Some(match raiz {
        "tpAmb" | "dhEmi" | "verAplic" | "serie" | "nDPS" | "dCompet" => return None,
        // mudam de lugar, e um aparece sem ninguem preencher, quando o leiaute do dia muda (NT 009)
        _ if matches!(folha, "finNFSe" | "indDest") => return None,
        "prest" if ha("regTrib") => "regime de quem emite",
        "prest" => return None,
        "toma" if ha("end") => "endereco do tomador",
        "toma" => return None,
        "interm" => "intermediario",
        "subst" => "nota substituida",
        "serv" if ha("locPrest") => "local da prestacao",
        "serv" if ha("comExt") => "comercio exterior",
        "serv" if ha("obra") => "obra",
        "serv" if ha("atvEvento") => "evento",
        "serv" if ha("infoCompl") => "informacoes complementares",
        "serv" => match folha {
            "cTribNac" => return None,
            "xDescServ" => "descricao do servico",
            "cNBS" => "NBS",
            "cTribMun" => "codigo municipal do servico",
            _ => "dados do servico",
        },
        "valores" => match folha {
            "vServ" => return None,
            "vReceb" => "valor recebido",
            "vDescIncond" | "vDescCond" => "descontos",
            "vRetCP" | "vRetIRRF" | "vRetCSLL" | "vPis" | "vCofins" => "retencoes federais",
            _ if ha("tribMun") => "ISS",
            _ if ha("tribFed") => "retencoes federais",
            _ => "deducoes",
        },
        "IBSCBS" | "dest" => "IBS/CBS",
        _ => "outros dados",
    })
}

/// Em que a DPS de dentro da `nota` (XML da NFS-e) difere da DPS `enviada`, alem do tomador, do valor, do codigo e da
/// competencia: o `infDPS` inteiro, menos o que muda sozinho entre um envio e outro. As duas saem do mesmo montador, entao texto
/// diferente e' dado diferente. XML que nao se le nao acusa nada. O tributo aproximado (`totTrib`) fica de fora: ele sai de tabela
/// que muda com a data, e acusa-lo faria a pessoa emitir de novo uma nota que ja' existe.
#[must_use]
pub fn diferencas_da_dps(enviada: &str, nota: &str) -> Vec<&'static str> {
    type Campos = Vec<(&'static str, String, String)>;
    let campos = |xml: &str| -> Option<Campos> {
        let d = doc(xml).ok()?;
        let inf = d.descendants().find(|n| n.tag_name().name() == "infDPS")?;
        Some(
            inf.descendants()
                .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()))
                .filter_map(|n| {
                    let texto = n.text()?.split_whitespace().collect::<Vec<_>>().join(" ");
                    if texto.is_empty() {
                        return None;
                    }
                    let mut caminho: Vec<&str> = n
                        .ancestors()
                        .take_while(|a| *a != inf)
                        .map(|a| a.tag_name().name())
                        .collect();
                    caminho.reverse();
                    let rotulo = assunto(&caminho)?;
                    // o `dest` mora dentro ou fora do IBSCBS, conforme o leiaute do dia
                    if caminho.first() == Some(&"IBSCBS") {
                        caminho.remove(0);
                    }
                    Some((rotulo, caminho.join("/"), texto))
                })
                .collect(),
        )
    };
    let (Some(a), Some(b)) = (campos(enviada), campos(nota)) else {
        return Vec::new();
    };
    let mut assuntos: Vec<&'static str> = Vec::new();
    for (rotulo, _, _) in a.iter().chain(&b) {
        if !assuntos.contains(rotulo) {
            assuntos.push(rotulo);
        }
    }
    let de = |lista: &Campos, rotulo: &str| -> Vec<(String, String)> {
        let mut saida: Vec<_> = lista
            .iter()
            .filter(|(r, _, _)| *r == rotulo)
            .map(|(_, c, t)| (c.clone(), t.clone()))
            .collect();
        saida.sort();
        saida
    };
    assuntos.retain(|r| de(&a, r) != de(&b, r));
    assuntos
}

/// A chave da nota que esta NFS-e (`xml`) substituiu (`infDPS/subst/chSubstda`), se ela e' uma substituta. Autorizada, a
/// substituta tirou a outra de valor.
#[must_use]
pub fn chave_substituida(xml: &str) -> Option<String> {
    let d = doc(xml).ok()?;
    let chave = t(Some(d.root_element()), "infNFSe/DPS/infDPS/subst/chSubstda");
    (!chave.is_empty()).then_some(chave)
}

/// A NFS-e autorizada (`<NFSe>`).
pub fn ler_nfse(xml: &str) -> Result<Nfse, ErroLeitura> {
    let d = doc(xml)?;
    let raiz = d.root_element();
    let inf = filho(raiz, "infNFSe")
        .filter(|_| raiz.tag_name().name() == "NFSe")
        .ok_or_else(|| ErroLeitura("o documento nao e' uma NFS-e Nacional".into()))?;
    let ident = inf.attribute("Id").unwrap_or("");
    let dps = caminho(Some(inf), "DPS/infDPS");
    let toma = caminho(dps, "toma");
    let interm = caminho(dps, "interm");
    let emit = filho(inf, "emit");
    let repres = filho(inf, "emitRepres");
    let ibscbs = filho(inf, "IBSCBS")
        .map(|ib| {
            ib.descendants()
                .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()))
                .filter_map(|n| {
                    n.text()
                        .map(|x| (n.tag_name().name().to_string(), x.trim().to_string()))
                })
                .filter(|(_, v)| !v.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let ou = |a: String, b: String| if a.is_empty() { b } else { a };
    Ok(Nfse {
        chave: ident.strip_prefix("NFS").unwrap_or(ident).to_string(),
        numero: t(Some(inf), "nNFSe"),
        situacao: t(Some(inf), "cStat"),
        processada_em: t(Some(inf), "dhProc"),
        ambiente_gerador: t(Some(inf), "ambGer"),
        numero_dfe: t(Some(inf), "nDFSe"),
        versao_calculadora: t(Some(inf), "verCalcIBSCBS"),
        emitente_documento: ou(t(emit, "CNPJ"), t(emit, "CPF")),
        emitente_nome: t(emit, "xNome"),
        representante_indicador: t(repres, "indRepresentacao"),
        representante_documento: ou(t(repres, "CNPJ"), t(repres, "CPF")),
        id_dps: dps
            .and_then(|n| n.attribute("Id"))
            .unwrap_or("")
            .to_string(),
        serie_dps: t(dps, "serie"),
        numero_dps: t(dps, "nDPS"),
        competencia: t(dps, "dCompet"),
        ambiente: t(dps, "tpAmb"),
        local_emissao: t(Some(inf), "xLocEmi"),
        local_incidencia: t(Some(inf), "cLocIncid"),
        ctribnac: t(dps, "serv/cServ/cTribNac"),
        descricao_tributacao: t(Some(inf), "xTribNac"),
        descricao_servico: t(dps, "serv/cServ/xDescServ"),
        tomador_documento: ou(ou(t(toma, "CNPJ"), t(toma, "CPF")), t(toma, "NIF")),
        tomador_nome: t(toma, "xNome"),
        intermediario_documento: ou(t(interm, "CNPJ"), t(interm, "CPF")),
        tomador_im: t(toma, "IM"),
        tomador_email: t(toma, "email"),
        tomador_fone: t(toma, "fone"),
        tomador_cep: t(toma, "end/endNac/CEP"),
        tomador_municipio: t(toma, "end/endNac/cMun"),
        tomador_logradouro: t(toma, "end/xLgr"),
        tomador_numero: t(toma, "end/nro"),
        tomador_complemento: t(toma, "end/xCpl"),
        tomador_bairro: t(toma, "end/xBairro"),
        valor_servico: t(dps, "valores/vServPrest/vServ"),
        base_calculo: t(Some(inf), "valores/vBC"),
        aliquota_aplicada: t(Some(inf), "valores/pAliqAplic"),
        iss: t(Some(inf), "valores/vISSQN"),
        total_retido: t(Some(inf), "valores/vTotalRet"),
        valor_liquido: t(Some(inf), "valores/vLiq"),
        ibscbs,
        xml: xml.to_string(),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Evento {
    pub tipo: String,
    pub chave: String,
    pub sequencia: String,
    pub processado_em: String,
    /// `dhEvento` do pedido: quando o autor pediu o evento.
    pub data_evento: String,
    pub id: String,
    pub autor: String,
    pub motivo: String,
}

/// O evento registrado (`<evento>` com o pedRegEvento dentro) ou o proprio pedRegEvento.
pub fn ler_evento(xml: &str) -> Result<Evento, ErroLeitura> {
    let d = doc(xml)?;
    let raiz = d.root_element();
    let inf = filho(raiz, "infEvento");
    let ped = match inf {
        Some(i) => caminho(Some(i), "pedRegEvento/infPedReg"),
        None => filho(raiz, "infPedReg"),
    }
    .ok_or_else(|| ErroLeitura("o documento nao e' um evento da NFS-e Nacional".into()))?;
    let grupo = ped.children().find(|c| {
        let n = c.tag_name().name();
        c.is_element()
            && n.len() > 1
            && n.starts_with('e')
            && n[1..].chars().all(|x| x.is_ascii_digit())
    });
    let tipo = grupo
        .map(|g| g.tag_name().name()[1..].to_string())
        .unwrap_or_default();
    let ou = |a: String, b: String| if a.is_empty() { b } else { a };
    Ok(Evento {
        chave: t(Some(ped), "chNFSe"),
        sequencia: t(inf, "nSeqEvento"),
        processado_em: t(inf, "dhProc"),
        data_evento: t(Some(ped), "dhEvento"),
        id: inf
            .or(Some(ped))
            .and_then(|n| n.attribute("Id"))
            .unwrap_or("")
            .to_string(),
        autor: ou(t(Some(ped), "CNPJAutor"), t(Some(ped), "CPFAutor")),
        motivo: ou(t(grupo, "xMotivo"), t(grupo, "cMotivo")),
        tipo,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mensagem {
    pub codigo: String,
    pub descricao: String,
    pub complemento: String,
}

impl Mensagem {
    /// Orientacao para os retornos mais comuns de configuracao errada, ou vazio. A mensagem oficial nao diz o que
    /// fazer: E0008 (Anexo I, `dhEmi` posterior ao processamento: relogio adiantado), E0207 (CPF do tomador fora do
    /// cadastro CPF na competencia, Anexo I de 24/11/2026 linha 263), E0037 (`cLocEmi`: municipio fora
    /// do cadastro de convenio) e E0312 (codigo de tributacao nacional nao administrado pelo municipio de incidencia na
    /// competencia).
    pub fn dica(&self) -> &'static str {
        match self.codigo.trim() {
            "E0008" => concat!(
                "a hora de emissao ficou depois da hora da Sefin: o relogio deste computador esta adiantado. Acerte o ",
                "relogio ou aumente a folga (`folga_relogio_s` em [sefin], padrao 60 s); com `dhEmi` no pedido, ",
                "informe uma hora que ja passou"
            ),
            "E0207" => concat!(
                "o CPF do tomador nao consta no cadastro da Receita Federal na data da competencia (a Sefin confere ",
                "na base real, tambem na producao restrita: CPF de teste ou ficticio e' recusado). Confira o CPF com ",
                "o cliente; em teste, use o CPF real de quem autorizou ou emita sem tomador"
            ),
            "E0037" => concat!(
                "o municipio emissor (cLocEmi) nao esta ativo no sistema nacional NAQUELE ambiente: producao e ",
                "producao restrita tem cadastros de convenio separados. Confira o ambiente usado e se o municipio ",
                "aderiu ao padrao nacional nele (a lista de municipios fica no portal da NFS-e)"
            ),
            "E0312" => concat!(
                "o municipio de incidencia nao administra esse codigo de tributacao nacional (cTribNac) na ",
                "competencia informada: confira se o municipio tem o servico habilitado nessa data e, se preciso, ",
                "use o codigo com o desdobro que ele administra"
            ),
            _ => "",
        }
    }
}

impl std::fmt::Display for Mensagem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let txt = [self.descricao.as_str(), self.complemento.as_str()]
            .iter()
            .filter(|x| !x.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" -- ");
        let txt = if txt.is_empty() {
            "(sem descricao)".to_string()
        } else {
            txt
        };
        let txt = match self.dica() {
            "" => txt,
            dica => format!("{txt} (dica: {dica})"),
        };
        if self.codigo.is_empty() {
            write!(f, "{txt}")
        } else {
            write!(f, "{}: {txt}", self.codigo)
        }
    }
}

fn msg(e: &serde_json::Value) -> Mensagem {
    let g = |ks: &[&str], max: usize| -> String {
        ks.iter()
            .find_map(|k| {
                e.get(*k).filter(|v| !v.is_null()).map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    o => o.to_string(),
                })
            })
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(max).collect())
            .unwrap_or_default()
    };
    if !e.is_object() {
        return Mensagem {
            descricao: e.to_string().chars().take(300).collect(),
            ..Default::default()
        };
    }
    Mensagem {
        codigo: g(&["codigo", "Codigo"], 50),
        descricao: g(&["descricao", "Descricao", "mensagem", "Mensagem"], 500),
        complemento: g(&["complemento", "Complemento"], 500),
    }
}

/// (erros, alertas). Duas formas de erro na API: `erros` (lista, POST /nfse) e `erro` (objeto, consultas e eventos);
/// o ADN usa PascalCase. `erros` em TEXTO tambem e' recusa; `null`, lista vazia e texto em branco nao sao.
pub fn mensagens(corpo: &serde_json::Value) -> (Vec<Mensagem>, Vec<Mensagem>) {
    let lista = |ks: &[&str]| -> Vec<Mensagem> {
        for k in ks {
            match corpo.get(*k) {
                Some(serde_json::Value::Array(a)) => return a.iter().map(msg).collect(),
                Some(o @ serde_json::Value::Object(_)) => return vec![msg(o)],
                // texto = recusa; em branco nao e'
                Some(serde_json::Value::String(t)) if !t.trim().is_empty() => {
                    return vec![Mensagem {
                        descricao: t.trim().chars().take(300).collect(),
                        ..Default::default()
                    }];
                }
                _ => {}
            }
        }
        Vec::new()
    };
    (
        lista(&["erros", "Erros", "erro", "Erro"]),
        lista(&["alertas", "Alertas"]),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod testes_do_teto {
    use super::*;

    /// A nota que voltou com outra descricao ou outra retencao nao e' a do formulario.
    #[test]
    fn a_dps_da_nota_se_compara_com_a_enviada() {
        let dps = |desc: &str, ret: &str, extra: &str| {
            format!(
                "<DPS><infDPS Id=\"DPS1\"><dhEmi>2026-12-31T10:00:00-03:00</dhEmi><serv><cServ><xDescServ>{desc}</xDescServ>\
                 </cServ></serv><valores><trib><tribMun><tribISSQN>1</tribISSQN><tpRetISSQN>{ret}</tpRetISSQN></tribMun></trib>\
                 {extra}</valores></infDPS></DPS>"
            )
        };
        let nota = |d: &str| {
            format!("<NFSe><infNFSe Id=\"NFS1\"><xTribNac>x</xTribNac>{d}</infNFSe></NFSe>")
        };
        let base = dps("Consulta &amp; laudo", "1", "");
        assert!(diferencas_da_dps(&base, &nota(&base)).is_empty());
        // o espaco e a quebra de linha nao sao outro servico
        let quebrada = dps("Consulta &amp;\n laudo", "1", "");
        assert!(diferencas_da_dps(&base, &nota(&quebrada)).is_empty());
        let outra = dps("Outro servico", "2", "<vRetIRRF>1.50</vRetIRRF>");
        assert_eq!(
            diferencas_da_dps(&outra, &nota(&base)),
            ["descricao do servico", "ISS", "retencoes federais"]
        );
        // o PIS e a COFINS da nota tambem sao dado de quem emite; o tributo aproximado sai de tabela e nao acusa
        let pis = dps("Consulta &amp; laudo", "1", "<vPis>1.50</vPis>");
        assert_eq!(
            diferencas_da_dps(&pis, &nota(&base)),
            ["retencoes federais"]
        );
        let tabela = dps(
            "Consulta &amp; laudo",
            "1",
            "<pTotTribFed>13.45</pTotTribFed>",
        );
        assert!(diferencas_da_dps(&tabela, &nota(&base)).is_empty());
        assert!(diferencas_da_dps("", &nota(&base)).is_empty());
    }

    /// Duas DPS que diferem num campo so', qualquer que seja, nao sao a mesma nota; o que muda sozinho nao conta.
    #[test]
    fn cada_dado_da_nota_conta_na_comparacao() {
        let dps = |miolo: &str| {
            format!("<DPS><infDPS Id=\"DPS1\"><tpAmb>2</tpAmb>{miolo}</infDPS></DPS>")
        };
        let serv = |local: &str, extra: &str| {
            format!("<serv><locPrest>{local}</locPrest><cServ><cTribNac>140101</cTribNac>{extra}</cServ></serv>")
        };
        let valores = |v: &str| {
            format!("<valores><vServPrest><vServ>10.00</vServ></vServPrest>{v}</valores>")
        };
        let sp = "<cLocPrestacao>3550308</cLocPrestacao>";
        let base = dps(&format!("{}{}", serv(sp, ""), valores("")));
        let casos = [
            (
                serv("<cLocPrestacao>3106200</cLocPrestacao>", "") + &valores(""),
                "local da prestacao",
            ),
            (
                serv("<cPaisPrestacao>US</cPaisPrestacao>", "") + &valores(""),
                "local da prestacao",
            ),
            (
                serv(sp, "<cTribMun>007</cTribMun>") + &valores(""),
                "codigo municipal do servico",
            ),
            (
                serv(sp, "") + &valores("<vDedRed><vDR>1.00</vDR></vDedRed>"),
                "deducoes",
            ),
            (
                serv(sp, "") + &valores("<trib><tribMun><BM><nBM>1</nBM></BM></tribMun></trib>"),
                "ISS",
            ),
            (
                serv(sp, "")
                    + &valores(
                        "<trib><tribMun><exigSusp><tpSusp>1</tpSusp></exigSusp></tribMun></trib>",
                    ),
                "ISS",
            ),
            (
                serv(sp, "")
                    + &valores(
                        "<trib><tribFed><piscofins><CST>01</CST></piscofins></tribFed></trib>",
                    ),
                "retencoes federais",
            ),
            (
                serv(sp, "") + &valores("") + "<IBSCBS><indFinal>1</indFinal></IBSCBS>",
                "IBS/CBS",
            ),
            (
                "<interm><CNPJ>11222333000181</CNPJ></interm>".to_string()
                    + &serv(sp, "")
                    + &valores(""),
                "intermediario",
            ),
            (
                "<toma><end><xLgr>Rua B</xLgr></end></toma>".to_string()
                    + &serv(sp, "")
                    + &valores(""),
                "endereco do tomador",
            ),
            (
                "<prest><regTrib><opSimpNac>3</opSimpNac></regTrib></prest>".to_string()
                    + &serv(sp, "")
                    + &valores(""),
                "regime de quem emite",
            ),
        ];
        for (miolo, esperado) in casos {
            assert_eq!(
                diferencas_da_dps(&dps(&miolo), &base),
                [esperado],
                "{miolo}"
            );
            assert_eq!(
                diferencas_da_dps(&base, &dps(&miolo)),
                [esperado],
                "{miolo}"
            );
        }
        let sozinho = dps(&format!(
            "<dhEmi>2027-01-01T10:00:00-03:00</dhEmi><verAplic>outra</verAplic><toma><email>a@b.c</email></toma>{}{}",
            serv(sp, ""),
            valores("<trib><totTrib><pTotTribSN>6.00</pTotTribSN></totTrib></trib>")
        ));
        assert!(diferencas_da_dps(&sozinho, &base).is_empty());
    }

    /// P2 5.1 (varredura de 15/12): a bomba de descompressao para no teto, sem ler o resto para a memoria.
    #[test]
    fn descompactar_tem_teto_na_saida() {
        let grande = "a".repeat(LIMITE_DESCOMPACTADO + 1);
        let e = descompactar(&compactar(&grande)).unwrap_err();
        assert!(e.0.contains("passa de"), "{e:?}");
        let ok = "<NFSe/>";
        assert_eq!(descompactar(&compactar(ok)).unwrap(), ok);
    }
}
