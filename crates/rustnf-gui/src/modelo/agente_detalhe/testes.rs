// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::super::agente_pedidos::testes::{brasilia, pedido};
use super::*;

#[test]
fn a_frase_da_confirmacao_repete_o_que_vai_acontecer_em_producao() {
    let a = pedido("aguardando", "producao: vale de verdade", "x");
    assert_eq!(
        frase_da_confirmacao(&a),
        "Emitir a NFS-e de R$ 1.234,56 para Padaria Pao Quente (CNPJ 52.***.***/****-90) em PRODUÇÃO: vale de verdade."
    );
}

#[test]
fn em_producao_restrita_a_frase_diz_que_e_um_teste() {
    let a = pedido("aguardando", "producao restrita: teste", "x");
    let f = frase_da_confirmacao(&a);
    assert!(
        f.ends_with("em produção restrita: é um teste e não vale como nota."),
        "{f}"
    );
    assert!(!f.contains("PRODUÇÃO"), "{f}");
}

#[test]
fn cpf_mascarado_leva_o_rotulo_de_cpf_e_documento_ilegivel_nao_aparece() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.previa["cliente"]["documento"] = json!("123.***.***-09");
    assert!(frase_da_confirmacao(&a).contains("(CPF 123.***.***-09)"));
    a.previa["cliente"]["documento"] = json!("***");
    let f = frase_da_confirmacao(&a);
    assert!(f.contains("para Padaria Pao Quente em"), "{f}");
}

#[test]
fn a_frase_do_cancelamento_diz_a_nota_e_o_ambiente() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.acao = "cancelar_nfe".into();
    a.previa = json!({"documento": "cancelamento", "chave": "3".repeat(44)});
    assert_eq!(
        frase_da_confirmacao(&a),
        "Cancelar NF-e (chave 33333 33333 33333 33333 33333 33333 33333 33333 3333) em PRODUÇÃO: vale de verdade."
    );
}

#[test]
fn o_detalhe_traz_a_previa_em_blocos_sem_recalcular() {
    let a = pedido(
        "aguardando",
        "producao: vale de verdade",
        "assistente do Joao",
    );
    let d = DetalheDoPedido::de(&a, brasilia());
    assert_eq!(d.titulo, "Emitir NFS-e");
    assert!(d.producao);
    assert_eq!(d.ambiente, "Produção: vale de verdade");
    let titulos: Vec<&str> = d.blocos.iter().map(|b| b.titulo).collect();
    assert_eq!(
        titulos,
        [
            "Quem emite",
            "Cliente",
            "Serviço",
            "Valores",
            "Tributos que a conferência calculou",
            "Limites"
        ]
    );
    let valores = &d.blocos[3].linhas;
    assert_eq!(valores[0], ("Valor da nota".into(), "R$ 1.234,56".into()));
    let tributos = &d.blocos[4].linhas;
    assert!(
        tributos.contains(&("ISS: alíquota".into(), "2,00 %".into())),
        "{tributos:?}"
    );
    assert_eq!(d.pedido[0], ("Pedido".into(), "0123456789abcdef".into()));
    assert!(d.pedido[1].1.contains("assistente do Joao (declarado)"));
    assert_eq!(d.pedido[2].1, "30/11/2026 12:04");
    assert!(d.desfecho.is_empty());
}

#[test]
fn restrita_nao_tem_o_destaque_de_producao() {
    let a = pedido("aguardando", "producao restrita: teste", "x");
    let d = DetalheDoPedido::de(&a, brasilia());
    assert!(!d.producao);
    assert_eq!(
        d.ambiente,
        "Produção restrita: é um teste, não vale como nota"
    );
}

#[test]
fn pedido_recusado_mostra_quem_decidiu_e_o_motivo() {
    let mut a = pedido("recusado", "producao: vale de verdade", "x");
    a.motivo = Some("valor errado".into());
    a.decidido_por = Some("maria".into());
    a.decidido_em = Some("2026-11-30T16:00:00Z".into());
    let d = DetalheDoPedido::de(&a, brasilia());
    assert_eq!(
        d.desfecho,
        [
            (
                "Decidido por".to_string(),
                "maria (declarado), em 30/11/2026 13:00".to_string()
            ),
            ("Motivo da recusa".to_string(), "valor errado".to_string()),
        ]
    );
}

#[test]
fn nfe_mostra_os_itens_e_os_totais_da_conferencia() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.acao = "emitir_nfe".into();
    a.previa = json!({
        "documento": "NF-e (modelo 55)",
        "cliente": {"nome": "Maria", "documento": "123.***.***-09"},
        "itens": [{"descricao": "Cafe torrado", "quantidade": "2", "valor_unitario": "15.90"}],
        "valor_total": "31.80",
        "tributos": {"vProd": "31.80", "vNF": "31.80"},
        "avisos": [{"codigo": "x", "item": 1, "mensagem": "NCM sem descricao na tabela"}]
    });
    let d = DetalheDoPedido::de(&a, brasilia());
    let itens = d.blocos.iter().find(|b| b.titulo == "Itens").unwrap();
    assert_eq!(
        itens.linhas[0],
        ("Item 1".into(), "Cafe torrado 2 x R$ 15,90".into())
    );
    let trib = d
        .blocos
        .iter()
        .find(|b| b.titulo.starts_with("Tributos"))
        .unwrap();
    assert!(
        trib.linhas
            .contains(&("Total da nota".into(), "R$ 31,80".into())),
        "{trib:?}"
    );
    assert_eq!(d.avisos, ["NCM sem descricao na tabela"]);
    // com o IBS e a CBS por fora, o total e' o que o cliente paga, e o vNF diz o que e'
    a.previa["tributos"] = json!({"vProd": "31.80", "vNF": "31.80", "vNFTot": "34.54"});
    let d = DetalheDoPedido::de(&a, brasilia());
    let trib = (d.blocos.iter())
        .find(|b| b.titulo.starts_with("Tributos"))
        .unwrap();
    assert_eq!(
        trib.linhas[1..],
        [
            (
                "Total sem o IBS, a CBS e o Imposto Seletivo".to_string(),
                "R$ 31,80".to_string()
            ),
            ("Total da nota".into(), "R$ 34,54".into()),
        ]
    );
}

#[test]
fn a_segunda_confirmacao_diz_que_fica_no_registro() {
    let f = frase_do_acima_do_limite(
        "Limite de valor por nota: esta nota é de R$ 1.500,00 e o limite é R$ 1.000,00",
    );
    assert!(f.contains("fica registrado"), "{f}");
    assert!(f.starts_with("Limite de valor por nota"), "{f}");
}

#[test]
fn emitente_sem_nome_nem_documento_legivel_nao_ganha_bloco() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.previa["emitente"] = json!({"nome": "", "documento": "***"});
    let d = DetalheDoPedido::de(&a, brasilia());
    assert!(
        d.blocos.iter().all(|b| b.titulo != "Quem emite"),
        "{:?}",
        d.blocos
    );
}

#[test]
fn a_frase_da_manifestacao_e_da_inutilizacao_diz_o_que_vai_ser_feito() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.acao = "manifestar_recebida".into();
    a.previa = json!({"chave": "3".repeat(44), "tipo": "nao_realizada"});
    let f = frase_da_confirmacao(&a);
    assert!(f.contains("OPERAÇÃO NÃO REALIZADA"), "{f}");
    a.acao = "inutilizar_nfe".into();
    a.previa = json!({"serie": 1, "inicio": 10, "fim": 12});
    let f = frase_da_confirmacao(&a);
    assert!(f.contains("série 1, números 10 a 12"), "{f}");
}
