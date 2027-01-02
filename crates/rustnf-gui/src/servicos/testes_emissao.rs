// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A emissao com o emissor de demonstracao e uma pasta temporaria: nenhuma chamada a Sefin, nenhum cofre real.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};
use rustnf_app::config::Config;
use rustnf_app::notas::Notas;
use rustnf_app::segredo::Segredo;

use super::*;
use crate::demonstracao::{Desfecho, EmissorDemonstracao, FabricaDemonstracao};
use crate::modelo::emissao::DesfechoEmissao;
use crate::modelo::nota::CampoNota;
use crate::modelo::pedido::testes::nota_do_caso;
use crate::modelo::pedido::PedidoCongelado;
use crate::testes_comuns::PastaTemporaria;

const SENHA: &str = "senha-do-teste-123";
const CNPJ: &str = "11222333000181";

fn rodar<T>(futuro: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(futuro)
}

/// Tudo para emitir: pasta de ensaio, certificado de teste, senha no cofre em memoria e o emissor de teste.
struct Ensaio {
    _pasta: PastaTemporaria,
    servicos: Servicos,
    config: Config,
    emissor: Arc<EmissorDemonstracao>,
}

fn agora_fixo() -> DateTime<Utc> {
    "2026-11-21T15:00:00Z".parse().unwrap()
}

fn ensaio(roteiro: &[Desfecho]) -> Ensaio {
    let pasta = PastaTemporaria::nova("emissao");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let mut config = Config::default();
    config.emitente.cnpj = CNPJ.into();
    config.emitente.nome = "OFICINA DE TESTE LTDA".into();
    config.emitente.inscricao_municipal = "123456".into();
    config.emitente.municipio = "3550308".into();
    config.emitente.op_simples = 3;
    config.emitente.regime_apuracao = 1;
    config.sefin.pfx = pfx.to_string_lossy().into_owned();
    config.notas.pasta = pasta.caminho().join("notas").to_string_lossy().into_owned();
    let cofre = Arc::new(CofreEmMemoria::novo());
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    let emissor = EmissorDemonstracao::novo(2, roteiro, Duration::ZERO);
    let servicos = Servicos::com(
        Some(pasta.caminho().join("rustnf.toml")),
        Arc::new(|_| None),
        cofre,
        false,
        Arc::new(SemConexao),
        Arc::new(agora_fixo),
    )
    .com_fabrica(FabricaDemonstracao::nova(emissor.clone()));
    Ensaio {
        _pasta: pasta,
        servicos,
        config,
        emissor,
    }
}

struct SemConexao;

impl Conexao for SemConexao {
    fn testar(&self, _preparo: Preparo) -> FuturoConexao {
        Box::pin(async { (false, String::new()) })
    }
}

fn emitir_pedido(e: &Ensaio, tentativa: &PedidoCongelado) -> DesfechoEmissao {
    let preparo = e.servicos.preparar_emissao(&e.config, None).unwrap();
    rodar(emitir(
        e.servicos.fabrica(),
        preparo,
        e.config.clone(),
        tentativa.clone(),
    ))
}

fn notas(e: &Ensaio) -> Notas {
    Notas::abrir(&e.config.notas.pasta).unwrap()
}

#[test]
fn autorizada_guarda_o_xml_entra_no_indice_e_o_numero_avanca() {
    let e = ensaio(&[Desfecho::Autorizada]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    assert_eq!(t.numero, 1);
    assert_eq!(t.emissao, "2026-11-21T11:59:00-03:00");
    let DesfechoEmissao::Autorizada {
        numero,
        chave,
        guardada,
        aviso,
        recuperada,
        ..
    } = emitir_pedido(&e, &t)
    else {
        panic!("esperava autorizada");
    };
    assert_eq!(numero, "1");
    assert!(guardada);
    assert_eq!(aviso, None);
    assert!(!recuperada);
    let pasta = notas(&e);
    let lista = pasta.listar().unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].chave, chave);
    assert_eq!(lista[0].numero_dps, "1");
    assert!(pasta.ler_xml(&chave).unwrap().contains("<NFSe"));
    assert_eq!(pasta.proximo_numero("1").unwrap(), 2);
}

