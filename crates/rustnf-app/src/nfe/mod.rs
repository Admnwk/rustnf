// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A NF-e (modelo 55) na camada de aplicacao: uma funcao por acao, usada pela linha de comando agora e pela API, pelo
//! MCP e pela interface depois. Nenhuma regra fiscal mora aqui: a biblioteca (`rustnf::nfe`) monta, assina, envia e
//! entende a resposta; esta camada completa o pedido com a configuracao, numera pela pasta de notas, guarda o que
//! a biblioteca devolve e diz o resultado em palavras.
//!
//! * [`emitir`], [`epec`] e [`retomar`] -- a emissao (e a correcao da nota em EPEC que a SEFAZ recusou, tambem por
//!   [`corrigir_em_epec`]), a emissao em contingencia EPEC e a retomada do que ficou sem resultado. A NF-e assinada e' GRAVADA como pendente antes de ir a rede: uma queda no meio nunca perde a chave, e a
//!   retomada consulta a MESMA chave (nunca gera outra nota);
//! * [`consultar`], [`status`] e [`danfe_da_pasta`] -- consulta pela chave, estado do servico e o PDF;
//! * [`cancelar`], [`corrigir`] e [`inutilizar`] -- os eventos e a inutilizacao;
//! * [`preparar`] -- o pedido completado, lido e conferido, sem rede e sem gastar numero;
//! * [`sincronizar`], [`baixar`], [`manifestar`], [`listar`] e [`cursor`] -- os documentos RECEBIDOS (distribuicao de DF-e
//!   do Ambiente Nacional) e a manifestacao do destinatario, na pasta `nfe/recebidas`;
//! * [`config_sefaz`] e [`cliente_real`] -- o cliente da SEFAZ a partir da configuracao;
//! * [`orientacao_json`] e [`previsao_do_pedido`] -- o guia: o que fazer com um retorno da SEFAZ e o que muda
//!   para o pedido nos proximos dias pelo calendario das Notas Tecnicas.
//!
//! A pasta e' a [`NotasNfe`], `nfe/` dentro da `[notas].pasta`.

// a resposta nova da SEFAZ tem de escolher o seu caminho em cada `match`: o `_` a poria calada no de outra
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm))]

mod cliente;
mod consulta;
pub(crate) mod correcao;
mod duas_notas;
mod emissao;
mod entrega;
mod eventos;
mod guia;
mod pedido;
mod perdidos;
mod recebidas;
mod resposta;
mod retomada;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod testes_ambiente_nacional;
#[cfg(test)]
mod testes_cnpj_com_letras;
#[cfg(test)]
mod testes_com_estado;
#[cfg(test)]
pub(crate) mod testes_comuns;
#[cfg(test)]
mod testes_correcao;
#[cfg(test)]
pub(crate) mod testes_dfe;
#[cfg(test)]
mod testes_entrega;
#[cfg(test)]
mod testes_eventos;
#[cfg(test)]
mod testes_falha_da_pasta;
#[cfg(test)]
mod testes_falha_recebidas;
#[cfg(test)]
mod testes_perdidos;
#[cfg(test)]
mod testes_recebidas;
#[cfg(test)]
mod testes_retomada;
#[cfg(test)]
mod testes_sequencias;
#[cfg(test)]
mod testes_simultaneas;
#[cfg(test)]
mod testes_substituicao;

use chrono::{DateTime, Utc};
use rustnf::assinatura::cert_a1::Certificado;
use rustnf::nfe::montagem::OpcoesQr;
use rustnf::nfe::sefaz::{ClienteSefaz, Transporte};

