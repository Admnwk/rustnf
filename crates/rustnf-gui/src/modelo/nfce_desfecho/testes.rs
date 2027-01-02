// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rustnf_app::nfce::{Emissao, Gravada, Pendente, Prazo};
use rustnf_app::notas::nfe::Registro;

use super::*;
use crate::modelo::nfe_emissao::testes::emitida;

fn gravada() -> Gravada {
    Gravada {
        chave: "35261011222333000181650010000000419000000019".into(),
        serie: "1".into(),
        numero: 41,
        prazo: "05/10/2026 23:59".into(),
        motivo: "a SEFAZ nao respondeu ao status do servico antes do envio",
        avisos: Vec::new(),
    }
}

fn pendente(offline: bool, prazo: Prazo, recusa: &str) -> Pendente {
    Pendente {
        registro: Registro {
            serie: "1".into(),
            numero: "41".into(),
            offline,
            recusa: recusa.into(),
            ..Registro::default()
        },
        prazo,
        limite: if offline {
            "05/10/2026 23:59".into()
        } else {
            String::new()
        },
    }
}

#[test]
fn a_off_line_diz_que_o_cupom_vale_e_o_prazo_vem_da_aplicacao() {
    let d = DesfechoCaixa::de(Ok(Emissao::Offline(Box::new(gravada()))));
    assert!(d.tem_cupom() && d.deixa_pendente());
    assert_eq!(d.titulo(), "NFC-e nº 41 emitida sem internet");
    let t = d.texto();
    assert!(t.contains("O cupom vale"), "{t}");
    assert!(t.contains("05/10/2026 23:59"), "{t}");
    assert!(!t.contains("rustnf nfce"), "nada de linha de comando: {t}");
}

#[test]
fn recusa_antes_de_enviar_diz_o_que_fazer_no_caixa_sem_passo_de_assistente() {
    let e = Erro::recusa(
        "nNF",
        "o numero 41 da serie 1 esta com uma NFC-e pendente (chave 35261011222333000181650010000000419000000019): retome os pendentes",
    );
    let d = DesfechoCaixa::do_erro(&e);
    let DesfechoCaixa::Recusada { pendencias } = &d else {
        panic!("{d:?}")
    };
    assert!(pendencias[0].como_resolver.contains("Fechar o caixa"));
    assert!(!d.texto().contains("passo"));
    assert!(!d.deixa_pendente() && !d.tem_cupom());
    let csc = DesfechoCaixa::do_erro(&Erro::Uso(
        "o QR Code versao 2 precisa do CSC e ele nao esta guardado neste ambiente".into(),
    ));
    assert!(
        csc.texto().contains("Configurações, NFC-e"),
        "{}",
        csc.texto()
    );
}

#[test]
fn sem_resposta_nunca_manda_emitir_de_novo() {
    let d = DesfechoCaixa::SemResposta {
        chave: "k".into(),
        numero: "7".into(),
        serie: "1".into(),
    };
    assert!(d.deixa_pendente() && !d.tem_cupom());
    assert!(d.texto().contains("Não emita outro cupom"));
    assert!(d.texto().contains("MESMA chave"));
}

#[test]
fn o_fechamento_conta_as_notas_e_diz_o_prazo_mais_curto() {
    assert!(aviso_do_fechamento(&[]).is_none());
    let l = vec![
        pendente(true, Prazo::Folga(7200), ""),
        pendente(false, Prazo::Sem, ""),
    ];
    let a = aviso_do_fechamento(&l).unwrap();
    assert!(a.starts_with("2 NFC-e para transmitir"), "{a}");
    assert!(a.contains("Transmita antes de 05/10/2026 23:59"), "{a}");
    let v = vec![pendente(true, Prazo::Vencido(60), "")];
    assert!(aviso_do_fechamento(&v).unwrap().contains("JÁ VENCEU"));
    let um = aviso_do_fechamento(&[pendente(false, Prazo::Sem, "")]).unwrap();
    assert!(um.starts_with("1 NFC-e"), "{um}");
}

