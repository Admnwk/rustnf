// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A confirmacao e a recusa com um `Motor` de teste: nada de rede, nem de cofre, nem de pasta do usuario.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use chrono::Utc;
use serde_json::{json, Value};

use super::*;
use crate::aguardando::{Armazem, Estado};
use crate::config::{Config, Emitente};
use crate::erro::Erro;
use crate::limites::Limites;
use crate::nfce::Modo;
use crate::nucleo::{PedidoCancelamento, PedidoEvento};
use crate::testes_comuns::PastaTemporaria;
use crate::trilha::{Face, Solicitante, Trilha};

/// Um motor que conta quantas vezes a Sefin foi chamada.
struct Gravador {
    raiz: PathBuf,
    limites: Limites,
    config: Config,
    emitente: Emitente,
    ambiente_nfse: u8,
    envios: AtomicUsize,
    /// Os pedidos de NFS-e que chegaram a "Sefin".
    pedidos: Mutex<Vec<Value>>,
    /// A proxima emissao fica presa na rede (para o teste derrubar a confirmacao no meio).
    prender: AtomicBool,
    /// Em cada emissao com numero, na "rede": (a emissao reserva o proprio numero, outro processo o pegaria).
    na_rede: Mutex<Vec<(bool, bool)>>,
    /// De que chave de idempotencia era cada emissao.
    donos: Mutex<Vec<Option<String>>>,
    /// A pasta para de gravar assim que a resposta da emissao chega.
    a_pasta_cai: AtomicBool,
    /// A emissao termina em falta de resposta.
    sem_resposta: AtomicBool,
}

impl Gravador {
    fn novo(raiz: &Path, limites: Limites) -> Self {
        Self {
            raiz: raiz.to_path_buf(),
            limites,
            config: Config::default(),
            emitente: Emitente::default(),
            ambiente_nfse: 2,
            envios: AtomicUsize::new(0),
            pedidos: Mutex::new(Vec::new()),
            prender: AtomicBool::new(false),
            na_rede: Mutex::new(Vec::new()),
            donos: Mutex::new(Vec::new()),
            a_pasta_cai: AtomicBool::new(false),
            sem_resposta: AtomicBool::new(false),
        }
    }

    fn envios(&self) -> usize {
        self.envios.load(Ordering::SeqCst)
    }
}

impl Motor for Gravador {
    fn raiz(&self) -> Option<&Path> {
        Some(&self.raiz)
    }
    fn limites(&self) -> &Limites {
        &self.limites
    }
    fn validade_horas(&self) -> u32 {
        24
    }
    fn pronto(&self) -> Result<(), Erro> {
        Ok(())
    }
    fn fontes(&self) -> Result<Fontes<'_>, Erro> {
        let doc = Documento {
            config: &self.config,
            notas: None,
        };
        Ok(Fontes {
            emitente: &self.emitente,
            notas: None,
            folga_relogio: 60,
            ambiente_nfse: self.ambiente_nfse,
            nfe: doc,
            nfce: doc,
        })
    }

    async fn emitir_nfse(&self, pedido: Value) -> Result<Value, Erro> {
        self.envios.fetch_add(1, Ordering::SeqCst);
        if let Some(n) = pedido.get("numero").and_then(Value::as_u64) {
            // como a emissao de verdade (`pedido.rs`): reserva o numero que o pedido traz; e outro processo (outro fio,
            // sem a reserva passada adiante) tenta o mesmo numero
            let notas = crate::notas::Notas::abrir(&self.raiz).unwrap();
            let propria = notas.reservar_este("1", n).is_ok();
            let raiz = self.raiz.clone();
            let outro = std::thread::spawn(move || {
                crate::notas::Notas::abrir(&raiz)
                    .unwrap()
                    .reservar_este("1", n)
                    .is_ok()
            })
            .join()
            .unwrap();
            self.na_rede.lock().unwrap().push((propria, outro));
        }
        let de_quem = crate::idempotencia::em_curso();
        self.donos.lock().unwrap().push(de_quem);
        self.pedidos.lock().unwrap().push(pedido);
        if self.prender.swap(false, Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        // a rede demora: quem chega na hora tem de ser barrado pelo pedido ja reservado
        tokio::task::yield_now().await;
        if self.a_pasta_cai.load(Ordering::SeqCst) {
            crate::disco::falha::ligar(crate::disco::falha::Defeito::SoLeitura, 1);
        }
        if self.sem_resposta.load(Ordering::SeqCst) {
            return Err(Erro::Rede("a Sefin nao respondeu".into()));
        }
        Ok(json!({"numero_nfse": "42", "chave": "CHAVE42"}))
    }
    async fn cancelar_nfse(&self, _p: &PedidoCancelamento) -> Result<Value, Erro> {
        self.envios.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"chave": "CHAVE42"}))
    }
    async fn evento_nfse(&self, _p: &PedidoEvento) -> Result<Value, Erro> {
        Err(Erro::Interno)
    }
    async fn emitir_nfe(&self, _: Value, _: bool, _: bool) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn cancelar_nfe(&self, _: &PedidoCancelar) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn corrigir_nfe(&self, _: &PedidoCorrigir) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn inutilizar_nfe(&self, _: &PedidoInutilizar) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn retomar_nfe(&self) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn manifestar_recebida(&self, _: &PedidoManifestar) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn baixar_recebida(&self, _: &PedidoBaixar) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn entrega_nfe(&self, _: &super::PedidoEntrega) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn emitir_nfce(&self, _: Value, _: bool, _: Modo) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn cancelar_nfce(&self, _: &PedidoCancelar) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
    async fn retomar_nfce(&self) -> Result<Saida, Erro> {
        Err(Erro::Interno)
    }
}

