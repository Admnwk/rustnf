// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Testes do formulario dos cadastros: a mascara, a conversao, o apelido sugerido e o mapa do erro da aplicacao para o
//! campo da tela.

use rustnf_app::cadastros::{Cadastros, Cliente, Item, Modo, Servico};

use super::*;
use crate::testes_comuns::PastaTemporaria;

const FONTE_DO_CLIENTE: &str = include_str!("../../../rustnf-app/src/cadastros/cliente.rs");
const FONTE_DO_SERVICO: &str = include_str!("../../../rustnf-app/src/cadastros/servico.rs");

/// Os nomes de campo que o texto de um arquivo-fonte da aplicacao cita em erro (`"documento: ..."`) ou passa a quem
/// confere (`"endereco.cep"`), tirados do codigo de producao (antes do modulo de testes).
fn nomes_de_campo(fonte: &str) -> Vec<String> {
    let producao = fonte.split("#[cfg(test)]").next().unwrap_or(fonte);
    let mut nomes = Vec::new();
    for pedaco in producao.split('"').skip(1).step_by(2) {
        let eh_nome = |n: &str| {
            !n.is_empty()
                && n.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
        };
        if let Some((nome, _)) = pedaco.split_once(": ") {
            if eh_nome(nome) && nome != "cadastros" {
                nomes.push(nome.to_string());
            }
        } else if (pedaco.starts_with("endereco.") || pedaco.starts_with("ibscbs."))
            && eh_nome(pedaco)
        {
            nomes.push(pedaco.to_string());
        }
    }
    nomes.sort();
    nomes.dedup();
    nomes
}

#[test]
fn todo_nome_de_campo_que_o_cliente_da_aplicacao_cita_tem_campo_na_tela() {
    let nomes = nomes_de_campo(FONTE_DO_CLIENTE);
    // o teste de verdade: ha nomes, e entre eles os que o formulario conhece
    assert!(nomes.len() >= 15, "{nomes:?}");
    for n in &nomes {
        assert!(
            CampoCliente::do_nome_da_aplicacao(n).is_some(),
            "o campo '{n}' que o cadastro de cliente cita nao tem campo na tela: {nomes:?}"
        );
    }
    // e as colunas do arquivo
    for coluna in Cliente::COLUNAS {
        assert!(
            CampoCliente::do_nome_da_aplicacao(coluna).is_some()
                || coluna == &"endereco.complemento",
            "{coluna}"
        );
    }
}

#[test]
fn todo_nome_de_campo_que_o_servico_da_aplicacao_cita_tem_campo_na_tela() {
    let nomes = nomes_de_campo(FONTE_DO_SERVICO);
    assert!(nomes.len() >= 7, "{nomes:?}");
    for n in &nomes {
        assert!(
            CampoServico::do_nome_da_aplicacao(n).is_some(),
            "o campo '{n}' que o cadastro de servico cita nao tem campo na tela: {nomes:?}"
        );
    }
    for coluna in Servico::COLUNAS {
        assert!(
            CampoServico::do_nome_da_aplicacao(coluna).is_some(),
            "{coluna}"
        );
    }
}

fn gravar_cliente_ruim(mexe: impl FnOnce(&mut FormCliente)) -> String {
    let pasta = PastaTemporaria::nova("form-erro-cliente");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let mut f = FormCliente::novo();
    f.definir(CampoCliente::Apelido, "padaria");
    f.definir(CampoCliente::Nome, "Padaria Exemplo LTDA");
    f.definir(CampoCliente::Documento, "11222333000181");
    mexe(&mut f);
    conjunto
        .gravar(f.para_cliente(), Modo::Criar)
        .unwrap_err()
        .mensagem()
}

