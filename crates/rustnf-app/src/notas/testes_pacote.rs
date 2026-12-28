// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pacote do mes (`.zip`): o que entra, o que fica de fora, a gravacao atomica.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use rustnf::chave_dfe::{self, Montar};

use super::nfe::{EventoGuardado, NotasNfe, Registro as RegistroNfe, Situacao as SituacaoNfe};
use super::testes::chave;
use super::testes_mes::xml_da_nota;
use super::*;
use crate::testes_comuns::PastaTemporaria;
use crate::testes_sefin::evento_xml;
use rustnf::nfse::leitura::ler_nfse;

/// Guarda a NFS-e `n` emitida em producao (`tpAmb` 1).
fn guardar(notas: &Notas, n: u64, processada: &str, competencia: &str) -> Registro {
    guardar_no(notas, n, processada, competencia, "1")
}

/// Guarda a NFS-e `n` com o `tpAmb` dado (1 producao, 2 homologacao).
fn guardar_no(
    notas: &Notas,
    n: u64,
    processada: &str,
    competencia: &str,
    tp_amb: &str,
) -> Registro {
    let xml = xml_da_nota(n, processada, competencia, "100.00")
        .replace("<tpAmb>2</tpAmb>", &format!("<tpAmb>{tp_amb}</tpAmb>"));
    let registro = Registro::da_nfse(&ler_nfse(&xml).unwrap());
    notas.guardar(&registro, &xml).unwrap();
    registro
}

fn chave_nfe(modelo: u32, numero: u64) -> String {
    chave_dfe::montar(&Montar {
        cuf: 35,
        aamm: "2611",
        emitente: "11222333000181",
        modelo,
        serie: 1,
        numero,
        tp_emis: 1,
        codigo: Some(12_345_670 + numero),
    })
    .unwrap()
}

/// Guarda uma NF-e (ou NFC-e) autorizada, com o `nfeProc` na pasta.
fn guardar_nfe(
    pasta: &NotasNfe,
    modelo: u32,
    numero: u64,
    emissao: &str,
    valor: &str,
) -> RegistroNfe {
    let chave = chave_nfe(modelo, numero);
    let r = RegistroNfe {
        chave: chave.clone(),
        serie: "1".into(),
        numero: numero.to_string(),
        emissao: emissao.into(),
        valor: valor.into(),
        ambiente: "producao".into(),
        ..RegistroNfe::default()
    };
    pasta.guardar_pendente(&r, "<NFe>assinada</NFe>").unwrap();
    pasta
        .concluir(
            &chave,
            SituacaoNfe::Autorizada,
            Some(&format!("<nfeProc>{chave}</nfeProc>")),
            "135260000000001",
            "100",
        )
        .unwrap();
    pasta.registro(&chave).unwrap()
}

fn evento(pasta: &NotasNfe, chave: &str, tipo: &str, sequencia: u32) {
    let ev = EventoGuardado {
        tipo: tipo.into(),
        sequencia,
        protocolo: "135260000000099".into(),
    };
    pasta
        .guardar_evento(
            chave,
            &ev,
            &format!("<procEventoNFe>{tipo}-{sequencia}</procEventoNFe>"),
            "",
        )
        .unwrap();
}

/// O conteudo de cada arquivo do `.zip`, por nome.
fn ler_zip(caminho: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(caminho).unwrap()).unwrap();
    let mut saida = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).unwrap();
        saida.insert(f.name().unwrap().to_string(), bytes);
    }
    saida
}

struct Ensaio {
    p: PastaTemporaria,
    nfse: Notas,
    nfe: NotasNfe,
    nfce: NotasNfe,
}

impl Ensaio {
    fn novo(rotulo: &str) -> Self {
        let p = PastaTemporaria::nova(rotulo);
        let raiz = p.caminho().join("notas");
        let nfse = Notas::abrir(&raiz).unwrap();
        let nfe = NotasNfe::abrir(&raiz).unwrap();
        let nfce = NotasNfe::abrir_nfce(&raiz).unwrap();
        Self { p, nfse, nfe, nfce }
    }

