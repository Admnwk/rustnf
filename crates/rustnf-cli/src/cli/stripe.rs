// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rustnf stripe`: os dois segredos da ponte do Stripe no cofre do sistema (guardar, testar, apagar). O valor so' passa
//! do stdin (ou da variavel) para o cofre: nunca para a tela, o log ou o JSON de saida.

use std::io::BufRead as _;
use std::path::Path;

use rustnf_app::cofre::Cofre;
use rustnf_app::config::Config;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::{Api, ErroApi};
use rustnf_app::stripe::cofre::{self, ModoDaChave, Qual};
use rustnf_app::stripe::pendencias;
use serde_json::{json, Value};

use super::comandos::escrever_json;
use super::servir::nome_na_linha;
use super::{configuracao, resolver, AcaoStripe, Ambiente, QualStripe};
use crate::acesso::Contexto;
use crate::entrada;
use crate::erro::Erro;

fn qual(q: QualStripe) -> Qual {
    match q {
        QualStripe::Webhook => Qual::Webhook,
        QualStripe::Chave => Qual::Chave,
    }
}

/// O valor da variavel ou de uma linha do stdin.
fn ler_valor(env: Option<&str>, q: Qual) -> Result<Segredo, Erro> {
    if let Some(v) = env {
        return entrada::senha_do_ambiente(v);
    }
    let mut linha = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut linha)
        .map_err(|_| Erro::Uso(format!("nao foi possivel ler {} do stdin", q.nome())))?;
    let valor = linha.trim_end_matches(['\r', '\n']).to_string();
    if valor.trim().is_empty() {
        return Err(Erro::Uso(format!(
            "{} veio vazio do stdin: passe-o por uma linha do stdin ou por --valor-env <VARIAVEL>",
            q.nome()
        )));
    }
    Ok(Segredo::novo(valor))
}

/// O modo da conta pela chave, para o JSON.
fn modo_texto(m: Option<ModoDaChave>) -> &'static str {
    match m {
        Some(ModoDaChave::Teste) => "teste",
        Some(ModoDaChave::Producao) => "producao",
        None => "desconhecido",
    }
}

/// O erro do Stripe no codigo de saida: 4 sem resposta, 3 recusa.
fn do_stripe(e: ErroApi) -> Erro {
    match e {
        ErroApi::Indisponivel | ErroApi::Formato => Erro::Rede(e.to_string()),
        ErroApi::Recusada(_) | ErroApi::Id => Erro::Recusa {
            campo: "stripe".into(),
            mensagem: e.to_string(),
        },
    }
}

/// O que `testar` diz: o JSON e o erro que decide o codigo de saida.
pub(super) async fn testar_com(
    config: &Config,
    producao: bool,
    cofre: &dyn Cofre,
    rede: Option<&dyn Fn(Segredo) -> Api>,
) -> (Value, Result<(), Erro>) {
    // os dois lidos e conferidos como o `rustnf serve` os le: o valor guardado que nao serve sai como erro aqui tambem
    let webhook = cofre::ler(cofre, config, Qual::Webhook).map(|w| w.is_some());
    let chave = cofre::ler(cofre, config, Qual::Chave);
    let (webhook, chave) = match (webhook, chave) {
        (Ok(w), Ok(c)) => (w, c),
        (Err(e), _) | (_, Err(e)) => return (json!({"erro": e.to_string()}), Err(e)),
    };
    let chave_guardada = chave.is_some();
    let mut v = json!({"webhook_guardado": webhook, "chave_guardada": chave_guardada});
    let mut resultado = Ok(());
    if let Some(c) = chave {
        let modo = cofre::modo_da_chave(&c);
        v["modo_da_chave"] = json!(modo_texto(modo));
        if let Some(aviso) = cofre::aviso_do_modo(modo, producao) {
            v["aviso"] = json!(aviso);
        }
        if let Some(api) = rede {
            match api(c).testar().await {
                Ok(()) => v["conexao"] = json!("ok"),
                Err(e) => {
                    v["conexao"] = json!(e.to_string());
                    resultado = Err(do_stripe(e));
                }
            }
        }
    }
    // o que falta vem antes do erro do Stripe: sem os dois o servidor nem sobe
    let falta = [(Qual::Webhook, webhook), (Qual::Chave, chave_guardada)]
        .into_iter()
        .find_map(|(q, guardado)| (!guardado).then_some(q));
    if let Some(q) = falta {
        resultado = Err(Erro::Uso(format!(
            "falta {} no cofre: rode `rustnf stripe guardar {}`",
            q.nome(),
            nome_na_linha(q)
        )));
    }
    (v, resultado)
}