fn pessoa() -> Quem {
    Quem::janela(Solicitante::declarado("maria"))
}

fn dps() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../rustnf/tests/casos/nfse_nacional.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v["dps"][0]["entrada"].clone()
}

fn limite_de(texto: &str) -> Limites {
    Limites::da_config(&crate::config::Limites {
        valor_maximo_nota: texto.into(),
        valor_maximo_dia: String::new(),
        notas_maximo_dia: None,
    })
    .unwrap()
}

/// Guarda um pedido de emissao como o agente o guardaria.
fn guardar_emissao(m: &Gravador) -> String {
    let args = dps();
    let p = previa_do_pedido(m, Acao::EmitirNfse, &args).unwrap();
    let agente = Quem {
        face: Face::Mcp,
        perfil: "preparar",
        solicitante: Solicitante::declarado("assistente"),
        acima_do_limite: false,
        transporte: Some("stdio"),
    };
    guardar(m, &agente, Acao::EmitirNfse, args, p).unwrap().0.id
}

fn linhas(raiz: &Path) -> Vec<Value> {
    Trilha::abrir(raiz).ler(None, Utc::now()).unwrap()
}

fn texto<'a>(l: &'a Value, campo: &str) -> &'a str {
    l.get(campo).and_then(Value::as_str).unwrap_or("")
}

fn estado(raiz: &Path, id: &str) -> Estado {
    Armazem::abrir(raiz).ler(id, Utc::now()).unwrap().0.estado
}

#[tokio::test]
async fn o_pedido_conferido_em_teste_nao_se_confirma_em_producao() {
    let p = PastaTemporaria::nova("agente-ambiente");
    let teste = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&teste);
    // a configuracao mudou com o pedido a espera
    let mut producao = Gravador::novo(p.caminho(), Limites::default());
    producao.ambiente_nfse = 1;
    let e = confirmar(&producao, &pessoa(), &id).await.unwrap_err();
    assert!(matches!(e, Erro::Conflito(_)), "{e:?}");
    assert!(e.to_string().contains("nada foi enviado"), "{e}");
    assert_eq!(producao.envios(), 0);
    let ultima = linhas(p.caminho()).pop().unwrap();
    assert_eq!(texto(&ultima, "codigo"), "ambiente", "{ultima}");
    // segue a espera: no ambiente em que foi conferido, se confirma
    assert_eq!(estado(p.caminho(), &id), Estado::Aguardando);
    confirmar(&teste, &pessoa(), &id).await.unwrap();
    assert_eq!(teste.envios(), 1);
}

/// Trocar a empresa, a serie ou o regime com o pedido a' espera faria sair outra nota, e nao a que a pessoa conferiu.
#[tokio::test]
async fn o_pedido_conferido_para_uma_empresa_nao_sai_por_outra() {
    let p = PastaTemporaria::nova("agente-empresa");
    let com = |cnpj: &str, serie: &str| {
        let mut m = Gravador::novo(p.caminho(), Limites::default());
        m.emitente = Emitente {
            cnpj: cnpj.into(),
            nome: "LOJA".into(),
            serie: serie.into(),
            op_simples: 3,
            regime_apuracao: 1,
            ..Emitente::default()
        };
        m
    };
    let antes = com("11222333000181", "1");
    // o prestador e a serie saem da configuracao, como na emissao direta
    let mut args = dps();
    for campo in ["prestador", "serie", "numero"] {
        args.as_object_mut().unwrap().remove(campo);
    }
    let previa = previa_do_pedido(&antes, Acao::EmitirNfse, &args).unwrap();
    let q = pessoa();
    let (a, _) = guardar(&antes, &q, Acao::EmitirNfse, args, previa).unwrap();
    assert_eq!(a.emissor["documento"], "11222333000181");
    let mut outro_regime = com("11222333000181", "1");
    outro_regime.emitente.regime_apuracao = 2;
    for (depois, o_que) in [
        (com("11222333000262", "1"), "o emitente"),
        (com("11222333000181", "2"), "a série"),
        (outro_regime, "os dados do emitente"),
    ] {
        let e = confirmar(&depois, &q, &a.id).await.unwrap_err();
        assert!(matches!(e, Erro::Conflito(_)), "{e:?}");
        assert!(e.to_string().contains(o_que), "{e}");
        assert!(e.to_string().contains("nada foi enviado"), "{e}");
        assert_eq!(depois.envios(), 0);
        assert_eq!(estado(p.caminho(), &a.id), Estado::Aguardando);
        let ultima = linhas(p.caminho()).pop().unwrap();
        assert_eq!(texto(&ultima, "codigo"), "configuracao", "{ultima}");
    }
    // o pedido gravado antes do campo `emissor`: vale o documento mascarado da previa
    let arquivo = p
        .caminho()
        .join("aguardando")
        .join(format!("{}.json", a.id));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&arquivo).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("emissor");
    std::fs::write(&arquivo, serde_json::to_vec(&v).unwrap()).unwrap();
    let e = confirmar(&com("11222333000262", "1"), &q, &a.id)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("o emitente"), "{e}");
    // de volta a' configuracao de antes, o pedido sai
    confirmar(&antes, &q, &a.id).await.unwrap();
    assert_eq!(antes.envios(), 1);
}

