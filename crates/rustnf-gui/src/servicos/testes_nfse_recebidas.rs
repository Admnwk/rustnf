// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e recebidas fora da tela, com o ADN de teste e uma pasta temporaria: ler a pasta (a lista, o aviso da numeracao e a
//! fila), buscar notas novas (e a espera que a biblioteca impoe, sem uma chamada a mais), o detalhe, o DANFSe e o ajuste da
//! numeracao. Nenhuma chamada ao Ambiente Nacional, nenhum cofre real.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::notas::recebidas::{Papel, SituacaoRecebida};
use rustnf_app::segredo::Segredo;

use super::*;
use crate::demonstracao::{Desfecho, EmissorDemonstracao, Ensaio, FabricaDemonstracao};
use crate::demonstracao_nfse_recebidas::{
    semear_nfse_recebidas, AdnDemonstracao, NfseRecebidasDoEnsaio, RoteiroNfseRecebidas,
};
use crate::modelo::detalhe::LeituraDoXml;
use crate::modelo::nfse_recebidas::AvisoDeNumeracao;
use crate::modelo::nfse_recebidas_resultados::DesfechoBuscaNfse;
use crate::testes_comuns::PastaTemporaria;

const SENHA: &str = "senha-do-teste-123";
const CNPJ: &str = "11222333000181";

fn rodar<T>(futuro: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(futuro)
}

struct Cenario {
    _pasta: PastaTemporaria,
    servicos: Servicos,
    config: Config,
    adn: AdnDemonstracao,
    chaves: NfseRecebidasDoEnsaio,
}

fn cenario(roteiro: RoteiroNfseRecebidas) -> Cenario {
    let pasta = PastaTemporaria::nova("servico-nfse-recebidas");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let texto = format!(
        "[emitente]\ncnpj = \"{CNPJ}\"\nnome = \"OFICINA DE TESTE LTDA\"\ninscricao_municipal = \"123456\"\nmunicipio = \"3550308\"\nop_simples = 3\nregime_apuracao = 1\n\
         [sefin]\npfx = '{}'\n[notas]\npasta = '{}'\n",
        pfx.to_string_lossy(),
        pasta.caminho().join("notas").to_string_lossy()
    );
    let config = Config::de_texto(&texto).unwrap();
    let adn = AdnDemonstracao::novo(2, CNPJ, roteiro).unwrap();
    let chaves = semear_nfse_recebidas(&config, &adn).unwrap();
    let emissor = EmissorDemonstracao::com_ensaio(
        2,
        &[Desfecho::Autorizada],
        Ensaio {
            pasta: Some(pasta.caminho().join("notas")),
            adn: Some(adn.clone()),
            ..Ensaio::default()
        },
        Duration::ZERO,
    );
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    let cofre_dyn: Arc<dyn Cofre> = cofre;
    let servicos = Servicos::com(
        Some(pasta.caminho().join("rustnf.toml")),
        Arc::new(|_| None),
        cofre_dyn,
        false,
        Arc::new(SemConexao),
        Arc::new(chrono::Utc::now),
    )
    .com_fabrica(FabricaDemonstracao::nova(emissor));
    Cenario {
        _pasta: pasta,
        servicos,
        config,
        adn,
        chaves,
    }
}

struct SemConexao;

impl Conexao for SemConexao {
    fn testar(&self, _preparo: Preparo) -> FuturoConexao {
        Box::pin(async { (false, String::new()) })
    }
}

fn buscar(c: &Cenario) -> DesfechoBuscaNfse {
    let preparo = c.servicos.preparar_nfse_recebidas(&c.config, None).unwrap();
    rodar(buscar_nfse_recebidas(
        c.servicos.fabrica(),
        preparo,
        c.config.clone(),
    ))
}

fn situacao(c: &Cenario, chave: &str) -> SituacaoRecebida {
    c.servicos
        .carregar_nfse_recebidas(&c.config)
        .unwrap()
        .registros
        .into_iter()
        .find(|r| r.chave == chave)
        .unwrap()
        .situacao
}