#[test]
fn cada_pendente_tem_a_frase_do_seu_caso() {
    let f = |p: &Pendente| frase_do_pendente(p);
    assert!(f(&pendente(true, Prazo::Folga(7200), "")).contains("transmita até 05/10/2026 23:59"));
    assert!(f(&pendente(true, Prazo::AVencer(600), "")).contains("agora"));
    assert!(f(&pendente(true, Prazo::Vencido(600), "")).contains("VENCEU"));
    assert!(f(&pendente(false, Prazo::Sem, "")).contains("não emita outro cupom"));
    assert!(
        f(&pendente(true, Prazo::Folga(60), "cStat 778: NCM")).contains("recusou a transmissão")
    );
    assert!(f(&pendente(true, Prazo::Folga(60), "x")).contains("Corrigir esta venda"));
    let t = f(&pendente(
        true,
        Prazo::Folga(60),
        "cStat 206: NF-e inutilizada",
    ));
    assert!(t.contains("contador") && !t.contains("Corrigir"), "{t}");
    assert_eq!(
        rotulo_do_pendente(&pendente(true, Prazo::Sem, "")),
        "Sem internet (off-line)"
    );
    assert_eq!(
        rotulo_do_pendente(&pendente(false, Prazo::Sem, "")),
        "Sem resposta"
    );
}

/// A venda que ja tem nota: a recusa do segundo envio nao manda emitir de novo.
#[test]
fn a_venda_que_ja_tem_nota_nao_manda_emitir_de_novo() {
    for situacao in [
        "autorizada",
        "denegada",
        "cancelada",
        "pendente); ela ainda espera a resposta da SEFAZ: retome os pendentes para saber o desfecho",
    ] {
        let d = DesfechoCaixa::do_erro(&Erro::Conflito(format!(
            "esta chave de idempotencia ja emitiu a nota 5 da serie 1 (chave X, {situacao}): consulte-a em vez de emitir de novo"
        )));
        let DesfechoCaixa::Recusada { pendencias } = &d else {
            panic!("{d:?}");
        };
        let como = &pendencias[0].como_resolver;
        assert!(
            como.contains("segunda nota")
                && como.contains("Retomar")
                && !como.contains("nada saiu")
                && !como.contains("vender de novo")
                && !como.contains("emita"),
            "{como}"
        );
    }
}

/// A recusa que a pasta nao gravou: a nota segue pendente, e outro cupom seria outra nota da mesma venda.
#[test]
fn a_recusa_que_a_pasta_nao_gravou_manda_retomar() {
    let motivo = || "Rejeicao: recusada".to_string();
    let rejeitada = |cstat: &str| Desfecho::Rejeitada {
        cstat: cstat.into(),
        motivo: motivo(),
    };
    for desfecho in [rejeitada("778"), rejeitada("206")] {
        let e = emitida(desfecho.clone(), Some(Situacao::Pendente));
        let d = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(e))));
        assert!(matches!(d, DesfechoCaixa::RecusaSemGravar { .. }), "{d:?}");
        assert!(d.deixa_pendente() && d.encerra_a_venda() && d.chave().is_some());
        let t = d.texto();
        assert!(
            t.contains("use Retomar") && !t.contains("emita de novo") && !t.contains("livre"),
            "{t}"
        );
        // a que saiu da pasta segue como recusa comum
        let e = emitida(desfecho, None);
        let d = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(e))));
        assert!(!d.deixa_pendente(), "{d:?}");
    }
}