pub use cliente::{cliente_real, config_sefaz, ler_ca_pem};
pub use consulta::{
    consultar, danfe_da_pasta, danfe_do_xml, estado_do_servico, status, Consultada,
};
pub use duas_notas::DuasNotas;
pub use emissao::{corrigir_em_epec, emitir, numero_inutilizado, segura_a_chave, Emitida};
pub(crate) use emissao::{emitir_corrigindo, preparar_e_gravar};
pub use entrega::{
    cancelar_entrega, comprovar_entrega, entregas_valendo, registrar_insucesso, DadosComprovante,
    DadosInsucesso,
};
pub use eventos::{
    cancelar, corrigir, epec, epec_substituindo, inutilizar, numero_ja_usado, separar_substitui,
    AvisoDaPasta, EpecRegistrado, Inutilizada, Registrado,
};
pub use guia::{
    explicar_json, hoje_em_brasilia, lc214_json, ncm_do_pedido, ncm_e_codigo, ncm_json,
    nome_do_ambiente, orientacao_json, orientar_cstat, previsao_do_pedido, previsao_json,
    DIAS_MAXIMO, DIAS_PADRAO, NCM_LIMITE_MAXIMO,
};
pub(crate) use pedido::{ambiente_do_pedido, emissao_agora};
pub use pedido::{
    avisos_json, completar_pedido, conferencia_json, montar_pedido, preparar, Montado, Preparada,
};
pub use perdidos::Anterior;
pub use recebidas::{
    baixar, cursor, danfe_da_recebida, fila, listar, manifestar, sincronizar, Baixada, Contagem,
    Fila, FiltroRecebidas, Manifestada, Sincronizada, LOTES_MAXIMO, LOTES_PADRAO,
};
pub use resposta::{erro_do_evento, erro_do_resultado, json_do_resultado};
pub use retomada::{erro_da_retomada, pendentes_json, retomar, Retomada};

use crate::erro::Erro;
use crate::notas::nfe::{ambiente_de, NotasNfe, Registro};
use crate::notas::ErroNotas;

/// Tudo de que uma acao precisa: o cliente da SEFAZ, o certificado que assina, a configuracao, a pasta de notas e o
/// relogio (os testes fixam o relogio).
pub struct Contexto<'a, T: Transporte> {
    /// O cliente dos webservices.
    pub cliente: &'a ClienteSefaz<T>,
    /// O certificado A1 do emitente.
    pub certificado: &'a Certificado,
    /// A configuracao (`[nfe]`, `[emitente]` e o que a NFS-e compartilha).
    pub config: &'a crate::config::Config,
    /// A pasta de notas da NF-e; sem ela, so' as acoes que nao guardam nada.
    pub notas: Option<&'a NotasNfe>,
    /// Agora.
    pub agora: DateTime<Utc>,
    /// O QR Code da NFC-e (versao e CSC); o padrao (3, sem CSC) serve a NF-e, que nao leva QR Code.
    pub qr: OpcoesQr,
}

impl<'a, T: Transporte> Contexto<'a, T> {
    /// O contexto com o relogio do sistema.
    #[must_use]
    pub fn novo(
        cliente: &'a ClienteSefaz<T>,
        certificado: &'a Certificado,
        config: &'a crate::config::Config,
        notas: Option<&'a NotasNfe>,
    ) -> Self {
        Self {
            cliente,
            certificado,
            config,
            notas,
            agora: Utc::now(),
            qr: OpcoesQr::default(),
        }
    }

    /// Troca as opcoes do QR Code (a NFC-e com CSC).
    #[must_use]
    pub fn com_qr(mut self, qr: OpcoesQr) -> Self {
        self.qr = qr;
        self
    }

    /// Troca o relogio (teste).
    #[must_use]
    pub fn com_agora(mut self, agora: DateTime<Utc>) -> Self {
        self.agora = agora;
        self
    }