#[test]
fn a_semente_poe_duas_notas_na_pasta_sem_espera_e_sem_aviso() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    let d = c.servicos.carregar_nfse_recebidas(&c.config).unwrap();
    assert_eq!(d.registros.len(), 2);
    assert!(d.registros.iter().all(|r| r.papel == Papel::Tomador));
    assert_eq!(
        situacao(&c, &c.chaves.contratada),
        SituacaoRecebida::Autorizada
    );
    assert_eq!(
        situacao(&c, &c.chaves.cancelada),
        SituacaoRecebida::Cancelada
    );
    assert_eq!(d.numeracao, None);
    // a semente nao deixa espera: a primeira busca da janela sai
    assert_eq!(d.fila.espera_ate, None);
    assert_eq!(d.fila.ult_nsu, 3);
    assert_eq!(
        c.adn.chamadas(),
        0,
        "o que se contou semeando nao e' do uso"
    );
}

#[test]
fn buscar_traz_as_notas_novas_o_aviso_da_numeracao_e_a_segunda_busca_espera_sem_ir_a_rede() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    let d = buscar(&c);
    let DesfechoBuscaNfse::Novas {
        novas,
        mais_na_fila,
        proxima,
        divisao,
        extra,
    } = &d
    else {
        panic!("esperava notas novas: {d:?}");
    };
    assert_eq!((*novas, *mais_na_fila), (2, false));
    assert!(proxima.is_some(), "a fila em dia manda esperar");
    assert!(
        divisao.contains("1 serviço que você contratou"),
        "{divisao}"
    );
    assert!(divisao.contains("1 nota em seu nome"), "{divisao}");
    assert!(extra.contains("1 aviso de notas"), "{extra}");
    assert_eq!(d.titulo(), "2 notas novas");
    // o cancelamento do primeiro servico chegou
    assert_eq!(
        situacao(&c, &c.chaves.contratada),
        SituacaoRecebida::Cancelada
    );
    let dados = c.servicos.carregar_nfse_recebidas(&c.config).unwrap();
    assert_eq!(dados.registros.len(), 4);
    // a DPS emitida fora do programa alcanca o proximo: o aviso nasce da pasta, sem sincronizar de novo
    let numeracao = dados.numeracao.expect("o aviso da numeracao");
    assert_eq!(numeracao.maior, c.chaves.numero_fora);
    let aviso = AvisoDeNumeracao::de(&numeracao);
    assert_eq!(aviso.proximo, c.chaves.numero_fora + 1);
    assert!(aviso.texto().contains("E0014"));
    // a espera esta na pasta e a biblioteca a respeita: nenhuma chamada nova
    assert!(dados.fila.espera_ate.is_some());
    let antes = c.adn.chamadas();
    assert!(antes >= 2, "o lote e o 'nenhum documento': {antes}");
    let de_novo = buscar(&c);
    assert!(
        matches!(de_novo, DesfechoBuscaNfse::Espera { .. }),
        "{de_novo:?}"
    );
    assert_eq!(c.adn.chamadas(), antes, "ZERO chamadas antes da hora");
}

#[test]
fn o_roteiro_espera_nasce_com_a_espera_e_a_busca_nem_sai() {
    let c = cenario(RoteiroNfseRecebidas::Espera);
    let dados = c.servicos.carregar_nfse_recebidas(&c.config).unwrap();
    let ate = dados.fila.espera_ate.expect("a pasta nasce com a espera");
    let agora = chrono::Utc::now();
    assert!(
        ate > agora && ate <= agora + chrono::Duration::minutes(61),
        "{ate} (agora {agora})"
    );
    let d = buscar(&c);
    assert!(matches!(d, DesfechoBuscaNfse::Espera { .. }), "{d:?}");
    assert!(
        d.texto().contains("O botão volta a funcionar às"),
        "{}",
        d.texto()
    );
    assert_eq!(c.adn.chamadas(), 0);
    assert_eq!(
        c.servicos
            .carregar_nfse_recebidas(&c.config)
            .unwrap()
            .registros
            .len(),
        2
    );
}

#[test]
fn o_roteiro_vazio_diz_nada_novo() {
    let c = cenario(RoteiroNfseRecebidas::Vazio);
    let d = buscar(&c);
    assert!(
        matches!(
            d,
            DesfechoBuscaNfse::NadaNovo {
                proxima: Some(_),
                ..
            }
        ),
        "{d:?}"
    );
    assert_eq!(d.titulo(), "Nada novo");
    assert_eq!(
        c.servicos
            .carregar_nfse_recebidas(&c.config)
            .unwrap()
            .registros
            .len(),
        2
    );
}