/// O numero da DPS se reserva na serie em que a nota sai. Antes, sem serie no pedido, ele vinha da serie 1 e a nota saia na do
/// `[emitente]`, com um numero que podia ser o de outra nota dela.
#[tokio::test]
async fn o_numero_da_confirmacao_e_o_da_serie_configurada() {
    let p = PastaTemporaria::nova("agente-serie");
    let notas = crate::notas::Notas::abrir(p.caminho()).unwrap();
    notas.confirmar_numero("1", 40).unwrap();
    notas.confirmar_numero("7", 3).unwrap();
    let mut m = Gravador::novo(p.caminho(), Limites::default());
    m.emitente.serie = "7".into();
    let mut args = dps();
    for campo in ["serie", "numero"] {
        args.as_object_mut().unwrap().remove(campo);
    }
    let previa = previa_do_pedido(&m, Acao::EmitirNfse, &args).unwrap();
    assert_eq!(previa.corpo["serie"], "7", "{}", previa.corpo);
    let q = pessoa();
    let (a, _) = guardar(&m, &q, Acao::EmitirNfse, args, previa).unwrap();
    confirmar(&m, &q, &a.id).await.unwrap();
    let enviado = m.pedidos.lock().unwrap().pop().unwrap();
    assert_eq!(
        (enviado["serie"].as_str(), enviado["numero"].as_u64()),
        (Some("7"), Some(4)),
        "{enviado}"
    );
}

/// A venda confirmada cuja resposta se perdeu, pedida de novo: com o numero seguinte sairia a segunda nota.
#[tokio::test]
async fn a_venda_sem_resposta_pedida_de_novo_volta_com_o_numero_dela() {
    let p = PastaTemporaria::nova("agente-refeita");
    let notas = crate::notas::Notas::abrir(p.caminho()).unwrap();
    let m = Gravador::novo(p.caminho(), Limites::default());
    let q = pessoa();
    let mut venda = dps();
    venda["serie"] = json!("1");
    venda.as_object_mut().unwrap().remove("numero");
    notas
        .anotar_sem_resposta(&crate::notas::SemResposta {
            serie: "1".into(),
            numero: 1,
            id_dps: format!("DPS355030821122233300018100001{:015}", 1),
            ambiente: m.ambiente_nfse,
            enviada_em: Utc::now().timestamp(),
            valor_servico: "10.00".into(),
            ..Default::default()
        })
        .unwrap();
    let previa = previa_do_pedido(&m, Acao::EmitirNfse, &venda).unwrap();
    let (a, _) = guardar(&m, &q, Acao::EmitirNfse, venda, previa).unwrap();
    confirmar(&m, &q, &a.id).await.unwrap();
    let enviado = m.pedidos.lock().unwrap().pop().unwrap();
    assert_eq!(enviado["numero"].as_u64(), Some(1), "{enviado}");
}

