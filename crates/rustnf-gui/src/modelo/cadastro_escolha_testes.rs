// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do caminho cadastro -> nota: o que a janela poe nos campos e' o que o pedido por referencia poe no pedido.

use rustnf_app::cadastros::referencias::{resolver_nfe, resolver_nfse};
use rustnf_app::cadastros::{Cadastros, Endereco, IbsCbsDoServico, Modo};
use serde_json::json;

use super::*;
use crate::modelo::pedido::montar_pedido;
use crate::modelo::pedido::testes::{config_do_caso, ctx_do_caso};
use crate::testes_comuns::PastaTemporaria;

fn padaria() -> Cliente {
    Cliente {
        apelido: "padaria".into(),
        documento: "11222333000181".into(),
        nome: "Padaria Pao Quente LTDA".into(),
        inscricao_municipal: "4455".into(),
        inscricao_estadual: "000180374400".into(),
        email: "contato@padaria.com.br".into(),
        telefone: "11988887777".into(),
        endereco: Some(Endereco {
            logradouro: "Rua das Flores".into(),
            numero: "100".into(),
            complemento: "Sala 2".into(),
            bairro: "Centro".into(),
            cmun: "3550308".into(),
            cep: "01001000".into(),
            municipio: "Sao Paulo".into(),
            uf: "SP".into(),
            ..Endereco::default()
        }),
        ..Cliente::default()
    }
}

fn maria_sem_endereco() -> Cliente {
    Cliente {
        apelido: "maria".into(),
        documento: "52998224725".into(),
        nome: "Maria de Ensaio".into(),
        ..Cliente::default()
    }
}

fn acme() -> Cliente {
    Cliente {
        apelido: "acme".into(),
        nome: "Acme Inc".into(),
        nif: "US-1".into(),
        endereco: Some(Endereco {
            pais: "US".into(),
            cidade: "New York".into(),
            ..Endereco::default()
        }),
        ..Cliente::default()
    }
}

fn consulta() -> Servico {
    Servico {
        codigo: "consulta".into(),
        descricao: "Consulta de rotina".into(),
        ctribnac: "040101".into(),
        cnbs: "123456789".into(),
        ctribmun: "001".into(),
        aliquota: "2.5".into(),
        valor: "150.00".into(),
        ibscbs: Some(IbsCbsDoServico {
            cind_op: "100301".into(),
            cst: "000".into(),
            cclass_trib: "000001".into(),
        }),
    }
}

#[test]
fn o_cliente_com_endereco_preenche_o_tomador_pela_mesma_conversao_do_pedido() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    let campos = cliente_para_nota(&padaria(), &mut d).unwrap();
    assert_eq!(campos.len(), 11);
    assert_eq!(d.tomador_documento, "11.222.333/0001-81");
    assert_eq!(d.tomador_nome, "Padaria Pao Quente LTDA");
    assert_eq!(d.tomador_im, "4455");
    assert_eq!(d.tomador_email, "contato@padaria.com.br");
    assert_eq!(d.tomador_fone, "(11) 98888-7777");
    assert_eq!(d.end_cep, "01001-000");
    assert_eq!(d.end_logradouro, "Rua das Flores");
    assert_eq!(d.end_complemento, "Sala 2");
    assert_eq!(d.end_municipio, "3550308");
    // o pedido que sai da janela traz o MESMO tomador que o pedido por referencia monta
    assert_eq!(montar_pedido(&d, &ctx)["tomador"], padaria().para_tomador());
}

#[test]
fn cliente_sem_endereco_e_com_cpf_tambem_batem_com_o_pedido_por_referencia() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    cliente_para_nota(&maria_sem_endereco(), &mut d).unwrap();
    assert_eq!(d.tomador_documento, "529.982.247-25");
    assert!(!d.tem_endereco());
    assert_eq!(
        montar_pedido(&d, &ctx)["tomador"],
        maria_sem_endereco().para_tomador()
    );
    // e o que o resolver da aplicacao entrega numa pasta de verdade
    let pasta = PastaTemporaria::nova("escolha-referencia");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    cad.gravar(padaria(), Modo::Criar).unwrap();
    cad.gravar(maria_sem_endereco(), Modo::Criar).unwrap();
    for (apelido, c) in [("padaria", padaria()), ("maria", maria_sem_endereco())] {
        let mut pedido = json!({"cliente": apelido});
        resolver_nfse(&mut pedido, Some(pasta.caminho()), &ctx.emitente).unwrap();
        let mut d = ctx.nota_nova();
        cliente_para_nota(&cad.resolver(apelido).unwrap(), &mut d).unwrap();
        assert_eq!(pedido["tomador"], montar_pedido(&d, &ctx)["tomador"]);
        assert_eq!(pedido["tomador"], c.para_tomador());
    }
}

