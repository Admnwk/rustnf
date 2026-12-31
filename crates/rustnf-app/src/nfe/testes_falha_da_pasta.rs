// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A pasta de notas falha em CADA ponto de cada operacao: a operacao roda uma vez para cada chamada de disco dela, com aquela
//! chamada falhando ([`crate::disco::falha`]), contra a SEFAZ com estado ([`super::testes_com_estado`]), que sabe o que
//! registrou. O que se confere, sempre:
//!
//! 1. o que a SEFAZ registrou, a resposta diz, com o protocolo;
//! 2. com a nota na SEFAZ, a resposta nao diz que o numero esta livre nem manda emitir de novo;
//! 3. o que a resposta diz que a pasta guardou, ela guardou;
//! 4. com o disco de volta, repetir o pedido e retomar deixam a pasta igual a' SEFAZ, com uma nota so' por venda.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rustnf::nfe::sefaz::evento::TipoEntrega;
use rustnf::nfe::sefaz::ClienteSefaz;
use serde_json::{json, Value};

use super::testes_com_estado::{Base, Falha, Simulada, DEFEITO};
use super::testes_comuns::{agora, config, entre, pedido, HOM};
use super::testes_falha_recebidas as recebidas;
use super::testes_sequencias::{a1, em_epec, instante, rodar};
use super::{
    cancelar, cancelar_entrega, comprovar_entrega, config_sefaz, consultar, corrigir, emitir, epec,
    epec_substituindo, inutilizar, retomar, Contexto, DadosComprovante,
};
use crate::config::Config;
use crate::disco::falha::{self, Defeito, Fim};
use crate::erro::Erro;
use crate::idempotencia::com_chave;
use crate::nfce::{self, Modo};
use crate::notas::nfe::{NotasNfe, Registro, Situacao};
use crate::notas::{selecionar_mes_em, EmTeste, Por as PorQual};
use crate::testes_comuns::PastaTemporaria;

const JUSTIFICATIVA: &str = "Justificativa do ensaio com mais de quinze letras";
/// Mais chamadas de disco do que qualquer operacao faz.
const LIMITE: usize = 2000;

/// Uma empresa em homologacao, com a pasta de notas e os clientes dos dois modelos.
pub(super) struct Loja {
    pasta: PastaTemporaria,
    pub(super) notas: [NotasNfe; 2],
    pub(super) lados: Vec<(Config, ClienteSefaz<Simulada>)>,
    pub(super) sefaz: Simulada,
    relogio: Arc<AtomicI64>,
    /// A nota que ja existia antes da operacao: a da pasta ou, sem ela, a que o fornecedor emitiu.
    pub(super) de_antes: String,
}

/// A resposta como quem pediu a ve: o JSON e o texto inteiro.
#[derive(Debug, Clone)]
pub(super) struct Resposta {
    pub(super) json: Value,
    texto: String,
}

impl Resposta {
    pub(super) fn de(json: Value, erro: Option<Erro>) -> Self {
        // CALADO-OK: sem erro, a resposta e' so' o JSON
        let texto = format!("{json} {}", erro.map(|e| e.to_string()).unwrap_or_default());
        Self { json, texto }
    }

    fn guardou(&self) -> Option<bool> {
        ["guardada", "guardado"]
            .iter()
            .find_map(|c| self.json[c].as_bool())
    }
}

pub(super) type Feito = Result<Resposta, Erro>;

/// Os clientes da NF-e e da NFC-e.
fn lados(
    c: &Config,
    sefaz: &Simulada,
    relogio: &Arc<AtomicI64>,
) -> Vec<(Config, ClienteSefaz<Simulada>)> {
    [c.clone(), c.como_nfce()]
        .into_iter()
        .map(|c| {
            let r = Arc::clone(relogio);
            let cliente = ClienteSefaz::com_transporte(config_sefaz(&c).unwrap(), sefaz.clone())
                .unwrap()
                .com_relogio(move || instante(&r))
                .com_dormir(|_: Duration| Box::pin(async {}));
            (c, cliente)
        })
        .collect()
}

/// Os arquivos da pasta, com o conteudo.
type Arquivos = BTreeMap<PathBuf, Vec<u8>>;

fn arquivos(pasta: &Path) -> Arquivos {
    let mut saida = Arquivos::new();
    let mut a_ver = vec![pasta.to_path_buf()];
    while let Some(p) = a_ver.pop() {
        for e in std::fs::read_dir(&p).unwrap() {
            let e = e.unwrap();
            if e.file_type().unwrap().is_dir() {
                a_ver.push(e.path());
            } else {
                saida.insert(e.path(), std::fs::read(e.path()).unwrap());
            }
        }
    }
    saida
}

/// A loja como estava antes da operacao: montar uma nova a cada rodada levava quase todo o tempo do ensaio.
struct Retrato {
    arquivos: Arquivos,
    base: Base,
    segundos: i64,
}

impl Loja {
    fn retrato(&self) -> Retrato {
        Retrato {
            arquivos: arquivos(self.pasta.caminho()),
            base: self.sefaz.base().clone(),
            segundos: self.relogio.load(Ordering::Relaxed),
        }
    }

    /// Volta ao retrato, mexendo so' no arquivo que mudou. Os clientes sao novos: eles lembram das notas que viram.
    fn voltar(&mut self, a: &Retrato) {
        let agora = arquivos(self.pasta.caminho());
        for c in agora.keys().filter(|c| !a.arquivos.contains_key(*c)) {
            std::fs::remove_file(c).unwrap();
        }
        for (c, bytes) in a.arquivos.iter().filter(|(c, b)| agora.get(*c) != Some(b)) {
            std::fs::write(c, bytes).unwrap();
        }
        self.sefaz.base().clone_from(&a.base);
        self.relogio.store(a.segundos, Ordering::Relaxed);
        self.lados = lados(&self.lados[0].0, &self.sefaz, &self.relogio);
    }

