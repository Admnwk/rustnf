// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fluxo de enviar: abrir o certificado, enviar fora da tela, tratar o desfecho, retomar a nota sem resposta, verificar
//! se a SEFAZ esta no ar e emitir em contingencia (EPEC). Nada sai sem o botao; em producao, nem com ele sem a marcacao
//! "Entendo que a nota tem efeito fiscal" (sem ela, nenhuma chamada ao transporte). Sem clique duplo: com o envio em
//! curso (ou com desfecho na tela) o botao nao faz nada.

use std::sync::Arc;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, Window};
use rustnf_app::notas::nfe::Situacao;
use rustnf_app::segredo::Segredo;

use super::{Acao, EstadoDoRascunho, Etapa, EventoNovaNfe, Fase, NovaNfe};
use crate::fora;
use crate::modelo::ambiente::Ambiente;
use crate::modelo::certificado::Gravidade;
use crate::modelo::nfe_config::{ambiente_da_nfe, ResultadoSefaz};
use crate::modelo::nfe_emissao::{
    motivo_da_denegada, numero_e_serie, DesfechoNfeEmissao, OUTRO_CONTEUDO,
};
use crate::modelo::nfe_ibscbs::sem_o_cadastro;
use crate::modelo::nfe_nova::{pedido, CorrecaoNfe, PassoNfe};
use crate::modelo::nfe_produtos::Lido;
use crate::modelo::nfe_rascunho::Rascunho;
use crate::modelo::nfe_resultados::{
    Destino, LinhaDaRetomada, ResumoDaRetomada, TEXTO_SEGUE_INUTILIZADA,
};
use crate::servicos::{
    corrigir_nfe_em_epec, emitir_nfe, epec_nfe, retomar_nfe, testar_sefaz, ErroTela,
};
use crate::telas::rascunho::{Fez, ESCOLHA_ANTES};
use crate::telas::senha::{classificar, Credencial, DialogoSenha, EventoSenha};

/// O motivo da contingencia tem de ter de 15 a 255 caracteres (a regra da biblioteca e do MOC).
pub(super) const MOTIVO_MIN: usize = 15;
/// O maximo do motivo.
pub(super) const MOTIVO_MAX: usize = 255;

/// O resultado do trabalho de rede de uma acao.
enum Feito {
    Desfecho(DesfechoNfeEmissao),
    Status(ResultadoSefaz),
    Retomada(
        ResumoDaRetomada,
        Option<(DesfechoNfeEmissao, Option<CorrecaoNfe>)>,
        /// O EPEC saiu da pasta, e o desfecho e' o da nota que ele substituia.
        bool,
    ),
}

/// A janela reaberta com a venda que ja tinha sido enviada.
pub(super) const VENDA_JA_ENVIADA: &str = "Ela foi enviada antes de a janela fechar, e daqui não se sabe se a nota saiu. Use Retomar em Notas e confira se a venda está na lista antes de enviar de novo: outro envio pode ser uma segunda nota.";

/// O envio caiu sem dizer de que nota era, e a retomada ja' passou por todas.
const CONFIRA_A_VENDA: &str = "O envio parou no meio, e o Retomar já passou por todas as notas que esperavam a SEFAZ. Confira na lista de notas se esta venda está lá antes de emitir outra.";

/// A nota da tela nao esta mais na pasta: Retomar nao a acha, e a venda pode ter saido em outra.
const NOTA_FORA_DA_PASTA: &str = "Esta nota não está mais na pasta de notas: não há o que retomar por aqui. Confira na lista de notas, e com a chave no portal da SEFAZ, se a venda já saiu antes de emitir outra.";

impl NovaNfe {
    /// O ambiente da NF-e em vigor.
    pub(in crate::telas) fn ambiente(&self) -> Ambiente {
        ambiente_da_nfe(&self.config.nfe)
    }

    /// Em producao o envio pede a marcacao explicita.
    pub(super) fn exige_efeito_fiscal(&self) -> bool {
        self.ambiente() == Ambiente::Producao
    }

    /// O botao Enviar: so' habilita com o assistente conferido e limpo e, em producao, depois da marcacao.
    pub(in crate::telas) fn pode_enviar(&self) -> bool {
        matches!(self.fase, Fase::Editando)
            && !self.troca_presa
            && !self.verificando
            && self.pronta
            && !self.conferindo
            && self.conferencia.limpa()
            && (!self.exige_efeito_fiscal() || self.entendo)
    }

    /// O texto do motivo da contingencia, sem espacos nas pontas.
    pub(super) fn texto_do_motivo(&self, cx: &gpui_kit::App) -> String {
        self.motivo.read(cx).value().trim().to_string()
    }

    /// A contingencia pode ser pedida agora: a SEFAZ nao respondeu ou esta parada, o assistente esta conferido, o motivo
    /// tem de 15 a 255 letras, nao ha nota sem resposta na pasta (seria uma nota gemea) e, em producao, houve a marcacao.
    pub(in crate::telas) fn pode_epec(&self, cx: &gpui_kit::App) -> bool {
        let n = self.texto_do_motivo(cx).chars().count();
        matches!(self.fase, Fase::Editando)
            && !self.troca_presa
            && !self.verificando
            && self.pronta
            && self.conferencia.limpa()
            && self.pendentes == 0
            && self.dados.corrige.is_none()
            && matches!(
                self.status,
                Some(ResultadoSefaz::Parado { .. } | ResultadoSefaz::SemResposta)
            )
            && (MOTIVO_MIN..=MOTIVO_MAX).contains(&n)
            && (!self.exige_efeito_fiscal() || self.entendo)
    }

