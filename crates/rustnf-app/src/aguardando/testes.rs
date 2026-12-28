// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::testes_comuns::PastaTemporaria;

fn agora() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-30T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn novo() -> Novo {
    Novo {
        acao: "emitir_nfse".into(),
        argumentos: json!({"valores": {"servico": "100.00"}}),
        ambiente: "homologacao".into(),
        emissor: json!({"documento": "11222333000181"}),
        previa: json!({"frase": "aguardando a confirmacao de uma pessoa"}),
        pediu: Origem {
            face: "mcp".into(),
            perfil: "preparar".into(),
            solicitante: "agente".into(),
        },
    }
}

#[test]
fn id_e_curto_aleatorio_e_sem_dado_de_pessoa() {
    let p = PastaTemporaria::nova("ag-id");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    let b = z.criar(novo(), 24, agora()).unwrap();
    assert_eq!(a.id.len(), 16);
    assert!(id_valido(&a.id));
    assert_ne!(a.id, b.id);
    assert!(p
        .caminho()
        .join("aguardando")
        .join(format!("{}.json", a.id))
        .exists());
}

#[test]
fn id_que_nao_e_do_programa_nao_vira_caminho() {
    let p = PastaTemporaria::nova("ag-caminho");
    let z = Armazem::abrir(p.caminho());
    for ruim in [
        "../x",
        "..\\x",
        "",
        "ABCDEF0123456789",
        "abc",
        "a1b2c3d4e5f6a7b8/",
    ] {
        assert!(
            matches!(z.ler(ruim, agora()), Err(Erro::Entrada(_))),
            "{ruim}"
        );
    }
}

#[test]
fn validade_vem_da_configuracao_e_vencido_expira() {
    let p = PastaTemporaria::nova("ag-validade");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 2, agora()).unwrap();
    assert_eq!(a.valido_ate, "2026-11-30T14:00:00Z");
    let (v, acabou) = z.ler(&a.id, agora() + Duration::hours(1)).unwrap();
    assert_eq!(v.estado, Estado::Aguardando);
    assert!(!acabou);
    let (v, acabou) = z.ler(&a.id, agora() + Duration::hours(2)).unwrap();
    assert_eq!(v.estado, Estado::Expirado);
    assert!(acabou);
    let (_, de_novo) = z.ler(&a.id, agora() + Duration::hours(3)).unwrap();
    assert!(!de_novo);
    let e = z
        .reservar(&a.id, "pessoa", false, agora() + Duration::hours(3))
        .unwrap_err();
    assert!(e.to_string().contains("expirou"), "{e}");
}

#[test]
fn so_uma_reserva_passa() {
    let p = PastaTemporaria::nova("ag-reserva");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    assert!(matches!(
        z.reservar(&a.id, "pessoa", false, agora()),
        Ok(Reserva::Nova(_))
    ));
    let e = z.reservar(&a.id, "pessoa", false, agora()).unwrap_err();
    assert!(e.to_string().contains("já está sendo confirmado"), "{e}");
    z.concluir(&a.id, json!({"ok": true}), Some("CHAVE".into()))
        .unwrap();
    let e = z.reservar(&a.id, "pessoa", false, agora()).unwrap_err();
    assert!(e.to_string().contains("já foi confirmado"), "{e}");
}

#[test]
fn reservas_em_paralelo_deixam_passar_uma() {
    let p = PastaTemporaria::nova("ag-paralelo");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    let ganhos: usize = std::thread::scope(|s| {
        let tarefas: Vec<_> = (0..8)
            .map(|_| s.spawn(|| z.reservar(&a.id, "pessoa", false, agora()).is_ok()))
            .collect();
        tarefas
            .into_iter()
            .map(|t| usize::from(t.join().unwrap()))
            .sum()
    });
    assert_eq!(ganhos, 1);
}

#[test]
fn recusado_nao_executa_e_guarda_motivo_e_quem() {
    let p = PastaTemporaria::nova("ag-recusa");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    let r = z.recusar(&a.id, "valor errado", "ana", agora()).unwrap();
    assert_eq!(r.estado, Estado::Recusado);
    assert_eq!(r.motivo.as_deref(), Some("valor errado"));
    assert_eq!(r.decidido_por.as_deref(), Some("ana"));
    let e = z.reservar(&a.id, "pessoa", false, agora()).unwrap_err();
    assert!(e.to_string().contains("recusado"), "{e}");
    assert!(z.recusar(&a.id, "de novo", "ana", agora()).is_err());
}

#[test]
fn queda_no_meio_repete_so_se_o_chamador_pode() {
    let p = PastaTemporaria::nova("ag-queda");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    z.reservar(&a.id, "pessoa", true, agora()).unwrap();
    let depois = agora() + Duration::minutes(ABANDONADO_MINUTOS + 1);
    assert!(matches!(
        z.reservar(&a.id, "pessoa", true, depois),
        Ok(Reserva::Repetida(_))
    ));
    // sem poder repetir: o pedido falha e diz o que conferir
    let b = z.criar(novo(), 24, agora()).unwrap();
    z.reservar(&b.id, "pessoa", false, agora()).unwrap();
    let e = z.reservar(&b.id, "pessoa", false, depois).unwrap_err();
    assert!(e.to_string().contains("interrompida"), "{e}");
    assert_eq!(z.ler(&b.id, depois).unwrap().0.estado, Estado::Falhou);
}

