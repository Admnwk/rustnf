// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A emissao da NF-e fora da tela: o contexto do assistente (regime, UF, proximo numero), a conferencia do pedido, o
//! envio, a contingencia EPEC, o rascunho e a procura do cliente ja usado. Tudo que fala com a
//! SEFAZ passa pela camada de aplicacao (`rustnf_app::nfe`), a mesma da linha de comando; aqui so' se monta o cliente,
//! se abre o certificado e se traduz o resultado em tipos da tela. Tudo bloqueia (disco) ou fala com a rede: quem chama
//! roda fora da linha da tela. Nenhum teste toca a rede, o cofre nem a pasta do usuario.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustnf_app::config::Config;
use rustnf_app::erro::Erro;
use rustnf_app::nfe::{self as app};
use rustnf_app::notas::nfe::{ambiente_de, NotasNfe, Situacao};
use rustnf_app::notas::ErroNotas;
use serde_json::Value;

use super::nfe::{montar, Sessao};
use super::{ErroTela, FabricaNfe, Preparo, Servicos};
use crate::modelo::nfe_emissao::{
    conferencia, erros_da_recusa, por_que_nao_ha_epec, ConferenciaNfe, DesfechoNfeEmissao,
    XML_DE_OUTRO,
};
use crate::modelo::nfe_guia::DIAS_DA_PREVISAO;
use crate::modelo::nfe_modelo::{miolo, nao_se_abre, ClienteConhecido, ModeloNfe};
use crate::modelo::nfe_nova::{pedido, ContextoNfe, PendenciaNfe};
use crate::modelo::nfe_rascunho::{self, Rascunho};

/// Sem montar a nota de novo nao ha como saber se a correcao sairia igual a ela.
const NAO_MONTA: &str = "Esta nota não se monta de novo com a configuração e as regras de agora, e a correção poderia sair diferente, com a mesma chave. Confira as Configurações, ou corrija-a pela linha de comando ou pela API, com o mesmo número e a mesma série.";

/// Le o arquivo da pasta de notas ate o limite; `None` se nao existe, nao le ou passa do limite.
fn ler_arquivo(pasta: &str, nome: &str, limite: u64) -> Option<Vec<u8>> {
    let pasta = pasta.trim();
    if pasta.is_empty() {
        return None;
    }
    let arquivo = std::fs::File::open(Path::new(pasta).join(nome)).ok()?;
    let mut bytes = Vec::new();
    arquivo.take(limite + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limite).then_some(bytes)
}

impl Servicos {
    /// O dia do `dhEmi` de uma nota emitida agora: na UF do emitente e com a folga do relogio, que nos primeiros segundos do dia
    /// ainda e' a vespera.
    #[must_use]
    pub fn hoje_na_uf(&self, config: &Config) -> chrono::NaiveDate {
        let fuso = rustnf::nfse::base::fuso_da_sigla(&config.nfe.uf);
        let folga = chrono::Duration::seconds(i64::from(config.sefin.folga_relogio_s));
        (self.agora() - folga).with_timezone(&fuso).date_naive()
    }

    /// O que o assistente da NF-e precisa da configuracao e do relogio: regime, UF, o regime do PIS e da COFINS, hoje (na
    /// UF) e o proximo numero da serie (so' para a fatura: quem numera de verdade e' a pasta de notas).
    #[must_use]
    pub fn contexto_da_nfe(&self, config: &Config) -> ContextoNfe {
        let hoje = self.hoje_na_uf(config);
        let serie = if config.nfe.serie.trim().is_empty() {
            "1"
        } else {
            config.nfe.serie.trim()
        };
        let numero = self
            .notas_nfe(config)
            .ok()
            .and_then(|n| {
                n.proximo_numero(ambiente_de(&config.nfe.ambiente), serie)
                    .ok()
            })
            .unwrap_or(1);
        ContextoNfe::de_config(config, hoje, numero)
    }

