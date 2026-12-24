// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NF-e guardada na pasta como ponto de partida: o "cliente ja usado" (quem ja recebeu NF-e completa o cadastro dele) e
//! o "usar como modelo" (a nota anterior vira o assistente preenchido). So' le o que o XML guardado traz; numero, data,
//! chave e protocolo nao se copiam (a aplicacao numera e data a nota nova), e o que nao da para ler fica vazio, para a
//! conferencia apontar. Mesmo principio do `reaproveitar` da NFS-e. Sem janela.

use rustnf::nfe::{Decimal, FormaPagamento, Grupo, Item, Nfe, Participante};

use super::mascara::{
    decimal_para_dinheiro, dinheiro_para_centavos, formatar_documento, so_digitos,
};
use super::nfe_fiscal::{Contribuinte, Entrega, Icms, Pagamento, Presenca};
use super::nfe_nova::{Consumo, CorrecaoNfe, DadosNfe, ItemNfe, NATUREZA};
use rustnf_app::notas::nfe::Registro;

/// O que se sabe de um cliente que ja recebeu NF-e.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClienteConhecido {
    /// O documento (so' digitos e letras).
    pub documento: String,
    /// O nome.
    pub nome: String,
    /// A inscricao estadual.
    pub ie: String,
    /// O e-mail.
    pub email: String,
    /// O CEP.
    pub cep: String,
    /// O logradouro.
    pub logradouro: String,
    /// O numero.
    pub numero: String,
    /// O complemento.
    pub complemento: String,
    /// O bairro.
    pub bairro: String,
    /// O codigo IBGE do municipio.
    pub cod_municipio: String,
    /// Uso proprio ou revenda.
    pub consumo: Option<Consumo>,
    /// Contribuinte ou nao.
    pub contribuinte: Option<Contribuinte>,
}

/// O texto que a biblioteca poe no destinatario e no primeiro produto das notas de homologacao (a SEFAZ exige).
pub(super) fn texto_de_homologacao(t: &str) -> bool {
    t.to_uppercase()
        .contains("AMBIENTE DE HOMOLOGACAO - SEM VALOR FISCAL")
}

fn consumo_do_xml(ind: &str) -> Option<Consumo> {
    match ind.trim() {
        "1" => Some(Consumo::Final),
        "0" => Some(Consumo::Revenda),
        _ => None,
    }
}

impl ClienteConhecido {
    /// O cliente que a NF-e guardada diz; `None` se a nota nao tem destinatario.
    #[must_use]
    pub fn da_nfe(n: &Nfe) -> Option<Self> {
        let d = n.dest.as_ref()?;
        let e = d.endereco.clone().unwrap_or_default();
        Some(Self {
            documento: d.documento.clone(),
            nome: if texto_de_homologacao(&d.nome) {
                String::new()
            } else {
                d.nome.clone()
            },
            ie: d.ie.clone(),
            email: d.email.clone(),
            cep: e.cep,
            logradouro: e.logradouro,
            numero: e.numero,
            complemento: e.complemento,
            bairro: e.bairro,
            cod_municipio: e.cmun,
            consumo: consumo_do_xml(&n.ide.consumidor_final),
            contribuinte: Contribuinte::do_xml(&d.ind_ie_dest),
        })
    }

