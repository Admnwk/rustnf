// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Uma sequencia por ambiente, e o `estado.json` de antes (uma so' para os dois) separado sem repetir nem perder numero.

use super::testes::{chave, registro};
use super::*;
use crate::testes_comuns::PastaTemporaria;

const PROD: Ambiente = Ambiente::Producao;
const HOM: Ambiente = Ambiente::Homologacao;

fn abrir(rotulo: &str) -> (PastaTemporaria, NotasNfe) {
    let p = PastaTemporaria::nova(rotulo);
    let n = NotasNfe::abrir(p.caminho().join("notas")).unwrap();
    (p, n)
}

fn nota(ambiente: Ambiente, numero: u64) -> Registro {
    let (texto, cnf) = match ambiente {
        PROD => ("producao", 45_812_120),
        HOM => ("homologacao", 34_712_120),
    };
    Registro {
        chave: chave(1, numero, cnf + numero),
        ambiente: texto.into(),
        numero: numero.to_string(),
        situacao: Situacao::Autorizada,
        ..registro(1, 1)
    }
}

fn autorizar(n: &NotasNfe, r: &Registro) {
    n.guardar_pendente(r, "<NFe/>").unwrap();
    n.concluir(&r.chave, Situacao::Autorizada, None, "1", "100")
        .unwrap();
}

/// A pasta como a versao anterior a deixou: as notas, as faixas e o estado de uma sequencia so'.
fn pasta_de_antes(n: &NotasNfe, notas: Vec<Registro>, ultimo: u64, base: u64) {
    let indice = Indice {
        versao: 1,
        notas,
        inutilizacoes: Vec::new(),
    };
    gravar_json(&n.pasta().join("indice.json"), &indice).unwrap();
    let bases = if base == 0 {
        String::new()
    } else {
        format!("\"1\":{base}")
    };
    std::fs::write(
        n.pasta().join("estado.json"),
        format!("{{\"versao\":1,\"series\":{{\"1\":{ultimo}}},\"bases\":{{{bases}}}}}"),
    )
    .unwrap();
}

#[test]
fn nota_de_teste_nao_gasta_numero_da_producao() {
    let (_p, n) = abrir("num-ambientes");
    for i in 1..=3 {
        autorizar(&n, &nota(HOM, i));
    }
    assert_eq!(n.proximo_numero(PROD, "1").unwrap(), 1);
    assert_eq!(n.proximo_numero(HOM, "1").unwrap(), 4);
    assert_eq!(n.ocupante(PROD, "1", 2).unwrap(), None);
    // o mesmo numero nos dois ambientes convive, e cada um segue a sua conta
    autorizar(&n, &nota(PROD, 1));
    assert_eq!(n.proximo_numero(PROD, "1").unwrap(), 2);
    assert_eq!(n.proximo_numero(HOM, "1").unwrap(), 4);
    // a pendente de teste tambem nao reserva numero da producao
    n.guardar_pendente(&nota(HOM, 9), "<NFe/>").unwrap();
    assert_eq!(n.proximo_numero(PROD, "1").unwrap(), 2);
    // o proximo definido, o 539 e os pulados tambem sao de um ambiente so'
    n.definir_proximo(PROD, "1", 50).unwrap();
    n.consumir_numero(HOM, "1", 20).unwrap();
    assert_eq!(n.proximo_numero(PROD, "1").unwrap(), 50);
    assert_eq!(n.proximo_numero(HOM, "1").unwrap(), 21);
    assert!(n.pulados(PROD, "1").unwrap().is_empty());
    assert_eq!(n.pulados(HOM, "1").unwrap().len(), 16);
}

#[test]
fn a_mesma_chave_nos_dois_ambientes_nao_troca_uma_nota_pela_outra() {
    let (_p, n) = abrir("num-chave");
    let teste = nota(HOM, 1);
    n.guardar_pendente(&teste, "<NFe>teste</NFe>").unwrap();
    let vale = Registro {
        ambiente: "producao".into(),
        ..teste.clone()
    };
    assert_eq!(
        n.guardar_pendente(&vale, "<NFe>vale</NFe>").unwrap_err(),
        ErroNotas::NumeroNfeOcupado
    );
    assert_eq!(
        n.ler_assinada(&teste.chave).unwrap().unwrap(),
        "<NFe>teste</NFe>"
    );
}

