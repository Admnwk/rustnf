// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O arquivo de configuracao (TOML), comum a linha de comando e a qualquer interface.
//!
//! * [`Config`] -- a forma do arquivo, com padrao em tudo e campo desconhecido recusado;
//! * [`Config::carregar`] e [`Config::salvar`] -- achar, ler e gravar de forma atomica;
//! * [`Config::validar`] -- erro tipado com a secao e o campo;
//! * [`Efetiva`] -- o arquivo com as variaveis de ambiente `RUSTNF_*` por cima; a opcao da chamada vence tudo;
//! * [`aplicar_emitente`] -- completa o pedido da DPS com o `[emitente]`.
//!
//! Nao existe campo de senha nem de token: segredo nunca fica no arquivo (veja [`crate::cofre`]).

mod arquivo;
mod efetiva;
mod emitente;
mod erro;
mod modelo;
mod nfce;
mod nfe;
mod stripe;
mod validar;

use std::collections::BTreeMap;

use rustnf::reforma::aliquotas::{Publicada, Publicadas};

pub use arquivo::{caminho_do_arquivo, caminho_padrao, LerAmbiente, VARIAVEL_CONFIG};
pub use efetiva::{Efetiva, VARIAVEIS, VARIAVEL_INICIO_COBRANCA};
pub use emitente::aplicar_emitente;
pub(crate) use emitente::completar_aliquota_iss;
pub(crate) use emitente::{ausente, completar, texto};
pub use erro::{ErroConfig, Indicado};
pub use modelo::{
    aliquota_iss_vai_na_dps, Agente, Aliquota, Config, Danfse, Emitente, Interface, Limites, Notas,
    Reforma, Sefin, Servidor, TEMAS, VALIDADE_MAXIMA_HORAS, VALIDADE_MINIMA_HORAS,
    VALIDADE_PADRAO_HORAS,
};
pub use nfce::{Nfce, MOTIVO_OFFLINE_PADRAO};
pub use nfe::{EnderecoNfe, Nfe, SERVICOS};
pub use stripe::{ModoStripe, Stripe};

fn opcional(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

impl Config {
    /// O inicio da cobranca do IBS/CBS configurado (`[reforma] inicio_cobranca`, que [`Efetiva`] ja' traz com
    /// `RUSTNF_INICIO_COBRANCA` por cima); `None` = o da biblioteca.
    ///
    /// # Errors
    ///
    /// [`ErroConfig::Invalido`] se o valor nao serve (o que [`Config::validar`] ja' recusa).
    pub fn inicio_cobranca(&self) -> Result<Option<chrono::NaiveDate>, ErroConfig> {
        validar::inicio_cobranca(&self.reforma)
    }

    /// Troca o inicio da cobranca do processo inteiro pelo configurado (sem valor, volta ao da biblioteca). Chame no
    /// ponto de entrada (linha de comando, servidor, interface), com a configuracao efetiva, depois de carregar e
    /// antes de montar ou calcular qualquer nota. Nao e' feito em [`Efetiva::de`] porque ela tambem confere
    /// rascunhos que ninguem gravou.
    ///
    /// # Errors
    ///
    /// [`ErroConfig::Invalido`] se o valor nao serve.
    pub fn aplicar_calendario(&self) -> Result<(), ErroConfig> {
        rustnf::reforma::calendario::definir_inicio_cobranca(self.inicio_cobranca()?)
            .map_err(|e| ErroConfig::invalido("reforma", "inicio_cobranca", e.mensagem))
    }

    /// As `[[aliquotas]]` no formato da previa do IBS/CBS.
    #[must_use]
    pub fn publicadas(&self) -> Publicadas {
        let mut mapa = BTreeMap::new();
        for a in &self.aliquotas {
            mapa.insert(
                a.ano,
                Publicada {
                    cbs: opcional(&a.cbs),
                    cbs_referencia: opcional(&a.cbs_referencia),
                    ibs_uf: opcional(&a.ibs_uf),
                    ibs_mun: opcional(&a.ibs_mun),
                    fonte: opcional(&a.fonte),
                    trocas: Vec::new(),
                },
            );
        }
        mapa
    }
}
