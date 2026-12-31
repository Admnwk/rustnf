// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As NFS-e RECEBIDAS (as notas de servico em que a empresa e' prestadora por outro sistema, tomadora ou intermediaria) fora
//! da tela: ler a pasta `recebidas`, o cursor e o aviso da numeracao, gerar o DANFSe e buscar notas novas no Ambiente
//! Nacional. Tudo passa pela camada de aplicacao (`rustnf_app::recebidas`), a mesma da linha de comando; aqui so' se monta o
//! emissor com a fabrica da NFS-e (a de verdade, ou a da demonstracao e dos testes), se abre o certificado e se traduz o
//! resultado em tipos da tela. So' LE: nenhum evento e' registrado. Tudo bloqueia (disco, PDF) ou fala com a rede: quem chama
//! roda fora da linha da tela. A espera entre buscas e' da biblioteca: este arquivo nunca a contorna. Nenhum teste toca a
//! rede, o cofre nem a pasta do usuario.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use rustnf_app::config::Config;
use rustnf_app::notas::recebidas::{PastaRecebidas, Recebida};
use rustnf_app::notas::Notas;
use rustnf_app::recebidas::{self as app, FiltroRecebidas, NumeracaoFora};

use super::{ErroTela, FabricaDeEmissor, Preparo, Servicos};
use crate::modelo::ambiente::Ambiente;
use crate::modelo::detalhe::LeituraDoXml;
use crate::modelo::mascara::frase;
use crate::modelo::nfse_recebidas::{situacao_da_nota, FilaNfse};
use crate::modelo::nfse_recebidas_resultados::DesfechoBuscaNfse;

/// O que a lista das NFS-e recebidas le da pasta de uma vez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NfseRecebidasDaPasta {
    /// As linhas do indice.
    pub registros: Vec<Recebida>,
    /// A numeracao de DPS usada fora do programa, se ha.
    pub numeracao: Option<NumeracaoFora>,
    /// Nao deu para saber se ha' numeracao usada fora: a tela diz, em vez de calar o aviso.
    pub numeracao_nao_lida: bool,
    /// A ultima busca e a espera em vigor.
    pub fila: FilaNfse,
}

/// Uma NFS-e recebida da pasta, com o que se leu do XML guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NfseRecebidaDaPasta {
    /// A linha do indice (com os eventos que a distribuicao entregou).
    pub registro: Recebida,
    /// O proprio programa emitiu esta nota (ela esta na pasta de emitidas).
    pub emitida_pelo_programa: bool,
    /// O que a leitura do XML deu.
    pub leitura: LeituraDoXml,
}

fn documento_do_titular(config: &Config) -> &str {
    if config.emitente.cnpj.trim().is_empty() {
        config.emitente.cpf.trim()
    } else {
        config.emitente.cnpj.trim()
    }
}

fn ambiente_do_cursor(config: &Config) -> &'static str {
    match Ambiente::de_config(&config.sefin.ambiente).codigo() {
        1 => "producao",
        _ => "restrita",
    }
}

impl Servicos {
    /// A nota consta da pasta? O erro da aplicacao nao separa o indice que nao se le da chave que nao consta; o da pasta, sim.
    fn consta(notas: &Notas, chave: &str) -> Result<(), ErroTela> {
        PastaRecebidas::abrir(notas)
            .and_then(|p| p.registro(chave))
            .map(|_| ())
            .map_err(ErroTela::do_registro)
    }