#[test]
fn cada_erro_do_cadastro_cai_ao_lado_do_campo_que_ele_nomeia() {
    type Mexe = Box<dyn FnOnce(&mut FormCliente)>;
    let casos: Vec<(&str, Mexe, CampoCliente)> = vec![
        (
            "documento com digito errado",
            Box::new(|f| {
                f.definir(CampoCliente::Documento, "11222333000182");
            }),
            CampoCliente::Documento,
        ),
        (
            "nome vazio",
            Box::new(|f| {
                f.definir(CampoCliente::Nome, "");
            }),
            CampoCliente::Nome,
        ),
        (
            "apelido vazio",
            Box::new(|f| {
                f.definir(CampoCliente::Apelido, "");
            }),
            CampoCliente::Apelido,
        ),
        (
            "email sem arroba",
            Box::new(|f| {
                f.definir(CampoCliente::Email, "isso nao e email");
            }),
            CampoCliente::Email,
        ),
        (
            "telefone curto",
            Box::new(|f| {
                f.definir(CampoCliente::Telefone, "123");
            }),
            CampoCliente::Telefone,
        ),
        (
            "ie curta",
            Box::new(|f| {
                f.definir(CampoCliente::InscricaoEstadual, "1");
            }),
            CampoCliente::InscricaoEstadual,
        ),
        (
            "indicador 1 sem inscricao",
            Box::new(|f| f.indicador_ie = Some(1)),
            CampoCliente::InscricaoEstadual,
        ),
        (
            "cep incompleto",
            Box::new(|f| {
                f.definir(CampoCliente::Cep, "01001");
            }),
            CampoCliente::Cep,
        ),
        (
            "municipio incompleto",
            Box::new(|f| {
                f.definir(CampoCliente::Municipio, "35503");
            }),
            CampoCliente::Municipio,
        ),
        (
            "exterior sem nif nem motivo",
            Box::new(|f| {
                f.exterior = true;
                f.definir(CampoCliente::Pais, "US");
            }),
            CampoCliente::Documento,
        ),
    ];
    for (descricao, mexe, esperado) in casos {
        let m = gravar_cliente_ruim(mexe);
        let e = erro_do_cliente(&m);
        // o exterior sem NIF e' recusado pela regra "so' um dos tres": o app nomeia o documento, e o formulario do exterior
        // mostra o erro no campo do NIF
        let campo = if descricao.starts_with("exterior") {
            assert_eq!(e.campo, Some(CampoCliente::Documento), "{descricao}: {m}");
            Some(CampoCliente::Documento)
        } else {
            e.campo
        };
        assert_eq!(campo, Some(esperado), "{descricao}: {m}");
        assert!(!e.texto.is_empty());
    }
}

#[test]
fn o_apelido_repetido_e_dito_em_palavras_ao_lado_do_apelido() {
    let pasta = PastaTemporaria::nova("form-erro-repetido");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let mut f = FormCliente::novo();
    f.definir(CampoCliente::Apelido, "padaria");
    f.definir(CampoCliente::Nome, "Padaria Exemplo LTDA");
    f.definir(CampoCliente::Documento, "11222333000181");
    conjunto.gravar(f.para_cliente(), Modo::Criar).unwrap();
    f.definir(CampoCliente::Apelido, "PADARIA");
    let m = conjunto
        .gravar(f.para_cliente(), Modo::Criar)
        .unwrap_err()
        .mensagem();
    let e = erro_do_cliente(&m);
    assert_eq!(e.campo, Some(CampoCliente::Apelido));
    assert_eq!(
        e.texto,
        "Já existe um cliente com o apelido 'PADARIA' (maiúsculas e acentos não contam). Escolha outro apelido, ou edite o cadastro que já existe."
    );
    // trocar o que outro processo apagou: sem campo, em palavras
    let m = conjunto
        .gravar(
            {
                let mut f = f.clone();
                f.definir(CampoCliente::Apelido, "sumiu");
                f.para_cliente()
            },
            Modo::Trocar,
        )
        .unwrap_err()
        .mensagem();
    let e = erro_do_cliente(&m);
    assert_eq!(e.campo, None);
    assert!(e.texto.contains("não está mais no cadastro"), "{}", e.texto);
}

