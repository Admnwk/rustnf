// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que as telas Notas, Consultar e Cancelar pedem ao mundo: ler a pasta de notas, abrir o XML guardado, gerar e
//! guardar o DANFSe, guardar uma nota consultada, e as tres chamadas ao emissor (cancelar, conferir o cancelamento e
//! consultar). Tudo bloqueia (disco, PDF) ou fala com a rede: quem chama roda fora da linha da tela. Os testes usam
//! o emissor de demonstracao e uma pasta temporaria.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustnf_app::config::Config;
use rustnf_app::emissao::consultar_completa;
use rustnf_app::notas::{
    selecionar_mes_em, EmTeste, Exportadas, Notas, Por, Registro, ResumoDoPacote, SelecaoDoMes,
    Situacao,
};
use rustnf_app::nucleo::gerar_danfse;
use rustnf_app::pedido::cancelar_pedido_completo;

use super::{ErroTela, FabricaDeEmissor, Preparo, Servicos};
use crate::modelo::ambiente::Ambiente;
use crate::modelo::cancelamento::DesfechoDoCancelamento;
use crate::modelo::consulta::{DesfechoDaConsulta, NotaConsultada};
use crate::modelo::detalhe::LeituraDoXml;
use crate::modelo::mascara::frase;
use crate::modelo::tomador::TomadorConhecido;
use rustnf::nfse::leitura::ler_nfse;

/// O que se pede ao sistema para fazer com um arquivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// Abrir no programa padrao (o leitor de PDF).
    Abrir,
    /// Mostrar o arquivo na pasta, no explorador de arquivos.
    Mostrar,
}

/// Quem abre arquivos no sistema. Os programas externos so' abrem pela tela (o GPUI e' quem sabe fazer isso no
/// Windows); este servico decide SE a tela deve pedir, para os testes trocarem por um que anota o pedido e nao abre
/// nada.
pub trait AbrirArquivos: Send + Sync {
    /// A tela deve pedir ao sistema que faca `destino` com `caminho`? O de verdade diz que sim; o dos testes anota o
    /// pedido e diz que nao.
    fn pedir(&self, destino: Destino, caminho: &Path) -> bool;
}

/// O de verdade: a tela pede ao sistema.
#[derive(Debug, Clone, Copy, Default)]
pub struct DoSistema;

impl AbrirArquivos for DoSistema {
    fn pedir(&self, _destino: Destino, _caminho: &Path) -> bool {
        true
    }
}

/// O que [`Servicos::exportar_notas`] fez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotasExportadas {
    /// Os XML copiados, e as notas que foram na lista sem o arquivo.
    pub feito: Exportadas,
    /// Quantas notas de teste havia na lista: fora da exportacao em producao, dentro em teste.
    pub de_teste: usize,
    /// Em producao, quantas foram sem se saber se sao de teste: o XML nao se leu ou nao diz o ambiente.
    pub sem_ambiente: usize,
    /// O nome da lista em CSV.
    pub lista: String,
}

/// Uma nota da pasta, com o que se leu do XML guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotaDaPasta {
    /// A linha do indice.
    pub registro: Registro,
    /// O que a leitura do XML deu.
    pub leitura: LeituraDoXml,
}

impl Servicos {
    /// Troca quem abre arquivos no sistema (os testes).
    #[must_use]
    pub fn com_abridor(mut self, abridor: Arc<dyn AbrirArquivos>) -> Self {
        self.abridor = abridor;
        self
    }

    /// Quem abre arquivos no sistema.
    #[must_use]
    pub fn abridor(&self) -> Arc<dyn AbrirArquivos> {
        Arc::clone(&self.abridor)
    }

    fn notas_da(&self, config: &Config) -> Result<Notas, ErroTela> {
        Notas::abrir(config.notas.pasta.trim()).map_err(|_| ErroTela::Pasta)
    }

    /// As notas do indice da pasta, da mais recente para a mais antiga.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::LeituraDaPasta`].
    pub fn listar_notas(&self, config: &Config) -> Result<Vec<Registro>, ErroTela> {
        self.notas_da(config)?
            .listar()
            .map_err(|_| ErroTela::LeituraDaPasta)
    }

    /// As DPS enviadas que ficaram sem resposta da Sefin, em palavras; `None` = ha anotacao que nao se le, e a tela o diz.
    #[must_use]
    pub fn dps_sem_resposta(&self, config: &Config) -> Option<Vec<String>> {
        // CALADO-OK: o `None` vira o aviso de `texto_sem_resposta`
        let anotadas = self.notas_da(config).ok()?.sem_resposta().ok()?;
        Some(anotadas.iter().map(|s| s.frase()).collect())
    }

