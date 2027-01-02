// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lista, filtro, CSV, exportacao e o indice refeito dos arquivos, sobre uma pasta que as acoes da aplicacao encheram:
//! uma autorizada, uma pendente, uma cancelada e uma faixa inutilizada.

use super::*;
use crate::nfe::testes_comuns::*;
use crate::nfe::{cancelar, emitir, inutilizar};

async fn pasta_cheia(rotulo: &str) -> Cenario {
    let c = Cenario::novo(
        rotulo,
        vec![
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
            (AUT, tempo()),
            (CON, tempo()),
            (
                AUT,
                envio("100", "Autorizado o uso da NF-e", "135260000000003"),
            ),
            (
                EVT,
                evento(
                    "135",
                    "Evento registrado e vinculado a NF-e",
                    "135260000000200",
                ),
            ),
            (
                INU,
                inutilizacao(
                    "102",
                    "Inutilizacao de numero homologado",
                    "135260000000300",
                ),
            ),
        ],
    );
    let ctx = c.ctx();
    emitir(&ctx, pedido(), true).await.unwrap();
    emitir(&ctx, pedido(), true).await.unwrap();
    let terceira = emitir(&ctx, pedido(), true).await.unwrap();
    cancelar(
        &ctx,
        &terceira.chave,
        "Cancelamento de teste da pasta",
        None,
    )
    .await
    .unwrap();
    inutilizar(&ctx, None, 4, 5, "Numeros pulados no teste da pasta")
        .await
        .unwrap();
    assert_eq!(c.gravador.restantes(), 0);
    c
}

fn resumo(n: &NotasNfe) -> Vec<(String, Situacao, String, String, usize)> {
    n.listar()
        .unwrap()
        .into_iter()
        .map(|r| (r.chave, r.situacao, r.numero, r.protocolo, r.eventos.len()))
        .collect()
}

#[tokio::test]
async fn a_pasta_cheia_tem_cada_situacao_e_a_faixa() {
    let c = pasta_cheia("nfe-man-cheia").await;
    let por_numero = |n: &str| {
        c.notas
            .listar()
            .unwrap()
            .into_iter()
            .find(|r| r.numero == n)
            .unwrap()
    };
    assert_eq!(por_numero("1").situacao, Situacao::Autorizada);
    assert_eq!(por_numero("2").situacao, Situacao::Pendente);
    assert_eq!(por_numero("3").situacao, Situacao::Cancelada);
    assert_eq!(c.notas.inutilizacoes().unwrap().len(), 1);
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 6);
}

#[tokio::test]
async fn reindexar_refaz_o_indice_dos_arquivos_e_guarda_o_que_so_o_indice_sabia() {
    let c = pasta_cheia("nfe-man-reindexa").await;
    let antes = resumo(&c.notas);
    let faixas = c.notas.inutilizacoes().unwrap();
    let indice = c.notas.pasta().join("indice.json");
    std::fs::remove_file(&indice).unwrap();
    // com notas na pasta, a lista sumida nao e' "nenhuma nota"
    assert_eq!(c.notas.listar().unwrap_err(), ErroNotas::IndiceSumiu);
    // e emitir assim criaria outra lista, so' com a nota nova, e repetiria numero
    assert_eq!(
        c.notas.proximo_numero(HOM, "1").unwrap_err(),
        ErroNotas::IndiceSumiu
    );

    let feito = c.notas.reindexar().unwrap();
    assert_eq!((feito.notas, feito.canceladas, feito.ignorados), (3, 1, 0));
    assert_eq!(resumo(&c.notas), antes);
    assert_eq!(c.notas.inutilizacoes().unwrap(), faixas);
    // a numeracao nao muda
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 6);

    // a retomada anota quantas vezes consultou: isso so' o indice sabe, e a reindexacao o aproveita
    let pendente = c.notas.a_resolver().unwrap()[0].chave.clone();
    c.notas.marcar_tentativa(&pendente, 777).unwrap();
    c.notas.reindexar().unwrap();
    let r = c.notas.registro(&pendente).unwrap();
    assert_eq!((r.tentativas, r.ultima), (1, Some(777)));
    // o indice anterior ficou ao lado
    assert!(c.notas.pasta().join(INDICE_ANTERIOR).is_file());

    // indice ilegivel: refeito mesmo assim; o que so' o indice sabia vem da copia da vez anterior (P3, varredura de
    // 15/12), e a copia boa nao e' apagada pelo ilegivel
    std::fs::write(&indice, "{ isto nao e' json").unwrap();
    let feito = c.notas.reindexar().unwrap();
    assert!(feito.indice_ilegivel);
    assert_eq!(resumo(&c.notas), antes);
    let r = c.notas.registro(&pendente).unwrap();
    assert_eq!((r.tentativas, r.ultima), (1, Some(777)));
    assert!(c.notas.pasta().join(INDICE_ILEGIVEL).is_file());
    assert!(
        std::fs::read_to_string(c.notas.pasta().join(INDICE_ANTERIOR))
            .unwrap()
            .contains(&pendente)
    );
}