/// `rustnf stripe ...`.
pub(super) async fn executar(
    acao: AcaoStripe,
    config: Option<&Path>,
    cofre: &dyn Cofre,
) -> Result<(), Erro> {
    let e = configuracao::carregar(config)?;
    match acao {
        AcaoStripe::Guardar(a) => {
            let q = qual(a.qual.qual);
            cofre::guardar(cofre, &e.config, q, &ler_valor(a.valor_env.as_deref(), q)?)?;
            eprintln!("guardado no cofre do sistema: {}", q.nome());
            Ok(())
        }
        AcaoStripe::Apagar(a) => {
            let q = qual(a.qual);
            cofre::apagar(cofre, &e.config, q)?;
            eprintln!("apagado do cofre do sistema: {}", q.nome());
            Ok(())
        }
        AcaoStripe::Pendencias(a) => {
            let Some(notas) = configuracao::notas_da(&e)? else {
                return Err(Erro::Uso(
                    "as vendas pendentes ficam na pasta de notas: configure [notas].pasta".into(),
                ));
            };
            let pasta = notas.pasta();
            match a.resolver {
                None => {
                    let lista = pendencias::listar(pasta).map_err(|_| Erro::Interno)?;
                    escrever_json(&json!({"pendencias": lista}))
                }
                Some(chave) => {
                    let resolvida = pendencias::resolver(pasta, &chave, &Contexto::local().quem())?;
                    escrever_json(&json!({"resolvida": resolvida, "chave": chave}))?;
                    if resolvida {
                        Ok(())
                    } else {
                        Err(Erro::Uso(
                            "nao ha pendencia com essa chave: veja a lista em `rustnf stripe pendencias`".into(),
                        ))
                    }
                }
            }
        }
        AcaoStripe::Testar(a) => {
            // CALADO-OK: sem ambiente configurado o testar so' nao avisa a combinacao da conta; o serve nao sobe sem ele
            let producao = resolver::ambiente(&e, None).ok() == Some(Ambiente::Producao);
            let versao = e.config.stripe.versao();
            let api = move |c: Segredo| Api::nova(c, versao.clone());
            let rede: Option<&dyn Fn(Segredo) -> Api> = if a.sem_rede { None } else { Some(&api) };
            let (v, r) = testar_com(&e.config, producao, cofre, rede).await;
            escrever_json(&v)?;
            r
        }
    }
}

#[cfg(test)]
mod testes {
    use rustnf_app::cofre::{CofreDesligado, CofreEmMemoria};

    use super::*;

    fn config() -> Config {
        let mut c = Config::default();
        c.emitente.cnpj = "11222333000181".into();
        c
    }

    fn guardar(cofre: &dyn Cofre, q: Qual, v: &str) {
        cofre::guardar(cofre, &config(), q, &Segredo::novo(v.into())).unwrap();
    }

    #[tokio::test]
    async fn testar_diz_o_que_falta_sem_mostrar_o_valor() {
        let mem = CofreEmMemoria::novo();
        let (v, r) = testar_com(&config(), false, &mem, None).await;
        assert_eq!(
            v,
            json!({"webhook_guardado": false, "chave_guardada": false})
        );
        assert!(r
            .unwrap_err()
            .to_string()
            .contains("stripe guardar webhook"));
        guardar(
            &mem,
            Qual::Webhook,
            concat!("whsec_", "SegredoDeTeste0123456789"),
        );
        let (_, r) = testar_com(&config(), false, &mem, None).await;
        assert!(r.unwrap_err().to_string().contains("stripe guardar chave"));
        guardar(
            &mem,
            Qual::Chave,
            concat!("rk_test_", "ChaveDeTeste0123456789"),
        );
        let (v, r) = testar_com(&config(), false, &mem, None).await;
        r.unwrap();
        assert_eq!(v["modo_da_chave"], "teste");
        assert!(v.get("aviso").is_none(), "{v}");
        assert!(!v.to_string().contains("ChaveDeTeste"), "{v}");
        assert!(!v.to_string().contains("SegredoDeTeste"), "{v}");
        // a chave de teste com a NFS-e em producao avisa
        let (v, _) = testar_com(&config(), true, &mem, None).await;
        assert!(
            v["aviso"].as_str().unwrap().contains("modo de teste"),
            "{v}"
        );
    }

    #[tokio::test]
    async fn testar_com_o_stripe_fora_sai_com_rede_e_com_a_chave_recusada_sai_com_recusa() {
        let mem = CofreEmMemoria::novo();
        guardar(
            &mem,
            Qual::Webhook,
            concat!("whsec_", "SegredoDeTeste0123456789"),
        );
        guardar(
            &mem,
            Qual::Chave,
            concat!("rk_live_", "ChaveDeTeste0123456789"),
        );
        // porta fechada: o Stripe nao responde
        let fora = |c: Segredo| Api::nova(c, None).com_base("http://127.0.0.1:9");
        let (v, r) = testar_com(&config(), true, &mem, Some(&fora)).await;
        assert_eq!(v["modo_da_chave"], "producao");
        assert!(
            v["conexao"].as_str().unwrap().contains("nao respondeu"),
            "{v}"
        );
        assert_eq!(r.unwrap_err().codigo_saida(), 4);
        assert_eq!(do_stripe(ErroApi::Recusada(401)).codigo_saida(), 3);
        assert_eq!(do_stripe(ErroApi::Formato).codigo_saida(), 4);
    }

    #[tokio::test]
    async fn testar_confere_o_valor_guardado_como_o_servidor() {
        let mem = CofreEmMemoria::novo();
        guardar(
            &mem,
            Qual::Chave,
            concat!("rk_test_", "ChaveDeTeste0123456789"),
        );
        // gravado por fora do programa: o servidor recusaria, o testar tambem
        mem.guardar(
            "stripe-webhook:11222333000181",
            &Segredo::novo("lixo com espaco".into()),
        )
        .unwrap();
        let (v, r) = testar_com(&config(), false, &mem, None).await;
        let e = r.unwrap_err().to_string();
        assert!(e.contains("whsec_"), "{e}");
        assert!(!v.to_string().contains("lixo"), "{v}");
    }

    #[tokio::test]
    async fn testar_com_o_cofre_desligado_diz_o_caminho_da_variavel() {
        let (v, r) = testar_com(&config(), false, &CofreDesligado, None).await;
        let e = r.unwrap_err().to_string();
        assert!(e.contains("--stripe-"), "{e}");
        assert!(v["erro"].as_str().is_some(), "{v}");
    }
}
