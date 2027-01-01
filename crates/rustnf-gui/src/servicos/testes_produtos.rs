// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cadastro de produtos da janela e' o cadastro comum da aplicacao: o que a janela guarda, a linha de comando le, e o
//! contrario; o arquivo antigo da janela passa ao cadastro comum uma vez.

use std::sync::Arc;

use rustnf_app::cadastros::{
    Cadastros, Conjunto, IbsCbsDoProduto, IcmsDoProduto, Modo, PisCofinsDoProduto,
    Produto as ProdutoDoCadastro,
};
use rustnf_app::config::Config;

use super::*;
use crate::modelo::nfe_fiscal::{Icms, Origem};
use crate::modelo::nfe_produtos::{self, Fixado, Produto, ARQUIVO_MIGRADO};
use crate::testes_comuns::{servicos_de_teste, PastaTemporaria};

struct Ensaio {
    pasta: PastaTemporaria,
    servicos: Servicos,
    config: Config,
}

fn ensaio(crt: u8) -> Ensaio {
    let pasta = PastaTemporaria::nova("produtos");
    let notas = pasta.caminho().join("notas");
    std::fs::create_dir_all(&notas).unwrap();
    let mut config = Config::default();
    config.notas.pasta = notas.to_string_lossy().into_owned();
    config.nfe.crt = crt;
    let (servicos, _) = servicos_de_teste(
        &pasta.caminho().join("rustnf.toml"),
        Arc::new(super::ConexaoReal),
    );
    Ensaio {
        pasta,
        servicos,
        config,
    }
}

impl Ensaio {
    fn comum(&self) -> Conjunto<ProdutoDoCadastro> {
        Cadastros::abrir(&self.config.notas.pasta)
            .unwrap()
            .conjunto()
    }

    fn notas(&self) -> std::path::PathBuf {
        self.pasta.caminho().join("notas")
    }
}

fn da_janela(codigo: &str, descricao: &str) -> Produto {
    Produto {
        codigo: codigo.into(),
        descricao: descricao.into(),
        valor: "15,90".into(),
        ncm: "09012100".into(),
        ..Produto::default()
    }
}

#[test]
fn o_que_a_janela_guarda_a_linha_de_comando_le_e_o_contrario() {
    let e = ensaio(1);
    let mut p = da_janela("C1", "Cafe torrado 500g");
    p.origem = Origem::Fabricou;
    p.origem_mercadoria = 1;
    p.fixado = Fixado {
        icms: Some(Icms::SemDestaque),
        pis_cst: Some("49".into()),
        ..Fixado::default()
    };
    assert_eq!(e.servicos.guardar_produtos(&e.config, vec![p]).unwrap(), 1);
    let gravado = e.comum().resolver("C1").unwrap();
    assert_eq!(gravado.valor_unitario, "15.90");
    assert!(gravado.producao_propria);
    assert_eq!(
        gravado.icms,
        Some(IcmsDoProduto {
            codigo: "102".into(),
            orig: Some(1),
            p_icms: String::new(),
        }),
        "o comportamento vira o CSOSN do regime"
    );
    assert_eq!(gravado.pis.as_ref().unwrap().cst, "49");
    assert_eq!(gravado.cofins.as_ref().unwrap().cst, "49");
    // o que a linha de comando guarda, a janela ve
    e.comum()
        .gravar(
            ProdutoDoCadastro {
                codigo: "A1".into(),
                descricao: "Acucar 1kg".into(),
                ncm: "17019900".into(),
                unidade: "UN".into(),
                valor_unitario: "5.2".into(),
                icms: Some(IcmsDoProduto {
                    codigo: "500".into(),
                    ..IcmsDoProduto::default()
                }),
                ..ProdutoDoCadastro::default()
            },
            Modo::Criar,
        )
        .unwrap();
    let lido = e.servicos.ler_produtos(&e.config);
    assert_eq!(lido.aviso, None);
    let a1 = lido
        .cadastro
        .produtos
        .iter()
        .find(|p| p.codigo == "A1")
        .unwrap();
    assert_eq!(a1.valor, "5,20");
    assert_eq!(a1.fixado.icms, Some(Icms::JaCobradoAntes));
    assert_eq!(a1.origem, Origem::Revende);
}