    /// As chaves das notas de `registros` emitidas em ambiente de testes. O ambiente vem do XML de cada uma e nao muda: so' se
    /// le o que a janela ainda nao leu.
    #[must_use]
    pub fn notas_de_teste(&self, config: &Config, registros: &[Registro]) -> HashSet<String> {
        let Ok(notas) = self.notas_da(config) else {
            return HashSet::new();
        };
        let mut lidas = self
            .ambiente_das_notas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registros
            .iter()
            .filter(|r| {
                if let Some(de_teste) = lidas.get(&r.chave) {
                    return *de_teste;
                }
                // so' o que se leu fica guardado: o XML fora do lugar agora pode voltar
                match notas.ambiente_de_teste(r) {
                    Some(de_teste) => *lidas.entry(r.chave.clone()).or_insert(de_teste),
                    None => false,
                }
            })
            .map(|r| r.chave.clone())
            .collect()
    }

    /// A nota da pasta com o que o XML guardado traz. XML ausente ou ilegivel nao e' erro: a leitura diz isso.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`], [`ErroTela::LeituraDaPasta`] ou [`ErroTela::NotaAusente`] (a chave nao consta do indice).
    pub fn ler_nota(&self, config: &Config, chave: &str) -> Result<NotaDaPasta, ErroTela> {
        let notas = self.notas_da(config)?;
        let registro = notas
            .listar()
            .map_err(|_| ErroTela::LeituraDaPasta)?
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroTela::NotaAusente)?;
        let xml = notas.ler_xml(chave).ok();
        let leitura = LeituraDoXml::do_xml(xml.as_deref(), registro.situacao);
        Ok(NotaDaPasta { registro, leitura })
    }

    /// "Exportar a lista": copia para `destino` o XML de cada nota de `registros` e grava la a lista delas em CSV
    /// (`notas.csv`). Nada sai da pasta de notas. Com o programa em producao, as notas de TESTE da pasta ficam de fora (quem
    /// recebe a lista e' o contador), e a nota que nao diz o ambiente vai, contada a' parte.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::GravacaoDoArquivo`].
    pub fn exportar_notas(
        &self,
        config: &Config,
        registros: &[Registro],
        destino: &Path,
    ) -> Result<NotasExportadas, ErroTela> {
        let teste = self.notas_de_teste(config, registros);
        let em_producao = Ambiente::de_config(&config.sefin.ambiente) == Ambiente::Producao;
        let vao: Vec<Registro> = registros
            .iter()
            .filter(|r| !(em_producao && teste.contains(&r.chave)))
            .cloned()
            .collect();
        if vao.is_empty() {
            return Err(ErroTela::Valor(
                "Todas as notas desta lista são de teste, sem valor fiscal: nada foi exportado."
                    .into(),
            ));
        }
        // a lista de outro mes que ja' esta' na pasta escolhida nao se troca
        let (feito, lista) = self
            .notas_da(config)?
            .exportar_sem_trocar_a_lista(&vao, destino)
            .map_err(|_| ErroTela::GravacaoDoArquivo)?;
        let sem_ambiente = if em_producao {
            self.sem_ambiente(&vao, &feito)
        } else {
            0
        };
        Ok(NotasExportadas {
            feito,
            de_teste: teste.len(),
            sem_ambiente,
            lista,
        })
    }

    /// Das notas exportadas com o XML, as que ele nao diz se sao de teste (nao se leu, ou nao traz o ambiente).
    fn sem_ambiente(&self, vao: &[Registro], feito: &Exportadas) -> usize {
        // `notas_de_teste` ja' leu cada uma e guardou o que achou
        let lidas = self
            .ambiente_das_notas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        vao.iter()
            .filter(|r| !lidas.contains_key(&r.chave) && !feito.sem_xml.contains(&r.chave))
            .count()
    }

    /// O que o pacote do mes `mes` (`AAAA-MM`) teria: as notas dos tres modelos, as NFS-e pela competencia. So' le a
    /// pasta de notas; nada e' gravado.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] se a pasta nao serve; [`ErroTela::LeituraDaPasta`] se ela nao se le.
    pub fn pacote_do_mes(&self, config: &Config, mes: &str) -> Result<SelecaoDoMes, ErroTela> {
        let pasta = config.notas.pasta.trim();
        Notas::abrir(pasta).map_err(|_| ErroTela::Pasta)?;
        selecionar_mes_em(
            Path::new(pasta),
            mes,
            Por::Competencia,
            EmTeste::da_config(config),
        )
        .map_err(|_| ErroTela::LeituraDaPasta)
    }

    /// Grava em `destino` o pacote `.zip` de `selecao`. `None`: nao ha nota no mes e nenhum arquivo foi criado.
    ///
    /// # Errors
    ///
    /// [`ErroTela::GravacaoDoArquivo`] se o `.zip` nao se grava ou um arquivo da pasta nao se le.
    pub fn gravar_pacote(
        &self,
        config: &Config,
        selecao: &SelecaoDoMes,
        destino: &Path,
    ) -> Result<Option<ResumoDoPacote>, ErroTela> {
        selecao
            .gravar_zip(Path::new(config.notas.pasta.trim()), destino)
            .map_err(|_| ErroTela::GravacaoDoArquivo)
    }

    /// O tomador de documento `documento` (so' letras e digitos) pela nota mais recente dele na pasta de notas.
    /// `None`: nenhuma nota dele, ou a pasta (ou o XML) nao pode ser lida; a Nova nota so' deixa de completar.
    #[must_use]
    pub fn tomador_conhecido(&self, config: &Config, documento: &str) -> Option<TomadorConhecido> {
        let notas = self.notas_da(config).ok()?;
        let mesmo = |r: &Registro| {
            r.tomador_documento
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|c| c.to_ascii_uppercase())
                .collect::<String>()
                == documento
        };
        // a lista vem da mais recente para a mais antiga
        let registro = notas.listar().ok()?.into_iter().find(mesmo)?;
        let xml = notas.ler_xml(&registro.chave).ok()?;
        let nfse = ler_nfse(&xml).ok()?;
        Some(TomadorConhecido::da_nfse(&nfse, &registro.emissao))
    }

    /// O XML guardado de uma nota da pasta, inteiro.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::XmlAusente`].
    pub fn xml_da_nota(&self, config: &Config, chave: &str) -> Result<String, ErroTela> {
        self.notas_da(config)?
            .ler_xml(chave)
            .map_err(|_| ErroTela::XmlAusente)
    }

    /// A nota (do emitente) consta do indice da pasta.
    #[must_use]
    pub fn nota_esta_na_pasta(&self, config: &Config, chave: &str) -> bool {
        self.listar_notas(config)
            .is_ok_and(|l| l.iter().any(|r| r.chave == chave))
    }

    /// O DANFSe em PDF de um XML de NFS-e, com a marca de cancelada quando for o caso e o `[danfse] canhoto` da
    /// configuracao.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Danfse`] com a causa em frase.
    pub fn gerar_pdf(
        &self,
        config: &Config,
        xml: &str,
        situacao: Situacao,
    ) -> Result<Vec<u8>, ErroTela> {
        gerar_danfse(xml, situacao.para_danfse(), config.danfse.canhoto)
            .map_err(|e| ErroTela::Danfse(frase(&e.mensagem())))
    }

    /// Gera o DANFSe da nota da pasta e o grava ao lado do XML dela (`<chave>.pdf`, de forma atomica). O nome do
    /// arquivo sai so' da chave conferida do indice. Devolve onde ficou.
    ///
    /// # Errors
    ///
    /// [`ErroTela::NotaAusente`], [`ErroTela::XmlAusente`], [`ErroTela::Danfse`] ou
    /// [`ErroTela::GravacaoDoArquivo`].
    pub fn danfse_da_pasta(&self, config: &Config, chave: &str) -> Result<PathBuf, ErroTela> {
        let notas = self.notas_da(config)?;
        let registro = notas
            .listar()
            .map_err(|_| ErroTela::LeituraDaPasta)?
            .into_iter()
            .find(|r| r.chave == chave)
            .ok_or(ErroTela::NotaAusente)?;
        let xml = notas.ler_xml(chave).map_err(|_| ErroTela::XmlAusente)?;
        let pdf = self.gerar_pdf(config, &xml, registro.situacao)?;
        notas
            .guardar_danfse(chave, &pdf)
            .map_err(|_| ErroTela::GravacaoDoArquivo)
    }

    /// Onde esta o XML guardado de uma nota da pasta (para "Mostrar na pasta").
    ///
    /// # Errors
    ///
    /// [`ErroTela::NotaAusente`] ou [`ErroTela::XmlAusente`].
    pub fn caminho_do_xml(&self, config: &Config, chave: &str) -> Result<PathBuf, ErroTela> {
        let caminho = self
            .notas_da(config)?
            .caminho_do_xml_guardado(chave)
            .map_err(ErroTela::do_registro)?;
        if caminho.is_file() {
            Ok(caminho)
        } else {
            Err(ErroTela::XmlAusente)
        }
    }

    /// Grava bytes num arquivo escolhido pela pessoa (o "Salvar como..." do DANFSe), de forma atomica.
    ///
    /// # Errors
    ///
    /// [`ErroTela::GravacaoDoArquivo`].
    pub fn gravar_arquivo(&self, destino: &Path, bytes: &[u8]) -> Result<(), ErroTela> {
        rustnf_app::atomico::gravar(destino, bytes).map_err(|_| ErroTela::GravacaoDoArquivo)
    }

    /// Guarda na pasta de notas a nota consultada (o XML e a linha do indice) e confirma o numero da DPS dela. So' se
    /// chama para nota do emitente da configuracao.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] ou [`ErroTela::GravacaoDoArquivo`].
    pub fn guardar_consultada(
        &self,
        config: &Config,
        nota: &NotaConsultada,
    ) -> Result<(), ErroTela> {
        let notas = self.notas_da(config)?;
        notas
            .guardar(&nota.registro, &nota.xml)
            .map_err(|_| ErroTela::GravacaoDoArquivo)?;
        if let Ok(numero) = nota.registro.numero_dps.trim().parse::<u64>() {
            if !nota.registro.serie.trim().is_empty() {
                // a falha aqui nao reusa o numero: a nota ja esta no indice, e o proximo numero conta o maior
                // `numero_dps` guardado (`Notas::proximo_numero`)
                let _ = notas.confirmar_numero(nota.registro.serie.trim(), numero);
            }
        }
        Ok(())
    }
}