    /// O estado da pasta e da SEFAZ, sem o que muda de uma rodada para a outra (a chave sorteada, a assinatura, o nome do
    /// temporario): o mesmo estado tem o mesmo fim.
    fn estado(&self) -> String {
        let mut chaves: BTreeSet<String> = BTreeSet::new();
        let arquivos = arquivos(self.pasta.caminho());
        let mut texto = String::new();
        for (c, bytes) in &arquivos {
            let nome = c.to_string_lossy();
            if nome.ends_with(".tmp") {
                texto.push_str("temporario\n");
                continue;
            }
            let conteudo = if nome.ends_with(".json") {
                String::from_utf8_lossy(bytes).into_owned()
            } else {
                bytes.len().to_string()
            };
            // CALADO-OK: escrever numa String nao falha
            let _ = writeln!(texto, "{nome} {conteudo}");
        }
        let b = self.sefaz.base();
        // CALADO-OK: escrever numa String nao falha
        let _ = writeln!(texto, "{}", b.resumo());
        for p in texto
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| p.len() == 44)
        {
            chaves.insert(p.to_string());
        }
        for c in chaves {
            // o numero da nota fica; o codigo sorteado e o digito, nao
            texto = texto.replace(&c, &c[..35]);
        }
        // a ordem dos arquivos do mesmo mes sai da chave sorteada
        let mut linhas: Vec<&str> = texto.lines().collect();
        linhas.sort_unstable();
        linhas.join("\n")
    }

    fn nova() -> Self {
        let pasta = PastaTemporaria::nova("falha-da-pasta");
        let raiz = pasta.caminho().join("notas");
        let sefaz = Simulada::nova(1);
        let relogio = Arc::new(AtomicI64::new(agora().timestamp()));
        sefaz.base().saudavel = true;
        sefaz.base().nacional.relogio = Arc::clone(&relogio);
        let c = config(&pasta);
        let notas = [
            NotasNfe::abrir(&raiz).unwrap(),
            NotasNfe::abrir_nfce(&raiz).unwrap(),
        ];
        // a serie que continua a de outro sistema: so' o `estado.json` sabe onde ela esta
        for n in &notas {
            n.definir_proximo(HOM, "2", 100).unwrap();
        }
        Self {
            notas,
            pasta,
            lados: lados(&c, &sefaz, &relogio),
            sefaz,
            relogio,
            de_antes: String::new(),
        }
    }

    pub(super) fn ctx(&self, m: usize) -> Contexto<'_, Simulada> {
        let (config, cliente) = &self.lados[m];
        Contexto::novo(cliente, a1(), config, Some(&self.notas[m]))
            .com_agora(instante(&self.relogio))
    }

    pub(super) fn passar(&self, segundos: i64) {
        self.relogio.fetch_add(segundos, Ordering::Relaxed);
        self.sefaz.base().sincronizar(false);
    }

    fn registros(&self) -> Vec<Registro> {
        self.notas
            .iter()
            .flat_map(|n| n.listar().unwrap())
            .collect()
    }

    /// A venda com a chave de idempotencia, como a janela, a API e o MCP mandam.
    fn vender(&self, valor: &str, defeito: bool, por: Por) -> Feito {
        self.enviar(&format!("venda-{valor}"), Self::venda(valor, defeito), por)
    }

    /// O pedido de antes, sem o defeito e com o numero da nota que a SEFAZ recusou.
    fn corrigir_a_recusada(&self, defeito: bool, por: Por) -> Feito {
        let p = self.correcao("44.00", defeito);
        self.enviar(&format!("correcao-{defeito}"), p, por)
    }

    fn correcao(&self, valor: &str, defeito: bool) -> Value {
        let mut p = Self::venda(valor, defeito);
        p["serie"] = json!(self.de_antes[22..25].trim_start_matches('0'));
        p["numero"] = json!(self.de_antes[25..34].parse::<u64>().unwrap());
        p
    }

    fn venda(valor: &str, defeito: bool) -> Value {
        let mut p = pedido();
        p.as_object_mut().unwrap().remove("emissao");
        p["itens"][0]["quantidade"] = json!("1");
        p["itens"][0]["valor_unitario"] = json!(valor);
        p["pagamentos"][0]["valor"] = json!(valor);
        if defeito {
            p["inf_cpl"] = json!(DEFEITO);
        }
        p
    }

    fn enviar(&self, chave: &str, mut p: Value, por: Por) -> Feito {
        let raiz = self.pasta.caminho().join("notas");
        let corpo = p.clone();
        rodar(async {
            match por {
                Por::Nota => {
                    let ctx = self.ctx(0);
                    let t = emitir(&ctx, p, true);
                    com_chave(Some(&raiz), Some(chave), "emitir_nfe", &corpo, t)
                        .await
                        .map(|e| Resposta::de(e.para_json(), e.erro()))
                }
                Por::Epec => {
                    let ctx = self.ctx(0);
                    let t = epec(&ctx, em_epec(p), true);
                    com_chave(Some(&raiz), Some(chave), "epec_nfe", &corpo, t)
                        .await
                        .map(|e| Resposta::de(e.para_json(), e.erro()))
                }
                Por::Cupom(modo) => {
                    p.as_object_mut().unwrap().remove("dest");
                    let ctx = self.ctx(1);
                    let t = nfce::emitir(&ctx, p, true, modo);
                    com_chave(Some(&raiz), Some(chave), "emitir_nfce", &corpo, t)
                        .await
                        .map(|e| Resposta::de(e.para_json(), e.erro()))
                }
            }
        })
        .unwrap()
    }

    fn retomar(&self) -> Feito {
        let (mut texto, mut linhas) = (String::new(), Vec::new());
        for m in 0..2 {
            match rodar(retomar(&self.ctx(m))).unwrap() {
                Ok(feitos) => {
                    for r in feitos {
                        // CALADO-OK: escrever numa String nao falha
                        let _ = write!(texto, "{} ", r.para_json());
                        linhas.push(r.para_json());
                    }
                }
                // cada pasta tem a sua resposta: a falha de uma nao apaga o que a outra disse
                Err(e) if texto.is_empty() => return Err(e),
                Err(e) => texto.push_str(&e.to_string()),
            }
        }
        Ok(Resposta {
            json: Value::Array(linhas),
            texto,
        })
    }

    /// A SEFAZ recebe o proximo pedido e a resposta dela se perde.
    pub(super) fn perder_a_resposta(&self) {
        let mut b = self.sefaz.base();
        // o envio e a consulta que a biblioteca faz em seguida
        b.a_seguir = [Falha::RespostaPerdida, Falha::PedidoPerdido].into();
        for _ in 0..8 {
            b.a_seguir.push_back(Falha::PedidoPerdido);
        }
    }

    /// O proximo pedido nem chega.
    fn perder_o_pedido(&self) {
        self.sefaz.base().a_seguir = [Falha::PedidoPerdido; 10].into();
    }

    pub(super) fn rede_boa(&self) {
        self.sefaz.base().a_seguir.clear();
    }
}

