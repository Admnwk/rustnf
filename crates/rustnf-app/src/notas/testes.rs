// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::testes_comuns::PastaTemporaria;

pub(super) fn chave(n: u64) -> String {
    chave_dfe::montar_nfse(3550308, "11222333000181", n, "2610", Some(1), 2).unwrap()
}

pub(super) fn registro(n: u64) -> Registro {
    Registro {
        chave: chave(n),
        numero: format!("{n}"),
        serie: "1".into(),
        numero_dps: format!("{n}"),
        emissao: "2026-10-02T10:00:00-03:00".into(),
        valor_servico: "150.00".into(),
        situacao: Situacao::Autorizada,
        tomador_documento: "52998224725".into(),
        tomador_nome: "Cliente".into(),
    }
}

fn nomes(pasta: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(pasta)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn guardar_listar_e_ler() {
    let p = PastaTemporaria::nova("notas-basico");
    let notas = Notas::abrir(p.caminho().join("minhas")).unwrap();
    assert!(notas.listar().unwrap().is_empty());
    notas.guardar(&registro(42), "<NFSe>42</NFSe>").unwrap();
    notas.guardar(&registro(43), "<NFSe>43</NFSe>").unwrap();

    let esperado = notas
        .pasta()
        .join("2026")
        .join("10")
        .join(format!("{}.xml", chave(42)));
    assert_eq!(
        std::fs::read_to_string(esperado).unwrap(),
        "<NFSe>42</NFSe>"
    );
    assert_eq!(notas.ler_xml(&chave(43)).unwrap(), "<NFSe>43</NFSe>");

    let lista = notas.listar().unwrap();
    assert_eq!(lista.len(), 2);
    assert_eq!(lista[0].tomador_nome, "Cliente");
    assert_eq!(lista[0].valor_servico, "150.00");
    assert!(lista.iter().all(|r| r.situacao == Situacao::Autorizada));
    assert_eq!(
        notas.ler_xml(&chave(44)).unwrap_err(),
        ErroNotas::NaoEncontrada
    );
    // a trava (arquivo `.trava` travado pelo sistema) fica na pasta, mas solta
    assert!(super::trava::abrir(&notas.pasta().join(".trava"))
        .unwrap()
        .try_lock()
        .is_ok());
    // nada de temporario sobrando
    assert_eq!(
        nomes(notas.pasta()),
        vec![
            ".trava".to_string(),
            "2026".to_string(),
            "indice.json".to_string()
        ]
    );
}

#[test]
fn guardar_de_novo_troca_o_xml_e_cancelada_continua_cancelada() {
    let p = PastaTemporaria::nova("notas-cancelar");
    let notas = Notas::abrir(p.caminho()).unwrap();
    notas.guardar(&registro(42), "<v1/>").unwrap();
    notas.marcar_cancelada(&chave(42)).unwrap();
    assert_eq!(notas.listar().unwrap()[0].situacao, Situacao::Cancelada);
    notas.guardar(&registro(42), "<v2/>").unwrap();
    let lista = notas.listar().unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].situacao, Situacao::Cancelada);
    assert_eq!(notas.ler_xml(&chave(42)).unwrap(), "<v2/>");
    assert_eq!(
        notas.marcar_cancelada(&chave(99)).unwrap_err(),
        ErroNotas::NaoEncontrada
    );
}

#[test]
fn numeracao_so_avanca_quando_confirmada() {
    let p = PastaTemporaria::nova("notas-numero");
    let notas = Notas::abrir(p.caminho()).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 1);
    // pedir de novo sem confirmar (nota rejeitada ou pendente) nao muda o numero
    assert_eq!(notas.proximo_numero("1").unwrap(), 1);
    notas.confirmar_numero("1", 5).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 6);
    // nunca volta atras
    notas.confirmar_numero("1", 3).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 6);
    // cada serie tem o seu; zeros a esquerda sao a mesma serie
    assert_eq!(notas.proximo_numero("2").unwrap(), 1);
    assert_eq!(notas.proximo_numero("001").unwrap(), 6);
    // uma nota guardada com numero maior tambem conta
    let mut r = registro(9);
    r.numero_dps = "9".into();
    notas.guardar(&r, "<x/>").unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 10);
}