#[test]
fn escolher_outro_cliente_nao_deixa_resto_do_anterior() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    cliente_para_nota(&padaria(), &mut d).unwrap();
    cliente_para_nota(&maria_sem_endereco(), &mut d).unwrap();
    assert_eq!(d.tomador_nome, "Maria de Ensaio");
    assert_eq!(d.tomador_email, "");
    assert_eq!(d.tomador_im, "");
    assert_eq!(d.tomador_fone, "");
    assert!(!d.tem_endereco());
    // a nota sem tomador passa a ter tomador
    let mut d = ctx.nota_nova();
    d.sem_tomador = true;
    cliente_para_nota(&padaria(), &mut d).unwrap();
    assert!(!d.sem_tomador);
}

#[test]
fn cliente_do_exterior_nao_cabe_na_nova_nota_e_nada_muda() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    d.definir(CampoNota::TomadorNome, "Quem estava digitado");
    let antes = d.clone();
    let e = cliente_para_nota(&acme(), &mut d).unwrap_err();
    assert!(e.contains("'acme' é do exterior"), "{e}");
    assert_eq!(d, antes);
    assert!(!troca_o_tomador_digitado(&acme(), &d));
}

#[test]
fn so_pergunta_antes_de_trocar_o_que_a_pessoa_digitou() {
    let ctx = ctx_do_caso();
    let vazio = ctx.nota_nova();
    assert!(!troca_o_tomador_digitado(&padaria(), &vazio));
    let mut d = ctx.nota_nova();
    d.definir(CampoNota::TomadorNome, "Outro nome");
    assert!(troca_o_tomador_digitado(&padaria(), &d));
    // so' o bairro digitado ja conta
    let mut d = ctx.nota_nova();
    d.definir(CampoNota::EnderecoBairro, "Algum bairro");
    assert!(troca_o_tomador_digitado(&padaria(), &d));
    // o mesmo cliente de novo: nao ha o que perder
    let mut d = ctx.nota_nova();
    cliente_para_nota(&padaria(), &mut d).unwrap();
    assert!(!troca_o_tomador_digitado(&padaria(), &d));
    assert!(troca_o_tomador_digitado(&maria_sem_endereco(), &d));
    // nota sem tomador: nada digitado a perder
    let mut d = ctx.nota_nova();
    d.sem_tomador = true;
    assert!(!troca_o_tomador_digitado(&padaria(), &d));
}

#[test]
fn o_servico_preenche_a_nota_pela_regra_do_pedido_por_referencia() {
    // ME/EPP com retencao pelo tomador: a aliquota do servico vai
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    d.retencao = 2;
    let feito = servico_para_nota(&consulta(), &mut d, &ctx.emitente);
    assert_eq!(d.descricao, "Consulta de rotina");
    assert_eq!(d.ctribnac, "04.01.01");
    assert_eq!(d.nbs, "1.2345.67.89");
    assert_eq!(d.ctribmun, "001");
    assert_eq!(d.valor_servico, "150,00");
    assert_eq!(d.aliquota_iss, "2,5");
    assert_eq!(
        (d.cind_op.as_str(), d.cclass_trib.as_str()),
        ("100301", "000001")
    );
    assert!(d.ibscbs_ativo);
    assert!(feito.avisos.is_empty());
    assert!(feito.campos.contains(&CampoNota::AliquotaIss));
    // sem retencao, a ME/EPP nao leva aliquota na DPS: a nota tambem nao a recebe
    let mut d = ctx.nota_nova();
    servico_para_nota(&consulta(), &mut d, &ctx.emitente);
    assert_eq!(d.aliquota_iss, "");
    assert_eq!(d.valor_servico, "150,00");
    // MEI nunca leva
    let mut config = config_do_caso();
    config.emitente.op_simples = 2;
    let mut d = ctx.nota_nova();
    d.retencao = 2;
    servico_para_nota(&consulta(), &mut d, &config.emitente);
    assert_eq!(d.aliquota_iss, "");
    // nao optante leva mesmo sem retencao
    config.emitente.op_simples = 1;
    let mut d = ctx.nota_nova();
    servico_para_nota(&consulta(), &mut d, &config.emitente);
    assert_eq!(d.aliquota_iss, "2,5");
}