#[derive(Debug, Clone, Copy)]
enum Por {
    Nota,
    Epec,
    Cupom(Modo),
}

/// Uma operacao: o que vem antes dela, com tudo funcionando, e ela.
pub(super) struct Operacao {
    pub(super) nome: &'static str,
    pub(super) antes: fn(&Loja),
    pub(super) fazer: fn(&Loja) -> Feito,
    /// A venda que a operacao emite: repetida com a mesma chave depois da falha.
    pub(super) repete: bool,
}

fn vendida(l: &Loja) {
    let r = l.vender("31.80", false, Por::Nota).unwrap();
    assert_eq!(r.guardou(), Some(true), "{r:?}");
}

const NADA: fn(&Loja) = |_| {};

/// A nota que nao troca de numero e que a SEFAZ recusou na transmissao.
fn recusada(l: &Loja, por: Por) {
    l.vender("44.00", true, por).unwrap();
    l.passar(600);
    l.retomar().unwrap();
    assert!(l.registros()[0].corrigivel());
}

fn comprovar(l: &Loja, chave: &str) -> Feito {
    let d = DadosComprovante {
        entregue_em: instante(&l.relogio).fixed_offset(),
        documento_recebedor: "123456789",
        nome_recebedor: "Maria da Conceicao",
        imagem: b"assinatura do recebedor",
        posicao: None,
    };
    rodar(comprovar_entrega(&l.ctx(0), chave, &d, None))
        .unwrap()
        .map(|r| Resposta::de(r.para_json(), r.erro()))
}

fn comprovada(l: &Loja) {
    vendida(l);
    let r = comprovar(l, &l.registros()[0].chave).unwrap();
    assert_eq!(r.guardou(), Some(true), "{r:?}");
}