#[test]
fn o_estado_de_antes_se_separa_sem_repetir_nem_perder_numero() {
    // (rotulo, notas, ultimo, base, proximo da producao, proximo da homologacao)
    let casos = [
        ("so-teste", vec![nota(HOM, 1), nota(HOM, 2)], 2, 0, 1, 3),
        (
            "producao-depois-do-teste",
            vec![nota(HOM, 1), nota(HOM, 2), nota(PROD, 3)],
            3,
            0,
            4,
            4,
        ),
        (
            "teste-depois-da-producao",
            vec![nota(PROD, 1), nota(PROD, 2), nota(HOM, 3)],
            3,
            0,
            3,
            4,
        ),
        // quem veio de outro sistema definiu o proximo: a producao nao volta para tras dele
        ("definido", vec![nota(HOM, 100)], 100, 99, 100, 101),
        ("so-definido", vec![], 99, 99, 100, 100),
        // de 1 a 5 ninguem diz de quem sao (a SEFAZ os tinha, 539): so' o 6, da nota de teste, volta a producao
        ("gasto-sem-nota", vec![nota(HOM, 6)], 6, 0, 6, 7),
        // o ultimo numero nao e' de nota nenhuma da pasta (539, ou indice refeito): fica gasto nos dois
        ("sem-explicacao", vec![nota(HOM, 3)], 7, 0, 8, 8),
    ];
    for (rotulo, notas, ultimo, base, producao, homologacao) in casos {
        let (_p, n) = abrir(&format!("num-{rotulo}"));
        pasta_de_antes(&n, notas, ultimo, base);
        let ver = |quando: &str| {
            assert_eq!(
                (
                    n.proximo_numero(PROD, "1").unwrap(),
                    n.proximo_numero(HOM, "1").unwrap()
                ),
                (producao, homologacao),
                "{rotulo}, {quando}"
            );
        };
        ver("so' lendo");
        // gravar outra coisa (uma nota de outra serie) separa o arquivo de vez, com o mesmo resultado
        let outra = Registro {
            chave: chave(2, 1, 87_654_321),
            ..registro(2, 1)
        };
        n.guardar_pendente(&outra, "<NFe/>").unwrap();
        ver("depois de gravar");
        let texto = std::fs::read_to_string(n.pasta().join("estado.json")).unwrap();
        assert!(texto.contains("\"versao\": 2"), "{rotulo}: {texto}");
        assert!(n.pulados(HOM, "1").unwrap().is_empty(), "{rotulo}");
        // e a conta nao anda sozinha: a nota de teste nova nao mexe na producao
        autorizar(&n, &nota(HOM, homologacao));
        assert_eq!(n.proximo_numero(PROD, "1").unwrap(), producao, "{rotulo}");
        assert_eq!(
            n.proximo_numero(HOM, "1").unwrap(),
            homologacao + 1,
            "{rotulo}"
        );
    }
}

fn faixa(ambiente: &str) -> Inutilizacao {
    Inutilizacao {
        id: "ID35261122233300018155001000000002000000003".into(),
        serie: "1".into(),
        inicio: 2,
        fim: 3,
        ano: "2026".into(),
        ambiente: ambiente.into(),
        protocolo: "9".into(),
        situacao: Situacao::Inutilizada,
    }
}

fn proc_inut(tp_amb: u8) -> String {
    format!("<ProcInutNFe><inutNFe><infInut Id=\"ID35261122233300018155001000000002000000003\"><tpAmb>{tp_amb}</tpAmb></infInut></inutNFe><nProt>9</nProt></ProcInutNFe>")
}

#[test]
fn a_mesma_faixa_inutilizada_nos_dois_ambientes_fica_com_os_dois_arquivos() {
    let (_p, n) = abrir("num-faixas");
    let dir = n.pasta().join("inutilizacao/2026");
    // a de homologacao que a versao anterior guardou: sem o ambiente no indice e com o nome da de producao
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1-2-3-procInutNFe.xml"), proc_inut(2)).unwrap();
    let mut antiga = serde_json::to_value(faixa("")).unwrap();
    antiga.as_object_mut().unwrap().remove("ambiente");
    std::fs::write(
        n.pasta().join("indice.json"),
        serde_json::json!({"versao": 1, "notas": [], "inutilizacoes": [antiga]}).to_string(),
    )
    .unwrap();
    assert_eq!(
        n.ocupante(HOM, "1", 2).unwrap(),
        Some(Ocupante::Inutilizada)
    );
    assert_eq!(n.ocupante(PROD, "1", 2).unwrap(), None);
    assert_eq!(n.proximo_numero(PROD, "1").unwrap(), 1);

    n.guardar_inutilizacao(&faixa("producao"), &proc_inut(1))
        .unwrap();
    let conferir = |n: &NotasNfe| {
        let mut a: Vec<String> = n
            .inutilizacoes()
            .unwrap()
            .into_iter()
            .map(|i| i.ambiente)
            .collect();
        a.sort();
        assert_eq!(a, ["homologacao", "producao"]);
    };
    conferir(&n);
    for (nome, tp) in [
        ("1-2-3-procInutNFe.xml", 1),
        ("1-2-3-homologacao-procInutNFe.xml", 2),
    ] {
        assert_eq!(
            std::fs::read_to_string(dir.join(nome)).unwrap(),
            proc_inut(tp)
        );
    }
    // o indice refeito dos arquivos diz o mesmo
    n.reindexar().unwrap();
    conferir(&n);
}

