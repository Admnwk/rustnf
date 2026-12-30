// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os campos que o pedido JSON conhece, por caminho. Serve a duas coisas: apontar o campo que o pedido traz e a
//! montagem nao le (nome errado, maiuscula, campo que a montagem ainda nao tem) e listar o formato para a
//! documentacao (`docs/NFE_PEDIDO.md`, conferida por teste contra esta lista).

use serde_json::Value;

use super::esquema_grupos::{
    COBR, COMBUSTIVEL, COMPRA, EXPORTA, INF_INTERMED, MED, RASTRO, TRANSP,
};
use super::formato::{erro, Res};
use super::json::nota_de_json;
use super::modelo::Nota;

/// O que o campo pode trazer. Ausente, `null` e texto vazio valem em qualquer um: o campo nao veio.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Forma {
    /// Texto ou numero.
    Folha,
    /// `true` ou `false` (ou o texto): quem recusa outro valor e' a leitura.
    SimNao,
    Objeto,
    /// Lista de objetos.
    Lista,
    /// Lista de chaves de acesso, em texto: a chave em numero perde digito.
    Chaves,
    /// Lista de textos ou numeros.
    Textos,
    /// Quem confere a forma e' a leitura do proprio campo.
    Livre,
}

/// Um campo do pedido, com os filhos do objeto ou da lista de objetos.
pub(super) struct Campo {
    nome: &'static str,
    filhos: &'static [Campo],
    forma: Forma,
}

const fn campo(nome: &'static str, forma: Forma, filhos: &'static [Campo]) -> Campo {
    Campo {
        nome,
        filhos,
        forma,
    }
}

pub(super) const fn folha(nome: &'static str) -> Campo {
    campo(nome, Forma::Folha, &[])
}

const fn sim_nao(nome: &'static str) -> Campo {
    campo(nome, Forma::SimNao, &[])
}

pub(super) const fn obj(nome: &'static str, filhos: &'static [Campo]) -> Campo {
    campo(nome, Forma::Objeto, filhos)
}

pub(super) const fn lista(nome: &'static str, filhos: &'static [Campo]) -> Campo {
    campo(nome, Forma::Lista, filhos)
}

const fn chaves(nome: &'static str) -> Campo {
    campo(nome, Forma::Chaves, &[])
}

pub(super) const fn textos(nome: &'static str) -> Campo {
    campo(nome, Forma::Textos, &[])
}

/// Com `filhos`, o nome deles ainda se confere em [`campos_desconhecidos`].
const fn livre(nome: &'static str, filhos: &'static [Campo]) -> Campo {
    campo(nome, Forma::Livre, filhos)
}

const ENDERECO: &[Campo] = &[
    folha("logradouro"),
    folha("numero"),
    folha("bairro"),
    folha("cod_municipio"),
    folha("municipio"),
    folha("uf"),
    folha("cep"),
    folha("complemento"),
    folha("cod_pais"),
    folha("pais"),
    folha("fone"),
];

const LOCAL: &[Campo] = &[
    folha("documento"),
    obj("endereco", ENDERECO),
    folha("nome"),
    folha("email"),
    folha("ie"),
];

const EMIT: &[Campo] = &[
    folha("documento"),
    folha("nome"),
    obj("endereco", ENDERECO),
    folha("crt"),
    folha("ie"),
    folha("fantasia"),
    folha("iest"),
    folha("im"),
    folha("cnae"),
    folha("tp_regime_ibscbs"),
    folha("isuf"),
    sim_nao("produtor_rural"),
];

const DEST: &[Campo] = &[
    folha("documento"),
    folha("id_estrangeiro"),
    folha("nome"),
    obj("endereco", ENDERECO),
    folha("ind_ie_dest"),
    folha("ie"),
    folha("isuf"),
    folha("im"),
    folha("email"),
];