fn operacoes() -> Vec<Operacao> {
    vec![
        Operacao {
            nome: "emitir",
            antes: NADA,
            fazer: |l| l.vender("31.80", false, Por::Nota),
            repete: true,
        },
        Operacao {
            nome: "emitir a segunda da serie",
            antes: |l| {
                l.vender("10.00", false, Por::Nota).unwrap();
            },
            fazer: |l| l.vender("31.80", false, Por::Nota),
            repete: true,
        },
        Operacao {
            nome: "repetir a venda que ja saiu",
            antes: vendida,
            fazer: |l| l.vender("31.80", false, Por::Nota),
            repete: true,
        },
        Operacao {
            nome: "emitir a que a SEFAZ recusa",
            antes: vendida,
            fazer: |l| l.vender("44.00", true, Por::Nota),
            repete: false,
        },
        Operacao {
            nome: "cancelar",
            antes: vendida,
            fazer: |l| {
                rodar(cancelar(&l.ctx(0), &l.de_antes, JUSTIFICATIVA, None))
                    .unwrap()
                    .map(|r| Resposta::de(r.para_json(), r.erro()))
            },
            repete: false,
        },
        Operacao {
            nome: "carta de correcao",
            antes: vendida,
            fazer: |l| {
                rodar(corrigir(&l.ctx(0), &l.de_antes, JUSTIFICATIVA, None))
                    .unwrap()
                    .map(|r| Resposta::de(r.para_json(), r.erro()))
            },
            repete: false,
        },
        Operacao {
            nome: "inutilizar",
            antes: vendida,
            fazer: |l| {
                rodar(inutilizar(&l.ctx(0), None, 2, 3, JUSTIFICATIVA))
                    .unwrap()
                    .map(|r| Resposta::de(r.para_json(), r.erro()))
            },
            repete: false,
        },
        Operacao {
            nome: "EPEC",
            antes: vendida,
            fazer: |l| l.vender("44.00", false, Por::Epec),
            repete: true,
        },
        Operacao {
            nome: "EPEC no lugar da que a SEFAZ autorizou sem responder",
            antes: |l| {
                l.perder_a_resposta();
                l.vender("31.80", false, Por::Nota).unwrap();
                l.rede_boa();
            },
            fazer: substituir,
            repete: false,
        },
        Operacao {
            nome: "EPEC no lugar da que nao chegou",
            antes: |l| {
                l.perder_o_pedido();
                l.vender("31.80", false, Por::Nota).unwrap();
                l.rede_boa();
            },
            fazer: substituir,
            repete: false,
        },
        Operacao {
            nome: "retomar a autorizada sem resposta",
            antes: |l| {
                l.perder_a_resposta();
                l.vender("31.80", false, Por::Nota).unwrap();
                l.rede_boa();
                l.passar(60);
            },
            fazer: Loja::retomar,
            repete: false,
        },
        Operacao {
            nome: "retomar a que nao chegou",
            antes: |l| {
                l.perder_o_pedido();
                l.vender("31.80", false, Por::Nota).unwrap();
                l.rede_boa();
                l.passar(60);
            },
            fazer: Loja::retomar,
            repete: false,
        },
        Operacao {
            nome: "transmitir a do EPEC",
            antes: |l| {
                l.vender("44.00", false, Por::Epec).unwrap();
                l.passar(600);
            },
            fazer: Loja::retomar,
            repete: false,
        },
        Operacao {
            nome: "NFC-e",
            antes: NADA,
            fazer: |l| l.vender("31.80", false, Por::Cupom(Modo::Normal)),
            repete: true,
        },
        Operacao {
            nome: "NFC-e off-line",
            antes: NADA,
            fazer: |l| l.vender("31.80", false, Por::Cupom(Modo::Offline)),
            repete: true,
        },
        Operacao {
            nome: "corrigir a do EPEC que a SEFAZ recusou",
            antes: |l| recusada(l, Por::Epec),
            fazer: |l| l.corrigir_a_recusada(false, Por::Nota),
            repete: true,
        },
        Operacao {
            nome: "corrigir a do EPEC e a SEFAZ recusar de novo",
            antes: |l| recusada(l, Por::Epec),
            fazer: |l| l.corrigir_a_recusada(true, Por::Nota),
            repete: false,
        },
        Operacao {
            nome: "corrigir a NFC-e off-line e a SEFAZ recusar de novo",
            antes: |l| recusada(l, Por::Cupom(Modo::Offline)),
            fazer: |l| l.corrigir_a_recusada(true, Por::Cupom(Modo::Normal)),
            repete: false,
        },
        Operacao {
            nome: "transmitir a do EPEC que a SEFAZ recusa",
            antes: |l| {
                l.vender("44.00", true, Por::Epec).unwrap();
                l.passar(600);
            },
            fazer: Loja::retomar,
            repete: false,
        },
        Operacao {
            nome: "corrigir a NFC-e off-line que a SEFAZ recusou",
            antes: |l| recusada(l, Por::Cupom(Modo::Offline)),
            fazer: |l| l.corrigir_a_recusada(false, Por::Cupom(Modo::Normal)),
            repete: true,
        },
        Operacao {
            nome: "comprovar a entrega",
            antes: vendida,
            fazer: |l| comprovar(l, &l.de_antes),
            repete: false,
        },
        Operacao {
            nome: "comprovar de novo a que ficou sem resposta",
            antes: |l| {
                vendida(l);
                l.perder_a_resposta();
                comprovar(l, &l.registros()[0].chave).unwrap();
                l.rede_boa();
                l.passar(60);
            },
            fazer: |l| comprovar(l, &l.de_antes),
            repete: false,
        },
        Operacao {
            nome: "cancelar o comprovante",
            antes: comprovada,
            fazer: |l| {
                let tipo = TipoEntrega::Comprovante;
                rodar(cancelar_entrega(&l.ctx(0), &l.de_antes, tipo, None, None))
                    .unwrap()
                    .map(|r| Resposta::de(r.para_json(), r.erro()))
            },
            repete: false,
        },
        Operacao {
            nome: "transmitir a NFC-e off-line",
            antes: |l| {
                l.vender("31.80", false, Por::Cupom(Modo::Offline)).unwrap();
                l.passar(600);
            },
            fazer: Loja::retomar,
            repete: false,
        },
    ]
}

fn substituir(l: &Loja) -> Feito {
    substituir_com(l, false)
}

fn substituir_com(l: &Loja, defeito: bool) -> Feito {
    let p = em_epec(Loja::venda("31.80", defeito));
    rodar(epec_substituindo(&l.ctx(0), p, true, Some(&l.de_antes)))
        .unwrap()
        .map(|r| Resposta::de(r.para_json(), r.erro()))
}

/// O que nunca se diz de uma nota que a SEFAZ tem.
const FALSOS: [&str; 5] = [
    "continua livre",
    "ada foi enviado",
    "emita de novo sem",
    "corrija o pedido e emita",
    "nao saiu",
];