#[test]
fn os_erros_do_servico_caem_no_campo_certo_e_em_palavras() {
    let pasta = PastaTemporaria::nova("form-erro-servico");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().servicos();
    let base = || {
        let mut f = FormServico::novo();
        f.definir(CampoServico::Codigo, "consulta");
        f.definir(CampoServico::Descricao, "Consulta de rotina");
        f.definir(CampoServico::Ctribnac, "04.01.01");
        f
    };
    let casos: Vec<(CampoServico, &str, CampoServico, &str)> = vec![
        (
            CampoServico::Ctribnac,
            "04.01",
            CampoServico::Ctribnac,
            "Informe o código de tributação nacional, 6 dígitos",
        ),
        (
            CampoServico::Nbs,
            "1.2345",
            CampoServico::Nbs,
            "Informe o código NBS, 9 dígitos",
        ),
        (
            CampoServico::Aliquota,
            "7",
            CampoServico::Aliquota,
            "O ISS vai até 5%",
        ),
        (
            CampoServico::CindOp,
            "123",
            CampoServico::CindOp,
            "Informe 6 dígitos",
        ),
        (
            CampoServico::ClassTrib,
            "123",
            CampoServico::ClassTrib,
            "Informe 6 dígitos",
        ),
        (
            CampoServico::Descricao,
            "",
            CampoServico::Descricao,
            "Obrigatória",
        ),
        (
            CampoServico::Codigo,
            "",
            CampoServico::Codigo,
            "Obrigatório",
        ),
    ];
    for (mexido, texto, esperado, frase) in casos {
        let mut f = base();
        f.definir(mexido, texto);
        let m = conjunto
            .gravar(f.para_servico(), Modo::Criar)
            .unwrap_err()
            .mensagem();
        let e = erro_do_servico(&m);
        assert_eq!(e.campo, Some(esperado), "{m}");
        assert_eq!(e.texto, frase, "{m}");
    }
    // o codigo repetido
    conjunto.gravar(base().para_servico(), Modo::Criar).unwrap();
    let m = conjunto
        .gravar(base().para_servico(), Modo::Criar)
        .unwrap_err()
        .mensagem();
    let e = erro_do_servico(&m);
    assert_eq!(e.campo, Some(CampoServico::Codigo));
    assert!(e
        .texto
        .starts_with("Já existe um serviço com o código 'consulta'"));
}

#[test]
fn as_frases_dos_erros_saem_com_acento_e_sem_nome_de_campo_tecnico() {
    // as mensagens que o `normalizar` pode dar, uma de cada
    let mensagens = [
        "cliente nao gravado, documento: o digito verificador nao confere",
        "cliente nao gravado, documento: informe um CPF (11 digitos) ou um CNPJ (14)",
        "cliente nao gravado, documento: informe o CPF ou o CNPJ; so' o cliente do exterior leva, no lugar, o nif ou o sem_nif (um deles)",
        "cliente nao gravado, indicador_ie: o indicador 1 (contribuinte) exige a inscricao_estadual",
        "cliente nao gravado, indicador_ie: use 1, 2 ou 9",
        "cliente nao gravado, sem_nif: use 0, 1 ou 2",
        "cliente nao gravado, inscricao_estadual: informe de 2 a 14 digitos ou ISENTO",
        "cliente nao gravado, email: informe um e-mail valido, com ate 80 caracteres",
        "cliente nao gravado, telefone: informe de 6 a 14 digitos",
        "cliente nao gravado, endereco.uf: informe a sigla de duas letras",
        "cliente nao gravado, endereco.cep: informe 8 digitos",
        "cliente nao gravado, apelido: 'importar' e' um nome reservado, escolha outro",
        "cliente nao gravado, nome: no maximo 150 caracteres",
        "servico nao gravado, aliquota: informe um numero, como 150 ou 150,50",
        "servico nao gravado, valor: no maximo 2 casas decimais",
    ];
    for m in mensagens {
        let e = erro_do_cliente(m);
        for ruim in [
            "nao ",
            "digito",
            " ate ",
            "valido",
            "numero",
            "so'",
            "e' ",
            "_ie",
            "sem_nif",
            "inscricao",
            "endereco",
            "maximo",
            "codigo",
        ] {
            // "digitos"/"digito" so' aparecem acentuados
            let sem_acento = e.texto.replace("dígito", "").replace("dígitos", "");
            assert!(
                !sem_acento.contains(ruim),
                "'{ruim}' sobrou em '{}' (de '{m}')",
                e.texto
            );
        }
        assert!(
            e.texto
                .chars()
                .next()
                .is_some_and(|c| c.is_uppercase() || !c.is_alphabetic()),
            "{}",
            e.texto
        );
    }
    assert_eq!(
        erro_do_cliente(mensagens[0]).texto,
        "O dígito verificador não confere"
    );
    assert_eq!(
        erro_do_cliente(mensagens[2]).texto,
        "Informe o CPF ou o CNPJ; só o cliente do exterior leva, no lugar, o NIF ou o motivo de não ter NIF (um deles)"
    );
    assert_eq!(
        erro_do_cliente(mensagens[3]).texto,
        "O indicador 1 (contribuinte) exige a inscrição estadual"
    );
}

