// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::ffi::OsString;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Duration as Dias;
use rustnf::nfse::sefin::{ClienteNfse, FalhaRede, Transporte};
use rustnf_app::cofre::{Cofre, CofreEmMemoria};

use super::*;
use crate::testes_comuns::{servicos_de_teste, PastaTemporaria};

const SENHA: &str = "senha-do-teste-123";
const CNPJ: &str = "11222333000181";

type Resposta = Result<(u16, Vec<u8>), FalhaRede>;

/// Transporte de teste: uma resposta fixa para qualquer pedido, e a lista do que foi pedido.
#[derive(Clone)]
struct Gravador {
    resposta: Arc<Mutex<Resposta>>,
    pedidos: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Transporte for Gravador {
    async fn enviar(
        &self,
        metodo: &str,
        url: &str,
        _corpo: Option<Vec<u8>>,
        _aceita: &str,
    ) -> Result<(u16, Vec<u8>), FalhaRede> {
        self.pedidos.lock().unwrap().push(format!("{metodo} {url}"));
        self.resposta.lock().unwrap().clone()
    }
}

/// A conexao dos testes: o mesmo `ClienteNfse::testar` da biblioteca, com o transporte de teste.
struct ConexaoDeTeste(Gravador);

impl Conexao for ConexaoDeTeste {
    fn testar(&self, preparo: Preparo) -> FuturoConexao {
        let transporte = self.0.clone();
        Box::pin(async move {
            let ambiente = preparo.ambiente;
            let cliente =
                ClienteNfse::com_transporte(preparo.into_certificado(), ambiente, None, transporte)
                    .unwrap();
            cliente.testar().await
        })
    }
}

fn conexao_de_teste(
    resposta: Result<(u16, Vec<u8>), FalhaRede>,
) -> (Arc<ConexaoDeTeste>, Gravador) {
    let gravador = Gravador {
        resposta: Arc::new(Mutex::new(resposta)),
        pedidos: Arc::default(),
    };
    (Arc::new(ConexaoDeTeste(gravador.clone())), gravador)
}

fn config_com_certificado(pfx: &std::path::Path) -> Config {
    let mut c = Config::default();
    c.emitente.cnpj = CNPJ.into();
    c.sefin.pfx = pfx.to_string_lossy().into_owned();
    c
}

fn rodar<T>(futuro: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(futuro)
}

#[test]
fn arquivo_indicado_que_nao_existe_comeca_vazio_e_e_criado_ao_salvar() {
    let pasta = PastaTemporaria::nova("carga-novo");
    let arquivo = pasta.caminho().join("novo").join("rustnf.toml");
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let carga = s.carregar().unwrap();
    assert!(carga.arquivo_novo);
    assert_eq!(carga.arquivo, None);
    assert_eq!(carga.config, Config::default());
    assert_eq!(carga.ambiente, Ambiente::Restrita);
    let mut c = carga.config;
    c.emitente.nome = "EMPRESA".into();
    s.salvar(&c).unwrap();
    let lido = s.carregar().unwrap();
    assert!(!lido.arquivo_novo);
    assert_eq!(lido.config.emitente.nome, "EMPRESA");
    assert_eq!(lido.arquivo.as_deref(), Some(arquivo.as_path()));
}

/// P3 (varredura de 15/12): o arquivo mudado por outro programa depois da leitura nao e' gravado por cima.
#[test]
fn salvar_nao_apaga_a_mudanca_de_outro_programa() {
    let pasta = PastaTemporaria::nova("carga-conflito");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[servidor]\nporta = 9001\n").unwrap();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let carga = s.carregar().unwrap();
    // a propria gravacao nao conta como mudanca de fora
    s.salvar(&carga.config).unwrap();
    s.salvar(&carga.config).unwrap();
    // outro programa grava
    std::fs::write(&arquivo, "[servidor]\nporta = 9002\n").unwrap();
    let erro = s.salvar(&carga.config).unwrap_err();
    assert!(
        matches!(erro, ErroTela::Valor(ref m) if m == crate::servicos::AVISO_CONFIG_MUDOU),
        "{erro:?}"
    );
    assert_eq!(Config::ler(&arquivo).unwrap().servidor.porta, 9002);
    // lida de novo, grava
    let carga = s.carregar().unwrap();
    s.salvar(&carga.config).unwrap();
}

#[test]
fn a_configuracao_vem_do_mesmo_arquivo_da_linha_de_comando_e_o_ambiente_em_vigor_vem_da_variavel() {
    let pasta = PastaTemporaria::nova("carga-env");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(
        &arquivo,
        "[sefin]\nambiente = \"restrita\"\n[servidor]\nporta = 9001\n",
    )
    .unwrap();
    let cofre: Arc<dyn Cofre> = Arc::new(CofreEmMemoria::novo());
    let env: LerAmbiente =
        Arc::new(|nome| (nome == "RUSTNF_AMBIENTE").then(|| OsString::from("producao")));
    let s = Servicos::com(
        Some(arquivo.clone()),
        env,
        cofre,
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    );
    let carga = s.carregar().unwrap();
    // o que a tela edita e grava e' o arquivo, nao o ambiente
    assert_eq!(carga.config.sefin.ambiente, "restrita");
    assert_eq!(carga.ambiente, Ambiente::Producao);
    assert_eq!(carga.variaveis, vec!["RUSTNF_AMBIENTE"]);
    assert_eq!(carga.config.servidor.porta, 9001);
    // e a gravacao nao leva o valor da variavel para o arquivo
    s.salvar(&carga.config).unwrap();
    assert_eq!(Config::ler(&arquivo).unwrap().sefin.ambiente, "restrita");
}

#[test]
fn arquivo_com_sintaxe_errada_e_erro_sem_o_valor_e_sem_o_caminho() {
    let pasta = PastaTemporaria::nova("carga-ruim");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[sefin]\nsenha = \"abc-segredo\"\n").unwrap();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let erro = s.carregar().unwrap_err();
    let texto = erro.texto();
    assert!(texto.contains("linha 2"), "{texto}");
    assert!(!texto.contains("abc-segredo"));
    assert!(!texto.contains("rustnf.toml"));
}