    /// Quantas notas da pasta estao sem resposta (pendentes ou em contingencia): enquanto houver, outra nota para a mesma
    /// venda seria uma nota gemea.
    #[must_use]
    pub fn pendentes_nfe(&self, config: &Config) -> usize {
        self.notas_nfe(config)
            .and_then(|n| n.listar().map_err(|_| ErroTela::LeituraDaPasta))
            .map_or(0, |l| {
                l.iter()
                    .filter(|r| matches!(r.situacao, Situacao::Pendente | Situacao::Epec))
                    .count()
            })
    }

    // ---------------------------------------------------------------- rascunho

    /// Le o rascunho da Nova NF-e. Sem pasta, sem arquivo, ilegivel ou de outra versao: `None`.
    #[must_use]
    pub fn ler_rascunho_nfe(&self, config: &Config) -> Option<Rascunho> {
        let bytes = ler_arquivo(
            &config.notas.pasta,
            nfe_rascunho::ARQUIVO,
            nfe_rascunho::LIMITE,
        )?;
        nfe_rascunho::decodificar(&bytes)
    }

    /// Grava o rascunho da Nova NF-e, de forma atomica.
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`] se nao ha pasta ou nao foi possivel gravar.
    pub fn gravar_rascunho_nfe(
        &self,
        config: &Config,
        rascunho: &Rascunho,
    ) -> Result<(), ErroTela> {
        let pasta = config.notas.pasta.trim();
        if pasta.is_empty() {
            return Err(ErroTela::Pasta);
        }
        rustnf_app::atomico::gravar(
            &Path::new(pasta).join(nfe_rascunho::ARQUIVO),
            &nfe_rascunho::codificar(rascunho),
        )
        .map_err(|_| ErroTela::Pasta)
    }

    /// Apaga o rascunho da Nova NF-e (nao e' erro se ele nao existe).
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`]: o rascunho continua na pasta.
    pub fn apagar_rascunho_nfe(&self, config: &Config) -> Result<(), ErroTela> {
        super::apagar_o_arquivo_do_rascunho(config, nfe_rascunho::ARQUIVO)
    }

    // ---------------------------------------------------------------- cliente ja usado e nota como modelo

    /// O cliente da NF-e mais recente (qualquer situacao em que o XML guardado exista) para o documento, ou `None`.
    #[must_use]
    pub fn cliente_conhecido_nfe(
        &self,
        config: &Config,
        documento: &str,
    ) -> Option<ClienteConhecido> {
        let notas = self.notas_nfe(config).ok()?;
        let doc: String = documento
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        for r in notas.listar().ok()? {
            if r.destinatario_documento.trim() != doc || matches!(r.situacao, Situacao::Pendente) {
                continue;
            }
            let Ok(xml) = notas.ler_xml(&r.chave) else {
                continue;
            };
            if let Some(c) = rustnf::nfe::ler(xml.as_bytes())
                .ok()
                .and_then(|n| ClienteConhecido::da_nfe(&n))
            {
                return Some(c);
            }
        }
        None
    }

    /// A NF-e da pasta como assistente ("Usar como modelo").
    ///
    /// # Errors
    ///
    /// [`ErroTela::Pasta`], [`ErroTela::NotaAusente`] ou [`ErroTela::XmlAusente`] (a nota sem XML legivel nao serve de
    /// modelo).
    pub fn modelo_da_nfe(&self, config: &Config, chave: &str) -> Result<ModeloNfe, ErroTela> {
        let notas = self.notas_nfe(config)?;
        notas.registro(chave).map_err(ErroTela::do_registro)?;
        let xml = notas.ler_xml(chave).map_err(|e| match e {
            ErroNotas::OutroConteudo => ErroTela::Valor(XML_DE_OUTRO.into()),
            _ => ErroTela::XmlAusente,
        })?;
        let nfe = rustnf::nfe::ler(xml.as_bytes()).map_err(|_| ErroTela::XmlAusente)?;
        Ok(ModeloNfe::da_nfe(&nfe, config.nfe.crt))
    }

    /// A NF-e em EPEC que a SEFAZ recusou, no assistente, para sair corrigida com a mesma chave.
    ///
    /// # Errors
    ///
    /// [`ErroTela::NotaAusente`]; [`ErroTela::Valor`] se ela e' do outro ambiente, nao espera mais correcao ou o arquivo dela nao
    /// se le.
    pub fn correcao_da_nfe(&self, config: &Config, chave: &str) -> Result<ModeloNfe, ErroTela> {
        let notas = self.notas_nfe(config)?;
        let registro = notas.registro(chave).map_err(ErroTela::do_registro)?;
        if ambiente_de(&registro.ambiente) != ambiente_de(&config.nfe.ambiente) {
            return Err(ErroTela::Valor(
                "Esta nota é do outro ambiente (teste ou produção): volte a ele em Configurações para corrigi-la.".into(),
            ));
        }
        if !registro.corrigivel() {
            return Err(ErroTela::Valor(
                "Esta nota não está mais recusada: atualize a lista.".into(),
            ));
        }
        let ilegivel = || {
            ErroTela::Valor(
                "O arquivo desta nota não está na pasta de notas ou não se lê: sem ele não há como corrigi-la com a mesma chave.".into(),
            )
        };
        let xml = notas.ler_xml(chave).map_err(|_| ilegivel())?;
        let nfe = rustnf::nfe::ler(xml.as_bytes()).map_err(|_| ilegivel())?;
        let m = ModeloNfe::da_recusada(&nfe, &registro, config.nfe.crt).map_err(ErroTela::Valor)?;
        match self.sem_editar(config, &notas, &m) {
            Ok(nova) if nova == miolo(&xml) => Ok(m),
            Ok(_) => Err(ErroTela::Valor(nao_se_abre(
                "tem valores que o assistente preencheria de outro jeito",
            ))),
            Err(motivo) => Err(ErroTela::Valor(format!("{NAO_MONTA} O motivo: {motivo}"))),
        }
    }

    /// O [`miolo`] da nota que a correcao `m` mandaria sem ninguem editar nada, ou por que ela nao monta assim.
    fn sem_editar(
        &self,
        config: &Config,
        notas: &NotasNfe,
        m: &ModeloNfe,
    ) -> Result<String, String> {
        let mut d = m.dados.clone();
        // em homologacao a montagem poe o texto de teste no lugar dos dois
        for vazio in (d.itens.iter_mut().map(|i| &mut i.descricao)).chain([&mut d.nome]) {
            if vazio.is_empty() {
                *vazio = "TESTE".into();
            }
        }
        let motivo = |p: Vec<PendenciaNfe>| {
            let textos: Vec<String> = p.into_iter().map(|p| p.mensagem).collect();
            textos.join(" ")
        };
        let p = pedido(&d, &self.contexto_da_nfe(config)).map_err(motivo)?;
        let nova = app::montar_pedido(config, Some(notas), p, true)
            .map_err(|e| motivo(erros_da_recusa(&e)))?;
        Ok(miolo(&nova.xml))
    }

    // ---------------------------------------------------------------- conferencia (sem rede)

    /// Confere o pedido pela camada de aplicacao (as regras do leiaute e da SEFAZ), sem rede e sem gastar numero.
    #[must_use]
    pub fn conferir_pedido_nfe(&self, config: &Config, pedido: Value) -> ConferenciaNfe {
        let notas = self.notas_nfe(config).ok();
        conferencia(app::montar_pedido(
            config,
            notas.as_ref(),
            pedido.clone(),
            true,
        ))
        .com_previsao(|| {
            app::previsao_do_pedido(config, notas.as_ref(), pedido, true, DIAS_DA_PREVISAO)
        })
    }
}