#[test]
fn o_detalhe_le_o_xml_guardado_e_o_danfse_sai_com_a_marca_de_cancelada() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    let n = c
        .servicos
        .ler_nfse_recebida(&c.config, &c.chaves.contratada)
        .unwrap();
    assert!(!n.emitida_pelo_programa);
    let LeituraDoXml::Lida(d) = &n.leitura else {
        panic!("esperava a nota lida: {:?}", n.leitura);
    };
    assert_eq!(d.valor_servico, "480,00");
    assert_eq!(d.chave, c.chaves.contratada);
    let pdf = c
        .servicos
        .danfse_da_nfse_recebida(&c.config, &c.chaves.contratada)
        .unwrap();
    assert!(pdf.is_file());
    assert_eq!(std::fs::read(&pdf).unwrap().get(..4), Some(&b"%PDF"[..]));
    // a cancelada tambem gera (com a marca); o XML aparece na pasta
    let cancelada = c
        .servicos
        .danfse_da_nfse_recebida(&c.config, &c.chaves.cancelada)
        .unwrap();
    assert_ne!(cancelada, pdf);
    assert!(c
        .servicos
        .caminho_do_xml_nfse_recebida(&c.config, &c.chaves.cancelada)
        .unwrap()
        .is_file());
}

#[test]
fn nota_que_nao_consta_da_pasta_diz_isso() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    let outra = "9".repeat(50);
    assert_eq!(
        c.servicos.ler_nfse_recebida(&c.config, &outra).unwrap_err(),
        ErroTela::NotaAusente
    );
    assert_eq!(
        c.servicos
            .danfse_da_nfse_recebida(&c.config, &outra)
            .unwrap_err(),
        ErroTela::NotaAusente
    );
    assert_eq!(
        c.servicos
            .caminho_do_xml_nfse_recebida(&c.config, "isto nao e' uma chave")
            .unwrap_err(),
        ErroTela::NotaAusente
    );
    // o indice que nao se le nao prova que a nota nao existe
    let indice = c._pasta.caminho().join("notas/recebidas/indice.json");
    assert!(indice.is_file());
    std::fs::write(&indice, "x").unwrap();
    assert_eq!(
        c.servicos
            .caminho_do_xml_nfse_recebida(&c.config, &c.chaves.contratada)
            .unwrap_err(),
        ErroTela::LeituraDaPasta
    );
    assert_eq!(
        c.servicos
            .ler_nfse_recebida(&c.config, &c.chaves.contratada)
            .unwrap_err(),
        ErroTela::LeituraDaPasta
    );
    assert_eq!(
        c.servicos
            .danfse_da_nfse_recebida(&c.config, &c.chaves.contratada)
            .unwrap_err(),
        ErroTela::LeituraDaPasta
    );
    // a emitida, a mesma coisa
    std::fs::write(c._pasta.caminho().join("notas/indice.json"), "x").unwrap();
    assert_eq!(
        c.servicos
            .caminho_do_xml(&c.config, &c.chaves.contratada)
            .unwrap_err(),
        ErroTela::LeituraDaPasta
    );
}

#[test]
fn ajustar_a_numeracao_faz_o_aviso_sumir() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    buscar(&c);
    let numeracao = c
        .servicos
        .carregar_nfse_recebidas(&c.config)
        .unwrap()
        .numeracao
        .unwrap();
    let n = c
        .servicos
        .definir_proximo(&c.config, numeracao.proximo())
        .unwrap();
    assert_eq!(n, c.chaves.numero_fora + 1);
    assert_eq!(
        c.servicos
            .carregar_nfse_recebidas(&c.config)
            .unwrap()
            .numeracao,
        None
    );
}

#[test]
fn sem_pasta_a_leitura_diz_que_a_pasta_nao_serve() {
    let c = cenario(RoteiroNfseRecebidas::Normal);
    let mut sem = c.config.clone();
    sem.notas.pasta = String::new();
    assert_eq!(
        c.servicos.carregar_nfse_recebidas(&sem).unwrap_err(),
        ErroTela::Pasta
    );
}