#[test]
fn quem_ja_emitia_em_outro_sistema_comeca_no_numero_seguinte() {
    let p = PastaTemporaria::nova("notas-numero-inicial");
    let notas = Notas::abrir(p.caminho()).unwrap();
    // a ultima DPS do outro sistema foi a 1500: a primeira daqui e' a 1501
    notas.definir_proximo("1", 1501).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 1501);
    // so' a serie pedida muda
    assert_eq!(notas.proximo_numero("2").unwrap(), 1);
    // a emissao confirma e segue dali
    notas.confirmar_numero("1", 1501).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 1502);
    // pular para a frente pode; o mesmo numero de agora tambem (nada muda)
    notas.definir_proximo("1", 1502).unwrap();
    notas.definir_proximo("1", 2000).unwrap();
    assert_eq!(notas.proximo_numero("1").unwrap(), 2000);
    // voltar para um numero ja usado nao: a Sefin devolveria a nota antiga
    assert_eq!(
        notas.definir_proximo("1", 1501).unwrap_err(),
        ErroNotas::NumeroJaUsado
    );
    // nem abaixo de uma nota guardada na pasta
    let mut r = registro(2500);
    r.numero_dps = "2500".into();
    notas.guardar(&r, "<x/>").unwrap();
    assert_eq!(
        notas.definir_proximo("1", 2400).unwrap_err(),
        ErroNotas::NumeroJaUsado
    );
    assert_eq!(notas.proximo_numero("1").unwrap(), 2501);
    // fora da faixa e serie ruim
    assert_eq!(
        notas.definir_proximo("1", 0).unwrap_err(),
        ErroNotas::NumeroInvalido
    );
    assert_eq!(
        notas.definir_proximo("1", NUMERO_MAXIMO + 1).unwrap_err(),
        ErroNotas::NumeroInvalido
    );
    assert_eq!(
        notas.definir_proximo("abc", 10).unwrap_err(),
        ErroNotas::SerieInvalida
    );
}

#[test]
fn serie_e_numero_invalidos_sao_recusados() {
    let p = PastaTemporaria::nova("notas-numero-ruim");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for s in ["", "abc", "123456", "../1", "-1"] {
        assert_eq!(
            notas.proximo_numero(s).unwrap_err(),
            ErroNotas::SerieInvalida
        );
    }
    assert_eq!(
        notas.confirmar_numero("1", 0).unwrap_err(),
        ErroNotas::NumeroInvalido
    );
    assert_eq!(
        notas.confirmar_numero("1", NUMERO_MAXIMO + 1).unwrap_err(),
        ErroNotas::NumeroInvalido
    );
}

#[test]
fn travessia_de_caminho_e_recusada() {
    let p = PastaTemporaria::nova("notas-travessia");
    let notas = Notas::abrir(p.caminho().join("notas")).unwrap();
    notas.guardar(&registro(42), "<ok/>").unwrap();
    let boa = chave(42);

    for ruim in [
        "../../fora".to_string(),
        format!("../{boa}"),
        format!("..\\{boa}"),
        format!("{boa}/.."),
        format!("a{}", &boa[1..]),
        format!("{}.", &boa[..49]),
        boa[..49].to_string(),
        String::new(),
        "..".to_string(),
    ] {
        assert_eq!(
            notas.ler_xml(&ruim).unwrap_err(),
            ErroNotas::ChaveInvalida,
            "{ruim}"
        );
        assert_eq!(
            notas.marcar_cancelada(&ruim).unwrap_err(),
            ErroNotas::ChaveInvalida,
            "{ruim}"
        );
        let mut r = registro(42);
        r.chave = ruim.clone();
        assert_eq!(
            notas.guardar(&r, "<mal/>").unwrap_err(),
            ErroNotas::ChaveInvalida,
            "{ruim}"
        );
    }
    for data in ["../../..", "2026/10/02", "2026-13-01", "26-10-02", ""] {
        let mut r = registro(42);
        r.emissao = data.into();
        assert_eq!(
            notas.guardar(&r, "<mal/>").unwrap_err(),
            ErroNotas::DataInvalida,
            "{data}"
        );
    }
    // nada foi escrito fora da pasta de notas, nem dentro dela alem do esperado
    assert_eq!(
        nomes(p.caminho()),
        vec!["notas".to_string()],
        "a pasta pai nao ganhou nada"
    );
    assert_eq!(notas.listar().unwrap().len(), 1);
}

