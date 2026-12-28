// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf serve`: monta o estado, escuta e para limpo no Ctrl+C ou no SIGTERM.

use std::future::Future;
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use rustnf_app::certificado::Enderecos;
use rustnf_app::cofre::Cofre;
use rustnf_app::config::Efetiva;
use rustnf_app::limites::Limites;
use rustnf_app::notas::EmTeste;
use tokio::net::TcpListener;

use std::sync::Arc;

use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::Api;
use rustnf_app::stripe::cofre::{self as stripe_cofre, Qual};

use super::{configuracao, emissores, resolver, Ambiente, ArgSenha, ArgServe, Assinatura};
use crate::acesso::Tokens;
use crate::erro::Erro;
use crate::http::{
    roteador, roteador_dos_emissores, Config, Estado, FimDasRequisicoes, PonteStripe, ServidorNfce,
    ServidorNfe, Token,
};

/// Ajustes do servidor: opcao > variavel > arquivo > padrao.
pub(super) fn ajustes(args: &ArgServe, e: &Efetiva) -> Config {
    let s = &e.config.servidor;
    Config {
        limite_corpo: args.limite_corpo.unwrap_or(s.limite_corpo),
        tempo_limite: Duration::from_secs(args.tempo_limite.unwrap_or(s.tempo_limite_s)),
        origens_permitidas: if args.origem_permitida.is_empty() {
            s.origens_permitidas.clone()
        } else {
            args.origem_permitida.clone()
        },
        folga_relogio: args
            .emissao
            .folga_relogio
            .unwrap_or(e.config.sefin.folga_relogio_s),
    }
}

/// O estado sem emissao: so' as ferramentas e rotas livres. E' o mesmo para o servidor HTTP e para o `rustnf mcp`.
pub(super) fn estado_sem_emissao(config: Config, e: &Efetiva) -> Result<Estado, Erro> {
    let nfe = ServidorNfe::sem_emissao(
        e.config.clone(),
        super::nfe::notas_da(e)?,
        "o servidor nao foi iniciado com --permitir-emissao",
    );
    let nfce = ServidorNfce::sem_emissao(
        &e.config,
        super::nfce::pasta_se_ha(&e.config)?,
        "o servidor nao foi iniciado com --permitir-emissao",
    );
    Ok(Estado::somente_leitura(config)
        .com_aliquotas(e.config.publicadas())
        .com_nfe(nfe)
        .com_nfce(nfce))
}

fn estado(args: &ArgServe, e: &Efetiva, cofre: &dyn Cofre) -> Result<Estado, Erro> {
    if args.token_admin_env.is_some() {
        return Err(Erro::Uso(
            "--token-admin-env so' vale com --emissores".into(),
        ));
    }
    let config = ajustes(args, e);
    if !args.emissao.permitir_emissao {
        if args.emissao.pfx.is_some()
            || args.token_env.is_some()
            || args.token_preparar_env.is_some()
            || args.token_leitura_env.is_some()
            || args.stripe_segredo_env.is_some()
            || args.stripe_chave_env.is_some()
        {
            return Err(Erro::Uso(
                "--pfx, os tokens (--token-env, --token-preparar-env, --token-leitura-env) e o Stripe (--stripe-segredo-env, --stripe-chave-env) so' valem com --permitir-emissao"
                    .into(),
            ));
        }
        return estado_sem_emissao(config, e);
    }
    let Some(variavel) = &args.token_env else {
        return Err(Erro::Uso(
            "--permitir-emissao exige --token-env (e certificado e ambiente: --pfx e --ambiente, ou o arquivo de configuracao)"
                .into(),
        ));
    };
    let tokens = tokens_do_servidor(args, variavel, e)?;
    let ponte = ponte_stripe(args, e, cofre, &|v| std::env::var(v).ok())?;
    let estado = estado_com_emissao(
        e,
        cofre,
        config,
        &Certificado {
            pfx: args.emissao.pfx.as_deref(),
            senha: &args.emissao.senha,
            ambiente: args.emissao.ambiente,
            assinatura: args.emissao.assinatura,
            stdin_ocupado: false,
        },
        Some(tokens),
    )?;
    Ok(match ponte {
        Some(p) => estado.com_stripe(p),
        None => estado,
    })
}