#[test]
fn o_valor_e_a_aliquota_digitados_ficam() {
    let ctx = ctx_do_caso();
    let mut config = config_do_caso();
    config.emitente.op_simples = 1;
    let mut d = ctx.nota_nova();
    d.definir(CampoNota::ValorServico, "99,90");
    d.definir(CampoNota::AliquotaIss, "3");
    let feito = servico_para_nota(&consulta(), &mut d, &config.emitente);
    assert_eq!(d.valor_servico, "99,90");
    assert_eq!(d.aliquota_iss, "3");
    assert!(!feito.campos.contains(&CampoNota::ValorServico));
    assert!(!feito.campos.contains(&CampoNota::AliquotaIss));
    // o resto do servico vem
    assert_eq!(d.descricao, "Consulta de rotina");
}

#[test]
fn o_servico_da_nota_bate_com_o_pedido_por_referencia_da_aplicacao() {
    let ctx = ctx_do_caso();
    let pasta = PastaTemporaria::nova("escolha-servico");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().servicos();
    cad.gravar(consulta(), Modo::Criar).unwrap();
    for (op, retencao) in [(1_u8, 1_u8), (3, 1), (3, 2), (2, 2)] {
        let mut emitente = ctx.emitente.clone();
        emitente.op_simples = op;
        let mut pedido = json!({"servico": "consulta", "valores": {"municipal": {"tributacao": 1, "retencao": retencao}}});
        resolver_nfse(&mut pedido, Some(pasta.caminho()), &emitente).unwrap();
        let mut d = ctx.nota_nova();
        d.retencao = retencao;
        servico_para_nota(&consulta(), &mut d, &emitente);
        // a janela monta o pedido pelo regime do emitente em vigor
        let mut ctx2 = ctx.clone();
        ctx2.emitente = emitente.clone();
        let da_janela = montar_pedido(&d, &ctx2);
        let ctx_msg = format!("op_simples {op}, retencao {retencao}");
        for (a, b) in [
            (
                &da_janela["servico"]["descricao"],
                &pedido["servico"]["descricao"],
            ),
            (
                &da_janela["servico"]["ctribnac"],
                &pedido["servico"]["ctribnac"],
            ),
            (&da_janela["servico"]["cnbs"], &pedido["servico"]["cnbs"]),
            (
                &da_janela["servico"]["ctribmun"],
                &pedido["servico"]["ctribmun"],
            ),
            (
                &da_janela["valores"]["servico"],
                &pedido["valores"]["servico"],
            ),
            (
                &da_janela["ibscbs"]["cind_op"],
                &pedido["ibscbs"]["cind_op"],
            ),
            (&da_janela["ibscbs"]["cst"], &pedido["ibscbs"]["cst"]),
            (
                &da_janela["ibscbs"]["cclass_trib"],
                &pedido["ibscbs"]["cclass_trib"],
            ),
        ] {
            assert_eq!(a, b, "{ctx_msg}");
        }
        assert_eq!(
            da_janela["valores"]["municipal"].get("aliquota"),
            pedido["valores"]["municipal"].get("aliquota"),
            "{ctx_msg}"
        );
    }
}

#[test]
fn codigo_municipal_que_nao_cabe_na_nota_nao_e_cortado_calado() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    let mut s = consulta();
    s.ctribmun = "ABC-1234".into();
    let feito = servico_para_nota(&s, &mut d, &ctx.emitente);
    assert_eq!(d.ctribmun, "");
    assert_eq!(feito.avisos.len(), 1);
    assert!(
        feito.avisos[0].contains("'ABC-1234') não cabe na nota"),
        "{:?}",
        feito.avisos
    );
}

