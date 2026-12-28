// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os pedidos do assistente de ensaio: a pasta de ensaio ganha pedidos criados pela PROPRIA camada de aplicacao
//! (`rustnf_app::agente`, a mesma que o servidor e o `rustnf mcp` usam ao preparar um pedido), com a previa que ela monta e as
//! linhas do registro que ela grava. Uma NFS-e em producao restrita, uma NF-e em producao (o destaque "vale de verdade"), um
//! cancelamento, um pedido ja confirmado, um recusado, um expirado e um que estoura o limite de R$ 1.000,00 por nota. A
//! NF-e so' entra com a `[nfe].uf` configurada. Confirmar na janela usa o emissor de demonstracao: autoriza sem rede.

use chrono::{DateTime, Duration, Utc};
use rustnf_app::agente::{self, Acao, Quem};
use rustnf_app::aguardando::{Armazem, Novo, Origem};
use rustnf_app::config::Config;
use rustnf_app::notas::Notas;
use rustnf_app::trilha::{Desfecho, Solicitante};
use serde_json::{json, Value};

use crate::demonstracao_nfe::pedido as pedido_nfe;
use crate::modelo::nota::{CampoNota, DadosNota};
use crate::modelo::pedido::{montar_pedido, Contexto};
use crate::servicos::MotorDaJanela;

/// O que o assistente de teste pediu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoteiroAguardando {
    /// Os pedidos de ensaio (o padrao).
    #[default]
    Normal,
    /// Nenhum pedido: a tela mostra o estado vazio.
    Vazio,
}

/// O roteiro de `--aguardando`.
#[must_use]
pub fn roteiro_aguardando_do_nome(nome: &str) -> Option<RoteiroAguardando> {
    match nome {
        "normal" => Some(RoteiroAguardando::Normal),
        "vazio" => Some(RoteiroAguardando::Vazio),
        _ => None,
    }
}

/// O teto por nota que a demonstracao configura quando o arquivo de ensaio nao tem limite.
pub const LIMITE_DA_DEMONSTRACAO: &str = "1000,00";

/// Poe na configuracao o teto por nota da demonstracao quando ela nao tem limite nenhum. Diz se mudou (quem chama grava o
/// arquivo de ensaio): sem o teto, o pedido "acima do limite" nao teria o que estourar.
pub fn com_o_limite_da_demonstracao(config: &mut Config) -> bool {
    let sem_limite = config.limites.valor_maximo_nota.trim().is_empty()
        && config.limites.valor_maximo_dia.trim().is_empty()
        && config.limites.notas_maximo_dia.is_none();
    if sem_limite {
        config.limites.valor_maximo_nota = LIMITE_DA_DEMONSTRACAO.into();
    }
    sem_limite
}

/// Os ids dos pedidos semeados (vazios os que nao puderam ser criados).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PedidosDoEnsaio {
    /// A NFS-e em producao restrita, esperando.
    pub nfse_restrita: String,
    /// A NF-e em producao, esperando.
    pub nfe_producao: String,
    /// O cancelamento de uma NFS-e, esperando.
    pub cancelamento: String,
    /// Ja confirmado.
    pub confirmado: String,
    /// Ja recusado.
    pub recusado: String,
    /// Passou da validade.
    pub expirado: String,
    /// Estoura o limite por nota.
    pub acima_do_limite: String,
}

fn dados_da_nfse(hoje: &str, tomador: (&str, &str), descricao: &str, valor: &str) -> DadosNota {
    let mut d = DadosNota::novo(hoje);
    for (campo, texto) in [
        (CampoNota::TomadorDocumento, tomador.0),
        (CampoNota::TomadorNome, tomador.1),
        (CampoNota::EnderecoCep, "01310100"),
        (CampoNota::EnderecoLogradouro, "Avenida de Ensaio"),
        (CampoNota::EnderecoNumero, "100"),
        (CampoNota::EnderecoBairro, "Centro"),
        (CampoNota::EnderecoMunicipio, "3550308"),
        (CampoNota::Ctribnac, "140101"),
        (CampoNota::Descricao, descricao),
        (CampoNota::ValorServico, valor),
        (CampoNota::PercentualSn, "4,5"),
    ] {
        d.definir(campo, texto);
    }
    d.ibscbs_ativo = false;
    d
}