#[test]
fn arquivo_com_valor_invalido_ainda_abre_para_a_tela_mostrar_o_erro_no_campo() {
    let pasta = PastaTemporaria::nova("carga-invalido");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[emitente]\nmunicipio = \"12\"\n").unwrap();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let carga = s.carregar().unwrap();
    assert_eq!(carga.config.emitente.municipio, "12");
    // salvar recusa o valor e nao toca no arquivo
    let erro = s.salvar(&carga.config).unwrap_err();
    assert!(matches!(erro, ErroTela::Valor(_)), "{erro:?}");
    assert!(std::fs::read_to_string(&arquivo)
        .unwrap()
        .contains("\"12\""));
}

#[test]
fn sem_local_de_configuracao_salvar_diz_o_que_fazer() {
    let cofre: Arc<dyn Cofre> = Arc::new(CofreEmMemoria::novo());
    let s = Servicos::com(
        None,
        Arc::new(|_| None),
        cofre,
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    );
    let erro = s.salvar(&Config::default()).unwrap_err();
    assert_eq!(erro, ErroTela::SemLocalDeConfiguracao);
    assert!(erro.texto().contains("--config"));
}

#[test]
fn guardar_senha_confere_que_abre_o_certificado_antes_de_gravar_no_cofre() {
    let pasta = PastaTemporaria::nova("guardar");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let (s, cofre) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    let c = config_com_certificado(&pfx);

    let erro = s
        .guardar_senha(&c, &Segredo::novo("outra-senha".into()))
        .unwrap_err();
    assert_eq!(erro, ErroTela::SenhaIncorreta);
    assert_eq!(erro.campo(), Some(Campo::Senha));
    assert!(!erro.texto().contains("outra-senha"));
    assert!(
        cofre.ler(CNPJ).unwrap().is_none(),
        "senha errada nao pode ficar no cofre"
    );
    assert_eq!(s.senha_guardada(&c), EstadoDaSenha::NaoGuardada);

    s.guardar_senha(&c, &Segredo::novo(SENHA.into())).unwrap();
    assert_eq!(cofre.ler(CNPJ).unwrap().unwrap().expor(), SENHA);
    assert_eq!(s.senha_guardada(&c), EstadoDaSenha::Guardada);

    s.apagar_senha(&c).unwrap();
    assert!(cofre.ler(CNPJ).unwrap().is_none());
    assert_eq!(s.senha_guardada(&c), EstadoDaSenha::NaoGuardada);
    // apagar de novo nao e' erro
    s.apagar_senha(&c).unwrap();
}