const ICMS: &[Campo] = &[
    folha("codigo"),
    folha("orig"),
    folha("mod_bc"),
    folha("vbc"),
    folha("p_red_bc"),
    folha("p_icms"),
    folha("v_icms"),
    folha("vbc_fcp"),
    folha("p_fcp"),
    folha("v_fcp"),
    folha("vbc_st_ret"),
    folha("p_st"),
    folha("v_icms_substituto"),
    folha("v_icms_st_ret"),
    folha("p_cred_sn"),
    folha("v_cred_icms_sn"),
    folha("mod_bc_st"),
    folha("p_mva_st"),
    folha("p_red_bc_st"),
    folha("vbc_st"),
    folha("p_icms_st"),
    folha("v_icms_st"),
    folha("vbc_fcp_st"),
    folha("p_fcp_st"),
    folha("v_fcp_st"),
    folha("v_icms_op"),
    folha("p_dif"),
    folha("v_icms_dif"),
    folha("p_fcp_dif"),
    folha("v_fcp_dif"),
    folha("v_fcp_efet"),
    folha("v_icms_deson"),
    folha("mot_des_icms"),
    folha("ind_deduz_deson"),
    folha("v_icms_st_deson"),
    folha("mot_des_icms_st"),
    sim_nao("partilha"),
    folha("p_bc_op"),
    folha("uf_st"),
    sim_nao("repasse"),
    folha("vbc_st_dest"),
    folha("v_icms_st_dest"),
    folha("vbc_fcp_st_ret"),
    folha("p_fcp_st_ret"),
    folha("v_fcp_st_ret"),
    folha("p_red_bc_efet"),
    folha("vbc_efet"),
    folha("p_icms_efet"),
    folha("v_icms_efet"),
    folha("c_benef_rbc"),
    folha("q_bc_mono"),
    folha("ad_rem_icms"),
    folha("v_icms_mono"),
    folha("q_bc_mono_reten"),
    folha("ad_rem_icms_reten"),
    folha("v_icms_mono_reten"),
    folha("p_red_ad_rem"),
    folha("mot_red_ad_rem"),
    folha("v_icms_mono_op"),
    folha("v_icms_mono_dif"),
    folha("q_bc_mono_ret"),
    folha("ad_rem_icms_ret"),
    folha("v_icms_mono_ret"),
];

const PIS_COFINS: &[Campo] = &[
    folha("cst"),
    folha("vbc"),
    folha("aliquota"),
    folha("valor"),
];

const IPI: &[Campo] = &[
    folha("cst"),
    folha("c_enq"),
    folha("vbc"),
    folha("aliquota"),
    folha("valor"),
];

const VEICULO: &[Campo] = &[
    folha("tp_op"),
    folha("chassi"),
    folha("c_cor"),
    folha("x_cor"),
    folha("pot"),
    folha("cilin"),
    folha("peso_l"),
    folha("peso_b"),
    folha("n_serie"),
    folha("tp_comb"),
    folha("n_motor"),
    folha("cmt"),
    folha("dist"),
    folha("ano_mod"),
    folha("ano_fab"),
    folha("tp_pint"),
    folha("tp_veic"),
    folha("esp_veic"),
    folha("vin"),
    folha("cond_veic"),
    folha("c_mod"),
    folha("c_cor_denatran"),
    folha("lota"),
    folha("tp_rest"),
];

const ICMS_UF_DEST: &[Campo] = &[
    folha("vbc"),
    folha("aliquota_interna"),
    folha("aliquota_inter"),
    folha("ano"),
    folha("fcp"),
    folha("vbc_uf_dest"),
];

const ALIQ: &[Campo] = &[folha("ibs_uf"), folha("ibs_mun"), folha("cbs")];
const ESTORNO: &[Campo] = &[folha("ibs"), folha("cbs"), folha("d_perda")];
const PV: &[Campo] = &[folha("p"), folha("v")];
const TRIB_PV: &[Campo] = &[obj("ibs_uf", PV), obj("ibs_mun", PV), obj("cbs", PV)];
const CRED_PRES_TRIB: &[Campo] = &[folha("p"), folha("cond_sus")];
const MONO_SUB: &[Campo] = &[
    folha("q"),
    folha("ad_rem"),
    folha("vbc"),
    folha("p_uf"),
    folha("p_mun"),
    folha("p"),
    folha("v"),
];
const MONO_TRIB: &[Campo] = &[
    obj("padrao", MONO_SUB),
    obj("reten", MONO_SUB),
    obj("ret", MONO_SUB),
    obj("pbio", MONO_SUB),
];

/// O `seletivo` do item e' a entrada do calculo do Imposto Seletivo ([`crate::reforma::seletivo::EntradaIS`]), menos o que
/// vem da nota.
const SELETIVO: &[Campo] = &[
    folha("cst"),
    folha("cclass_trib_is"),
    folha("base"),
    folha("p_is"),
    folha("q_trib"),
    folha("p_alcool"),
    folha("litros_alcool"),
    folha("cst_reg"),
    folha("cclass_trib_is_reg"),
    folha("ajuste_tolerancia"),
    folha("mes_ref"),
];