/// Sem a lista e com o arquivo das substituicoes estragado, ninguem sabe qual pendente um EPEC ja' substituiu: a resposta diz.
#[tokio::test]
async fn as_substituicoes_ilegiveis_sem_a_lista_sao_avisadas() {
    let c = pasta_cheia("nfe-man-substituicoes").await;
    assert!(!c.notas.reindexar().unwrap().substituicoes_perdidas);
    let (pares, indice) = (
        c.notas.pasta().join("substituicoes.json"),
        c.notas.pasta().join("indice.json"),
    );
    std::fs::write(&pares, "{estragado").unwrap();
    std::fs::remove_file(&indice).unwrap();
    // e segue dizendo enquanto ninguem souber: a lista refeita tambem nao tem os pares
    for _ in 0..2 {
        assert!(c.notas.reindexar().unwrap().substituicoes_perdidas);
    }
    // a lista de antes ainda diz quais sao
    let mut lista: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&indice).unwrap()).unwrap();
    let outra = lista["notas"][1]["chave"].clone();
    lista["notas"][0]["substituida_por"] = outra;
    std::fs::write(&indice, lista.to_string()).unwrap();
    assert!(!c.notas.reindexar().unwrap().substituicoes_perdidas);
}

#[tokio::test]
async fn arquivo_estranho_na_pasta_do_mes_e_contado_e_nao_entra_no_indice() {
    let c = pasta_cheia("nfe-man-estranho").await;
    let dir = c.notas.pasta().join("2026/10");
    std::fs::write(dir.join("qualquer-coisa.xml"), "<x/>").unwrap();
    std::fs::write(dir.join(format!("{}-procNFe.xml", "1".repeat(44))), "<x/>").unwrap();
    let feito = c.notas.reindexar().unwrap();
    assert_eq!((feito.notas, feito.ignorados), (3, 2));
}

#[tokio::test]
async fn filtro_por_periodo_situacao_e_busca() {
    let c = pasta_cheia("nfe-man-filtro").await;
    let todas = c.notas.listar().unwrap();
    let conta = |f: Filtro| f.aplicar(todas.clone()).len();
    assert_eq!(conta(Filtro::default()), 3);
    assert_eq!(conta(Filtro::do_mes("2026-10").unwrap()), 3);
    assert_eq!(conta(Filtro::do_mes("2026-11").unwrap()), 0);
    assert_eq!(
        conta(Filtro::novo(Some("2026-10-04"), None, None, "").unwrap()),
        0
    );
    assert_eq!(
        conta(Filtro::novo(None, Some("2026-10-03"), None, "").unwrap()),
        3
    );
    assert_eq!(
        conta(Filtro::novo(None, None, Some(Situacao::Cancelada), "").unwrap()),
        1
    );
    assert_eq!(
        conta(Filtro::novo(None, None, None, "homologacao sem valor").unwrap()),
        3
    );
    assert_eq!(
        conta(Filtro::novo(None, None, None, "52998224725").unwrap()),
        3
    );
    assert_eq!(conta(Filtro::novo(None, None, None, "joao").unwrap()), 0);
    // o documento com o numero da nota passa de 20 algarismos quando o numero e' comprido, mas sao palavras
    assert_eq!(
        conta(Filtro::novo(None, None, None, "529.982.247-25 52998224725").unwrap()),
        3
    );
    assert_eq!(
        Filtro::novo(Some("03/10/2026"), None, None, "").unwrap_err(),
        ErroNotas::DataInvalida
    );
    assert_eq!(
        Filtro::do_mes("2026-13").unwrap_err(),
        ErroNotas::DataInvalida
    );
}