/// O dia da tela (a competencia) e o do `dhEmi` se contam no mesmo fuso, o do municipio: noutro, perto da meia-noite, a Sefin recusa a
/// nota por a competencia ser depois da emissao (E0015).
#[test]
fn perto_da_meia_noite_a_emissao_nunca_fica_antes_da_competencia_da_tela() {
    let mut e = ensaio(&[]);
    for (municipio, agora, competencia, emissao) in [
        // 00:00:30 em Sao Paulo, com a folga de 60 s
        (
            "3550308",
            "2026-11-21T03:00:30Z",
            "21/11/2026",
            "2026-11-21T00:00:00-03:00",
        ),
        // o mesmo instante em Rio Branco ainda e' a vespera
        (
            "1200401",
            "2026-11-21T03:00:30Z",
            "20/11/2026",
            "2026-11-20T21:59:30-05:00",
        ),
        // 00:00:30 em Rio Branco
        (
            "1200401",
            "2026-11-21T05:00:30Z",
            "21/11/2026",
            "2026-11-21T00:00:00-05:00",
        ),
    ] {
        e.config.emitente.municipio = municipio.into();
        let agora: DateTime<Utc> = agora.parse().unwrap();
        e.servicos.relogio = Arc::new(move || agora);
        let mut nota = nota_do_caso();
        nota.competencia = e.servicos.contexto_da_nota(&e.config).hoje();
        assert_eq!(nota.competencia, competencia, "{municipio} {agora}");
        let t = e.servicos.congelar_pedido(&e.config, &nota).unwrap();
        assert_eq!(t.emissao, emissao, "{municipio} {agora}");
    }
}