#[test]
fn falha_de_gravacao_nao_deixa_temporario_nem_trava() {
    let p = PastaTemporaria::nova("notas-falha");
    let notas = Notas::abrir(p.caminho()).unwrap();
    // o destino do XML e' uma pasta: o rename final falha depois de o temporario ja estar escrito
    let destino = notas
        .pasta()
        .join("2026")
        .join("10")
        .join(format!("{}.xml", chave(42)));
    std::fs::create_dir_all(&destino).unwrap();
    assert_eq!(
        notas.guardar(&registro(42), "<x/>").unwrap_err(),
        ErroNotas::Gravacao
    );
    // sem temporario no lugar do XML, sem indice pela metade e sem a trava
    assert_eq!(
        nomes(destino.parent().unwrap()),
        vec![format!("{}.xml", chave(42))]
    );
    // a trava (arquivo `.trava` travado pelo sistema) fica na pasta, mas solta
    assert!(super::trava::abrir(&notas.pasta().join(".trava"))
        .unwrap()
        .try_lock()
        .is_ok());
    assert_eq!(
        nomes(notas.pasta()),
        vec![
            ".trava".to_string(),
            "2026".to_string(),
            "indice.json".to_string()
        ]
    );
    // a lista nasceu vazia antes do XML: a falha nao parece lista sumida, e a nota se guarda depois
    assert!(notas.listar().unwrap().is_empty());
    std::fs::remove_dir(&destino).unwrap();
    notas.guardar(&registro(42), "<x/>").unwrap();
    assert_eq!(notas.listar().unwrap().len(), 1);
}
#[test]
fn indice_corrompido_e_avisado_e_nao_sobrescrito() {
    let p = PastaTemporaria::nova("notas-corrompido");
    let notas = Notas::abrir(p.caminho()).unwrap();
    std::fs::write(notas.pasta().join("indice.json"), "{ nao e json").unwrap();
    assert_eq!(notas.listar().unwrap_err(), ErroNotas::Corrompido);
    assert_eq!(
        notas.guardar(&registro(42), "<x/>").unwrap_err(),
        ErroNotas::Corrompido
    );
    // a nota ja' foi autorizada: o XML fica, e refazer a lista o acha
    let r = registro(42);
    let xml = notas.caminho_do_xml(&r.chave, &r.emissao).unwrap();
    assert_eq!(std::fs::read_to_string(xml).unwrap(), "<x/>");
    assert_eq!(
        std::fs::read_to_string(notas.pasta().join("indice.json")).unwrap(),
        "{ nao e json"
    );
}

#[test]
fn processos_concorrentes_nao_perdem_numero() {
    let p = PastaTemporaria::nova("notas-concorrente");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let fios: Vec<_> = (1..=8u64)
        .map(|n| {
            let notas = notas.clone();
            std::thread::spawn(move || notas.confirmar_numero("1", n * 10).unwrap())
        })
        .collect();
    for f in fios {
        f.join().unwrap();
    }
    assert_eq!(notas.proximo_numero("1").unwrap(), 81);
}

#[test]
fn pasta_vazia_e_recusada() {
    assert_eq!(Notas::abrir("").unwrap_err(), ErroNotas::Pasta);
}

#[test]
fn a_mensagem_de_erro_nao_leva_caminho() {
    for e in [
        ErroNotas::ChaveInvalida,
        ErroNotas::Pasta,
        ErroNotas::Leitura,
        ErroNotas::Gravacao,
        ErroNotas::Corrompido,
    ] {
        let t = e.to_string();
        assert!(!t.contains('/'), "{t}");
        assert!(!t.contains('\\'), "{t}");
    }
}