#[test]
fn editar_na_janela_nao_perde_o_que_ela_nao_mostra() {
    let e = ensaio(3);
    let completo = ProdutoDoCadastro {
        codigo: "C1".into(),
        descricao: "Cafe torrado 500g".into(),
        ncm: "09012100".into(),
        unidade: "UN".into(),
        valor_unitario: "15.1234".into(),
        gtin: "7891000100103".into(),
        cbenef: "SP123456".into(),
        icms: Some(IcmsDoProduto {
            codigo: "20".into(),
            orig: Some(0),
            p_icms: "18".into(),
        }),
        pis: Some(PisCofinsDoProduto {
            cst: "01".into(),
            aliquota: "1.65".into(),
        }),
        cofins: Some(PisCofinsDoProduto {
            cst: "02".into(),
            aliquota: "7.6".into(),
        }),
        ibscbs: Some(IbsCbsDoProduto {
            cst: "000".into(),
            cclass_trib: "000001".into(),
        }),
        ..ProdutoDoCadastro::default()
    };
    let gravado = e.comum().gravar(completo, Modo::Criar).unwrap();
    let mut na_tela = e
        .servicos
        .ler_produtos(&e.config)
        .cadastro
        .produtos
        .remove(0);
    assert_eq!(
        na_tela.valor, "15,1234",
        "o preco com centavo quebrado aparece como esta', sem arredondar"
    );
    assert_eq!(na_tela.fixado.icms_codigo.as_deref(), Some("20"));
    assert_eq!(na_tela.fixado.aliquota_icms, "18");
    // a pessoa so' troca a descricao: o resto fica como a linha de comando gravou
    na_tela.descricao = "Cafe torrado 500 g".into();
    e.servicos
        .guardar_produtos(&e.config, vec![na_tela])
        .unwrap();
    let depois = e.comum().resolver("C1").unwrap();
    assert_eq!(
        depois,
        ProdutoDoCadastro {
            descricao: "Cafe torrado 500 g".into(),
            ..gravado.clone()
        }
    );
    // trocar o PIS na tela refaz os dois grupos (a tela tem um CST so' para os dois)
    let mut na_tela = e
        .servicos
        .ler_produtos(&e.config)
        .cadastro
        .produtos
        .remove(0);
    na_tela.fixado.pis_cst = Some("49".into());
    na_tela.valor = "16,00".into();
    e.servicos
        .guardar_produtos(&e.config, vec![na_tela])
        .unwrap();
    let depois = e.comum().resolver("C1").unwrap();
    assert_eq!(depois.valor_unitario, "16.00");
    assert_eq!(
        (depois.pis.unwrap().cst, depois.cofins.unwrap().cst),
        ("49".to_string(), "49".to_string())
    );
    assert_eq!(depois.gtin, gravado.gtin);
    assert_eq!(depois.icms, gravado.icms);
}