/// A queda entre o arquivo da faixa de teste mudar de nome e o da producao ser gravado nao faz a de teste valer.
#[test]
fn a_faixa_de_teste_que_mudou_de_nome_continua_de_teste() {
    let (_p, n) = abrir("num-faixa-queda");
    let dir = n.pasta().join("inutilizacao/2026");
    std::fs::create_dir_all(&dir).unwrap();
    let caminho = dir.join("1-2-3-procInutNFe.xml");
    std::fs::write(&caminho, proc_inut(2)).unwrap();
    let mut antiga = serde_json::to_value(faixa("")).unwrap();
    antiga.as_object_mut().unwrap().remove("ambiente");
    std::fs::write(
        n.pasta().join("indice.json"),
        serde_json::json!({"versao": 1, "notas": [], "inutilizacoes": [antiga]}).to_string(),
    )
    .unwrap();
    n.abrir_lugar_para_a_faixa(&caminho, "2026", "1", &faixa("producao"))
        .unwrap();
    assert!(!caminho.is_file());
    assert_eq!(n.ocupante(PROD, "1", 2).unwrap(), None);
    assert_eq!(
        n.ocupante(HOM, "1", 2).unwrap(),
        Some(Ocupante::Inutilizada)
    );
}

/// O XML da faixa de antes nao se leu agora: o numero conta como gasto na producao, mas isso nao se grava como certo.
#[test]
fn a_faixa_sem_o_xml_nao_vira_de_producao_para_sempre() {
    let (_p, n) = abrir("num-faixa-sem-xml");
    let dir = n.pasta().join("inutilizacao/2026");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        n.pasta().join("indice.json"),
        serde_json::json!({"versao": 1, "notas": [], "inutilizacoes": [faixa("")]}).to_string(),
    )
    .unwrap();
    assert_eq!(
        n.ocupante(PROD, "1", 2).unwrap(),
        Some(Ocupante::Inutilizada)
    );
    autorizar(&n, &nota(PROD, 9));
    std::fs::write(dir.join("1-2-3-procInutNFe.xml"), proc_inut(2)).unwrap();
    assert_eq!(n.ocupante(PROD, "1", 2).unwrap(), None);
    assert_eq!(
        n.ocupante(HOM, "1", 2).unwrap(),
        Some(Ocupante::Inutilizada)
    );
}

/// Quem emite cupom tem dezenas de milhares de notas na serie, e a API responde a pergunta com o servidor atendendo os outros.
#[test]
fn os_pulados_de_uma_serie_cheia_saem_numa_passada() {
    const ULTIMO: u64 = 30_000;
    let (_p, n) = abrir("numeracao-cheia");
    let notas = (1..=ULTIMO)
        .filter(|i| i % 10_000 != 5)
        .map(|i| Registro {
            numero: i.to_string(),
            ambiente: "producao".into(),
            situacao: Situacao::Autorizada,
            ..registro(1, 1)
        })
        .collect();
    let faixa = Inutilizacao {
        serie: "1".into(),
        inicio: 10_005,
        fim: 10_005,
        ambiente: "producao".into(),
        id: String::new(),
        ano: "26".into(),
        protocolo: "135260000000009".into(),
        situacao: Situacao::Inutilizada,
    };
    let indice = Indice {
        versao: 1,
        notas,
        inutilizacoes: vec![faixa],
    };
    gravar_json(&n.pasta().join("indice.json"), &indice).unwrap();
    let antes = std::time::Instant::now();
    assert_eq!(n.pulados(PROD, "1").unwrap(), [5, 20_005]);
    // numero a numero eram 450 milhoes de comparacoes
    assert!(antes.elapsed().as_secs() < 20, "{:?}", antes.elapsed());
}

/// O `estado.json` de uma versao mais nova se recusa; regravado aqui, o que ela guardou sumiria.
#[test]
fn o_estado_de_versao_mais_nova_e_recusado() {
    let p = PastaTemporaria::nova("nfe-estado-novo");
    let notas = NotasNfe::abrir(p.caminho()).unwrap();
    std::fs::create_dir_all(&notas.pasta).unwrap();
    let texto = r#"{"versao": 99, "series": {"1": 7}, "campo_novo": 1}"#;
    std::fs::write(notas.pasta.join("estado.json"), texto).unwrap();
    assert_eq!(
        notas.proximo_numero(Ambiente::Producao, "1").unwrap_err(),
        ErroNotas::MaisNovo
    );
    assert_eq!(
        notas
            .definir_proximo(Ambiente::Producao, "1", 20)
            .unwrap_err(),
        ErroNotas::MaisNovo
    );
    let ficou = std::fs::read_to_string(notas.pasta.join("estado.json")).unwrap();
    assert_eq!(ficou, texto);
}
