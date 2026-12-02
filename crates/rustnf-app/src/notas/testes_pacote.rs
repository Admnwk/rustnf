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
use super::testes_mes::guardar;
use super::*;
use crate::testes_comuns::PastaTemporaria;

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
        ambiente: "homologacao".into(),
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
    e.nfse.marcar_cancelada(&chave(2)).unwrap();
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
