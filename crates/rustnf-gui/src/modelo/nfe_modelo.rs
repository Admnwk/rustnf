// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NF-e guardada na pasta como ponto de partida: o "cliente ja usado" (quem ja recebeu NF-e completa o cadastro dele) e
//! o "usar como modelo" (a nota anterior vira o assistente preenchido). So' le o que o XML guardado traz; numero, data,
//! chave e protocolo nao se copiam (a aplicacao numera e data a nota nova), e o que nao da para ler fica vazio, para a
//! conferencia apontar. Mesmo principio do `reaproveitar` da NFS-e. Sem janela.

use rustnf::nfe::{Decimal, FormaPagamento, Grupo, Item, Nfe, Participante};

use super::mascara::{decimal_para_dinheiro, formatar_documento, so_digitos};
use super::nfe_fiscal::{Contribuinte, Entrega, Icms, Pagamento, Presenca, RegimePisCofins};
use super::nfe_nova::{Consumo, CorrecaoNfe, DadosNfe, ItemNfe, NATUREZA};
use super::nfe_seletivo::{perguntas, SeletivoDoItem};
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

/// As respostas sobre o cliente (uso ou revenda, inscricao estadual) que estavam na tela com o documento dele. Trocado o documento, a
/// que continua igual sai: a situacao fiscal de um cliente nao vai na nota de outro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespostasDoCliente {
    titular: String,
    consumo: Option<Consumo>,
    contribuinte: Option<Contribuinte>,
}

impl RespostasDoCliente {
    /// As respostas que estao em `d`, como do documento `titular`. `None` = sem documento ou sem resposta.
    #[must_use]
    pub fn de(titular: Option<String>, d: &DadosNfe) -> Option<Self> {
        Some(Self {
            titular: titular?,
            consumo: d.consumo,
            contribuinte: d.contribuinte,
        })
        .filter(|r| r.consumo.is_some() || r.contribuinte.is_some())
    }

    /// Junta as de `antes`, se eram do mesmo documento, as que a tela acabou de responder: as que `d` tem e `sem` nao tinha.
    #[must_use]
    pub fn com_mais(
        antes: Option<Self>,
        titular: String,
        sem: &DadosNfe,
        d: &DadosNfe,
    ) -> Option<Self> {
        let antes = antes.filter(|a| a.titular == titular);
        let (consumo, contribuinte) = antes.map_or((None, None), |a| (a.consumo, a.contribuinte));
        Some(Self {
            titular,
            consumo: d.consumo.filter(|_| sem.consumo.is_none()).or(consumo),
            contribuinte: d
                .contribuinte
                .filter(|_| sem.contribuinte.is_none())
                .or(contribuinte),
        })
        .filter(|r| r.consumo.is_some() || r.contribuinte.is_some())
    }

