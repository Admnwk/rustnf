// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Da NFC-e lida para o conteudo do DANFC-e, divisao por divisao (Manual do DANFE NFC-e e QR Code 6.1, item 3.1).
//! Nada aqui imprime: o texto sai formatado e o PDF e o ESC/POS so' o dispõem no papel.

use super::modelo::{
    Cabecalho, Consulta, Consumidor, Danfce, Destaque, Identificacao, LinhaItem, Pagamento,
    SituacaoCupom, Totais, TributoInformativo, CANCELADA, CONTINGENCIA, HOMOLOGACAO, PENDENTE,
    TITULO, VIA_CONSUMIDOR, VIA_ESTABELECIMENTO,
};
use super::{ErroDanfce, Opcoes, PrecosAnunciados};
use crate::chave_dfe;
use crate::nfe::comercial::{self, Comercial};
use crate::nfe::impressao::{brl, casas_unitario, documento, local, qtd};
use crate::nfe::{Decimal, Endereco, Grupo, Item, Nfe, Participante, Situacao};

/// Nome do meio de pagamento (`tPag`, campo YA02 do MOC 7.00, Anexo I, com o IT 2024.002). O 99 usa o `xPag`. Codigo
/// fora da tabela sai com o `xPag`, se veio, ou com o numero.
fn forma(meio: &str, descricao: &str) -> String {
    let nome = match meio {
        "01" => "Dinheiro",
        "02" => "Cheque",
        "03" => "Cartão de Crédito",
        "04" => "Cartão de Débito",
        "05" => "Crédito Loja",
        "10" => "Vale Alimentação",
        "11" => "Vale Refeição",
        "12" => "Vale Presente",
        "13" => "Vale Combustível",
        "14" => "Duplicata Mercantil",
        "15" => "Boleto Bancário",
        "16" => "Depósito Bancário",
        "17" => "Pagamento Instantâneo (PIX)",
        "18" => "Transferência bancária, Carteira Digital",
        "19" => "Programa de fidelidade, Cashback, Crédito Virtual",
        // Informe Tecnico 2024.002 v1.00 (Portal da NF-e, vigencia 01/07/2024)
        "20" => "Pagamento Instantâneo (PIX) - Estático",
        "21" => "Crédito em Loja",
        "22" => "Pagamento Eletrônico não Informado - falha de hardware do sistema emissor",
        "90" => "Sem pagamento",
        "99" => "Outros",
        _ => "",
    };
    let d = descricao.trim();
    if !d.is_empty() && (meio == "99" || nome.is_empty()) {
        return d.to_string();
    }
    if nome.is_empty() {
        format!("Forma de pagamento {meio}")
    } else {
        nome.to_string()
    }
}

fn positivo(v: Decimal) -> bool {
    v != Decimal::ZERO && !v.to_string().starts_with('-')
}

/// `logradouro, numero, complemento, bairro, municipio, UF` (sem o pais, sem o CEP).
fn endereco(e: &Endereco) -> String {
    let mut partes: Vec<&str> = [
        &e.logradouro,
        &e.numero,
        &e.complemento,
        &e.bairro,
        &e.municipio,
        &e.uf,
    ]
    .into_iter()
    .map(|p| p.trim())
    .filter(|p| !p.is_empty())
    .collect();
    partes.dedup();
    partes.join(", ")
}

fn cabecalho(nfe: &Nfe) -> Cabecalho {
    let e = &nfe.emit;
    let (rotulo, tipo) = if e.tipo_documento == "cpf" {
        ("CPF", "cpf")
    } else {
        ("CNPJ", "cnpj")
    };
    Cabecalho {
        rotulo_documento: rotulo.into(),
        documento: documento(tipo, &e.documento),
        nome: e.nome.trim().into(),
        endereco: e.endereco.as_ref().map(endereco).unwrap_or_default(),
        titulo: TITULO.into(),
    }
}