/// Dois pedidos a' espera, de duas chaves de idempotencia (duas vendas pagas): o segundo nao sai com o numero do primeiro, que
/// ficou sem resposta. A Sefin devolveria a nota de um como se fosse a do outro.
#[tokio::test]
async fn a_segunda_venda_confirmada_nao_toma_o_numero_sem_resposta_da_primeira() {
    let p = PastaTemporaria::nova("agente-duas-vendas");
    let notas = crate::notas::Notas::abrir(p.caminho()).unwrap();
    let m = Gravador::novo(p.caminho(), Limites::default());
    let q = pessoa();
    let mut ids = Vec::new();
    for chave in ["sessao-a", "sessao-b"] {
        let mut venda = dps();
        venda["serie"] = json!("1");
        venda.as_object_mut().unwrap().remove("numero");
        let i = crate::idempotencia::Idempotencia::tomar(
            Some(p.caminho()),
            chave,
            "emitir_nfse",
            &venda,
        )
        .unwrap();
        let previa = previa_do_pedido(&m, Acao::EmitirNfse, &venda).unwrap();
        let criar = async { guardar(&m, &q, Acao::EmitirNfse, venda, previa) };
        let (a, _) = i.valer_durante(criar).await.unwrap();
        i.anotar_aguardando(&a.id).unwrap();
        ids.push(a.id);
    }
    let numero = || {
        let enviado = m.pedidos.lock().unwrap().pop().unwrap();
        enviado["numero"].as_u64()
    };
    let (a, b) = (ids[0].clone(), ids[1].clone());
    confirmar(&m, &q, &a).await.unwrap();
    assert_eq!(numero(), Some(1));
    // o que a emissao anota antes do envio, com a chave que a confirmacao passou para ela
    let de_quem =
        (m.donos.lock().unwrap().pop().unwrap()).expect("a emissao sabe de quem e' o pedido");
    notas
        .anotar_sem_resposta(&crate::notas::SemResposta {
            serie: "1".into(),
            numero: 1,
            ambiente: m.ambiente_nfse,
            pedido: de_quem,
            ..Default::default()
        })
        .unwrap();
    confirmar(&m, &q, &b).await.unwrap();
    assert_eq!(numero(), Some(2));
}

/// A inutilizacao nao tem volta: sem serie no pedido, a pessoa ve a da configuracao, e e' nela que os numeros saem.
#[tokio::test]
async fn a_inutilizacao_mostra_a_serie_e_o_emitente_e_nao_muda_de_serie() {
    let p = PastaTemporaria::nova("agente-inutilizar");
    let mut m = Gravador::novo(p.caminho(), Limites::default());
    m.config.emitente.cnpj = "11222333000181".into();
    m.config.nfe.serie = "7".into();
    let args = json!({"inicio": 100, "fim": 104, "justificativa": "Numeros pulados no ensaio"});
    let previa = previa_do_pedido(&m, Acao::InutilizarNfe, &args).unwrap();
    assert_eq!(previa.corpo["serie"], "7", "{}", previa.corpo);
    assert_eq!(
        previa.corpo["emitente"]["documento"],
        crate::cadastros::mascarar("11222333000181")
    );
    let q = pessoa();
    let (a, _) = guardar(&m, &q, Acao::InutilizarNfe, args, previa).unwrap();
    m.config.nfe.serie = "8".into();
    let e = confirmar(&m, &q, &a.id).await.unwrap_err().to_string();
    assert!(
        e.contains("a série") && e.contains("nada foi enviado"),
        "{e}"
    );
    assert_eq!(estado(p.caminho(), &a.id), Estado::Aguardando);
}

/// A confirmacao interrompida manda a MESMA DPS de novo: o limite que ela ja gastou nao a prende. Sem serie no pedido, a DPS e' a
/// da serie do `[emitente]`.
#[tokio::test]
async fn a_repeticao_do_pedido_interrompido_cabe_no_limite_que_ele_ja_gastou() {
    let p = PastaTemporaria::nova("agente-limite-meio");
    let um = Limites::da_config(&crate::config::Limites {
        notas_maximo_dia: Some(1),
        ..Default::default()
    });
    let mut m = Gravador::novo(p.caminho(), um.unwrap());
    m.emitente.serie = "2".into();
    let mut args = dps();
    args.as_object_mut().unwrap().remove("serie");
    let numero = crate::pedido::numero_do_pedido(&args).unwrap();
    let previa = previa_do_pedido(&m, Acao::EmitirNfse, &args).unwrap();
    let q = pessoa();
    let (a, _) = guardar(&m, &q, Acao::EmitirNfse, args, previa).unwrap();
    m.prender.store(true, Ordering::SeqCst);
    let prazo = std::time::Duration::from_millis(200);
    assert!(tokio::time::timeout(prazo, confirmar(&m, &q, &a.id))
        .await
        .is_err());
    // o que o emissor deixou na pasta antes de esperar a resposta
    crate::notas::Notas::abrir(p.caminho())
        .unwrap()
        .anotar_sem_resposta(&crate::notas::SemResposta {
            serie: "2".into(),
            numero,
            id_dps: format!("DPS355030821122233300018100002{numero:015}"),
            ambiente: m.ambiente_nfse,
            enviada_em: Utc::now().timestamp(),
            valor_servico: "10.00".into(),
            ..Default::default()
        })
        .unwrap();
    envelhecer(p.caminho(), &a.id);
    confirmar(&m, &q, &a.id).await.unwrap();
    // outra nota nao cabe
    let id = guardar_emissao(&m);
    assert!(confirmar(&m, &q, &id).await.is_err());
}