    /// Completa os campos VAZIOS do assistente com o que se sabe do cliente (o que a pessoa digitou fica). Devolve o
    /// nome dos campos preenchidos, para a tela dizer.
    pub fn completar(&self, d: &mut DadosNfe) -> Vec<&'static str> {
        let mut feitos = Vec::new();
        let mut texto = |campo: &mut String, valor: &str, nome: &'static str| {
            if campo.trim().is_empty() && !valor.trim().is_empty() {
                *campo = valor.trim().to_string();
                feitos.push(nome);
            }
        };
        texto(&mut d.nome, &self.nome, "nome");
        texto(&mut d.ie, &self.ie, "inscrição estadual");
        texto(&mut d.email, &self.email, "e-mail");
        texto(&mut d.cep, &so_digitos(&self.cep, 8), "CEP");
        texto(&mut d.logradouro, &self.logradouro, "rua");
        texto(&mut d.numero, &self.numero, "numero");
        texto(&mut d.complemento, &self.complemento, "complemento");
        texto(&mut d.bairro, &self.bairro, "bairro");
        texto(
            &mut d.cod_municipio,
            &so_digitos(&self.cod_municipio, 7),
            "municipio",
        );
        if d.consumo.is_none() && self.consumo.is_some() {
            d.consumo = self.consumo;
            feitos.push("uso próprio ou revenda");
        }
        if d.contribuinte.is_none() && self.contribuinte.is_some() {
            d.contribuinte = self.contribuinte;
            feitos.push("inscrição estadual do cliente");
        }
        feitos
    }

    /// A frase que diz de onde veio o que foi preenchido.
    #[must_use]
    pub fn aviso(&self, feitos: &[&'static str]) -> String {
        format!(
            "Completei {} com a NF-e mais recente de {}. Confira e corrija o que mudou.",
            feitos.join(", "),
            if self.nome.trim().is_empty() {
                formatar_documento(&self.documento)
            } else {
                self.nome.trim().to_string()
            }
        )
    }
}

/// A NF-e anterior como assistente: os dados e o que nao deu para ler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeloNfe {
    /// Os dados do assistente.
    pub dados: DadosNfe,
    /// O que ficou vazio ou mudou e a pessoa precisa ver.
    pub avisos: Vec<String>,
}

/// Decimal do XML como a tela digita quantidade: virgula decimal, sem zeros a mais.
fn quantidade(q: Option<Decimal>) -> String {
    q.map(|d| {
        let t = d.to_string();
        let t = if t.contains('.') {
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            t
        };
        t.replace('.', ",")
    })
    .unwrap_or_default()
}

/// Decimal do XML como dinheiro da tela, so' se couber em centavos (mais casas: `None`).
pub(super) fn dinheiro_exato(v: Option<Decimal>) -> Option<String> {
    let t = v?.to_string();
    let casas = t
        .split_once('.')
        .map_or(0, |(_, f)| f.trim_end_matches('0').len());
    (casas <= 2).then(|| decimal_para_dinheiro(&t))
}

fn icms_do_xml(g: &Grupo, i: &mut ItemNfe, crt_simples: bool) {
    let codigo = if g.texto("CSOSN").is_empty() {
        g.texto("CST")
    } else {
        g.texto("CSOSN")
    };
    i.origem_mercadoria = g.texto("orig").trim().parse().unwrap_or(0);
    let conhecido = match (codigo, crt_simples) {
        ("102", true) => Some(Icms::SemDestaque),
        ("500", true) | ("60", false) => Some(Icms::JaCobradoAntes),
        ("400", true) | ("41", false) => Some(Icms::NaoTributado),
        ("00", false) => Some(Icms::Tributado),
        ("40", false) => Some(Icms::Isento),
        _ => None,
    };
    match conhecido {
        Some(Icms::Tributado) => {
            i.icms = Some(Icms::Tributado);
            i.aliquota_icms = quantidade(Some(g.valor("pICMS")));
        }
        // a ST retida depende da compra: nao se copia, a conferencia pede (na correcao a compra e' a mesma)
        Some(Icms::JaCobradoAntes) => i.icms = Some(Icms::JaCobradoAntes),
        Some(outro) => i.icms = Some(outro),
        None if !codigo.is_empty() => i.icms_codigo = Some(codigo.to_string()),
        None => {}
    }
}

pub(super) fn item_do_xml(it: &Item, crt_simples: bool, avisos: &mut Vec<String>) -> ItemNfe {
    let homologacao = texto_de_homologacao(&it.descricao);
    if homologacao {
        avisos.push(
            "O primeiro produto da nota anterior (de homologação) trazia o texto de teste no lugar da descrição: descreva o produto.".into(),
        );
    }
    let mut i = ItemNfe {
        codigo: it.codigo.clone(),
        descricao: if homologacao {
            String::new()
        } else {
            it.descricao.clone()
        },
        unidade: it.unidade.clone(),
        quantidade: quantidade(it.quantidade),
        ncm: it.ncm.clone(),
        cest: it.cest.clone(),
        ..ItemNfe::default()
    };
    match dinheiro_exato(it.valor_unitario) {
        Some(v) => i.valor = v,
        None => avisos.push(format!(
            "O valor unitário de \"{}\" tinha mais de 2 casas decimais: digite o valor.",
            it.descricao
        )),
    }
    if let Some(d) = it.desconto.filter(|d| *d != Decimal::ZERO) {
        i.desconto = decimal_para_dinheiro(&d.to_string());
    }
    if let Some(g) = &it.imposto.icms {
        icms_do_xml(g, &mut i, crt_simples);
    }
    i
}