/// Emite a NF-e: o pedido e' completado, conferido, assinado, GRAVADO como pendente e so' entao enviado. O que a SEFAZ
/// responde (autorizada, rejeitada, sem resposta, servico parado) volta como tipo da tela.
pub async fn emitir_nfe(
    fabrica: Arc<dyn FabricaNfe>,
    preparo: Preparo,
    config: Config,
    pedido: Value,
    venda: &str,
) -> DesfechoNfeEmissao {
    let pasta = PathBuf::from(config.notas.pasta.trim());
    let s: Sessao = match montar(&fabrica, preparo, config) {
        Ok(s) => s,
        Err(e) => return recusada(&e),
    };
    let r = uma_vez(&pasta, venda, app::emitir(&s.contexto(), pedido, true)).await;
    DesfechoNfeEmissao::de(r)
}

/// Uma nota por venda (`rustnf_app::idempotencia`): a venda que ja tem NF-e na pasta nao ganha outra, e o novo envio e' recusado
/// nomeando a nota. O corpo da chave e' a venda, nao o pedido: corrigida depois de uma rejeicao, ela segue sendo a mesma. O EPEC
/// usa a mesma chave que o envio comum.
async fn uma_vez<R>(
    pasta: &Path,
    venda: &str,
    trabalho: impl std::future::Future<Output = Result<R, Erro>>,
) -> Result<R, Erro> {
    rustnf_app::idempotencia::com_chave(
        (!pasta.as_os_str().is_empty()).then_some(pasta),
        Some(venda),
        rustnf_app::agente::Acao::EmitirNfe.nome(),
        &serde_json::json!({ "venda": venda }),
        trabalho,
    )
    .await
}