    fn raiz(&self) -> std::path::PathBuf {
        self.p.caminho().join("notas")
    }

    fn destino(&self) -> std::path::PathBuf {
        self.p.caminho().join("notas-2026-11.zip")
    }
}

/// Novembro de 2026 com os tres modelos: NFS-e de competencia de novembro emitida em dezembro, NFS-e cancelada, NFS-e
/// de outubro; NF-e autorizada com carta de correcao, NF-e cancelada com o evento, NFC-e autorizada.
fn novembro(e: &Ensaio) {
    guardar(&e.nfse, 1, "2026-12-02T09:00:00-03:00", "2026-11-30");
    guardar(&e.nfse, 2, "2026-11-10T09:00:00-03:00", "2026-11-10");
    assert!(e
        .nfse
        .marcar_cancelada_com_evento(&chave(2), &evento_xml(&chave(2), "101101", 1))
        .unwrap());
    guardar(&e.nfse, 3, "2026-11-05T09:00:00-03:00", "2026-10-28");

    let a = guardar_nfe(&e.nfe, 55, 1, "2026-11-03T10:00:00-03:00", "200.50");
    evento(&e.nfe, &a.chave, "110110", 1);
    let b = guardar_nfe(&e.nfe, 55, 2, "2026-11-04T10:00:00-03:00", "30.00");
    evento(&e.nfe, &b.chave, "110111", 1);
    guardar_nfe(&e.nfe, 55, 3, "2026-12-01T10:00:00-03:00", "999.00");
    guardar_nfe(&e.nfce, 65, 1, "2026-11-20T18:00:00-03:00", "19.90");
}

#[test]
fn o_zip_tem_os_xml_os_eventos_e_as_listas_byte_a_byte() {
    let e = Ensaio::novo("pacote-completo");
    novembro(&e);
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert_eq!(
        (sel.nfse.len(), sel.nfe.len(), sel.nfce.len()),
        (2, 2, 1),
        "{sel:?}"
    );
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(resumo.caminho, e.destino());
    assert_eq!((resumo.nfse, resumo.nfe, resumo.nfce), (2, 2, 1));
    assert!(resumo.sem_xml.is_empty(), "{:?}", resumo.sem_xml);

    let dentro = ler_zip(&e.destino());
    let nomes: Vec<&str> = dentro.keys().map(String::as_str).collect();
    let (a, b, n) = (chave_nfe(55, 1), chave_nfe(55, 2), chave_nfe(65, 1));
    let mut esperados = vec![
        format!("nfse/{}.xml", chave(1)),
        format!("nfse/{}.xml", chave(2)),
        format!("nfse/{}-101101-1.xml", chave(2)),
        "nfse/notas.csv".into(),
        format!("nfe/{a}.xml"),
        format!("nfe/{a}-110110-1.xml"),
        format!("nfe/{b}.xml"),
        format!("nfe/{b}-110111-1.xml"),
        "nfe/notas.csv".into(),
        format!("nfce/{n}.xml"),
        "nfce/notas.csv".into(),
    ];
    esperados.sort();
    assert_eq!(nomes, esperados);
    assert_eq!(resumo.arquivos, esperados.len());

    // byte a byte contra os arquivos da pasta
    for r in &sel.nfse {
        let origem = e.nfse.caminho_do_xml(&r.chave, &r.emissao).unwrap();
        assert_eq!(
            dentro[&format!("nfse/{}.xml", r.chave)],
            std::fs::read(origem).unwrap()
        );
    }
    for (pasta, nome, lista) in [(&e.nfe, "nfe", &sel.nfe), (&e.nfce, "nfce", &sel.nfce)] {
        for r in lista {
            let proc = pasta.caminho_do_proc(&r.chave).unwrap();
            assert_eq!(
                dentro[&format!("{nome}/{}.xml", r.chave)],
                std::fs::read(proc).unwrap()
            );
        }
    }
    assert_eq!(
        dentro[&format!("nfe/{b}-110111-1.xml")],
        b"<procEventoNFe>110111-1</procEventoNFe>".to_vec(),
        "o evento de cancelamento vai no pacote"
    );
    // as listas sao as de hoje, com a situacao: a cancelada entra
    assert_eq!(dentro["nfse/notas.csv"], csv(&sel.nfse).into_bytes());
    assert_eq!(dentro["nfe/notas.csv"], nfe::csv(&sel.nfe).into_bytes());
    let lista = String::from_utf8(dentro["nfse/notas.csv"].clone()).unwrap();
    assert!(lista.contains(";cancelada;"), "{lista}");
    // a nota de dezembro e a de outubro nao entram
    assert!(!dentro.contains_key(&format!("nfse/{}.xml", chave(3))));
    assert!(!dentro.contains_key(&format!("nfe/{}.xml", chave_nfe(55, 3))));

    // so' autorizada soma; a cancelada vai a parte: NFS-e 100,00, NF-e 200,50, NFC-e 19,90 / canceladas 100,00 e 30,00
    assert_eq!(
        resumo.totais.frase(),
        "5 notas · R$ 320,40 autorizadas · 2 canceladas (R$ 130,00)"
    );
}