#[tokio::test]
async fn csv_e_exportacao_levam_o_xml_o_evento_e_a_lista() {
    let c = pasta_cheia("nfe-man-exporta").await;
    let notas = c.notas.listar().unwrap();
    let texto = csv(&notas);
    let linhas: Vec<&str> = texto.split("\r\n").collect();
    assert_eq!(
        linhas[0],
        "emissao;serie;numero;valor;situacao;ambiente;protocolo;destinatario_documento;destinatario_nome;chave"
    );
    assert_eq!(
        linhas.len(),
        5,
        "titulo, tres notas e o fim da ultima linha"
    );
    assert!(linhas[1].starts_with("2026-10-03;1;"), "{}", linhas[1]);
    assert!(
        linhas[1].contains(";31,80;"),
        "valor com virgula: {}",
        linhas[1]
    );

    let destino = c.pasta.caminho().join("contabilidade");
    let feito = c.notas.exportar(&notas, &destino).unwrap();
    // o nfeProc de duas notas, o evento do cancelamento e a NF-e assinada da pendente
    assert_eq!((feito.copiadas, feito.sem_xml.len()), (4, 0));
    assert!(destino.join(LISTA_CSV).is_file());
    let nomes: Vec<String> = std::fs::read_dir(&destino)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let conta = |sufixo: &str| nomes.iter().filter(|n| n.ends_with(sufixo)).count();
    assert_eq!(conta("-procNFe.xml"), 2);
    assert_eq!(conta("-110111-1-procEventoNFe.xml"), 1);
    assert_eq!(conta("-NFe.xml"), 1);
}

/// O arquivo de nome alheio nem se abre: preso por outro programa, ele pararia o indice inteiro.
#[test]
fn reindexar_nao_abre_o_arquivo_de_nome_alheio() {
    use crate::disco::falha::{desligar, ligar, Defeito};
    let p = crate::testes_comuns::PastaTemporaria::nova("nfe-alheio");
    let notas = NotasNfe::abrir(p.caminho()).unwrap();
    let mes = notas.pasta().join("2026").join("10");
    let faixas = notas.pasta().join(INUTILIZACAO).join("2026");
    for (pasta, nome) in [
        (&mes, "x-procNFe.xml"),
        (&mes, "x-NFe.xml"),
        (&mes, "x-110110-1-procEventoNFe.xml"),
        (&faixas, "x-procInutNFe.xml"),
    ] {
        std::fs::create_dir_all(pasta).unwrap();
        std::fs::write(pasta.join(nome), "<x/>").unwrap();
    }
    assert_eq!(notas.reindexar().unwrap().ignorados, 4);
    for n in 1..200 {
        ligar(Defeito::Preso, n);
        // CALADO-OK: com o disco falhando o erro e' esperado; o que se confere e' o arquivo que ele abriu
        let _ = notas.reindexar();
        let Some((_, onde)) = desligar() else {
            break;
        };
        assert!(!onde.contains("x-"), "{n}: {onde}");
    }
}

/// A lista some com o cancelamento no ar: o `procEventoNFe` que a SEFAZ registrou fica ao lado da nota, e a lista refeita a traz
/// cancelada. Antes ele se perdia, e ela voltava como autorizada.
#[tokio::test]
async fn o_cancelamento_com_a_lista_sumida_volta_na_lista_refeita() {
    let c = Cenario::novo("nfe-man-cancela-sem-lista", vec![]);
    let indice = c.notas.pasta().join("indice.json");
    let registrado = evento("135", "Evento registrado", "135260000000200");
    c.roteiro(vec![
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
        (EVT, e_a_lista_some(registrado, &c)),
    ]);
    let nota = emitir(&c.ctx(), pedido(), true).await.unwrap();
    let just = "Cancelamento de teste da pasta";
    let feito = cancelar(&c.ctx(), &nota.chave, just, None).await;
    assert!(!indice.exists());
    // a SEFAZ registrou, e a resposta diz que a pasta nao guardou na lista
    let j = feito.unwrap().para_json();
    assert!(j["aviso"].as_str().is_some_and(|a| !a.is_empty()), "{j}");
    let feito = c.notas.reindexar().unwrap();
    assert_eq!((feito.notas, feito.canceladas, feito.ignorados), (1, 1, 0));
    let r = c.notas.registro(&nota.chave).unwrap();
    assert_eq!((r.situacao, r.eventos.len()), (Situacao::Cancelada, 1));
}