#[test]
fn o_danfse_fica_ao_lado_do_xml_e_nao_aparece_na_lista() {
    let p = PastaTemporaria::nova("notas-danfse");
    let notas = Notas::abrir(p.caminho()).unwrap();
    notas.guardar(&registro(42), "<NFSe>42</NFSe>").unwrap();
    let xml = notas.caminho_do_xml_guardado(&chave(42)).unwrap();
    assert!(xml.ends_with(format!("{}.xml", chave(42))));
    let pdf = notas.guardar_danfse(&chave(42), b"%PDF-1.7 teste").unwrap();
    assert_eq!(pdf.parent(), xml.parent());
    assert_eq!(
        pdf.file_name().unwrap().to_string_lossy(),
        format!("{}.pdf", chave(42))
    );
    assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-1.7 teste");
    // o indice, a lista e a numeracao nao mudam
    assert_eq!(notas.listar().unwrap().len(), 1);
    assert_eq!(notas.proximo_numero("1").unwrap(), 43);
    assert_eq!(notas.ler_xml(&chave(42)).unwrap(), "<NFSe>42</NFSe>");
    // gravar de novo troca o arquivo, sem sobra temporaria
    notas.guardar_danfse(&chave(42), b"%PDF-novo").unwrap();
    assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-novo");
    let sobras: Vec<_> = nomes(pdf.parent().unwrap());
    assert_eq!(sobras.len(), 2, "{sobras:?}");
    // so' nota do indice e so' chave valida
    assert_eq!(
        notas.guardar_danfse(&chave(99), b"%PDF").unwrap_err(),
        ErroNotas::NaoEncontrada
    );
    assert_eq!(
        notas.guardar_danfse("../../x", b"%PDF").unwrap_err(),
        ErroNotas::ChaveInvalida
    );
}

#[test]
fn definir_situacao_troca_a_linha_e_o_resto_fica() {
    let p = PastaTemporaria::nova("notas-situacao");
    let notas = Notas::abrir(p.caminho()).unwrap();
    notas.guardar(&registro(1), "<NFSe>1</NFSe>").unwrap();
    notas.guardar(&registro(2), "<NFSe>2</NFSe>").unwrap();
    notas
        .definir_situacao(&chave(1), Situacao::AnaliseFiscal)
        .unwrap();
    notas
        .definir_situacao(&chave(2), Situacao::Substituida)
        .unwrap();
    let lista = notas.listar().unwrap();
    let de = |n| lista.iter().find(|r| r.chave == chave(n)).unwrap().situacao;
    assert_eq!(de(1), Situacao::AnaliseFiscal);
    assert_eq!(de(2), Situacao::Substituida);
    assert_eq!(
        notas
            .definir_situacao(&chave(99), Situacao::Cancelada)
            .unwrap_err(),
        ErroNotas::NaoEncontrada
    );
    // marcar_cancelada e' definir_situacao(Cancelada)
    notas.marcar_cancelada(&chave(1)).unwrap();
    assert_eq!(
        notas.registro(&chave(1)).unwrap().situacao,
        Situacao::Cancelada
    );
}

#[test]
fn guardar_de_novo_nao_devolve_a_autorizada_a_nota_que_ja_saiu_de_la() {
    let p = PastaTemporaria::nova("notas-guardar-situacao");
    let notas = Notas::abrir(p.caminho()).unwrap();
    for situacao in [
        Situacao::Cancelada,
        Situacao::Substituida,
        Situacao::AnaliseFiscal,
    ] {
        notas.guardar(&registro(7), "<NFSe>7</NFSe>").unwrap();
        notas.definir_situacao(&chave(7), situacao).unwrap();
        notas.guardar(&registro(7), "<NFSe>7b</NFSe>").unwrap();
        assert_eq!(notas.registro(&chave(7)).unwrap().situacao, situacao);
        assert_eq!(notas.ler_xml(&chave(7)).unwrap(), "<NFSe>7b</NFSe>");
    }
}

#[test]
fn as_situacoes_novas_vao_e_voltam_do_indice_em_minusculas() {
    for (situacao, texto) in [
        (Situacao::Autorizada, "autorizada"),
        (Situacao::Cancelada, "cancelada"),
        (Situacao::Substituida, "substituida"),
        (Situacao::AnaliseFiscal, "analise_fiscal"),
    ] {
        let json = serde_json::to_string(&situacao).unwrap();
        assert_eq!(json, format!("\"{texto}\""));
        assert_eq!(serde_json::from_str::<Situacao>(&json).unwrap(), situacao);
    }
    assert!(serde_json::from_str::<Situacao>("\"suspensa\"").is_err());
}