#[test]
fn modelo_sem_nota_no_mes_nao_tem_pasta_no_zip() {
    let e = Ensaio::novo("pacote-so-servico");
    guardar(&e.nfse, 1, "2026-11-10T09:00:00-03:00", "2026-11-10");
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Emissao).unwrap();
    sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    let nomes: Vec<String> = ler_zip(&e.destino()).into_keys().collect();
    assert_eq!(
        nomes,
        [format!("nfse/{}.xml", chave(1)), "nfse/notas.csv".into()]
    );
}

#[test]
fn nota_sem_xml_na_pasta_consta_da_lista_e_fica_fora_do_zip() {
    let e = Ensaio::novo("pacote-sem-xml");
    novembro(&e);
    let sem = e
        .nfse
        .caminho_do_xml(&chave(1), "2026-12-02T09:00:00-03:00")
        .unwrap();
    std::fs::remove_file(sem).unwrap();
    // a NF-e 2 so' tem a assinada (sem resposta): nao ha nfeProc
    let pendente = RegistroNfe {
        chave: chave_nfe(55, 9),
        serie: "1".into(),
        numero: "9".into(),
        emissao: "2026-11-25T10:00:00-03:00".into(),
        valor: "5.00".into(),
        ..RegistroNfe::default()
    };
    e.nfe.guardar_pendente(&pendente, "<NFe>x</NFe>").unwrap();

    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    // sem o XML, a nota 1 cai pela emissao (dezembro) e sai do mes: o aviso e' da competencia que nao se le
    assert_eq!(sel.nfse.len(), 1, "{:?}", sel.nfse);
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(resumo.sem_xml, [chave_nfe(55, 9)]);
    let dentro = ler_zip(&e.destino());
    assert!(!dentro.contains_key(&format!("nfe/{}.xml", chave_nfe(55, 9))));
    let lista = String::from_utf8(dentro["nfe/notas.csv"].clone()).unwrap();
    assert!(
        lista.contains(&chave_nfe(55, 9)) && lista.contains(";pendente;"),
        "{lista}"
    );

    // NFS-e do mes sem XML: consta da lista, sem o arquivo
    let sem = e
        .nfse
        .caminho_do_xml(&chave(2), "2026-11-10T09:00:00-03:00")
        .unwrap();
    std::fs::remove_file(sem).unwrap();
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Emissao).unwrap();
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert!(resumo.sem_xml.contains(&chave(2)), "{:?}", resumo.sem_xml);
    let dentro = ler_zip(&e.destino());
    assert!(!dentro.contains_key(&format!("nfse/{}.xml", chave(2))));
    let lista = String::from_utf8(dentro["nfse/notas.csv"].clone()).unwrap();
    assert!(lista.contains(&chave(2)), "{lista}");
}