/// O `ibscbs` do item e' a entrada do calculo do IBS/CBS de mercadoria ([`crate::reforma::calculo::EntradaItem`]).
const IBSCBS: &[Campo] = &[
    folha("cst"),
    folha("cclass_trib"),
    folha("vbc"),
    folha("data"),
    obj("aliquotas", ALIQ),
    livre("publicadas", &[]),
    folha("simples_nacional"),
    // texto (o mesmo percentual nos tres entes) ou objeto com os tres
    obj("p_dif", ALIQ),
    folha("p_dev_cbs"),
    obj(
        "trib_regular",
        &[
            folha("cst"),
            folha("cclass_trib"),
            folha("ibs_uf"),
            folha("ibs_mun"),
            folha("cbs"),
        ],
    ),
    obj(
        "cred_pres",
        &[
            folha("c_cred_pres"),
            folha("vbc"),
            obj("ibs", CRED_PRES_TRIB),
            obj("cbs", CRED_PRES_TRIB),
            folha("declaracao_pagamento"),
            folha("sem_acento"),
        ],
    ),
    folha("deduz_cred_pres"),
    obj("estorno", ESTORNO),
    obj("mono", &[obj("ibs", MONO_TRIB), obj("cbs", MONO_TRIB)]),
    obj(
        "transf_cred",
        &[folha("compet_apur"), folha("ibs"), folha("cbs")],
    ),
    obj(
        "ajuste_compet",
        &[folha("compet_apur"), folha("ibs"), folha("cbs")],
    ),
    obj(
        "cred_pres_zfm",
        &[folha("compet_apur"), folha("tp"), folha("v")],
    ),
    folha("ind_doacao"),
    folha("tp_nf_debito"),
    obj(
        "compra_gov",
        &[folha("p_redutor"), folha("tp_ente"), obj("trib", TRIB_PV)],
    ),
    folha("validar_vigencia"),
    obj("trib_sn", &[obj("ibs", PV), obj("cbs", PV)]),
    folha("fin_nfe"),
    folha("tp_nf_credito"),
    folha("cbs_zero_alc_zfm"),
    folha("tp_amb"),
    folha("ano_ref_cabecalho"),
    folha("ano_ref_item"),
    folha("isuf_emit"),
    folha("crt2_sem_regime"),
    folha("bem_movel_usado"),
    obj("red_bc", &[folha("ibs"), folha("cbs")]),
    folha("ind_transicao_408"),
    obj(
        "ajuste_tolerancia",
        &[folha("ibs_uf"), folha("ibs_mun"), folha("cbs")],
    ),
];

const ITEM: &[Campo] = &[
    folha("codigo"),
    folha("descricao"),
    folha("ncm"),
    folha("cfop"),
    folha("unidade"),
    folha("quantidade"),
    folha("valor_unitario"),
    folha("preco_etiqueta"),
    obj("icms", ICMS),
    obj("pis", PIS_COFINS),
    obj("cofins", PIS_COFINS),
    folha("valor_produto"),
    folha("gtin"),
    folha("gtin_trib"),
    folha("unidade_trib"),
    folha("quantidade_trib"),
    folha("valor_unitario_trib"),
    folha("cest"),
    folha("cbenef"),
    folha("extipi"),
    folha("frete"),
    folha("seguro"),
    folha("desconto"),
    folha("outros"),
    folha("ind_tot"),
    obj("ipi", IPI),
    // a leitura do calculo confere a forma dele, e nenhum valor some calado la'
    livre("ibscbs", IBSCBS),
    obj("seletivo", SELETIVO),
    folha("v_tot_trib"),
    folha("inf_ad_prod"),
    folha("x_ped"),
    folha("n_item_ped"),
    livre("dfe_ref", &[]),
    livre("dfe_refs", &[]),
    obj(
        "fornecimento",
        &[folha("crt"), folha("tp_regime_ibscbs"), folha("emissao")],
    ),
    chaves("pag_antecipado"),
    folha("valor_unitario_liquido"),
    folha("valor_produto_liquido"),
    folha("ind_bem_movel_usado"),
    folha("c_ativ_sn"),
    folha("v_icms_previsto"),
    obj("icms_uf_dest", ICMS_UF_DEST),
    folha("difal_dispensado"),
    obj("veiculo", VEICULO),
    obj("combustivel", COMBUSTIVEL),
    obj("med", MED),
    lista("rastro", RASTRO),
];