#[test]
fn cofre_desligado_recusa_guardar_e_diz_que_a_senha_nao_sera_guardada() {
    let pasta = PastaTemporaria::nova("desligado");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let s = Servicos::com(
        None,
        Arc::new(|_| None),
        Arc::new(rustnf_app::cofre::CofreDesligado),
        true,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    );
    assert!(s.cofre_desligado());
    let c = config_com_certificado(&pfx);
    let erro = s
        .guardar_senha(&c, &Segredo::novo(SENHA.into()))
        .unwrap_err();
    assert_eq!(erro, ErroTela::Cofre(ErroCofre::Desligado));
    assert!(erro.texto().contains("não será guardada"));
    // com a senha digitada o teste do certificado funciona sem cofre
    assert!(s
        .testar_certificado(&c, Some(&Segredo::novo(SENHA.into())))
        .is_ok());
    // sem senha digitada e sem cofre: pede a senha
    assert_eq!(
        s.testar_certificado(&c, None).unwrap_err(),
        ErroTela::SemSenha
    );
    assert_eq!(s.senha_guardada(&c), EstadoDaSenha::SemCofre);
    assert_eq!(
        s.estado_do_certificado(&c),
        EstadoCertificado::SenhaNaoGuardada
    );
}

#[test]
fn guardar_precisa_de_chave_e_de_senha() {
    let pasta = PastaTemporaria::nova("chave");
    let (s, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    let erro = s
        .guardar_senha(&Config::default(), &Segredo::novo(SENHA.into()))
        .unwrap_err();
    assert_eq!(erro, ErroTela::SemChaveDoCofre);
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let c = config_com_certificado(&pfx);
    assert_eq!(
        s.guardar_senha(&c, &Segredo::novo(String::new()))
            .unwrap_err(),
        ErroTela::SemSenha
    );
}

#[test]
fn o_estado_do_rodape_percorre_todos_os_casos() {
    let pasta = PastaTemporaria::nova("estado");
    let (s, cofre) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    // sem certificado
    assert_eq!(
        s.estado_do_certificado(&Config::default()),
        EstadoCertificado::SemCertificado
    );
    // arquivo que nao existe
    let mut c = Config::default();
    c.emitente.cnpj = CNPJ.into();
    c.sefin.pfx = pasta
        .caminho()
        .join("falta.pfx")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        s.estado_do_certificado(&c),
        EstadoCertificado::ArquivoNaoEncontrado
    );
    // existe, mas sem senha no cofre
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let c = config_com_certificado(&pfx);
    assert_eq!(
        s.estado_do_certificado(&c),
        EstadoCertificado::SenhaNaoGuardada
    );
    // senha errada no cofre
    cofre
        .guardar(CNPJ, &Segredo::novo("errada".into()))
        .unwrap();
    assert_eq!(
        s.estado_do_certificado(&c),
        EstadoCertificado::SenhaNaoConfere
    );
    // senha certa: valido
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    match s.estado_do_certificado(&c) {
        EstadoCertificado::Valido { dias, .. } => assert!((363..=365).contains(&dias)),
        outro => panic!("esperava Valido, veio {outro:?}"),
    }
    // vence em breve
    let curto = pasta.certificado("b.pfx", CNPJ, SENHA, 12);
    let c = config_com_certificado(&curto);
    assert!(matches!(
        s.estado_do_certificado(&c),
        EstadoCertificado::VenceEmBreve { .. }
    ));
    // vencido, com o relogio adiantado
    let cofre2: Arc<dyn Cofre> = cofre.clone();
    let adiante = Servicos::com(
        None,
        Arc::new(|_| None),
        cofre2,
        false,
        Arc::new(ConexaoReal),
        Arc::new(|| Utc::now() + Dias::days(400)),
    );
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    assert!(matches!(
        adiante.estado_do_certificado(&config_com_certificado(&pfx)),
        EstadoCertificado::Vencido { .. }
    ));
    // arquivo que nao e' certificado
    let lixo = pasta.caminho().join("lixo.pfx");
    std::fs::write(&lixo, b"isto nao e' um certificado").unwrap();
    assert_eq!(
        s.estado_do_certificado(&config_com_certificado(&lixo)),
        EstadoCertificado::Ilegivel
    );
}