fn recusa_antes_de_enviar(texto: String) -> DesfechoDoCancelamento {
    DesfechoDoCancelamento::Recusado { texto }
}

/// A pasta de notas da configuracao, aberta, e se ela esta configurada e NAO abriu. Sem pasta configurada nao ha o que
/// marcar; com a pasta configurada que nao abre, o evento registrado na Sefin nao chega a nota da lista e a tela tem de
/// avisar (antes isso virava "nada a marcar" e a nota seguia autorizada na lista sem aviso).
pub(super) fn abrir_pasta(config: &Config) -> (Option<Notas>, bool) {
    let pasta = config.notas.pasta.trim();
    if pasta.is_empty() {
        return (None, false);
    }
    match Notas::abrir(pasta) {
        Ok(n) => (Some(n), false),
        Err(_) => (None, true),
    }
}

/// Pede o cancelamento da nota e devolve como terminou. Roda fora da linha da tela (`fora::rede`): monta o emissor, e
/// a camada de aplicacao marca a nota como cancelada na pasta so' quando a Sefin registrou o evento.
pub async fn cancelar_nota(
    fabrica: Arc<dyn FabricaDeEmissor>,
    preparo: Preparo,
    config: Config,
    chave: String,
    motivo: String,
    justificativa: String,
) -> DesfechoDoCancelamento {
    let emissor = match fabrica.criar(preparo) {
        Ok(e) => e,
        Err(e) => return recusa_antes_de_enviar(e.texto()),
    };
    let (notas, falhou) = abrir_pasta(&config);
    let mut c =
        cancelar_pedido_completo(&*emissor, &chave, &motivo, &justificativa, notas.as_ref()).await;
    if falhou && c.resultado.ok() {
        c.marcada = Some(false);
    }
    DesfechoDoCancelamento::de(c)
}

