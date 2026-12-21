// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A ponte do Stripe fora da tela: os dois segredos no cofre (estado, guardar, apagar) e o "Testar" da chave. A
//! conferencia e' a da aplicacao (`rustnf_app::stripe::cofre`), a mesma do `rustnf serve` e do `rustnf stripe`. O VALOR
//! so' passa daqui para o cofre e, no "Testar", para o cabecalho da chamada ao Stripe: nunca para arquivo, log, tela ou
//! erro. Nenhum teste toca a rede nem o cofre do sistema.

use rustnf_app::config::Config;
use rustnf_app::erro::Erro;
use rustnf_app::segredo::Segredo;
use rustnf_app::stripe::api::ErroApi;
use rustnf_app::stripe::cofre::{self, ModoDaChave, Qual};
use rustnf_app::stripe::pendencias::{self, Pendencia};

use super::{ErroTela, Servicos};
use crate::modelo::mascara::frase;
use crate::modelo::stripe_config::{EstadoSegredo, ResultadoStripe};

fn do_erro(e: &Erro) -> ErroTela {
    ErroTela::Valor(frase(&e.mensagem()))
}

impl Servicos {
    /// O que se sabe do segredo no cofre (nunca o valor). Com o cofre desligado, `SemCofre`.
    #[must_use]
    pub fn estado_do_segredo_stripe(&self, config: &Config, qual: Qual) -> EstadoSegredo {
        if self.cofre_desligado {
            return EstadoSegredo::SemCofre;
        }
        let e = &config.emitente;
        if e.cnpj.trim().is_empty() && e.cpf.trim().is_empty() {
            return EstadoSegredo::SemDocumento;
        }
        // com o documento, qualquer erro e' do cofre: nenhuma outra falha vira "informe o CNPJ"
        match cofre::existe(&*self.cofre, config, qual) {
            Ok(true) => EstadoSegredo::Guardado,
            Ok(false) => EstadoSegredo::NaoGuardado,
            Err(_) => EstadoSegredo::CofreFora,
        }
    }

    /// Confere o valor e o guarda no cofre, para o emitente da configuracao.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Cofre`] com o cofre desligado; [`ErroTela::Valor`] se o valor nao serve (a frase nao o repete) ou o
    /// cofre nao responde.
    pub fn guardar_segredo_stripe(
        &self,
        config: &Config,
        qual: Qual,
        valor: &Segredo,
    ) -> Result<(), ErroTela> {
        if self.cofre_desligado {
            return Err(ErroTela::Cofre(rustnf_app::cofre::ErroCofre::Desligado));
        }
        cofre::guardar(&*self.cofre, config, qual, valor).map_err(|e| do_erro(&e))
    }

    /// Apaga o segredo do cofre (ausente nao e' erro).
    ///
    /// # Errors
    ///
    /// [`ErroTela::Valor`] sem o documento do emitente ou com o cofre fora.
    pub fn apagar_segredo_stripe(&self, config: &Config, qual: Qual) -> Result<(), ErroTela> {
        cofre::apagar(&*self.cofre, config, qual).map_err(|e| do_erro(&e))
    }

    /// As vendas do Stripe que ficaram para a pessoa (`<pasta>/stripe/pendencias/`), da mais antiga para a mais nova.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::LeituraDaPasta`] se a pasta nao le (arquivo estranho nela
    /// e' erro, nunca some).
    pub fn listar_pendencias_stripe(&self, config: &Config) -> Result<Vec<Pendencia>, ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        pendencias::listar(std::path::Path::new(pasta)).map_err(|_| ErroTela::LeituraDaPasta)
    }

    /// "Ja resolvi": tira a venda da lista, com a linha no registro (a pessoa da janela). Devolve se havia.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] sem pasta de notas; [`ErroTela::Valor`] se o registro ou a pasta nao respondem.
    pub fn resolver_pendencia_stripe(
        &self,
        config: &Config,
        chave: &str,
    ) -> Result<bool, ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        pendencias::resolver(std::path::Path::new(pasta), chave, &self.quem_da_janela())
            .map_err(|e| do_erro(&e))
    }

    /// A chave restrita do cofre, conferida, para o "Testar".
    ///
    /// # Errors
    ///
    /// [`ErroTela::Valor`] sem chave guardada, com a guardada que nao serve, sem documento ou com o cofre fora.
    pub fn chave_stripe_para_testar(&self, config: &Config) -> Result<Segredo, ErroTela> {
        match cofre::ler(&*self.cofre, config, Qual::Chave) {
            Ok(Some(c)) => Ok(c),
            Ok(None) => Err(ErroTela::Valor(
                "Guarde a chave restrita do Stripe antes de testar.".into(),
            )),
            Err(e) => Err(do_erro(&e)),
        }
    }
}