fn presenca_do_xml(ind: &str) -> Presenca {
    match ind.trim() {
        "2" => Presenca::Internet,
        "3" => Presenca::Telefone,
        "9" => Presenca::Outro,
        _ => Presenca::Presencial,
    }
}

fn entrega_do_xml(mod_frete: &str) -> Entrega {
    match mod_frete.trim() {
        "0" => Entrega::TransportadoraPorMinhaConta,
        "1" => Entrega::TransportadoraPorContaDoCliente,
        "2" => Entrega::TransportadoraDeTerceiro,
        "3" => Entrega::Propria,
        "4" => Entrega::ClienteBusca,
        _ => Entrega::Balcao,
    }
}

fn transportadora(d: &mut DadosNfe, t: &Participante) {
    d.transp_documento.clone_from(&t.documento);
    d.transp_nome.clone_from(&t.nome);
    d.transp_ie.clone_from(&t.ie);
    if let Some(e) = &t.endereco {
        d.transp_endereco.clone_from(&e.logradouro);
        d.transp_municipio.clone_from(&e.municipio);
        d.transp_uf.clone_from(&e.uf);
    }
}

impl ModeloNfe {
    /// A NF-e guardada como assistente. `crt` e' o regime da configuracao de hoje (decide como se le o ICMS da nota).
    #[must_use]
    pub fn da_nfe(n: &Nfe, crt: u8) -> Self {
        let mut avisos = Vec::new();
        let mut d = DadosNfe::default();
        match ClienteConhecido::da_nfe(n) {
            Some(c) => {
                if c.nome.trim().is_empty() {
                    avisos.push(
                        "O nome do cliente da nota anterior era o texto de teste da homologação: digite o nome.".into(),
                    );
                }
                c.completar(&mut d);
                d.documento = c.documento;
            }
            None => avisos
                .push("A nota anterior não tinha destinatario: digite os dados do cliente.".into()),
        }
        let simples = matches!(crt, 1 | 4);
        d.itens = n
            .itens
            .iter()
            .map(|i| item_do_xml(i, simples, &mut avisos))
            .collect();
        d.presenca = presenca_do_xml(&n.ide.presenca);
        if let Some(p) = n.pagamentos.first() {
            d.pagamento = Pagamento::do_xml(&p.meio, &p.indicador);
        }
        if d.pagamento == Pagamento::APrazo {
            let parcelas = n.cobranca.as_ref().map_or(0, |c| c.duplicatas.len());
            if parcelas >= 2 {
                d.parcelas = parcelas.to_string();
            }
            avisos.push(PARCELAS_VENCIDAS.into());
        }
        if let Some(t) = &n.transporte {
            d.entrega = entrega_do_xml(&t.modalidade_frete);
            if let Some(p) = &t.transportadora {
                transportadora(&mut d, p);
            }
            if let Some(v) = t.volumes.first() {
                d.volumes = v.quantidade.map(|q| q.to_string()).unwrap_or_default();
                d.especie.clone_from(&v.especie);
                d.peso_bruto = quantidade(v.peso_bruto);
            }
        }
        if d.itens.iter().any(|i| i.icms == Some(Icms::JaCobradoAntes)) {
            avisos.push(
                "O ICMS já cobrado antes depende da compra de cada mercadoria: digite a base, a alíquota e o valor nos detalhes fiscais.".into(),
            );
        }
        Self { dados: d, avisos }
    }