#[test]
fn mes_sem_nota_nao_cria_arquivo() {
    let e = Ensaio::novo("pacote-vazio");
    novembro(&e);
    let sel = selecionar_mes(&e.raiz(), "2025-01", Por::Competencia).unwrap();
    assert!(sel.vazia());
    assert_eq!(sel.gravar_zip(&e.raiz(), &e.destino()).unwrap(), None);
    assert!(!e.destino().exists());
    let nomes: Vec<_> = std::fs::read_dir(e.p.caminho())
        .unwrap()
        .map(|d| d.unwrap().file_name())
        .collect();
    assert_eq!(nomes.len(), 1, "so' a pasta de notas: {nomes:?}");
}

#[test]
fn falha_na_gravacao_nao_deixa_zip_pela_metade_nem_temporario() {
    let e = Ensaio::novo("pacote-atomico");
    novembro(&e);
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    // o destino e' uma pasta com coisas dentro: o zip ja esta todo montado e a troca de nome falha
    let ocupado = e.p.caminho().join("ocupado");
    std::fs::create_dir(&ocupado).unwrap();
    std::fs::write(ocupado.join("dentro.txt"), b"intacto").unwrap();
    assert_eq!(
        sel.gravar_zip(&e.raiz(), &ocupado).unwrap_err(),
        ErroNotas::Gravacao
    );
    assert_eq!(
        std::fs::read(ocupado.join("dentro.txt")).unwrap(),
        b"intacto"
    );
    let sobras: Vec<_> = std::fs::read_dir(e.p.caminho())
        .unwrap()
        .map(|d| d.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("tmp") || n.ends_with(".zip"))
        .collect();
    assert!(sobras.is_empty(), "{sobras:?}");

    // gravar de novo por cima troca o arquivo inteiro
    sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    let antes = ler_zip(&e.destino());
    sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(ler_zip(&e.destino()), antes);
}

#[test]
fn a_pasta_de_notas_fica_como_estava() {
    let e = Ensaio::novo("pacote-so-copia");
    novembro(&e);
    let antes = (
        e.nfse.listar().unwrap(),
        e.nfe.listar().unwrap(),
        e.nfce.listar().unwrap(),
    );
    selecionar_mes(&e.raiz(), "2026-11", Por::Competencia)
        .unwrap()
        .gravar_zip(&e.raiz(), &e.destino())
        .unwrap();
    assert_eq!(
        antes,
        (
            e.nfse.listar().unwrap(),
            e.nfe.listar().unwrap(),
            e.nfce.listar().unwrap()
        )
    );
}