#[test]
fn testar_certificado_mostra_titular_documento_e_validade_sem_caminho_nem_senha() {
    let pasta = PastaTemporaria::nova("testar");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let (s, cofre) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    let c = config_com_certificado(&pfx);
    // sem senha digitada nem no cofre
    let erro = s.testar_certificado(&c, None).unwrap_err();
    assert_eq!(erro, ErroTela::SemSenha);
    // com a senha digitada
    let info = s
        .testar_certificado(&c, Some(&Segredo::novo(SENHA.into())))
        .unwrap();
    assert!(info.apto);
    assert!(info.titular.contains("EMPRESA DE TESTE"));
    assert_eq!(info.documento, "11.222.333/0001-81");
    assert_eq!(info.validade.len(), 10);
    let tudo = format!("{info:?}");
    assert!(!tudo.contains(SENHA));
    assert!(!tudo.contains("a.pfx"));
    // com a senha do cofre
    cofre.guardar(CNPJ, &Segredo::novo(SENHA.into())).unwrap();
    assert!(s.testar_certificado(&c, None).unwrap().apto);
    // senha digitada errada
    let erro = s
        .testar_certificado(&c, Some(&Segredo::novo("x".into())))
        .unwrap_err();
    assert_eq!(erro, ErroTela::SenhaIncorreta);
    // arquivo ausente
    let mut ausente = c.clone();
    ausente.sefin.pfx = pasta
        .caminho()
        .join("falta.pfx")
        .to_string_lossy()
        .into_owned();
    let erro = s
        .testar_certificado(&ausente, Some(&Segredo::novo(SENHA.into())))
        .unwrap_err();
    assert_eq!(erro.campo(), Some(Campo::Pfx));
    assert!(erro.texto().contains("não encontrado") || erro.texto().contains("nao encontrado"));
    assert!(!erro.texto().contains("falta.pfx"));
    // sem certificado escolhido
    assert_eq!(
        s.testar_certificado(&Config::default(), None).unwrap_err(),
        ErroTela::SemCertificado
    );
}

#[test]
fn testar_conexao_so_fala_com_o_transporte_dado_e_diz_ok_para_resposta_de_negocio() {
    let pasta = PastaTemporaria::nova("conexao");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let (conexao, gravador) = conexao_de_teste(Ok((
        404,
        br#"{"tipoAmbiente":2,"versaoAplicativo":"SefinNacional_1.8.0","erro":{"codigo":"E2401","descricao":"Chave de acesso nao encontrada."}}"#.to_vec(),
    )));
    let (s, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), conexao);
    let mut c = config_com_certificado(&pfx);
    c.sefin.ambiente = "producao".into();
    let preparo = s
        .preparar_conexao(&c, Some(&Segredo::novo(SENHA.into())))
        .unwrap();
    assert_eq!(preparo.ambiente, 1);
    assert_eq!(preparo.algoritmo, Algoritmo::Sha256);
    assert_eq!(preparo.tempo_limite, Duration::from_secs(60));
    let (ok, texto) = rodar(s.conexao().testar(preparo));
    assert!(ok, "{texto}");
    assert!(texto.contains("Conexao com o SEFIN ok"), "{texto}");
    let pedidos = gravador.pedidos.lock().unwrap().clone();
    assert_eq!(pedidos.len(), 1, "{pedidos:?}");
    assert!(pedidos[0].starts_with("GET https://sefin.nfse.gov.br/sefinnacional/nfse/"));
    assert!(!texto.contains(SENHA));
}

#[test]
fn testar_conexao_acusa_recusa_do_certificado_e_falta_de_rede() {
    let pasta = PastaTemporaria::nova("conexao-ruim");
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let c = config_com_certificado(&pfx);
    let senha = Segredo::novo(SENHA.into());
    for (resposta, esperado) in [
        (Ok((401, b"{}".to_vec())), "recusou o certificado"),
        (Ok((502, b"<html>".to_vec())), "Resposta inesperada"),
        (Err(FalhaRede::Rede("sem rota".into())), "Sem conexao"),
    ] {
        let (conexao, _) = conexao_de_teste(resposta);
        let (s, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), conexao);
        let preparo = s.preparar_conexao(&c, Some(&senha)).unwrap();
        let (ok, texto) = rodar(s.conexao().testar(preparo));
        assert!(!ok);
        assert!(texto.contains(esperado), "{texto}");
    }
}