/// A NFS-e cuja confirmacao caiu no meio pode ter saido: no outro ambiente nada se envia nem se da' por falho, e de volta ao de
/// antes a repeticao manda a mesma DPS.
#[tokio::test]
async fn o_pedido_interrompido_so_se_repete_no_ambiente_de_antes() {
    for (antes, depois) in [(2, 1), (1, 2)] {
        let p = PastaTemporaria::nova("agente-ambiente-meio");
        let mut m = Gravador::novo(p.caminho(), Limites::default());
        m.ambiente_nfse = antes;
        // o pedido sem numero: quem numera e' a pasta
        let mut args = dps();
        args.as_object_mut().unwrap().remove("numero");
        let previa = previa_do_pedido(&m, Acao::EmitirNfse, &args).unwrap();
        let q = pessoa();
        let id = guardar(&m, &q, Acao::EmitirNfse, args, previa)
            .unwrap()
            .0
            .id;
        m.prender.store(true, Ordering::SeqCst);
        let caiu = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            confirmar(&m, &q, &id),
        )
        .await;
        assert!(caiu.is_err(), "a confirmacao ficou presa na rede");
        // em andamento e, depois, passado o tempo de abandono
        for abandonado in [false, true] {
            if abandonado {
                envelhecer(p.caminho(), &id);
            }
            m.ambiente_nfse = depois;
            let e = confirmar(&m, &q, &id).await.unwrap_err().to_string();
            assert!(e.contains("a nota pode ter saído"), "{e}");
            assert!(!e.contains("nada foi enviado"), "{e}");
            assert_eq!(estado(p.caminho(), &id), Estado::Executando);
            assert_eq!(m.envios(), 1);
        }
        m.ambiente_nfse = antes;
        let (a, _) = confirmar(&m, &q, &id).await.unwrap();
        assert_eq!(a.estado, Estado::Confirmado);
        let pedidos = m.pedidos.lock().unwrap().clone();
        assert_eq!(pedidos.len(), 2);
        assert_eq!(pedidos[0]["numero"], json!(1));
        assert_eq!(pedidos[0]["numero"], pedidos[1]["numero"], "a mesma DPS");
    }
}

/// O pedido `executando` passou do tempo de abandono.
fn envelhecer(raiz: &Path, id: &str) {
    let arquivo = raiz.join("aguardando").join(format!("{id}.json"));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&arquivo).unwrap()).unwrap();
    let antes = Utc::now() - chrono::Duration::minutes(crate::aguardando::ABANDONADO_MINUTOS + 1);
    v["executando_desde"] = json!(antes.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    std::fs::write(&arquivo, serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test]
fn a_previa_da_nota_diz_o_ambiente_do_pedido_e_nao_so_o_da_configuracao() {
    let p = PastaTemporaria::nova("agente-tpamb");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let f = m.fontes().unwrap();
    let em = |acao, args: Value| super::previa::ambiente_da_acao(acao, &args, &f);
    let (teste, vale) = ("producao restrita: teste", "producao: vale de verdade");
    for acao in [Acao::EmitirNfe, Acao::EpecNfe, Acao::EmitirNfce] {
        assert_eq!(em(acao, json!({"pedido": {}})), teste);
        assert_eq!(em(acao, json!({"pedido": {"tp_amb": 1}})), vale);
        assert_eq!(em(acao, json!({"pedido": {"tp_amb": "2"}})), teste);
    }
    assert_eq!(em(Acao::CancelarNfe, json!({"chave": "1"})), teste);
}

#[tokio::test]
async fn duas_confirmacoes_em_seguida_enviam_uma_vez() {
    let p = PastaTemporaria::nova("agente-2x");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    let (a, s) = confirmar(&m, &pessoa(), &id).await.unwrap();
    assert_eq!(a.estado, Estado::Confirmado);
    assert!(s.erro.is_none());
    assert_eq!(a.documento.as_deref(), Some("CHAVE42"));
    let e = confirmar(&m, &pessoa(), &id).await.unwrap_err();
    assert!(e.to_string().contains("já foi confirmado"), "{e}");
    assert_eq!(m.envios(), 1);
}

#[tokio::test]
async fn duas_confirmacoes_ao_mesmo_tempo_enviam_uma_vez() {
    let p = PastaTemporaria::nova("agente-par");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    let (q1, q2) = (pessoa(), pessoa());
    let (a, b) = tokio::join!(confirmar(&m, &q1, &id), confirmar(&m, &q2, &id));
    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|x| **x).count(), 1);
    assert_eq!(m.envios(), 1);
}