#[test]
fn erro_geral_tira_o_prefixo_tecnico_e_acentua() {
    let m = "cadastros: o arquivo clientes.json esta ilegivel e nada foi alterado; confira o arquivo na pasta cadastros da pasta de notas ou restaure uma copia";
    let t = erro_geral(m);
    assert!(t.starts_with("O arquivo clientes.json"), "{t}");
}

#[test]
fn a_mascara_vale_ao_digitar() {
    let mut f = FormCliente::novo();
    assert_eq!(
        f.definir(CampoCliente::Documento, "11222333000181"),
        "11.222.333/0001-81"
    );
    assert_eq!(
        f.definir(CampoCliente::Documento, "52998224725"),
        "529.982.247-25"
    );
    assert_eq!(f.definir(CampoCliente::Cep, "01001000"), "01001-000");
    assert_eq!(
        f.definir(CampoCliente::Telefone, "11988887777"),
        "(11) 98888-7777"
    );
    assert_eq!(f.definir(CampoCliente::Municipio, "35503ab08x9"), "3550308");
    assert_eq!(
        f.definir(CampoCliente::InscricaoEstadual, "isento"),
        "ISENTO"
    );
    assert_eq!(f.definir(CampoCliente::Pais, "usa!"), "US");
    let mut s = FormServico::novo();
    assert_eq!(s.definir(CampoServico::Ctribnac, "040101"), "04.01.01");
    assert_eq!(s.definir(CampoServico::Nbs, "123456789"), "1.2345.67.89");
    assert_eq!(s.definir(CampoServico::Valor, "1234,5"), "1.234,5");
    assert_eq!(s.definir(CampoServico::Aliquota, "2,5%"), "2,5");
}

#[test]
fn o_cliente_vai_e_volta_pelo_formulario_sem_perder_nada() {
    let pasta = PastaTemporaria::nova("form-ida-volta");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let mut f = FormCliente::novo();
    for (c, t) in [
        (CampoCliente::Apelido, "padaria"),
        (CampoCliente::Documento, "11222333000181"),
        (CampoCliente::Nome, "Padaria Exemplo LTDA"),
        (CampoCliente::InscricaoMunicipal, "4455"),
        (CampoCliente::InscricaoEstadual, "000180374400"),
        (CampoCliente::Email, "contato@exemplo.com.br"),
        (CampoCliente::Telefone, "11988887777"),
        (CampoCliente::Cep, "01001000"),
        (CampoCliente::Logradouro, "Rua das Flores"),
        (CampoCliente::Numero, "100"),
        (CampoCliente::Complemento, "Sala 2"),
        (CampoCliente::Bairro, "Centro"),
        (CampoCliente::Municipio, "3550308"),
    ] {
        f.definir(c, t);
    }
    f.indicador_ie = Some(1);
    let gravado = conjunto.gravar(f.para_cliente(), Modo::Criar).unwrap();
    // o nome e a UF do municipio vieram da tabela, junto do codigo
    let e = gravado.endereco.clone().unwrap();
    assert_eq!((e.cmun.as_str(), e.uf.as_str()), ("3550308", "SP"));
    assert!(
        e.municipio.to_lowercase().contains("paulo"),
        "{}",
        e.municipio
    );
    let lido = conjunto.resolver("padaria").unwrap();
    let de_volta = FormCliente::do_cliente(&lido);
    assert_eq!(
        de_volta.texto(CampoCliente::Documento),
        "11.222.333/0001-81"
    );
    assert_eq!(de_volta.texto(CampoCliente::Telefone), "(11) 98888-7777");
    assert_eq!(de_volta.indicador_ie, Some(1));
    assert!(!de_volta.exterior);
    // gravar de novo o que veio do cadastro da o mesmo cadastro (o cadastro limpa a mascara)
    let mut de_novo = de_volta.para_cliente();
    de_novo.normalizar().unwrap();
    assert_eq!(de_novo, lido);
}