/// Um `indice.json` exatamente como a versao 0.4.0 o gravava: so' autorizada e cancelada.
const INDICE_DA_0_4_0: &str = r#"{
  "versao": 1,
  "notas": [
    {
      "chave": "CHAVE_1",
      "numero": "1",
      "serie": "1",
      "numero_dps": "1",
      "emissao": "2026-10-02T10:00:00-03:00",
      "valor_servico": "150.00",
      "situacao": "autorizada",
      "tomador_documento": "52998224725",
      "tomador_nome": "Cliente"
    },
    {
      "chave": "CHAVE_2",
      "numero": "2",
      "serie": "1",
      "numero_dps": "2",
      "emissao": "2026-10-03T10:00:00-03:00",
      "valor_servico": "80.00",
      "situacao": "cancelada",
      "tomador_documento": "",
      "tomador_nome": ""
    }
  ]
}
"#;

#[test]
fn o_indice_da_versao_anterior_continua_sendo_lido() {
    let p = PastaTemporaria::nova("notas-indice-antigo");
    let texto = INDICE_DA_0_4_0
        .replace("CHAVE_1", &chave(1))
        .replace("CHAVE_2", &chave(2));
    p.escrever("indice.json", &texto);
    let notas = Notas::abrir(p.caminho()).unwrap();
    let lista = notas.listar().unwrap();
    assert_eq!(lista.len(), 2);
    assert_eq!(
        notas.registro(&chave(1)).unwrap().situacao,
        Situacao::Autorizada
    );
    assert_eq!(
        notas.registro(&chave(2)).unwrap().situacao,
        Situacao::Cancelada
    );
    // e se pode mudar uma nota dele para uma situacao nova
    notas
        .definir_situacao(&chave(1), Situacao::AnaliseFiscal)
        .unwrap();
    assert_eq!(
        notas.registro(&chave(1)).unwrap().situacao,
        Situacao::AnaliseFiscal
    );
}

/// Corrida: 8 emissoes pegando numero de DPS ao mesmo tempo na mesma pasta recebem 8 numeros diferentes (o arquivo de
/// reserva e' criado com exclusividade: vale igual entre processos). Terminadas sem autorizar, os numeros voltam.
#[test]
fn reserva_de_numero_de_dps_nunca_repete_e_nao_deixa_buraco() {
    let p = PastaTemporaria::nova("numero-corrida");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let barreira = std::sync::Barrier::new(8);
    let reservas: Vec<NumeroReservado> = std::thread::scope(|s| {
        let fios: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    barreira.wait();
                    Notas::abrir(p.caminho())
                        .unwrap()
                        .reservar_numero("1")
                        .unwrap()
                })
            })
            .collect();
        fios.into_iter().map(|f| f.join().unwrap()).collect()
    });
    let mut numeros: Vec<u64> = reservas.iter().map(|r| r.numero).collect();
    numeros.sort_unstable();
    assert_eq!(numeros, (1..=8).collect::<Vec<_>>());
    drop(reservas);
    assert_eq!(notas.reservar_numero("1").unwrap().numero, 1);
    // a autorizada confirma o numero: o proximo segue dele
    let r = notas.reservar_numero("1").unwrap();
    notas.confirmar_numero("1", r.numero).unwrap();
    drop(r);
    assert_eq!(notas.reservar_numero("1").unwrap().numero, 2);
}

/// O pedido que ja' traz o numero (a janela congela a DPS antes de enviar) reserva esse numero: outra emissao com o
/// mesmo numero ao mesmo tempo, aqui ou em outro processo, e' recusada antes de sair.
#[test]
fn numero_dado_em_uso_por_outra_emissao_e_recusado() {
    let p = PastaTemporaria::nova("numero-dado");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let r = notas.reservar_numero("1").unwrap();
    assert_eq!(r.numero, 1);
    assert_eq!(
        notas.reservar_este("1", 1).unwrap_err(),
        ErroNotas::NumeroEmUso
    );
    // outro numero da mesma serie e o mesmo numero de outra serie seguem livres
    assert!(notas.reservar_este("1", 2).is_ok());
    assert!(notas.reservar_este("2", 1).is_ok());
    drop(r);
    assert!(notas.reservar_este("1", 1).is_ok());
    assert_eq!(
        notas.reservar_este("1", 0).unwrap_err(),
        ErroNotas::NumeroInvalido
    );
}