    /// O documento passou a ser `documento`: tira de `d` a resposta do outro que ainda esta' como ficou. Diz se tirou alguma.
    pub fn largar(&self, documento: &str, d: &mut DadosNfe) -> bool {
        if documento == self.titular {
            return false;
        }
        let consumo = self.consumo.is_some() && d.consumo == self.consumo;
        let contribuinte = self.contribuinte.is_some() && d.contribuinte == self.contribuinte;
        if consumo {
            d.consumo = None;
        }
        if contribuinte {
            d.contribuinte = None;
        }
        consumo || contribuinte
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

/// O Imposto Seletivo da nota, sem a base: a de outra venda nao se copia (a correcao a traz da nota).
fn seletivo_do_xml(g: &Grupo) -> SeletivoDoItem {
    // o zero informado (quem nao vendeu no ano anterior) volta como zero, e nao como falta
    let numero = |tag: &str| quantidade(g.valores.get(tag).copied());
    SeletivoDoItem {
        classe: g.texto("cClassTribIS").to_string(),
        classe_regular: g.texto("gTribRegular/cClassTribRegIS").to_string(),
        teor: numero("gInfAlcool/pAlcool"),
        litros: (g.valores.get("gInfAlcool/vTotalAlcoolFornecido"))
            .map(|v| decimal_para_dinheiro(&v.to_string()))
            // CALADO-OK: a nota sem os litros abre o campo vazio, e a pendencia os pede se a situacao precisar
            .unwrap_or_default(),
        ..SeletivoDoItem::default()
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
    i.extipi.clone_from(&it.extipi);
    if let Some(g) = it.imposto.seletivo_plano() {
        i.seletivo = seletivo_do_xml(&g);
    }
    if let Some(g) = &it.imposto.ibscbs {
        i.class_trib = g.texto("cClassTrib").to_string();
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
            avisos.push(ST_DA_COMPRA.into());
        }
        Self { dados: d, avisos }
    }

    /// A NF-e em EPEC que a SEFAZ recusou, para corrigir com a mesma chave.
    ///
    /// # Errors
    ///
    /// O que dizer se o numero da linha nao se le, ou se a nota tem o que esta tela nao preenche.
    pub fn da_recusada(n: &Nfe, r: &Registro, crt: u8) -> Result<Self, String> {
        let corrige = CorrecaoNfe::da_linha(r)
            .ok_or_else(|| "O número desta nota não se lê: não há como corrigi-la.".to_string())?;
        if let Some(o_que) = o_que_a_tela_mudaria(n) {
            return Err(nao_se_abre(o_que));
        }
        let mut m = Self::da_nfe(n, crt);
        // a correcao e' a mesma venda, e nao outra parecida: o que o modelo pediria de novo vem da nota
        m.avisos
            .retain(|a| a != PARCELAS_VENCIDAS && a != ST_DA_COMPRA);
        let primeira = n.cobranca.as_ref().and_then(|c| c.duplicatas.first());
        if let Some(d) = primeira.and_then(|p| p.vencimento) {
            m.dados.primeiro_vencimento = d.format("%d/%m/%Y").to_string();
        }
        // CALADO-OK: sem o dia, a base que veio na nota volta escrita no campo, e a pessoa a ve
        let dia = corrige.dia().unwrap_or_default();
        for (i, item) in m.dados.itens.iter_mut().zip(&n.itens) {
            // CALADO-OK: com mais de 2 casas o campo fica vazio, e a nota nao sai igual: a correcao nao se abre
            let dinheiro = |g: &Grupo, tag| dinheiro_exato(Some(g.valor(tag))).unwrap_or_default();
            let imposto = &item.imposto;
            i.cfop = Some(item.cfop.clone());
            if let (Some(Icms::JaCobradoAntes), Some(g)) = (i.icms, &imposto.icms) {
                i.st_base = dinheiro(g, "vBCSTRet");
                i.st_aliquota = quantidade(Some(g.valor("pST")));
                i.st_valor = dinheiro(g, "vICMSSTRet");
            }
            if let Some(g) = &imposto.icms_uf_dest {
                i.difal_aliquota = quantidade(Some(g.valor("pICMSUFDest")));
                i.difal_fcp = quantidade(Some(g.valor("pFCPUFDest")));
            }
            i.pis_cst = imposto.pis.as_ref().map(|g| g.texto("CST").to_string());
            if let Some(g) = &imposto.ibscbs {
                i.class_trib = g.texto("cClassTrib").to_string();
            }
            if let Some(g) = &imposto.seletivo_plano() {
                let sem_zero = |tag| Some(g.valor(tag)).filter(|v| *v != Decimal::ZERO);
                // a base que a tela calcularia fica vazia, para acompanhar o preco se a pessoa o corrigir
                let zero = Decimal::ZERO;
                let icms = imposto.icms.as_ref().map_or(zero, |g| g.valor("vICMS"));
                let venda =
                    (item.valor_produto.unwrap_or(zero)).menos(item.desconto.unwrap_or(zero));
                let base = g.valor("vBCIS");
                let calcula = perguntas(i, dia)
                    .base
                    .is_some_and(|(_, automatica)| automatica);
                if base != zero && !(calcula && base == venda.menos(icms)) {
                    i.seletivo.base = dinheiro(g, "vBCIS");
                }
                // CALADO-OK: com mais de 2 casas o campo fica vazio, e a pendencia pede a quantidade
                i.seletivo.quantidade = dinheiro_exato(sem_zero("qTrib")).unwrap_or_default();
                i.seletivo.aliquota = quantidade(sem_zero("pIS"));
            }
        }
        // o regime que a pessoa escolheu na tela, se a configuracao nao o diz: a aliquota do PIS e' a dele
        m.dados.regime_pis = n.itens.first().and_then(|i| {
            let p = i.imposto.pis.as_ref()?.valor("pPIS");
            (RegimePisCofins::TODOS.into_iter())
                .find(|r| Decimal::ler(r.aliquotas().0).is_some_and(|a| a == p))
        });
        m.dados.corrige = Some(corrige);
        Ok(m)
    }
}

const ST_DA_COMPRA: &str = "O ICMS já cobrado antes depende da compra de cada mercadoria: digite a base, a alíquota e o valor nos detalhes fiscais.";

const PARCELAS_VENCIDAS: &str =
    "As parcelas da nota anterior já venceram: digite o vencimento da primeira parcela.";

pub(crate) fn nao_se_abre(o_que: &str) -> String {
    format!(
        "Esta nota {o_que}, e esta tela não tem isso: a correção sairia diferente, com a mesma chave. Corrija-a pela linha de comando ou pela API, com o mesmo número e a mesma série."
    )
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

/// O que a nota tem e o assistente, que so' faz a venda comum com uma forma de pagamento, trocaria calado.
fn o_que_a_tela_mudaria(n: &Nfe) -> Option<&'static str> {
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
    } else {
        None
    }
}

#[cfg(test)]
mod testes;