#[test]
fn o_cliente_do_exterior_leva_nif_ou_motivo_e_o_endereco_de_la() {
    let pasta = PastaTemporaria::nova("form-exterior");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().clientes();
    let mut f = FormCliente::novo();
    f.exterior = true;
    f.definir(CampoCliente::Apelido, "acme");
    f.definir(CampoCliente::Nome, "Acme Inc");
    f.definir(CampoCliente::Nif, "US-123456");
    f.definir(CampoCliente::Pais, "us");
    f.definir(CampoCliente::CodPostal, "10001");
    f.definir(CampoCliente::Cidade, "New York");
    f.definir(CampoCliente::Estado, "NY");
    // o CPF/CNPJ digitado antes de marcar "do exterior" nao vai
    f.definir(CampoCliente::Documento, "11222333000181");
    let g = conjunto.gravar(f.para_cliente(), Modo::Criar).unwrap();
    assert!(g.e_do_exterior());
    assert_eq!(g.nif, "US-123456");
    assert_eq!(g.endereco.as_ref().unwrap().pais, "US");
    let de_volta = FormCliente::do_cliente(&conjunto.resolver("acme").unwrap());
    assert!(de_volta.exterior);
    assert_eq!(de_volta.texto(CampoCliente::Cidade), "New York");
    // sem NIF, o motivo vale
    let mut f2 = f.clone();
    f2.definir(CampoCliente::Apelido, "outro");
    f2.definir(CampoCliente::Nif, "");
    assert!(conjunto.gravar(f2.para_cliente(), Modo::Criar).is_err());
    f2.sem_nif = Some(1);
    let g2 = conjunto.gravar(f2.para_cliente(), Modo::Criar).unwrap();
    assert_eq!(g2.sem_nif, Some(1));
}

#[test]
fn o_servico_vai_e_volta_pelo_formulario_com_valor_em_dinheiro() {
    let pasta = PastaTemporaria::nova("form-servico");
    let conjunto = Cadastros::abrir(pasta.caminho()).unwrap().servicos();
    let mut f = FormServico::novo();
    for (c, t) in [
        (CampoServico::Codigo, "consulta"),
        (CampoServico::Descricao, "Consulta de rotina"),
        (CampoServico::Ctribnac, "040101"),
        (CampoServico::Nbs, "123456789"),
        (CampoServico::CindOp, "100301"),
        (CampoServico::ClassTrib, "000001"),
        (CampoServico::Aliquota, "2,5"),
        (CampoServico::Valor, "1.234,50"),
    ] {
        f.definir(c, t);
    }
    let g = conjunto.gravar(f.para_servico(), Modo::Criar).unwrap();
    assert_eq!((g.valor.as_str(), g.aliquota.as_str()), ("1234.50", "2.5"));
    let ibs = g.ibscbs.clone().unwrap();
    assert_eq!(
        (
            ibs.cind_op.as_str(),
            ibs.cst.as_str(),
            ibs.cclass_trib.as_str()
        ),
        ("100301", "000", "000001")
    );
    let de_volta = FormServico::do_servico(&conjunto.resolver("consulta").unwrap());
    assert_eq!(de_volta.texto(CampoServico::Valor), "1.234,50");
    assert_eq!(de_volta.texto(CampoServico::Aliquota), "2,5");
    assert_eq!(de_volta.texto(CampoServico::Ctribnac), "04.01.01");
    let mut de_novo = de_volta.para_servico();
    de_novo.normalizar().unwrap();
    assert_eq!(de_novo, g);
}