/// CBS, IBS e IS do item como vieram no XML, inclusive os totais da tributacao monofasica do item (Manual 6.1, 3.1.2,
/// figura 2C). O campo que o item nao traz fica de fora; o que traz sai mesmo com zero, como no bloco dos totais.
fn tributos_do_item(i: &Item) -> Vec<TributoInformativo> {
    let ibscbs = i.imposto.ibscbs.as_ref();
    // NT 2026.013: o vIS dentro do gIS
    let is_plano = i.imposto.seletivo_plano();
    let is = is_plano.as_ref();
    let campos: [(&str, Option<&Grupo>, &str); 5] = [
        ("CBS", ibscbs, "gIBSCBS/gCBS/vCBS"),
        ("IBS", ibscbs, "gIBSCBS/vIBS"),
        ("IS", is, "vIS"),
        ("CBS Monof.", ibscbs, "gIBSCBSMono/vTotCBSMonoItem"),
        ("IBS Monof.", ibscbs, "gIBSCBSMono/vTotIBSMonoItem"),
    ];
    informativos(&campos)
}

fn informativos(campos: &[(&str, Option<&Grupo>, &str)]) -> Vec<TributoInformativo> {
    campos
        .iter()
        .filter_map(|(rotulo, g, tag)| {
            let v = g.and_then(|g| g.valores.get(*tag)).copied()?;
            Some(TributoInformativo {
                rotulo: (*rotulo).into(),
                valor: format!("R$ {}", brl(Some(v), 2)),
            })
        })
        .collect()
}

/// Unitario, as casas dele e total de cada item como o cupom os imprime.
type ValorDoItem = (Option<Decimal>, u32, Decimal);

/// Os valores de cada item: os do preco anunciado; sem ele, os comerciais derivados do XML (com o IBS, a CBS e o IS que o
/// `vNFTot` soma) ou, se a nota nao os da', os do XML.
fn valores_dos_itens(
    nfe: &Nfe,
    precos: Option<&PrecosAnunciados>,
    comercial: Option<&Comercial>,
) -> Result<Vec<ValorDoItem>, ErroDanfce> {
    if let Some(c) = comercial {
        return Ok(c
            .itens
            .iter()
            .map(|i| (Some(i.unitario), i.casas, i.total))
            .collect());
    }
    let erro = |m: String| ErroDanfce::PrecosAnunciados(m);
    if let Some(p) = precos {
        if p.unitarios.len() != nfe.itens.len() {
            return Err(erro(format!(
                "{} unitario(s) para {} item(ns) da nota: um por item, na ordem do det",
                p.unitarios.len(),
                nfe.itens.len()
            )));
        }
    }
    nfe.itens
        .iter()
        .enumerate()
        .map(|(k, i)| {
            let anunciado = precos.and_then(|p| p.unitarios[k]);
            let Some(u) = anunciado else {
                return Ok((
                    i.valor_unitario,
                    casas_unitario(i.valor_unitario),
                    i.valor_produto.unwrap_or(Decimal::ZERO),
                ));
            };
            if u.negativo() {
                return Err(erro(format!("o unitario do item {} e' negativo", k + 1)));
            }
            let q = i.quantidade.unwrap_or(Decimal::ZERO);
            let total = q
                .vezes(u, 2)
                .ok_or_else(|| erro(format!("o total do item {} estoura a conta", k + 1)))?;
            Ok((Some(u), casas_unitario(Some(u)), total))
        })
        .collect()
}

fn itens(nfe: &Nfe, valores: &[ValorDoItem], op: &Opcoes) -> Vec<LinhaItem> {
    nfe.itens
        .iter()
        .zip(valores)
        .map(|(i, (u, casas, total))| LinhaItem {
            codigo: i.codigo.trim().into(),
            descricao: i.descricao.trim().into(),
            quantidade: qtd(i.quantidade),
            unidade: i.unidade.trim().into(),
            valor_unitario: brl(*u, *casas),
            valor_total: brl(Some(*total), 2),
            tributos: if op.tributos_por_item {
                tributos_do_item(i)
            } else {
                Vec::new()
            },
        })
        .collect()
}