/// Confere na Sefin se a nota tem o cancelamento registrado (depois de um pedido sem resposta). Achando, marca a nota
/// como cancelada na pasta.
pub async fn conferir_cancelamento(
    fabrica: Arc<dyn FabricaDeEmissor>,
    preparo: Preparo,
    config: Config,
    chave: String,
) -> DesfechoDoCancelamento {
    let emissor = match fabrica.criar(preparo) {
        Ok(e) => e,
        Err(e) => return DesfechoDoCancelamento::conferencia_nao_feita(&e.texto()),
    };
    let r = emissor.cancelada(&chave).await;
    let marcada = if r.ok() {
        match abrir_pasta(&config) {
            (Some(n), _) => Some(
                n.marcar_cancelada_com_evento(&chave, &r.xml_retorno)
                    .is_ok(),
            ),
            (None, falhou) => falhou.then_some(false),
        }
    } else {
        None
    };
    DesfechoDoCancelamento::da_conferencia(&r, marcada)
}

/// Consulta a nota pela chave de acesso e devolve como terminou. Roda fora da linha da tela. A nota devolvida so'
/// vale se a chave dela for a pedida.
pub async fn consultar_nota(
    fabrica: Arc<dyn FabricaDeEmissor>,
    preparo: Preparo,
    chave: String,
) -> DesfechoDaConsulta {
    let emissor = match fabrica.criar(preparo) {
        Ok(e) => e,
        Err(e) => {
            return DesfechoDaConsulta::Recusada { texto: e.texto() };
        }
    };
    let c = consultar_completa(&*emissor, &chave).await;
    DesfechoDaConsulta::de(c, &chave)
}