const PAGAMENTO: &[Campo] = &[
    folha("t_pag"),
    folha("valor"),
    folha("ind_pag"),
    folha("x_pag"),
    obj(
        "cartao",
        &[
            folha("tp_integra"),
            folha("cnpj"),
            folha("t_band"),
            folha("c_aut"),
        ],
    ),
];

const NOTA: &[Campo] = &[
    folha("modelo"),
    folha("serie"),
    folha("numero"),
    folha("emissao"),
    folha("nat_op"),
    folha("cmun_fg"),
    obj("emit", EMIT),
    lista("itens", ITEM),
    lista("pagamentos", PAGAMENTO),
    obj("dest", DEST),
    folha("tp_amb"),
    folha("tp_emis"),
    folha("tp_nf"),
    folha("id_dest"),
    folha("fin_nfe"),
    folha("ind_final"),
    folha("ind_pres"),
    folha("ind_intermed"),
    folha("tp_imp"),
    folha("proc_emi"),
    folha("ver_proc"),
    folha("codigo"),
    folha("saida"),
    folha("previsao_entrega"),
    folha("cmun_fg_ibs"),
    folha("dh_cont"),
    folha("x_just"),
    chaves("refs_nfe"),
    folha("troco"),
    folha("mod_frete"),
    folha("inf_ad_fisco"),
    folha("inf_cpl"),
    obj(
        "resp_tec",
        &[
            folha("cnpj"),
            folha("contato"),
            folha("email"),
            folha("fone"),
            folha("id_csrt"),
            folha("csrt"),
        ],
    ),
    sim_nao("remover_acento"),
    sim_nao("aviso_valor_comercial"),
    folha("tp_nf_debito"),
    folha("tp_nf_credito"),
    chaves("pag_antecipado"),
    obj(
        "compra_gov",
        &[
            folha("tp_ente"),
            folha("p_redutor"),
            folha("tp_oper"),
            chaves("refs"),
        ],
    ),
    folha("c_ind_op"),
    obj("retirada", LOCAL),
    obj("entrega", LOCAL),
    obj("transp", TRANSP),
    obj("cobr", COBR),
    obj("inf_intermed", INF_INTERMED),
    obj("exporta", EXPORTA),
    obj("compra", COMPRA),
    folha("regime_pis_cofins"),
];

fn achar(v: &Value, campos: &[Campo], caminho: &str, saida: &mut Vec<String>) {
    let Some(o) = v.as_object() else { return };
    for (chave, valor) in o {
        let aqui = if caminho.is_empty() {
            chave.clone()
        } else {
            format!("{caminho}.{chave}")
        };
        let Some(c) = campos.iter().find(|c| c.nome == chave) else {
            saida.push(aqui);
            continue;
        };
        if c.filhos.is_empty() {
            continue;
        }
        if c.forma == Forma::Lista {
            for (i, el) in valor.as_array().into_iter().flatten().enumerate() {
                achar(el, c.filhos, &format!("{aqui}[{}]", i + 1), saida);
            }
        } else {
            achar(valor, c.filhos, &aqui, saida);
        }
    }
}

/// Recusa o campo conhecido que veio numa forma que a leitura nao le: sem isto o valor sumia calado, e a nota saia sem a
/// chave referenciada, a duplicata ou a observacao que o pedido trazia. O campo desconhecido fica com
/// [`campos_desconhecidos`].
pub(super) fn conferir_forma(pedido: &Value) -> Res<()> {
    conferir_campos(pedido, NOTA, "")
}