/// Divisao III (Manual 6.1, 3.1.3): "Valor Total" e' a soma dos itens; acrescimos e desconto so' se existem; "Valor a
/// Pagar" sai sempre e e' o valor cobrado: o `vNFTot` quando o XML o traz (o `vNF` mais o IBS, a CBS e o IS "por
/// fora"), senao o `vNF`. Sem preco anunciado, os valores comerciais derivados do XML levam os tributos do
/// `vNFTot`; o que o `vNF` tem alem de itens, acrescimos e desconto (ST, IPI, desoneracao) nao tem linha no cupom. Com o preco anunciado, itens, acrescimos e desconto sao os anunciados e a conta tem de fechar
/// no valor a pagar do XML (Manual 6.1, 3.1.3: valores "conciliados com os totais do XML").
fn totais(
    nfe: &Nfe,
    valores: &[ValorDoItem],
    precos: Option<&PrecosAnunciados>,
    comercial: Option<&Comercial>,
) -> Result<Totais, ErroDanfce> {
    let t = &nfe.total;
    let a_pagar = t.valor_total_com_tributos.unwrap_or_else(|| t.v("vNF"));
    let (frete, seguro, outras, desconto) =
        (t.v("vFrete"), t.v("vSeg"), t.v("vOutro"), t.v("vDesc"));
    let (valor, acrescimos, desconto) = match (precos, comercial) {
        (None, Some(c)) => (
            c.produtos,
            c.frete.mais(c.seguro).mais(c.outros),
            c.desconto,
        ),
        (None, None) => {
            let soma: Decimal = nfe.itens.iter().filter_map(|i| i.valor_produto).sum();
            let valor = if t.icms_tot.is_some() {
                t.v("vProd")
            } else {
                soma
            };
            (valor, frete.mais(seguro).mais(outras), desconto)
        }
        (Some(p), _) => {
            let erro = |m: String| ErroDanfce::PrecosAnunciados(m);
            for (nome, v) in [
                ("frete", p.frete),
                ("seguro", p.seguro),
                ("outras despesas", p.outras),
                ("desconto", p.desconto),
            ] {
                if v.is_some_and(Decimal::negativo) {
                    return Err(erro(format!("{nome} negativo")));
                }
            }
            let valor: Decimal = valores.iter().map(|(_, _, total)| *total).sum();
            let acr = p
                .frete
                .unwrap_or(frete)
                .mais(p.seguro.unwrap_or(seguro))
                .mais(p.outras.unwrap_or(outras));
            let desc = p.desconto.unwrap_or(desconto);
            // o que o vNF tem alem de itens, acrescimos e desconto (ST, IPI, II...): entra igual nos dois lados
            let resto = t.v("vNF").menos(
                t.v("vProd")
                    .mais(frete)
                    .mais(seguro)
                    .mais(outras)
                    .menos(desconto),
            );
            let conta = valor.mais(acr).menos(desc).mais(resto);
            if conta != a_pagar {
                let tag = if t.valor_total_com_tributos.is_some() {
                    "vNFTot"
                } else {
                    "vNF"
                };
                return Err(erro(format!(
                    "a conta do cupom nao fecha: itens {} + acrescimos {} - desconto {} da {}, e o valor a pagar \
                     ({tag} do XML) e' {}; acerte o desconto ou os acrescimos anunciados (Manual 6.1, 3.1.3)",
                    brl(Some(valor), 2),
                    brl(Some(acr), 2),
                    brl(Some(desc), 2),
                    brl(Some(conta.menos(resto)), 2),
                    brl(Some(a_pagar), 2),
                )));
            }
            (valor, acr, desc)
        }
    };
    Ok(Totais {
        quantidade_itens: nfe.itens.len().to_string(),
        valor_total: brl(Some(valor), 2),
        acrescimos: positivo(acrescimos).then(|| brl(Some(acrescimos), 2)),
        desconto: positivo(desconto).then(|| brl(Some(desconto), 2)),
        valor_a_pagar: brl(Some(a_pagar), 2),
    })
}

/// Bloco "TRIBUTOS MERAMENTE INFORMATIVOS" (Manual 6.1, 3.1.3, figura E): os totais de IBS, CBS e IS da operacao,
/// inclusive os da tributacao monofasica, como vieram no XML (`IBSCBSTot` e `ISTot`). Cada linha sai so' se o campo
/// esta no XML: o Manual deixa omitir o tributo sem valor informado e proibe valor estimado ou de tributo que o XML
/// nao traz. O `vIBSMonoRet` e o `vCBSMonoRet` (retidos em operacao anterior) nao sao tributo desta operacao e ficam de
/// fora; o ICMS, que a figura E mostra, nao e' pedido pelo texto e tambem fica.
fn tributos_informativos(nfe: &Nfe) -> Vec<TributoInformativo> {
    let t = &nfe.total;
    let ibscbs = t.ibscbs_tot.as_ref();
    let is = t.is_tot.as_ref();
    let campos: [(&str, Option<&Grupo>, &str); 8] = [
        ("CBS", ibscbs, "gCBS/vCBS"),
        ("IBSUF", ibscbs, "gIBS/gIBSUF/vIBSUF"),
        ("IBSMun", ibscbs, "gIBS/gIBSMun/vIBSMun"),
        ("IS", is, "vIS"),
        ("CBS Monof.", ibscbs, "gMono/vCBSMono"),
        ("IBS Monof.", ibscbs, "gMono/vIBSMono"),
        ("CBS Monof. Retenção", ibscbs, "gMono/vCBSMonoReten"),
        ("IBS Monof. Retenção", ibscbs, "gMono/vIBSMonoReten"),
    ];
    informativos(&campos)
}