    /// A NF-e em EPEC que a SEFAZ recusou, para corrigir com a mesma chave.
    ///
    /// # Errors
    ///
    /// O que dizer se o numero da linha nao se le, ou se a nota tem o que esta tela nao preenche.
    pub fn da_recusada(n: &Nfe, xml: &str, r: &Registro, crt: u8) -> Result<Self, String> {
        let corrige = CorrecaoNfe::da_linha(r)
            .ok_or_else(|| "O número desta nota não se lê: não há como corrigi-la.".to_string())?;
        if let Some(o_que) = o_que_a_tela_mudaria(n, xml) {
            return Err(nao_se_abre(o_que));
        }
        let mut m = Self::da_nfe(n, crt);
        if m.dados.pagamento == Pagamento::APrazo {
            // a correcao e' a mesma venda: as parcelas sao as da nota, e nao outras
            m.avisos.retain(|a| a != PARCELAS_VENCIDAS);
            if !mesmas_parcelas(&mut m.dados, n) {
                return Err(nao_se_abre(
                    "tem parcelas que o assistente dividiria de outro jeito",
                ));
            }
        }
        for (i, item) in m.dados.itens.iter_mut().zip(&n.itens) {
            if let (Some(Icms::JaCobradoAntes), Some(g)) = (i.icms, &item.imposto.icms) {
                let dinheiro = |tag| {
                    // CALADO-OK: com mais de 2 casas o campo fica vazio, e a conferencia o pede
                    dinheiro_exato(Some(g.valor(tag))).unwrap_or_default()
                };
                i.st_base = dinheiro("vBCSTRet");
                i.st_aliquota = quantidade(Some(g.valor("pST")));
                i.st_valor = dinheiro("vICMSSTRet");
            }
        }
        m.dados.corrige = Some(corrige);
        m.avisos.push(
            "Esta tela traz da nota só o que ela mesma preenche: confira os passos. A nota emitida pela linha de comando ou pela API se corrige por lá, com o mesmo número e a mesma série.".into(),
        );
        Ok(m)
    }
}

const PARCELAS_VENCIDAS: &str =
    "As parcelas da nota anterior já venceram: digite o vencimento da primeira parcela.";

pub(crate) fn nao_se_abre(o_que: &str) -> String {
    format!(
        "Esta nota {o_que}, e esta tela não tem isso: a correção sairia diferente, com a mesma chave. Corrija-a pela linha de comando ou pela API, com o mesmo número e a mesma série."
    )
}

/// Poe em `d` o vencimento da nota, e diz se as parcelas que o assistente faria sao as dela.
fn mesmas_parcelas(d: &mut DadosNfe, n: &Nfe) -> bool {
    let Some(da_nota) = n.cobranca.as_ref().and_then(|c| {
        (c.duplicatas.iter())
            .map(|p| Some((p.valor?, p.vencimento?)))
            .collect::<Option<Vec<_>>>()
    }) else {
        return false;
    };
    let Some((_, primeiro)) = da_nota.first() else {
        return false;
    };
    d.primeiro_vencimento = primeiro.format("%d/%m/%Y").to_string();
    let da_tela = d.parcelas_da_nota();
    da_tela.len() == da_nota.len()
        && da_tela
            .iter()
            .zip(&da_nota)
            .all(|((valor, vence), (v, em))| {
                let v = dinheiro_exato(Some(*v)).and_then(|t| dinheiro_para_centavos(&t));
                v == Some(*valor) && vence == em
            })
}

/// O que a correcao nao pode mudar sem a pessoa editar: a nota menos o emitente, que vem da configuracao, e a versao do
/// programa.
pub(crate) fn miolo(xml: &str) -> String {
    let sem = |t: &str, tag: &str| match (t.find(&format!("<{tag}>")), t.find(&format!("</{tag}>")))
    {
        (Some(i), Some(f)) if i < f => format!("{}{}", &t[..i], &t[f..]),
        _ => t.to_string(),
    };
    let nota = xml.split_once("<infNFe").map_or(xml, |(_, d)| d);
    let nota = nota.split("</infNFe>").next().unwrap_or(nota);
    let nota = nota.split_once('>').map_or(nota, |(_, d)| d);
    sem(&sem(nota, "emit"), "verProc")
}