#[test]
fn duas_confirmacoes_em_threads_diferentes_enviam_uma_vez() {
    let p = PastaTemporaria::nova("agente-thr");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    let certos: usize = std::thread::scope(|s| {
        let tarefas: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    tokio::runtime::Builder::new_current_thread()
                        .build()
                        .unwrap()
                        .block_on(confirmar(&m, &pessoa(), &id))
                        .is_ok()
                })
            })
            .collect();
        tarefas
            .into_iter()
            .map(|t| usize::from(t.join().unwrap()))
            .sum()
    });
    assert_eq!(certos, 1);
    assert_eq!(m.envios(), 1);
}

#[tokio::test]
async fn pedido_recusado_expirado_ou_inexistente_nao_se_confirma() {
    let p = PastaTemporaria::nova("agente-nao");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    recusar(&m, &pessoa(), &id, "nao era para emitir").unwrap();
    let e = confirmar(&m, &pessoa(), &id).await.unwrap_err();
    assert!(e.to_string().contains("recusado"), "{e}");

    // expirado: o relogio do pedido ja passou
    let outro = guardar_emissao(&m);
    let z = Armazem::abrir(p.caminho());
    let arquivo = p.caminho().join("aguardando").join(format!("{outro}.json"));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&arquivo).unwrap()).unwrap();
    v["valido_ate"] = json!("2020-01-01T00:00:00Z");
    std::fs::write(&arquivo, serde_json::to_vec(&v).unwrap()).unwrap();
    let e = confirmar(&m, &pessoa(), &outro).await.unwrap_err();
    assert!(e.to_string().contains("expirou"), "{e}");
    assert_eq!(
        z.ler(&outro, Utc::now()).unwrap().0.estado,
        Estado::Expirado
    );

    let e = confirmar(&m, &pessoa(), "0123456789abcdef")
        .await
        .unwrap_err();
    assert!(matches!(e, Erro::NaoEncontrada(_)), "{e}");
    assert_eq!(m.envios(), 0);
}

#[tokio::test]
async fn limite_estourado_recusa_e_vai_ao_registro() {
    let p = PastaTemporaria::nova("agente-lim");
    let m = Gravador::novo(p.caminho(), limite_de("0,50"));
    let id = guardar_emissao_sem_limite(p.caminho());
    let e = confirmar(&m, &pessoa(), &id).await.unwrap_err();
    assert!(e.to_string().contains("limite de valor por nota"), "{e}");
    assert_eq!(m.envios(), 0);
    assert_eq!(estado(p.caminho(), &id), Estado::Aguardando);
    let fim = linhas(p.caminho())
        .into_iter()
        .rfind(|l| texto(l, "acao") == "confirmar_aguardando")
        .unwrap();
    assert_eq!(texto(&fim, "resultado"), "recusado");
    assert_eq!(texto(&fim, "codigo"), "limite");
    assert_eq!(texto(&fim, "face"), "janela");
}

/// Guarda o pedido com um motor sem limite (o pedido nasce antes de o limite apertar).
fn guardar_emissao_sem_limite(raiz: &Path) -> String {
    guardar_emissao(&Gravador::novo(raiz, Limites::default()))
}

#[tokio::test]
async fn acima_do_limite_confirma_e_deixa_a_marca_no_registro() {
    let p = PastaTemporaria::nova("agente-acima");
    let m = Gravador::novo(p.caminho(), limite_de("0,50"));
    let id = guardar_emissao_sem_limite(p.caminho());
    let mut quem = pessoa();
    quem.acima_do_limite = true;
    let (a, _) = confirmar(&m, &quem, &id).await.unwrap();
    assert_eq!(a.estado, Estado::Confirmado);
    assert_eq!(m.envios(), 1);
    let todas = linhas(p.caminho());
    let marca = todas
        .iter()
        .find(|l| texto(l, "acao") == "acima_do_limite")
        .unwrap();
    assert_eq!(texto(marca, "alvo"), id);
    assert_eq!(texto(marca, "face"), "janela");
    let ordem: Vec<&str> = todas.iter().map(|l| texto(l, "acao")).collect();
    let ia = ordem.iter().position(|a| *a == "acima_do_limite").unwrap();
    let ic = ordem
        .iter()
        .position(|a| *a == "confirmar_aguardando")
        .unwrap();
    assert!(ia < ic, "a marca vem antes de executar: {ordem:?}");
}

#[tokio::test]
async fn recusa_guarda_o_motivo_e_deixa_duas_linhas_no_registro() {
    let p = PastaTemporaria::nova("agente-rec");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    let a = recusar(&m, &pessoa(), &id, "valor errado").unwrap();
    assert_eq!(a.estado, Estado::Recusado);
    assert_eq!(a.motivo.as_deref(), Some("valor errado"));
    assert_eq!(a.decidido_por.as_deref(), Some("maria"));
    let mias: Vec<Value> = linhas(p.caminho())
        .into_iter()
        .filter(|l| texto(l, "acao") == "recusar_aguardando")
        .collect();
    assert_eq!(mias.len(), 2);
    assert_eq!(texto(&mias[0], "fase"), "pedido");
    assert_eq!(texto(&mias[1], "resultado"), "ok");
    // recusar de novo: ja nao esta aguardando
    let e = recusar(&m, &pessoa(), &id, "outra vez").unwrap_err();
    assert!(e.to_string().contains("não está mais aguardando"), "{e}");
    assert_eq!(m.envios(), 0);
}