#[test]
fn preparar_conexao_sem_certificado_ou_com_senha_errada_nao_chega_a_rede() {
    let pasta = PastaTemporaria::nova("preparo");
    let (conexao, gravador) = conexao_de_teste(Ok((200, b"{}".to_vec())));
    let (s, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), conexao);
    assert!(matches!(
        s.preparar_conexao(&Config::default(), None),
        Err(ErroTela::SemCertificado)
    ));
    let pfx = pasta.certificado("a.pfx", CNPJ, SENHA, 365);
    let c = config_com_certificado(&pfx);
    assert!(matches!(
        s.preparar_conexao(&c, Some(&Segredo::novo("errada".into()))),
        Err(ErroTela::SenhaIncorreta)
    ));
    assert!(gravador.pedidos.lock().unwrap().is_empty());
}

#[test]
fn pasta_de_notas_e_criada_ou_recusada() {
    let pasta = PastaTemporaria::nova("notas");
    let (s, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    let nova = pasta.caminho().join("a").join("b");
    s.conferir_pasta(&nova.to_string_lossy()).unwrap();
    assert!(nova.is_dir());
    // um arquivo no lugar da pasta
    let arquivo = pasta.caminho().join("arquivo.txt");
    std::fs::write(&arquivo, b"x").unwrap();
    let erro = s.conferir_pasta(&arquivo.to_string_lossy()).unwrap_err();
    assert_eq!(erro, ErroTela::Pasta);
    assert_eq!(erro.campo(), Some(Campo::NotasPasta));
    assert!(s.conferir_pasta("").is_err());
}

/// Cofre que nao abre: toda operacao falha.
struct CofreFora;

impl Cofre for CofreFora {
    fn guardar(&self, _chave: &str, _segredo: &Segredo) -> Result<(), ErroCofre> {
        Err(ErroCofre::Indisponivel)
    }

    fn ler(&self, _chave: &str) -> Result<Option<Segredo>, ErroCofre> {
        Err(ErroCofre::Indisponivel)
    }

    fn apagar(&self, _chave: &str) -> Result<(), ErroCofre> {
        Err(ErroCofre::Indisponivel)
    }
}

/// A frase do cofre que nao responde serve a guardar e a apagar: ao apagar, "a senha nao sera guardada" faria a pessoa
/// crer que ela saiu do cofre.
#[test]
fn apagar_com_o_cofre_fora_nao_diz_que_a_senha_deixou_de_ser_guardada() {
    let s = Servicos::com(
        None,
        Arc::new(|_| None),
        Arc::new(CofreFora),
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    );
    let pasta = PastaTemporaria::nova("cofre-fora");
    let c = config_com_certificado(&pasta.certificado("a.pfx", CNPJ, SENHA, 365));
    // o rodape e o "Testar certificado" dizem o mesmo que o campo: o cofre nao respondeu, e nao "senha nao guardada"
    assert_eq!(s.estado_do_certificado(&c), EstadoCertificado::CofreFora);
    assert_eq!(
        s.testar_certificado(&c, None).unwrap_err(),
        ErroTela::Cofre(ErroCofre::Indisponivel)
    );
    // com a senha digitada, o cofre nao faz falta
    assert!(s
        .testar_certificado(&c, Some(&Segredo::novo(SENHA.into())))
        .is_ok());
    let texto = s.apagar_senha(&c).unwrap_err().texto();
    assert!(!texto.contains("não será guardada"), "{texto}");
    assert!(texto.contains("nem apagado"), "{texto}");
    // e o estado diz que o cofre nao respondeu; sem CNPJ e sem certificado, a culpa nao e' dele
    assert_eq!(s.senha_guardada(&c), EstadoDaSenha::CofreFora);
    assert_eq!(
        s.senha_guardada(&Config::default()),
        EstadoDaSenha::SemIdentificacao
    );
    let mut ruim = Config::default();
    ruim.emitente.cnpj = "1122\n2333000181".into();
    let (com_cofre, _) = servicos_de_teste(&pasta.caminho().join("c.toml"), Arc::new(ConexaoReal));
    assert_eq!(
        com_cofre.senha_guardada(&ruim),
        EstadoDaSenha::SemIdentificacao
    );
    assert!(!EstadoDaSenha::SemIdentificacao
        .texto()
        .contains("não respondeu"));
}

#[test]
fn nenhuma_mensagem_de_erro_leva_senha_nem_caminho() {
    let erros = [
        ErroTela::Configuracao("x".into()),
        ErroTela::SemLocalDeConfiguracao,
        ErroTela::Gravacao,
        ErroTela::SemCertificado,
        ErroTela::SemSenha,
        ErroTela::SenhaIncorreta,
        ErroTela::SemChaveDoCofre,
        ErroTela::Pasta,
        ErroTela::Cofre(ErroCofre::Indisponivel),
        ErroTela::Cofre(ErroCofre::Desligado),
        ErroTela::Cofre(ErroCofre::NaoSuportado),
        ErroTela::Cofre(ErroCofre::ChaveInvalida),
    ];
    for e in erros {
        let t = e.texto();
        assert!(!t.contains(":\\") && !t.contains(".pfx"), "{t}");
        assert!(!t.is_empty());
    }
}

/// B2 (erros-basicos 15/12): a pasta configurada que nao abre e' "falhou" (a tela avisa que a nota nao foi marcada); sem
/// pasta configurada nao ha o que marcar.
#[test]
fn abrir_pasta_distingue_sem_pasta_de_pasta_que_nao_abre() {
    let pasta = PastaTemporaria::nova("abrir-pasta");
    let mut config = Config::default();
    let (n, falhou) = notas::abrir_pasta(&config);
    assert!(n.is_none() && !falhou);
    // um ARQUIVO onde devia estar a pasta: nao abre
    let arquivo = pasta.caminho().join("arquivo.txt");
    std::fs::write(&arquivo, b"x").unwrap();
    config.notas.pasta = arquivo.to_string_lossy().into_owned();
    let (n, falhou) = notas::abrir_pasta(&config);
    assert!(n.is_none() && falhou);
    config.notas.pasta = pasta.caminho().join("notas").to_string_lossy().into_owned();
    let (n, falhou) = notas::abrir_pasta(&config);
    assert!(n.is_some() && !falhou);
}

type Inicios = Arc<Mutex<Vec<Option<chrono::NaiveDate>>>>;

/// Quem anota o inicio da cobranca pedido, sem mexer no processo (outros testes montam notas de 2027 em paralelo).
fn calendario_anotado() -> (crate::servicos::Calendario, Inicios) {
    let inicios: Inicios = Arc::default();
    let anota = Arc::clone(&inicios);
    let cal: crate::servicos::Calendario = Arc::new(move |d| {
        anota.lock().unwrap().push(d);
        Ok(())
    });
    (cal, inicios)
}

fn dia(texto: &str) -> Option<chrono::NaiveDate> {
    Some(texto.parse().unwrap())
}

#[test]
fn o_inicio_da_cobranca_do_arquivo_vale_ao_carregar_e_o_gravado_vale_ja() {
    let pasta = PastaTemporaria::nova("carga-reforma");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-01\"\n").unwrap();
    let (cal, inicios) = calendario_anotado();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let s = s.com_calendario(cal);
    let carga = s.carregar().unwrap();
    assert_eq!(carga.config.reforma.inicio_cobranca, "2027-03-01");
    // a tela grava a configuracao inteira: a secao que ela nao mostra fica
    let mut c = carga.config;
    c.emitente.nome = "EMPRESA".into();
    s.salvar(&c).unwrap();
    assert_eq!(
        Config::ler(&arquivo).unwrap().reforma.inicio_cobranca,
        "2027-03-01"
    );
    // sem valor, volta ao da biblioteca, no arquivo e no processo
    c.reforma.inicio_cobranca = String::new();
    s.salvar(&c).unwrap();
    assert!(!std::fs::read_to_string(&arquivo)
        .unwrap()
        .contains("[reforma]"));
    assert_eq!(
        *inicios.lock().unwrap(),
        vec![dia("2027-03-01"), dia("2027-03-01"), None]
    );
}

