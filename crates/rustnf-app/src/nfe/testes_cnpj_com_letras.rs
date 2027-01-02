// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A empresa de CNPJ alfanumerico: a chave da NF-e e da NFC-e leva as letras (`TChNFe`: 6 digitos, 12 posicoes com letra ou digito, 26
//! digitos), e cada operacao por chave tem de achar a nota. Com a chave so' de numeros, a emissao parava antes do envio.

use chrono::{TimeZone, Utc};
use rustnf::assinatura::cert_a1::{self, Certificado};

use super::testes_comuns::*;
use super::{cancelar, consultar, corrigir, danfe_da_pasta, emitir, retomar, Contexto};
use crate::cofre::CofreEmMemoria;
use crate::config::Config;
use crate::nfce::{self, Modo};
use crate::notas::nfe::{Filtro, NotasNfe, Situacao};
use crate::testes_comuns::PastaTemporaria;

/// O exemplo da Receita Federal para o CNPJ alfanumerico.
const CNPJ: &str = "12ABC34501DE35";
const NPROT_EVT: &str = "135260000000077";

fn certificado_com_letras() -> Certificado {
    let pfx = cert_a1::gerar_teste(
        CNPJ,
        "LOJA DE TESTE",
        "teste",
        3650,
        true,
        false,
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
    )
    .unwrap();
    cert_a1::carregar(&pfx, "teste").unwrap()
}

fn da_empresa_com_letras(mut config: Config) -> Config {
    config.emitente.cnpj = CNPJ.into();
    config.validar().unwrap();
    config
}

fn cenario(rotulo: &str, roteiro: Vec<(&'static str, Resp)>) -> Cenario {
    let mut c = Cenario::novo(rotulo, vec![]);
    c.config = da_empresa_com_letras(c.config);
    c.certificado = certificado_com_letras();
    c.cliente = cliente(&c.config, c.gravador.clone());
    c.roteiro(roteiro);
    c
}

/// Como a pessoa cola: minusculas, com o `NFe` do `Id` e os grupos do DANFE.
fn colada(chave: &str) -> String {
    format!("NFe {}", rustnf::chave_dfe::formatar(chave)).to_lowercase()
}

#[tokio::test]
async fn a_nf_e_sai_e_se_consulta_corrige_imprime_e_cancela_pela_chave_com_letras() {
    let c = cenario(
        "nfe-letras",
        vec![
            (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
            (CON, consulta("100", "Autorizado o uso da NF-e", NPROT)),
            (
                EVT,
                evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
            ),
            (
                EVT,
                evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
            ),
        ],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Autorizada));
    assert_eq!(&e.chave[6..20], CNPJ);
    assert_eq!(c.notas.proximo_numero(HOM, "1").unwrap(), 2);

    let na_tela = colada(&e.chave);
    let v = consultar(&c.ctx(), &na_tela).await.unwrap();
    assert!(v.erro().is_none(), "{:?}", v.para_json());
    let r = corrigir(&c.ctx(), &na_tela, "Correcao do texto da nota", None)
        .await
        .unwrap();
    assert!(r.erro().is_none() && r.guardado, "{:?}", r.para_json());
    let papel = danfe_da_pasta(&c.notas, &c.config, &na_tela).unwrap();
    assert!(papel.bytes.starts_with(b"%PDF"));
    let r = cancelar(&c.ctx(), &na_tela, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    assert!(r.erro().is_none() && r.guardado, "{:?}", r.para_json());
    assert_eq!(
        c.notas.registro(&e.chave).unwrap().situacao,
        Situacao::Cancelada
    );
    assert_eq!(c.gravador.restantes(), 0);
}

#[tokio::test]
async fn a_lista_refeita_dos_arquivos_e_a_busca_acham_a_nota_de_chave_com_letras() {
    let c = cenario(
        "nfe-letras-lista",
        vec![(AUT, envio("100", "Autorizado o uso da NF-e", NPROT))],
    );
    let mut p = pedido();
    p["dest"]["documento"] = CNPJ.into();
    let chave = emitir(&c.ctx(), p, true).await.unwrap().chave;
    std::fs::remove_file(c.pasta.caminho().join("notas/nfe/indice.json")).unwrap();
    let feito = c.notas.reindexar().unwrap();
    assert_eq!(feito.ignorados, 0);
    let achadas = |busca: &str| {
        Filtro::novo(None, None, None, busca)
            .unwrap()
            .aplicar(c.notas.listar().unwrap())
            .len()
    };
    for busca in [
        chave.as_str(),
        &chave.to_lowercase(),
        &chave[6..],
        CNPJ,
        "12abc345",
        "12.ABC.345/01DE-35",
    ] {
        assert_eq!(achadas(busca), 1, "{busca}");
    }
    // as letras contam: o CNPJ de outra empresa, com os mesmos numeros, nao e' o desta nota
    for busca in ["12XYZ34501WK35", "ABD"] {
        assert_eq!(achadas(busca), 0, "{busca}");
    }
}

#[tokio::test]
async fn a_nota_sem_resposta_da_empresa_com_letras_fica_pendente_e_a_retomada_a_resolve() {
    let c = cenario(
        "nfe-letras-pendente",
        vec![(AUT, tempo()), (CON, tempo()), (CON, tempo())],
    );
    let e = emitir(&c.ctx(), pedido(), true).await.unwrap();
    assert_eq!(e.situacao, Some(Situacao::Pendente));
    c.roteiro(vec![(
        CON,
        consulta("100", "Autorizado o uso da NF-e", NPROT),
    )]);
    let feitos = retomar(&c.ctx()).await.unwrap();
    assert_eq!(feitos.len(), 1);
    assert_eq!(
        c.notas.registro(&e.chave).unwrap().situacao,
        Situacao::Autorizada
    );
}

#[tokio::test]
async fn a_nfc_e_sai_imprime_e_cancela_pela_chave_com_letras() {
    let pasta = PastaTemporaria::nova("nfce-letras");
    let config = da_empresa_com_letras(config(&pasta)).como_nfce();
    let gravador = Gravador::novo(vec![
        (AUT, envio("100", "Autorizado o uso da NF-e", NPROT)),
        (
            EVT,
            evento("135", "Evento registrado e vinculado a NF-e", NPROT_EVT),
        ),
    ]);
    let cliente = cliente(&config, gravador);
    let certificado = certificado_com_letras();
    let notas = NotasNfe::abrir_nfce(pasta.caminho().join("notas")).unwrap();
    let cofre = CofreEmMemoria::novo();
    let ctx = Contexto::novo(&cliente, &certificado, &config, Some(&notas))
        .com_agora(agora())
        .com_qr(nfce::opcoes_qr(&cofre, &config).unwrap());
    let mut p = pedido();
    p.as_object_mut().unwrap().remove("dest");
    let saiu = nfce::emitir(&ctx, p, true, Modo::Normal).await.unwrap();
    assert!(saiu.erro().is_none(), "{}", saiu.para_json());
    let chave = saiu.chave().to_string();
    assert_eq!(&chave[6..20], CNPJ);
    let na_tela = colada(&chave);
    let (xml, cancelada) = nfce::danfce::xml_da_pasta(&notas, &na_tela).unwrap();
    assert!(xml.contains(&chave) && !cancelada);
    let r = cancelar(&ctx, &na_tela, "Cancelamento por erro no pedido", None)
        .await
        .unwrap();
    assert!(r.erro().is_none() && r.guardado, "{:?}", r.para_json());
}