fn consumidor(nfe: &Nfe, op: &Opcoes) -> Consumidor {
    let entrega = nfe.ide.presenca == "4";
    let nome_e_endereco = op.consumidor_com_nome_e_endereco || entrega;
    let Some(d) = nfe.dest.as_ref() else {
        return nao_identificado();
    };
    let tem_doc = !d.documento.is_empty();
    if !tem_doc && !entrega {
        return nao_identificado();
    }
    let (rotulo, doc) = if tem_doc {
        let r = match d.tipo_documento.as_str() {
            "cnpj" => "CONSUMIDOR CNPJ:",
            "estrangeiro" => "CONSUMIDOR Id. Estrangeiro:",
            _ => "CONSUMIDOR CPF:",
        };
        (r, Some(documento(&d.tipo_documento, &d.documento)))
    } else {
        ("CONSUMIDOR", None)
    };
    Consumidor {
        rotulo: rotulo.into(),
        documento: doc,
        nome: nome_do(d).filter(|_| nome_e_endereco),
        endereco: d
            .endereco
            .as_ref()
            .map(endereco)
            .filter(|e| !e.is_empty() && nome_e_endereco),
    }
}

fn nome_do(d: &Participante) -> Option<String> {
    let n = d.nome.trim();
    (!n.is_empty()).then(|| n.to_string())
}

fn nao_identificado() -> Consumidor {
    Consumidor {
        rotulo: "CONSUMIDOR NÃO IDENTIFICADO".into(),
        documento: None,
        nome: None,
        endereco: None,
    }
}

/// A situacao em que o cupom sai, ou a razao de nao haver cupom (Manual, 3.1.7 e 3.1.8).
fn situacao(nfe: &Nfe, op: &Opcoes) -> Result<SituacaoCupom, ErroDanfce> {
    let offline = nfe.ide.tipo_emissao == "9";
    match nfe.situacao() {
        Situacao::Autorizada if op.cancelada => Ok(SituacaoCupom::Cancelada),
        Situacao::Autorizada => Ok(SituacaoCupom::Autorizada),
        Situacao::Cancelada => Ok(SituacaoCupom::Cancelada),
        Situacao::SemProtocolo if op.cancelada => Err(ErroDanfce::CanceladaSemAutorizacao),
        Situacao::SemProtocolo if offline => Ok(SituacaoCupom::ContingenciaPendente),
        Situacao::SemProtocolo => Err(ErroDanfce::SemProtocolo),
        Situacao::Denegada => Err(ErroDanfce::Denegada),
        Situacao::ProtocoloDivergente => Err(ErroDanfce::ProtocoloDeOutraChave),
        _ => Err(ErroDanfce::Rejeitada(
            nfe.protocolo
                .as_ref()
                .map(|p| p.cstat.clone())
                .unwrap_or_default(),
        )),
    }
}