#[test]
fn o_arquivo_antigo_passa_uma_vez_e_fica_guardado() {
    let e = ensaio(1);
    // o cadastro comum ja tem o C1: ele vence o do arquivo antigo
    e.comum()
        .gravar(
            ProdutoDoCadastro {
                codigo: "c1".into(),
                descricao: "Cafe do comum".into(),
                ncm: "09012100".into(),
                unidade: "UN".into(),
                ..ProdutoDoCadastro::default()
            },
            Modo::Criar,
        )
        .unwrap();
    let mut antigo = nfe_produtos::Cadastro::default();
    antigo.guardar(da_janela("C1", "Cafe do arquivo antigo"));
    antigo.guardar(da_janela("CX/12", "Caixa com 12"));
    antigo.guardar(da_janela("", "Sacola"));
    let mut fixado = da_janela("F9", "Filtro");
    fixado.fixado.icms = Some(Icms::NaoTributado);
    fixado.origem_mercadoria = 2;
    antigo.guardar(fixado);
    std::fs::write(e.notas().join(nfe_produtos::ARQUIVO), antigo.codificar()).unwrap();

    let lido = e.servicos.ler_produtos(&e.config);
    let aviso = lido.aviso.unwrap();
    assert!(aviso.contains("CX/12 → CX-12"), "{aviso}");
    let codigos: Vec<String> = e
        .comum()
        .listar("")
        .unwrap()
        .into_iter()
        .map(|p| p.codigo)
        .collect();
    assert_eq!(codigos, ["c1", "CX-12", "F9", "Sacola"]);
    assert_eq!(e.comum().resolver("c1").unwrap().descricao, "Cafe do comum");
    assert_eq!(
        e.comum().resolver("F9").unwrap().icms,
        Some(IcmsDoProduto {
            codigo: "400".into(),
            orig: Some(2),
            p_icms: String::new(),
        })
    );
    assert!(!e.notas().join(nfe_produtos::ARQUIVO).exists());
    assert!(
        e.notas().join(ARQUIVO_MIGRADO).exists(),
        "o arquivo antigo fica guardado"
    );
    // apagado no cadastro comum, nao volta na leitura seguinte
    e.servicos
        .apagar_produto(&e.config, &da_janela("Sacola", "Sacola"))
        .unwrap();
    let lido = e.servicos.ler_produtos(&e.config);
    assert_eq!(lido.aviso, None);
    assert!(!lido.cadastro.produtos.iter().any(|p| p.codigo == "Sacola"));
    assert_eq!(lido.cadastro.produtos.len(), 3);
}

#[test]
fn arquivo_antigo_ilegivel_nao_e_mexido_e_produto_sem_codigo_ganha_o_da_descricao() {
    let e = ensaio(1);
    std::fs::write(e.notas().join(nfe_produtos::ARQUIVO), b"{ nao e json").unwrap();
    let lido = e.servicos.ler_produtos(&e.config);
    assert_eq!(lido.aviso.as_deref(), Some(produtos::AVISO_ANTIGO_ILEGIVEL));
    assert!(e.notas().join(nfe_produtos::ARQUIVO).exists());
    std::fs::remove_file(e.notas().join(nfe_produtos::ARQUIVO)).unwrap();
    // outro produto ja usa o codigo que a descricao daria: o novo ganha um numero
    e.servicos
        .guardar_produtos(&e.config, vec![da_janela("sacola", "Sacola de papel")])
        .unwrap();
    e.servicos
        .guardar_produtos(&e.config, vec![da_janela("", "Sacola")])
        .unwrap();
    // o mesmo produto sem codigo, de novo: e' o mesmo (troca), nao um terceiro
    e.servicos
        .guardar_produtos(&e.config, vec![da_janela("", "Sacola")])
        .unwrap();
    let codigos: Vec<String> = e
        .comum()
        .listar("")
        .unwrap()
        .into_iter()
        .map(|p| p.codigo)
        .collect();
    assert_eq!(codigos, ["sacola", "Sacola 2"]);
    // codigo com barra digitado na tela: a recusa do cadastro, em palavras
    let erro = e
        .servicos
        .guardar_produtos(&e.config, vec![da_janela("A/B", "Barra")])
        .unwrap_err()
        .texto();
    assert!(erro.contains("barra"), "{erro}");
}