#[test]
fn trocar_de_servico_limpa_o_que_era_do_anterior() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    servico_para_nota(&consulta(), &mut d, &ctx.emitente);
    let simples = Servico {
        codigo: "revisao".into(),
        descricao: "Revisao periodica".into(),
        ctribnac: "140101".into(),
        ..Servico::default()
    };
    assert!(troca_o_servico_digitado(&simples, &d, &ctx.emitente));
    servico_para_nota(&simples, &mut d, &ctx.emitente);
    assert_eq!(d.descricao, "Revisao periodica");
    assert_eq!(d.nbs, "");
    assert_eq!(d.cind_op, "");
    assert_eq!(d.cclass_trib, "");
    assert_eq!(d.ctribmun, "");
    // o mesmo servico de novo, ou a nota vazia: nao pergunta
    assert!(!troca_o_servico_digitado(&simples, &d, &ctx.emitente));
    assert!(!troca_o_servico_digitado(
        &simples,
        &ctx.nota_nova(),
        &ctx.emitente
    ));
}

#[test]
fn o_cliente_da_nfe_vem_pela_conversao_do_pedido_e_o_indicador_vira_a_escolha() {
    let mut d = DadosNfe::default();
    let campos = cliente_para_nfe(&padaria(), &mut d).unwrap();
    assert_eq!(campos.len(), 10);
    assert_eq!(d.documento, "11222333000181");
    assert_eq!(d.nome, "Padaria Pao Quente LTDA");
    assert_eq!(d.ie, "000180374400");
    assert_eq!(d.cep, "01001000");
    assert_eq!(d.cod_municipio, "3550308");
    assert_eq!(d.contribuinte, Some(Contribuinte::ComIe));
    // isento e nao contribuinte
    let mut isento = padaria();
    isento.inscricao_estadual = "ISENTO".into();
    cliente_para_nfe(&isento, &mut d).unwrap();
    assert_eq!(d.contribuinte, Some(Contribuinte::Isento));
    assert_eq!(d.ie, "");
    cliente_para_nfe(&maria_sem_endereco(), &mut d).unwrap();
    assert_eq!(d.contribuinte, Some(Contribuinte::Nao));
    assert_eq!(d.cep, "");
    assert_eq!(d.email, "");
    // a mesma conversao do pedido por referencia
    let pasta = PastaTemporaria::nova("escolha-nfe");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    cad.gravar(padaria(), Modo::Criar).unwrap();
    let mut pedido = json!({"cliente": "padaria"});
    resolver_nfe(&mut pedido, Some(pasta.caminho()), 55).unwrap();
    let dest = &pedido["dest"];
    let mut d = DadosNfe::default();
    cliente_para_nfe(&padaria(), &mut d).unwrap();
    assert_eq!(dest["documento"], d.documento);
    assert_eq!(dest["nome"], d.nome);
    assert_eq!(dest["ie"], d.ie);
    assert_eq!(dest["ind_ie_dest"], d.contribuinte.unwrap().ind_ie_dest());
    assert_eq!(dest["endereco"]["cod_municipio"], d.cod_municipio);
    assert_eq!(dest["endereco"]["cep"], d.cep);
}

#[test]
fn cliente_do_exterior_na_nfe_e_recusado_em_palavras_sem_preencher_pela_metade() {
    let mut d = DadosNfe {
        nome: "Digitado".into(),
        ..DadosNfe::default()
    };
    let antes = d.clone();
    let e = cliente_para_nfe(&acme(), &mut d).unwrap_err();
    assert!(e.contains("'acme' é do exterior"), "{e}");
    assert!(e.contains("a Nova NF-e"), "{e}");
    assert_eq!(d, antes);
}

#[test]
fn so_pergunta_na_nfe_quando_o_cliente_digitado_mudaria() {
    let mut d = DadosNfe::default();
    assert!(!troca_o_cliente_digitado(&padaria(), &d));
    CampoNova::Nome.definir(&mut d, "Outro");
    assert!(troca_o_cliente_digitado(&padaria(), &d));
    let mut d = DadosNfe::default();
    cliente_para_nfe(&padaria(), &mut d).unwrap();
    assert!(!troca_o_cliente_digitado(&padaria(), &d));
    // so' a escolha de contribuinte ja conta como digitado
    let d = DadosNfe {
        contribuinte: Some(Contribuinte::Nao),
        ..DadosNfe::default()
    };
    assert!(troca_o_cliente_digitado(&padaria(), &d));
}

