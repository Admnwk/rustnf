// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do arquivo dos cadastros: gravar, ler, trocar, apagar, importar e exportar.

use serde_json::json;

use super::*;
use crate::testes_comuns::PastaTemporaria;

fn cliente(apelido: &str, documento: &str, nome: &str) -> Cliente {
    Cliente {
        apelido: apelido.into(),
        documento: documento.into(),
        nome: nome.into(),
        ..Cliente::default()
    }
}

fn servico(codigo: &str, descricao: &str) -> Servico {
    Servico {
        codigo: codigo.into(),
        descricao: descricao.into(),
        ctribnac: "040101".into(),
        ..Servico::default()
    }
}

fn abrir(pasta: &PastaTemporaria) -> Cadastros {
    Cadastros::abrir(pasta.caminho()).unwrap()
}

fn erro_de(e: Erro) -> String {
    e.mensagem()
}

#[test]
fn sem_pasta_de_notas_nao_ha_cadastro() {
    let e = Cadastros::abrir("").unwrap_err();
    assert!(erro_de(e).contains("configure a pasta de notas para usar cadastros"));
}

#[test]
fn cliente_gravado_lido_trocado_e_apagado() {
    let pasta = PastaTemporaria::nova("cad-ciclo");
    let c = abrir(&pasta).clientes();
    assert!(c.listar("").unwrap().is_empty());
    let gravado = c
        .gravar(
            cliente("padaria", "11.222.333/0001-81", "Padaria LTDA"),
            Modo::Criar,
        )
        .unwrap();
    assert_eq!(gravado.documento, "11222333000181");
    assert_eq!(c.listar("").unwrap().len(), 1);
    assert_eq!(c.resolver("padaria").unwrap().nome, "Padaria LTDA");
    // trocar troca o cadastro INTEIRO: o que nao veio some
    let mut novo = cliente("PADARIA", "52998224725", "Padaria Nova");
    novo.email = "a@b.com.br".into();
    c.gravar(novo, Modo::Trocar).unwrap();
    let lido = c.resolver("padaria").unwrap();
    assert_eq!(
        (
            lido.apelido.as_str(),
            lido.documento.as_str(),
            lido.email.as_str()
        ),
        ("PADARIA", "52998224725", "a@b.com.br")
    );
    assert_eq!(c.listar("").unwrap().len(), 1);
    // o arquivo e' o JSON esperado, sem campo vazio
    let texto =
        std::fs::read_to_string(pasta.caminho().join("cadastros").join("clientes.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&texto).unwrap();
    assert_eq!(v["versao"], 1);
    assert_eq!(
        v["clientes"][0],
        json!({"apelido": "PADARIA", "documento": "52998224725", "nome": "Padaria Nova", "email": "a@b.com.br"})
    );
    // apagar
    let apagado = c.apagar("padaria").unwrap();
    assert_eq!(apagado.nome, "Padaria Nova");
    assert!(c.listar("").unwrap().is_empty());
    assert!(matches!(c.apagar("padaria"), Err(Erro::NaoEncontrada(_))));
}

#[test]
fn apelido_repetido_com_outra_caixa_ou_acento_e_recusado() {
    let pasta = PastaTemporaria::nova("cad-repetido");
    let c = abrir(&pasta).clientes();
    c.gravar(cliente("Sao Joao", "52998224725", "Mercado"), Modo::Criar)
        .unwrap();
    for outro in ["sao joao", "SÃO JOÃO", " São João "] {
        let e = c
            .gravar(cliente(outro, "12345678909", "Outro"), Modo::Criar)
            .unwrap_err();
        assert!(erro_de(e).contains("ja existe um cliente"), "{outro}");
    }
    assert_eq!(c.listar("").unwrap().len(), 1);
}

#[test]
fn trocar_apelido_que_nao_existe_e_recusado() {
    let pasta = PastaTemporaria::nova("cad-trocar");
    let c = abrir(&pasta).clientes();
    let e = c
        .gravar(cliente("nao-existe", "52998224725", "X"), Modo::Trocar)
        .unwrap_err();
    assert!(erro_de(e).contains("nao ha cliente com o apelido"));
    assert!(!pasta.caminho().join("cadastros").exists());
}

/// `gravar_pela_lista`: cria, renomeia no lugar (o resto vem do que estava no arquivo), recusa o apelido de outro
/// cadastro e a chave que nao existe; o erro do `decidir` nao grava nada.
#[test]
fn gravar_pela_lista_cria_renomeia_e_recusa() {
    let pasta = PastaTemporaria::nova("cad-pela-lista");
    let c = abrir(&pasta).clientes();
    c.gravar_pela_lista(|_| Ok((cliente("padaria", "11222333000181", "Padaria"), None)))
        .unwrap();
    c.gravar(cliente("mercado", "52998224725", "Mercado"), Modo::Criar)
        .unwrap();
    // renomear: le o que esta gravado, troca so' o apelido
    let renomeado = c
        .gravar_pela_lista(|l| {
            let mut p = Conjunto::achar(l, "PADARIA").cloned().unwrap();
            p.apelido = "Padaria Central".into();
            Ok((p, Some("padaria".into())))
        })
        .unwrap();
    assert_eq!(renomeado.documento, "11222333000181");
    let apelidos: Vec<String> = c
        .listar("")
        .unwrap()
        .into_iter()
        .map(|x| x.apelido)
        .collect();
    assert_eq!(apelidos, ["mercado", "Padaria Central"]);
    // o apelido de outro cadastro, por renomear ou por criar
    for substitui in [Some("padaria central".to_owned()), None] {
        let e = c
            .gravar_pela_lista(|_| Ok((cliente("Mercado", "11222333000181", "X"), substitui)))
            .unwrap_err();
        assert!(erro_de(e).contains("ja existe um cliente"));
    }
    // trocar o mesmo apelido com outra caixa nao e' "de outro"
    c.gravar_pela_lista(|_| {
        Ok((
            cliente("MERCADO", "52998224725", "Mercado Novo"),
            Some("mercado".into()),
        ))
    })
    .unwrap();
    let e = c
        .gravar_pela_lista(|_| Ok((cliente("x", "52998224725", "X"), Some("nao-existe".into()))))
        .unwrap_err();
    assert!(erro_de(e).contains("nao ha cliente com o apelido 'nao-existe'"));
    // o campo que nao confere e o erro do decidir: nada muda
    let arquivo = pasta.caminho().join("cadastros").join("clientes.json");
    let antes = std::fs::read(&arquivo).unwrap();
    let e = c
        .gravar_pela_lista(|_| Ok((cliente("y", "11222333000182", "Y"), None)))
        .unwrap_err();
    assert!(erro_de(e).contains("digito verificador"));
    let e = c
        .gravar_pela_lista(|_| Err(Erro::Entrada("desisti".into())))
        .unwrap_err();
    assert_eq!(erro_de(e), "desisti");
    assert_eq!(antes, std::fs::read(&arquivo).unwrap());
}

/// Muitos fios somando 1 ao mesmo cadastro pela lista: nenhuma soma se perde, porque a leitura e a gravacao estao
/// dentro da mesma trava (ler antes da trava e gravar depois perdia o que o outro gravou no meio).
#[test]
fn gravar_pela_lista_nao_perde_o_que_outro_gravou_no_meio() {
    let pasta = PastaTemporaria::nova("cad-pela-lista-juntos");
    let c = abrir(&pasta).clientes();
    c.gravar(cliente("conta", "52998224725", "Conta 0"), Modo::Criar)
        .unwrap();
    std::thread::scope(|s| {
        for _ in 0..16 {
            let c = &c;
            s.spawn(move || {
                c.gravar_pela_lista(|l| {
                    let mut x = Conjunto::achar(l, "conta").cloned().unwrap();
                    let n: u32 = x.nome.trim_start_matches("Conta ").parse().unwrap();
                    x.nome = format!("Conta {}", n + 1);
                    Ok((x, Some("conta".into())))
                })
                .unwrap();
            });
        }
    });
    assert_eq!(c.resolver("conta").unwrap().nome, "Conta 16");
}

#[test]
fn cadastro_invalido_nao_grava_nada() {
    let pasta = PastaTemporaria::nova("cad-invalido");
    let c = abrir(&pasta).clientes();
    let e = c
        .gravar(cliente("x", "11222333000182", "Digito errado"), Modo::Criar)
        .unwrap_err();
    assert!(erro_de(e).contains("digito verificador"));
    assert!(!pasta.caminho().join("cadastros").exists());
}

#[test]
fn arquivo_torto_e_erro_e_nao_e_sobrescrito() {
    let pasta = PastaTemporaria::nova("cad-torto");
    let c = abrir(&pasta).clientes();
    let arquivo = pasta.caminho().join("cadastros").join("clientes.json");
    std::fs::create_dir_all(arquivo.parent().unwrap()).unwrap();
    for torto in [
        "isto nao e json",
        "[]",
        "{\"versao\": 1}",
        "{\"versao\": 1, \"clientes\": [{\"apelido\": \"a\", \"campo_que_nao_existe\": 1}]}",
        "{\"versao\": 99, \"clientes\": []}",
        "{\"clientes\": []}",
    ] {
        std::fs::write(&arquivo, torto).unwrap();
        for e in [
            c.listar("").map(|_| ()).unwrap_err(),
            c.gravar(cliente("a", "52998224725", "A"), Modo::Criar)
                .map(|_| ())
                .unwrap_err(),
            c.apagar("a").map(|_| ()).unwrap_err(),
            c.resolver("a").map(|_| ()).unwrap_err(),
        ] {
            assert!(
                erro_de(e).contains("clientes.json esta ilegivel"),
                "{torto}"
            );
        }
        // o conteudo ficou como estava
        assert_eq!(std::fs::read_to_string(&arquivo).unwrap(), torto);
    }
}

#[test]
fn arquivo_alem_do_teto_de_leitura_e_erro() {
    let pasta = PastaTemporaria::nova("cad-teto");
    let c = abrir(&pasta).clientes();
    let arquivo = pasta.caminho().join("cadastros").join("clientes.json");
    std::fs::create_dir_all(arquivo.parent().unwrap()).unwrap();
    let f = std::fs::File::create(&arquivo).unwrap();
    f.set_len(crate::notas::LIMITE_LEITURA + 1).unwrap();
    assert!(erro_de(c.listar("").unwrap_err()).contains("ilegivel"));
}

#[test]
fn lista_em_ordem_de_apelido_e_com_busca() {
    let pasta = PastaTemporaria::nova("cad-busca");
    let c = abrir(&pasta).clientes();
    c.gravar(cliente("zeca", "52998224725", "Jose Silva"), Modo::Criar)
        .unwrap();
    c.gravar(
        cliente("Ágata", "11222333000181", "Joalheria Agata"),
        Modo::Criar,
    )
    .unwrap();
    c.gravar(cliente("bruno", "12345678909", "Bruno Costa"), Modo::Criar)
        .unwrap();
    let nomes = |busca: &str| -> Vec<String> {
        c.listar(busca)
            .unwrap()
            .into_iter()
            .map(|i| i.apelido)
            .collect()
    };
    // Ágata ordena como "agata", antes de "bruno"
    assert_eq!(nomes(""), ["Ágata", "bruno", "zeca"]);
    assert_eq!(nomes("JO"), ["Ágata", "zeca"]);
    assert_eq!(nomes("agata"), ["Ágata"]);
    // por documento, com ou sem mascara
    assert_eq!(nomes("529.982"), ["zeca"]);
    assert_eq!(nomes("0001-81"), ["Ágata"]);
    assert!(nomes("nada disso").is_empty());
}

#[test]
fn servico_tem_o_seu_arquivo_e_a_sua_ordem() {
    let pasta = PastaTemporaria::nova("cad-servico");
    let s = abrir(&pasta).servicos();
    s.gravar(servico("retorno", "Consulta de retorno"), Modo::Criar)
        .unwrap();
    s.gravar(servico("consulta", "Consulta de rotina"), Modo::Criar)
        .unwrap();
    assert!(pasta
        .caminho()
        .join("cadastros")
        .join("servicos.json")
        .exists());
    assert!(!pasta
        .caminho()
        .join("cadastros")
        .join("clientes.json")
        .exists());
    let codigos: Vec<String> = s
        .listar("")
        .unwrap()
        .into_iter()
        .map(|i| i.codigo)
        .collect();
    assert_eq!(codigos, ["consulta", "retorno"]);
    assert_eq!(s.resolver("de rotina").unwrap().codigo, "consulta");
    assert!(matches!(s.resolver("consulta de"), Err(Erro::Entrada(_))));
}

const CSV_PONTO_E_VIRGULA: &str = "apelido;documento;nome;email;endereco.cmun;endereco.cep\r\n\
padaria;11.222.333/0001-81;Padaria LTDA;p@x.com.br;3550308;01001-000\r\n\
mercado;52998224725;\"Mercado; do Joao\";;;\r\n";

#[test]
fn importa_csv_com_ponto_e_virgula() {
    let pasta = PastaTemporaria::nova("cad-csv-pv");
    let c = abrir(&pasta).clientes();
    let r = c
        .importar(CSV_PONTO_E_VIRGULA, Formato::Csv, false)
        .unwrap();
    assert_eq!((r.criados, r.substituidos), (2, 0));
    let padaria = c.resolver("padaria").unwrap();
    assert_eq!(padaria.documento, "11222333000181");
    assert_eq!(padaria.endereco.unwrap().cep, "01001000");
    assert_eq!(c.resolver("mercado").unwrap().nome, "Mercado; do Joao");
}

#[test]
fn importa_csv_com_virgula_e_com_bom() {
    let pasta = PastaTemporaria::nova("cad-csv-v");
    let c = abrir(&pasta).clientes();
    let csv =
        "\u{feff}apelido,documento,nome\nana,52998224725,\"Ana, a dona\"\nbia,12345678909,Bia\n";
    let r = c.importar(csv, Formato::Csv, false).unwrap();
    assert_eq!(r.criados, 2);
    assert_eq!(c.resolver("ana").unwrap().nome, "Ana, a dona");
}

#[test]
fn linha_ruim_nao_grava_nada_e_diz_a_linha_e_o_motivo() {
    let pasta = PastaTemporaria::nova("cad-csv-ruim");
    let c = abrir(&pasta).clientes();
    c.gravar(
        cliente("existente", "52998224725", "Ja estava"),
        Modo::Criar,
    )
    .unwrap();
    let csv = "apelido;documento;nome\nok1;11222333000181;Bom um\nruim;11222333000182;Digito errado\nok2;12345678909;Bom dois\nok1;52998224725;Repetido no arquivo\n;52998224725;Sem apelido\n";
    let e = c.importar(csv, Formato::Csv, false).unwrap_err();
    let m = erro_de(e);
    assert!(m.contains("nada foi gravado"), "{m}");
    assert!(
        m.contains("linha 3: documento: o digito verificador nao confere"),
        "{m}"
    );
    assert!(
        m.contains("linha 5: apelido 'ok1' repetido (ja esta em linha 2)"),
        "{m}"
    );
    assert!(m.contains("linha 6: apelido: obrigatorio"), "{m}");
    // nada entrou, nem as linhas boas
    let apelidos: Vec<String> = c
        .listar("")
        .unwrap()
        .into_iter()
        .map(|i| i.apelido)
        .collect();
    assert_eq!(apelidos, ["existente"]);
}

#[test]
fn apelido_que_ja_existe_e_recusado_e_substituir_troca() {
    let pasta = PastaTemporaria::nova("cad-csv-substituir");
    let c = abrir(&pasta).clientes();
    c.gravar(
        cliente("padaria", "52998224725", "Padaria Velha"),
        Modo::Criar,
    )
    .unwrap();
    c.gravar(cliente("outro", "12345678909", "Outro"), Modo::Criar)
        .unwrap();
    let csv =
        "apelido;documento;nome\nPADARIA;11222333000181;Padaria Nova\nnovo;52998224725;Novo\n";
    let e = c.importar(csv, Formato::Csv, false).unwrap_err();
    let m = erro_de(e);
    assert!(
        m.contains("linha 2: ja existe um cliente com o apelido 'PADARIA'"),
        "{m}"
    );
    // o `novo` da mesma importacao tambem nao entrou
    assert_eq!(c.listar("").unwrap().len(), 2);
    let r = c.importar(csv, Formato::Csv, true).unwrap();
    assert_eq!((r.criados, r.substituidos), (1, 1));
    assert_eq!(c.resolver("padaria").unwrap().nome, "Padaria Nova");
    assert_eq!(c.resolver("padaria").unwrap().apelido, "PADARIA");
    // o que nao estava no arquivo continua
    assert_eq!(c.resolver("outro").unwrap().nome, "Outro");
    assert_eq!(c.listar("").unwrap().len(), 3);
}

#[test]
fn cabecalho_que_nao_serve_recusa_o_arquivo() {
    let pasta = PastaTemporaria::nova("cad-csv-cabecalho");
    let c = abrir(&pasta).clientes();
    for (csv, trecho) in [
        ("nome;documento\nx;52998224725\n", "falta a coluna apelido"),
        (
            "apelido;cpf\nx;52998224725\n",
            "coluna desconhecida no cabecalho: cpf",
        ),
        ("apelido;apelido\nx;y\n", "coluna repetida"),
        ("", "esta vazio"),
        ("apelido;nome\n\"aberta;x\n", "aspas sem fechar"),
    ] {
        let m = erro_de(c.importar(csv, Formato::Csv, false).unwrap_err());
        assert!(m.contains(trecho), "{csv:?}: {m}");
    }
    assert!(c.listar("").unwrap().is_empty());
}

#[test]
fn linha_com_celula_a_mais_e_numero_ruim_sao_recusados() {
    let pasta = PastaTemporaria::nova("cad-csv-celulas");
    let c = abrir(&pasta).clientes();
    let m = erro_de(
        c.importar("apelido;nome\na;b;c\n", Formato::Csv, false)
            .unwrap_err(),
    );
    assert!(m.contains("linha 2: tem 3 celulas e o cabecalho 2"), "{m}");
    let m = erro_de(
        c.importar(
            "apelido;documento;nome;indicador_ie\nx;52998224725;X;dois\n",
            Formato::Csv,
            false,
        )
        .unwrap_err(),
    );
    assert!(
        m.contains("linha 2: coluna indicador_ie: informe um numero"),
        "{m}"
    );
}

#[test]
fn importa_json_como_lista_ou_como_o_arquivo() {
    let pasta = PastaTemporaria::nova("cad-json");
    let c = abrir(&pasta).clientes();
    let lista = r#"[{"apelido": "a", "documento": "52998224725", "nome": "A"}]"#;
    assert_eq!(c.importar(lista, Formato::Json, false).unwrap().criados, 1);
    let arquivo = r#"{"versao": 1, "clientes": [{"apelido": "b", "documento": "12345678909", "nome": "B", "indicador_ie": "9"}]}"#;
    assert_eq!(
        c.importar(arquivo, Formato::Json, false).unwrap().criados,
        1
    );
    assert_eq!(c.resolver("b").unwrap().indicador_ie, Some(9));
    // campo desconhecido e item que nao e' objeto: recusa o lote todo
    let m = erro_de(
        c.importar(
            r#"[{"apelido": "c", "nome": "C", "documento": "52998224725"}, {"apelido": "d", "cpf": "1"}, 3]"#,
            Formato::Json,
            false,
        )
        .unwrap_err(),
    );
    assert!(m.contains("item 2:") && m.contains("item 3:"), "{m}");
    assert_eq!(c.listar("").unwrap().len(), 2);
    assert!(c.importar("nao e json", Formato::Json, false).is_err());
    assert!(c.importar("{\"outra\": []}", Formato::Json, false).is_err());
}

#[test]
fn exportar_e_importar_de_volta_da_igual() {
    let origem = PastaTemporaria::nova("cad-volta-a");
    let c = abrir(&origem).clientes();
    let mut completo = cliente("completo", "11222333000181", "Empresa Completa");
    completo.inscricao_municipal = "123".into();
    completo.inscricao_estadual = "ISENTO".into();
    completo.indicador_ie = Some(2);
    completo.email = "a@b.com.br".into();
    completo.telefone = "1133334444".into();
    completo.endereco = Some(Endereco {
        logradouro: "Rua A, \"central\"".into(),
        numero: "10".into(),
        bairro: "Centro".into(),
        cmun: "3550308".into(),
        cep: "01001000".into(),
        complemento: "sala 2".into(),
        municipio: "Sao Paulo".into(),
        uf: "SP".into(),
        ..Endereco::default()
    });
    let mut fora = Cliente {
        apelido: "fora".into(),
        nome: "Foreign Ltd".into(),
        nif: "AB123".into(),
        ..Cliente::default()
    };
    fora.endereco = Some(Endereco {
        pais: "US".into(),
        cod_postal: "10001".into(),
        cidade: "New York".into(),
        ..Endereco::default()
    });
    c.gravar(completo, Modo::Criar).unwrap();
    c.gravar(fora, Modo::Criar).unwrap();
    c.gravar(
        cliente("minimo", "52998224725", "=Formula; perigosa"),
        Modo::Criar,
    )
    .unwrap();
    for formato in [Formato::Csv, Formato::Json] {
        let texto = c.exportar(formato).unwrap();
        let destino = PastaTemporaria::nova("cad-volta-b");
        let d = abrir(&destino).clientes();
        let r = d
            .importar(&texto, Formato::detectar(&texto), false)
            .unwrap();
        assert_eq!(r.criados, 3);
        assert_eq!(d.listar("").unwrap(), c.listar("").unwrap(), "{formato:?}");
        // e a exportacao do destino e' a mesma
        assert_eq!(d.exportar(formato).unwrap(), texto);
    }
}

#[test]
fn exportar_csv_protege_contra_formula_e_usa_ponto_e_virgula() {
    let pasta = PastaTemporaria::nova("cad-csv-formula");
    let c = abrir(&pasta).clientes();
    c.gravar(cliente("x", "52998224725", "=SOMA(A1)"), Modo::Criar)
        .unwrap();
    let csv = c.exportar(Formato::Csv).unwrap();
    assert!(csv.starts_with("apelido;documento;nome;"), "{csv}");
    assert!(csv.contains(";'=SOMA(A1);"), "{csv}");
    assert!(csv.ends_with("\r\n"));
    assert_eq!(c.resolver("x").unwrap().nome, "=SOMA(A1)");
}

#[test]
fn servicos_vao_e_voltam_com_o_ibscbs() {
    let origem = PastaTemporaria::nova("cad-serv-volta-a");
    let s = abrir(&origem).servicos();
    let mut completo = servico("consulta", "Consulta de rotina");
    completo.cnbs = "123456789".into();
    completo.ctribmun = "0401".into();
    completo.aliquota = "2.5".into();
    completo.valor = "150.00".into();
    completo.ibscbs = Some(IbsCbsDoServico {
        cind_op: "100301".into(),
        cst: "000".into(),
        cclass_trib: "000001".into(),
    });
    s.gravar(completo, Modo::Criar).unwrap();
    s.gravar(servico("simples", "So o basico"), Modo::Criar)
        .unwrap();
    for formato in [Formato::Csv, Formato::Json] {
        let texto = s.exportar(formato).unwrap();
        let destino = PastaTemporaria::nova("cad-serv-volta-b");
        let d = abrir(&destino).servicos();
        d.importar(&texto, Formato::detectar(&texto), false)
            .unwrap();
        assert_eq!(d.listar("").unwrap(), s.listar("").unwrap(), "{formato:?}");
    }
}

#[test]
fn formato_do_texto_e_do_nome() {
    assert_eq!(Formato::detectar("[{}]"), Formato::Json);
    assert_eq!(Formato::detectar("\u{feff}  {\"a\":1}"), Formato::Json);
    assert_eq!(Formato::detectar("apelido;nome"), Formato::Csv);
    assert_eq!(Formato::ler("CSV").unwrap(), Formato::Csv);
    assert!(Formato::ler("xml").is_err());
}

#[test]
fn a_trava_da_pasta_protege_a_gravacao() {
    let pasta = PastaTemporaria::nova("cad-trava");
    let c = abrir(&pasta).clientes();
    // uma trava recente de outro processo faz a gravacao esperar e, passado o tempo, recusar sem gravar
    let _outro = crate::notas::trava::segurar(pasta.caminho());
    let e = c
        .gravar(cliente("a", "52998224725", "A"), Modo::Criar)
        .unwrap_err();
    assert!(erro_de(e).contains("em uso por outro processo"));
    assert!(!pasta
        .caminho()
        .join("cadastros")
        .join("clientes.json")
        .exists());
    // a leitura nao precisa da trava
    assert!(c.listar("").unwrap().is_empty());
}

#[test]
fn prever_a_importacao_diz_o_que_entra_sem_gravar_nada() {
    let pasta = PastaTemporaria::nova("cad-prever");
    let c = abrir(&pasta).clientes();
    c.gravar(
        cliente("padaria", "52998224725", "Padaria Velha"),
        Modo::Criar,
    )
    .unwrap();
    let antes = std::fs::read(pasta.caminho().join("cadastros").join("clientes.json")).unwrap();
    let csv =
        "apelido;documento;nome\nPADARIA;11222333000181;Padaria Nova\nnovo;12345678909;Novo\n";
    // sem substituir: o apelido que ja existe e' recusado, e o `novo` entraria
    let p = c.prever_importacao(csv, Formato::Csv, false).unwrap();
    assert_eq!((p.importacao.criados, p.importacao.substituidos), (1, 0));
    assert_eq!(p.recusadas.len(), 1, "{:?}", p.recusadas);
    assert!(
        p.recusadas[0].starts_with("linha 2: ja existe um cliente"),
        "{:?}",
        p.recusadas
    );
    // com substituir: 1 novo e 1 trocado, nenhuma recusa
    let p = c.prever_importacao(csv, Formato::Csv, true).unwrap();
    assert_eq!((p.importacao.criados, p.importacao.substituidos), (1, 1));
    assert!(p.recusadas.is_empty());
    // a previsao nao gravou nada
    let depois = std::fs::read(pasta.caminho().join("cadastros").join("clientes.json")).unwrap();
    assert_eq!(antes, depois);
    // e e' o que a importacao faz: o mesmo texto, importado, da a mesma contagem
    let r = c.importar(csv, Formato::Csv, true).unwrap();
    assert_eq!(r, p.importacao);
    // linha ruim: a previsao lista cada linha, e a importacao recusa tudo
    let ruim = "apelido;documento;nome\nok;11222333000181;Bom\nruim;11222333000182;Digito errado\n";
    let p = c.prever_importacao(ruim, Formato::Csv, false).unwrap();
    assert_eq!(p.recusadas.len(), 1);
    assert!(p.recusadas[0].contains("linha 3: documento: o digito verificador nao confere"));
    assert!(c.importar(ruim, Formato::Csv, false).is_err());
    assert!(c.resolver("ok").is_err(), "nada da importacao ruim entrou");
    // formato que nao serve e' erro, nao previsao
    assert!(c
        .prever_importacao("nao e json", Formato::Json, false)
        .is_err());
}

/// Planilha de tres colunas com "substituir": o endereco, o e-mail e o que mais ela nao traz ficam como estavam.
#[test]
fn substituir_pela_planilha_nao_apaga_o_que_ela_nao_tem() {
    let pasta = PastaTemporaria::nova("cad-csv-parcial");
    let c = abrir(&pasta).clientes();
    let completo = "apelido;documento;nome;email;telefone\npadaria;11222333000181;Velha;a@b.com.br;1133334444\n";
    c.importar(completo, Formato::Csv, false).unwrap();
    let curto = "apelido;documento;nome\npadaria;11222333000181;Nova\n";
    c.importar(curto, Formato::Csv, true).unwrap();
    let p = c.resolver("padaria").unwrap();
    assert_eq!((p.nome.as_str(), p.email.as_str()), ("Nova", "a@b.com.br"));
    // a coluna que veio vazia e' a pessoa apagando
    let vazia = "apelido;documento;nome;email\npadaria;11222333000181;Nova;\n";
    c.importar(vazia, Formato::Csv, true).unwrap();
    assert_eq!(c.resolver("padaria").unwrap().email, "");
}

const COM_ENDERECO: &str = "apelido;documento;nome;endereco.logradouro;endereco.numero;endereco.cmun;endereco.municipio;endereco.uf;endereco.cep\n\
    padaria;11222333000181;Velha;Rua A;10;3550308;Sao Paulo;SP;01001000\n";

/// Planilha com uma parte do endereco: so' a coluna que ela tem muda.
#[test]
fn substituir_parte_do_endereco_nao_apaga_o_resto_dele() {
    let pasta = PastaTemporaria::nova("cad-csv-parte-endereco");
    let c = abrir(&pasta).clientes();
    c.importar(COM_ENDERECO, Formato::Csv, false).unwrap();
    let cep = "apelido;documento;nome;endereco.cep\npadaria;11222333000181;Velha;01002000\n";
    c.importar(cep, Formato::Csv, true).unwrap();
    let e = c.resolver("padaria").unwrap().endereco.unwrap();
    assert_eq!(
        (e.cep.as_str(), e.logradouro.as_str(), e.municipio.as_str()),
        ("01002000", "Rua A", "Sao Paulo")
    );
    // a celula vazia apaga so' o campo dela
    let vazia = "apelido;documento;nome;endereco.numero\npadaria;11222333000181;Velha;\n";
    c.importar(vazia, Formato::Csv, true).unwrap();
    let e = c.resolver("padaria").unwrap().endereco.unwrap();
    assert_eq!((e.numero.as_str(), e.logradouro.as_str()), ("", "Rua A"));
}

/// O codigo de uma cidade com o nome e a UF de outra e' nota recusada (ou imposto para o municipio errado).
#[test]
fn a_planilha_que_muda_a_cidade_nao_mistura_com_a_antiga() {
    let pasta = PastaTemporaria::nova("cad-csv-cidade");
    let c = abrir(&pasta).clientes();
    c.importar(COM_ENDERECO, Formato::Csv, false).unwrap();
    let codigo = "apelido;documento;nome;endereco.cmun\npadaria;11222333000181;Velha;3304557\n";
    c.importar(codigo, Formato::Csv, true).unwrap();
    let e = c.resolver("padaria").unwrap().endereco.unwrap();
    assert_eq!(
        (e.cmun.as_str(), e.municipio.as_str(), e.uf.as_str()),
        ("3304557", "", "")
    );
    c.importar(COM_ENDERECO, Formato::Csv, true).unwrap();
    let nome =
        "apelido;documento;nome;endereco.municipio\npadaria;11222333000181;Velha;Rio de Janeiro\n";
    c.importar(nome, Formato::Csv, true).unwrap();
    let e = c.resolver("padaria").unwrap().endereco.unwrap();
    assert_eq!(
        (e.cmun.as_str(), e.municipio.as_str(), e.uf.as_str()),
        ("", "Rio de Janeiro", "")
    );
    // o cadastro que so' tinha o codigo tambem nao fica com o da cidade antiga
    let so_codigo = "apelido;documento;nome;endereco.cmun\nmercado;52998224725;Ana;3550308\n";
    c.importar(so_codigo, Formato::Csv, false).unwrap();
    for (cidade, codigo) in [("S\u{e3}o Paulo", "3550308"), ("Campinas", "")] {
        let muda = format!(
            "apelido;documento;nome;endereco.municipio;endereco.uf\nmercado;52998224725;Ana;{cidade};SP\n"
        );
        c.importar(&muda, Formato::Csv, true).unwrap();
        let e = c.resolver("mercado").unwrap().endereco.unwrap();
        assert_eq!((e.cmun.as_str(), e.municipio.as_str()), (codigo, cidade));
    }
}

/// A planilha que so' troca a cidade nao deixa a rua e o CEP da antiga, nem no cadastro que nao tinha o codigo dela.
#[test]
fn a_planilha_que_muda_a_cidade_tira_a_rua_e_o_cep_da_antiga() {
    let pasta = PastaTemporaria::nova("cad-csv-rua");
    let c = abrir(&pasta).clientes();
    let sem_codigo =
        "apelido;documento;nome;endereco.logradouro;endereco.municipio;endereco.uf;endereco.cep\n\
        padaria;11222333000181;Velha;Rua A;Sao Paulo;SP;01001000\n";
    let muda = |para: &str| {
        let csv =
            format!("apelido;documento;nome;endereco.cmun\npadaria;11222333000181;Velha;{para}\n");
        c.importar(&csv, Formato::Csv, true).unwrap();
        c.resolver("padaria").unwrap().endereco.unwrap()
    };
    for (n, antes) in [COM_ENDERECO, sem_codigo].into_iter().enumerate() {
        c.importar(antes, Formato::Csv, n > 0).unwrap();
        // o codigo da mesma cidade so' completa
        let e = muda("3550308");
        assert_eq!(
            (e.logradouro.as_str(), e.cep.as_str()),
            ("Rua A", "01001000")
        );
        c.importar(antes, Formato::Csv, true).unwrap();
        let e = muda("3304557");
        assert_eq!(
            (e.cmun.as_str(), e.municipio.as_str(), e.uf.as_str()),
            ("3304557", "", "")
        );
        assert_eq!((e.logradouro.as_str(), e.cep.as_str()), ("", ""));
    }
}

/// O que fica do cadastro antigo com o que a planilha traz pode nao servir: a linha e' recusada, na previa tambem, e nada muda.
#[test]
fn a_mistura_que_nao_serve_e_recusada_na_previa_e_na_importacao() {
    let pasta = PastaTemporaria::nova("cad-csv-mistura");
    let c = abrir(&pasta).clientes();
    c.importar(COM_ENDERECO, Formato::Csv, false).unwrap();
    let nif = "apelido;nif;nome\npadaria;ABC123;Nova\n";
    let p = c.prever_importacao(nif, Formato::Csv, true).unwrap();
    assert_eq!((p.importacao.substituidos, p.recusadas.len()), (0, 1));
    assert!(p.recusadas[0].starts_with("linha 2: documento:"), "{p:?}");
    assert!(c.importar(nif, Formato::Csv, true).is_err());
    assert_eq!(c.resolver("padaria").unwrap().nome, "Velha");
}