fn pedido_da_nfse(
    config: &Config,
    agora: DateTime<Utc>,
    tomador: (&str, &str),
    servico: (&str, &str),
) -> Value {
    // o dia de Brasilia, como o dhEmi: em UTC, das 21h a meia-noite a competencia cairia no dia seguinte (E0015)
    let hoje = agora
        .with_timezone(&rustnf::nfse::base::brasilia())
        .format("%d/%m/%Y")
        .to_string();
    let ctx = Contexto::de_config(config, agora);
    montar_pedido(&dados_da_nfse(&hoje, tomador, servico.0, servico.1), &ctx)
}

/// A chave de uma NFS-e que a pasta ja tem; sem nenhuma, uma chave de ensaio que confere.
fn chave_para_cancelar(config: &Config, pasta: &str) -> Result<String, String> {
    if let Some(r) = Notas::abrir(pasta)
        .and_then(|n| n.listar())
        .map_err(|_| "a pasta de notas nao le")?
        .into_iter()
        .find(|r| !r.chave.is_empty())
    {
        return Ok(r.chave);
    }
    let documento = if config.emitente.cnpj.trim().is_empty() {
        config.emitente.cpf.trim()
    } else {
        config.emitente.cnpj.trim()
    };
    rustnf::chave_dfe::montar_nfse(3_550_308, documento, 42, "2611", Some(1), 2)
        .map_err(|e| e.to_string())
}