#[test]
fn a_recusa_e_a_denegacao_levam_a_orientacao_e_so_prometem_numero_livre_quando_e_corrigir() {
    let rejeitada = |cstat: &str, motivo: &str| DesfechoCaixa::Rejeitada {
        cstat: cstat.into(),
        motivo: motivo.into(),
        numero: "41".into(),
        guia: super::GuiaSefaz::de(cstat, motivo),
        corrigida: false,
    };
    let d = rejeitada("778", "Rejeicao: Informado NCM inexistente [nItem:1]");
    assert_eq!(
        d.guia().map(|g| g.onde.as_str()),
        Some("produto 1, NCM do produto")
    );
    let t = d.texto();
    assert!(
        t.contains("o número 41 continua livre") && !t.contains("Corrija"),
        "{t}"
    );
    let sem_guia = DesfechoCaixa::Rejeitada {
        cstat: "208".into(),
        motivo: "CNPJ do destinatario invalido".into(),
        numero: "41".into(),
        guia: None,
        corrigida: false,
    };
    assert!(sem_guia.texto().contains("Corrija o que a SEFAZ apontou"));

    // consumo indevido: enviar de novo e' o que a SEFAZ esta pedindo para nao fazer
    let t = rejeitada("656", "Rejeicao: Consumo Indevido")
        .da_correcao()
        .texto();
    assert!(
        t.contains("continua no cupom") && !t.contains("emita de novo"),
        "{t}"
    );

    // numero inutilizado: a venda nova sai com o seguinte; o cupom ja entregue nao troca de numero
    let nova = rejeitada("206", "Rejeicao: NF-e ja esta inutilizada");
    let t = nova.texto();
    assert!(t.contains("número seguinte") && !t.contains("livre"), "{t}");
    let t = nova.da_correcao().texto();
    assert!(
        t.contains("contador") && !t.contains("emita de novo"),
        "{t}"
    );

    // a correcao de uma nota recusada nao solta o numero, com ou sem orientacao
    for d in [
        rejeitada("778", "Rejeicao: Informado NCM inexistente [nItem:1]").da_correcao(),
        sem_guia.da_correcao(),
    ] {
        let t = d.texto();
        assert!(
            !t.contains("livre") && t.contains("nº 41 segue recusada"),
            "{t}"
        );
    }

    let d = rejeitada("656", "Rejeicao: Consumo Indevido");
    assert!(d.guia().is_some());
    let t = d.texto();
    assert!(
        !t.contains("continua livre") && t.contains("A venda continua no cupom"),
        "{t}"
    );

    let d = DesfechoCaixa::Denegada {
        motivo: "Uso Denegado.".into(),
        guia: super::GuiaSefaz::de("302", "Uso Denegado: Irregularidade fiscal do destinatario"),
    };
    assert!(d.guia().is_some());
    assert!(DesfechoCaixa::Offline {
        chave: String::new(),
        numero: "41".into(),
        serie: "1".into(),
        prazo: String::new(),
    }
    .guia()
    .is_none());
}

#[test]
fn a_denegada_enviada_leva_a_orientacao_do_codigo() {
    use rustnf::nfe::sefaz::Desfecho;
    let e = crate::modelo::nfe_emissao::testes::emitida(
        Desfecho::Denegada {
            cstat: "302".into(),
            motivo: "Uso Denegado: Irregularidade fiscal do destinatario".into(),
            protocolo: String::new(),
            nfe_proc: None,
        },
        Some(rustnf_app::notas::nfe::Situacao::Denegada),
    );
    let d = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(e))));
    assert!(matches!(d, DesfechoCaixa::Denegada { .. }), "{d:?}");
    assert!(d.guia().is_some_and(|g| !g.o_que_fazer.is_empty()), "{d:?}");
}

/// A off-line corrigida com o numero de outra nota (539): a janela diz que o cupom saiu da lista e onde ficou o XML dele.
#[test]
fn o_cupom_corrigido_com_o_numero_de_outra_diz_onde_ficou() {
    let mut e = emitida(
        Desfecho::NumeroJaUsado {
            motivo: "Duplicidade de NF-e com diferenca na Chave de Acesso".into(),
            chave_existente: None,
            situacao_existente: None,
        },
        None,
    );
    let comum = DesfechoCaixa::da_enviada(&e).texto();
    assert!(comum.contains("não saiu com este número"), "{comum}");
    e.chave = gravada().chave;
    let t = DesfechoCaixa::da_enviada(&e).texto();
    assert!(t.contains(&format!("recusadas/{}-NFe.xml", e.chave)), "{t}");
    // so' se ela saiu da pasta
    e.situacao = Some(rustnf_app::notas::nfe::Situacao::Autorizada);
    assert!(!DesfechoCaixa::da_enviada(&e).texto().contains("recusadas/"));
}