/// A ponte do Stripe: `[stripe]` com `modo` e os dois segredos, cada um da variavel de ambiente da sua opcao ou, sem
/// ela, do cofre do sistema (nunca do arquivo). Sem um dos dois o servidor nao sobe; o webhook precisa da pasta de notas
/// (pedidos aguardando e pendencias).
fn ponte_stripe(
    args: &ArgServe,
    e: &Efetiva,
    cofre: &dyn Cofre,
    ler_env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<PonteStripe>, Erro> {
    let Some(modo) = e.config.stripe.modo() else {
        if args.stripe_segredo_env.is_some() || args.stripe_chave_env.is_some() {
            return Err(Erro::Uso(
                "--stripe-segredo-env e --stripe-chave-env precisam de [stripe] modo = \"aguardar\" (ou \"emitir\") no arquivo de configuracao"
                    .into(),
            ));
        }
        return Ok(None);
    };
    if configuracao::notas_da(e)?.is_none() {
        return Err(Erro::Uso(
            "o Stripe precisa da pasta de notas para os pedidos aguardando e as vendas pendentes: configure [notas].pasta"
                .into(),
        ));
    }
    let segredo = segredo_da_ponte(
        args.stripe_segredo_env.as_deref(),
        Qual::Webhook,
        e,
        cofre,
        ler_env,
    )?;
    let chave = segredo_da_ponte(
        args.stripe_chave_env.as_deref(),
        Qual::Chave,
        e,
        cofre,
        ler_env,
    )?;
    let producao = resolver::ambiente(e, args.emissao.ambiente)? == Ambiente::Producao;
    let regras = e.config.stripe.regras(producao);
    eprintln!(
        "rustnf: Stripe ligado em POST /webhooks/stripe (modo {}, NFS-e em {})",
        e.config.stripe.modo.trim(),
        if producao {
            "producao"
        } else {
            "producao restrita"
        }
    );
    if let Some(aviso) = stripe_cofre::aviso_do_modo(stripe_cofre::modo_da_chave(&chave), producao)
    {
        eprintln!("rustnf: AVISO: {aviso}");
    }
    Ok(Some(PonteStripe {
        segredo,
        sessoes: Arc::new(Api::nova(chave, e.config.stripe.versao())),
        regras,
        modo,
    }))
}

/// Um segredo da ponte: da variavel de ambiente da opcao, se dada (sem os espacos das pontas), ou do cofre do
/// sistema. O valor e' conferido nos dois caminhos: a chave secreta inteira (`sk_...`) e' recusada, porque a ponte so'
/// le e a chave restrita limita o estrago se ela vazar.
fn segredo_da_ponte(
    variavel: Option<&str>,
    qual: Qual,
    e: &Efetiva,
    cofre: &dyn Cofre,
    ler_env: &dyn Fn(&str) -> Option<String>,
) -> Result<Segredo, Erro> {
    let Some(variavel) = variavel else {
        return match stripe_cofre::ler(cofre, &e.config, qual)? {
            Some(s) => Ok(s),
            None => Err(Erro::Uso(format!(
                "[stripe] esta ligado e falta {}: guarde-o com `rustnf stripe guardar {}` (ou no programa para Windows: Configuracoes, Stripe) ou passe {} <VARIAVEL>",
                qual.nome(),
                nome_na_linha(qual),
                qual.opcao()
            ))),
        };
    };
    let valor = ler_env(variavel).ok_or_else(|| {
        Erro::Uso(format!(
            "sem {}: a variavel {variavel} nao esta definida",
            qual.nome()
        ))
    })?;
    // a conferencia recusa o vazio (e o so' de espacos) dizendo a variavel
    let s = Segredo::novo(valor.trim().to_string());
    stripe_cofre::conferir(qual, &s)
        .map_err(|erro| Erro::Uso(format!("a variavel {variavel}: {erro}")))?;
    Ok(s)
}

/// O nome do segredo na linha de comando (`rustnf stripe guardar webhook`).
pub(super) fn nome_na_linha(qual: Qual) -> &'static str {
    match qual {
        Qual::Webhook => "webhook",
        Qual::Chave => "chave",
    }
}