#[test]
fn guardar_como_cliente_leva_o_que_esta_na_nota_e_sugere_o_apelido() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    cliente_para_nota(&padaria(), &mut d).unwrap();
    let f = cliente_da_nota(&d);
    assert_eq!(f.texto(CampoCliente::Apelido), "Padaria Pao Quente");
    let c = f.para_cliente();
    assert_eq!(c.documento, "11.222.333/0001-81");
    assert_eq!(c.nome, "Padaria Pao Quente LTDA");
    assert_eq!(c.email, "contato@padaria.com.br");
    let e = c.endereco.unwrap();
    assert_eq!((e.cmun.as_str(), e.cep.as_str()), ("3550308", "01001-000"));
    assert_eq!(e.uf, "SP");
    // e grava, pela conferencia do cadastro
    let pasta = PastaTemporaria::nova("escolha-guardar");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let gravado = cad.gravar(f.para_cliente(), Modo::Criar).unwrap();
    assert_eq!(gravado.documento, "11222333000181");
    assert_eq!(gravado.telefone, "11988887777");
}

#[test]
fn guardar_como_servico_leva_a_descricao_e_os_codigos_da_nota() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    servico_para_nota(&consulta(), &mut d, &ctx.emitente);
    let f = servico_da_nota(&d);
    assert_eq!(f.texto(CampoServico::Codigo), "Consulta de rotina");
    assert_eq!(f.texto(CampoServico::Descricao), "Consulta de rotina");
    assert_eq!(f.texto(CampoServico::Ctribnac), "04.01.01");
    assert_eq!(f.texto(CampoServico::Valor), "150,00");
    let pasta = PastaTemporaria::nova("escolha-guardar-servico");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().servicos();
    let g = cad.gravar(f.para_servico(), Modo::Criar).unwrap();
    assert_eq!(g.valor, "150.00");
    assert_eq!(g.ibscbs.unwrap().cclass_trib, "000001");
}

#[test]
fn guardar_o_cliente_da_nfe_leva_o_indicador_e_a_inscricao() {
    let mut d = DadosNfe::default();
    cliente_para_nfe(&padaria(), &mut d).unwrap();
    let f = cliente_da_nfe(&d);
    assert_eq!(f.texto(CampoCliente::InscricaoEstadual), "000180374400");
    assert_eq!(f.indicador_ie, Some(1));
    assert_eq!(f.texto(CampoCliente::Apelido), "Padaria Pao Quente");
    let pasta = PastaTemporaria::nova("escolha-guardar-nfe");
    let cad = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let g = cad.gravar(f.para_cliente(), Modo::Criar).unwrap();
    assert_eq!(g.indicador_ie, Some(1));
    assert_eq!(g.endereco.unwrap().uf, "SP");
}

/// O telefone com o codigo do pais vai inteiro do cadastro ao pedido: cortado, ele era o telefone de outra pessoa.
#[test]
fn o_telefone_com_o_codigo_do_pais_vai_inteiro() {
    let ctx = ctx_do_caso();
    let mut d = ctx.nota_nova();
    let c = Cliente {
        telefone: "5511988887777".into(),
        ..padaria()
    };
    cliente_para_nota(&c, &mut d).unwrap();
    assert_eq!(d.tomador_fone, "+5511988887777");
    assert_eq!(montar_pedido(&d, &ctx)["tomador"]["fone"], "5511988887777");
    let do_fone = |d: &DadosNota| {
        crate::modelo::conferencia::do_preenchimento(d, &ctx)
            .into_iter()
            .find(|p| p.campo == Some(CampoNota::TomadorFone))
            .map(|p| p.mensagem)
    };
    assert_eq!(do_fone(&d), None);
    // dois telefones no mesmo campo: recusa, e nao fica com o primeiro
    d.definir(CampoNota::TomadorFone, "11988887777 / 1133334444");
    assert!(
        do_fone(&d).is_some_and(|m| m.contains("demais")),
        "{}",
        d.tomador_fone
    );
}