/// Trocar o codigo na tela leva junto o que ela nao mostra, nunca engole outro produto e nunca perde o editado.
#[test]
fn trocar_o_codigo_na_tela_nao_perde_nem_engole_produto() {
    let e = ensaio(1);
    let mut cafe = da_janela("P1", "Cafe").para_cadastro("P1".into(), None, 1);
    cafe.gtin = "7891000100103".into();
    e.comum().gravar(cafe, Modo::Criar).unwrap();
    e.servicos
        .guardar_produtos(&e.config, vec![da_janela("P2", "Filtro")])
        .unwrap();
    let na_tela = |codigo: &str| {
        let l = e.servicos.ler_produtos(&e.config).cadastro.produtos;
        l.into_iter().find(|p| p.codigo == codigo)
    };
    let codigos = || -> Vec<String> {
        let l = e.servicos.ler_produtos(&e.config).cadastro.produtos;
        l.into_iter().map(|p| p.codigo).collect()
    };
    let salvar = |de: &str, para: &str| {
        let antes = na_tela(de).unwrap();
        let mut novo = antes.clone();
        novo.codigo = para.into();
        novo.valor = "20,00".into();
        e.servicos.salvar_produto(&e.config, &novo, Some(&antes))
    };
    // o codigo de outro produto: recusa, e os dois ficam como estavam
    let recusa = salvar("P1", "p2").unwrap_err().texto();
    assert!(recusa.contains("já é de \"Filtro\""), "{recusa}");
    assert_eq!(codigos(), ["P1", "P2"]);
    assert_eq!(na_tela("P1").unwrap().valor, "15,90");
    assert_eq!(na_tela("P2").unwrap().descricao, "Filtro");
    // um codigo livre: o antigo sai e o GTIN vai junto
    salvar("P1", "C9").unwrap();
    assert_eq!(codigos(), ["C9", "P2"]);
    assert_eq!(e.comum().resolver("C9").unwrap().gtin, "7891000100103");
    // so' a caixa, ou o codigo apagado: e' o mesmo produto
    for para in ["c9", ""] {
        let de = codigos()[0].clone();
        salvar(&de, para).unwrap();
        assert_eq!(codigos().len(), 2, "{para:?}");
        assert_eq!(e.comum().resolver("C9").unwrap().gtin, "7891000100103");
    }
    // o produto novo tambem nao engole o que ja' existe
    let novo = e
        .servicos
        .salvar_produto(&e.config, &da_janela("P2", "Outro"), None);
    assert!(novo.is_err());
    assert_eq!(na_tela("P2").unwrap().descricao, "Filtro");
}

/// O que outro programa gravou durante a edicao nao volta atras calado, e o produto novo sem codigo nao toma o lugar de
/// outro.
#[test]
fn trocar_o_codigo_ou_guardar_recusa_o_que_mudou_por_baixo() {
    let e = ensaio(1);
    e.servicos
        .salvar_produto(&e.config, &da_janela("P1", "Cafe"), None)
        .unwrap();
    let aberto = e
        .servicos
        .ler_produtos(&e.config)
        .cadastro
        .produtos
        .remove(0);
    let mut editado = aberto.clone();
    editado.descricao = "Cafe forte".into();
    let guardar = |codigo: &str| {
        let mut p = editado.clone();
        p.codigo = codigo.into();
        e.servicos.salvar_produto(&e.config, &p, Some(&aberto))
    };
    // a linha de comando muda o preco com a edicao aberta
    let mut de_fora = e.comum().resolver("P1").unwrap();
    de_fora.valor_unitario = "99.00".into();
    e.comum().gravar(de_fora, Modo::Trocar).unwrap();
    for codigo in ["P1", "P9", ""] {
        let r = guardar(codigo).unwrap_err().texto();
        assert!(r.contains("mudou no cadastro"), "{codigo:?}: {r}");
    }
    let p = e.comum().resolver("P1").unwrap();
    assert_eq!(
        (p.valor_unitario.as_str(), p.descricao.as_str()),
        ("99.00", "Cafe")
    );
    // e depois o apaga: a edicao nao o cria de novo sem os dados que a tela nao mostra
    e.comum().apagar("P1").unwrap();
    assert!(guardar("P9").is_err());
    assert!(e.comum().listar("").unwrap().is_empty());
    // dois produtos novos sem codigo e com a mesma descricao: o segundo nao muda o primeiro
    let mut filtro = da_janela("", "Filtro");
    e.servicos.salvar_produto(&e.config, &filtro, None).unwrap();
    filtro.valor = "1,00".into();
    assert!(e.servicos.salvar_produto(&e.config, &filtro, None).is_err());
    let l = e.comum().listar("").unwrap();
    assert_eq!(l.iter().filter(|p| p.valor_unitario == "15.90").count(), 1);
}