pub(super) fn conteudo(nfe: &Nfe, op: &Opcoes) -> Result<Danfce, ErroDanfce> {
    if nfe.modelo != "65" {
        return Err(ErroDanfce::NaoENfce(nfe.modelo.clone()));
    }
    if let Some(e) = &nfe.chave_erro {
        return Err(ErroDanfce::Chave(e.to_string()));
    }
    if nfe.qr_code.trim().is_empty() {
        return Err(ErroDanfce::SemQr);
    }
    if nfe.url_chave.trim().is_empty() {
        return Err(ErroDanfce::SemUrlChave);
    }
    let Some(emissao) = nfe.ide.emissao.as_ref() else {
        return Err(ErroDanfce::SemEmissao);
    };
    if !matches!(nfe.ide.tipo_emissao.as_str(), "1" | "9") {
        return Err(ErroDanfce::EmissaoInexistente(nfe.ide.tipo_emissao.clone()));
    }
    let sit = situacao(nfe, op)?;
    let contingencia = sit == SituacaoCupom::ContingenciaPendente;
    if op.via_estabelecimento && !contingencia {
        return Err(ErroDanfce::ViaSemContingencia);
    }
    let uf = nfe.emit.endereco.as_ref().map_or("", |e| e.uf.as_str());
    // na contingencia o protocolo nao se imprime (Manual, 3.1.7)
    let prot = nfe.protocolo.as_ref().filter(|_| !contingencia);
    let destaque = match sit {
        SituacaoCupom::Autorizada => None,
        SituacaoCupom::Cancelada => Some(Destaque {
            linha1: CANCELADA.into(),
            linha2: None,
        }),
        SituacaoCupom::ContingenciaPendente => Some(Destaque {
            linha1: CONTINGENCIA.into(),
            linha2: Some(PENDENTE.into()),
        }),
    };
    let texto = |s: Option<&str>| {
        s.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let inf = nfe.inf_adic.as_ref();
    let trib = nfe.total.v("vTotTrib");
    // o XSD exige o vNF e o vProd de cada item: sem eles o cupom imprimia R$ 0,00 como se fosse o valor da venda
    if !nfe.total.tem("vNF") {
        return Err(ErroDanfce::Leitura(
            "o XML nao tem o vNF (ICMSTot): nao e' uma NFC-e completa".into(),
        ));
    }
    if let Some(k) = nfe.itens.iter().position(|i| i.valor_produto.is_none()) {
        return Err(ErroDanfce::Leitura(format!(
            "o item {} do XML nao tem o vProd: nao e' uma NFC-e completa",
            k + 1
        )));
    }
    let precos = op.precos_anunciados.as_ref();
    let comercial = if precos.is_none() {
        comercial::derivar(nfe)
    } else {
        None
    };
    let valores = valores_dos_itens(nfe, precos, comercial.as_ref())?;
    let totais = totais(nfe, &valores, precos, comercial.as_ref())?;
    Ok(Danfce {
        chave: nfe.chave.clone(),
        homologacao: nfe.homologacao(),
        situacao: sit,
        cabecalho: cabecalho(nfe),
        destaque,
        itens: (!op.resumido).then(|| itens(nfe, &valores, op)),
        totais,
        valores_comerciais: comercial.is_some(),
        precos_sem_tributos: precos.is_none()
            && comercial::preco_sem_tributos(nfe, comercial.as_ref()),
        pagamentos: nfe
            .pagamentos
            .iter()
            .map(|p| Pagamento {
                forma: forma(&p.meio, &p.descricao),
                valor: brl(p.valor, 2),
            })
            .collect(),
        troco: nfe.troco.filter(|t| positivo(*t)).map(|t| brl(Some(t), 2)),
        tributos_informativos: tributos_informativos(nfe),
        consulta: Consulta {
            url: nfe.url_chave.trim().into(),
            chave: chave_dfe::formatar(&nfe.chave),
        },
        qr_code: nfe.qr_code.trim().into(),
        consumidor: consumidor(nfe, op),
        identificacao: Identificacao {
            numero: format!("{:09}", nfe.ide.numero),
            serie: format!("{:03}", nfe.ide.serie),
            emissao: local(Some(emissao), uf),
            via: contingencia.then(|| {
                if op.via_estabelecimento {
                    VIA_ESTABELECIMENTO.into()
                } else {
                    VIA_CONSUMIDOR.into()
                }
            }),
            protocolo: prot
                .map(|p| p.numero.trim().to_string())
                .filter(|n| !n.is_empty()),
            autorizacao: prot
                .and_then(|p| p.recebido_em.as_ref())
                .map(|d| local(Some(d), uf)),
        },
        mensagem_fiscal: texto(inf.map(|i| i.fisco.as_str())),
        homologacao_texto: nfe.homologacao().then(|| HOMOLOGACAO.to_string()),
        interesse_do_contribuinte: texto(inf.map(|i| i.complementar.as_str())),
        tributos: (op.tributos && positivo(trib)).then(|| format!("R${}", brl(Some(trib), 2))),
        mensagem_institucional: texto(op.mensagem_institucional.as_deref()),
    })
}