/// Transmite, corrigida, a NF-e em EPEC `chave` que a SEFAZ recusou. Se ela nao espera mais correcao, nada sai.
pub async fn corrigir_nfe_em_epec(
    fabrica: Arc<dyn FabricaNfe>,
    preparo: Preparo,
    config: Config,
    pedido: Value,
    chave: String,
) -> DesfechoNfeEmissao {
    let s: Sessao = match montar(&fabrica, preparo, config) {
        Ok(s) => s,
        Err(e) => return recusada(&e),
    };
    DesfechoNfeEmissao::de(app::corrigir_em_epec(&s.contexto(), pedido, true, &chave).await)
}

/// Emite em contingencia EPEC. Antes de qualquer coisa confere que nao ha nota sem resposta na pasta: o EPEC e' OUTRA
/// nota (outro numero, outra chave), e com uma pendente ela seria gemea da primeira, que a SEFAZ pode ja ter recebido. Com
/// `substitui` (a chave da pendente DESTA venda) ele sai no lugar dela, e as duas ficam ligadas na pasta.
pub async fn epec_nfe(
    fabrica: Arc<dyn FabricaNfe>,
    preparo: Preparo,
    config: Config,
    pedido: Value,
    pendentes: usize,
    substitui: Option<String>,
    venda: &str,
) -> DesfechoNfeEmissao {
    if pendentes > 0 && substitui.is_none() {
        return DesfechoNfeEmissao::Recusada {
            pendencias: vec![PendenciaNfe {
                passo: crate::modelo::nfe_nova::PassoNfe::Conferir,
                item: None,
                mensagem: por_que_nao_ha_epec(pendentes),
                como_resolver: "Use Retomar (Notas, aba NF-e) e volte aqui.".into(),
            }],
        };
    }
    let pasta = PathBuf::from(config.notas.pasta.trim());
    let s: Sessao = match montar(&fabrica, preparo, config) {
        Ok(s) => s,
        Err(e) => return recusada(&e),
    };
    let contexto = s.contexto();
    let epec = app::epec_substituindo(&contexto, pedido, true, substitui.as_deref());
    // no lugar da pendente, a chave da venda segue com ela: outro envio comum continua recusado
    let r = if substitui.is_some() {
        epec.await
    } else {
        uma_vez(&pasta, venda, epec).await
    };
    DesfechoNfeEmissao::do_epec(r.map(|e| e.registrado))
}

fn recusada(e: &ErroTela) -> DesfechoNfeEmissao {
    DesfechoNfeEmissao::Recusada {
        pendencias: vec![PendenciaNfe {
            passo: crate::modelo::nfe_nova::PassoNfe::Conferir,
            item: None,
            mensagem: e.texto(),
            como_resolver: "Resolva isso e envie de novo: nada saiu da sua maquina.".into(),
        }],
    }
}