/// O resultado do "Testar" para a tela.
#[must_use]
pub fn resultado_do_teste(
    r: Result<(), ErroApi>,
    modo: Option<ModoDaChave>,
    producao: bool,
) -> ResultadoStripe {
    match r {
        Ok(()) => ResultadoStripe::Aceita {
            modo,
            aviso: cofre::aviso_do_modo(modo, producao).map(frase),
        },
        Err(ErroApi::Indisponivel) => ResultadoStripe::SemResposta,
        // a resposta fora do formato nao e' falta de internet: a frase do erro diz o que foi
        Err(e) => ResultadoStripe::Recusada(frase(&e.to_string())),
    }
}

#[cfg(test)]
mod testes {
    use std::sync::Arc;

    use rustnf_app::cofre::{Cofre, CofreEmMemoria};

    use super::*;
    use crate::servicos::{Conexao, FuturoConexao, Preparo};

    struct SemConexao;

    impl Conexao for SemConexao {
        fn testar(&self, _preparo: Preparo) -> FuturoConexao {
            Box::pin(async { (false, String::new()) })
        }
    }

    fn servicos(desligado: bool) -> (Servicos, Arc<CofreEmMemoria>) {
        let cofre = Arc::new(CofreEmMemoria::novo());
        let dyn_cofre: Arc<dyn Cofre> = cofre.clone();
        let s = Servicos::com(
            None,
            Arc::new(|_| None),
            dyn_cofre,
            desligado,
            Arc::new(SemConexao),
            Arc::new(chrono::Utc::now),
        );
        (s, cofre)
    }

    fn config() -> Config {
        let mut c = Config::default();
        c.emitente.cnpj = "11222333000181".into();
        c
    }

    #[test]
    fn o_estado_de_cada_segredo_sem_o_valor() {
        let (s, _) = servicos(false);
        assert_eq!(
            s.estado_do_segredo_stripe(&Config::default(), Qual::Webhook),
            EstadoSegredo::SemDocumento
        );
        assert_eq!(
            s.estado_do_segredo_stripe(&config(), Qual::Webhook),
            EstadoSegredo::NaoGuardado
        );
        let valor = Segredo::novo(concat!("whsec_", "SegredoDoServico0123").into());
        s.guardar_segredo_stripe(&config(), Qual::Webhook, &valor)
            .unwrap();
        assert_eq!(
            s.estado_do_segredo_stripe(&config(), Qual::Webhook),
            EstadoSegredo::Guardado
        );
        assert_eq!(
            s.estado_do_segredo_stripe(&config(), Qual::Chave),
            EstadoSegredo::NaoGuardado
        );
        // sem chave guardada, o Testar explica
        let e = s.chave_stripe_para_testar(&config()).unwrap_err().texto();
        assert!(e.contains("Guarde a chave"), "{e}");
        s.apagar_segredo_stripe(&config(), Qual::Webhook).unwrap();
        assert_eq!(
            s.estado_do_segredo_stripe(&config(), Qual::Webhook),
            EstadoSegredo::NaoGuardado
        );
        // documento com caractere de controle: o cofre recusa a identificacao; a tela nao diz "informe o CNPJ"
        let mut ruim = config();
        ruim.emitente.cnpj = "1122\n2333000181".into();
        assert_eq!(
            s.estado_do_segredo_stripe(&ruim, Qual::Webhook),
            EstadoSegredo::CofreFora
        );
        let (desligado, _) = servicos(true);
        assert_eq!(
            desligado.estado_do_segredo_stripe(&config(), Qual::Chave),
            EstadoSegredo::SemCofre
        );
        // o valor serve: so' o cofre desligado recusa
        assert!(matches!(
            desligado.guardar_segredo_stripe(&config(), Qual::Webhook, &valor),
            Err(ErroTela::Cofre(_))
        ));
    }

    #[test]
    fn o_resultado_do_teste_para_a_tela() {
        let teste = Some(ModoDaChave::Teste);
        assert_eq!(
            resultado_do_teste(Ok(()), teste, false),
            ResultadoStripe::Aceita {
                modo: teste,
                aviso: None
            }
        );
        match resultado_do_teste(Ok(()), teste, true) {
            ResultadoStripe::Aceita { aviso: Some(a), .. } => {
                assert!(a.starts_with("A chave do Stripe"), "{a}");
            }
            outro => panic!("{outro:?}"),
        }
        assert_eq!(
            resultado_do_teste(Err(ErroApi::Indisponivel), None, false),
            ResultadoStripe::SemResposta
        );
        match resultado_do_teste(Err(ErroApi::Formato), None, false) {
            ResultadoStripe::Recusada(t) => assert!(t.contains("esperada"), "{t}"),
            outro => panic!("{outro:?}"),
        }
        match resultado_do_teste(Err(ErroApi::Recusada(401)), None, false) {
            ResultadoStripe::Recusada(t) => assert!(t.starts_with("O Stripe recusou"), "{t}"),
            outro => panic!("{outro:?}"),
        }
    }
}