/// A resposta `r`, e a lista da pasta some na hora em que ela chega.
fn e_a_lista_some(r: Resp, c: &Cenario) -> Resp {
    let indice = c.notas.pasta().join("indice.json");
    Resp::Din(Box::new(move |corpo| {
        std::fs::remove_file(&indice).unwrap();
        match &r {
            Resp::Din(f) => f(corpo),
            _ => unreachable!(),
        }
    }))
}

/// A lista some com a nota no ar: o `nfeProc` com o resumo da nota fica na pasta, e a lista refeita a traz autorizada. Sem o resumo,
/// nao se sabe se ele e' o desta nota: ela volta pendente, e a retomada pergunta.
#[tokio::test]
async fn a_autorizada_com_a_lista_sumida_volta_na_lista_refeita() {
    for (com_resumo, esperado) in [(true, Situacao::Autorizada), (false, Situacao::Pendente)] {
        let c = Cenario::novo("nfe-man-conclui-sem-lista", vec![]);
        let autorizada = envio("100", "Autorizado o uso da NF-e", NPROT);
        let resposta = Resp::Din(Box::new(move |corpo| {
            let Resp::Din(f) = &autorizada else {
                unreachable!()
            };
            let Resp::R(http, xml) = f(corpo) else {
                unreachable!()
            };
            let xml = String::from_utf8(xml).unwrap();
            let resumo = entre(corpo, "<DigestValue>", "</DigestValue>");
            assert!(!resumo.is_empty());
            let do_prot = format!("<digVal>{resumo}</digVal><cStat>100<");
            let xml = if com_resumo {
                xml.replace("<cStat>100<", &do_prot)
            } else {
                xml
            };
            Resp::R(http, xml.into_bytes())
        }));
        c.roteiro(vec![(AUT, e_a_lista_some(resposta, &c))]);
        let feito = emitir(&c.ctx(), pedido(), true).await.unwrap();
        assert!(!c.notas.pasta().join("indice.json").exists());
        let lido = c.notas.reindexar().unwrap();
        assert_eq!((lido.notas, lido.ignorados), (1, 0));
        assert_eq!(c.notas.registro(&feito.chave).unwrap().situacao, esperado);
    }
}

/// A consulta diz que a nota esta cancelada, e a lista some: o `nfeProc` dela traz o protocolo da autorizacao, e sozinho na pasta faria
/// a lista refeita dizer que ela vale. Ela volta pendente, e a retomada pergunta de novo.
#[tokio::test]
async fn a_cancelada_com_a_lista_sumida_nao_volta_valendo() {
    let c = pasta_cheia("nfe-man-cancelada-sem-lista").await;
    let lista = c.notas.listar().unwrap();
    let de = |n: &str| lista.iter().find(|r| r.numero == n).unwrap().chave.clone();
    let (autorizada, pendente) = (de("1"), de("2"));
    let proc = c.notas.ler_proc(&autorizada).unwrap();
    let prot = proc[proc.find("<protNFe").unwrap()..]
        .replace(&autorizada, &pendente)
        .replace("<cStat>", "<digVal>cmVzdW1v</digVal><cStat>");
    let nota = c.notas.ler_xml(&pendente).unwrap();
    let nota = &nota[nota.find("<NFe").unwrap()..];
    let proc = format!("<nfeProc versao=\"4.00\" xmlns=\"{NS}\">{nota}{prot}");
    for (situacao, esperado) in [
        (Situacao::Cancelada, Situacao::Pendente),
        // controle: o mesmo arquivo, quando a resposta e' a autorizacao
        (Situacao::Autorizada, Situacao::Autorizada),
    ] {
        std::fs::remove_file(c.notas.pasta().join("indice.json")).unwrap();
        let feito = c
            .notas
            .concluir(&pendente, situacao, Some(&proc), "135260000000077", "101");
        assert_eq!(feito.unwrap_err(), ErroNotas::IndiceSumiu);
        c.notas.reindexar().unwrap();
        assert_eq!(c.notas.registro(&pendente).unwrap().situacao, esperado);
    }
    // com a lista boa, ela guarda a marca, e refazer a lista nao a perde
    c.notas
        .concluir(
            &pendente,
            Situacao::Cancelada,
            Some(&proc),
            "135260000000077",
            "101",
        )
        .unwrap();
    for _ in 0..2 {
        c.notas.reindexar().unwrap();
        let ficou = c.notas.registro(&pendente).unwrap().situacao;
        assert_eq!(ficou, Situacao::Cancelada);
    }
}