/// Roda a operacao com o defeito a partir da chamada `n`. Devolve a chamada que falhou primeiro (`None` = a operacao acabou
/// antes) e o que se achou. `curados` = os estados que a cura ja resolveu nesta operacao.
fn ensaiar(
    l: &Loja,
    op: &Operacao,
    (defeito, n): (Defeito, usize),
    curados: &mut BTreeMap<String, Result<(), String>>,
) -> (Option<usize>, Result<(), Achado>) {
    let (antes, espera) = {
        let b = l.sefaz.base();
        (b.quantos_protocolos(), b.nacional.espera())
    };
    falha::ligar(defeito, n);
    let feito = catch_unwind(AssertUnwindSafe(|| (op.fazer)(l)));
    let (parou, onde) = falha::desligar().unzip();
    let resposta = match feito {
        Ok(r) => Some(r),
        Err(p) if p.is::<Fim>() => None,
        Err(p) => resume_unwind(p),
    };
    let texto = match &resposta {
        None => "(o programa morreu)".to_string(),
        Some(Ok(r)) => r.texto.clone(),
        Some(Err(e)) => format!("ERRO {e:?}: {e}"),
    };
    let achado = conferir(l, antes, resposta.as_ref(), &texto)
        .and_then(|()| recebidas::conferir(l, espera, resposta.as_ref(), &texto))
        .and_then(|()| {
            curados
                .entry(l.estado())
                .or_insert_with(|| curar(l, op).and_then(|()| recebidas::curar(l)))
                .clone()
                .map_err(|e| format!("4. {e}"))
        });
    let achado = achado.map_err(|falha| {
        let onde = onde.as_deref().unwrap_or("sem falha");
        let exemplo = format!("{defeito:?} na chamada {n} ({onde})\n    {texto}");
        Achado { falha, exemplo }
    });
    (parou, achado)
}

struct Achado {
    falha: String,
    exemplo: String,
}

/// O que a resposta diz contra o que a SEFAZ e a pasta tem. `antes` = quantos protocolos a SEFAZ tinha dado antes da operacao;
/// sem `resposta`, o programa morreu.
fn conferir(l: &Loja, antes: u64, resposta: Option<&Feito>, texto: &str) -> Result<(), String> {
    let novos = l.sefaz.base().protocolos_desde(antes);
    if resposta.is_some() {
        if let Some(p) = novos.iter().find(|p| !texto.contains(p.as_str())) {
            return Err(format!(
                "1. a SEFAZ registrou e a resposta nao diz ({} de {})",
                novos.iter().position(|x| x == p).unwrap() + 1,
                novos.len()
            ));
        }
        if !novos.is_empty() {
            if let Some(f) = FALSOS.iter().find(|f| texto.contains(**f)) {
                return Err(format!("2. a SEFAZ registrou e a resposta diz '{f}'"));
            }
        }
    }
    if matches!(resposta, Some(Err(Erro::Interno))) {
        return Err("erro interno".into());
    }
    if let Some(Ok(r)) = resposta {
        o_que_guardou(l, r).map_err(|e| format!("3. {e}"))?;
    }
    Ok(())
}

/// O que a resposta diz da pasta contra a pasta.
fn o_que_guardou(l: &Loja, r: &Resposta) -> Result<(), String> {
    for linha in r.json.as_array().into_iter().flatten() {
        let na_pasta = (l.registros().into_iter()).find(|n| linha["chave"] == n.chave.as_str());
        let manda_retomar = (linha["aviso"].as_str())
            .is_some_and(|a| a.contains("retome de novo") && !a.contains("emita o pedido de novo"));
        // sem a recusa anotada, a pasta nao aceita a correcao
        if linha["status"] == "rejeitada"
            && na_pasta.is_some_and(|n| !n.corrigivel())
            && !manda_retomar
        {
            return Err("a pasta nao gravou a recusa, e a retomada manda corrigir".into());
        }
    }
    let Some(guardou) = r.guardou() else {
        return Ok(());
    };
    let Some(chave) = r.json["chave"].as_str() else {
        let ha = !l.notas[0].inutilizacoes().unwrap().is_empty();
        return if ha == guardou {
            Ok(())
        } else {
            Err(format!(
                "a resposta diz que guardou a faixa: {guardou}; na pasta: {ha}"
            ))
        };
    };
    if l.sefaz.base().nacional.e_recebida(chave) {
        // quem confere a recebida e' o ensaio dela
        return Ok(());
    }
    let na_pasta = l.registros().into_iter().find(|n| n.chave == chave);
    let situacao = na_pasta.as_ref().map(|n| n.situacao.texto());
    if let Some(dita) = r.json["situacao"].as_str() {
        if situacao != Some(dita) {
            return Err(format!(
                "a resposta diz que a nota esta {dita}, e na pasta: {situacao:?}"
            ));
        }
    }
    if r.json["status"] == "rejeitada"
        && (na_pasta.as_ref()).is_some_and(|n| !n.corrigivel())
        && !r.texto.contains("retome os pendentes antes")
    {
        return Err(
            "a pasta nao gravou a recusa, e a resposta nao manda retomar antes de corrigir".into(),
        );
    }
    if !guardou {
        return Ok(());
    }
    let Some(n) = na_pasta else {
        return Err("a resposta diz que guardou, e a nota nao esta na pasta".into());
    };
    // a resposta sem protocolo (a nota que ainda espera) nao tem o que comparar
    let Some(protocolo) = r.json["protocolo"].as_str().filter(|p| !p.is_empty()) else {
        return Ok(());
    };
    if n.protocolo != protocolo && !n.eventos.iter().any(|e| e.protocolo == protocolo) {
        return Err("a resposta diz que guardou, e o protocolo nao esta na pasta".into());
    }
    Ok(())
}

