// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que o DANFSe mostra, ja formatado e sem posicao: dados do XML da NFS-e organizados pelos blocos da NT 008.

use serde_json::{json, Value};

use super::formato::*;
use super::tabelas::*;
use super::xml::{documento as xml_documento, el, filho, filhos, g, int, No};
use super::{municipio, ErroDanfse, Opcoes, Situacao, CONSULTA, NS};

fn resolver(op: &Opcoes, codigo: &str) -> Option<(String, String)> {
    let c: String = codigo.chars().filter(char::is_ascii_digit).collect();
    if c.is_empty() {
        return None;
    }
    match op.municipio {
        Some(f) => f(&c),
        None => municipio::buscar(&c),
    }
}

// ------------------------------------------------------------------------------------------------ conteudo
#[allow(clippy::too_many_arguments)]
fn parte(
    r: Option<No>,
    nac: Option<No>,
    ext: Option<No>,
    base: Option<No>,
    op: &Opcoes,
    titulo: &str,
    im: bool,
    xml_mun: &str,
) -> Value {
    let (mut mun, mut uf, mut ibge_cep_txt) = (String::new(), String::new(), "-".to_string());
    let tem_end = nac.is_some() || ext.is_some();
    if nac.is_some() {
        let cmun = g(nac, "cMun");
        ibge_cep_txt = ibge_cep(&cmun, &g(nac, "CEP"));
        let achou = resolver(op, &cmun);
        mun = if xml_mun.is_empty() {
            achou.as_ref().map_or(String::new(), |a| a.0.clone())
        } else {
            xml_mun.into()
        };
        uf = achou
            .map(|a| a.1)
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| g(nac, "UF"));
    } else if ext.is_some() {
        // codigo postal do exterior nao e' CEP: sai como esta
        mun = g(ext, "xCidade");
        ibge_cep_txt = traco(&g(ext, "cEndPost"));
    }
    // NIF nao e' CPF nem CNPJ: sem mascara, qualquer que seja o tamanho
    let doc = match (g(r, "CNPJ"), g(r, "CPF")) {
        (c, _) if !c.is_empty() => documento(&c),
        (_, c) if !c.is_empty() => documento(&c),
        _ => g(r, "NIF"),
    };
    json!({
        "titulo": titulo, "visivel": true, "mensagem": "",
        "documento": traco(&doc),
        "im": if im { traco(&g(r, "IM")) } else { String::new() },
        "telefone": traco(&telefone(&g(r, "fone"))),
        "nome": traco(&g(r, "xNome")),
        "municipio_uf": if tem_end { municipio_uf(&mun, &uf) } else { "-".into() },
        "ibge_cep": if tem_end { ibge_cep_txt } else { "-".into() },
        "endereco": if base.is_some() {
            endereco(&[g(base, "xLgr"), g(base, "nro"), g(base, "xCpl"), g(base, "xBairro")])
        } else { "-".into() },
        "email": traco(&g(r, "email")),
    })
}

fn parte_dps(e: Option<No>, op: &Opcoes, titulo: &str, im: bool) -> Value {
    let end = filho(e, "end");
    parte(
        e,
        filho(end, "endNac"),
        filho(end, "endExt"),
        end,
        op,
        titulo,
        im,
        "",
    )
}

fn suprimida(titulo: &str, msg: &str) -> Value {
    json!({"titulo": titulo, "visivel": false, "mensagem": msg})
}

/// Uma unidade do grupo Obra (`serv/obra`) ou Imovel (`IBSCBS/imovel` e cada `gUnidImob`): NT 008 v1.03, item 2.4.5,
/// notas 9 e 10 ("Inf. Obra - Cod. Obra: ...", "Inf. Imovel - CIB: ...").
fn local_compl(e: Option<No>, rot: &str, out: &mut Vec<String>) {
    let end = filho(e, "end");
    let cep = primeiro(&[g(end, "CEP"), g(end, "endNac/CEP")]);
    for (r, v) in [
        ("Cód. Obra", g(e, "cObra")),
        ("CIB", g(e, "cCIB")),
        ("CEP", cep),
        ("CEP Ext.", g(end, "endExt/cEndPost")),
    ] {
        if !v.is_empty() {
            out.push(format!("{rot} - {r}: {v}"));
        }
    }
}