#[test]
fn a_variavel_do_inicio_vence_o_arquivo_e_nao_vai_para_ele() {
    let pasta = PastaTemporaria::nova("carga-reforma-env");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-01\"\n").unwrap();
    let (cal, inicios) = calendario_anotado();
    let env: LerAmbiente =
        Arc::new(|nome| (nome == "RUSTNF_INICIO_COBRANCA").then(|| OsString::from("2027-02-01")));
    let s = Servicos::com(
        Some(arquivo.clone()),
        env,
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    )
    .com_calendario(cal);
    let carga = s.carregar().unwrap();
    assert_eq!(carga.config.reforma.inicio_cobranca, "2027-03-01");
    assert_eq!(carga.variaveis, vec!["RUSTNF_INICIO_COBRANCA"]);
    s.salvar(&carga.config).unwrap();
    assert_eq!(
        Config::ler(&arquivo).unwrap().reforma.inicio_cobranca,
        "2027-03-01"
    );
    assert_eq!(
        *inicios.lock().unwrap(),
        vec![dia("2027-02-01"), dia("2027-02-01")]
    );
}

#[test]
fn inicio_da_cobranca_que_nao_serve_impede_a_carga_e_outro_valor_ruim_nao() {
    let pasta = PastaTemporaria::nova("carga-reforma-ruim");
    let arquivo = pasta.caminho().join("rustnf.toml");
    let (cal, inicios) = calendario_anotado();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let s = s.com_calendario(cal);
    // no arquivo: a tela nao tem o campo para mostrar o erro
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-02\"\n").unwrap();
    let erro = s.carregar().unwrap_err();
    assert!(
        matches!(erro, ErroTela::Configuracao(ref t) if t.contains("[reforma] inicio_cobranca")),
        "{erro:?}"
    );
    // junto de outro valor ruim (o primeiro erro da conferencia e' o do outro)
    std::fs::write(
        &arquivo,
        "[emitente]\nmunicipio = \"12\"\n[reforma]\ninicio_cobranca = \"2028-01-01\"\n",
    )
    .unwrap();
    assert!(matches!(s.carregar(), Err(ErroTela::Configuracao(_))));
    assert!(inicios.lock().unwrap().is_empty());
    // outro valor ruim com o inicio bom: abre (a tela mostra o erro no campo) e o inicio vale
    std::fs::write(
        &arquivo,
        "[emitente]\nmunicipio = \"12\"\n[reforma]\ninicio_cobranca = \"2027-03-01\"\n",
    )
    .unwrap();
    assert_eq!(s.carregar().unwrap().config.emitente.municipio, "12");
    assert_eq!(*inicios.lock().unwrap(), vec![dia("2027-03-01")]);
}