/// A consulta que diz "cancelada" ou "denegada" sem trazer o XML da SEFAZ: so' a lista sabe, e refaze-la nao devolve a nota a'
/// retomada, nem esquece que o XML da pasta e' de outro conteudo.
#[tokio::test]
async fn o_fim_que_so_a_lista_sabe_nao_se_perde_ao_refazer() {
    let casos = [(Situacao::Cancelada, "101"), (Situacao::Denegada, "301")];
    for (situacao, cstat) in casos {
        for (em_epec, outro) in [(false, false), (true, false), (false, true), (true, true)] {
            let c = pasta_cheia("nfe-man-fim-sem-proc").await;
            let lista = c.notas.listar().unwrap();
            let chave = &lista.iter().find(|r| r.numero == "2").unwrap().chave;
            if em_epec {
                c.notas.marcar_epec(chave).unwrap();
            }
            let protocolo = if outro { NPROT } else { "" };
            c.notas
                .concluir_com(chave, situacao, None, protocolo, cstat, outro)
                .unwrap();
            for _ in 0..2 {
                c.notas.reindexar().unwrap();
                let r = c.notas.registro(chave).unwrap();
                assert_eq!((r.situacao, r.cstat.as_str()), (situacao, cstat));
                assert_eq!((r.outro_conteudo, r.protocolo.as_str()), (outro, protocolo));
                let lido = c.notas.ler_xml(chave);
                assert_eq!(lido.err() == Some(ErroNotas::OutroConteudo), outro);
            }
        }
    }
}

/// A autorizada que a consulta mostrou cancelada (o evento saiu por outro programa, e nao esta' na pasta): com a lista sumida ou
/// estragada, o XML dela so' diz que um dia valeu. O arquivo ao lado da lista sabe; sem ele, quem refaz a lista e' avisado.
#[tokio::test]
async fn a_cancelada_sem_evento_nao_volta_valendo_com_a_lista_perdida() {
    let c = pasta_cheia("nfe-man-cancelada-sem-evento").await;
    let lista = c.notas.listar().unwrap();
    let chave = &lista.iter().find(|r| r.numero == "1").unwrap().chave;
    let (indice, ao_lado) = (
        c.notas.pasta().join("indice.json"),
        c.notas.pasta().join("canceladas.json"),
    );
    c.notas
        .concluir(chave, Situacao::Cancelada, None, NPROT, "101")
        .unwrap();
    for estragada in [false, true] {
        if estragada {
            std::fs::write(&indice, "{estragada").unwrap();
        } else {
            std::fs::remove_file(&indice).unwrap();
        }
        let feito = c.notas.reindexar().unwrap();
        assert!(!feito.canceladas_perdidas);
        let r = c.notas.registro(chave).unwrap();
        assert_eq!(
            (r.situacao, r.cstat.as_str(), r.protocolo.as_str()),
            (Situacao::Cancelada, "101", NPROT),
            "estragada: {estragada}"
        );
    }
    // a cancelada com o evento na pasta nao precisa do arquivo
    let guardadas = std::fs::read_to_string(&ao_lado).unwrap();
    let so_ela: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&guardadas).unwrap();
    assert!(
        so_ela.len() == 1 && so_ela.contains_key(chave),
        "{guardadas}"
    );
    // o arquivo ilegivel com a lista boa: nada se perde, e ele volta inteiro
    std::fs::write(&ao_lado, "{estragado").unwrap();
    assert!(!c.notas.reindexar().unwrap().canceladas_perdidas);
    assert_eq!(
        c.notas.registro(chave).unwrap().situacao,
        Situacao::Cancelada
    );
    assert_eq!(std::fs::read_to_string(&ao_lado).unwrap(), guardadas);
    // os dois ilegiveis: nao ha' como saber, e isso se diz
    std::fs::write(&ao_lado, "{estragado").unwrap();
    std::fs::write(&indice, "{estragada").unwrap();
    assert!(c.notas.reindexar().unwrap().canceladas_perdidas);
}