/// Informacoes complementares, na ordem da NT 008 v1.03, item 2.4.5: o `xInfComp` (que abrevia primeiro, item 2.1.13)
/// e o resto, ja' unido por pipes. No DANFSe Especial o imovel tem bloco proprio (item 3.1.2) e nao se repete aqui.
fn texto_complementar(inf: Option<No>, dps: Option<No>, especial: bool) -> (String, String) {
    let serv = filho(dps, "serv");
    let ic = filho(serv, "infoCompl");
    // NT 008 v1.03, item 3.4.1: o Especial so' lista Inf. Cont., NFS-e Subst., Doc. Ref., Doc. Tec., Num. Ped. e
    // Item Ped. (o imovel ja' tem bloco proprio); obra, evento e o xOutInf ficam so' no Padrao (item 2.4.5)
    let (obra, imovel, inf) = if especial {
        (None, None, None)
    } else {
        (filho(serv, "obra"), el(dps, "IBSCBS/imovel"), inf)
    };
    let evento = if especial {
        String::new()
    } else {
        g(serv, "atvEvento/idAtvEvt")
    };
    let mut unidades = vec![imovel];
    unidades.extend(filhos(imovel, "gUnidImob").into_iter().map(Some));
    let mut insc: Vec<String> = std::iter::once(obra)
        .chain(unidades.iter().copied())
        .map(|u| g(u, "inscImobFisc"))
        .filter(|x| !x.is_empty())
        .collect();
    insc.dedup();
    let itens: Vec<String> = filhos(ic, "gItemPed")
        .into_iter()
        .map(|e| g(Some(e), "xItemPed"))
        .filter(|x| !x.is_empty())
        .collect();
    let mut resto = Vec::new();
    for (r, v) in [
        ("NFS-e Subst.:", g(dps, "subst/chSubstda")),
        ("Doc. Ref.:", g(ic, "docRef")),
    ] {
        if !v.is_empty() {
            resto.push(format!("{r} {v}"));
        }
    }
    local_compl(obra, "Inf. Obra", &mut resto);
    for u in &unidades {
        local_compl(*u, "Inf. Imóvel", &mut resto);
    }
    for (r, v) in [
        ("Insc. Imob.:", insc.join(", ")),
        ("Cod. Evt.:", evento),
        ("Doc. Tec.:", g(ic, "idDocTec")),
        ("Núm. Ped.:", g(ic, "xPed")),
        ("Item Ped.:", itens.join(", ")),
        // o xOutInf so' existe em NFSe/infNFSe (TCInfNFSe), nao no infoCompl da DPS
        ("Inf. A. T. Mun.:", g(inf, "xOutInf")),
    ] {
        if !v.is_empty() {
            resto.push(format!("{r} {v}"));
        }
    }
    (g(ic, "xInfComp"), resto.join(" | "))
}