/// Semeia a pasta de ensaio com os pedidos do assistente. Pasta que ja tem pedido fica como esta (a demonstracao nao os
/// repete a cada abertura).
///
/// # Errors
///
/// A frase do que falhou (configuracao incompleta, pasta que nao abre...).
pub fn semear_aguardando(
    config: &Config,
    roteiro: RoteiroAguardando,
    agora: DateTime<Utc>,
) -> Result<PedidosDoEnsaio, String> {
    let mut ids = PedidosDoEnsaio::default();
    if roteiro == RoteiroAguardando::Vazio {
        return Ok(ids);
    }
    let pasta = config.notas.pasta.trim().to_string();
    let armazem = Armazem::abrir(&pasta);
    if !armazem
        .listar(agora)
        .map_err(|_| "a pasta de pedidos nao le")?
        .0
        .is_empty()
    {
        return Ok(ids);
    }
    // o ambiente de cada pedido e' o do documento: a NFS-e de ensaio e' restrita; a NF-e, em producao
    let mut para_a_nfse = config.clone();
    para_a_nfse.sefin.ambiente = "restrita".into();
    para_a_nfse.nfe.ambiente = "producao".into();
    com_o_limite_da_demonstracao(&mut para_a_nfse);
    let motor = MotorDaJanela::so_a_pasta(para_a_nfse.clone()).map_err(|e| e.texto())?;
    let assistente = Quem {
        face: rustnf_app::trilha::Face::Mcp,
        perfil: "preparar",
        solicitante: Solicitante::declarado("assistente de ensaio"),
        acima_do_limite: false,
        transporte: Some("stdio"),
    };
    let pessoa = Quem::janela(Solicitante::declarado("operador do ensaio"));
    // um pedido como o assistente o faz: previa, limites e as duas linhas do registro (a intencao e o desfecho)
    let pedir = |acao: Acao, args: Value, atras: Duration| -> Result<String, String> {
        let mut previa =
            agente::previa_do_pedido(&motor, acao, &args).map_err(|e| e.to_string())?;
        agente::anotar_limites(&motor, &mut previa);
        let mut linha = assistente.linha(acao.nome());
        if let Some(v) = previa.valor {
            linha = linha.com_valor(rustnf_app::limites::reais(v));
        }
        agente::registrar(&motor, &linha).map_err(|e| e.to_string())?;
        let id = if atras == Duration::zero() {
            agente::guardar(&motor, &assistente, acao, args, previa)
                .map_err(|e| e.to_string())?
                .0
                .id
        } else {
            // um pedido de dias atras: a aplicacao o cria no instante dado e ele ja nasce vencido
            armazem
                .criar(
                    Novo {
                        acao: acao.nome().into(),
                        argumentos: args,
                        ambiente: previa.ambiente,
                        emissor: previa.emissor,
                        previa: previa.corpo,
                        pediu: Origem {
                            face: assistente.face.texto().into(),
                            perfil: assistente.perfil.into(),
                            solicitante: assistente.solicitante.nome.clone(),
                        },
                    },
                    para_a_nfse.agente.validade_horas,
                    agora - atras,
                )
                .map_err(|e| e.to_string())?
                .id
        };
        agente::registrar_desfecho(
            &motor,
            &linha.com_alvo(&id).desfecho(Utc::now(), Desfecho::Ok, None),
        );
        Ok(id)
    };
    let cliente_a = ("52998224725", "Maria de Ensaio");
    let cliente_b = ("12345678909", "Joao de Ensaio");
    ids.nfse_restrita = pedir(
        Acao::EmitirNfse,
        pedido_da_nfse(
            config,
            agora,
            cliente_a,
            ("Revisao geral do equipamento", "450,00"),
        ),
        Duration::zero(),
    )?;
    ids.acima_do_limite = pedir(
        Acao::EmitirNfse,
        pedido_da_nfse(
            config,
            agora,
            cliente_b,
            ("Manutencao mensal do contrato", "1500,00"),
        ),
        Duration::zero(),
    )?;
    let chave = chave_para_cancelar(config, &pasta)?;
    ids.cancelamento = pedir(
        Acao::CancelarNfse,
        json!({"chave": chave, "motivo": "1", "justificativa": "Servico cobrado em duplicidade"}),
        Duration::zero(),
    )?;
    if !config.nfe.uf.trim().is_empty() {
        ids.nfe_producao = pedir(
            Acao::EmitirNfe,
            json!({"pedido": pedido_nfe(0, ("52998224725", "MARIA DE ENSAIO"), ("Cafe torrado 500g", 4, 1590)), "estrito": true}),
            Duration::zero(),
        )?;
    }
    // um ja confirmado e um recusado, pelo mesmo caminho que a janela usa ao decidir
    ids.confirmado = pedir(
        Acao::EmitirNfse,
        pedido_da_nfse(
            config,
            agora,
            cliente_a,
            ("Instalacao de software", "300,00"),
        ),
        Duration::zero(),
    )?;
    armazem
        .reservar(&ids.confirmado, &pessoa.solicitante.nome, true, agora)
        .map_err(|e| e.to_string())?;
    armazem
        .concluir(
            &ids.confirmado,
            json!({"status": "autorizada", "chave": chave_para_cancelar(config, &pasta)?}),
            Some("ensaio".into()),
        )
        .map_err(|e| e.to_string())?;
    ids.recusado = pedir(
        Acao::EmitirNfse,
        pedido_da_nfse(config, agora, cliente_b, ("Consultoria avulsa", "800,00")),
        Duration::zero(),
    )?;
    agente::recusar(&motor, &pessoa, &ids.recusado, "O valor nao era esse")
        .map_err(|e| e.to_string())?;
    ids.expirado = pedir(
        Acao::EmitirNfse,
        pedido_da_nfse(
            config,
            agora,
            cliente_a,
            ("Servico pedido ha dias", "120,00"),
        ),
        Duration::days(3),
    )?;
    Ok(ids)
}