/// A SEFAZ autorizou e a pasta nao gravou: o caixa ve que a nota segue pendente, com a chave, e nao um sucesso limpo.
#[test]
fn a_autorizada_que_a_pasta_nao_gravou_avisa_no_caixa() {
    use rustnf::nfe::sefaz::Desfecho;
    use rustnf_app::notas::nfe::Situacao;
    let autorizada = || Desfecho::Autorizada {
        cstat: "100".into(),
        motivo: "Autorizado".into(),
        protocolo: "135260000000001".into(),
        nfe_proc: None,
    };
    for (situacao, avisa) in [(Situacao::Autorizada, false), (Situacao::Pendente, true)] {
        let e = emitida(autorizada(), Some(situacao));
        let chave = e.chave.clone();
        let texto = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(e)))).texto();
        assert_eq!(texto.contains(&chave), avisa, "{texto}");
        assert_eq!(texto.contains("Retomar"), avisa, "{texto}");
    }
    // corrigida: o cupom antigo esta com o cliente, e isso nao se perde
    let mut d = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(emitida(
        autorizada(),
        Some(Situacao::Pendente),
    )))));
    if let DesfechoCaixa::Autorizada { corrigida, .. } = &mut d {
        *corrigida = true;
    }
    assert!(d.texto().contains("no lugar do antigo"), "{}", d.texto());

    // a chave autorizada com outro conteudo: o cupom daqui nao sai
    let mut e = emitida(autorizada(), Some(Situacao::Autorizada));
    e.resultado.outro_conteudo = true;
    let d = DesfechoCaixa::de(Ok(Emissao::Enviada(Box::new(e.clone()))));
    // e a venda sai da tela: ficando nela, o caixa a emitiria de novo
    assert!(d.encerra_a_venda());
    assert!(
        !d.tem_cupom() && d.texto().contains("Não o entregue"),
        "{}",
        d.texto()
    );
    let d = crate::modelo::nfe_emissao::DesfechoNfeEmissao::de(Ok(e));
    let crate::modelo::nfe_emissao::DesfechoNfeEmissao::Autorizada {
        guardada, avisos, ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert!(!guardada && avisos[0].contains("OUTRO"), "{avisos:?}");
}

/// A nota que esperava a SEFAZ acabou por outro caminho: o aviso de transmitir nao fica, e so' quem segue esperando o mantem.
#[test]
fn o_registro_diz_como_a_nota_que_esperava_acabou() {
    let chave = gravada().chave;
    let r = |situacao, recusa: &str| Registro {
        chave: chave.clone(),
        numero: "41".into(),
        serie: "1".into(),
        situacao,
        recusa: recusa.into(),
        ..Registro::default()
    };
    for s in [Situacao::Pendente, Situacao::Epec] {
        assert_eq!(DesfechoCaixa::do_registro(&r(s, "")), None, "{s:?}");
    }
    let d = DesfechoCaixa::do_registro(&r(Situacao::Cancelada, "")).unwrap();
    assert_eq!(d.titulo(), "NFC-e nº 41 cancelada");
    let d = DesfechoCaixa::do_registro(&r(Situacao::Pendente, "778 - NCM inexistente")).unwrap();
    assert!(
        d.texto().contains("778") && d.texto().contains("Corrigir esta venda"),
        "{}",
        d.texto()
    );
    for d in [d, DesfechoCaixa::fora_da_lista(&chave)] {
        assert!(
            !d.deixa_pendente() && !d.tem_cupom() && d.chave().is_none(),
            "{d:?}"
        );
    }
    // a off-line (o cliente levou o cupom) e a normal nao se dizem do mesmo jeito
    let mut offline = chave.clone();
    offline.replace_range(25..35, "0000000419");
    let d = DesfechoCaixa::fora_da_lista(&offline);
    assert_eq!(d.titulo(), "NFC-e nº 41 fora da lista");
    assert!(d.texto().contains("não vale como nota"), "{}", d.texto());
    let mut normal = chave;
    normal.replace_range(25..35, "0000000411");
    let d = DesfechoCaixa::fora_da_lista(&normal);
    // a pasta pode ser outra: a tela nao afirma que a SEFAZ recusou, e da' a chave para conferir
    assert!(d.texto().contains("só se, ao retomar"), "{}", d.texto());
    assert!(
        d.texto().contains(normal.get(40..44).unwrap()),
        "{}",
        d.texto()
    );
}