/// As tags que o XML de uma nota deste assistente pode ter. Todo teste que emite pela janela confere a lista.
const TAGS_DA_TELA: &str = "\
    card cClassTrib cDV cEAN cEANTrib CEP CEST CFOP cMun cMunFG cNF CNPJ cobr COFINS COFINSAliq COFINSOutr cPais \
    CPF cProd CRT CSOSN CST cUF dest det detPag dhCont dhEmi dup dVenc email emit enderDest enderEmit esp fat \
    finNFe fone gCBS gIBS gIBSCBS gIBSMun gIBSUF IBSCBS IBSCBSTot ICMS ICMS00 ICMS40 ICMS60 ICMSSN102 ICMSSN500 \
    ICMSTot ICMSUFDest idDest ide IE imposto indFinal indIEDest indIntermed indPag indPres indTot infNFe mod \
    modBC modFrete natOp NCM nDup nFat NFe nNF nro orig pag pCBS pCOFINS pesoB pFCPUFDest pIBSMun pIBSUF pICMS \
    pICMSInter pICMSInterPart pICMSUFDest PIS PISAliq PISOutr pPIS procEmi prod pST qCom qTrib qVol serie total \
    tPag tpAmb tpEmis tpImp tpIntegra tpNF transp transporta uCom UF uTrib vBC vBCFCPUFDest vBCIBSCBS vBCST \
    vBCSTRet vBCUFDest vCBS vCOFINS vCredPres vCredPresCondSus vDesc vDevTrib vDif vDup verProc vFCP vFCPST \
    vFCPSTRet vFCPUFDest vFrete vIBS vIBSMun vIBSUF vICMS vICMSDeson vICMSSTRet vICMSUFDest vICMSUFRemet vII \
    vIPI vIPIDevol vItem vLiq vNF vNFTot vol vOrig vOutro vPag vPIS vProd vSeg vST vUnCom vUnTrib xBairro xCpl \
    xFant xJust xLgr xMun xNome xPais xProd";

/// O XML traz alguma tag que o assistente nunca escreve (dados adicionais, local de entrega, IPI, outra nota...)?
pub(super) fn tem_o_que_a_tela_nao_faz(xml: &str) -> bool {
    !tags_de_fora(xml).is_empty()
}

fn tags_de_fora(xml: &str) -> Vec<&str> {
    // a assinatura e o que vem depois nao sao da nota
    let nota = xml.split("<Signature").next().unwrap_or(xml);
    nota.split('<')
        .skip(1)
        .filter_map(|t| t.split(['>', ' ', '/']).next())
        .filter(|t| !t.is_empty() && !t.starts_with('?'))
        .filter(|t| !TAGS_DA_TELA.split(' ').any(|x| x == *t))
        .collect()
}

/// O que a nota tem e o assistente, que so' faz a venda comum com uma forma de pagamento, trocaria calado.
fn o_que_a_tela_mudaria(n: &Nfe, xml: &str) -> Option<&'static str> {
    let i = &n.ide;
    let paga =
        |p: &FormaPagamento| Pagamento::do_xml(&p.meio, &p.indicador).t_pag() == p.meio.trim();
    if i.finalidade.trim() != "1" || i.tipo_nf.trim() != "1" {
        Some("não é uma venda comum (é devolução, entrada, complemento, ajuste, crédito ou débito)")
    } else if !n.ide.referencias.is_empty() {
        Some("cita outra nota")
    } else if i.natureza_operacao.trim() != NATUREZA {
        Some("tem outra natureza da operação")
    } else if n.pagamentos.len() != 1 || !n.pagamentos.iter().all(paga) {
        Some("tem mais de uma forma de pagamento, ou uma que o assistente não oferece")
    } else if n.transporte.as_ref().is_some_and(|t| t.volumes.len() > 1) {
        Some("tem mais de um grupo de volumes")
    } else if tem_o_que_a_tela_nao_faz(xml) {
        Some("tem informações que o assistente não preenche")
    } else {
        None
    }
}

/// Todo XML que os testes da janela montam so' tem tags de [`TAGS_DA_TELA`]: a lista nao envelhece calada.
#[cfg(test)]
pub(crate) fn so_tem_o_que_a_tela_faz(m: &rustnf_app::nfe::Montado) {
    let fora = tags_de_fora(&m.xml);
    assert!(fora.is_empty(), "faltam em TAGS_DA_TELA: {fora:?}");
}

#[cfg(test)]
mod testes;