/// A pasta contra a SEFAZ.
fn diferencas(l: &Loja) -> Result<(), String> {
    let pasta = l.registros();
    let b = l.sefaz.base();
    for ((_, chave), n) in (b.notas.iter()).filter(|((_, c), _)| !b.nacional.e_recebida(c)) {
        let Some(r) = pasta.iter().find(|r| r.chave == *chave) else {
            return Err("a nota esta na SEFAZ e nao na pasta".into());
        };
        let devia = if n.cancelada {
            Situacao::Cancelada
        } else {
            Situacao::Autorizada
        };
        if r.situacao != devia {
            return Err(format!(
                "a nota esta {} na SEFAZ e {} na pasta",
                devia.texto(),
                r.situacao.texto()
            ));
        }
        for e in &n.eventos {
            let ret = &e[e.find("<retEvento").unwrap()..];
            let tipo = entre(ret, "<tpEvento>", "</tpEvento>");
            let protocolo = entre(ret, "<nProt>", "</nProt>");
            if !(r.eventos.iter()).any(|g| g.tipo == tipo && g.protocolo == protocolo) {
                return Err(format!("o evento {tipo} esta na SEFAZ e nao na pasta"));
            }
        }
    }
    for r in &pasta {
        let la = b.notas.keys().any(|(_, c)| *c == r.chave);
        if !la {
            return Err(format!("a nota esta {} so' na pasta", r.situacao.texto()));
        }
    }
    Ok(())
}

/// O disco volta. Quem emitia repete o pedido com a mesma chave, e a pessoa retoma, consulta e faz o que a pasta manda.
fn curar(l: &Loja, op: &Operacao) -> Result<(), String> {
    if op.repete {
        // CALADO-OK: a recusa de quem ja emitiu serve; o que nao pode e' sair outra
        let _ = (op.fazer)(l);
    }
    for _ in 0..4 {
        l.passar(3700);
        l.retomar()
            .map_err(|e| format!("a retomada nao roda: {e}"))?;
        for r in l.registros() {
            let m = usize::from(&r.chave[20..22] == "65");
            rodar(consultar(&l.ctx(m), &r.chave))
                .unwrap()
                .map_err(|e| format!("a consulta nao roda: {e}"))?;
            match r.a_fazer() {
                "cancelar" => {
                    // CALADO-OK: quem julga e' a conferencia da pasta contra a SEFAZ, depois
                    let _ = rodar(cancelar(&l.ctx(0), &r.chave, JUSTIFICATIVA, None)).unwrap();
                }
                "inutilizar" => {
                    let n = r.numero_inteiro();
                    // CALADO-OK: idem, a conferencia de depois julga
                    let _ = rodar(inutilizar(&l.ctx(0), None, n, n, JUSTIFICATIVA)).unwrap();
                }
                _ if r.corrigivel() && r.chave == l.de_antes => {
                    let por = [Por::Nota, Por::Cupom(Modo::Normal)][m];
                    // CALADO-OK: idem
                    let _ = l.corrigir_a_recusada(false, por);
                }
                _ => {}
            }
        }
        if diferencas(l).is_ok() && l.registros().iter().all(|r| r.a_fazer().is_empty()) {
            break;
        }
    }
    diferencas(l)?;
    for n in &l.notas {
        let proximo = n.proximo_numero(HOM, "2").unwrap();
        if proximo != 100 {
            return Err(format!("a serie 2 voltou para o numero {proximo}"));
        }
    }
    let b = l.sefaz.base();
    if let Some(i) = b.indevidas.first() {
        return Err(format!("a SEFAZ recusou: {i}"));
    }
    if let Some((_, c)) = b.por_venda().into_iter().find(|(_, c)| c.len() > 1) {
        return Err(format!("a venda tem {} notas valendo", c.len()));
    }
    Ok(())
}

struct Exemplo {
    vezes: usize,
    primeiro: String,
}

/// Cada operacao, com cada defeito, falhando em cada chamada. `(parte, de)`: so' as operacoes dessa parte, para rodarem em testes separados.
fn percorrer(operacoes: Vec<Operacao>, (parte, de): (usize, usize)) {
    let mut achados: BTreeMap<String, Exemplo> = BTreeMap::new();
    let mut rodadas = 0;
    // CALADO-OK: sem a variavel, rodam todas as operacoes
    let so = std::env::var("RUSTNF_OPERACAO").ok();
    for (_, op) in operacoes.into_iter().enumerate().filter(|(i, op)| {
        i % de == parte
            && so
                .as_deref()
                .is_none_or(|s| s.split('/').any(|s| s == op.nome))
    }) {
        let (inicio, de_antes) = (std::time::Instant::now(), rodadas);
        let mut l = Loja::nova();
        (op.antes)(&l);
        let emitida = l.registros().first().map(|r| r.chave.clone());
        if let Some(c) = emitida.or_else(|| recebidas::primeira(&l.sefaz.base())) {
            l.de_antes = c;
        }
        let retrato = l.retrato();
        let mut curados = BTreeMap::new();
        // sem falha nenhuma, tudo tem de estar certo: senao o ensaio nao prova nada
        if let Err(a) = ensaiar(&l, &op, (Defeito::Preso, LIMITE), &mut curados).1 {
            panic!(
                "{}: sem falha nenhuma, {}\n  {}",
                op.nome, a.falha, a.exemplo
            );
        }
        for defeito in Defeito::TODOS {
            let mut n = 1;
            loop {
                assert!(n < LIMITE, "{}: a operacao nao acaba", op.nome);
                l.voltar(&retrato);
                let (parou, achado) = ensaiar(&l, &op, (defeito, n), &mut curados);
                rodadas += 1;
                if let Err(a) = achado {
                    achados
                        .entry(format!("{}: {}", op.nome, a.falha))
                        .or_insert(Exemplo {
                            vezes: 0,
                            primeiro: a.exemplo,
                        })
                        .vezes += 1;
                }
                // com o disco cheio, comecar em qualquer chamada antes da primeira gravacao e' a mesma rodada
                match parou {
                    Some(chamada) => n = chamada + 1,
                    None => break,
                }
            }
        }
        println!(
            "{}: {} rodadas, {} estados, {:?}",
            op.nome,
            rodadas - de_antes,
            curados.len(),
            inicio.elapsed()
        );
    }
    let mut relato = String::new();
    for (falha, e) in &achados {
        // CALADO-OK: escrever numa String nao falha
        let _ = write!(
            relato,
            "\n== {} vez(es) {falha}\n  {}\n",
            e.vezes, e.primeiro
        );
    }
    assert!(rodadas > 0 || so.is_some(), "nenhuma operacao rodou");
    assert!(achados.is_empty(), "{rodadas} rodadas{relato}");
}

