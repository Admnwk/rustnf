// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

pub(crate) fn brasilia() -> FixedOffset {
    FixedOffset::west_opt(3 * 3600).unwrap()
}

/// Um pedido como a aplicacao o guarda: a previa da NFS-e de R$ 1.234,56 para a Padaria.
pub(crate) fn pedido(estado: &str, ambiente: &str, solicitante: &str) -> Aguardando {
    serde_json::from_value(json!({
        "id": "0123456789abcdef",
        "acao": "emitir_nfse",
        "argumentos": {},
        "ambiente": ambiente,
        "previa": {
            "documento": "NFS-e (nota fiscal de servico)",
            "emitente": {"nome": "OFICINA DE TESTE LTDA", "documento": "11.***.***/****-81"},
            "cliente": {"nome": "Padaria Pao Quente", "documento": "52.***.***/****-90"},
            "servico": {"descricao": "Revisao geral", "codigo_tributacao_nacional": "140101"},
            "valores": {"servico": "1234.56"},
            "valor_total": "1234.56",
            "tributos": {"iss": {"tributacao": 1, "retencao": 1, "aliquota_percentual": "2.00"}},
            "limites": {"ja_saiu_hoje": "R$ 300,00", "notas_hoje": 2, "depois_desta_nota": "R$ 1534,56", "esta_nota_cabe": true}
        },
        "pediu": {"face": "mcp", "perfil": "preparar", "solicitante": solicitante},
        "criado_em": "2026-11-30T15:04:00Z",
        "valido_ate": "2026-12-01T15:04:00Z",
        "estado": estado
    }))
    .unwrap()
}

#[test]
fn a_linha_mostra_o_documento_mascarado_o_valor_e_a_validade_na_hora_local() {
    let a = pedido(
        "aguardando",
        "producao: vale de verdade",
        "assistente do Joao",
    );
    let l = LinhaDoPedido::de(&a, brasilia());
    assert_eq!(l.o_que, "Emitir NFS-e");
    assert_eq!(l.cliente, "Padaria Pao Quente");
    assert_eq!(
        l.documento, "52.***.***/****-90",
        "o CNPJ nunca aparece inteiro"
    );
    assert_eq!(l.valor, "R$ 1.234,56");
    assert_eq!(l.pedido_em, "30/11 12:04");
    assert_eq!(l.vence, "01/12 12:04");
    assert_eq!(l.nome, "assistente do Joao (declarado)");
    assert_eq!(l.via, "assistente de IA (MCP)");
    assert_eq!(l.situacao, SituacaoDoPedido::Aguardando);
    assert!(l.producao);
}

#[test]
fn ambiente_restrito_nao_e_producao_e_quem_nao_se_declarou_diz_isso() {
    let a = pedido("aguardando", "producao restrita: teste", "");
    let l = LinhaDoPedido::de(&a, brasilia());
    assert!(!l.producao);
    assert_eq!(l.nome, "sem nome informado");
}

#[test]
fn cada_estado_tem_a_sua_situacao_em_palavras() {
    for (estado, rotulo, aberto) in [
        ("aguardando", "Aguardando", true),
        ("executando", "Em andamento", true),
        ("confirmado", "Confirmado", false),
        ("recusado", "Recusado", false),
        ("expirado", "Expirado", false),
        ("falhou", "Falhou", false),
    ] {
        let l = LinhaDoPedido::de(&pedido(estado, "", "x"), brasilia());
        assert_eq!(l.situacao.rotulo(), rotulo);
        assert_eq!(l.situacao.em_aberto(), aberto, "{estado}");
    }
}

#[test]
fn o_que_espera_vem_primeiro_depois_os_decididos_do_mais_novo_ao_mais_antigo() {
    let mut v = Vec::new();
    for (id, estado, criado) in [
        ("a000000000000001", "confirmado", "2026-11-30T10:00:00Z"),
        ("a000000000000002", "aguardando", "2026-11-29T10:00:00Z"),
        ("a000000000000003", "recusado", "2026-11-30T11:00:00Z"),
        ("a000000000000004", "aguardando", "2026-11-30T09:00:00Z"),
        ("a000000000000005", "executando", "2026-11-30T08:00:00Z"),
    ] {
        let mut a = pedido(estado, "", "x");
        a.id = id.into();
        a.criado_em = criado.into();
        v.push(a);
    }
    let lista = ListaDePedidos::default().recarregada(&v, brasilia());
    let ordem: Vec<String> = (0..lista.quantas())
        .map(|i| lista.linha(i).unwrap().id.clone())
        .collect();
    assert_eq!(
        ordem,
        [
            "a000000000000004",
            "a000000000000005",
            "a000000000000002",
            "a000000000000003",
            "a000000000000001"
        ]
    );
    assert_eq!(lista.aguardando(), 2, "so' os que esperam contam no selo");
}

#[test]
fn a_busca_acha_pelo_cliente_e_pelo_valor_e_o_plural_esta_certo() {
    let mut v = vec![pedido("aguardando", "", "x")];
    let mut outro = pedido("recusado", "", "y");
    outro.id = "b000000000000002".into();
    outro.previa["cliente"]["nome"] = json!("Oficina Mecanica");
    v.push(outro);
    let mut lista = ListaDePedidos::default().recarregada(&v, brasilia());
    assert_eq!(lista.contagem(), "2 pedidos");
    lista.definir_busca("padaria");
    assert_eq!(lista.quantas(), 1);
    assert_eq!(lista.contagem(), "1 pedido de 2");
    lista.definir_busca("1.234,56");
    assert_eq!(lista.quantas(), 2);
    lista.definir_busca("nada disso");
    assert!(lista.sem_resultado());
    assert_eq!(lista.total(), 2);
}

#[test]
fn a_frase_da_espera_tem_o_plural_certo() {
    assert_eq!(
        resumo_da_espera(0),
        "Nenhum pedido do assistente esperando a sua confirmação"
    );
    assert_eq!(
        resumo_da_espera(1),
        "1 pedido do assistente esperando a sua confirmação"
    );
    assert_eq!(
        resumo_da_espera(3),
        "3 pedidos do assistente esperando a sua confirmação"
    );
}

#[test]
fn pedido_sem_cliente_fala_da_nota_que_ele_cancela() {
    let mut a = pedido("aguardando", "producao: vale de verdade", "x");
    a.acao = "cancelar_nfse".into();
    a.previa = json!({"documento": "cancelamento", "chave": format!("3550308{}", "1".repeat(43))});
    let l = LinhaDoPedido::de(&a, brasilia());
    assert_eq!(l.o_que, "Cancelar NFS-e");
    assert_eq!(l.cliente, "Nota 355030...111111");
    assert_eq!(l.valor, "");
}

#[test]
fn a_chave_curta_fica_como_esta() {
    assert_eq!(encurtar_chave("12345"), "12345");
    assert_eq!(encurtar_chave(&"9".repeat(50)), "999999...999999");
}