#[test]
fn falha_da_execucao_antiga_nao_desfaz_o_confirmado() {
    // a repeticao (apos ABANDONADO_MINUTOS) confirma; a execucao original termina depois com erro
    let p = PastaTemporaria::nova("ag-falha-tardia");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    z.reservar(&a.id, "pessoa", true, agora()).unwrap();
    let depois = agora() + Duration::minutes(ABANDONADO_MINUTOS + 1);
    assert!(matches!(
        z.reservar(&a.id, "pessoa", true, depois),
        Ok(Reserva::Repetida(_))
    ));
    z.concluir(&a.id, json!({"ok": true}), Some("CHAVE".into()))
        .unwrap();
    let f = z.falhar(&a.id, "sem resposta").unwrap();
    assert_eq!(f.estado, Estado::Confirmado);
    assert_eq!(f.documento.as_deref(), Some("CHAVE"));
    // a segunda conclusao tambem nao troca o resultado gravado
    let c = z
        .concluir(&a.id, json!({"ok": 2}), Some("OUTRA".into()))
        .unwrap();
    assert_eq!(c.documento.as_deref(), Some("CHAVE"));
    let e = z.reservar(&a.id, "pessoa", true, depois).unwrap_err();
    assert!(e.to_string().contains("já foi confirmado"), "{e}");
}

#[test]
fn conclusao_tardia_vence_a_interrupcao_suposta() {
    // sem poder repetir, a reserva atrasada marca `falhou`; a execucao original ainda emite e conclui
    let p = PastaTemporaria::nova("ag-conclusao-tardia");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    z.reservar(&a.id, "pessoa", false, agora()).unwrap();
    let depois = agora() + Duration::minutes(ABANDONADO_MINUTOS + 1);
    z.reservar(&a.id, "pessoa", false, depois).unwrap_err();
    let c = z
        .concluir(&a.id, json!({"ok": true}), Some("CHAVE".into()))
        .unwrap();
    assert_eq!(c.estado, Estado::Confirmado);
    assert!(c.erro.is_none());
}

#[test]
fn concluir_o_que_nunca_executou_e_recusado() {
    let p = PastaTemporaria::nova("ag-concluir-sem-reserva");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    assert!(z.concluir(&a.id, json!({}), None).is_err());
    let r = z.recusar(&a.id, "x", "p", agora()).unwrap();
    assert!(z.concluir(&r.id, json!({}), None).is_err());
    assert_eq!(z.falhar(&r.id, "x").unwrap().estado, Estado::Recusado);
}

#[test]
fn limpar_so_apaga_o_encerrado_e_antigo() {
    let p = PastaTemporaria::nova("ag-limpar");
    let z = Armazem::abrir(p.caminho());
    let esperando = z.criar(novo(), 168, agora()).unwrap();
    let executando = z.criar(novo(), 168, agora()).unwrap();
    z.reservar(&executando.id, "p", false, agora()).unwrap();
    let recusado = z.criar(novo(), 168, agora()).unwrap();
    z.recusar(&recusado.id, "x", "p", agora()).unwrap();
    let confirmado = z.criar(novo(), 168, agora()).unwrap();
    z.reservar(&confirmado.id, "p", false, agora()).unwrap();
    z.concluir(&confirmado.id, json!({}), None).unwrap();
    // 10 dias depois, limpar o de mais de 5 dias
    let n = z.limpar(5, agora() + Duration::days(10)).unwrap();
    // o `aguardando` venceu (168 h = 7 dias) e virou expirado: some junto com o recusado e o confirmado
    assert_eq!(n, 3);
    let (resto, _) = z.listar(agora() + Duration::days(10)).unwrap();
    let ids: Vec<_> = resto.iter().map(|a| a.id.as_str()).collect();
    assert!(ids.contains(&executando.id.as_str()));
    assert!(!ids.contains(&recusado.id.as_str()));
    assert!(!ids.contains(&confirmado.id.as_str()));
    // um aguardando ainda vigente nunca e' apagado
    let vigente = z.criar(novo(), 168, agora() + Duration::days(10)).unwrap();
    assert_eq!(z.limpar(0, agora() + Duration::days(10)).unwrap(), 0);
    assert_eq!(
        z.ler(&vigente.id, agora() + Duration::days(10))
            .unwrap()
            .0
            .estado,
        Estado::Aguardando
    );
    assert!(matches!(
        z.ler(&esperando.id, agora()),
        Err(Erro::NaoEncontrada(_))
    ));
}

/// Um pedido ilegivel nao some da lista calado: a lista recusa dizendo qual e'. Antes o pedido de R$ X simplesmente nao
/// aparecia mais.
#[test]
fn pedido_ilegivel_nao_some_da_lista_calado() {
    let p = PastaTemporaria::nova("aguardando-ilegivel");
    let z = Armazem::abrir(p.caminho());
    let a = z.criar(novo(), 24, agora()).unwrap();
    std::fs::write(
        p.caminho()
            .join("aguardando")
            .join(format!("{}.json", a.id)),
        "{ruim",
    )
    .unwrap();
    let e = z.listar(agora()).unwrap_err();
    assert!(e.to_string().contains(&a.id), "{e}");
    // a limpeza o poe de lado (guardado) e a lista volta
    assert_eq!(z.limpar(30, agora()).unwrap(), 1);
    assert!(z.listar(agora()).unwrap().0.is_empty());
    assert!(p
        .caminho()
        .join("aguardando")
        .join("ilegiveis")
        .join(format!("{}.json", a.id))
        .exists());
}