/// O que cada leitura responde com o arquivo preso ou com a pasta fora do lugar.
#[test]
fn o_que_nao_se_le_nao_conta_como_ausente() {
    let mut l = Loja::nova();
    vendida(&l);
    let chave = l.registros()[0].chave.clone();
    let recebidas = l.notas[0].recebidas().unwrap();
    assert!(recebidas.cursor("homologacao", "11222333000181").is_ok());
    let gravado = || recebidas.cursor_gravado_em("homologacao", "11222333000181");
    assert_eq!(gravado().unwrap(), None);
    std::fs::rename(
        l.notas[0].pasta().join("recebidas"),
        l.pasta.caminho().join("fora"),
    )
    .unwrap();
    // recomecar do zero e' o caminho do bloqueio por consumo indevido
    assert!(recebidas.cursor("homologacao", "11222333000181").is_err());
    assert!(gravado().is_err(), "a tela diria que nunca buscou");

    // a assinada estragada nao esconde o `nfeProc` bom
    let r = l.registros().remove(0);
    let proc = l.notas[0].caminho_do_proc(&chave).unwrap();
    let assinada = proc.with_file_name(format!("{chave}-NFe.xml"));
    std::fs::write(&assinada, [0xFF, 0xFE]).unwrap();
    assert!(l.notas[0].xml_da_nota(&r).unwrap().is_some());
    std::fs::remove_file(&assinada).unwrap();

    // a consulta que a pasta nao grava diz o que a SEFAZ respondeu, com o protocolo
    let protocolo = l.registros()[0].protocolo.clone();
    let mut avisou = 0;
    for n in 1..60 {
        falha::ligar(Defeito::SoLeitura, n);
        let r = rodar(consultar(&l.ctx(0), &chave)).unwrap();
        if falha::desligar().is_none() {
            break;
        }
        if let Err(e) = r {
            assert!(e.to_string().contains(&protocolo), "{n}: {e}");
            avisou += 1;
        }
    }
    assert!(avisou > 0);

    // o indice que nao se le nao e' "a nota nao esta na pasta"; quem informa o protocolo cancela assim mesmo, com o aviso
    let indice = l.notas[0].pasta().join("indice.json");
    let bom = std::fs::read(&indice).unwrap();
    std::fs::write(&indice, "{").unwrap();
    l.de_antes.clone_from(&chave);
    let e = substituir(&l).unwrap_err().to_string();
    assert!(!e.contains("nao e' de uma NF-e"), "{e}");
    let ctx = l.ctx(0);
    let recusas = [
        rodar(consultar(&ctx, &chave)).unwrap().err(),
        rodar(cancelar(&ctx, &chave, JUSTIFICATIVA, None))
            .unwrap()
            .err(),
        rodar(corrigir(&ctx, &chave, JUSTIFICATIVA, None))
            .unwrap()
            .err(),
    ];
    for e in recusas {
        let e = e.expect("a pasta nao se leu").to_string();
        assert!(!e.contains("nao esta na pasta"), "{e}");
    }
    let r = rodar(cancelar(&ctx, &chave, JUSTIFICATIVA, Some(&protocolo)))
        .unwrap()
        .unwrap();
    assert!(r.resultado.registrado() && !r.guardado && r.aviso.is_some());
    std::fs::write(&indice, bom).unwrap();
}

/// A nota do EPEC que tomou o lugar de outra, corrigida com a pasta sem gravar a resposta: na recusa, a original, que a SEFAZ
/// autorizou, segue na resposta; na autorizacao, a resposta nao diz que a corrigida ainda espera.
#[test]
fn a_correcao_que_a_pasta_nao_grava_ainda_diz_da_nota_substituida() {
    let mut l = Loja::nova();
    l.perder_a_resposta();
    l.vender("31.80", false, Por::Nota).unwrap();
    l.rede_boa();
    l.de_antes = l.registros()[0].chave.clone();
    substituir_com(&l, true).unwrap();
    l.passar(600);
    l.retomar().unwrap();
    let epec = l.registros().into_iter().find(|r| r.corrigivel()).unwrap();
    l.de_antes = epec.chave;
    let retrato = l.retrato();
    for defeito in [true, false] {
        let mut sem_gravar = 0;
        for n in 1..LIMITE {
            l.voltar(&retrato);
            falha::ligar(Defeito::SoLeitura, n);
            let r = l.enviar("de-novo", l.correcao("31.80", defeito), Por::Nota);
            if falha::desligar().is_none() {
                break;
            }
            let nota = l.registros().into_iter().find(|r| r.chave == l.de_antes);
            let nota = nota.unwrap();
            let Ok(r) = r else { continue };
            let texto = r.texto;
            if defeito && !nota.corrigivel() {
                assert!(texto.contains("retome os pendentes antes"), "{n}: {texto}");
                assert!(texto.contains("que esta substituiu"), "{n}: {texto}");
                sem_gravar += 1;
            }
            if !defeito && nota.situacao == Situacao::Epec {
                assert!(texto.contains("autorizada"), "{n}: {texto}");
                assert!(!texto.contains("ja recusou uma vez"), "{n}: {texto}");
                sem_gravar += 1;
            }
        }
        assert!(sem_gravar > 0, "{defeito}");
    }
}