/// Os tres tokens: o de emitir (obrigatorio) e, se pedidos, o de preparar e o de leitura. Sem segredo no arquivo: o
/// valor sai de variavel de ambiente. Valor ausente, curto ou repetido entre perfis: o servidor nao sobe.
fn tokens_do_servidor(args: &ArgServe, emitir: &str, e: &Efetiva) -> Result<Tokens, Erro> {
    let ler = |variavel: &str| -> Result<Token, Erro> {
        match std::env::var(variavel) {
            Ok(t) if !t.is_empty() => Token::novo(t),
            _ => Err(Erro::Uso(format!(
                "sem token configurado: a variavel {variavel} nao esta definida ou esta vazia"
            ))),
        }
    };
    let preparar = args.token_preparar_env.as_deref().map(ler).transpose()?;
    let leitura = args.token_leitura_env.as_deref().map(ler).transpose()?;
    if preparar.is_some() {
        exigir_pasta_para_preparar(e)?;
    }
    Tokens::com(ler(emitir)?, preparar, leitura)
}

/// O perfil `preparar` guarda os pedidos aguardando na pasta de notas: sem ela, nao sobe.
pub(super) fn exigir_pasta_para_preparar(e: &Efetiva) -> Result<(), Erro> {
    if configuracao::notas_da(e)?.is_none() {
        return Err(Erro::Uso(
            "preparar precisa da pasta de notas para guardar os pedidos: configure [notas].pasta"
                .into(),
        ));
    }
    Ok(())
}

/// O certificado e o ambiente que a emissao usa, como vieram das opcoes.
pub(super) struct Certificado<'a> {
    pub(super) pfx: Option<&'a str>,
    pub(super) senha: &'a ArgSenha,
    pub(super) ambiente: Option<Ambiente>,
    pub(super) assinatura: Option<Assinatura>,
    /// O stdin pertence ao protocolo (`rustnf mcp`): a senha nao pode vir dele.
    pub(super) stdin_ocupado: bool,
}

/// O servidor com emissao: certificado, NF-e, NFC-e, pasta de notas, limites. E' o MESMO estado que atende a rede e
/// que a confirmacao pela linha de comando usa, para o pedido aguardando sair pelo mesmo caminho da emissao direta.
pub(super) fn estado_com_emissao(
    e: &Efetiva,
    cofre: &dyn Cofre,
    config: Config,
    cert: &Certificado<'_>,
    tokens: Option<Tokens>,
) -> Result<Estado, Erro> {
    let pfx = resolver::pfx(e, cert.pfx)?;
    let ambiente = resolver::ambiente(e, cert.ambiente)?;
    let senha = resolver::senha(e, cofre, cert.senha, &pfx, cert.stdin_ocupado)?;
    let emissor = super::certificado::emissor(
        &pfx,
        &senha,
        ambiente,
        resolver::assinatura(e, cert.assinatura),
        resolver::tempo_sefin(e),
        &e.config.sefin.leiaute,
        e.config.sefin.folga_relogio_s,
        &Enderecos::da_config(&e.config.sefin)?,
        &e.config.notas.pasta,
    )?;
    // a NF-e usa o mesmo certificado e a `[nfe]` do mesmo arquivo de configuracao que a linha de comando le; o ambiente
    // dela e' o de `[nfe].ambiente`, que nao muda com o `--ambiente` da NFS-e
    let certificado = super::certificado::abrir(&pfx, &senha)?;
    let para_mostrar = certificado.clone();
    avisar_do_certificado(e, &certificado);
    let nfce = nfce_do_servidor(e, cofre, certificado.clone())?;
    let nfe = ServidorNfe::real(e.config.clone(), super::nfe::notas_da(e)?, certificado)?;
    if nfe.pronta() {
        eprintln!(
            "rustnf: NF-e pronta (uf {}, ambiente {})",
            e.config.nfe.uf, e.config.nfe.ambiente
        );
    } else {
        eprintln!("rustnf: NF-e sem emissao: informe [nfe].uf no arquivo de configuracao");
    }
    // o mesmo arquivo de configuracao da linha de comando: emitente, pasta de notas, aliquotas e limites
    let notas = configuracao::notas_da(e)?;
    let limites = Limites::da_config(&e.config.limites)?;
    if limites.ativo() && notas.is_none() {
        return Err(Erro::Uso(
            "[limites] precisa da pasta de notas para contar o que ja saiu no dia: configure [notas].pasta"
                .into(),
        ));
    }
    // sem tokens (o stdio nao tem Bearer) o do emitir e' um valor sorteado que ninguem recebe
    let estado = Estado::com_emissao(config, emissor, Token::sorteado()?);
    let estado = match tokens {
        Some(t) => estado.com_tokens(t),
        None => estado,
    };
    // o ambiente da NFS-e pode vir do `--ambiente`; o da NF-e e o da NFC-e so' do arquivo
    let em_teste = EmTeste {
        nfse: ambiente != Ambiente::Producao,
        ..EmTeste::da_config(&e.config)
    };
    Ok(estado
        .com_certificado(para_mostrar)
        .com_em_teste(em_teste)
        .com_nfce(nfce)
        .com_aliquotas(e.config.publicadas())
        .com_emitente(e.config.emitente.clone())
        .com_notas(notas)
        .com_nfe(nfe)
        .com_agente(limites, e.config.agente.validade_horas))
}