/// A reserva que passa adiante (`valer_durante`): dentro do trabalho, o `reservar_este` do mesmo numero e' de quem
/// chamou; fora dele (outra tarefa, outro numero, outra serie) a reserva continua barrando. Antes a reserva era solta e
/// pedida de novo, e outra emissao podia pegar o numero no meio.
#[tokio::test]
async fn reserva_passada_adiante_vale_so_dentro_do_trabalho() {
    let p = PastaTemporaria::nova("numero-adiante");
    let notas = Notas::abrir(p.caminho()).unwrap();
    let r = notas.reservar_numero("1").unwrap();
    let dentro = r
        .valer_durante(async {
            (
                notas.reservar_este("1", r.numero).map(|x| x.numero),
                notas.reservar_este("1", r.numero + 1).is_ok(),
                notas.reservar_este("2", r.numero).is_ok(),
            )
        })
        .await;
    assert_eq!(dentro, (Ok(r.numero), true, true));
    // fora do trabalho, a reserva segue de quem a tem
    assert_eq!(
        notas.reservar_este("1", r.numero).unwrap_err(),
        ErroNotas::NumeroEmUso
    );
    // e o que se pegou la' dentro nao soltou a reserva de quem chamou
    assert!(matches!(
        notas.reservar_numero("1").map(|x| x.numero),
        Ok(n) if n != r.numero
    ));
}

/// Corrida: reservar, confirmar e soltar em laco, 8 fios na mesma pasta. A escolha do numero e a confirmacao vao sob a
/// mesma trava: quem chega depois da confirmacao de outro nunca pega o numero ja' confirmado.
#[test]
fn reservar_e_confirmar_em_laco_nunca_repetem_numero() {
    let p = PastaTemporaria::nova("numero-laco");
    let barreira = std::sync::Barrier::new(8);
    let usados: Vec<u64> = std::thread::scope(|s| {
        let fios: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    let notas = Notas::abrir(p.caminho()).unwrap();
                    barreira.wait();
                    (0..15)
                        .map(|_| {
                            let r = notas.reservar_numero("1").unwrap();
                            notas.confirmar_numero("1", r.numero).unwrap();
                            r.numero
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        fios.into_iter().flat_map(|f| f.join().unwrap()).collect()
    });
    let mut unicos = usados.clone();
    unicos.sort_unstable();
    unicos.dedup();
    assert_eq!(unicos.len(), usados.len(), "numero repetido: {usados:?}");
}

/// B3 (erros-basicos 15/12): quem leu a situacao antes e decide por ela troca so' se ela continua a mesma sob a trava. A
/// nota que outro programa cancelou no meio nao volta a valer (antes o pedido de analise fiscal a regravava por cima).
#[test]
fn trocar_situacao_confere_a_de_agora_sob_a_trava() {
    let p = PastaTemporaria::nova("notas-trocar");
    let notas = Notas::abrir(p.caminho()).unwrap();
    notas.guardar(&registro(1), "<NFSe>1</NFSe>").unwrap();
    // lida autorizada; outro programa cancela; a marcacao de analise fiscal chega depois
    notas.marcar_cancelada(&chave(1)).unwrap();
    assert!(!crate::eventos::marcar_analise_fiscal(&notas, &chave(1)));
    assert_eq!(
        notas.registro(&chave(1)).unwrap().situacao,
        Situacao::Cancelada
    );
    assert!(!notas
        .trocar_situacao(&chave(1), &[Situacao::Autorizada], Situacao::Substituida)
        .unwrap());
    assert_eq!(
        notas.registro(&chave(1)).unwrap().situacao,
        Situacao::Cancelada
    );
    // a autorizada troca; a que ja esta no destino conta como trocada
    notas.guardar(&registro(2), "<NFSe>2</NFSe>").unwrap();
    assert!(crate::eventos::marcar_analise_fiscal(&notas, &chave(2)));
    assert!(crate::eventos::marcar_analise_fiscal(&notas, &chave(2)));
    assert_eq!(
        notas.registro(&chave(2)).unwrap().situacao,
        Situacao::AnaliseFiscal
    );
    assert_eq!(
        notas
            .trocar_situacao(&chave(99), &[Situacao::Autorizada], Situacao::Cancelada)
            .unwrap_err(),
        ErroNotas::NaoEncontrada
    );
}