/// Os arquivos de `pasta` pelo nome, sem o caminho.
fn copias(pasta: &Path) -> BTreeMap<String, Vec<u8>> {
    (arquivos(pasta).into_iter())
        .map(|(c, b)| (c.file_name().unwrap().to_string_lossy().into_owned(), b))
        .collect()
}

/// O que so' le a pasta: com o disco falhando em cada chamada, sai igual ao que sai sem falha, ou e' erro. Nunca sai menor.
#[test]
fn a_leitura_que_falha_em_cada_ponto_e_erro_e_nunca_um_resultado_menor() {
    type Leitura = fn(&Loja) -> Result<String, String>;
    let leituras: [(&str, Leitura); 5] = [
        ("exportar", |l| {
            let destino = l.pasta.caminho().join("copia");
            let feito =
                l.notas[0].exportar(&l.notas[0].listar().map_err(|e| e.to_string())?, &destino);
            let feito = feito.map_err(|e| e.to_string())?;
            let nomes: Vec<String> = copias(&destino).into_keys().collect();
            Ok(format!("{feito:?} {nomes:?}"))
        }),
        ("reindexar", |l| {
            l.notas[0].reindexar().map_err(|e| e.to_string())?;
            // a leitura de conferir nao entra na conta
            let onde = falha::pausar();
            let ficou = format!("{:?}", l.notas[0].listar());
            falha::continuar(onde);
            Ok(ficou)
        }),
        ("reindexar o ilegivel", |l| {
            std::fs::write(l.notas[0].pasta().join("indice.json"), "{").unwrap();
            l.notas[0].reindexar().map_err(|e| e.to_string())?;
            let onde = falha::pausar();
            let ficou = format!("{:?}", l.notas[0].listar());
            falha::continuar(onde);
            Ok(ficou)
        }),
        ("pacote do mes", |l| {
            let raiz = l.pasta.caminho().join("notas");
            let tudo = EmTeste {
                nfse: true,
                nfe: true,
                nfce: true,
            };
            let mut s = selecionar_mes_em(&raiz, "2026-10", PorQual::Emissao, tudo)
                .map_err(|e| e.to_string())?;
            // as anotacoes que nao se leem viram aviso no LEIA-ME do pacote, que sai inteiro
            if s.nfse_sem_resposta.is_none() {
                assert!(s.avisos(&[]).iter().any(|a| a.contains("Não deu para ler")));
                s.nfse_sem_resposta = Some(0);
            }
            let zip = s.montar_zip(&raiz).map_err(|e| e.to_string())?;
            let zip = zip.ok_or("mes vazio")?;
            Ok(format!("{:?} {:?}", zip.sem_xml, zip.bytes))
        }),
        ("ler o XML", |l| {
            l.notas[0].ler_xml(&l.de_antes).map_err(|e| e.to_string())
        }),
    ];
    let mut l = Loja::nova();
    vendida(&l);
    let chave = l.registros()[0].chave.clone();
    rodar(corrigir(&l.ctx(0), &chave, JUSTIFICATIVA, None))
        .unwrap()
        .unwrap();
    // uma substituida por EPEC: so' o indice, e a copia dele, sabem do vinculo
    l.perder_a_resposta();
    l.vender("44.00", false, Por::Nota).unwrap();
    l.rede_boa();
    l.de_antes = l.notas[0].a_resolver().unwrap()[0].chave.clone();
    substituir(&l).unwrap();
    l.notas[0].reindexar().unwrap();
    l.de_antes = chave;
    let retrato = l.retrato();
    let mut achados = String::new();
    for (nome, ler) in leituras {
        l.voltar(&retrato);
        let certo = ler(&l).unwrap();
        for defeito in [Defeito::Piscou, Defeito::Preso, Defeito::Sumiu] {
            let mut n = 1;
            loop {
                l.voltar(&retrato);
                falha::ligar(defeito, n);
                let r = ler(&l);
                let Some((chamada, onde)) = falha::desligar() else {
                    break;
                };
                if r.as_ref().is_ok_and(|r| *r != certo) {
                    // CALADO-OK: escrever numa String nao falha
                    let _ = write!(
                        achados,
                        "\n{nome}: {defeito:?} em {n} ({onde}) deu outro resultado"
                    );
                }
                n = chamada + 1;
            }
        }
    }
    assert!(achados.is_empty(), "{achados}");
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_nota_operacoes_parte_1() {
    percorrer(operacoes(), (0, 4));
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_nota_operacoes_parte_2() {
    percorrer(operacoes(), (1, 4));
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_nota_operacoes_parte_3() {
    percorrer(operacoes(), (2, 4));
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_nota_operacoes_parte_4() {
    percorrer(operacoes(), (3, 4));
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_recebida_operacoes_pares() {
    percorrer(recebidas::operacoes(), (0, 2));
}

#[test]
fn a_pasta_que_falha_em_cada_ponto_nao_mente_nem_perde_a_recebida_operacoes_impares() {
    percorrer(recebidas::operacoes(), (1, 2));
}