/// Junta o `xInfComp` (abreviado com reticencias a `n` caracteres, se pedido) ao resto.
pub(super) fn montar_compl(inf_cont: &str, n: Option<usize>, resto: &str) -> String {
    let ic = match n {
        Some(n) if inf_cont.chars().count() > n => truncar(inf_cont, n),
        _ => inf_cont.to_string(),
    };
    let ic = if ic.is_empty() {
        ic
    } else {
        format!("Inf. Cont.: {ic}")
    };
    [ic, resto.to_string()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// NT 008 v1.02, item 2.4.5, nota 10 (v1.03: nota 12, o Simples como "Aliquota no Simples Nacional: %"). O formato sai do GRUPO do choice `TCTribTotal` que veio no XML, nao de "algum
/// valor maior que zero": `vTotTrib` = reais (mesmo zerados); `pTotTrib` = percentuais (mesmo zerados); `pTotTribSN` =
/// o percentual do Simples Nacional; `indTotTrib` (Decreto 8.264/2014, sem estimativa) ou `totTrib` ausente = traco,
/// como a nota 12 manda para campo sem informacao no XML. Zero inventado afirmaria uma carga que o XML nao diz.
fn linha_tributos(dps: Option<No>) -> String {
    let tt = el(dps, "valores/trib/totTrib");
    if el(tt, "vTotTrib").is_some() {
        let v = |x: &str| z(d(tt, &format!("vTotTrib/vTotTrib{x}")));
        let (vf, ve, vm) = (v("Fed"), v("Est"), v("Mun"));
        return format!(
            "{LEI_TRIBUTOS}Federais: {}; Estaduais: {}; Municipais: {};",
            moeda(Some(vf)),
            moeda(Some(ve)),
            moeda(Some(vm))
        );
    }
    if el(tt, "pTotTrib").is_some() {
        let p = |x: &str| z(d(tt, &format!("pTotTrib/pTotTrib{x}")));
        let (pf, pe, pm) = (p("Fed"), p("Est"), p("Mun"));
        return format!(
            "{LEI_TRIBUTOS}Federais: {}; Estaduais: {}; Municipais: {};",
            percentual(Some(pf), true),
            percentual(Some(pe), true),
            percentual(Some(pm), true)
        );
    }
    if el(tt, "pTotTribSN").is_some() {
        return format!(
            "{LEI_TRIBUTOS}Alíquota no Simples Nacional: {};",
            percentual(Some(z(d(tt, "pTotTribSN"))), true)
        );
    }
    format!("{LEI_TRIBUTOS}Federais: -; Estaduais: -; Municipais: -;")
}

/// Texto das informacoes complementares com a linha da Lei 12.741 no fim. Acima de `MAX_COMPLEMENTAR` abrevia o
/// `xInfComp` primeiro (NT 008 v1.03, item 2.4.5: os demais campos saem por completo); `n` abrevia o `xInfComp` a `n`
/// caracteres (o leiaute pede quando falta linha).
pub(super) fn compl_com_totais(
    inf_cont: &str,
    n: Option<usize>,
    resto: &str,
    linha: &str,
) -> String {
    let lim = MAX_COMPLEMENTAR - 3;
    let mut base = montar_compl(inf_cont, n, resto);
    let tam = base.chars().count();
    if tam > lim && !inf_cont.is_empty() {
        let ic = n.unwrap_or(usize::MAX).min(inf_cont.chars().count());
        base = montar_compl(inf_cont, Some(ic.saturating_sub(tam - lim + 3)), resto);
    }
    if base.is_empty() {
        return linha.into();
    }
    let lim = MAX_COMPLEMENTAR - 3;
    let n = base.chars().count();
    let corpo = if n <= lim {
        base.to_string()
    } else {
        let p: String = base.chars().take(lim).collect();
        format!("{}...", rstrip_esp_linha(&p))
    };
    if linha.is_empty() {
        corpo
    } else {
        format!("{corpo} | {linha}")
    }
}

/// NT 008 v1.03, item 2.4.5: descricao do `cAtvSN`, com reticencias acima de 167 caracteres; sem codigo = vazio (a
/// linha some, nota 6); codigo fora da tabela sai como veio.
fn atividade_sn(c: &str) -> String {
    let c = c.trim();
    if c.is_empty() {
        return String::new();
    }
    let t = match c.parse::<i64>() {
        Ok(n) if ATV_SN.iter().any(|x| x.0 == n) => tab(&ATV_SN, n),
        _ => c.to_string(),
    };
    truncar(&t, 164)
}

/// NT 008 v1.03, secao 3: DANFSe Especial para os novos fatos geradores do IBS/CBS que nao eram formalizados por
/// documento fiscal (NT 007, item 3.a: `cTribNac` 99.02.01, 99.03.01 a 99.03.05 e 99.04.01; o 99.05.01, operacoes
/// condominiais, veio depois e tem bloco proprio no Anexo II). O 99.01.01 ja' existia e segue no DANFSe Padrao.
pub(super) fn eh_especial(ctrib: &str) -> bool {
    let c: String = ctrib.chars().filter(char::is_ascii_digit).collect();
    c.len() == 6 && c.starts_with("99") && !c.starts_with("9901")
}

fn ncm(s: &str) -> String {
    let d: String = s.chars().filter(char::is_ascii_digit).collect();
    if d.len() == 8 {
        format!("{}.{}.{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        traco(s)
    }
}

/// Os registros de um grupo repetido, ate' `max` (notas 5 e 6 do item 3.4.1), e se ficou algum de fora.
fn ate<T>(v: Vec<T>, max: usize) -> (Vec<T>, bool) {
    let mais = v.len() > max;
    (v.into_iter().take(max).collect(), mais)
}

/// Unidade imobiliaria (`gUnidImob`): o CIB ou o endereco "ccc, ccc, ccc, ccc, CEP nn.nnn-nnn" (item 3.4.1).
fn unidade_imob(u: No) -> Value {
    let u = Some(u);
    let cib = g(u, "cCIB");
    let local = if cib.is_empty() {
        let end = filho(u, "end");
        let cep = primeiro(&[g(end, "CEP"), g(end, "endNac/CEP")]);
        let mut partes = vec![
            g(end, "xLgr"),
            g(end, "nro"),
            g(end, "xCpl"),
            g(end, "xBairro"),
        ];
        if !cep.is_empty() {
            partes.push(format!("CEP {}", ibge_cep("", &cep)));
        } else if !g(end, "endExt/cEndPost").is_empty() {
            partes.push(g(end, "endExt/cEndPost"));
        }
        endereco(&partes)
    } else {
        cib
    };
    json!({"local": local, "inscricao": traco(&g(u, "inscImobFisc"))})
}

/// NT 008 v1.03, itens 3.1.2 a 3.1.4: imoveis, bens moveis e operacoes de condominios do DANFSe Especial (grupos
/// `IBSCBS/imovel`, `bensMoveis` e `condominios` da DPS). Bloco sem grupo no XML e' suprimido (nota 7).
fn objeto(dps: Option<No>, op: &Opcoes) -> Value {
    let ib = filho(dps, "IBSCBS");
    let im = filho(ib, "imovel");
    let imovel = if im.is_some() {
        let loc = filho(im, "gLocacao");
        let cmun = g(im, "cMun");
        let achou = resolver(op, &cmun);
        let (mun, uf) = achou.unwrap_or_default();
        let (unidades, mais) = ate(
            filhos(im, "gUnidImob")
                .into_iter()
                .map(unidade_imob)
                .collect(),
            MAX_REG_5,
        );
        json!({
            "visivel": true,
            "municipio": com_barra(&[cmun, mun, uf]),
            "vencimento": data(&g(loc, "dVencOrig")),
            "locacao": loc.is_some(),
            "copropriedade": percentual_ou_traco(d(loc, "pCopropriedade"), true),
            "valor_operacao": moeda_ou_traco(d(loc, "vTotOper")),
            "desconto_incond": moeda_ou_traco(d(loc, "vDescIncondTot")),
            "desconto_cond": moeda_ou_traco(d(loc, "vDescCondTot")),
            "unidades": unidades, "mais": mais,
        })
    } else {
        json!({"visivel": false})
    };
    let (itens, mais) = ate(
        filhos(ib, "bensMoveis")
            .into_iter()
            .map(|b| {
                let b = Some(b);
                json!({
                    "ncm": ncm(&g(b, "cNCMBemMovel")),
                    "descricao": traco(&g(b, "xNCMBemMovel")),
                    "quantidade": traco(&g(b, "qtdNCMBemMovel")),
                })
            })
            .collect(),
        MAX_REG_10,
    );
    let bens = if itens.is_empty() {
        json!({"visivel": false})
    } else {
        json!({"visivel": true, "itens": itens, "mais": mais})
    };
    let cd = filho(ib, "condominios");
    let condominio = if cd.is_some() {
        let tipo = |n: Option<No>, c: &str, t: &[(i64, &str)]| {
            let v = g(n, c);
            match v.trim().parse::<i64>() {
                Ok(k) if t.iter().any(|x| x.0 == k) => tab(t, k),
                _ => traco(&v),
            }
        };
        let (cobrancas, mais_cob) = ate(
            filhos(cd, "gCobranca")
                .into_iter()
                .map(|c| {
                    let c = Some(c);
                    json!({
                        "tipo": tipo(c, "tpCobranca", &TP_COBRANCA),
                        "descricao": traco(&g(c, "xTpCobranca")),
                        "valor": moeda_ou_traco(d(c, "vCobranca")),
                    })
                })
                .collect(),
            MAX_REG_5,
        );
        let (descontos, mais_desc) = ate(
            filhos(cd, "gDesconto")
                .into_iter()
                .map(|c| {
                    let c = Some(c);
                    json!({
                        "tipo": tipo(c, "tpDesconto", &TP_DESCONTO),
                        "descricao": traco(&g(c, "xTpDesconto")),
                        "valor": moeda_ou_traco(d(c, "vDesconto")),
                    })
                })
                .collect(),
            MAX_REG_5,
        );
        json!({
            "visivel": true, "vencimento": data(&g(cd, "dVencOrig")),
            "cobrancas": cobrancas, "mais_cobrancas": mais_cob,
            "descontos": descontos, "mais_descontos": mais_desc,
        })
    } else {
        json!({"visivel": false})
    };
    json!({"imovel": imovel, "bens": bens, "condominio": condominio})
}

fn exibir_pis_cofins(dcompet: &str) -> bool {
    !(eh_data(dcompet) && dcompet > "2026-12-31")
}

fn add(a: Dec, b: Dec) -> Dec {
    Dec(a.0 + b.0)
}

/// O que o DANFSe mostra, ja' formatado (sem posicao).
pub(super) fn conteudo(xml: &str, op: &Opcoes) -> Result<Value, ErroDanfse> {
    let marca = match op.situacao {
        Situacao::Valida => "",
        Situacao::Cancelada => "CANCELADA",
        Situacao::Substituida => "SUBSTITUÍDA",
    };
    let doc = xml_documento(xml, NS)?;
    let raiz = doc.root_element();
    if raiz.tag_name().name() != "NFSe" {
        let n: String = raiz.tag_name().name().chars().take(20).collect();
        return Err(ErroDanfse::NaoENfse(n));
    }
    let inf = filho(Some(raiz), "infNFSe");
    let ident = inf
        .and_then(|e| e.attribute("Id"))
        .unwrap_or("")
        .trim()
        .to_string();
    if ident.is_empty() {
        return Err(ErroDanfse::SemChave);
    }
    let dps = el(inf, "DPS/infDPS");
    let chave = ident.replace("NFS", "");
    let emit = filho(inf, "emit");
    let enac = filho(emit, "enderNac");
    let achou_emit = resolver(op, &g(enac, "cMun"));
    let x_loc_emi = g(inf, "xLocEmi");
    let mun_emit = if x_loc_emi.is_empty() {
        achou_emit.as_ref().map_or(String::new(), |a| a.0.clone())
    } else {
        x_loc_emi.clone()
    };
    let uf_emit = achou_emit
        .as_ref()
        .map(|a| a.1.clone())
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| g(enac, "UF"));
    let ctrib = g(dps, "serv/cServ/cTribNac");
    let tpamb = int(dps, "tpAmb");
    // NT 008 v1.03, secao 3: o Especial chama os participantes de Fornecedor e Adquirente e nao mostra o Indicador
    // Municipal de nenhum deles
    let especial = eh_especial(&ctrib);
    let (t_prest, t_toma) = if especial {
        ("FORNECEDOR", "ADQUIRENTE")
    } else {
        ("PRESTADOR / FORNECEDOR", "TOMADOR / ADQUIRENTE")
    };
    let im = !especial;

    // partes. NT 008 v1.02, item 2.4.5: o prestador vem de infDPS/prest; com tpEmit 1 o prest da DPS so' traz o
    // documento e quem preenche o bloco e' o emitente (a mesma pessoa); com 2 ou 3 o emitente e' o tomador ou o
    // intermediario e o prestador so' existe no prest.
    let mut prest = if matches!(int(dps, "tpEmit"), 2 | 3) {
        parte_dps(filho(dps, "prest"), op, t_prest, im)
    } else {
        parte(
            emit,
            enac,
            filho(emit, "enderExt"),
            enac,
            op,
            t_prest,
            im,
            &x_loc_emi,
        )
    };
    let tem_prest = filho(dps, "prest").is_some();
    prest["simples_nacional"] = json!(if tem_prest {
        tab(&OP_SIMPLES, int(dps, "prest/regTrib/opSimpNac"))
    } else {
        "-".into()
    });
    prest["regime_sn"] = json!(if tem_prest {
        tab(&REG_AP_SN, int(dps, "prest/regTrib/regApTribSN"))
    } else {
        "-".into()
    });
    // NT 008 v1.03, item 2.4.5 (Anexo VI v1.04.02 da NT 009): regime do IBS/CBS no Simples, ainda fora do XSD 1.02
    prest["regime_ibscbs_sn"] = json!(if tem_prest {
        tab(&REG_AP_IBSCBS_SN, int(dps, "prest/regTrib/regApIBSCBSSN"))
    } else {
        "-".into()
    });
    let toma = filho(dps, "toma");
    let tomador = if toma.is_some() {
        parte_dps(toma, op, t_toma, im)
    } else {
        suprimida(t_toma, SEM_TOMADOR)
    };
    // nt009 (XSD prodrest 24/11, TCInfDPS): indDest e dest no infDPS; producao: no IBSCBS. NT 008 v1.03, item 2.3.2:
    // indDest 0 = o destinatario e' o proprio tomador (sem tomador fica a frase do item 2.3.1).
    let dest = el(dps, "dest").or_else(|| el(dps, "IBSCBS/dest"));
    let ind_dest = primeiro(&[g(dps, "indDest"), g(dps, "IBSCBS/indDest")]);
    let destinatario = if dest.is_none() {
        if ind_dest.trim() == "0" && toma.is_some() {
            suprimida("DESTINATÁRIO DA OPERAÇÃO", DEST_TOMADOR)
        } else {
            suprimida("DESTINATÁRIO DA OPERAÇÃO", SEM_DESTINATARIO)
        }
    } else if toma.is_some()
        && ["CNPJ", "CPF", "NIF"]
            .iter()
            .any(|k| !g(toma, k).is_empty() && g(toma, k) == g(dest, k))
    {
        suprimida("DESTINATÁRIO DA OPERAÇÃO", DEST_TOMADOR)
    } else {
        parte_dps(dest, op, "DESTINATÁRIO DA OPERAÇÃO", false)
    };
    let interm = filho(dps, "interm");
    let intermediario = if interm.is_some() {
        parte_dps(interm, op, "INTERMEDIÁRIO DA OPERAÇÃO", im)
    } else {
        suprimida("INTERMEDIÁRIO DA OPERAÇÃO", SEM_INTERMEDIARIO)
    };

    // servico
    let cmun_trib = g(dps, "serv/cServ/cTribMun");
    // NT 008 v1.03, item 3.1.1: o Especial so' tem o codigo nacional, a descricao dele e a da NBS
    let cod_trib = if ctrib.is_empty() {
        cmun_trib.clone()
    } else if cmun_trib.is_empty() || especial {
        ctribnac(&ctrib)
    } else {
        format!("{} / {cmun_trib}", ctribnac(&ctrib))
    };
    let achou_lp = resolver(op, &g(dps, "serv/locPrest/cLocPrestacao"));
    let mut servico = json!({
        "codigo_trib": if cod_trib.is_empty() { "-".into() } else { cod_trib },
        "nbs": traco(&nbs(&g(dps, "serv/cServ/cNBS"))),
        "local_prestacao": com_barra(&[g(inf, "xLocPrestacao"), achou_lp.map_or(String::new(), |a| a.1),
                                       pais(&g(dps, "serv/locPrest/cPaisPrestacao"))]),
        "descricao_trib": traco(&primeiro(&[g(inf, "xTribMun"), g(inf, "xTribNac")])),
        "descricao": truncar(&g(dps, "serv/cServ/xDescServ"), MAX_DESCRICAO - 3),
        "atividade_sn": atividade_sn(&g(dps, "serv/cServ/cAtvSN")),
    });
    if especial {
        servico["descricao_trib"] = json!(traco(&g(inf, "xTribNac")));
        servico["descricao_nbs"] = json!(traco(&g(inf, "xNBS")));
    }

    // tributacao municipal
    let tm = el(dps, "valores/trib/tribMun");
    let vinf = filho(inf, "valores");
    let calc_bm = d(vinf, "vCalcBM").or_else(|| d(tm, "BM/vRedBCBM"));
    let reg_esp = int(dps, "prest/regTrib/regEspTrib");
    let tp_bm = int(vinf, "tpBM");
    // Total Deducoes/Reducoes. Producao: vDedRed/vDR ou, por percentual/documentos, o vCalcDR da NFS-e. nt009 (NT 009
    // v1.01 item 2.3): vBC = vServ - descIncond - (vAjusteBCISSQN + vCalcAjusteBCISSQN) - BM.
    let v_aj = d(dps, "valores/vAjusteBC/vAjusteBCISSQN");
    let v_calc_aj = d(vinf, "vCalcAjusteBCISSQN");
    let v_dr = if v_aj.is_some() || v_calc_aj.is_some() {
        Some(add(z(v_aj), z(v_calc_aj)))
    } else {
        d(dps, "valores/vDedRed/vDR").or_else(|| d(vinf, "vCalcDR"))
    };
    let v_desc_inc = d(dps, "valores/vDescCondIncond/vDescIncond");
    let opcionais =
        tp_bm > 0 || z(d(vinf, "vCalcBM")).0 > 0 || z(v_dr).0 > 0 || z(v_desc_inc).0 > 0;
    let achou_inc = resolver(op, &g(inf, "cLocIncid"));
    let x_li = g(inf, "xLocIncid");
    let x_loc_inc = if x_li.is_empty() {
        achou_inc.as_ref().map_or(String::new(), |a| a.0.clone())
    } else {
        x_li
    };
    let uf_inc = achou_inc
        .as_ref()
        .map_or_else(|| g(inf, "xUFIncid"), |a| a.1.clone());
    // NT 008 v1.02, item 2.4.5, nota 4: sem incidencia do ISSQN (tribISSQN 4) o bloco leva so' a frase
    let tem_mun = tm.is_some()
        && int(tm, "tribISSQN") != 4
        && (int(tm, "tribISSQN") != 0
            || !x_loc_inc.trim().is_empty()
            || !uf_inc.trim().is_empty()
            || !g(tm, "cPaisResult").is_empty()
            || reg_esp != 0
            || int(tm, "tpImunidade") != 0
            || int(tm, "exigSusp/tpSusp") != 0
            || !g(tm, "exigSusp/nProcesso").is_empty()
            || tp_bm != 0
            || z(calc_bm).0 != 0
            || z(v_dr).0 != 0
            || z(v_desc_inc).0 != 0
            || z(d(vinf, "vBC")).0 != 0
            || d(vinf, "pAliqAplic").is_some()
            || int(tm, "tpRetISSQN") != 0
            || z(d(vinf, "vISSQN")).0 != 0);
    // NT 008 v1.03, item 3.1: no Especial nao ha bloco do ISSQN nem a frase de nao sujeicao (vai no cabecalho)
    let municipal = if especial {
        json!({"visivel": false, "mensagem": ""})
    } else if tem_mun {
        let ou = |s: String| if opcionais { s } else { "-".into() };
        json!({
            "visivel": true, "mensagem": "",
            "trib_issqn": tab(&TRIB_ISSQN, int(tm, "tribISSQN")),
            "local_incidencia": com_barra(&[x_loc_inc, uf_inc, pais(&g(tm, "cPaisResult"))]),
            "reg_esp": tab(&REG_ESP, reg_esp),
            "imunidade": tab(&IMUNIDADE, int(tm, "tpImunidade")),
            "suspensao": tab(&SUSPENSAO, int(tm, "exigSusp/tpSusp")),
            "processo": traco(&g(tm, "exigSusp/nProcesso")),
            "beneficio": ou(tab(&BENEFICIO, tp_bm)),
            "calculo_bm": ou(moeda_ou_traco(calc_bm)),
            "deducoes": ou(moeda_ou_traco(v_dr)),
            "desconto_incond": ou(moeda_ou_traco(v_desc_inc)),
            "bc": moeda_ou_traco(d(vinf, "vBC")),
            "aliquota": percentual_ou_traco(d(vinf, "pAliqAplic"), false),
            "retencao": tab(&RET_ISSQN, int(tm, "tpRetISSQN")),
            "issqn": moeda_ou_traco(d(vinf, "vISSQN")),
        })
    } else {
        json!({"visivel": false, "mensagem": SEM_ISSQN})
    };

    // tributacao federal
    let tf = el(dps, "valores/trib/tribFed");
    let pc = filho(tf, "piscofins");
    let mut federal = json!({
        "irrf": moeda_ou_traco(d(tf, "vRetIRRF")), "cp": moeda_ou_traco(d(tf, "vRetCP")),
        "csll_ret": moeda_ou_traco(d(tf, "vRetCSLL")), "pis": "-", "cofins": "-", "desc_ret": "-",
        "exibir_pis_cofins": exibir_pis_cofins(&g(dps, "dCompet")),
    });
    if pc.is_some() {
        let tp = int(pc, "tpRetPisCofins");
        if tp == 1 {
            federal["pis"] = json!(moeda(Some(Dec(0))));
            federal["cofins"] = json!(moeda(Some(Dec(0))));
            let s = add(
                add(z(d(tf, "vRetCSLL")), z(d(pc, "vPis"))),
                z(d(pc, "vCofins")),
            );
            federal["csll_ret"] = json!(moeda(Some(s)));
        } else {
            federal["pis"] = json!(moeda_ou_traco(d(pc, "vPis")));
            federal["cofins"] = json!(moeda_ou_traco(d(pc, "vCofins")));
        }
        federal["desc_ret"] = json!(tab(&RET_PISCOFINS, tp));
    }

    // IBS/CBS
    let ib = filho(inf, "IBSCBS");
    // producao: trib/gIBSCBS/(CST, cClassTrib); nt009: trib/(CST, cClassTrib, gIBSCBS?) -- NT 009 v1.01 item 2.16
    let trib = el(dps, "IBSCBS/valores/trib");
    let gib = filho(trib, "gIBSCBS");
    let de_trib = |c: &str| {
        let v = g(trib, c);
        if v.is_empty() {
            g(gib, c)
        } else {
            v
        }
    };
    let (mut cst, mut cclass, mut cindop) = ("-".to_string(), "-".to_string(), "-".to_string());
    if ib.is_some() && filho(dps, "IBSCBS").is_some() {
        cst = traco(&de_trib("CST"));
        cclass = traco(&de_trib("cClassTrib"));
        cindop = traco(&g(dps, "IBSCBS/cIndOp"));
    }
    let achou_loc = resolver(op, &g(ib, "cLocalidadeIncid"));
    let xl = g(ib, "xLocalidadeIncid");
    let x_loc = if xl.is_empty() {
        achou_loc.as_ref().map_or(String::new(), |a| a.0.clone())
    } else {
        xl
    };
    let uf_loc = achou_loc
        .as_ref()
        .map(|a| a.1.clone())
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| g(ib, "uf"));
    // a base do IBS/CBS desconta descIncond, o ajuste proprio dela (vCalcReeRepRes; no nt009 vCalcAjusteBCIBSCBS ou
    // vCalcAjusteBCLocImoveis), vISSQN, vPIS e vCOFINS; o ajuste do ISSQN (vCalcDR) nao entra (XSD, TCRTCValoresIBSCBS/vBC).
    // NT 008 v1.03, item 2.4.5: soma tambem o vAjusteBCIBSCBSComExt (pode ser negativo) e sai sem sinal.
    let excl = [
        z(v_desc_inc),
        z(d(vinf, "vISSQN")),
        z(d(ib, "valores/vCalcReeRepRes")),
        z(d(ib, "valores/vCalcAjusteBCIBSCBS")),
        z(d(ib, "valores/vCalcAjusteBCLocImoveis")),
        z(d(pc, "vPis")),
        z(d(pc, "vCofins")),
        z(d(dps, "valores/vAjusteBC/vAjusteBCIBSCBSComExt")),
    ]
    .into_iter()
    .fold(Dec(0), add);
    let excl = Dec(excl.0.abs());
    let p = |c: &str| percentual_ou_traco(d(ib, c), true);
    let ibscbs = json!({
        "cst_cclasstrib": valores_com_barra(&[cst, cclass]),
        "indop_local": valores_com_barra(&[cindop, traco(&g(ib, "cLocalidadeIncid")), traco(&x_loc), traco(&uf_loc)]),
        "exclusoes": moeda_ou_traco(Some(excl)),
        "bc": moeda_ou_traco(d(ib, "valores/vBC")),
        "red_aliq": valores_com_barra(&[p("valores/uf/pRedAliqUF"), p("valores/mun/pRedAliqMun"), p("valores/fed/pRedAliqCBS")]),
        "aliq_uf_mun": valores_com_barra(&[p("valores/uf/pIBSUF"), p("valores/mun/pIBSMun")]),
        "aliq_efet_mun": p("valores/mun/pAliqEfetMun"),
        "valor_mun": moeda_ou_traco(d(ib, "totCIBS/gIBS/gIBSMunTot/vIBSMun")),
        "aliq_efet_uf": p("valores/uf/pAliqEfetUF"),
        "valor_uf": moeda_ou_traco(d(ib, "totCIBS/gIBS/gIBSUFTot/vIBSUF")),
        "valor_ibs": moeda_ou_traco(d(ib, "totCIBS/gIBS/vIBSTot")),
        "aliq_cbs": p("valores/fed/pCBS"),
        "aliq_efet_cbs": p("valores/fed/pAliqEfetCBS"),
        "valor_cbs": moeda_ou_traco(d(ib, "totCIBS/gCBS/vCBS")),
    });

    // NT 008 v1.03, item 2.1.11 e 2.4.5: bloco SIMPLES NACIONAL; suprimido para o nao optante (item 2.3.3, nota 5) e,
    // por coerencia, sem opSimpNac. A 2a linha (gTribSN) sai sem dado nenhum (nota 6). Campos ainda fora do XSD 1.02.
    let op_sn = int(dps, "prest/regTrib/opSimpNac");
    let gsn = el(ib, "totCIBS/gTribSN");
    let linha_sn = ["pIBSSN", "vIBSSN", "pCBSSN", "vCBSSN"]
        .iter()
        .any(|c| d(gsn, c).is_some());
    let simples = if (2..=4).contains(&op_sn) {
        json!({
            "visivel": true,
            "receita_bruta": moeda_ou_traco(d(ib, "valores/vReceitaBrutaSN")),
            "aliq_ibs": percentual_ou_traco(d(gsn, "pIBSSN"), true),
            "valor_ibs": moeda_ou_traco(d(gsn, "vIBSSN")),
            "aliq_cbs": percentual_ou_traco(d(gsn, "pCBSSN"), true),
            "valor_cbs": moeda_ou_traco(d(gsn, "vCBSSN")),
            "linha_tributos": linha_sn,
        })
    } else {
        json!({"visivel": false})
    };

    // totais
    let soma = add(
        z(d(ib, "totCIBS/gIBS/vIBSTot")),
        z(d(ib, "totCIBS/gCBS/vCBS")),
    );
    let totais = json!({
        "valor_servico": moeda_ou_ausente(d(dps, "valores/vServPrest/vServ")),
        "desconto_incond": moeda_ou_traco(v_desc_inc),
        "desconto_cond": moeda_ou_traco(d(dps, "valores/vDescCondIncond/vDescCond")),
        "retencoes": moeda_ou_traco(d(vinf, "vTotalRet")),
        "liquido": moeda_ou_ausente(d(vinf, "vLiq")),
        "ibscbs": if ib.is_none() || soma.0 == 0 { "-".into() } else { moeda(Some(soma)) },
        "liquido_ibscbs": if ib.is_none() { "-".into() } else { moeda_ou_traco(d(ib, "totCIBS/vTotNF")) },
    });

    let (inf_cont, resto) = texto_complementar(inf, dps, especial);
    let linha = linha_tributos(dps);
    // NT 009 v1.01 item 2.2: o finNFSe sai do IBSCBS para o infDPS, e 1/2 passam a credito/debito
    let (fin, tabela_fin) = match g(dps, "finNFSe") {
        f if !f.is_empty() => (f, &FIN_NFSE_NT009),
        _ => (g(dps, "IBSCBS/finNFSe"), &FIN_NFSE),
    };
    let item99 = ctrib.starts_with("99");
    let mut c = json!({
        "marca_dagua": marca,
        "especial": especial,
        "cabecalho": {
            "municipio": if item99 { String::new() } else { mun_emit },
            "uf": if item99 { String::new() } else { uf_emit },
            "ambiente_gerador": amb_ger(&g(inf, "ambGer")),
            "tipo_ambiente": tab(&TP_AMB, tpamb),
            "sem_validade": tpamb == 2,
        },
        "acesso": {
            "chave": traco(&chave), "qr_url": format!("{CONSULTA}{}", url_quote(&chave)),
            "numero": traco(&g(inf, "nNFSe")), "competencia": data(&g(dps, "dCompet")),
            "emissao_nfse": data_hora(&g(inf, "dhProc")), "numero_dps": traco(&g(dps, "nDPS")),
            "serie_dps": traco(&g(dps, "serie")), "emissao_dps": data_hora(&g(dps, "dhEmi")),
            "emitente": tab(&TP_EMIT, int(dps, "tpEmit")),
            "situacao": cstat(&g(inf, "cStat")),
            "finalidade": if !fin.is_empty() && fin.chars().all(|c| c.is_ascii_digit()) {
                tab(tabela_fin, fin.parse().unwrap_or(-1))
            } else { "-".into() },
        },
        "partes": {"prestador": prest, "tomador": tomador, "destinatario": destinatario, "intermediario": intermediario},
        "servico": servico, "municipal": municipal, "federal": federal, "ibscbs": ibscbs, "simples": simples,
        "totais": totais,
        "complementares": {
            "texto": compl_com_totais(&inf_cont, None, &resto, &linha), "linha_tributos": linha,
            "inf_cont": inf_cont, "resto": resto,
        },
    });
    if especial {
        c["objeto"] = objeto(dps, op);
    }
    Ok(c)
}

/// Codifica em percentual (RFC 3986) tudo que nao e' letra, digito ou `_.-~`.
fn url_quote(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}