#[test]
fn a_conferencia_de_um_campo_so_olha_aquele_campo() {
    let mut f = FormCliente::novo();
    // so' o documento digitado, errado: o erro e' dele, sem o "nome obrigatorio" que ainda nao vem ao caso
    f.definir(CampoCliente::Documento, "11222333000182");
    assert_eq!(
        f.conferir_campo(CampoCliente::Documento).as_deref(),
        Some("O dígito verificador não confere")
    );
    assert_eq!(f.conferir_campo(CampoCliente::Nome), None);
    f.definir(CampoCliente::Documento, "11222333000181");
    assert_eq!(f.conferir_campo(CampoCliente::Documento), None);
    f.definir(CampoCliente::Email, "sem-arroba");
    assert!(f.conferir_campo(CampoCliente::Email).is_some());
    let mut s = FormServico::novo();
    s.definir(CampoServico::Aliquota, "9");
    assert_eq!(
        s.conferir_campo(CampoServico::Aliquota).as_deref(),
        Some("O ISS vai até 5%")
    );
    assert_eq!(s.conferir_campo(CampoServico::Descricao), None);
}

#[test]
fn a_inscricao_que_nao_confere_na_uf_avisa_sem_impedir_salvar() {
    let mut f = FormCliente::novo();
    f.definir(CampoCliente::Nome, "Cliente Teste");
    f.definir(CampoCliente::Apelido, "cliente");
    f.definir(CampoCliente::Documento, "11222333000181");
    f.definir(CampoCliente::InscricaoEstadual, "123456789");
    // sem municipio nao ha UF: nada a dizer
    assert_eq!(f.conferir_campo(CampoCliente::InscricaoEstadual), None);
    f.definir(CampoCliente::Municipio, "3550308");
    let aviso = f
        .conferir_campo(CampoCliente::InscricaoEstadual)
        .unwrap_or_default();
    assert!(
        aviso.starts_with("Confira a inscrição") && aviso.contains("SP"),
        "{aviso}"
    );
    // o aviso nao impede: o cadastro aceita a inscricao como esta
    let mut c = f.para_cliente();
    assert_eq!(c.normalizar(), Ok(()));
    f.definir(CampoCliente::InscricaoEstadual, "110.042.490.114");
    assert_eq!(f.conferir_campo(CampoCliente::InscricaoEstadual), None);
    f.definir(CampoCliente::InscricaoEstadual, "isento");
    assert_eq!(f.conferir_campo(CampoCliente::InscricaoEstadual), None);
}

#[test]
fn apelido_sugerido_tira_a_forma_juridica_e_cabe() {
    for (nome, esperado) in [
        ("Padaria Exemplo LTDA", "Padaria Exemplo"),
        ("PADARIA PAO QUENTE ME", "PADARIA PAO QUENTE"),
        ("Maria de Ensaio", "Maria de Ensaio"),
        ("Acme Comercio de Alimentos e Bebidas SA", "Acme Comercio"),
        ("Revisão geral do equipamento", "Revisão geral"),
        ("Consulta de rotina", "Consulta de rotina"),
        ("  Joao   da   Silva  ", "Joao da Silva"),
        ("A/B Servicos", "AB Servicos"),
        ("", ""),
        ("LTDA", ""),
    ] {
        assert_eq!(apelido_sugerido(nome), esperado, "{nome}");
    }
    assert!(apelido_sugerido(&"x".repeat(200)).chars().count() <= 40);
}

#[test]
fn formulario_vazio_e_o_que_nao_tem_nada() {
    assert!(FormCliente::novo().vazio());
    let mut f = FormCliente::novo();
    f.exterior = true;
    assert!(!f.vazio());
    assert!(FormServico::novo().vazio());
    let mut s = FormServico::novo();
    s.definir(CampoServico::Valor, "1");
    assert!(!s.vazio());
}