    /// A venda da nota sem resposta que esta' na tela pode sair em contingencia, no lugar dela.
    pub(in crate::telas) fn pode_epec_no_lugar(&self, cx: &gpui_kit::App) -> bool {
        let n = self.texto_do_motivo(cx).chars().count();
        matches!(&self.fase, Fase::Desfecho(d) if d.substituivel().is_some())
            && self.pronta
            && !self.verificando
            && self.dados.corrige.is_none()
            && (MOTIVO_MIN..=MOTIVO_MAX).contains(&n)
            && (!self.exige_efeito_fiscal() || self.entendo)
    }

    /// Enviar (o botao): congela nada, confere de novo que pode, abre o certificado e envia.
    pub(in crate::telas) fn enviar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pode_enviar() {
            self.executar(Acao::Enviar, None, window, cx);
        }
    }

    /// Emitir em contingencia (o botao).
    pub(in crate::telas) fn emitir_em_contingencia(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pode_epec(cx) || self.pode_epec_no_lugar(cx) {
            self.executar(Acao::Epec, None, window, cx);
        }
    }

    /// Retomar a nota sem resposta (o botao): consulta a MESMA chave e, so' se a SEFAZ nao a recebeu, reenvia a MESMA nota.
    pub(in crate::telas) fn retomar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pendente = matches!(&self.fase, Fase::Desfecho(d) if d.deixa_pendente());
        if pendente && (!self.exige_efeito_fiscal() || self.entendo) {
            self.executar(Acao::Retomar, None, window, cx);
        }
    }

    /// "A SEFAZ esta no ar?" (o botao do passo final): so' pergunta; nada e' emitido.
    pub(in crate::telas) fn verificar_a_sefaz(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.verificando || !matches!(self.fase, Fase::Editando) || !self.pronta {
            return;
        }
        self.executar(Acao::Verificar, None, window, cx);
    }

    /// Fica com o cadastro lido na hora do envio e diz se ele muda o que a pessoa conferiu do IBS/CBS: a linha de comando, a API
    /// ou o MCP podem te-lo mudado com a nota aberta.
    fn o_cadastro_mudou(
        &mut self,
        lido: Lido,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let antes = (self.cadastro).classificacoes_diferentes(&self.dados.itens, &self.ctx);
        (self.cadastro).receber(lido, &mut self.aviso_cadastro, &mut self.leitura_ruim);
        let sem_ler = self.leitura_ruim && sem_o_cadastro(&self.dados.itens, &self.ctx).is_some();
        self.completar_a_classificacao(window, cx)
            || sem_ler
            || antes != (self.cadastro).classificacoes_diferentes(&self.dados.itens, &self.ctx)
    }

    /// Nada foi enviado: volta ao passo Conferir e diz por que.
    fn conferir_de_novo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // na tela da nota sem resposta nao ha' o que conferir: o proximo clique ja' leva a classificacao nova
        if matches!(self.fase, Fase::Desfecho(_)) {
            self.nao_saiu = Some(if self.leitura_ruim {
                "O cadastro de Produtos não se lê agora, e a classificação do IBS/CBS vem dele. Abra Produtos para ver o problema.".into()
            } else {
                "O cadastro de Produtos mudou a classificação do IBS/CBS de um produto desta venda. A contingência sai com a nova: clique de novo para emitir.".into()
            });
            cx.notify();
            return;
        }
        self.ir_para_o_passo(PassoNfe::Conferir, window, cx);
        let texto = if self.leitura_ruim {
            "O cadastro de Produtos não se lê agora, e a classificação do IBS/CBS vem dele. Abra Produtos para ver o problema."
        } else {
            "O cadastro de Produtos mudou, e com ele a classificação do IBS/CBS de um produto da nota. Confira e envie de novo."
        };
        window.push_notification(
            Notification::warning(texto).title("A nota não foi enviada"),
            cx,
        );
    }

    /// A pasta tem um rascunho que a pessoa nao viu (o de outra venda, outra versao deste, ou um que nao se le), e o desta venda nao passa
    /// por cima dele sem ela mandar: nada foi enviado.
    fn escolher_o_rascunho_antes(
        &mut self,
        anterior: Fase,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fase = anterior;
        if matches!(self.fase, Fase::Desfecho(_)) {
            // a venda da tela ja' foi enviada antes, e o rascunho dela e' o que avisa disso: so' ha' um caminho, e a pessoa o confirma.
            // Quem desiste e retoma nao escolheu nada: o outro rascunho fica
            self.avisada = Some(self.dados.identidade().to_string());
            self.nao_saiu = Some(
                "A pasta de notas já tem outro rascunho, uma versão diferente deste ou um que não pôde ser lido, e emitir em contingência passaria por cima dele. Para emitir assim mesmo, clique de novo. Nada foi enviado."
                    .into(),
            );
            cx.notify();
            return;
        }
        self.ocupada = true;
        self.rascunho = EstadoDoRascunho::Falhou;
        window.push_notification(
            Notification::warning(ESCOLHA_ANTES).title("A nota não foi enviada"),
            cx,
        );
        cx.notify();
    }

    fn executar(
        &mut self,
        acao: Acao,
        digitada: Option<Segredo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // um pedido a SEFAZ por vez: com a verificacao no ar, o envio nao comeca (a volta da verificacao poria a fase de
        // antes por cima do envio e o botao Enviar voltaria a valer no meio dele)
        if matches!(self.fase, Fase::Enviando(_)) || self.verificando {
            return;
        }
        let anterior = self.fase.clone();
        if acao == Acao::Verificar {
            self.verificando = true;
            self.status = None;
        } else {
            self.fase = Fase::Enviando(Etapa::Certificado);
            self.rejeicao = self.aviso_de_enviada();
        }
        self.nao_saiu = None;
        cx.notify();
        // o pedido sai com o dia de AGORA (parcela vencida, ano do DIFAL), nao o de quando a janela abriu
        self.hoje();
        let pedido_json = match acao {
            Acao::Enviar | Acao::Epec => match pedido(&self.dados, &self.ctx) {
                Ok(mut p) => {
                    if acao == Acao::Epec {
                        p["x_just"] = serde_json::json!(self.texto_do_motivo(cx));
                    }
                    Some(p)
                }
                // o clique nao fica mudo: as pendencias aparecem como numa recusa local (nada saiu da maquina)
                Err(pendencias) => {
                    let pendencias = if pendencias.is_empty() {
                        vec![crate::modelo::nfe_nova::PendenciaNfe {
                            passo: PassoNfe::Conferir,
                            item: None,
                            mensagem:
                                "Faltam dados da nota (destino da operacao ou consumidor final)."
                                    .into(),
                            como_resolver: "Volte aos passos e preencha o que falta.".into(),
                        }]
                    } else {
                        pendencias
                    };
                    self.terminou(
                        Feito::Desfecho(DesfechoNfeEmissao::Recusada { pendencias }),
                        anterior,
                        cx,
                    );
                    return;
                }
            },
            _ => None,
        };
        if acao != Acao::Epec {
            self.avisada = None;
        }
        // o rascunho vai ao disco com a identidade da venda e a marca de enviada ANTES do envio: se o programa cair no meio, a
        // janela reaberta avisa, e o novo envio da mesma venda e' recusado nomeando a nota que ja saiu
        let venda = self.dados.identidade().to_string();
        let marcado = matches!(acao, Acao::Enviar | Acao::Epec).then(|| Rascunho {
            dados: self.dados.clone(),
            passo: self.passo,
            enviada: true,
        });
        let chave_pendente = match &anterior {
            Fase::Desfecho(d) => chave_do(d),
            _ => None,
        };
        // no EPEC, a nota da tela e' a que ele substitui; no Retomar, a que o EPEC da tela ja' substituiu
        let da_original = match acao {
            Acao::Epec => chave_pendente.clone(),
            _ => self.original.as_deref().and_then(chave_do),
        };
        let servicos = Arc::clone(&self.servicos);
        let fabrica = servicos.fabrica_nfe();
        let config = self.config.clone();
        let pendentes = self.pendentes;
        let digitou = digitada.is_some();
        let corrige = self.dados.corrige.as_ref().map(|x| x.chave.clone());
        cx.spawn_in(window, async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let preparo = cx
                .background_spawn(async move { s2.preparar_nfe(&c2, digitada.as_ref()) })
                .await;
            let preparo = match classificar(preparo, digitou) {
                Credencial::Pronta(p) => *p,
                Credencial::PedirSenha(erro) => {
                    this.update_in(cx, |this, window, cx| {
                        this.fase = anterior;
                        this.verificando = false;
                        // a gravacao agendada passou enquanto o certificado abria
                        this.gravar_rascunho(cx);
                        this.pedir_senha(acao, erro, window, cx);
                    })
                    .ok();
                    return;
                }
                Credencial::Falhou(texto) => {
                    this.update_in(cx, |this, _, cx| {
                        this.verificando = false;
                        this.terminou(
                            Feito::Desfecho(DesfechoNfeEmissao::Recusada {
                                pendencias: vec![crate::modelo::nfe_nova::PendenciaNfe {
                                    passo: PassoNfe::Conferir,
                                    item: None,
                                    mensagem: texto,
                                    como_resolver:
                                        "Resolva isso e tente de novo: nada saiu da sua maquina."
                                            .into(),
                                }],
                            }),
                            anterior,
                            cx,
                        );
                    })
                    .ok();
                    return;
                }
            };
            if matches!(acao, Acao::Enviar | Acao::Epec) {
                let (s2, c2) = (Arc::clone(&servicos), config.clone());
                let lido = cx
                    .background_spawn(async move { s2.ler_produtos(&c2) })
                    .await;
                let volta = anterior.clone();
                let mudou = this.update_in(cx, |this, window, cx| {
                    let mudou = this.o_cadastro_mudou(lido, window, cx);
                    if mudou {
                        this.fase = volta;
                        this.gravar_rascunho(cx);
                        this.conferir_de_novo(window, cx);
                    }
                    mudou
                });
                // a janela fechou, ou a pessoa confere de novo: nada saiu
                if !matches!(mudou, Ok(false)) {
                    return;
                }
            }
            if let Some(r) = marcado {
                // a gravacao de antes que ainda nao terminou nao poe por cima o rascunho sem a marca
                let Ok((versao, gravado, alvo)) = this.update(cx, |this, _| {
                    this.versao += 1;
                    let gravado = Arc::clone(&this.rascunho_gravado);
                    let mut alvo = this.alvo();
                    if this.avisada.take().is_some_and(|v| v == venda) {
                        alvo.so_se_faltar = false;
                    }
                    (this.versao, gravado, alvo)
                }) else {
                    // a janela fechou: nada saiu
                    return;
                };
                let (s2, c2) = (Arc::clone(&servicos), config.clone());
                let fez = cx
                    .background_spawn(async move {
                        let mut ultima = gravado
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        *ultima = versao;
                        super::linhas::gravar_na_pasta(&s2, &c2, &r, &alvo)
                    })
                    .await;
                if fez == Fez::Ocupada {
                    this.update_in(cx, |this, window, cx| {
                        this.escolher_o_rascunho_antes(anterior, window, cx);
                    })
                    // CALADO-OK: a janela fechou, e nada saiu
                    .ok();
                    return;
                }
                if fez == Fez::Nao {
                    this.update(cx, |this, cx| {
                        let pendencias = vec![crate::modelo::nfe_nova::PendenciaNfe {
                            passo: PassoNfe::Conferir,
                            item: None,
                            mensagem: "Não foi possível guardar o rascunho da venda na pasta de notas, e nada foi enviado.".into(),
                            como_resolver: "Veja se há espaço no disco e se a pasta aceita gravação, e envie de novo.".into(),
                        }];
                        this.terminou(
                            Feito::Desfecho(DesfechoNfeEmissao::Recusada { pendencias }),
                            anterior,
                            cx,
                        );
                    })
                    // CALADO-OK: a janela fechou, e nada saiu
                    .ok();
                    return;
                }
                this.update(cx, |this, _| this.so_se_faltar = false)
                    // CALADO-OK: a janela fechou depois de gravar: o envio segue, e o rascunho ja' diz que a venda foi enviada
                    .ok();
            }
            if acao != Acao::Verificar {
                this.update_in(cx, |this, _, cx| {
                    this.fase = Fase::Enviando(match acao {
                        Acao::Epec => Etapa::Epec,
                        Acao::Retomar => Etapa::Retomando,
                        _ => Etapa::Enviando,
                    });
                    cx.notify();
                })
                .ok();
            }
            let (s3, c3) = (Arc::clone(&servicos), config.clone());
            let trabalho = async move {
                match acao {
                    Acao::Enviar => {
                        let pedido = pedido_json.unwrap_or_default();
                        Feito::Desfecho(match corrige {
                            Some(chave) => {
                                corrigir_nfe_em_epec(fabrica, preparo, config, pedido, chave).await
                            }
                            None => emitir_nfe(fabrica, preparo, config, pedido, &venda).await,
                        })
                    }
                    Acao::Epec => Feito::Desfecho(
                        epec_nfe(
                            fabrica,
                            preparo,
                            config,
                            pedido_json.unwrap_or_default(),
                            pendentes,
                            da_original,
                            &venda,
                        )
                        .await,
                    ),
                    Acao::Verificar => Feito::Status(testar_sefaz(fabrica, preparo, config).await),
                    Acao::Retomar => {
                        let r = retomar_nfe(fabrica, preparo, c3.clone()).await;
                        let novo = depois_da_retomada(&s3, &c3, chave_pendente, &r);
                        // o EPEC que nao vingou solta a nota que ele substituia: a venda volta a ser a dela
                        let saiu = matches!(
                            novo,
                            Some((
                                DesfechoNfeEmissao::Rejeitada { .. }
                                    | DesfechoNfeEmissao::NumeroJaUsado { .. }
                                    // outra janela a tirou da pasta
                                    | DesfechoNfeEmissao::ConfiraNaLista {
                                        em_outra: false,
                                        ..
                                    },
                                None
                            ))
                        );
                        match da_original.filter(|_| saiu) {
                            Some(o) => {
                                let dela = depois_da_retomada(&s3, &c3, Some(o), &r);
                                Feito::Retomada(r, dela, true)
                            }
                            None => Feito::Retomada(r, novo, false),
                        }
                    }
                }
            };
            let feito = match fora::rede(trabalho) {
                Some(tarefa) => tarefa.await.unwrap_or_else(|_| {
                    Feito::Desfecho(DesfechoNfeEmissao::SemResposta {
                        chave: String::new(),
                        numero: String::new(),
                        serie: String::new(),
                        outra_nota: None,
                    })
                }),
                None => Feito::Status(ResultadoSefaz::Recusado {
                    texto: "Não foi possível preparar a chamada de rede.".into(),
                }),
            };
            this.update_in(cx, |this, _, cx| {
                this.verificando = false;
                this.terminou(feito, anterior, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Trata o que a rede devolveu.
    fn terminou(&mut self, feito: Feito, anterior: Fase, cx: &mut Context<Self>) {
        match feito {
            Feito::Status(s) => {
                self.epec_aberto = matches!(
                    s,
                    ResultadoSefaz::Parado { .. } | ResultadoSefaz::SemResposta
                );
                self.status = Some(s);
                if matches!(self.fase, Fase::Enviando(_)) {
                    self.fase = anterior;
                }
            }
            Feito::Desfecho(d) => match (&anterior, d.por_que_nao_saiu()) {
                // a chamada caiu sem dizer de que nota era: a tela segue com a dela, e o Retomar confere todas
                (Fase::Desfecho(_), None) if matches!(&d, DesfechoNfeEmissao::SemResposta { chave, .. } if chave.is_empty()) =>
                {
                    self.nao_saiu = Some(
                        "O pedido parou no meio e não se sabe se chegou à SEFAZ: toque em Retomar para conferir."
                            .into(),
                    );
                    self.fase = anterior;
                    cx.emit(EventoNovaNfe::NotaMudou);
                    self.atualizar_o_contexto(cx);
                }
                // pedido da tela de uma nota pendente: ela segue pendente, e o formulario aberto emitiria uma gemea
                (Fase::Desfecho(_), Some(texto)) => {
                    self.nao_saiu = Some(texto);
                    self.fase = anterior;
                    cx.emit(EventoNovaNfe::NotaMudou);
                    self.atualizar_o_contexto(cx);
                }
                _ => {
                    // so' com o EPEC na pasta a nota de antes passa a ser a original dele
                    self.original = match anterior {
                        Fase::Desfecho(o) => Some(o),
                        // a nota do EPEC, corrigida, sai com a mesma chave: a original dela e' a mesma
                        _ if self.dados.corrige.is_some() => self.original.take(),
                        _ => None,
                    };
                    self.aplicar_desfecho(d, cx);
                    // o resumo da retomada de antes fala desta nota como ela era; o pedido das outras segue valendo
                    if matches!(self.fase, Fase::Desfecho(_)) {
                        self.retomada = None;
                    }
                }
            },
            Feito::Retomada(resumo, novo, da_original) => {
                let desta = [
                    match &anterior {
                        Fase::Desfecho(d) => chave_do(d),
                        _ => None,
                    },
                    novo.as_ref().and_then(|(d, _)| chave_do(d)),
                    (self.original.as_deref())
                        .filter(|_| da_original)
                        .and_then(chave_do),
                ];
                self.outras = (resumo.linhas.iter())
                    .filter(|l| !desta.iter().flatten().any(|c| *c == l.chave))
                    .filter(|l| matches!(l.gravidade, Gravidade::Aviso | Gravidade::Erro))
                    .cloned()
                    .collect();
                // a chamada que caiu sem dizer de que nota era: resolvidas todas as que esperavam, a tela nao fica presa a ela
                let espera = |l: &LinhaDaRetomada| {
                    matches!(l.situacao, Some(Situacao::Pendente | Situacao::Epec))
                };
                let passou = if resumo.linhas.is_empty() {
                    resumo.gravidade != Gravidade::Erro
                } else {
                    !resumo.linhas.iter().any(espera)
                };
                let sem_chave = matches!(&anterior, Fase::Desfecho(d)
                    if matches!(&**d, DesfechoNfeEmissao::SemResposta { chave, .. } if chave.is_empty()));
                let novo = novo.or_else(|| {
                    (sem_chave && passou).then(|| {
                        let d = DesfechoNfeEmissao::ConfiraNaLista {
                            texto: CONFIRA_A_VENDA.into(),
                            em_outra: false,
                        };
                        (d, None)
                    })
                });
                self.retomada = Some(resumo);
                let anterior = match self.original.take_if(|_| da_original) {
                    Some(o) => {
                        self.nao_saiu = Some(
                            "A nota em contingência saiu da lista: vale de novo a nota de antes."
                                .into(),
                        );
                        Fase::Desfecho(o)
                    }
                    None => anterior,
                };
                match novo {
                    Some((d, corrige)) => {
                        // sem isto, o proximo envio seria uma venda nova
                        let corrigir = corrige.is_some();
                        if corrigir {
                            self.dados.corrige = corrige;
                        }
                        self.aplicar_desfecho(d, cx);
                        // o rascunho tambem: a janela reaberta nao pode emitir outra nota desta venda
                        if corrigir {
                            self.gravar_rascunho(cx);
                        }
                    }
                    None => self.fase = anterior,
                }
                cx.emit(EventoNovaNfe::NotaMudou);
                self.atualizar_o_contexto(cx);
            }
        }
        cx.notify();
    }

    /// O que a rede devolveu a um pedido feito da fase de agora.
    #[cfg(test)]
    pub(in crate::telas) fn terminou_no_ensaio(
        &mut self,
        d: DesfechoNfeEmissao,
        cx: &mut Context<Self>,
    ) {
        let anterior = self.fase.clone();
        self.fase = Fase::Enviando(Etapa::Epec);
        self.terminou(Feito::Desfecho(d), anterior, cx);
    }

    /// O que a retomada pedida da fase de agora devolveu.
    #[cfg(test)]
    pub(in crate::telas) fn retomou_no_ensaio(
        &mut self,
        resumo: ResumoDaRetomada,
        novo: Option<(DesfechoNfeEmissao, Option<CorrecaoNfe>)>,
        cx: &mut Context<Self>,
    ) {
        let anterior = self.fase.clone();
        self.terminou(Feito::Retomada(resumo, novo, false), anterior, cx);
    }

    /// Trata como a emissao terminou.
    pub(super) fn aplicar_desfecho(&mut self, d: DesfechoNfeEmissao, cx: &mut Context<Self>) {
        match &d {
            DesfechoNfeEmissao::Autorizada { .. } => {
                self.fase = Fase::Desfecho(Box::new(d));
                self.copiada = false;
                self.apagar_rascunho(cx);
                self.guardar_os_produtos(cx);
                cx.emit(EventoNovaNfe::NotaMudou);
                self.atualizar_o_contexto(cx);
            }
            DesfechoNfeEmissao::EpecRegistrado { .. }
            | DesfechoNfeEmissao::SemResposta { .. }
            | DesfechoNfeEmissao::SefazFora { .. }
            | DesfechoNfeEmissao::RecusaSemGravar { .. } => {
                // nota na pasta (pendente ou em contingencia): o assistente fica com o desfecho, sem volta
                let epec = matches!(d, DesfechoNfeEmissao::EpecRegistrado { .. });
                self.fase = Fase::Desfecho(Box::new(d));
                self.copiada = false;
                if epec {
                    self.apagar_rascunho(cx);
                }
                cx.emit(EventoNovaNfe::NotaMudou);
                self.atualizar_o_contexto(cx);
            }
            DesfechoNfeEmissao::Denegada { .. }
            | DesfechoNfeEmissao::NumeroJaUsado { .. }
            | DesfechoNfeEmissao::ConfiraNaLista { .. } => {
                if d.a_venda_tem_nota() {
                    self.apagar_rascunho(cx);
                } else if matches!(d, DesfechoNfeEmissao::Denegada { .. }) {
                    // a nota nao vale: outra desta venda, depois de resolvido o cadastro, e' outra emissao
                    self.dados.venda.clear();
                    self.gravar_o_rascunho(cx);
                }
                self.fase = Fase::Desfecho(Box::new(d));
                cx.emit(EventoNovaNfe::NotaMudou);
                self.atualizar_o_contexto(cx);
            }
            DesfechoNfeEmissao::Rejeitada { passo, .. } => {
                // volta a editar, com os dados intactos, no passo onde o problema se resolve
                // a SEFAZ respondeu a esta venda: se outro envio dela tivesse nota na pasta, este nem sairia
                self.ja_enviada = false;
                self.passo = *passo;
                self.rejeicao = Some(d);
                self.resposta_da_outra = false;
                self.fase = Fase::Editando;
                self.conferencia = Default::default();
                // nada saiu: o rascunho perde a marca que o envio pos
                self.gravar_rascunho(cx);
                self.atualizar_o_contexto(cx);
            }
            DesfechoNfeEmissao::Recusada { pendencias } => {
                if let Some(p) = pendencias.first() {
                    self.passo = p.passo;
                }
                self.rejeicao = Some(d);
                self.resposta_da_outra = false;
                self.fase = Fase::Editando;
                self.conferencia = Default::default();
                self.gravar_rascunho(cx);
            }
            DesfechoNfeEmissao::EpecRecusado { .. } => {
                self.ja_enviada = false;
                self.rejeicao = Some(d);
                self.resposta_da_outra = false;
                self.fase = Fase::Editando;
                self.gravar_rascunho(cx);
            }
        }
        self.rolagem.set_offset(gpui_kit::Point::default());
    }

    /// Autorizada: os produtos novos da nota entram no cadastro (os que a pessoa deixou marcados), fora da tela.
    pub(in crate::telas) fn guardar_os_produtos(&mut self, cx: &mut Context<Self>) {
        let novos = self.cadastro.novos_da_nota(&self.dados.itens);
        self.produtos_guardados = None;
        self.aviso_dos_produtos = None;
        if novos.is_empty() {
            return;
        }
        let servicos = Arc::clone(&self.servicos);
        let config = self.config.clone();
        cx.spawn(async move |this, cx| {
            let (s2, c2) = (Arc::clone(&servicos), config.clone());
            let r = cx
                .background_spawn(async move { s2.guardar_produtos(&c2, novos) })
                .await;
            let (lido, config) = cx
                .background_spawn(async move { (servicos.ler_produtos(&config), config) })
                .await;
            this.update(cx, |this, cx| {
                let noutra = crate::servicos::outra_pasta(&this.config, &config);
                this.aviso_dos_produtos = match &r {
                    Ok(n) if noutra && *n > 0 => Some(
                        "Os produtos novos da nota foram guardados no cadastro da pasta de notas de antes.".into(),
                    ),
                    Ok(_) => None,
                    Err(e) => Some(format!(
                        "Nem todos os produtos novos da nota entraram no cadastro{}. {}",
                        if noutra { " da pasta de notas de antes" } else { "" },
                        e.texto()
                    )),
                };
                cx.notify();
                if noutra {
                    return;
                }
                if let Ok(n) = r {
                    this.produtos_guardados = Some(n);
                }
                (this.cadastro).receber(lido, &mut this.aviso_cadastro, &mut this.leitura_ruim);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------------- senha

    fn pedir_senha(
        &mut self,
        acao: Acao,
        erro: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let desligado = self.servicos.cofre_desligado();
        let dialogo = cx.new(|cx| DialogoSenha::new(desligado, erro, window, cx));
        self.sub_senha = Some(cx.subscribe_in(
            &dialogo,
            window,
            |this, dialogo, evento: &EventoSenha, window, cx| {
                this.sub_senha = None;
                let pedida = this.senha_pedida.take();
                if let (EventoSenha::Usada, Some((_, acao))) = (evento, pedida) {
                    let senha = dialogo.update(cx, |d, _| d.tomar());
                    this.executar(acao, senha, window, cx);
                }
                // fechada sem a senha: a troca de empresa que esperava vale agora
                cx.notify();
            },
        ));
        self.senha_pedida = Some((dialogo.clone(), acao));
        DialogoSenha::abrir(&dialogo, window, cx);
    }

    // ---------------------------------------------------------------- depois do desfecho

    /// Depois de uma nota autorizada ou em contingencia: o assistente limpo para a proxima.
    pub(super) fn nova_nfe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Fase::Desfecho(d) = &self.fase else {
            return;
        };
        if d.deixa_pendente() {
            return;
        }
        if d.a_venda_tem_nota() {
            self.limpar(window, cx);
            return;
        }
        // a venda digitada ainda nao tem nota: "Nova NF-e" a apagava, com o rascunho, sem perguntar
        let tela = cx.entity();
        window.open_alert_dialog(cx, move |alerta, _, _| {
            let tela = tela.clone();
            alerta
                .title("Apagar esta venda?")
                .description("Ela ainda não tem nota. Começar outra NF-e apaga o que você digitou nesta e o rascunho dela.")
                .confirm()
                .ok_text("Apagar e começar outra")
                .cancel_text("Manter")
                .on_ok(move |_, window, cx| {
                    tela.update(cx, |t, cx| t.limpar(window, cx));
                    true
                })
        });
    }

    /// Volta a venda da nota denegada (ou do numero ja usado) ao assistente, com tudo o que foi digitado.
    pub(super) fn voltar_a_venda(&mut self, cx: &mut Context<Self>) {
        if self.pode_voltar_a_venda() {
            self.fase = Fase::Editando;
            self.passo = PassoNfe::ParaQuem;
            self.entendo = false;
            // a SEFAZ respondeu: o rascunho perde a marca de enviada que o envio pos, e a janela reaberta nao avisa a' toa
            if std::mem::take(&mut self.ja_enviada) {
                self.rejeicao = None;
            }
            self.gravar_rascunho(cx);
            cx.notify();
        }
    }

    /// A SEFAZ respondeu que esta venda nao tem nota: ela pode voltar ao assistente.
    pub(super) fn pode_voltar_a_venda(&self) -> bool {
        matches!(&self.fase, Fase::Desfecho(d) if !d.a_venda_tem_nota()
            && matches!(**d, DesfechoNfeEmissao::Denegada { .. } | DesfechoNfeEmissao::NumeroJaUsado { .. }))
    }

    /// Copia a chave de acesso da nota do desfecho.
    pub(super) fn copiar_chave(&mut self, cx: &mut Context<Self>) {
        if let Fase::Desfecho(d) = &self.fase {
            if let Some(chave) = chave_do(d) {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(chave));
                self.copiada = true;
                cx.notify();
            }
        }
    }

    /// Abre a lista de notas (para ver a nota, abrir o DANFE ou retomar).
    pub(in crate::telas) fn ver_na_lista(&mut self, cx: &mut Context<Self>) {
        cx.emit(EventoNovaNfe::IrParaNotas);
    }

    /// Leva as Configuracoes, na secao da NF-e.
    pub(super) fn ir_para_configuracoes(&mut self, cx: &mut Context<Self>) {
        cx.emit(EventoNovaNfe::IrParaConfiguracoes);
    }

    /// Fecha o aviso de que a SEFAZ recusou (ou de que nada foi enviado).
    pub(super) fn fechar_rejeicao(&mut self, cx: &mut Context<Self>) {
        // fechada a recusa, o aviso de que a venda ja foi enviada volta, ate' a pessoa responder a ele
        if matches!(
            self.rejeicao,
            Some(DesfechoNfeEmissao::ConfiraNaLista { .. })
        ) {
            self.ja_enviada = false;
            self.gravar_rascunho(cx);
        }
        self.rejeicao = self.aviso_de_enviada();
        self.resposta_da_outra = false;
        cx.notify();
    }
}

/// A chave da nota de um desfecho que tem nota na pasta.
pub(super) fn chave_do(d: &DesfechoNfeEmissao) -> Option<String> {
    match d {
        DesfechoNfeEmissao::Autorizada { chave, .. }
        | DesfechoNfeEmissao::SemResposta { chave, .. }
        | DesfechoNfeEmissao::SefazFora { chave, .. }
        | DesfechoNfeEmissao::RecusaSemGravar { chave, .. }
        | DesfechoNfeEmissao::EpecRegistrado { chave, .. } => Some(chave.clone()),
        _ => None,
    }
}

/// O que a retomada fez com a nota deste assistente: autorizada (le o protocolo da pasta), recusada (saiu da pasta) ou
/// ainda sem resposta (`None`: o desfecho continua como estava).
fn depois_da_retomada(
    servicos: &crate::servicos::Servicos,
    config: &rustnf_app::config::Config,
    chave: Option<String>,
    resumo: &ResumoDaRetomada,
) -> Option<(DesfechoNfeEmissao, Option<CorrecaoNfe>)> {
    // a chamada que caiu sem dizer de que nota era vem com a chave vazia: nada se afirma dela
    let chave = chave.filter(|c| !c.is_empty())?;
    let lida = servicos.ler_nfe(config, &chave);
    let enviada = resumo.linhas.iter().any(|l| l.chave == chave && l.enviada);
    let linha = resumo.linhas.iter().find(|l| l.chave == chave);
    let texto = linha.map(|l| crate::modelo::mascara::frase(&l.texto));
    // recusada de novo, em EPEC: sai corrigida com a mesma chave
    if let Some(r) = lida.as_ref().ok().map(|n| &n.registro) {
        // com o numero inutilizado, a nota do EPEC nunca sera autorizada: nada a corrigir no formulario
        if r.corrigivel() && r.recusa_de_inutilizado() {
            let d = DesfechoNfeEmissao::ConfiraNaLista {
                texto: crate::modelo::mascara::frase(TEXTO_SEGUE_INUTILIZADA),
                em_outra: true,
            };
            return Some((d, None));
        }
        if let Some(corrige) = CorrecaoNfe::da_linha(r).filter(|_| r.corrigivel()) {
            let desfecho = DesfechoNfeEmissao::Rejeitada {
                cstat: String::new(),
                motivo: crate::modelo::mascara::frase(&r.recusa),
                o_que_fazer: "O EPEC desta nota já está registrado, então ela segue em contingência com a mesma chave. Corrija o que a SEFAZ apontou e envie de novo, em até 7 dias da emissão.".into(),
                passo: PassoNfe::Conferir,
                numero: r.numero.clone(),
                guia: None,
            };
            return Some((desfecho, Some(corrige)));
        }
    }
    let desfecho = match lida {
        Ok(n) if n.registro.situacao == Situacao::Autorizada => {
            Some(DesfechoNfeEmissao::Autorizada {
                chave,
                numero: n.registro.numero.clone(),
                serie: n.registro.serie.clone(),
                protocolo: n.registro.protocolo.clone(),
                guardada: !n.registro.outro_conteudo,
                recuperada: !enviada,
                avisos: (n.registro.outro_conteudo.then(|| OUTRO_CONTEUDO.into()))
                    .into_iter()
                    .collect(),
            })
        }
        Ok(n) if matches!(n.registro.situacao, Situacao::Denegada) => {
            Some(DesfechoNfeEmissao::Denegada {
                motivo: motivo_da_denegada(n.registro.outro_conteudo),
                guia: None,
            })
        }
        // o EPEC que o servico parado deixou pendente e a retomada registrou
        Ok(n) if n.registro.situacao == Situacao::Epec => {
            Some(DesfechoNfeEmissao::EpecRegistrado {
                chave,
                numero: n.registro.numero.clone(),
                serie: n.registro.serie.clone(),
                protocolo: n.registro.protocolo_epec.clone(),
                na_pasta: true,
                // sem o protocolo, a pasta so' tem a situacao: ela nao guardou o EPEC, e a linha da retomada diz por que
                aviso: n.registro.protocolo_epec.is_empty().then(|| {
                    format!(
                        "O EPEC está registrado, mas a pasta de notas não tem o protocolo dele: não peça de novo. {}",
                        // CALADO-OK: sem a linha da retomada, a frase acima ja diz o que falta e o que nao fazer
                        texto.clone().unwrap_or_default()
                    )
                }),
            })
        }
        lida => {
            let ausente = matches!(lida, Err(ErroTela::NotaAusente));
            linha
                .and_then(|l| pelo_destino(l, chave, ausente))
                // outra janela a tirou da pasta, e ninguem sabe por aqui que fim ela levou
                .or_else(|| {
                    ausente.then(|| DesfechoNfeEmissao::ConfiraNaLista {
                        texto: NOTA_FORA_DA_PASTA.into(),
                        em_outra: false,
                    })
                })
        }
    };
    desfecho.map(|d| (d, None))
}

/// O desfecho da nota que a pasta nao tem, ou de que nao sabe tudo. So' o que a SEFAZ respondeu solta a venda, e so' com a
/// nota fora da pasta (`ausente`): a pasta que nao se le nao prova nada. `None` = o desfecho segue como estava.
fn pelo_destino(
    linha: &LinhaDaRetomada,
    chave: String,
    ausente: bool,
) -> Option<DesfechoNfeEmissao> {
    let motivo = crate::modelo::mascara::frase(&linha.texto);
    let o_que_fazer = match linha.destino.as_ref()? {
        // o EPEC existe, com a nota na pasta ou nao: a tela nao oferece outro
        Destino::ComEpec {
            protocolo,
            na_pasta,
        } => {
            let (numero, serie) = numero_e_serie(&chave);
            return Some(DesfechoNfeEmissao::EpecRegistrado {
                chave,
                numero,
                serie,
                protocolo: protocolo.clone(),
                aviso: Some(motivo),
                na_pasta: *na_pasta,
            });
        }
        _ if !ausente => return None,
        // a venda e' a da outra nota (que pode nao valer tambem): nada a enviar daqui
        d @ (Destino::Trocada | Destino::SemNota) => {
            return Some(DesfechoNfeEmissao::ConfiraNaLista {
                texto: motivo,
                em_outra: *d == Destino::Trocada,
            })
        }
        Destino::NumeroDeOutra => return Some(DesfechoNfeEmissao::NumeroJaUsado { texto: motivo }),
        Destino::NumeroLivre => "A nota saiu da lista e o número voltou a ficar livre. Corrija o que a SEFAZ apontou e envie de novo.",
        Destino::NumeroGasto => "A nota saiu da lista, e o número dela não volta a ser usado. Confira os dados e envie de novo: a nota sai com o número seguinte.",
    };
    Some(DesfechoNfeEmissao::Rejeitada {
        cstat: String::new(),
        motivo,
        o_que_fazer: o_que_fazer.into(),
        passo: PassoNfe::Conferir,
        numero: String::new(),
        guia: None,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    const CHAVE: &str = "35261011222333000181550010000000051123456704";

    fn com(destino: Option<Destino>, ausente: bool) -> Option<DesfechoNfeEmissao> {
        let linha = LinhaDaRetomada {
            chave: CHAVE.into(),
            numero: "5".into(),
            texto: "o que houve".into(),
            gravidade: Gravidade::Erro,
            situacao: None,
            enviada: true,
            destino,
        };
        pelo_destino(&linha, CHAVE.into(), ausente)
    }

    /// So' a recusa e o EPEC vencido mandam enviar de novo; a venda que pode estar em outra nota, nao.
    #[test]
    fn so_a_venda_que_nao_saiu_volta_ao_formulario() {
        for (destino, frase) in [
            (Destino::NumeroLivre, "livre"),
            (Destino::NumeroGasto, "número seguinte"),
        ] {
            let d = com(Some(destino.clone()), true);
            assert!(
                matches!(&d, Some(DesfechoNfeEmissao::Rejeitada { o_que_fazer, .. })
                    if o_que_fazer.contains(frase)),
                "{d:?}"
            );
            // a nota ainda na pasta, ou a pasta que nao se le: nada se solta
            assert_eq!(com(Some(destino), false), None);
        }
        // trocada: a tela diz, e deixa comecar outra venda, sem levar esta de volta ao formulario
        let d = com(Some(Destino::Trocada), true).unwrap();
        assert!(
            matches!(
                &d,
                DesfechoNfeEmissao::ConfiraNaLista { em_outra: true, .. }
            ) && !d.deixa_pendente()
                && d.a_venda_tem_nota(),
            "{d:?}"
        );
        // a do EPEC tambem nao vale: o que foi digitado fica
        let d = com(Some(Destino::SemNota), true).unwrap();
        assert!(!d.a_venda_tem_nota() && !d.deixa_pendente(), "{d:?}");
        assert_eq!(com(None, true), None);
        let d = com(Some(Destino::NumeroDeOutra), true);
        assert!(
            matches!(&d, Some(DesfechoNfeEmissao::NumeroJaUsado { .. })),
            "{d:?}"
        );
    }

    /// O EPEC que existe tira da tela a oferta de outro, com a nota na pasta, fora dela ou com a pasta ilegivel.
    #[test]
    fn o_epec_registrado_nao_deixa_oferecer_outro() {
        for (na_pasta, ausente) in [(true, false), (false, true)] {
            let destino = Destino::ComEpec {
                protocolo: "891".into(),
                na_pasta,
            };
            let d = com(Some(destino), ausente).unwrap();
            assert!(d.substituivel().is_none(), "{d:?}");
            assert!(
                matches!(&d, DesfechoNfeEmissao::EpecRegistrado { protocolo, na_pasta: p, .. }
                    if protocolo == "891" && *p == na_pasta),
                "{d:?}"
            );
        }
    }
}