#[test]
fn mes_mal_escrito_e_recusado_e_a_competencia_so_vale_para_servico() {
    let e = Ensaio::novo("pacote-mes");
    assert_eq!(
        selecionar_mes(&e.raiz(), "2026-13", Por::Competencia).unwrap_err(),
        ErroNotas::DataInvalida
    );
    novembro(&e);
    // a NF-e de 01/12 nao e' de novembro, em nenhum dos dois modos
    for por in [Por::Emissao, Por::Competencia] {
        let sel = selecionar_mes(&e.raiz(), "2026-11", por).unwrap();
        assert_eq!(sel.nfe.len(), 2, "{por:?}");
    }
    // as NFS-e mudam: de competencia 1 e 2; de emissao 2 e 3
    let por_comp = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    let por_emis = selecionar_mes(&e.raiz(), "2026-11", Por::Emissao).unwrap();
    let numeros = |l: &[Registro]| {
        let mut v: Vec<String> = l.iter().map(|r| r.numero.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(numeros(&por_comp.nfse), ["1", "2"]);
    assert_eq!(numeros(&por_emis.nfse), ["2", "3"]);
}

/// Nota de homologacao (ambiente de testes) nao entra: nem XML, nem lista, nem totais; o LEIA-ME diz quantas.
#[test]
fn nota_de_homologacao_fica_fora_do_pacote_e_o_leia_me_diz_quantas() {
    let e = Ensaio::novo("pacote-homologacao");
    novembro(&e);
    let antes = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    guardar_no(&e.nfse, 4, "2026-11-12T09:00:00-03:00", "2026-11-12", "2");
    guardar_nfe(&e.nfe, 55, 4, "2026-11-06T10:00:00-03:00", "77.00");
    guardar_nfe(&e.nfce, 65, 2, "2026-11-21T18:00:00-03:00", "5.00");
    // o registro da NF-e guarda o ambiente que a montagem disse; aqui o de teste e' trocado direto no indice
    regravar_ambiente(&e.nfe, &chave_nfe(55, 4));
    regravar_ambiente(&e.nfce, &chave_nfe(65, 2));

    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert_eq!(sel.homologacao, 3, "{sel:?}");
    assert_eq!(
        (sel.nfse.len(), sel.nfe.len(), sel.nfce.len()),
        (antes.nfse.len(), antes.nfe.len(), antes.nfce.len())
    );
    assert_eq!(sel.totais(), antes.totais(), "homologacao nao soma");
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(resumo.homologacao, 3);
    let dentro = ler_zip(&e.destino());
    for chave in [chave(4), chave_nfe(55, 4), chave_nfe(65, 2)] {
        assert!(
            dentro.keys().all(|k| !k.contains(&chave)),
            "{chave} fora dos XML"
        );
        for lista in ["nfse/notas.csv", "nfe/notas.csv", "nfce/notas.csv"] {
            let texto = String::from_utf8(dentro[lista].clone()).unwrap();
            assert!(!texto.contains(&chave), "{chave} fora de {lista}");
        }
    }
    let leia = String::from_utf8(dentro["LEIA-ME.txt"].clone()).unwrap();
    assert!(leia.contains("3 notas de homologação"), "{leia}");
}

/// Troca o ambiente de uma nota do indice da NF-e para homologacao (como a montagem grava a nota de teste).
fn regravar_ambiente(pasta: &NotasNfe, chave: &str) {
    let indice = pasta.pasta().join("indice.json");
    let texto = std::fs::read_to_string(&indice).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&texto).unwrap();
    for n in v["notas"].as_array_mut().unwrap() {
        if n["chave"] == chave {
            n["ambiente"] = "homologacao".into();
        }
    }
    std::fs::write(&indice, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(pasta.registro(chave).unwrap().ambiente, "homologacao");
}

/// NFS-e cancelada SEM o evento guardado (cancelada antes de a pasta guardar eventos): so' na lista, sem o XML, para
/// quem le os XML nao contar a nota como receita; o LEIA-ME manda buscar o evento. Com o evento, vai a nota e o evento.
#[test]
fn nfse_cancelada_sem_o_evento_vai_so_na_lista_e_com_o_evento_vai_inteira() {
    let e = Ensaio::novo("pacote-cancelada");
    guardar(&e.nfse, 1, "2026-11-10T09:00:00-03:00", "2026-11-10");
    guardar(&e.nfse, 2, "2026-11-11T09:00:00-03:00", "2026-11-11");
    e.nfse.marcar_cancelada(&chave(2)).unwrap();

    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert_eq!(sel.nfse_canceladas_sem_evento, [chave(2)]);
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(resumo.nfse_canceladas_sem_evento, [chave(2)]);
    let dentro = ler_zip(&e.destino());
    assert!(!dentro.contains_key(&format!("nfse/{}.xml", chave(2))));
    assert!(dentro.contains_key(&format!("nfse/{}.xml", chave(1))));
    let lista = String::from_utf8(dentro["nfse/notas.csv"].clone()).unwrap();
    assert!(
        lista.contains(&chave(2)) && lista.contains(";cancelada;"),
        "{lista}"
    );
    let leia = String::from_utf8(dentro["LEIA-ME.txt"].clone()).unwrap();
    assert!(
        leia.contains(&chave(2)) && leia.contains("Conferir situação na Sefin"),
        "{leia}"
    );

    // o evento chega (pela atualizacao): a nota e o evento vao, sem LEIA-ME
    e.nfse
        .guardar_evento(&chave(2), &evento_xml(&chave(2), "101101", 1))
        .unwrap();
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert!(sel.nfse_canceladas_sem_evento.is_empty());
    sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    let dentro = ler_zip(&e.destino());
    assert!(dentro.contains_key(&format!("nfse/{}.xml", chave(2))));
    assert_eq!(
        dentro[&format!("nfse/{}-101101-1.xml", chave(2))],
        evento_xml(&chave(2), "101101", 1).into_bytes()
    );
    assert!(!dentro.contains_key("LEIA-ME.txt"));
}

/// O evento guardado: so' o registrado e so' o desta nota; o reindexar o reconhece (nao conta como arquivo estranho) e,
/// sem o indice anterior, devolve a nota a cancelada por causa dele.
#[test]
fn evento_guardado_so_o_desta_nota_e_o_reindexar_devolve_a_cancelada() {
    let e = Ensaio::novo("pacote-evento");
    guardar(&e.nfse, 1, "2026-11-10T09:00:00-03:00", "2026-11-10");
    guardar(&e.nfse, 2, "2026-11-11T09:00:00-03:00", "2026-11-11");
    // de outra nota, ou so' o pedido (sem o processamento): recusado
    assert_eq!(
        e.nfse
            .guardar_evento(&chave(1), &evento_xml(&chave(2), "101101", 1)),
        Err(ErroNotas::Corrompido)
    );
    let so_pedido = evento_xml(&chave(1), "101101", 1)
        .replace("<dhProc>2026-11-25T10:00:05-03:00</dhProc>", "");
    assert_eq!(
        e.nfse.guardar_evento(&chave(1), &so_pedido),
        Err(ErroNotas::Corrompido)
    );
    assert!(!e.nfse.marcar_cancelada_com_evento(&chave(1), "").unwrap());
    assert!(e
        .nfse
        .marcar_cancelada_com_evento(&chave(2), &evento_xml(&chave(2), "101101", 1))
        .unwrap());

    // o indice se perde: a 2 volta cancelada pelo evento, a 1 (sem evento) volta autorizada
    std::fs::remove_file(e.nfse.pasta().join("indice.json")).unwrap();
    let feito = e.nfse.reindexar().unwrap();
    assert_eq!((feito.notas, feito.ignorados, feito.canceladas), (2, 0, 1));
    let lista = e.nfse.listar().unwrap();
    let situacao = |n| lista.iter().find(|r| r.chave == chave(n)).unwrap().situacao;
    assert_eq!(situacao(2), Situacao::Cancelada);
    assert_eq!(situacao(1), Situacao::Autorizada);
}

/// Com o modelo configurado em teste, a nota de homologacao dele entra, com aviso (quem testa ve o pacote como sera);
/// a dos modelos em producao continua fora.
#[test]
fn com_o_modelo_em_teste_a_nota_de_homologacao_entra_com_aviso() {
    let e = Ensaio::novo("pacote-em-teste");
    guardar_no(&e.nfse, 4, "2026-11-12T09:00:00-03:00", "2026-11-12", "2");
    guardar_nfe(&e.nfe, 55, 4, "2026-11-06T10:00:00-03:00", "77.00");
    regravar_ambiente(&e.nfe, &chave_nfe(55, 4));
    let so_servico = EmTeste {
        nfse: true,
        ..EmTeste::default()
    };
    let sel = selecionar_mes_em(&e.raiz(), "2026-11", Por::Competencia, so_servico).unwrap();
    assert_eq!((sel.nfse.len(), sel.nfe.len()), (1, 0));
    assert_eq!((sel.homologacao_dentro, sel.homologacao), (1, 1));
    // quem so' pede os totais nao tem pacote nenhum na mao
    let da_conta = sel.avisos_dos_totais().join("\n");
    assert!(
        da_conta.contains("entrou na conta") && da_conta.contains("ficou fora da conta"),
        "{da_conta}"
    );
    assert!(!da_conta.contains("pacote"), "{da_conta}");
    let avisos = sel.avisos_da_selecao().join("\n");
    assert!(
        avisos.contains("1 nota de homologação") && avisos.contains("está no pacote"),
        "{avisos}"
    );
    assert!(avisos.contains("ficou fora do pacote"), "{avisos}");
    let resumo = sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    assert_eq!(resumo.homologacao_dentro, 1);
    let dentro = ler_zip(&e.destino());
    assert!(dentro.contains_key(&format!("nfse/{}.xml", chave(4))));
    assert!(dentro.contains_key("LEIA-ME.txt"));
}

/// O total que parece certo e nao e' engana: a nota que pode existir e nao esta' na conta, a que entrou sem se saber se vale e a
/// de valor ilegivel sao ditas, nos totais e no `LEIA-ME.txt`.
#[test]
fn os_totais_dizem_o_que_os_deixa_em_duvida() {
    let e = Ensaio::novo("totais-em-duvida");
    guardar(&e.nfse, 1, "2026-11-12T09:00:00-03:00", "2026-11-12");
    let certos = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert_eq!(certos.avisos_dos_totais(), Vec::<String>::new());

    // o XML some; uma NF-e tem o valor ilegivel; e uma DPS foi enviada em 15/11 sem resposta
    let r = guardar(&e.nfse, 2, "2026-11-13T09:00:00-03:00", "2026-11-13");
    std::fs::remove_file(e.nfse.caminho_do_xml(&r.chave, &r.emissao).unwrap()).unwrap();
    guardar_nfe(&e.nfe, 55, 9, "2026-11-06T10:00:00-03:00", "nada");
    let enviada = chrono::DateTime::parse_from_rfc3339("2026-11-15T10:00:00-03:00").unwrap();
    for (numero, ambiente) in [(3, 1), (4, 2)] {
        e.nfse
            .anotar_sem_resposta(&SemResposta {
                serie: "1".into(),
                numero,
                ambiente,
                enviada_em: enviada.timestamp(),
                ..SemResposta::default()
            })
            .unwrap();
    }
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    let avisos = sel.avisos_dos_totais().join("\n");
    // a DPS de teste nao conta: a NFS-e esta' em producao
    for frase in [
        "1 nota de serviço enviada sem resposta da Sefin está fora da conta",
        "1 nota com o valor ilegível está fora da soma",
        "1 nota de serviço entrou na conta como de produção",
        "1 nota de serviço entrou pela data de emissão",
    ] {
        assert!(avisos.contains(frase), "{frase}: {avisos}");
    }
    assert_eq!(
        sel.totais_para_json()["avisos"].as_array().unwrap().len(),
        4
    );
    sel.gravar_zip(&e.raiz(), &e.destino()).unwrap().unwrap();
    let leia = String::from_utf8(ler_zip(&e.destino())["LEIA-ME.txt"].clone()).unwrap();
    assert!(leia.contains("sem resposta da Sefin"), "{leia}");

    // a previa da janela, o `exportar --zip` e o celular mostram estes
    let da_selecao = sel.avisos_da_selecao().join("\n");
    assert!(da_selecao.contains("sem resposta da Sefin"), "{da_selecao}");
    assert_eq!(leia.matches("sem resposta da Sefin").count(), 1, "{leia}");

    // enviada em novembro nao pode ser de dezembro; pode ser da competencia de outubro, mas nao da emissao dele
    let quantas = |mes, por| {
        selecionar_mes(&e.raiz(), mes, por)
            .unwrap()
            .nfse_sem_resposta
    };
    assert_eq!(quantas("2026-12", Por::Competencia), Some(0));
    assert_eq!(quantas("2026-10", Por::Competencia), Some(1));
    assert_eq!(quantas("2026-10", Por::Emissao), Some(0));

    // a anotacao que nao diz o ambiente pode ser de producao: conta
    std::fs::write(
        e.nfse
            .pasta()
            .join("sem_resposta")
            .join("1-5-producao.json"),
        format!(
            "{{\"serie\":\"1\",\"numero\":5,\"enviada_em\":{}}}",
            enviada.timestamp()
        ),
    )
    .unwrap();
    assert_eq!(quantas("2026-11", Por::Emissao), Some(2));

    // a anotacao que nao se le nao vira "nenhuma"
    std::fs::write(
        e.nfse
            .pasta()
            .join("sem_resposta")
            .join("1-3-producao.json"),
        "{",
    )
    .unwrap();
    let sel = selecionar_mes(&e.raiz(), "2026-11", Por::Competencia).unwrap();
    assert_eq!(sel.nfse_sem_resposta, None);
    assert!(sel
        .avisos_dos_totais()
        .iter()
        .any(|a| a.contains("Não deu para ler")));
}