/// O XML fora do lugar nao diz o ambiente da nota: quando ele volta, a janela o le.
#[test]
fn a_nota_de_teste_se_reconhece_quando_o_xml_volta() {
    let e = ensaio(&[Desfecho::Autorizada]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    let DesfechoEmissao::Autorizada { chave, .. } = emitir_pedido(&e, &t) else {
        panic!("esperava autorizada");
    };
    let lista = notas(&e).listar().unwrap();
    let xml = notas(&e).caminho_do_xml_guardado(&chave).unwrap();
    let fora = xml.with_extension("fora");
    std::fs::rename(&xml, &fora).unwrap();
    assert!(e.servicos.notas_de_teste(&e.config, &lista).is_empty());
    std::fs::rename(&fora, &xml).unwrap();
    for _ in 0..2 {
        assert!(e
            .servicos
            .notas_de_teste(&e.config, &lista)
            .contains(&chave));
    }
}

/// Com o programa em producao, a nota de teste fica fora da exportacao, e a que nao diz o ambiente vai, contada: quem exporta confere
/// antes de mandar ao contador.
#[test]
fn a_exportacao_conta_a_nota_que_nao_diz_o_ambiente() {
    let e = ensaio(&[Desfecho::Autorizada, Desfecho::Autorizada]);
    for _ in 0..2 {
        let t = e
            .servicos
            .congelar_pedido(&e.config, &nota_do_caso())
            .unwrap();
        assert!(matches!(
            emitir_pedido(&e, &t),
            DesfechoEmissao::Autorizada { .. }
        ));
    }
    let lista = notas(&e).listar().unwrap();
    let xml = notas(&e).caminho_do_xml_guardado(&lista[0].chave).unwrap();
    std::fs::write(&xml, "<NFSe/>").unwrap();
    let destino = e._pasta.caminho().join("para o contador");
    for (ambiente, copiadas, de_teste, sem_ambiente) in
        [("producao", 1, 1, 1), ("restrita", 2, 1, 0)]
    {
        let mut config = e.config.clone();
        config.sefin.ambiente = ambiente.into();
        let feito = e
            .servicos
            .exportar_notas(&config, &lista, &destino)
            .unwrap();
        assert_eq!(
            (feito.feito.copiadas, feito.de_teste, feito.sem_ambiente),
            (copiadas, de_teste, sem_ambiente),
            "{ambiente}"
        );
    }
}

#[test]
fn o_numero_congelado_fica_reservado_e_outra_emissao_da_pasta_pega_o_seguinte() {
    let e = ensaio(&[Desfecho::Autorizada]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    assert_eq!(t.numero, 1);
    // a linha de comando, o HTTP ou o MCP na mesma pasta, enquanto a janela segura o pedido congelado
    let outra = notas(&e).reservar_numero("1").unwrap();
    assert_eq!(outra.numero, 2, "o 1 e' da janela");
    assert!(matches!(
        notas(&e).reservar_este("1", 1),
        Err(rustnf_app::notas::ErroNotas::NumeroEmUso)
    ));
    drop(outra);
    // a janela envia o numero dela: a reserva e' a dela mesma, nao NumeroEmUso
    let DesfechoEmissao::Autorizada { numero, .. } = emitir_pedido(&e, &t) else {
        panic!("esperava autorizada");
    };
    assert_eq!(numero, "1");
}

#[test]
fn soltar_o_pedido_congelado_solta_o_numero() {
    let e = ensaio(&[]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    let copia = t.clone();
    drop(t);
    assert_eq!(
        notas(&e).reservar_numero("1").unwrap().numero,
        2,
        "a copia (fase Pendente) ainda segura"
    );
    drop(copia);
    assert_eq!(notas(&e).reservar_numero("1").unwrap().numero, 1);
}

#[test]
fn rejeitada_nao_gasta_numero_e_marca_o_campo_que_a_sefin_apontou() {
    let e = ensaio(&[Desfecho::Rejeitada]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    let DesfechoEmissao::Rejeitada { mensagens } = emitir_pedido(&e, &t) else {
        panic!("esperava rejeitada");
    };
    assert_eq!(mensagens.len(), 2);
    assert_eq!(mensagens[0].codigo, "E0312");
    assert_eq!(mensagens[0].campo, Some(CampoNota::Ctribnac));
    assert_eq!(mensagens[1].campo, None);
    assert_eq!(notas(&e).proximo_numero("1").unwrap(), 1);
    assert!(notas(&e).listar().unwrap().is_empty());
    // a tela volta a editar e solta o pedido: o proximo congelamento usa o MESMO numero
    drop(t);
    let outra = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    assert_eq!(outra.numero, 1);
}

#[test]
fn sem_resposta_e_tentar_de_novo_reenvia_o_mesmo_pedido_e_recupera_a_nota() {
    let e = ensaio(&[Desfecho::SemResposta, Desfecho::Recuperada]);
    let t = e
        .servicos
        .congelar_pedido(&e.config, &nota_do_caso())
        .unwrap();
    let primeira = emitir_pedido(&e, &t);
    assert!(primeira.deixa_pendente(), "{primeira:?}");
    assert!(notas(&e).listar().unwrap().is_empty());
    assert_eq!(
        notas(&e).proximo_numero("1").unwrap(),
        1,
        "sem resposta nao gasta numero"
    );
    // "Tentar de novo": o MESMO pedido congelado
    let DesfechoEmissao::Autorizada {
        recuperada,
        guardada,
        ..
    } = emitir_pedido(&e, &t)
    else {
        panic!("esperava autorizada");
    };
    assert!(recuperada);
    assert!(guardada);
    let chamadas = e.emissor.chamadas();
    assert_eq!(chamadas.len(), 2);
    assert_eq!(chamadas[0], chamadas[1], "o reenvio tem de ser identico");
    assert_eq!(chamadas[0].numero, "1");
    assert_eq!(
        chamadas[0].emissao.as_deref(),
        Some("2026-11-21T11:59:00-03:00")
    );
    assert_eq!(notas(&e).proximo_numero("1").unwrap(), 2);
}

#[test]
fn a_segunda_emissao_usa_o_numero_seguinte() {
    let e = ensaio(&[Desfecho::Autorizada]);
    for esperado in 1..=2u64 {
        let t = e
            .servicos
            .congelar_pedido(&e.config, &nota_do_caso())
            .unwrap();
        assert_eq!(t.numero, esperado);
        let d = emitir_pedido(&e, &t);
        assert!(matches!(d, DesfechoEmissao::Autorizada { .. }), "{d:?}");
    }
    let chamadas = e.emissor.chamadas();
    assert_eq!(chamadas[0].numero, "1");
    assert_eq!(chamadas[1].numero, "2");
    assert_eq!(notas(&e).listar().unwrap().len(), 2);
}

#[test]
fn sem_senha_guardada_pede_a_senha_e_a_digitada_vale_so_para_a_emissao() {
    let e = ensaio(&[Desfecho::Autorizada]);
    // apaga a senha do cofre: a emissao precisa da digitada
    e.servicos.apagar_senha(&e.config).unwrap();
    assert!(matches!(
        e.servicos.preparar_emissao(&e.config, None),
        Err(ErroTela::SemSenha)
    ));
    assert!(matches!(
        e.servicos
            .preparar_emissao(&e.config, Some(&Segredo::novo("errada".into()))),
        Err(ErroTela::SenhaIncorreta)
    ));
    assert!(e
        .servicos
        .preparar_emissao(&e.config, Some(&Segredo::novo(SENHA.into())))
        .is_ok());
    // e nao ficou guardada
    assert_eq!(e.servicos.senha_guardada(&e.config), Some(false));
}

#[test]
fn recusa_da_biblioteca_nao_envia_nada() {
    let e = ensaio(&[Desfecho::Autorizada]);
    let mut dados = nota_do_caso();
    dados.definir(CampoNota::Competencia, "21/12/2099");
    let t = e.servicos.congelar_pedido(&e.config, &dados).unwrap();
    let DesfechoEmissao::Recusada { pendencia } = emitir_pedido(&e, &t) else {
        panic!("esperava recusada");
    };
    assert_eq!(pendencia.campo, Some(CampoNota::Competencia));
    assert_eq!(e.emissor.total_de_chamadas(), 0);
}

#[test]
fn rascunho_ida_e_volta_na_pasta_de_notas_sem_confundir_a_lista() {
    let e = ensaio(&[Desfecho::Autorizada]);
    assert_eq!(e.servicos.ler_rascunho(&e.config), None);
    let mut dados = nota_do_caso();
    dados.identificar();
    e.servicos.gravar_rascunho(&e.config, &dados).unwrap();
    assert_eq!(e.servicos.ler_rascunho(&e.config), Some(dados));
    // a pasta de notas continua legivel e o rascunho nao entra na lista
    assert!(notas(&e).listar().unwrap().is_empty());
    assert_eq!(notas(&e).proximo_numero("1").unwrap(), 1);
    // arquivo ilegivel ou de outra versao: ignorado, sem erro
    let arquivo =
        std::path::Path::new(&e.config.notas.pasta).join(crate::modelo::rascunho::ARQUIVO);
    std::fs::write(&arquivo, b"{ nao e json").unwrap();
    assert_eq!(e.servicos.ler_rascunho(&e.config), None);
    std::fs::write(&arquivo, b"{\"versao\":99,\"dados\":{}}").unwrap();
    assert_eq!(e.servicos.ler_rascunho(&e.config), None);
    e.servicos
        .gravar_rascunho(&e.config, &nota_do_caso())
        .unwrap();
    e.servicos.apagar_rascunho(&e.config).unwrap();
    assert!(!arquivo.exists());
    // apagar o que nao existe nao e' erro
    e.servicos.apagar_rascunho(&e.config).unwrap();
    // sem pasta configurada nao ha rascunho
    let mut sem = e.config.clone();
    sem.notas.pasta.clear();
    assert_eq!(e.servicos.ler_rascunho(&sem), None);
    assert!(e.servicos.gravar_rascunho(&sem, &nota_do_caso()).is_err());
}

#[test]
fn servicos_sem_fabrica_nao_enviam_nada_e_nao_dizem_que_e_demonstracao() {
    let pasta = PastaTemporaria::nova("sem-fabrica");
    let s = crate::testes_comuns::servicos_de_teste(
        &pasta.caminho().join("x.toml"),
        Arc::new(SemConexao),
    )
    .0;
    assert!(!s.demonstracao());
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let mut config = Config::default();
    config.emitente.cnpj = CNPJ.into();
    config.sefin.pfx = pfx.to_string_lossy().into_owned();
    let preparo = s
        .preparar_emissao(&config, Some(&Segredo::novo(SENHA.into())))
        .unwrap();
    assert!(s.fabrica().criar(preparo).is_err());
}

#[test]
fn o_emissor_de_demonstracao_diz_que_e_demonstracao() {
    let e = ensaio(&[Desfecho::Autorizada]);
    assert!(e.servicos.demonstracao());
}

/// A 1h de Brasilia ainda e' a vespera no Acre: a tela e o envio usam o dia da UF, o mesmo do `dhEmi`.
#[test]
fn o_caixa_e_a_nfe_usam_o_dia_da_uf_do_emitente() {
    let virada: DateTime<Utc> = "2027-03-01T04:00:00Z".parse().unwrap();
    let servicos = Servicos::com(
        None,
        Arc::new(|_| None),
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(SemConexao),
        Arc::new(move || virada),
    );
    for (uf, dia) in [("SP", "2027-03-01"), ("AC", "2027-02-28")] {
        let mut config = Config::default();
        config.nfe.uf = uf.into();
        for contexto in [
            servicos.contexto_do_caixa(&config),
            servicos.contexto_da_nfe(&config),
        ] {
            assert_eq!(contexto.hoje.to_string(), dia, "{uf}");
        }
    }
    // com a folga maior que a hora que passou, o dhEmi ainda e' da vespera, e o regime da nota tambem
    let mut config = Config::default();
    config.nfe.uf = "SP".into();
    config.sefin.folga_relogio_s = 3601;
    let hoje = servicos.contexto_da_nfe(&config).hoje;
    assert_eq!(hoje.to_string(), "2027-02-28");
}

/// "Nao achei" so' vale com a unidade no ar: com ela fora, pode haver um rascunho la'.
#[cfg(windows)]
#[test]
fn o_rascunho_da_unidade_fora_do_ar_conta_como_havendo() {
    let p = crate::testes_comuns::PastaTemporaria::nova("ha-arquivo");
    let mut c = rustnf_app::config::Config::default();
    assert!(!crate::servicos::ha_arquivo(&c, "x.json"));
    c.notas.pasta = p.caminho().to_string_lossy().into_owned();
    assert!(!crate::servicos::ha_arquivo(&c, "x.json"));
    std::fs::write(p.caminho().join("x.json"), "{").unwrap();
    assert!(crate::servicos::ha_arquivo(&c, "x.json"));
    // a pasta que ainda nao nasceu, numa unidade que responde
    c.notas.pasta = (p.caminho().join("nova")).to_string_lossy().into_owned();
    assert!(!crate::servicos::ha_arquivo(&c, "x.json"));
    let livre = ('D'..='Z').find(|l| !std::path::Path::new(&format!("{l}:\\")).exists());
    c.notas.pasta = format!("{}:\\notas", livre.expect("uma letra livre"));
    assert!(crate::servicos::ha_arquivo(&c, "x.json"));
}

/// A rede que responde "nao existe" uma vez, com a unidade no ar, nao esconde o rascunho; nem a pasta que some entre as consultas.
#[test]
fn a_rede_que_pisca_nao_esconde_o_rascunho() {
    let p = crate::testes_comuns::PastaTemporaria::nova("ha-arquivo-pisca");
    std::fs::write(p.caminho().join("x.json"), "{").unwrap();
    for falham in 0..5 {
        let feitas = std::cell::Cell::new(0);
        let ha = crate::servicos::ha_em(p.caminho(), "x.json", |c| {
            feitas.set(feitas.get() + 1);
            if feitas.get() <= falham {
                return Err(std::io::ErrorKind::NotFound.into());
            }
            std::fs::metadata(c)
        });
        assert!(ha, "{falham} consultas sem resposta");
    }
    assert!(!crate::servicos::ha_em(p.caminho(), "nao-ha.json", |c| {
        std::fs::metadata(c)
    }));
}

/// Outro programa (antivirus, backup) segura o arquivo sem deixar apagar: o rascunho de uma nota que ja' saiu nao volta.
#[cfg(windows)]
#[test]
fn o_rascunho_preso_por_outro_programa_nao_volta() {
    use crate::modelo::{nfce_rascunho, nfe_rascunho, rascunho};
    use std::os::windows::fs::OpenOptionsExt as _;
    let e = ensaio(&[Desfecho::Autorizada]);
    let (s, c) = (&e.servicos, &e.config);
    let segurar = |nome: &str| {
        // le e deixa ler e gravar, mas nao apagar
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(std::path::Path::new(&c.notas.pasta).join(nome))
            .unwrap()
    };
    s.gravar_rascunho(c, &nota_do_caso()).unwrap();
    let preso = segurar(rascunho::ARQUIVO);
    s.apagar_rascunho(c).unwrap();
    assert!(s.ler_rascunho(c).is_none());
    drop(preso);
    let r = nfe_rascunho::Rascunho {
        dados: Default::default(),
        passo: crate::modelo::nfe_nova::PassoNfe::ParaQuem,
        enviada: false,
    };
    s.gravar_rascunho_nfe(c, &r).unwrap();
    let preso = segurar(nfe_rascunho::ARQUIVO);
    s.apagar_rascunho_nfe(c).unwrap();
    assert!(s.ler_rascunho_nfe(c).is_none());
    drop(preso);
    s.gravar_rascunho_caixa(c, &Default::default()).unwrap();
    let preso = segurar(nfce_rascunho::ARQUIVO);
    s.apagar_rascunho_caixa(c).unwrap();
    assert!(s.ler_rascunho_caixa(c).is_none());
    drop(preso);
}