#[test]
fn variavel_do_inicio_que_nao_serve_impede_a_carga() {
    let pasta = PastaTemporaria::nova("carga-reforma-env-ruim");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-01\"\n").unwrap();
    let (cal, inicios) = calendario_anotado();
    let env: LerAmbiente =
        Arc::new(|nome| (nome == "RUSTNF_INICIO_COBRANCA").then(|| OsString::from("2027-02-02")));
    let s = Servicos::com(
        Some(arquivo),
        env,
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    )
    .com_calendario(cal);
    assert!(matches!(s.carregar(), Err(ErroTela::Configuracao(_))));
    assert!(inicios.lock().unwrap().is_empty());
}

/// Revisao cega f8c30f1 (achados 1 e 2): outra variavel ruim (a tela segue com o arquivo) nao tira a do inicio.
#[test]
fn outra_variavel_ruim_nao_tira_a_do_inicio_da_cobranca() {
    let pasta = PastaTemporaria::nova("carga-reforma-env-outra");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-01\"\n").unwrap();
    let (cal, inicios) = calendario_anotado();
    let env: LerAmbiente = Arc::new(|nome| match nome {
        "RUSTNF_INICIO_COBRANCA" => Some(OsString::from("2027-02-01")),
        "RUSTNF_PORTA" => Some(OsString::from("abc")),
        _ => None,
    });
    let s = Servicos::com(
        Some(arquivo),
        env,
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    )
    .com_calendario(cal);
    let carga = s.carregar().unwrap();
    // a porta ruim faz a tela seguir com o arquivo (sem variaveis aplicadas)...
    assert!(carga.variaveis.is_empty());
    s.salvar(&carga.config).unwrap();
    // ...mas o inicio da variavel vale ao carregar e ao salvar
    assert_eq!(
        *inicios.lock().unwrap(),
        vec![dia("2027-02-01"), dia("2027-02-01")]
    );
}