/// A classificacao que outro programa gravou depois da leitura da tela sobrevive ao produto guardado pela nota; com outro NCM e'
/// outro produto, e a tela Produtos a tira.
#[test]
fn guardar_pela_nota_nao_apaga_a_classificacao_do_arquivo() {
    let e = ensaio(3);
    let com = |class: &str| Produto {
        class_trib: class.into(),
        ..da_janela("A", "Cafe")
    };
    let no_arquivo = || {
        let c = e.servicos.ler_produtos(&e.config).cadastro;
        c.produtos
            .iter()
            .find(|p| p.codigo == "A")
            .cloned()
            .unwrap()
    };
    (e.servicos.guardar_produtos(&e.config, vec![com("200034")])).unwrap();
    let mut novo = com("");
    novo.valor = "11,00".into();
    (e.servicos.guardar_produtos(&e.config, vec![novo.clone()])).unwrap();
    let ficou = no_arquivo();
    assert_eq!(
        (ficou.class_trib.as_str(), ficou.valor.as_str()),
        ("200034", "11,00")
    );
    (e.servicos.salvar_produto(&e.config, &novo, Some(&ficou))).unwrap();
    assert_eq!(no_arquivo().class_trib, "");
    (e.servicos.guardar_produtos(&e.config, vec![com("200034")])).unwrap();
    // a nota com outra classificacao (a de antes, ou a de uma nota usada como modelo) nao a troca
    (e.servicos.guardar_produtos(&e.config, vec![com("000001")])).unwrap();
    assert_eq!(no_arquivo().class_trib, "200034");
    novo.ncm = "19053100".into();
    (e.servicos.guardar_produtos(&e.config, vec![novo])).unwrap();
    assert_eq!(no_arquivo().class_trib, "");
}

/// Guardar um produto antes de a tela ler o cadastro nao engole o aviso da passagem do arquivo antigo, nem o produto dele
/// que tem o mesmo codigo.
#[test]
fn guardar_ou_trocar_o_codigo_nao_esconde_o_aviso_da_migracao() {
    for pela_nota in [false, true] {
        let e = ensaio(1);
        let mut antigo = nfe_produtos::Cadastro::default();
        antigo.guardar(da_janela("CX/12", "Caixa com 12"));
        antigo.guardar(da_janela("P1", "Do arquivo antigo"));
        std::fs::write(e.notas().join(nfe_produtos::ARQUIVO), antigo.codificar()).unwrap();
        let guardar = |p: Produto| {
            if pela_nota {
                e.servicos.guardar_produtos(&e.config, vec![p]).map(|_| ())
            } else {
                e.servicos.salvar_produto(&e.config, &p, None).map(|_| ())
            }
        };
        if !pela_nota {
            let r = guardar(da_janela("P1", "Outro")).unwrap_err().texto();
            assert!(r.contains("Do arquivo antigo"), "{r}");
        }
        guardar(da_janela("P2", "Cafe")).unwrap();
        let lido = e.servicos.ler_produtos(&e.config);
        let aviso = lido.aviso.unwrap();
        assert!(aviso.contains("CX/12 → CX-12"), "{aviso}");
        assert_eq!(lido.cadastro.produtos.len(), 3);
        // mostrado uma vez
        assert_eq!(e.servicos.ler_produtos(&e.config).aviso, None);
    }
}