    fn notas_da_pasta(config: &Config) -> Result<Notas, ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        Notas::abrir(pasta).map_err(|_| ErroTela::Pasta)
    }

    /// As NFS-e recebidas do indice da pasta (da mais recente para a mais antiga), o aviso da numeracao e a fila de busca.
    /// So' le a pasta.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn carregar_nfse_recebidas(
        &self,
        config: &Config,
    ) -> Result<NfseRecebidasDaPasta, ErroTela> {
        let notas = Self::notas_da_pasta(config)?;
        let registros = app::listar(&notas, &FiltroRecebidas::default())
            .map_err(|_| ErroTela::LeituraDaPasta)?;
        let numeracao = app::numeracao_fora(&notas, &config.emitente, ambiente_do_cursor(config));
        let numeracao_nao_lida = numeracao.is_err();
        let fila = app::cursor(&notas).map_or_else(
            |_| FilaNfse {
                nao_lida: true,
                ..FilaNfse::default()
            },
            |v| FilaNfse::do_json(&v, ambiente_do_cursor(config), documento_do_titular(config)),
        );
        Ok(NfseRecebidasDaPasta {
            registros,
            numeracao: numeracao.ok().flatten(),
            numeracao_nao_lida,
            fila,
        })
    }

    /// A NFS-e recebida da pasta com o que o XML guardado traz. XML ausente ou ilegivel nao e' erro: a leitura diz isso.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`], [`ErroTela::LeituraDaPasta`] ou [`ErroTela::NotaAusente`].
    pub fn ler_nfse_recebida(
        &self,
        config: &Config,
        chave: &str,
    ) -> Result<NfseRecebidaDaPasta, ErroTela> {
        let notas = Self::notas_da_pasta(config)?;
        Self::consta(&notas, chave)?;
        let d = app::mostrar(&notas, chave).map_err(|_| ErroTela::LeituraDaPasta)?;
        let xml = PastaRecebidas::abrir(&notas)
            .and_then(|p| p.ler_xml(&d.recebida.chave))
            .ok();
        let leitura = LeituraDoXml::do_xml(xml.as_deref(), situacao_da_nota(d.recebida.situacao));
        Ok(NfseRecebidaDaPasta {
            registro: d.recebida,
            emitida_pelo_programa: d.emitida_pelo_programa,
            leitura,
        })
    }

    /// Gera o DANFSe da nota recebida (com a marca de cancelada ou de substituida e o canhoto da configuracao) e o grava ao
    /// lado do XML, de forma atomica. Devolve onde ficou.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`], [`ErroTela::NotaAusente`], [`ErroTela::Danfse`] ou [`ErroTela::GravacaoDoArquivo`].
    pub fn danfse_da_nfse_recebida(
        &self,
        config: &Config,
        chave: &str,
    ) -> Result<PathBuf, ErroTela> {
        let notas = Self::notas_da_pasta(config)?;
        Self::consta(&notas, chave)?;
        let pdf = app::danfse(&notas, chave, config.danfse.canhoto)
            .map_err(|e| ErroTela::Danfse(frase(&e.mensagem())))?;
        app::guardar_danfse(&notas, chave, &pdf).map_err(|_| ErroTela::GravacaoDoArquivo)
    }

    /// Onde esta o XML guardado de uma nota recebida (para "Mostrar na pasta").
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`], [`ErroTela::NotaAusente`] ou [`ErroTela::XmlAusente`].
    pub fn caminho_do_xml_nfse_recebida(
        &self,
        config: &Config,
        chave: &str,
    ) -> Result<PathBuf, ErroTela> {
        let notas = Self::notas_da_pasta(config)?;
        Self::consta(&notas, chave)?;
        let caminho = app::mostrar(&notas, chave)
            .map_err(|_| ErroTela::LeituraDaPasta)?
            .arquivo;
        if caminho.is_file() {
            Ok(caminho)
        } else {
            Err(ErroTela::XmlAusente)
        }
    }

    /// Abre o certificado e reune o que a busca precisa (o mesmo da emissao da NFS-e).
    ///
    /// # Errors
    ///
    /// Os de [`Servicos::preparar_emissao`].
    pub fn preparar_nfse_recebidas(
        &self,
        config: &Config,
        digitada: Option<&rustnf_app::segredo::Segredo>,
    ) -> Result<Preparo, ErroTela> {
        self.preparar_emissao(config, digitada)
    }
}

/// As chaves da lista; `None` se a lista nao abre (sem ela nao se sabe quais sao novas).
fn chaves(notas: &Notas) -> Option<BTreeSet<String>> {
    app::listar(notas, &FiltroRecebidas::default())
        .ok()
        .map(|v| v.into_iter().map(|r| r.chave).collect())
}

/// "Buscar notas novas": a distribuicao de DF-e do ADN, do ultimo NSU ate o fim da fila. A biblioteca decide o proximo NSU e
/// QUANDO ESPERAR; antes da hora nenhuma chamada sai. So' le: nenhum evento e' registrado.
pub async fn buscar_nfse_recebidas(
    fabrica: Arc<dyn FabricaDeEmissor>,
    preparo: Preparo,
    config: Config,
) -> DesfechoBuscaNfse {
    let recusado = |e: ErroTela| DesfechoBuscaNfse::Recusado { texto: e.texto() };
    let emissor = match fabrica.criar(preparo) {
        Ok(e) => e,
        Err(e) => return recusado(e),
    };
    let notas = match Servicos::notas_da_pasta(&config) {
        Ok(n) => n,
        Err(e) => return recusado(e),
    };
    let antes = chaves(&notas);
    let r = app::sincronizar(&*emissor, &notas, &config.emitente, None).await;
    // lista que nao abriu antes ou depois: zero (a lista vazia por falha fazia todas contarem como novas)
    let novas = match (antes, chaves(&notas)) {
        (Some(a), Some(d)) => d.difference(&a).count(),
        _ => 0,
    };
    DesfechoBuscaNfse::da_busca(r, novas)
}