/// Revisao cega f8c30f1 (achado 3): o inicio que nao serve e' recusado ANTES de gravar.
#[test]
fn salvar_com_o_inicio_que_nao_serve_nao_grava() {
    let pasta = PastaTemporaria::nova("carga-reforma-salvar-ruim");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[servidor]\nporta = 9001\n").unwrap();
    let (cal, inicios) = calendario_anotado();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let s = s.com_calendario(cal);
    let mut c = s.carregar().unwrap().config;
    c.reforma.inicio_cobranca = "2027-03-02".into();
    let erro = s.salvar(&c).unwrap_err();
    assert!(
        matches!(erro, ErroTela::Valor(ref t) if t.contains("[reforma] inicio_cobranca")),
        "{erro:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&arquivo).unwrap(),
        "[servidor]\nporta = 9001\n"
    );
    // a variavel ruim tambem: com o arquivo bom, nada e' gravado
    let env: LerAmbiente =
        Arc::new(|nome| (nome == "RUSTNF_INICIO_COBRANCA").then(|| OsString::from("2028-01-01")));
    let (cal2, inicios2) = calendario_anotado();
    let s2 = Servicos::com(
        Some(arquivo.clone()),
        env,
        Arc::new(CofreEmMemoria::novo()),
        false,
        Arc::new(ConexaoReal),
        Arc::new(Utc::now),
    )
    .com_calendario(cal2);
    c.reforma.inicio_cobranca = "2027-03-01".into();
    assert!(matches!(s2.salvar(&c), Err(ErroTela::Valor(_))));
    assert!(!std::fs::read_to_string(&arquivo)
        .unwrap()
        .contains("[reforma]"));
    // so' a carga do comeco anotou (sem valor)
    assert_eq!(*inicios.lock().unwrap(), vec![None]);
    assert!(inicios2.lock().unwrap().is_empty());
}

/// Revisao cega 070e190: se o inicio nao puder valer depois de gravar, a tela diz que o arquivo FOI gravado.
#[test]
fn falha_ao_aplicar_o_inicio_depois_de_gravar_diz_que_gravou() {
    let pasta = PastaTemporaria::nova("carga-reforma-falha-apos");
    let arquivo = pasta.caminho().join("rustnf.toml");
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let s = s.com_calendario(Arc::new(|_| {
        Err(rustnf::reforma::ErroReforma::novo(
            "trava ocupada",
            "inicio_cobranca",
        ))
    }));
    let mut c = Config::default();
    c.reforma.inicio_cobranca = "2027-03-01".into();
    let erro = s.salvar(&c).unwrap_err();
    assert!(
        matches!(erro, ErroTela::Configuracao(ref t) if t.contains("foi gravada")),
        "{erro:?}"
    );
    assert_eq!(
        Config::ler(&arquivo).unwrap().reforma.inicio_cobranca,
        "2027-03-01"
    );
}

/// Revisao cega 7babb06 (2a opiniao): carregar e salvar aplicam o inicio sob a mesma trava (`lido`), e uma carga que
/// leu o arquivo antes de uma gravacao nao aplica o inicio velho por cima do novo.
#[test]
fn carregar_e_salvar_aplicam_o_inicio_sob_a_mesma_trava() {
    let pasta = PastaTemporaria::nova("carga-reforma-trava");
    let arquivo = pasta.caminho().join("rustnf.toml");
    std::fs::write(&arquivo, "[reforma]\ninicio_cobranca = \"2027-03-01\"\n").unwrap();
    let (s, _) = servicos_de_teste(&arquivo, Arc::new(ConexaoReal));
    let trava = Arc::clone(&s.lido);
    let tomada: Arc<Mutex<Vec<bool>>> = Arc::default();
    let anota = Arc::clone(&tomada);
    let s = s.com_calendario(Arc::new(move |_| {
        anota.lock().unwrap().push(trava.try_lock().is_err());
        Ok(())
    }));
    let mut c = s.carregar().unwrap().config;
    c.reforma.inicio_cobranca = "2027-02-01".into();
    s.salvar(&c).unwrap();
    assert_eq!(*tomada.lock().unwrap(), vec![true, true]);
}