    /// A nota da pasta e' do ambiente em que o cliente esta? A SEFAZ do outro ambiente nao a conhece, e responderia que ela
    /// nao existe. A linha que nao diz o ambiente passa: quem responde e' a SEFAZ.
    pub(crate) fn no_ambiente_da_nota(&self, nota: &Registro, para: &str) -> Result<(), Erro> {
        // a nota antiga pode ter sido emitida com a empresa em outra situacao: a IE dela, e nao a da configuracao, decide a rota
        // CALADO-OK: sem XML legivel vale a IE da configuracao, que e' a da nota enquanto a empresa nao muda de situacao; recusar aqui
        // impediria de cancelar quem perdeu o arquivo, e a resposta da SEFAZ aparece para a pessoa. O arquivo que esta la e nao se le
        // agora e' erro: a rota errada diria que a nota nao existe
        let xml = match self.notas.map(|n| n.xml_da_nota(nota)) {
            Some(Err(ErroNotas::Leitura)) => return Err(ErroNotas::Leitura.into()),
            lido => lido.and_then(Result::ok).flatten(),
        };
        if let Some(xml) = xml {
            self.cliente.lembrar_a_nota(&nota.chave, &xml);
        }
        let (dela, agora) = (ambiente_de(&nota.ambiente), self.cliente.ambiente());
        if nota.ambiente.is_empty() || dela == agora {
            return Ok(());
        }
        Err(Erro::recusa(
            "chNFe",
            format!(
                "a nota {} (serie {}) e' de {}, e a configuracao esta em {}: volte ao ambiente dela para {para}. Nada foi \
                 enviado",
                nota.numero,
                nota.serie,
                nome_do_ambiente(dela),
                nome_do_ambiente(agora)
            ),
        ))
    }

    /// A nota de outro emitente (a do fornecedor) nao segue a situacao da empresa: vale o XML dela, se a pasta de
    /// recebidas o tem, ou a regra geral, que e' ter a IE, e quem responde e' a SEFAZ da UF da chave.
    pub(crate) fn rota_de_terceiro(&self, chave: &str) {
        // o CPF ocupa as 11 ultimas das 14 posicoes do emitente na chave
        let e = &self.config.emitente;
        let nosso: String = [&e.cnpj, &e.cpf]
            .into_iter()
            .map(|d| d.chars().filter(char::is_ascii_alphanumeric).collect())
            .find(|d: &String| !d.is_empty())
            .map(|d| format!("{:0>14}", d.to_uppercase()))
            // CALADO-OK: sem documento na configuracao nao ha com que comparar, e a rota segue a da configuracao
            .unwrap_or_default();
        if !nosso.is_empty() && chave.get(6..20).is_some_and(|dela| dela != nosso) {
            // CALADO-OK: sem o XML nem o resumo da recebida fica a regra geral. A SVRS nao ajudaria: ela responde 410 a consulta da
            // UF que tem autorizador proprio, e nas outras o endereco e' o mesmo
            let xml = (self.notas)
                .filter(|n| n.pasta().join("recebidas").is_dir())
                .and_then(|n| n.recebidas().ok()?.ler_xml(chave).ok());
            // uma gravacao so': outro pedido da mesma chave nao ve a regra geral antes do que o XML diz
            if !xml.is_some_and(|x| self.cliente.lembrar_a_nota(chave, &x)) {
                self.cliente.lembrar_a_ie(chave, false);
            }
        }
    }

    /// A pasta de notas, ou o erro que diz como configura-la.
    ///
    /// # Errors
    ///
    /// [`Erro::Uso`] se nao ha `[notas].pasta`.
    pub fn pasta(&self) -> Result<&'a NotasNfe, Erro> {
        self.notas.ok_or_else(precisa_da_pasta)
    }

    pub(crate) fn segundos(&self) -> i64 {
        self.agora.timestamp()
    }
}

/// O erro de quem tenta guardar sem pasta.
pub(crate) fn precisa_da_pasta() -> Erro {
    Erro::Uso(
        "a NF-e usa a pasta de notas: informe [notas].pasta no arquivo de configuracao (ou RUSTNF_NOTAS_PASTA)"
            .into(),
    )
}

/// A chave sem espacos, pontuacao nem o `NFe` da frente, como a pessoa a cola. As letras do CNPJ alfanumerico ficam.
pub(crate) fn chave_limpa(chave: &str) -> String {
    rustnf::chave_dfe::limpar(chave)
}