#[tokio::test]
async fn erro_da_execucao_fecha_o_pedido_como_falhou() {
    let p = PastaTemporaria::nova("agente-falha");
    let m = Gravador::novo(p.caminho(), Limites::default());
    // uma acao que o motor de teste nao sabe fazer
    let a = Armazem::abrir(p.caminho())
        .criar(
            crate::aguardando::Novo {
                acao: "retomar_pendentes_nfe".into(),
                argumentos: json!({}),
                ambiente: "producao restrita: teste".into(),
                emissor: Value::Null,
                previa: json!({}),
                pediu: crate::aguardando::Origem {
                    face: "mcp".into(),
                    perfil: "preparar".into(),
                    solicitante: String::new(),
                },
            },
            24,
            Utc::now(),
        )
        .unwrap();
    assert!(confirmar(&m, &pessoa(), &a.id).await.is_err());
    assert_eq!(estado(p.caminho(), &a.id), Estado::Falhou);
}

#[test]
fn quem_da_janela_e_a_face_janela_com_perfil_local() {
    let q = pessoa();
    let l = q.linha("confirmar_aguardando");
    assert_eq!((l.face, l.perfil.as_str()), (Face::Janela, "local"));
    assert_eq!(l.face.texto(), "janela");
}

/// A confirmacao que cai no meio da emissao (processo morto, gravacao do resultado falhou) e e' repetida depois manda a
/// MESMA DPS, com o mesmo numero: a Sefin devolve a nota que ja' existe. Antes, o pedido guardado nao tinha numero e a
/// repeticao reservava o seguinte: uma segunda NFS-e para o mesmo servico.
#[tokio::test]
async fn confirmacao_interrompida_e_repetida_manda_o_mesmo_numero_de_dps() {
    let p = PastaTemporaria::nova("agente-repete");
    let m = Gravador::novo(p.caminho(), Limites::default());
    // o pedido sem numero: quem numera e' a pasta
    let mut args = dps();
    args.as_object_mut().unwrap().remove("numero");
    let previa = previa_do_pedido(&m, Acao::EmitirNfse, &args).unwrap();
    let agente = Quem {
        face: Face::Mcp,
        perfil: "preparar",
        solicitante: Solicitante::declarado("assistente"),
        acima_do_limite: false,
        transporte: Some("stdio"),
    };
    let id = guardar(&m, &agente, Acao::EmitirNfse, args, previa)
        .unwrap()
        .0
        .id;
    m.prender.store(true, Ordering::SeqCst);
    let q = pessoa();
    let caiu = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        confirmar(&m, &q, &id),
    )
    .await;
    assert!(caiu.is_err(), "a primeira confirmacao ficou presa na rede");
    assert_eq!(estado(p.caminho(), &id), Estado::Executando);
    // passou o tempo de abandono
    envelhecer(p.caminho(), &id);
    let (a, _) = confirmar(&m, &pessoa(), &id).await.unwrap();
    assert_eq!(a.estado, Estado::Confirmado);
    let pedidos = m.pedidos.lock().unwrap().clone();
    assert_eq!(pedidos.len(), 2);
    let numero = |v: &Value| v.get("numero").cloned().unwrap_or(Value::Null);
    assert_eq!(numero(&pedidos[0]), json!(1), "a 1a ida ja' leva o numero");
    assert_eq!(
        numero(&pedidos[0]),
        numero(&pedidos[1]),
        "a repeticao manda a mesma DPS"
    );
}

/// O numero de DPS que o agente fixou fica reservado ate' o fim da emissao: a propria emissao o reserva de novo sem
/// esbarrar, e outro processo nao o pega no meio (antes a reserva era solta entre o fixar e a emissao).
#[tokio::test]
async fn o_numero_fixado_segue_reservado_ate_o_fim_da_emissao() {
    let p = PastaTemporaria::nova("agente-reserva-adiante");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let mut args = dps();
    args.as_object_mut().unwrap().remove("numero");
    let previa = previa_do_pedido(&m, Acao::EmitirNfse, &args).unwrap();
    let agente = Quem {
        face: Face::Mcp,
        perfil: "preparar",
        solicitante: Solicitante::declarado("assistente"),
        acima_do_limite: false,
        transporte: Some("stdio"),
    };
    let id = guardar(&m, &agente, Acao::EmitirNfse, args, previa)
        .unwrap()
        .0
        .id;
    let (a, _) = confirmar(&m, &pessoa(), &id).await.unwrap();
    assert_eq!(a.estado, Estado::Confirmado);
    assert_eq!(*m.na_rede.lock().unwrap(), vec![(true, false)]);
    // terminada a emissao, a reserva sai
    assert!(crate::notas::Notas::abrir(p.caminho())
        .unwrap()
        .reservar_este("1", 1)
        .is_ok());
}