/// Certificado vencido ou de outro documento: o servidor sobe (a pasta de notas segue util) e diz agora, e nao na 1a nota
/// recusada.
fn avisar_do_certificado(e: &Efetiva, certificado: &rustnf::assinatura::cert_a1::Certificado) {
    let documento = [&e.config.emitente.cnpj, &e.config.emitente.cpf]
        .into_iter()
        .find(|d| !d.is_empty());
    let resumo = certificado.resumo_de_agora(documento.map(String::as_str));
    if !resumo.ok {
        eprintln!("rustnf: AVISO: {}", resumo.frase);
    }
    for aviso in resumo.avisos {
        eprintln!("rustnf: AVISO: {aviso}");
    }
}

/// A NFC-e do servidor: a `[nfce]` do mesmo arquivo de configuracao que a linha de comando le, o mesmo certificado, a pasta
/// `nfce/` e o QR Code. O CSC (so' o QR Code versao 2 o usa) e' lido do cofre UMA vez, aqui, e nao sai mais do processo. Sem
/// `[nfce]` utilizavel (falta o `[nfe]` compartilhado, ou o QR Code versao 2 sem CSC guardado) a NFC-e fica sem emissao e diz
/// o que fazer; a NF-e e a NFS-e nao sao afetadas.
fn nfce_do_servidor(
    e: &Efetiva,
    cofre: &dyn Cofre,
    certificado: rustnf::assinatura::cert_a1::Certificado,
) -> Result<ServidorNfce, Erro> {
    let notas = super::nfce::pasta_se_ha(&e.config)?;
    let cfg = e.config.como_nfce();
    let qr = match rustnf_app::nfce::opcoes_qr(cofre, &cfg) {
        Ok(qr) => qr,
        Err(erro) => {
            eprintln!("rustnf: NFC-e sem emissao: {erro}");
            return Ok(ServidorNfce::sem_emissao(
                &e.config,
                notas,
                erro.to_string(),
            ));
        }
    };
    let nfce = ServidorNfce::real(&e.config, notas, certificado, qr)?;
    if nfce.pronta() {
        eprintln!(
            "rustnf: NFC-e pronta (uf {}, ambiente {}, QR Code versao {})",
            cfg.nfe.uf, cfg.nfe.ambiente, cfg.nfce.qr_versao
        );
    } else {
        eprintln!("rustnf: NFC-e sem emissao: informe [nfe].uf no arquivo de configuracao");
    }
    Ok(nfce)
}

/// Endereco e porta de escuta: opcao > variavel > arquivo > padrao.
fn escuta(args: &ArgServe, e: &Efetiva) -> Result<(IpAddr, u16), Erro> {
    let s = &e.config.servidor;
    let endereco = match args.endereco {
        Some(a) => a,
        None => s
            .endereco
            .parse()
            .map_err(|_| Erro::Uso("[servidor].endereco invalido".into()))?,
    };
    Ok((endereco, args.porta.unwrap_or(s.porta)))
}