fn conferir_campos(v: &Value, campos: &[Campo], caminho: &str) -> Res<()> {
    for (chave, valor) in v.as_object().into_iter().flatten() {
        let Some(c) = campos.iter().find(|c| c.nome == chave) else {
            continue;
        };
        if valor.is_null() || valor.as_str().is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        let aqui = if caminho.is_empty() {
            chave.clone()
        } else {
            format!("{caminho}.{chave}")
        };
        let itens = || valor.as_array().into_iter().flatten();
        let (certo, esperado) = match c.forma {
            Forma::Folha => (valor.is_string() || valor.is_number(), "texto ou numero"),
            Forma::SimNao | Forma::Livre => (true, ""),
            Forma::Objeto => (valor.is_object(), "um objeto"),
            Forma::Lista => (
                valor.is_array() && itens().all(Value::is_object),
                "uma lista de objetos",
            ),
            Forma::Chaves => (
                valor.is_array() && itens().all(Value::is_string),
                "uma lista de chaves de acesso em texto",
            ),
            Forma::Textos => (
                valor.is_array() && itens().all(|x| x.is_string() || x.is_number()),
                "uma lista de textos",
            ),
        };
        if !certo {
            return Err(erro(format!("{aqui}: esperado {esperado}"), c.nome));
        }
        match c.forma {
            Forma::Objeto => conferir_campos(valor, c.filhos, &aqui)?,
            Forma::Lista => {
                for (i, el) in itens().enumerate() {
                    conferir_campos(el, c.filhos, &format!("{aqui}[{}]", i + 1))?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Os campos do pedido que o leiaute da montagem nao conhece, por caminho (`itens[1].icms.cstt`), em ordem. Lista
/// vazia = o pedido so' traz campo conhecido. O pedido que nao e' objeto devolve lista vazia: quem diz esse erro e' a
/// leitura.
#[must_use]
pub fn campos_desconhecidos(pedido: &Value) -> Vec<String> {
    let mut saida = Vec::new();
    achar(pedido, NOTA, "", &mut saida);
    saida.sort();
    saida
}

/// Como [`nota_de_json`], mas recusa o pedido que traz campo desconhecido (modo estrito): o primeiro vai no `campo` do
/// erro e todos na mensagem.
///
/// # Errors
///
/// [`super::ErroMontagem`] pelo campo desconhecido ou por qualquer defeito de [`nota_de_json`].
pub fn nota_de_json_estrito(pedido: &Value) -> Res<Nota> {
    let achados = campos_desconhecidos(pedido);
    if let Some(primeiro) = achados.first() {
        return Err(erro(
            format!(
                "campo desconhecido no pedido: {} (confira o nome em docs/NFE_PEDIDO.md)",
                achados.join(", ")
            ),
            primeiro,
        ));
    }
    nota_de_json(pedido)
}

fn listar(campos: &[Campo], prefixo: &str, saida: &mut Vec<String>) {
    for c in campos {
        let nome = if prefixo.is_empty() {
            c.nome.to_string()
        } else {
            format!("{prefixo}.{}", c.nome)
        };
        saida.push(nome.clone());
        let base = if c.forma == Forma::Lista {
            format!("{nome}[]")
        } else {
            nome
        };
        listar(c.filhos, &base, saida);
    }
}

/// Todos os caminhos que o pedido conhece (`itens[].icms.codigo`), na ordem do leiaute. A documentacao do pedido tem
/// de citar cada um.
#[must_use]
pub fn campos_conhecidos() -> Vec<String> {
    let mut saida = Vec::new();
    listar(NOTA, "", &mut saida);
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn acha_o_campo_desconhecido_em_qualquer_nivel() {
        let p = json!({
            "numero": 1,
            "emitt": {},
            "emit": {"endereco": {"ufx": "SP"}, "crt": 3},
            "itens": [{"icms": {"codigo": "00"}}, {"icms": {"cstt": "00"}, "ibscbs": {"cst": "000", "cClassTrib": "1"}}],
            "dest": {"documento": "1"}
        });
        assert_eq!(
            campos_desconhecidos(&p),
            vec![
                "emit.endereco.ufx".to_string(),
                "emitt".to_string(),
                "itens[2].ibscbs.cClassTrib".to_string(),
                "itens[2].icms.cstt".to_string(),
            ]
        );
    }

    #[test]
    fn pedido_so_com_campo_conhecido_nao_tem_aviso() {
        let p = json!({"numero": 1, "emit": {"endereco": {"uf": "SP"}}, "itens": [{"ibscbs": {"publicadas": {"2027": {"x": 1}}}}]});
        assert!(campos_desconhecidos(&p).is_empty());
        assert!(campos_desconhecidos(&json!(3)).is_empty());
    }

    #[test]
    fn a_lista_de_campos_nao_repete_caminho() {
        let mut v = campos_conhecidos();
        let n = v.len();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), n);
        assert!(v.contains(&"itens[].icms.codigo".to_string()));
    }
}