/// P2 1.8 (varredura de 15/12): com limite ligado, o pedido sem valor legivel e' recusado (antes passava sem conferencia);
/// sem limite ligado, segue como antes.
#[test]
fn limite_ligado_recusa_o_pedido_sem_valor() {
    let p = PastaTemporaria::nova("agente-sem-valor");
    let m = Gravador::novo(p.caminho(), limite_de("100.00"));
    for e in [
        conferir_limites(&m, None).unwrap_err(),
        reservar_limite(&m, None, false, None).unwrap_err(),
    ] {
        assert!(
            matches!(&e, Erro::Recusa { campo, mensagem } if campo == "limites" && mensagem.contains("valor")),
            "{e:?}"
        );
    }
    assert!(conferir_limites(&m, Some(5000)).is_ok());
    let livre = Gravador::novo(p.caminho(), Limites::default());
    assert!(conferir_limites(&livre, None).is_ok());
    assert!(reservar_limite(&livre, None, false, None)
        .unwrap()
        .is_none());
}

/// P2 2.3 (varredura de 15/12): `registrar_desfecho` diz se gravou, para quem responde por o aviso na resposta.
#[test]
fn registrar_desfecho_diz_se_gravou() {
    let p = PastaTemporaria::nova("agente-desfecho");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let l = pessoa().linha("emitir_nfse");
    assert!(registrar_desfecho(
        &m,
        &l.desfecho(Utc::now(), crate::trilha::Desfecho::Ok, None)
    ));
    // a pasta da trilha virou um arquivo: nada grava
    let ruim = PastaTemporaria::nova("agente-desfecho-ruim");
    std::fs::write(ruim.caminho().join("trilha"), b"x").unwrap();
    let m = Gravador::novo(ruim.caminho(), Limites::default());
    assert!(!registrar_desfecho(
        &m,
        &l.desfecho(Utc::now(), crate::trilha::Desfecho::Ok, None)
    ));
}

/// Revisao cega 16/12: o `Interno` de `fixar_numero_da_dps` com `falhar` tambem falhando perdia o aviso de que o pedido
/// ficou `executando` (o `com_mais` deixa o `Interno` sem texto).
#[test]
fn pedido_preso_nao_perde_o_aviso_no_erro_interno() {
    let f = Erro::Entrada("disco cheio".into());
    let e = super::decisao::pedido_preso(Erro::Interno, "p1", &f);
    assert!(matches!(e, Erro::Conflito(_)), "{e:?}");
    assert!(
        e.mensagem().contains("p1") && e.mensagem().contains("execucao"),
        "{e:?}"
    );
    let e = super::decisao::pedido_preso(Erro::Rede("caiu".into()), "p2", &f);
    assert!(matches!(&e, Erro::Rede(m) if m.contains("p2")), "{e:?}");
}

/// A pasta que para de gravar com a nota no ar: o documento saiu e o pedido nao fechou. O resumo em texto, que e' o que a linha de
/// comando mostra, avisa para nao confirmar nem pedir de novo.
#[tokio::test]
async fn o_pedido_que_nao_fechou_sai_no_resumo_em_texto() {
    let p = PastaTemporaria::nova("agente-nao-fechou");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    m.a_pasta_cai.store(true, Ordering::SeqCst);
    let feito = confirmar(&m, &pessoa(), &id).await;
    assert!(crate::disco::falha::desligar().is_some());
    let (_, saida) = feito.unwrap();
    let texto = crate::nucleo::resumo_texto(&saida.corpo);
    assert!(
        texto.contains("ATENCAO") && texto.contains(&id) && texto.contains("nem peca de novo"),
        "{texto}"
    );
}

/// A falta de resposta com a pasta que tambem nao grava: a pessoa ve as duas coisas. Antes so' o erro da pasta saia, e parecia que
/// nada tinha sido enviado.
#[tokio::test]
async fn a_falta_de_resposta_nao_some_atras_do_erro_da_pasta() {
    let p = PastaTemporaria::nova("agente-nao-falhou");
    let m = Gravador::novo(p.caminho(), Limites::default());
    let id = guardar_emissao(&m);
    m.a_pasta_cai.store(true, Ordering::SeqCst);
    m.sem_resposta.store(true, Ordering::SeqCst);
    let feito = confirmar(&m, &pessoa(), &id).await;
    assert!(crate::disco::falha::desligar().is_some());
    let e = feito.unwrap_err();
    assert!(
        matches!(&e, Erro::Rede(t) if t.contains("nao respondeu") && t.contains(&id)),
        "{e:?}"
    );
}