/// Escuta ate `parada` terminar.
///
/// # Errors
///
/// [`Erro::Uso`] se as opcoes forem invalidas, [`Erro::Entrada`] se nao der para escutar ou abrir o certificado.
pub async fn servir(args: ArgServe, config: Option<&Path>, cofre: &dyn Cofre) -> Result<(), Erro> {
    if let Some(pasta) = args.emissores.clone() {
        let emissores = emissores::montar(&args, &pasta, config, cofre)?;
        let (prontos, fora) = (emissores.quantos_prontos(), emissores.quantos_fora_do_ar());
        let fins = emissores.fim_das_requisicoes();
        return atender(
            escuta(&args, &emissores::do_servidor()?)?,
            roteador_dos_emissores(emissores),
            fins,
            &format!(" (emissores prontos: {prontos}, fora do ar: {fora})"),
            pedido_de_parada(),
        )
        .await;
    }
    let efetiva = configuracao::carregar(config)?;
    servir_ate(args, &efetiva, cofre, pedido_de_parada()).await
}

/// Ctrl+C ou, no Linux, o SIGTERM do `docker stop` e do systemd: sem trata-lo, o servidor caia no meio de uma emissao.
async fn pedido_de_parada() {
    #[cfg(unix)]
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut termino) => {
            tokio::select! {
                _ = termino.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
        Err(_) => eprintln!(
            "aviso: o SIGTERM nao pode ser tratado: `docker stop` e systemd derrubam o servidor sem esperar a emissao em curso; pare com SIGINT (Ctrl+C)"
        ),
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Quanto o servidor espera, ao parar, as requisicoes que ainda correm (uma emissao com as novas tentativas da SEFAZ).
const ESPERA_AO_PARAR: std::time::Duration = std::time::Duration::from_secs(180);

/// Como [`servir`], com a condicao de parada dada por quem chama. Ao parar, espera as requisicoes que ainda correm (ate'
/// 180 s).
///
/// # Errors
///
/// Os mesmos de [`servir`].
pub async fn servir_ate(
    args: ArgServe,
    efetiva: &Efetiva,
    cofre: &dyn Cofre,
    parada: impl Future<Output = ()> + Send + 'static,
) -> Result<(), Erro> {
    let estado = estado(&args, efetiva, cofre)?;
    let detalhe = if estado.emissao.is_some() {
        " (emissao habilitada)"
    } else {
        ""
    };
    let fins = vec![estado.fim_das_requisicoes()];
    atender(
        escuta(&args, efetiva)?,
        roteador(estado),
        fins,
        detalhe,
        parada,
    )
    .await
}

/// Escuta e atende `rotas` ate' `parada`, e entao espera as requisicoes de cada um dos `fins`.
async fn atender(
    (endereco, porta): (IpAddr, u16),
    rotas: axum::Router,
    fins: Vec<FimDasRequisicoes>,
    detalhe: &str,
    parada: impl Future<Output = ()> + Send + 'static,
) -> Result<(), Erro> {
    let listener = TcpListener::bind((endereco, porta)).await.map_err(|_| {
        Erro::Entrada("nao foi possivel escutar no endereco e porta pedidos".into())
    })?;
    let local = listener.local_addr().map_err(|_| Erro::Interno)?;
    if !endereco.is_loopback() {
        eprintln!("aviso: fora do proprio computador o trafego nao e' cifrado; ponha um proxy com TLS na frente");
    }
    eprintln!("rustnf: escutando em http://{local}{detalhe}");
    axum::serve(listener, rotas)
        .with_graceful_shutdown(parada)
        .await
        .map_err(|_| Erro::Interno)?;
    // a emissao que passou do tempo limite segue depois da resposta: o processo nao sai no meio dela
    let no_ar: usize = fins.iter().map(FimDasRequisicoes::no_ar).sum();
    if no_ar > 0 {
        eprintln!("rustnf: esperando {no_ar} requisicao(oes) em andamento terminar");
    }
    // o prazo e' um so' para todos
    let ate = tokio::time::Instant::now() + ESPERA_AO_PARAR;
    let mut terminaram = true;
    for fim in fins {
        terminaram &= fim
            .esperar(ate.saturating_duration_since(tokio::time::Instant::now()))
            .await;
    }
    if !terminaram {
        eprintln!("rustnf: ainda havia requisicao em andamento ao parar; confira as notas pendentes (retomada) antes de emitir de novo");
    }
    eprintln!("rustnf: servidor parado");
    Ok(())
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;
    use std::ffi::OsString;

    use clap::Parser;
    use rustnf_app::config::Config;

    use super::*;
    use crate::cli::{Cli, Comando};

    fn args(linha: &[&str]) -> ArgServe {
        let mut todos = vec!["rustnf", "serve"];
        todos.extend(linha);
        match Cli::try_parse_from(todos).unwrap().comando {
            Comando::Serve(a) => a,
            outro => panic!("esperava serve: {outro:?}"),
        }
    }

    fn efetiva(arquivo: &str, env: &[(&str, &str)]) -> Efetiva {
        let mapa: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        Efetiva::de(Config::de_texto(arquivo).unwrap(), None, &move |n| {
            mapa.get(n).map(OsString::from)
        })
        .unwrap()
    }

    #[test]
    fn porta_opcao_vence_ambiente_vence_arquivo_vence_padrao() {
        let arq = "[servidor]\nporta = 3000\n";
        let env = [("RUSTNF_PORTA", "2000")];
        assert_eq!(
            escuta(&args(&["--porta", "1000"]), &efetiva(arq, &env))
                .unwrap()
                .1,
            1000
        );
        assert_eq!(escuta(&args(&[]), &efetiva(arq, &env)).unwrap().1, 2000);
        assert_eq!(escuta(&args(&[]), &efetiva(arq, &[])).unwrap().1, 3000);
        assert_eq!(escuta(&args(&[]), &efetiva("", &[])).unwrap().1, 8080);
    }

    #[test]
    fn endereco_segue_a_mesma_ordem() {
        let arq = "[servidor]\nendereco = \"10.0.0.2\"\n";
        let env = [("RUSTNF_ENDERECO", "10.0.0.3")];
        let e = |a: &ArgServe, f: &Efetiva| escuta(a, f).unwrap().0.to_string();
        assert_eq!(
            e(&args(&["--endereco", "10.0.0.1"]), &efetiva(arq, &env)),
            "10.0.0.1"
        );
        assert_eq!(e(&args(&[]), &efetiva(arq, &env)), "10.0.0.3");
        assert_eq!(e(&args(&[]), &efetiva(arq, &[])), "10.0.0.2");
        assert_eq!(e(&args(&[]), &efetiva("", &[])), "127.0.0.1");
    }

    #[test]
    fn folga_limite_tempo_e_origens_seguem_a_ordem() {
        let arq =
            "[sefin]\nfolga_relogio_s = 30\n[servidor]\nlimite_corpo = 5000\ntempo_limite_s = 7\n\
                   origens_permitidas = [\"https://arquivo.exemplo.com.br\"]\n";
        let env = [
            ("RUSTNF_FOLGA_RELOGIO", "20"),
            (
                "RUSTNF_ORIGENS_PERMITIDAS",
                "https://ambiente.exemplo.com.br",
            ),
        ];
        let c = ajustes(
            &args(&["--folga-relogio", "10", "--limite-corpo", "9"]),
            &efetiva(arq, &env),
        );
        assert_eq!(c.folga_relogio, 10, "opcao");
        assert_eq!(c.limite_corpo, 9, "opcao");
        assert_eq!(c.tempo_limite, Duration::from_secs(7), "arquivo");
        assert_eq!(
            c.origens_permitidas,
            ["https://ambiente.exemplo.com.br"],
            "ambiente"
        );

        let c = ajustes(
            &args(&["--origem-permitida", "https://opcao.exemplo.com.br"]),
            &efetiva(arq, &env),
        );
        assert_eq!(c.folga_relogio, 20, "ambiente");
        assert_eq!(
            c.origens_permitidas,
            ["https://opcao.exemplo.com.br"],
            "opcao"
        );

        let c = ajustes(&args(&[]), &efetiva(arq, &[]));
        assert_eq!(c.folga_relogio, 30, "arquivo");
        assert_eq!(c.origens_permitidas, ["https://arquivo.exemplo.com.br"]);

        let c = ajustes(&args(&[]), &efetiva("", &[]));
        assert_eq!((c.folga_relogio, c.limite_corpo), (60, 1024 * 1024));
        assert_eq!(c.tempo_limite, Duration::from_secs(60));
        assert!(c.origens_permitidas.is_empty());
    }

    // ---------------------------------------------------------------- a ponte do Stripe

    fn com_stripe(pasta: &std::path::Path, stripe: bool) -> Efetiva {
        let mut arq = format!(
            "[notas]\npasta = '{}'\n[emitente]\ncnpj = '11222333000181'\n[sefin]\nambiente = 'restrita'\n",
            pasta.display().to_string().replace('\\', "/")
        );
        if stripe {
            arq.push_str("[stripe]\nmodo = 'aguardar'\n");
        }
        efetiva(&arq, &[])
    }

    fn pasta_temporaria(nome: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("rustnf-servir-{nome}-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    const WH: &str = concat!("whsec_", "SegredoDeTeste0123456789");
    const RK: &str = concat!("rk_test_", "ChaveDeTeste0123456789");

    fn guardar(cofre: &dyn Cofre, e: &Efetiva, q: Qual, v: &str) {
        stripe_cofre::guardar(cofre, &e.config, q, &Segredo::novo(v.into())).unwrap();
    }

    #[test]
    fn a_ponte_le_os_segredos_do_cofre_quando_falta_a_variavel() {
        let pasta = pasta_temporaria("cofre");
        let e = com_stripe(&pasta, true);
        let mem = rustnf_app::cofre::CofreEmMemoria::novo();
        let sem_env = |_: &str| None;
        let a = args(&["--permitir-emissao", "--ambiente", "restrita"]);
        // nada no cofre: nao sobe, e diz como guardar
        let erro = ponte_stripe(&a, &e, &mem, &sem_env).err().unwrap();
        assert!(
            erro.to_string().contains("rustnf stripe guardar webhook"),
            "{erro}"
        );
        guardar(&mem, &e, Qual::Webhook, WH);
        let erro = ponte_stripe(&a, &e, &mem, &sem_env).err().unwrap();
        assert!(
            erro.to_string().contains("rustnf stripe guardar chave"),
            "{erro}"
        );
        // os dois no cofre: sobe
        guardar(&mem, &e, Qual::Chave, RK);
        let ponte = ponte_stripe(&a, &e, &mem, &sem_env).unwrap().unwrap();
        assert_eq!(ponte.segredo.expor(), WH);
        // a variavel vence o cofre; o outro segue vindo do cofre
        let env = |v: &str| {
            (v == "OUTRO_WH").then(|| concat!(" whsec_", "OutroSegredo0123456789 ").to_string())
        };
        let a2 = args(&[
            "--permitir-emissao",
            "--ambiente",
            "restrita",
            "--stripe-segredo-env",
            "OUTRO_WH",
        ]);
        let ponte = ponte_stripe(&a2, &e, &mem, &env).unwrap().unwrap();
        assert_eq!(
            ponte.segredo.expor(),
            concat!("whsec_", "OutroSegredo0123456789")
        );
        // a variavel definida so' com espacos e' recusada dizendo qual
        let branco = |_: &str| Some("   ".to_string());
        let erro = ponte_stripe(&a2, &e, &mem, &branco).err().unwrap();
        assert!(erro.to_string().contains("OUTRO_WH"), "{erro}");
        assert!(erro.to_string().contains("vazio"), "{erro}");
        std::fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn a_ponte_desligada_nao_le_o_cofre_e_a_chave_secreta_no_cofre_nao_sobe() {
        let pasta = pasta_temporaria("desligada");
        let mem = rustnf_app::cofre::CofreEmMemoria::novo();
        let sem_env = |_: &str| None;
        let a = args(&["--permitir-emissao"]);
        // sem [stripe] a ponte fica desligada, mesmo com os segredos no cofre
        let sem = com_stripe(&pasta, false);
        guardar(&mem, &sem, Qual::Webhook, WH);
        guardar(&mem, &sem, Qual::Chave, RK);
        assert!(ponte_stripe(&a, &sem, &mem, &sem_env).unwrap().is_none());
        // a chave secreta gravada por fora do programa nunca chega ao servidor
        let com = com_stripe(&pasta, true);
        mem.guardar(
            "stripe-chave:11222333000181",
            &Segredo::novo(concat!("sk_live_", "ChaveSecreta0123456789").into()),
        )
        .unwrap();
        let erro = ponte_stripe(&a, &com, &mem, &sem_env).err().unwrap();
        assert!(erro.to_string().contains("RESTRITA"), "{erro}");
        assert!(!erro.to_string().contains("ChaveSecreta"), "{erro}");
        std::fs::remove_dir_all(&pasta).ok();
    }
}