/// O arquivo antigo que nao se renomeia passa a cada gravacao: a segunda passagem, sem codigo a trocar, nao apaga o aviso
/// da primeira.
#[test]
fn trocar_o_codigo_na_migracao_se_avisa_mesmo_sem_renomear_o_arquivo() {
    let e = ensaio(1);
    let mut antigo = nfe_produtos::Cadastro::default();
    antigo.guardar(da_janela("CX/12", "Caixa com 12"));
    std::fs::write(e.notas().join(nfe_produtos::ARQUIVO), antigo.codificar()).unwrap();
    // o nome do arquivo guardado e' uma pasta com conteudo: o rename falha em qualquer sistema
    std::fs::create_dir_all(e.notas().join(ARQUIVO_MIGRADO).join("x")).unwrap();
    for codigo in ["P1", "P2"] {
        e.servicos
            .guardar_produtos(&e.config, vec![da_janela(codigo, codigo)])
            .unwrap();
    }
    let aviso = e.servicos.ler_produtos(&e.config).aviso.unwrap();
    assert_eq!(aviso.matches("CX/12 → CX-12").count(), 1, "{aviso}");
    assert!(aviso.contains("Não foi possível renomear"), "{aviso}");
}

/// Com a pasta ocupada por outro programa, o arquivo antigo fica para a proxima leitura, e a tela
/// espera a pasta uma vez so', nao uma por produto.
#[test]
fn a_pasta_ocupada_nao_aposenta_o_arquivo_antigo() {
    let e = ensaio(1);
    let mut antigo = nfe_produtos::Cadastro::default();
    for c in ["A", "B", "C", "D"] {
        antigo.guardar(da_janela(c, c));
    }
    let arquivo = e.notas().join(nfe_produtos::ARQUIVO);
    std::fs::write(&arquivo, antigo.codificar()).unwrap();
    let trava = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(e.notas().join(".trava"))
        .unwrap();
    trava.lock().unwrap();
    let t0 = std::time::Instant::now();
    let lido = e.servicos.ler_produtos(&e.config);
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        t0.elapsed()
    );
    let aviso = lido.aviso.unwrap();
    assert!(aviso.contains("tenta de novo"), "{aviso}");
    assert!(arquivo.exists());
    drop(trava);
    let lido = e.servicos.ler_produtos(&e.config);
    assert_eq!(lido.cadastro.produtos.len(), 4, "{:?}", lido.aviso);
    assert!(!arquivo.exists());
}

/// A passagem que parou no meio diz tambem os codigos que ja' mudaram: na vez seguinte eles nao entram de novo.
#[test]
fn o_aviso_da_passagem_interrompida_diz_os_codigos_trocados() {
    let a = super::produtos::aviso_da_parada(&["X: falhou".into()], &["CX/12 → CX-12".into()]);
    assert!(
        a.contains("CX/12 → CX-12") && a.contains("tenta de novo"),
        "{a}"
    );
}

/// O produto do arquivo antigo cujo codigo ja' e' de outro no cadastro nao some calado: a tela diz qual ficou de fora.
#[test]
fn o_produto_antigo_com_o_codigo_tomado_e_avisado() {
    let e = ensaio(1);
    let criar = |codigo: &str, descricao: &str| {
        e.comum()
            .gravar(
                ProdutoDoCadastro {
                    codigo: codigo.into(),
                    descricao: descricao.into(),
                    ncm: "09012100".into(),
                    unidade: "UN".into(),
                    ..ProdutoDoCadastro::default()
                },
                Modo::Criar,
            )
            .unwrap();
    };
    criar("P1", "Pao de queijo");
    criar("P2", "Broa");
    let mut antigo = nfe_produtos::Cadastro::default();
    antigo.guardar(da_janela("P1", "Cafe torrado"));
    // o mesmo produto, que ja' passou: nao ha' o que avisar
    antigo.guardar(da_janela("P2", "BROA"));
    std::fs::write(e.notas().join(nfe_produtos::ARQUIVO), antigo.codificar()).unwrap();
    let aviso = e.servicos.ler_produtos(&e.config).aviso.unwrap();
    assert!(
        aviso.contains("1 produto do arquivo antigo não entrou")
            && aviso.contains("P1, Cafe torrado")
            && !aviso.contains("P2"),
        "{aviso}"
    );
    assert_eq!(e.comum().resolver("P1").unwrap().descricao, "Pao de queijo");
}
